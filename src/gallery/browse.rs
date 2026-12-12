//! Browse: where you choose. Navigation, history, recursive counts and the
//! titlebar; the grid and sidebar draw from the state kept here.

use std::path::{Path, PathBuf};

use gpui::{point, px, Context, Pixels, Point, Window};

use super::sidebar::PlaceState;
use super::{Gallery, HistoryBack, HistoryForward};

mod collapse;
mod counts;
mod crumbs;
mod history;
mod pill;
mod selection;
mod sort_menu;
mod start;
mod summary;
mod titlebar;

pub(crate) use counts::{cached_total, Counts};
use history::{History, ViewEntry};
pub(crate) use summary::group;
pub(crate) use titlebar::drag_region;

/// A GPUI-drawn menu open over Browse. One at a time; any click outside closes it.
#[derive(Clone, PartialEq)]
pub(crate) enum BrowseMenu {
    /// Siblings of `crumb`, opened from the `›` before it (D8).
    Siblings {
        crumb: PathBuf,
        at: Point<Pixels>,
    },
    /// The ▾ library switcher (D6).
    Libraries,
    /// A pin's context menu.
    Pin {
        index: usize,
        at: Point<Pixels>,
    },
    Sort {
        active: Option<usize>,
    },
    /// The footer's appearance and video settings.
    Settings,
}

/// The one sidebar row that is lit (§3: exactly one, and only it uses the accent).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LitRow {
    Root,
    Tree(PathBuf),
    Pin(usize),
}

#[derive(Default)]
pub(crate) struct BrowseState {
    history: History,
    /// The outside pin being visited (D6); `None` inside the library.
    pub visit: Option<PathBuf>,
    pub counts: Counts,
    pub menu: Option<BrowseMenu>,
    pending_scroll: Option<PendingScroll>,
}

/// A history scroll offset to restore once load `gen` paints.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingScroll {
    gen: u64,
    y: f32,
}

impl BrowseState {
    /// The offset waiting for load `gen`, consumed. One left over from an
    /// earlier load (say, an empty folder that never drew rows) is dropped,
    /// so it can't leak into the next folder.
    fn take_scroll(&mut self, gen: u64) -> Option<f32> {
        self.pending_scroll
            .take()
            .filter(|pending| pending.gen == gen)
            .map(|pending| pending.y)
    }
}

/// Resolve the single lit sidebar row: visited pin, else library root, else tree row.
fn lit_row_for(root: &Path, folder: &Path, visit: Option<&Path>, saved: &[PathBuf]) -> LitRow {
    if let Some(visit) = visit {
        if let Some(index) = saved.iter().position(|p| p == visit) {
            return LitRow::Pin(index);
        }
    }
    if visit.is_none() && folder == root {
        LitRow::Root
    } else {
        LitRow::Tree(folder.to_path_buf())
    }
}

impl Gallery {
    /// Where crumbs start and `⌘↑` stops: the visited pin or the library root.
    pub(crate) fn base(&self) -> &Path {
        self.browse.visit.as_deref().unwrap_or(&self.root)
    }

    /// No folder has ever been opened: Browse shows the first-launch screen
    /// and lists nothing until one is chosen (J1).
    pub(crate) fn first_launch(&self) -> bool {
        !self.prefs.seen_open
    }

    pub(crate) fn lit_row(&self) -> LitRow {
        lit_row_for(
            &self.root,
            &self.folder,
            self.browse.visit.as_deref(),
            &self.prefs.saved,
        )
    }

    fn current_view(&self) -> ViewEntry {
        let scroll: f32 = (-self.grid_scroll.0.borrow().base_handle.offset().y).into();
        ViewEntry {
            library: self.root.clone(),
            folder: self.folder.clone(),
            visit: self.browse.visit.clone(),
            filter: self.filter,
            focus: self.focused.and_then(|i| self.entry_path(i)),
            scroll: scroll.max(0.0),
        }
    }

    /// Record the view being left for `folder` in `library`; false, and
    /// nothing recorded, when that is where Browse already is.
    fn push_history(&mut self, library: &Path, folder: &Path) -> bool {
        let leaving = self.current_view();
        self.browse.history.push(leaving, library, folder)
    }

    /// Load `folder` and focus `focus` once it lists. The tree reveal and the
    /// count walk wait for the listing (`after_listing`).
    fn show_folder(&mut self, folder: PathBuf, focus: Option<PathBuf>, cx: &mut Context<Self>) {
        self.browse.menu = None;
        self.begin_load(folder.clone(), cx);
        self.reload_focus = focus;
        if self.browse.visit.is_none() {
            // Written with the next prefs save or at quit, not per navigation.
            self.prefs.last_view = Some(folder);
        }
    }

    /// Background reads that wait until the open folder is listed, so they
    /// never compete with its first paint (D51): revealing it in the tree
    /// (with the tree's look-ahead), the count walk, and queued recounts.
    pub(crate) fn after_listing(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        self.browse
            .counts
            .compare_after_reload(&folder, &self.entries);
        self.reveal_in_tree(&folder, cx);
        let counted = self.base().to_path_buf();
        self.ensure_counts(counted, cx);
        self.flush_recounts(cx);
        self.refresh_places(cx);
    }

    /// A forward navigation inside the current library or visit: pushes the
    /// view being left, keeps the chip (D5). The current folder is a no-op.
    pub(crate) fn navigate(
        &mut self,
        folder: PathBuf,
        focus: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let library = self.root.clone();
        if !self.push_history(&library, &folder) {
            self.close_browse_menu(cx);
            return;
        }
        if self
            .browse
            .visit
            .as_ref()
            .is_some_and(|v| !folder.starts_with(v))
        {
            self.browse.visit = None;
        }
        self.show_folder(folder, focus, cx);
    }

