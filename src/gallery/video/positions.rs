//! In-session and persisted clip playback positions (D45, §7).
//!
//! Every clip remembers its position for the session so leaving and returning
//! resumes where you left off. Clips longer than 2 minutes stopped between 5%
//! and 95% also persist across launches (capped at 200 entries).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// Clips longer than 2 minutes persist their position across launches (§7).
pub(crate) const PERSIST_MIN_DURATION: f64 = 120.0;
/// Persisted resume window: 5% to 95% of duration (§7).
pub(crate) const PERSIST_MIN_FRAC: f64 = 0.05;
pub(crate) const PERSIST_MAX_FRAC: f64 = 0.95;
/// Maximum persisted clip positions kept in prefs (§7).
pub(crate) const MAX_PERSISTED: usize = 200;
/// Minimum saved position worth resuming / showing the resume pill for.
pub(crate) const RESUME_MIN_SECS: f64 = 1.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SavedPosition {
    pub(crate) path: PathBuf,
    pub(crate) position: f64,
    pub(crate) duration: f64,
}

/// True when a clip stopped at `position` of `duration` qualifies for disk persistence.
pub(crate) fn should_persist(position: f64, duration: Option<f64>) -> bool {
    let Some(duration) = duration.filter(|d| d.is_finite() && *d > PERSIST_MIN_DURATION) else {
        return false;
    };
    if !position.is_finite() || position <= 0.0 {
        return false;
    }
    let frac = position / duration;
    (PERSIST_MIN_FRAC..=PERSIST_MAX_FRAC).contains(&frac)
}

pub(crate) struct PositionStore {
    /// In-memory positions for every clip visited this session: `(position, duration)`.
    session: HashMap<PathBuf, (f64, Option<f64>)>,
    /// Persisted positions for long clips (> 2 min), newest first.
    persisted: Vec<SavedPosition>,
}

impl PositionStore {
    pub(crate) fn new(mut persisted: Vec<SavedPosition>) -> Self {
        persisted.retain(|entry| should_persist(entry.position, Some(entry.duration)));
        persisted.truncate(MAX_PERSISTED);
        Self {
            session: HashMap::new(),
            persisted,
        }
    }

    /// Records where `path` stopped. Returns `true` if `persisted` changed.
    pub(crate) fn record(
        &mut self,
        path: &Path,
        position: f64,
        duration: Option<f64>,
        ended: bool,
    ) -> bool {
        let at_end = ended || duration.is_some_and(|d| d.is_finite() && position >= d - 1.0);
        if at_end || !position.is_finite() || position < RESUME_MIN_SECS {
            self.session.remove(path);
            return self.remove_persisted(path);
        }
        self.session
            .insert(path.to_path_buf(), (position, duration));
        if should_persist(position, duration) {
            let duration = duration.expect("checked by should_persist");
            self.persisted.retain(|e| e.path != path);
            self.persisted.insert(
                0,
                SavedPosition {
                    path: path.to_path_buf(),
                    position,
                    duration,
                },
            );
            self.persisted.truncate(MAX_PERSISTED);
            true
        } else if duration.is_some() {
            // Long clip moved outside 5%–95%: drop any stale persisted entry.
            self.remove_persisted(path)
        } else {
            false
        }
    }

    /// Saved resume position for `path` (in-session first, then persisted).
    pub(crate) fn get(&self, path: &Path) -> Option<f64> {
        if let Some(&(pos, _)) = self.session.get(path) {
            return (pos >= RESUME_MIN_SECS).then_some(pos);
        }
        self.persisted
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.position)
            .filter(|&pos| pos >= RESUME_MIN_SECS)
    }

    /// Partly-watched fraction for a grid tile's resume bar (D26).
    #[allow(dead_code)]
    pub(crate) fn resume_fraction(&self, path: &Path, known_duration: Option<f64>) -> Option<f32> {
        let (pos, dur) = if let Some(&(pos, dur)) = self.session.get(path) {
            (pos, dur.or(known_duration)?)
        } else {
            let entry = self.persisted.iter().find(|e| e.path == path)?;
            (entry.position, entry.duration)
        };
        if !pos.is_finite() || !dur.is_finite() || dur <= 0.0 {
            return None;
        }
        let frac = pos / dur;
        (PERSIST_MIN_FRAC..=PERSIST_MAX_FRAC)
            .contains(&frac)
            .then_some(frac as f32)
    }

    /// Clears a clip's saved position (e.g. "Start over" / Home). Returns `true` if persisted changed.
    pub(crate) fn clear_clip(&mut self, path: &Path) -> bool {
        self.session.remove(path);
        self.remove_persisted(path)
    }

    pub(crate) fn persisted(&self) -> &[SavedPosition] {
        &self.persisted
    }

    fn remove_persisted(&mut self, path: &Path) -> bool {
        let before = self.persisted.len();
        self.persisted.retain(|e| e.path != path);
        self.persisted.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistence_requires_over_two_minutes_and_middle_range() {
        assert!(!should_persist(30.0, Some(60.0)));
        assert!(!should_persist(60.0, Some(120.0)));
        assert!(should_persist(60.0, Some(121.0)));
        assert!(!should_persist(4.0, Some(200.0))); // 2% < 5%
        assert!(should_persist(10.0, Some(200.0))); // 5%
        assert!(should_persist(190.0, Some(200.0))); // 95%
        assert!(!should_persist(192.0, Some(200.0))); // 96% > 95%
        assert!(!should_persist(50.0, None));
    }

    #[test]
    fn short_clips_keep_in_session_position_without_persisting() {
        let mut store = PositionStore::new(Vec::new());
        let clip = Path::new("/lib/short.mov");
        assert!(!store.record(clip, 50.0, Some(90.0), false));
        assert_eq!(store.get(clip), Some(50.0));
        assert!(store.persisted().is_empty());
        assert_eq!(
            store.resume_fraction(clip, Some(90.0)),
            Some((50.0 / 90.0) as f32)
        );
    }

    #[test]
    fn long_clips_persist_and_clear_on_end_or_start_over() {
        let mut store = PositionStore::new(Vec::new());
        let clip = Path::new("/lib/harbor.mov");
        assert!(store.record(clip, 64.0, Some(188.0), false));
        assert_eq!(store.get(clip), Some(64.0));
        assert_eq!(store.persisted().len(), 1);

        // Finishing the clip clears both session and persisted positions.
        assert!(store.record(clip, 188.0, Some(188.0), true));
        assert_eq!(store.get(clip), None);
        assert!(store.persisted().is_empty());

        // Start over clears persisted entry too.
        assert!(store.record(clip, 70.0, Some(188.0), false));
        assert!(store.clear_clip(clip));
        assert_eq!(store.get(clip), None);
        assert!(store.persisted().is_empty());
    }

    #[test]
    fn persisted_store_caps_at_200_newest_entries() {
        let mut store = PositionStore::new(Vec::new());
        for i in 0..210 {
            let path = PathBuf::from(format!("/lib/clip_{i}.mov"));
            store.record(&path, 60.0, Some(200.0), false);
        }
        assert_eq!(store.persisted().len(), MAX_PERSISTED);
        assert_eq!(
            store.persisted()[0].path,
            PathBuf::from("/lib/clip_209.mov")
        );
        assert_eq!(
            store.persisted()[MAX_PERSISTED - 1].path,
            PathBuf::from("/lib/clip_10.mov")
        );
    }
}
