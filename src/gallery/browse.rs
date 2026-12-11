//! Browse: where you choose. Navigation and recursive counts; the grid and
//! sidebar draw from the state kept here.

use std::path::PathBuf;

use gpui::Context;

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
    /// The footer's appearance and video settings.
    Settings,
}

/// The one sidebar row that is lit (§3: exactly one, and only it uses the accent).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LitRow {
    Root,
    Tree(PathBuf),
}

#[derive(Default)]
pub(crate) struct BrowseState {
    pub counts: Counts,
    pub menu: Option<BrowseMenu>,
}

impl Gallery {
    pub(crate) fn lit_row(&self) -> LitRow {
        if self.folder == self.root {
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
        let root = self.root.clone();
        self.ensure_counts(root, cx);
        self.flush_recounts(cx);
    }

    /// Show `folder` inside the current library. The current folder is a no-op.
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
        self.show_folder(folder, focus, cx);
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
        self.prefs.touch_recent(&folder);
        self.show_folder(folder, None, cx);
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