    /// A pin row click: inside the library it navigates (the tree lights);
    /// outside it is a visit that leaves the library and tree alone (D6).
    pub(crate) fn open_pin(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.place(&path) != PlaceState::Ready {
            return;
        }
        if path.starts_with(&self.root) {
            self.navigate(path, None, cx);
            return;
        }
        let library = self.root.clone();
        if !self.push_history(&library, &path) {
            self.close_browse_menu(cx);
            return;
        }
        self.browse.visit = Some(path.clone());
        self.show_folder(path, None, cx);
    }

    /// Launch: reopen the last view if it is still inside the library (D18),
    /// else the library root. One load and no history entry. On first launch
    /// nothing loads and the fallback folder is never recorded as a library.
    pub(crate) fn launch(&mut self, cx: &mut Context<Self>) {
        if self.first_launch() {
            return;
        }
        let library = self.root.clone();
        let start = self
            .prefs
            .last_view
            .clone()
            .filter(|p| p.starts_with(&library) && p.is_dir())
            .unwrap_or_else(|| library.clone());
        self.prefs.touch_recent(&library);
        self.show_folder(start, None, cx);
    }

    /// Make `folder` the library and show it, as a history entry.
    pub(crate) fn switch_library(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        // A visit's folder is outside the library, so leaving one always records.
        // The first library has nothing behind it to go back to.
        if !self.first_launch() {
            self.push_history(&folder, &folder);
        }
        self.prefs.mark_opened();
        self.dispose_video();
        self.stop_slideshow();
        self.root = folder.clone();
        self.browse.visit = None;
        self.prefs.touch_recent(&folder);
        self.show_folder(folder, None, cx);
    }

    /// Unpin `path`. Unpinning the pin being visited ends the visit at the
    /// library root, and history forgets that visit, so a row is always lit.
    pub(crate) fn unpin(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.prefs.saved.retain(|p| p != path);
        self.prefs.save();
        self.browse.history.forget_visit(path);
        self.refresh_places(cx);
        if self.browse.visit.as_deref() == Some(path) {
            self.browse.visit = None;
            let root = self.root.clone();
            self.show_folder(root, None, cx);
        }
        cx.notify();
    }

    fn restore_view(&mut self, entry: ViewEntry, cx: &mut Context<Self>) {
        self.root = entry.library;
        self.browse.visit = entry.visit;
        self.filter = entry.filter;
        self.show_folder(entry.folder, entry.focus, cx);
        self.browse.pending_scroll = Some(PendingScroll {
            gen: self.load_gen,
            y: entry.scroll,
        });
    }

    pub(super) fn history_back(&mut self, _: &HistoryBack, _: &mut Window, cx: &mut Context<Self>) {
        self.close_stage(cx);
        let current = self.current_view();
        if let Some(entry) = self.browse.history.back(current) {
            self.restore_view(entry, cx);
        }
    }

    pub(super) fn history_forward(
        &mut self,
        _: &HistoryForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_stage(cx);
        let current = self.current_view();
        if let Some(entry) = self.browse.history.forward(current) {
            self.restore_view(entry, cx);
        }
    }

    pub(crate) fn can_go_back(&self) -> bool {
        self.browse.history.can_back()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        self.browse.history.can_forward()
    }

    /// `⌘↑`: the parent, focused on the folder you came from; disabled at the
    /// library root and at a visited pin.
    pub(crate) fn go_parent(&mut self, cx: &mut Context<Self>) {
        if self.prefs.flat_mode || self.folder == self.base() {
            return;
        }
        let Some(parent) = self.folder.parent().map(Path::to_path_buf) else {
            return;
        };
        if parent.starts_with(self.base()) {
            let came_from = self.folder.clone();
            self.navigate(parent, Some(came_from), cx);
        }
    }

    /// Apply a pending history scroll once the grid has rows; true if applied.
    pub(super) fn take_pending_scroll(&mut self) -> bool {
        let Some(y) = self.browse.take_scroll(self.load_gen) else {
            return false;
        };
        self.grid_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-y)));
        true
    }

    pub(crate) fn close_browse_menu(&mut self, cx: &mut Context<Self>) {
        if self.browse.menu.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn toggle_browse_menu(&mut self, menu: BrowseMenu, cx: &mut Context<Self>) {
        self.browse.menu = if self.browse.menu.as_ref() == Some(&menu) {
            None
        } else {
            Some(menu)
        };
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_scroll_applies_only_to_its_own_load() {
        let mut state = BrowseState {
            pending_scroll: Some(PendingScroll { gen: 3, y: 480.0 }),
            ..BrowseState::default()
        };
        assert_eq!(state.take_scroll(4), None, "a later load drops it");
        assert_eq!(state.pending_scroll, None);

        state.pending_scroll = Some(PendingScroll { gen: 5, y: 120.0 });
        assert_eq!(state.take_scroll(5), Some(120.0));
        assert_eq!(state.take_scroll(5), None, "applied once");
    }

    #[test]
    fn lit_row_picks_root_tree_or_visited_pin() {
        let root = Path::new("/Trips");
        let saved = vec![PathBuf::from("/Keepers"), PathBuf::from("/Family")];
        assert_eq!(lit_row_for(root, root, None, &saved), LitRow::Root);
        assert_eq!(
            lit_row_for(root, Path::new("/Trips/Japan"), None, &saved),
            LitRow::Tree("/Trips/Japan".into())
        );
        assert_eq!(
            lit_row_for(
                root,
                Path::new("/Family/2024"),
                Some(Path::new("/Family")),
                &saved,
            ),
            LitRow::Pin(1)
        );
    }
}
