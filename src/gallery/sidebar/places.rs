//! Whether each pin and recent library is reachable (D15, D47): ready, on a
//! volume that isn't mounted, or moved away. Read off the main thread when
//! folders load, pins change, the switcher opens or the app comes forward;
//! rows only look the answer up, so a dead mount never stalls a frame.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui::{AppContext, Context};

use crate::gallery::Gallery;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlaceState {
    Ready,
    /// On a volume that isn't mounted.
    Offline,
    /// Moved or deleted.
    Missing,
}

pub(super) fn place_state(path: &Path) -> PlaceState {
    if path.is_dir() {
        return PlaceState::Ready;
    }
    let mut parts = path.components();
    let on_volume = parts.nth(1).is_some_and(|c| c.as_os_str() == "Volumes");
    match parts.next() {
        Some(volume) if on_volume && !Path::new("/Volumes").join(volume).exists() => {
            PlaceState::Offline
        }
        _ => PlaceState::Missing,
    }
}

impl Gallery {
    /// The last state read for `path`; ready until a read says otherwise.
    pub(crate) fn place(&self, path: &Path) -> PlaceState {
        self.sidebar
            .places
            .get(path)
            .copied()
            .unwrap_or(PlaceState::Ready)
    }

    /// Re-read every pin's and recent library's state in the background.
    pub(crate) fn refresh_places(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self
            .prefs
            .saved
            .iter()
            .chain(&self.prefs.recents)
            .cloned()
            .collect();
        cx.spawn(async move |this, cx| {
            let states: HashMap<PathBuf, PlaceState> = cx
                .background_spawn(async move {
                    paths
                        .into_iter()
                        .map(|p| {
                            let state = place_state(&p);
                            (p, state)
                        })
                        .collect()
                })
                .await;
            this.update(cx, |this, cx| {
                if this.sidebar.places != states {
                    this.sidebar.places = states;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{place_state, PlaceState};
    use std::path::Path;

    #[test]
    fn a_pin_on_an_unmounted_volume_is_offline_not_missing() {
        assert_eq!(place_state(Path::new("/")), PlaceState::Ready);
        assert_eq!(
            place_state(Path::new("/Volumes/NoSuchDrive-rusty/Photos")),
            PlaceState::Offline
        );
        assert_eq!(
            place_state(Path::new("/no-such-folder-rusty/x")),
            PlaceState::Missing
        );
    }
}
