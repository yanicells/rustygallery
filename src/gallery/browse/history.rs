use std::path::{Path, PathBuf};

use crate::gallery::Filter;

/// Everything `⌘[` / `⌘]` restore for one Browse view (D18). Search and
/// + subfolders join it when 2a-2 adds them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewEntry {
    pub library: PathBuf,
    pub folder: PathBuf,
    /// The pin being visited when the folder is outside the library (D6).
    pub visit: Option<PathBuf>,
    pub filter: Filter,
    pub focus: Option<PathBuf>,
    pub scroll: f32,
}

/// Back and forward stacks. A Stage visit is never an entry.
#[derive(Default)]
pub(crate) struct History {
    back: Vec<ViewEntry>,
    forward: Vec<ViewEntry>,
}

const LIMIT: usize = 200;

impl History {
    /// Record the view being left by a navigation to `folder` in `library`.
    /// Landing where `leaving` already is records nothing and returns false,
    /// so a click on the current folder never adds a dead `⌘[` step.
    pub fn push(&mut self, leaving: ViewEntry, library: &Path, folder: &Path) -> bool {
        if leaving.library == library && leaving.folder == folder {
            return false;
        }
        if self.back.last() != Some(&leaving) {
            self.back.push(leaving);
        }
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
        true
    }

    /// Drop every entry that visits `pin`, once it is unpinned: a visit with
    /// no pin row would light nothing in the sidebar.
    pub fn forget_visit(&mut self, pin: &Path) {
        let keep = |e: &ViewEntry| e.visit.as_deref() != Some(pin);
        self.back.retain(keep);
        self.forward.retain(keep);
    }

    pub fn back(&mut self, current: ViewEntry) -> Option<ViewEntry> {
        let entry = self.back.pop()?;
        self.forward.push(current);
        Some(entry)
    }

    pub fn forward(&mut self, current: ViewEntry) -> Option<ViewEntry> {
        let entry = self.forward.pop()?;
        self.back.push(current);
        Some(entry)
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(h: &mut History, leaving: ViewEntry, to: &str) {
        assert!(h.push(leaving, Path::new("/Trips"), Path::new(to)));
    }

    fn at(folder: &str, scroll: f32) -> ViewEntry {
        ViewEntry {
            library: "/Trips".into(),
            folder: folder.into(),
            visit: None,
            filter: Filter::All,
            focus: Some(format!("{folder}/a.jpg").into()),
            scroll,
        }
    }

    #[test]
    fn back_then_forward_restores_each_view_exactly() {
        let mut h = History::default();
        push(&mut h, at("/Trips", 120.0), "/Trips/Japan");
        push(&mut h, at("/Trips/Japan", 0.0), "/Trips/Japan/Kyoto");
        let here = at("/Trips/Japan/Kyoto", 40.0);
        let japan = h.back(here.clone()).unwrap();
        assert_eq!(japan, at("/Trips/Japan", 0.0));
        let trips = h.back(japan.clone()).unwrap();
        assert_eq!(trips.scroll, 120.0);
        assert!(!h.can_back());
        assert_eq!(h.forward(trips).unwrap(), japan);
        assert_eq!(h.forward(japan).unwrap(), here);
        assert!(!h.can_forward());
    }

    #[test]
    fn a_new_navigation_drops_the_forward_stack() {
        let mut h = History::default();
        push(&mut h, at("/Trips", 0.0), "/Trips/Japan");
        h.back(at("/Trips/Japan", 0.0));
        assert!(h.can_forward());
        push(&mut h, at("/Trips", 0.0), "/Trips/Nara");
        assert!(!h.can_forward());
    }

    #[test]
    fn landing_on_the_current_folder_records_nothing() {
        let mut h = History::default();
        push(&mut h, at("/Trips", 0.0), "/Trips/Japan");
        h.back(at("/Trips/Japan", 0.0));
        assert!(!h.push(at("/Trips", 0.0), Path::new("/Trips"), Path::new("/Trips")));
        assert!(h.can_forward(), "a no-op click keeps the forward stack");
        assert!(!h.can_back());
    }

    #[test]
    fn unpinning_forgets_its_visits() {
        let mut h = History::default();
        let family = ViewEntry {
            visit: Some("/Family".into()),
            ..at("/Family", 0.0)
        };
        push(&mut h, at("/Trips", 0.0), "/Family");
        push(&mut h, family, "/Trips/Japan");
        h.forget_visit(Path::new("/Family"));
        assert_eq!(h.back(at("/Trips/Japan", 0.0)), Some(at("/Trips", 0.0)));
    }

    #[test]
    fn clicking_the_current_outside_pin_records_nothing() {
        let mut h = History::default();
        let family = ViewEntry {
            visit: Some("/Family".into()),
            ..at("/Family", 0.0)
        };
        push(&mut h, at("/Trips", 0.0), "/Family");
        assert!(!h.push(family, Path::new("/Trips"), Path::new("/Family")));
        assert_eq!(h.back(at("/Family", 0.0)), Some(at("/Trips", 0.0)));
        assert!(!h.can_back());
    }
}
