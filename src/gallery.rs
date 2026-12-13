use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use gpui::{
    actions, prelude::*, Context, FocusHandle, Image, PathPromptOptions, Pixels, Point,
    ScrollHandle, Subscription, UniformListScrollHandle, Window,
};

use crate::media::{
    create_folder, scan_browse, scan_folder_recursive, stamp_entries, Entry, MediaKind,
};
use crate::prefs::Prefs;

mod about;
mod assets;
mod browse;
mod collision;
mod context;
mod density;
mod drag;
mod exif;
mod favorites;
mod grid;
mod lightbox;
mod loading;
mod name;
mod ops;
mod preview;
mod search;
mod shortcuts;
mod sidebar;
mod sort;
mod toast;
mod video;
mod view;
mod viewer;
mod watch;

use browse::BrowseState;
use loading::ThumbRequests;
use ops::{Clip, CollisionAsk, Toast};
use sidebar::SidebarState;
use sort::SortKey;
use video::{VideoClose, VideoViewState};
use viewer::ViewerState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filter {
    All,
    Images,
    Videos,
    Favorites,
}

actions!(
    gallery,
    [
        Quit,
        CloseViewer,
        NextItem,
        PrevItem,
        OpenFocused,
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        OpenFolder,
        GoUp,
        DensitySmall,
        DensityMedium,
        DensityLarge,
        GridZoomIn,
        GridZoomOut,
        GridZoomReset,
        ToggleSlideshow,
        ToggleFlat,
        ToggleSaved,
        ResetZoom,
        CycleSort,
        ToggleSortDir,
        FilterAll,
        FilterImages,
        FilterVideos,
        ToggleSearch,
        CloseSearch,
        ConfirmSearch,
        RevealInFinder,
        CopyPath,
        NewFolder,
        RenameFocused,
        CloseName,
        ConfirmName,
        MoveToTrash,
        Duplicate,
        CutSelection,
        CopySelection,
        PasteSelection,
        MoveTo,
        CopyTo,
        Undo,
        ToggleFullscreen,
        RotateLeft,
        RotateRight,
        ViewFit,
        ViewFill,
        ViewActual,
        ToggleStar,
        FilterFavorites,
        CycleTheme,
        ToggleVideoPref,
        VideoTogglePlayback,
        VideoSeekBack,
        VideoSeekForward,
        VideoSeekBack10,
        VideoSeekForward10,
        VideoFrameBack,
        VideoFrameForward,
        VideoSpeedDown,
        VideoSpeedUp,
        VideoSeekStart,
        VideoSeekEnd,
        VideoToggleLoop,
        VideoToggleChrome,
        VideoMute,
        VideoVolumeUp,
        VideoVolumeDown,
        About,
        ToggleShortcuts,
        ToggleSidebar,
        SidebarTab,
        HistoryBack,
        HistoryForward,
        SelectAll,
        ExtendLeft,
        ExtendRight,
        ExtendUp,
        ExtendDown,
        GoHome,
        GoEnd,
        PageUp,
        PageDown,
    ]
);

/// Grid gutters (§3): 16 pt at the sides, 14 pt above, 6 pt between tiles.
pub(crate) const PAD: f32 = 16.0;
pub(crate) const PAD_TOP: f32 = 14.0;
pub(crate) const GAP: f32 = 6.0;

#[derive(Clone)]
enum NameKind {
    NewFolder,
    NewFolderIn(PathBuf),
    Rename(usize),
}

