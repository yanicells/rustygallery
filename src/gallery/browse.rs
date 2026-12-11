//! Browse: where you choose. Navigation and recursive counts; the grid and
//! sidebar draw from the state kept here.

use std::path::{Path, PathBuf};

use gpui::{Context, Pixels, Point};

use super::Gallery;

mod counts;
mod summary;

pub(crate) use counts::{cached_total, Counts};
pub(crate) use summary::group;

/// A GPUI-drawn menu open over Browse. One at a time; any click outside closes it.
#[derive(Clone, PartialEq)]
pub(crate) enum BrowseMenu {
    /// The ▾ library switcher (D6).
    Libraries,
    /// A pin's context menu.
    Pin { index: usize, at: Point<Pixels> },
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
    /// The outside pin being visited (D6); `None` inside the library.
    pub visit: Option<PathBuf>,
    pub counts: Counts,
    pub menu: Option<BrowseMenu>,
}

impl Gallery {
    /// The visited pin or the library root.
    pub(crate) fn base(&self) -> &Path {
        self.browse.visit.as_deref().unwrap_or(&self.root)
    }

    pub(crate) fn lit_row(&self) -> LitRow {
        if let Some(visit) = &self.browse.visit {
            if let Some(index) = self.prefs.saved.iter().position(|p| p == visit) {
                return LitRow::Pin(index);
            }
        }
        if self.browse.visit.is_none() && self.folder == self.root {
            LitRow::Root
        } else {
            LitRow::Tree(self.folder.clone())
        }
    }

    /// Load `folder` and focus `focus` once it lists. The tree reveal and the
    /// count walk wait for the listing (`after_listing`).
    fn show_folder(&mut self, folder: PathBuf, focus: Option<PathBuf>, cx: &mut Context<Self>) {
        self.browse.menu = None;
        self.begin_load(folder, cx);
        self.reload_focus = focus;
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
    }

    /// Show `folder` inside the current library or visit. The current folder
    /// is a no-op.
    pub(crate) fn navigate(
        &mut self,
        folder: PathBuf,
        focus: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if folder == self.folder {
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
        if !path.is_dir() {
            return;
        }
        if path.starts_with(&self.root) {
            self.navigate(path, None, cx);
            return;
        }
        if path == self.folder {
            self.close_browse_menu(cx);
            return;
        }
        self.browse.visit = Some(path.clone());
        self.show_folder(path, None, cx);
    }

    /// Launch: show the library root.
    pub(crate) fn launch(&mut self, cx: &mut Context<Self>) {
        let library = self.root.clone();
        self.prefs.touch_recent(&library);
        self.show_folder(library, None, cx);
    }

    /// Make `folder` the library and show it.
    pub(crate) fn switch_library(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.dispose_video();
        self.stop_slideshow();
        self.root = folder.clone();
        self.browse.visit = None;
        self.prefs.touch_recent(&folder);
        self.show_folder(folder, None, cx);
    }

    /// Unpin `path`. Unpinning the pin being visited ends the visit at the
    /// library root, so a row is always lit.
    pub(crate) fn unpin(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.prefs.saved.retain(|p| p != path);
        self.prefs.save();
        if self.browse.visit.as_deref() == Some(path) {
            self.browse.visit = None;
            let root = self.root.clone();
            self.show_folder(root, None, cx);
        }
        cx.notify();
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