struct TileMenu {
    index: usize,
    pos: Point<Pixels>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ReloadOpen {
    #[default]
    FocusOnly,
    RestoreViewer,
}

impl ReloadOpen {
    fn allows(self, kind: MediaKind, video_inline: bool) -> bool {
        match self {
            Self::FocusOnly => false,
            Self::RestoreViewer => video::opens_inline(kind, video_inline),
        }
    }
}

pub struct Gallery {
    root: PathBuf,
    folder: PathBuf,
    entries: Vec<Entry>,
    thumbs: HashMap<PathBuf, Arc<Image>>,
    failed_thumbs: HashSet<PathBuf>,
    video_durations: HashMap<PathBuf, f64>,
    preview_gen: u64,
    prefs: Prefs,
    loading: bool,
    load_gen: u64,
    thumb_requests: ThumbRequests,
    thumb_demand: Vec<PathBuf>,
    grid_scroll: UniformListScrollHandle,
    /// Kept here so the folder list keeps its offset while the video stage hides it.
    sidebar_scroll: ScrollHandle,
    grid_focus: Option<usize>,
    grid_columns: usize,
    grid_row_height: f32,
    tile_size: f32,
    grid_pinch: density::PinchAccumulator,
    focused: Option<usize>,
    checked: BTreeSet<usize>,
    anchor: Option<usize>,
    selected: Option<usize>,
    viewer: ViewerState,
    video: VideoViewState,
    playback_hidden: bool,
    slideshow: bool,
    slideshow_gen: u64,
    focus_handle: FocusHandle,
    search_focus: FocusHandle,
    filter: Filter,
    sort: SortKey,
    sort_desc: bool,
    search_open: bool,
    search_query: String,
    search_choice: usize,
    name_focus: FocusHandle,
    name_kind: Option<NameKind>,
    name_query: String,
    name_error: Option<String>,
    context: Option<TileMenu>,
    reload_focus: Option<PathBuf>,
    reload_open: ReloadOpen,
    clip: Option<Clip>,
    toast: Option<Toast>,
    toast_gen: u64,
    collision: Option<CollisionAsk>,
    watch_stamp: Option<u64>,
    drop_hint: Option<DropHint>,
    about_open: bool,
    shortcuts_open: bool,
    browse: BrowseState,
    sidebar: SidebarState,
    _bounds: Option<Subscription>,
    _appearance: Option<Subscription>,
    _release: Option<Subscription>,
    _quit: Option<Subscription>,
    _activation: Option<Subscription>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DropHint {
    OpenLibrary,
    ImportHere,
    /// A folder held over the sidebar pins on drop.
    Pin,
}

impl Gallery {
    pub fn new(folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window);
        let search_focus = cx.focus_handle();
        let name_focus = cx.focus_handle();
        let prefs = Prefs::load();
        let tile_size = prefs.tile_size;
        let sort = SortKey::from_pref(&prefs.sort);
        let sort_desc = prefs.sort_desc;
        let sidebar = SidebarState::new(prefs.sidebar_width, prefs.sidebar_hidden);
        let video = VideoViewState::new(cx.weak_entity(), &prefs, cx);
        let mut gallery = Self {
            root: folder.clone(),
            folder: folder.clone(),
            entries: Vec::new(),
            thumbs: HashMap::new(),
            failed_thumbs: HashSet::new(),
            video_durations: HashMap::new(),
            preview_gen: 0,
            prefs,
            loading: false,
            load_gen: 0,
            thumb_requests: ThumbRequests::default(),
            thumb_demand: Vec::new(),
            grid_scroll: UniformListScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            grid_focus: None,
            grid_columns: 0,
            grid_row_height: 0.0,
            tile_size,
            grid_pinch: density::PinchAccumulator::default(),
            focused: None,
            checked: BTreeSet::new(),
            anchor: None,
            selected: None,
            viewer: ViewerState::default(),
            video,
            playback_hidden: false,
            slideshow: false,
            slideshow_gen: 0,
            focus_handle,
            search_focus,
            filter: Filter::All,
            sort,
            sort_desc,
            search_open: false,
            search_query: String::new(),
            search_choice: 0,
            name_focus,
            name_kind: None,
            name_query: String::new(),
            name_error: None,
            context: None,
            reload_focus: None,
            reload_open: ReloadOpen::FocusOnly,
            clip: None,
            toast: None,
            toast_gen: 0,
            collision: None,
            watch_stamp: None,
            drop_hint: None,
            about_open: false,
            shortcuts_open: false,
            browse: BrowseState::default(),
            sidebar,
            _bounds: None,
            _appearance: None,
            _release: None,
            _quit: None,
            _activation: None,
        };
        gallery._bounds = Some(cx.observe_window_bounds(window, |this, window, _cx| {
            this.persist_window(window);
        }));
        gallery._appearance = Some(cx.observe_window_appearance(window, |_, _, cx| {
            cx.notify();
        }));
        gallery._release = Some(cx.on_release(|this, cx| {
            this.stop_slideshow();
            this.dispose_video();
            this.thumb_requests.cancel(this.load_gen);
            this.clear_thumbs(cx);
            this.viewer.clear_preview_assets(cx);
        }));
        gallery._quit = Some(cx.on_app_quit(|this, _| {
            this.stop_slideshow();
            this.close_video(VideoClose::Leave);
            this.prefs.save();
            async {}
        }));
        gallery._activation = Some(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.show_playback(cx);
                // A drive may have been mounted or ejected meanwhile.
                this.refresh_places(cx);
                return;
            }
            // A release in another app never reaches the seek bar.
            this.cancel_video_scrub();
            if crate::app::is_hidden() {
                this.hide_playback(cx);
            }
        }));
        let closing = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = closing.update(cx, |this, cx| this.close_window(window, cx));
            !cfg!(target_os = "macos")
        });
        if std::env::args().nth(1).is_some() {
            gallery.prefs.mark_opened();
        }
        gallery.launch(cx);
        gallery.start_watch(cx);
        gallery
    }

    pub(crate) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_fullscreen() {
            // AppKit ignores `NSApp.hide:` on a native fullscreen window; exit
            // fullscreen instead of wedging `playback_hidden` while visible.
            self.pause_playback(cx);
            self.prefs.save();
            window.toggle_fullscreen();
            return;
        }
        self.hide_window(window, cx);
    }

    pub(crate) fn hide_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.prefs.save();
        if window.is_fullscreen() {
            self.pause_playback(cx);
            return;
        }
        self.hide_playback(cx);
        // Keep the single window alive for Dock and Spotlight reopens.
        #[cfg(target_os = "macos")]
        cx.hide();
    }

    fn persist_window(&mut self, window: &Window) {
        let bounds = window.window_bounds().get_bounds();
        let x: f32 = bounds.origin.x.into();
        let y: f32 = bounds.origin.y.into();
        let w: f32 = bounds.size.width.into();
        let h: f32 = bounds.size.height.into();
        if self.prefs.set_window(x, y, w, h) {
            self.prefs.save();
        }
    }

    fn begin_load(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.reload_focus = None;
        self.reload_open = ReloadOpen::FocusOnly;
        if matches!(self.clip, Some(Clip::Cut(_))) {
            self.clip = None;
        }
        self.load_folder(folder, cx);
    }

    fn reload_listing(
        &mut self,
        folder: PathBuf,
        focus: PathBuf,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        self.reload_focus = Some(focus);
        self.reload_open = if open {
            ReloadOpen::RestoreViewer
        } else {
            ReloadOpen::FocusOnly
        };
        self.browse.counts.queue(folder.clone());
        if folder == self.folder {
            self.browse
                .counts
                .note_before_reload(&folder, &self.entries);
        }
        self.load_folder(folder, cx);
    }

    fn load_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        // Nothing is listed before the first folder is chosen (J1).
        if self.first_launch() {
            return;
        }
        self.reset_viewer(cx);
        self.stop_slideshow();
        self.folder = folder.clone();
        self.load_gen += 1;
        self.thumb_requests.cancel(self.load_gen);
        self.thumb_demand.clear();
        self.clear_thumbs(cx);
        self.grid_scroll = UniformListScrollHandle::new();
        self.grid_focus = None;
        self.grid_columns = 0;
        self.grid_row_height = 0.0;
        self.entries.clear();
        self.focused = None;
        self.checked.clear();
        self.anchor = None;
        self.selected = None;
        self.loading = true;
        self.watch_stamp = None;
        let gen = self.load_gen;
        let flat = self.prefs.flat_mode;
        let ignore = self.prefs.ignore.clone();
        cx.notify();

        // Start listing immediately, overlapping the initial window layout.
        let listing = cx.background_spawn(async move {
            if flat {
                scan_folder_recursive(&folder, &ignore)
            } else {
                scan_browse(&folder, &ignore)
            }
        });
        cx.spawn(async move |this, cx| {
            let entries = listing.await;
            this.update(cx, |this, cx| {
                if this.load_gen != gen {
                    return;
                }
                this.entries = entries;
                this.apply_sort();
                this.sync_tree_children();
                this.after_listing(cx);
                this.watch_stamp = Some(stamp_entries(&this.entries));
                this.loading = false;
                let restore = this.reload_focus.take();
                let reopen = std::mem::take(&mut this.reload_open);
                this.checked.clear();
                this.anchor = None;
                this.selected = None;
                this.reset_viewer(cx);
                if let Some(path) = restore {
                    this.focused = this.entries.iter().position(|e| e.path() == path);
                    if let Some(i) = this.focused {
                        this.anchor = Some(i);
                        if matches!(
                            &this.entries[i],
                            Entry::Media(m) if reopen.allows(m.kind, this.prefs.video_inline)
                        ) {
                            this.selected = Some(i);
                            this.prepare_preview(cx);
                        }
                    } else if !this.entries.is_empty() {
                        this.focused = Some(0);
                    }
                } else {
                    this.focused = if this.entries.is_empty() {
                        None
                    } else {
                        Some(0)
                    };
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn content_width(&self, window: &Window) -> f32 {
        let width: f32 = window.viewport_size().width.into();
        (width - self.sidebar_width(window)).max(200.0)
    }

    fn layout(&self, window: &Window) -> (usize, f32) {
        density::layout(self.content_width(window), self.tile_size)
    }

    fn columns(&self, window: &Window) -> usize {
        self.layout(window).0
    }

    /// `⌘↑`: on the Stage it closes the Stage first, as Esc does (D18).
    fn go_up(&mut self, _: &GoUp, _: &mut Window, cx: &mut Context<Self>) {
        self.close_stage(cx);
        self.go_parent(cx);
    }

    fn open_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        self.close_video(VideoClose::Leave);
        self.focused = Some(index);
        // Opening is not selecting: a leftover check would outlive the viewer
        // and become the target of the next trash or move.
        self.checked.clear();
        self.anchor = Some(index);
        match entry {
            Entry::Folder(folder) if folder.package => {
                self.selected = None;
                cx.open_with_system(&folder.path);
            }
            Entry::Folder(folder) => {
                self.selected = None;
                self.stop_slideshow();
                self.navigate(folder.path, None, cx);
            }
            Entry::Media(item) => match item.kind {
                MediaKind::Image => {
                    self.selected = Some(index);
                    self.viewer.peek = false;
                    self.viewer.reset_view();
                    self.prepare_preview(cx);
                    cx.notify();
                }
                MediaKind::Video => {
                    if video::opens_inline(item.kind, self.prefs.video_inline) {
                        self.selected = Some(index);
                        self.viewer.peek = false;
                        self.viewer.reset_view();
                        self.prepare_preview(cx);
                        cx.notify();
                    } else {
                        self.selected = None;
                        self.reset_viewer(cx);
                        self.stop_slideshow();
                        cx.open_with_system(&item.path);
                        cx.notify();
                    }
                }
            },
        }
    }

    fn reset_viewer(&mut self, cx: &mut Context<Self>) {
        self.dispose_video();
        self.preview_gen += 1;
        self.viewer.clear_preview_assets(cx);
        self.viewer = ViewerState::default();
        self.grid_focus = None;
    }

    fn close_viewer(&mut self, _: &CloseViewer, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcuts_open {
            self.close_shortcuts(cx);
            return;
        }
        if self.about_open {
            self.close_about(cx);
            return;
        }
        if self.context.take().is_some() {
            cx.notify();
            return;
        }
        if self.collision.is_some() {
            self.cancel_collision(cx);
            return;
        }
        if self.browse.menu.is_some() {
            self.close_browse_menu(cx);
            return;
        }
        if self.close_video_menus(cx) {
            return;
        }
        if matches!(self.clip, Some(Clip::Cut(_))) {
            self.clip = None;
            cx.notify();
            return;
        }
        if self.selected.is_some() && window.is_fullscreen() {
            window.toggle_fullscreen();
            cx.notify();
            return;
        }
        if !self.close_stage(cx) {
            self.collapse_selection(cx);
        }
    }

    /// Leave the Stage for Browse, landing on the tile it showed (its
    /// position is kept). The next open of any video starts from the top.
    /// False if the Stage wasn't open.
    fn close_stage(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.close_video(VideoClose::Leave);
        self.reset_video_visit();
        self.reset_viewer(cx);
        self.selected = None;
        self.stop_slideshow();
        self.notify_playhead(cx);
        cx.notify();
        true
    }

    fn open_focused(&mut self, _: &OpenFocused, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            if self.viewer.peek {
                self.viewer.peek = false;
                cx.notify();
            }
            return;
        }
        if let Some(i) = self.focused {
            self.open_entry(i, cx);
        }
    }

    fn open_peek(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Entry::Media(item)) = self.entries.get(index).cloned() else {
            return;
        };
        if item.kind != MediaKind::Image {
            self.open_entry(index, cx);
            return;
        }
        self.dispose_video();
        self.focused = Some(index);
        self.selected = Some(index);
        self.viewer.peek = true;
        self.viewer.reset_view();
        self.prepare_preview(cx);
        cx.notify();
    }

    fn move_focus(&mut self, delta: isize, wrap: bool, cx: &mut Context<Self>) {
        let vis = self.visible_indices();
        if self.selected.is_some() || vis.is_empty() {
            return;
        }
        let cur = self
            .focused
            .and_then(|f| vis.iter().position(|&i| i == f))
            .unwrap_or(0) as isize;
        let len = vis.len() as isize;
        let next = if wrap {
            (cur + delta).rem_euclid(len)
        } else {
            (cur + delta).clamp(0, len - 1)
        };
        let index = vis[next as usize];
        // Plain arrow movement replaces the selection, as in Finder, so item
        // actions never hit a tile the user has moved away from.
        self.checked.clear();
        self.focused = Some(index);
        self.anchor = Some(index);
        self.grid_focus = None;
        cx.notify();
    }

    fn on_move_left(&mut self, _: &MoveLeft, _window: &mut Window, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() {
            return;
        }
        if self.selected.is_some() {
            self.step_image(-1, cx);
        } else {
            self.move_focus(-1, true, cx);
        }
    }

    fn on_move_right(&mut self, _: &MoveRight, _window: &mut Window, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() {
            return;
        }
        if self.selected.is_some() {
            self.step_image(1, cx);
        } else {
            self.move_focus(1, true, cx);
        }
    }

    fn on_move_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_video_path().is_some() {
            self.change_video_volume(0.05, cx);
            return;
        }
        if self.selected.is_some() {
            return;
        }
        let cols = self.columns(window) as isize;
        self.move_focus(-cols, false, cx);
    }

    fn on_move_down(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_video_path().is_some() {
            self.change_video_volume(-0.05, cx);
            return;
        }
        if self.selected.is_some() {
            return;
        }
        let cols = self.columns(window) as isize;
        self.move_focus(cols, false, cx);
    }

    fn next_item(&mut self, _: &NextItem, _: &mut Window, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() {
            return;
        }
        if self.viewer.peek {
            self.selected = None;
            self.reset_viewer(cx);
            self.stop_slideshow();
            cx.notify();
            return;
        }
        if let Some(i) = self.selected {
            if self.is_animated_at(i) {
                self.viewer.anim_paused = !self.viewer.anim_paused;
                cx.notify();
                return;
            }
            if self.is_video_at(i) {
                self.toggle_video_playback(cx);
                return;
            }
            self.step_image(1, cx);
        } else if let Some(i) = self.focused {
            self.open_peek(i, cx);
        }
    }

    fn prev_item(&mut self, _: &PrevItem, _: &mut Window, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() {
            return;
        }
        if self.selected.is_some() {
            self.step_image(-1, cx);
        }
    }

    fn next_media_index(&self, step: isize) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        let start = match self.selected {
            Some(i) => i as isize + step,
            None => self.focused.unwrap_or(0) as isize,
        };
        let len = self.entries.len() as isize;
        let mut i = start.rem_euclid(len);
        for _ in 0..self.entries.len() {
            let idx = i as usize;
            if matches!(&self.entries[idx], Entry::Media(_))
                && self.entry_visible(&self.entries[idx])
            {
                return Some(idx);
            }
            i = (i + step).rem_euclid(len);
        }
        None
    }

    fn step_image(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(index) = self.next_media_index(step) else {
            return;
        };
        let peek = self.viewer.peek;
        self.open_entry(index, cx);
        if peek && self.selected.is_some() && !self.is_video_at(index) {
            self.viewer.peek = true;
        }
    }

    fn open_folder_action(&mut self, _: &OpenFolder, _: &mut Window, cx: &mut Context<Self>) {
        self.pick_folder(cx);
    }

    pub(crate) fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Folder".into()),
        });

        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.switch_library(folder, cx);
            })
            .ok();
        })
        .detach();
    }

    fn set_tile_size(&mut self, size: f32, cx: &mut Context<Self>) {
        // Grid keys do nothing on the Stage or first-launch screen.
        if self.selected.is_some() || self.first_launch() {
            return;
        }
        let size = size.max(density::MIN_TILE);
        if (self.tile_size - size).abs() > f32::EPSILON {
            self.tile_size = size;
            self.prefs.tile_size = size;
            self.prefs.save();
            cx.notify();
        }
    }

    pub(crate) fn can_grid_zoom_in(&self, window: &Window) -> bool {
        density::step_zoom(self.content_width(window), self.tile_size, true).is_some()
    }

    pub(crate) fn can_grid_zoom_out(&self, window: &Window) -> bool {
        density::step_zoom(self.content_width(window), self.tile_size, false).is_some()
    }

    pub(crate) fn step_grid_zoom(
        &mut self,
        zoom_in: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_some() || self.first_launch() {
            return;
        }
        if let Some(next) = density::step_zoom(self.content_width(window), self.tile_size, zoom_in)
        {
            self.set_tile_size(next, cx);
        }
    }

    pub(crate) fn grid_zoom_in(
        &mut self,
        _: &GridZoomIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_grid_zoom(true, window, cx);
    }

    pub(crate) fn grid_zoom_out(
        &mut self,
        _: &GridZoomOut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_grid_zoom(false, window, cx);
    }

    fn grid_zoom_reset(&mut self, _: &GridZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        self.set_tile_size(density::DEFAULT_TILE, cx);
    }

    fn density_small(&mut self, _: &DensitySmall, _: &mut Window, cx: &mut Context<Self>) {
        self.set_tile_size(density::PRESET_SMALL, cx);
    }
    fn density_medium(&mut self, _: &DensityMedium, _: &mut Window, cx: &mut Context<Self>) {
        self.set_tile_size(density::PRESET_MEDIUM, cx);
    }
    fn density_large(&mut self, _: &DensityLarge, _: &mut Window, cx: &mut Context<Self>) {
        self.set_tile_size(density::PRESET_LARGE, cx);
    }

    fn toggle_flat(&mut self, _: &ToggleFlat, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            return;
        }
        self.prefs.flat_mode = !self.prefs.flat_mode;
        self.prefs.save();
        let folder = self.folder.clone();
        self.begin_load(folder, cx);
    }

    /// File › Pin Folder: pin or unpin the folder in view.
    fn toggle_saved(&mut self, _: &ToggleSaved, _: &mut Window, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        if self.prefs.is_saved(&folder) {
            self.unpin(&folder, cx);
        } else {
            self.prefs.saved.push(folder);
            self.prefs.save();
            self.refresh_places(cx);
            cx.notify();
        }
    }

    fn stop_slideshow(&mut self) {
        self.slideshow = false;
        self.slideshow_gen += 1;
    }

    fn toggle_slideshow(&mut self, _: &ToggleSlideshow, _: &mut Window, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() {
            return;
        }
        if self.slideshow {
            self.stop_slideshow();
            cx.notify();
            return;
        }
        if self.selected_video_path().is_some() {
            return;
        }
        if self.selected.is_none() {
            let visible = self.visible_indices();
            let start = self.focused.unwrap_or(0);
            let photo = visible
                .iter()
                .copied()
                .filter(|&i| i >= start)
                .chain(visible.iter().copied().filter(|&i| i < start))
                .find(|&i| video::slideshow_eligible(&self.entries[i]));
            if let Some(index) = photo {
                self.open_entry(index, cx);
            }
        }
        if self.selected.is_none() || self.selected_video_path().is_some() {
            return;
        }
        self.slideshow = true;
        self.slideshow_gen += 1;
        let gen = self.slideshow_gen;
        cx.notify();

        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let cont = this
                .update(cx, |this, cx| {
                    if !this.slideshow || this.slideshow_gen != gen {
                        return false;
                    }
                    if crate::app::is_hidden() {
                        this.hide_playback(cx);
                        return false;
                    }
                    let photo_next = this
                        .next_media_index(1)
                        .is_some_and(|i| video::slideshow_eligible(&this.entries[i]));
                    if !photo_next {
                        this.stop_slideshow();
                        cx.notify();
                        return false;
                    }
                    this.step_image(1, cx);
                    this.slideshow && this.slideshow_gen == gen
                })
                .unwrap_or(false);
            if !cont {
                break;
            }
        })
        .detach();
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn on_pinch(
        &mut self,
        event: crate::app::pinch::PinchEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.shortcuts_open
            || self.about_open
            || self.search_open
            || self.name_kind.is_some()
            || self.collision.is_some()
            || self.context.is_some()
            || self.browse.menu.is_some()
        {
            self.grid_pinch.reset();
            return;
        }
        if self.selected.is_some() {
            self.grid_pinch.reset();
            match event {
                crate::app::pinch::PinchEvent::Magnify {
                    delta,
                    position,
                    ended,
                    ..
                } => self.on_viewer_pinch(delta, ended, position, cx),
                crate::app::pinch::PinchEvent::SmartMagnify { position } => {
                    self.on_viewer_smart_magnify(position, cx);
                }
            }
            return;
        }
        if let crate::app::pinch::PinchEvent::Magnify {
            delta,
            began,
            ended,
            ..
        } = event
        {
            let steps = self.grid_pinch.feed(delta, began, ended);
            for _ in 0..steps.unsigned_abs() {
                self.step_grid_zoom(steps > 0, window, cx);
            }
        }
    }

    fn reset_zoom(&mut self, _: &ResetZoom, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() && self.selected_video_path().is_none() {
            self.viewer.reset_view();
            self.viewer.mode = viewer::ViewMode::Fit;
            cx.notify();
        }
    }

    pub(super) fn jump_to_image(&mut self, index: usize, cx: &mut Context<Self>) {
        if !matches!(self.entries.get(index), Some(Entry::Media(_))) {
            return;
        }
        self.open_entry(index, cx);
    }

    pub(super) fn toggle_fullscreen(
        &mut self,
        _: &ToggleFullscreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_none() {
            return;
        }
        window.toggle_fullscreen();
        cx.notify();
    }

    fn set_view_mode(&mut self, mode: viewer::ViewMode, cx: &mut Context<Self>) {
        if self.selected.is_none() || self.selected_video_path().is_some() {
            return;
        }
        self.viewer.mode = mode;
        self.viewer.reset_view();
        cx.notify();
    }

    pub(super) fn view_fit(&mut self, _: &ViewFit, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view_mode(viewer::ViewMode::Fit, cx);
    }
    pub(super) fn view_fill(&mut self, _: &ViewFill, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view_mode(viewer::ViewMode::Fill, cx);
    }
    pub(super) fn view_actual(&mut self, _: &ViewActual, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view_mode(viewer::ViewMode::Actual, cx);
    }

    pub(super) fn rotate_left(&mut self, _: &RotateLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.rotate_selected(false, cx);
    }
    pub(super) fn rotate_right(&mut self, _: &RotateRight, _: &mut Window, cx: &mut Context<Self>) {
        self.rotate_selected(true, cx);
    }

    fn rotate_selected(&mut self, clockwise: bool, cx: &mut Context<Self>) {
        let Some(i) = self.selected else {
            return;
        };
        let Some(Entry::Media(item)) = self.entries.get(i) else {
            return;
        };
        if item.kind != MediaKind::Image {
            return;
        }
        let path = item.path.clone();
        let Ok(img) = image::open(&path) else {
            self.show_toast("Could not rotate that file.", None, cx);
            return;
        };
        let out = if clockwise {
            img.rotate90()
        } else {
            img.rotate270()
        };
        if out.save(&path).is_err() {
            self.show_toast("Could not rotate that file.", None, cx);
            return;
        }
        self.reload_listing(self.folder.clone(), path, true, cx);
    }

    pub(crate) fn entry_visible(&self, entry: &Entry) -> bool {
        match self.filter {
            Filter::All => true,
            Filter::Images => matches!(entry, Entry::Media(m) if m.kind == MediaKind::Image),
            Filter::Videos => matches!(entry, Entry::Media(m) if m.kind == MediaKind::Video),
            Filter::Favorites => {
                matches!(entry, Entry::Media(m) if self.prefs.is_favorite(&m.path))
            }
        }
    }

    fn visible_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| self.entry_visible(e).then_some(i))
            .collect()
    }

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.grid_focus = None;
        let vis = self.visible_indices();
        if let Some(f) = self.focused {
            if !vis.contains(&f) {
                self.focused = vis.first().copied();
            }
        }
        if let Some(s) = self.selected {
            if !vis.contains(&s) {
                self.close_video(VideoClose::Leave);
                self.reset_viewer(cx);
                self.selected = None;
                self.stop_slideshow();
            }
        }
        self.checked.retain(|i| vis.contains(i));
        if let Some(a) = self.anchor {
            if !vis.contains(&a) {
                self.anchor = self.focused;
            }
        }
        cx.notify();
    }

    fn filter_all(&mut self, _: &FilterAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            return;
        }
        self.set_filter(Filter::All, cx);
    }
    fn filter_images(&mut self, _: &FilterImages, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_video_path().is_some() {
            return;
        }
        if self.selected.is_some() && !self.viewer.peek {
            self.viewer.exif = !self.viewer.exif;
            cx.notify();
            return;
        }
        self.set_filter(Filter::Images, cx);
    }
    fn filter_videos(&mut self, _: &FilterVideos, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            return;
        }
        self.set_filter(Filter::Videos, cx);
    }
    fn filter_favorites(&mut self, _: &FilterFavorites, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            return;
        }
        self.set_filter(Filter::Favorites, cx);
    }

    fn is_animated_at(&self, index: usize) -> bool {
        matches!(
            self.entries.get(index),
            Some(Entry::Media(m)) if m.kind == MediaKind::Image && crate::media::is_animated(&m.path)
        )
    }

    fn is_video_at(&self, index: usize) -> bool {
        matches!(
            self.entries.get(index),
            Some(Entry::Media(m)) if m.kind == MediaKind::Video
        )
    }

    pub(super) fn play_in_system(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.selected.and_then(|i| match self.entries.get(i) {
            Some(Entry::Media(m)) if m.kind == MediaKind::Video => Some(m.path.clone()),
            _ => None,
        }) else {
            return;
        };
        self.close_video(VideoClose::Suspend);
        self.stop_slideshow();
        cx.open_with_system(&path);
        cx.notify();
    }

    pub(super) fn cycle_theme(&mut self, _: &CycleTheme, _: &mut Window, cx: &mut Context<Self>) {
        self.prefs.cycle_theme();
        cx.notify();
    }

    pub(super) fn toggle_video_pref(
        &mut self,
        _: &ToggleVideoPref,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.video_inline = !self.prefs.video_inline;
        self.prefs.save();
        if !self.prefs.video_inline && self.selected_video_path().is_some() {
            self.close_video(VideoClose::Leave);
            self.selected = None;
            self.reset_viewer(cx);
            self.stop_slideshow();
        }
        cx.notify();
    }

    fn search_hits(&self) -> Vec<usize> {
        let q = self.search_query.to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                if !self.entry_visible(e) {
                    return None;
                }
                e.name().to_lowercase().contains(&q).then_some(i)
            })
            .collect()
    }

    fn toggle_search(&mut self, _: &ToggleSearch, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            self.close_search(&CloseSearch, window, cx);
            return;
        }
        self.browse.menu = None;
        self.search_open = true;
        self.search_query.clear();
        self.search_choice = 0;
        self.search_focus.focus(window);
        cx.notify();
    }

    fn close_search(&mut self, _: &CloseSearch, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search_open {
            return;
        }
        self.search_open = false;
        self.search_query.clear();
        self.search_choice = 0;
        self.focus_handle.focus(window);
        cx.notify();
    }

    fn confirm_search(&mut self, _: &ConfirmSearch, window: &mut Window, cx: &mut Context<Self>) {
        let hits = self.search_hits();
        let Some(&index) = hits.get(self.search_choice) else {
            self.close_search(&CloseSearch, window, cx);
            return;
        };
        self.close_search(&CloseSearch, window, cx);
        self.open_entry(index, cx);
    }

    fn on_search_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.search_open {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "backspace" {
            self.search_query.pop();
            self.search_choice = 0;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key == "up" {
            self.search_choice = self.search_choice.saturating_sub(1);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key == "down" {
            let last = self.search_hits().len().saturating_sub(1);
            self.search_choice = (self.search_choice + 1).min(last);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if let Some(ch) = event.keystroke.key_char.as_deref() {
            if ch.chars().all(|c| !c.is_control()) && !event.keystroke.modifiers.control {
                self.search_query.push_str(ch);
                self.search_choice = 0;
                cx.notify();
                cx.stop_propagation();
            }
        }
        let _ = window;
    }

    pub(crate) fn entry_path(&self, i: usize) -> Option<PathBuf> {
        self.entries.get(i).map(|e| e.path().to_path_buf())
    }

    fn action_paths(&self) -> Vec<PathBuf> {
        action_targets(self.selected, &self.checked, self.focused)
            .into_iter()
            .filter_map(|i| self.entry_path(i))
            .collect()
    }

    /// The one path Reveal in Finder shows. Unlike `action_targets`, it
    /// prefers the focused item when it sits inside the selection, so Finder
    /// lands on what the user is looking at.
    fn reveal_target(&self) -> PathBuf {
        if let Some(path) = self.selected.and_then(|i| self.entry_path(i)) {
            return path;
        }
        if !self.checked.is_empty() {
            if let Some(path) = self
                .focused
                .filter(|f| self.checked.contains(f))
                .and_then(|f| self.entry_path(f))
            {
                return path;
            }
            if let Some(path) = self.checked.iter().find_map(|&i| self.entry_path(i)) {
                return path;
            }
        }
        if let Some(path) = self.focused.and_then(|i| self.entry_path(i)) {
            return path;
        }
        self.folder.clone()
    }

    fn reveal_in_finder(&mut self, _: &RevealInFinder, _: &mut Window, cx: &mut Context<Self>) {
        cx.reveal_path(&self.reveal_target());
    }

    fn copy_path(&mut self, _: &CopyPath, _: &mut Window, cx: &mut Context<Self>) {
        let paths = self.action_paths();
        if paths.is_empty() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                self.folder.display().to_string(),
            ));
            return;
        }
        let text = paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        let done = match paths.len() {
            1 => "Copied path".to_string(),
            n => format!("Copied {n} paths"),
        };
        self.show_toast(done, None, cx);
    }

    fn entry_file_name(entry: &Entry) -> String {
        entry
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string()
    }

    fn open_name(&mut self, kind: NameKind, window: &mut Window, cx: &mut Context<Self>) {
        self.context = None;
        self.search_open = false;
        self.search_query.clear();
        self.search_choice = 0;
        self.name_query = match &kind {
            NameKind::NewFolder | NameKind::NewFolderIn(_) => String::new(),
            NameKind::Rename(index) => self
                .entries
                .get(*index)
                .map(Self::entry_file_name)
                .unwrap_or_default(),
        };
        self.name_error = None;
        self.name_kind = Some(kind);
        self.name_focus.focus(window);
        cx.notify();
    }

    fn close_name(&mut self, _: &CloseName, window: &mut Window, cx: &mut Context<Self>) {
        if self.name_kind.take().is_none() {
            return;
        }
        self.name_query.clear();
        self.name_error = None;
        self.focus_handle.focus(window);
        cx.notify();
    }

    fn new_folder(&mut self, _: &NewFolder, window: &mut Window, cx: &mut Context<Self>) {
        if self.prefs.flat_mode || self.name_kind.is_some() {
            return;
        }
        self.open_name(NameKind::NewFolder, window, cx);
    }

    fn rename_focused(&mut self, _: &RenameFocused, window: &mut Window, cx: &mut Context<Self>) {
        if self.name_kind.is_some() {
            return;
        }
        let Some(index) = self.selected.or(self.focused) else {
            return;
        };
        if self.entries.get(index).is_none() {
            return;
        }
        self.open_name(NameKind::Rename(index), window, cx);
    }

    fn confirm_name(&mut self, _: &ConfirmName, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.name_kind.clone() else {
            return;
        };
        let name = self.name_query.clone();
        self.dispose_video();
        self.stop_slideshow();
        let result = match kind {
            NameKind::NewFolder => {
                if self.prefs.flat_mode {
                    self.close_name(&CloseName, window, cx);
                    return;
                }
                create_folder(&self.folder, &name, &self.root)
                    .map(|path| (self.folder.clone(), path, false))
            }
            NameKind::NewFolderIn(parent) => {
                create_folder(&parent, &name, &self.root).map(|path| (parent, path, false))
            }
            NameKind::Rename(index) => {
                let Some(from) = self.entries.get(index).map(|e| e.path().to_path_buf()) else {
                    self.close_name(&CloseName, window, cx);
                    return;
                };
                let open = self.selected == Some(index);
                self.close_name(&CloseName, window, cx);
                self.begin_rename_with_collision(from, name, open, cx);
                return;
            }
        };
        match result {
            Ok((folder, focus, open)) => {
                self.close_name(&CloseName, window, cx);
                self.reload_listing(folder, focus, open, cx);
            }
            Err(err) => {
                self.name_error = Some(err.as_str().to_string());
                cx.notify();
            }
        }
    }

    fn on_name_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.name_kind.is_none() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "backspace" {
            self.name_query.pop();
            self.name_error = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if let Some(ch) = event.keystroke.key_char.as_deref() {
            if ch.chars().all(|c| !c.is_control()) && !event.keystroke.modifiers.control {
                self.name_query.push_str(ch);
                self.name_error = None;
                cx.notify();
                cx.stop_propagation();
            }
        }
        let _ = window;
    }

    fn open_tile_menu(&mut self, index: usize, pos: Point<Pixels>, cx: &mut Context<Self>) {
        if self.selected.is_some() || self.name_kind.is_some() || self.search_open {
            return;
        }
        if !self.checked.contains(&index) {
            self.checked.clear();
            self.checked.insert(index);
            self.anchor = Some(index);
        }
        self.focused = Some(index);
        self.context = Some(TileMenu { index, pos });
        cx.notify();
    }

    fn dismiss_context(&mut self, cx: &mut Context<Self>) {
        if self.context.take().is_some() {
            cx.notify();
        }
    }

    fn context_open(&mut self, index: usize, cx: &mut Context<Self>) {
        self.context = None;
        self.open_entry(index, cx);
    }

    fn context_rename(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.context = None;
        self.open_name(NameKind::Rename(index), window, cx);
    }

    fn context_new_folder(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Entry::Folder(folder)) = self.entries.get(index).cloned() else {
            self.dismiss_context(cx);
            return;
        };
        self.context = None;
        self.open_name(NameKind::NewFolderIn(folder.path), window, cx);
    }
}

/// Indices that item actions (trash, move, copy, cut, duplicate) apply to:
/// the item open in the viewer, else the explicit selection, else the focus.
fn action_targets(
    open: Option<usize>,
    checked: &BTreeSet<usize>,
    focused: Option<usize>,
) -> Vec<usize> {
    match open {
        Some(i) => vec![i],
        None if !checked.is_empty() => checked.iter().copied().collect(),
        None => focused.into_iter().collect(),
    }
}

pub(crate) fn range_select(visible: &[usize], anchor: usize, to: usize) -> Vec<usize> {
    let a = visible.iter().position(|&i| i == anchor).unwrap_or(0);
    let b = visible.iter().position(|&i| i == to).unwrap_or(0);
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    visible[lo..=hi].to_vec()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{action_targets, range_select, ReloadOpen};
    use crate::media::MediaKind;

    #[test]
    fn item_actions_target_the_open_item_then_the_selection_then_focus() {
        let checked: BTreeSet<usize> = [1, 4].into_iter().collect();
        let none = BTreeSet::new();
        assert_eq!(action_targets(Some(7), &checked, Some(4)), vec![7]);
        assert_eq!(action_targets(None, &checked, Some(9)), vec![1, 4]);
        assert_eq!(action_targets(None, &none, Some(9)), vec![9]);
        assert!(action_targets(None, &none, None).is_empty());
    }

    #[test]
    fn reloads_only_restore_inline_media() {
        assert!(!ReloadOpen::RestoreViewer.allows(MediaKind::Video, false));
        assert!(ReloadOpen::RestoreViewer.allows(MediaKind::Video, true));
        for video_inline in [false, true] {
            assert!(ReloadOpen::RestoreViewer.allows(MediaKind::Image, video_inline));
            assert!(!ReloadOpen::FocusOnly.allows(MediaKind::Video, video_inline));
            assert!(!ReloadOpen::FocusOnly.allows(MediaKind::Image, video_inline));
        }
    }

    #[test]
    fn shift_range_follows_visible_order() {
        let vis = [0, 2, 5, 8];
        assert_eq!(range_select(&vis, 2, 8), vec![2, 5, 8]);
        assert_eq!(range_select(&vis, 8, 0), vec![0, 2, 5, 8]);
        assert_eq!(range_select(&vis, 5, 5), vec![5]);
    }
}
