//! The Browse sidebar (D2, D3, D6): the library row and switcher, the lazy
//! folder tree, Pinned, and the footer. Docked, 180–360 pt wide by dragging
//! its edge, toggled with the titlebar button, `⌃⌘S` or `Tab`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui::{
    div, prelude::*, px, rgba, AnyElement, Context, CursorStyle, ExternalPaths, MouseButton,
    MouseDownEvent, MouseMoveEvent, Window,
};

use crate::media::FolderCount;
use crate::ui::{
    icon, icon_button, Icon, Theme, SIDEBAR_AUTOHIDE, SIDEBAR_MAX, SIDEBAR_MIN, SIDEBAR_W,
    TITLEBAR_H,
};

use super::browse::{drag_region, BrowseMenu};
use super::{Gallery, SidebarTab, ToggleShortcuts, ToggleSidebar};

mod library;
mod pins;
mod places;
mod tree;

pub(crate) use places::PlaceState;

const FOOTER_H: f32 = 44.0;

#[derive(Default)]
pub(crate) struct SidebarState {
    width: f32,
    /// The saved choice; auto-hide below 1000 pt never changes it (D2).
    hidden: bool,
    /// Shown by hand while the window is too narrow for it to dock by default.
    narrow_shown: bool,
    resizing: bool,
    /// Tree rows the user (or auto-reveal) opened.
    expanded: HashSet<PathBuf>,
    /// Sorted subfolders per listed folder; absent means not read yet.
    children: HashMap<PathBuf, Vec<PathBuf>>,
    reading: HashSet<PathBuf>,
    /// Recent libraries' last cached totals, read when the switcher opens.
    library_totals: HashMap<PathBuf, FolderCount>,
    places: HashMap<PathBuf, PlaceState>,
}

impl SidebarState {
    pub fn new(width: Option<f32>, hidden: bool) -> Self {
        Self {
            width: width.unwrap_or(SIDEBAR_W).clamp(SIDEBAR_MIN, SIDEBAR_MAX),
            hidden,
            ..Self::default()
        }
    }
}

fn narrow(window: &Window) -> bool {
    f32::from(window.viewport_size().width) < SIDEBAR_AUTOHIDE
}

impl Gallery {
    pub(crate) fn sidebar_shown(&self, window: &Window) -> bool {
        if narrow(window) {
            self.sidebar.narrow_shown
        } else {
            !self.sidebar.hidden
        }
    }

    /// Width the sidebar takes from the grid, zero when hidden.
    pub(crate) fn sidebar_width(&self, window: &Window) -> f32 {
        if self.sidebar_shown(window) {
            self.sidebar.width
        } else {
            0.0
        }
    }

    pub(crate) fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if narrow(window) {
            self.sidebar.narrow_shown = !self.sidebar.narrow_shown;
        } else {
            self.sidebar.hidden = !self.sidebar.hidden;
            self.prefs.sidebar_hidden = self.sidebar.hidden;
            self.prefs.save();
        }
        self.browse.menu = None;
        cx.notify();
    }

    /// `Tab`: toggles only in Browse with the grid focused and nothing else
    /// taking keys; under Full Keyboard Access it never toggles (D3).
    pub(crate) fn tab_sidebar(
        &mut self,
        _: &SidebarTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let busy = self.selected.is_some()
            || self.search_open
            || self.name_kind.is_some()
            || self.collision.is_some()
            || self.context.is_some()
            || self.about_open
            || self.shortcuts_open
            || self.browse.menu.is_some();
        if busy || crate::app::full_keyboard_access() {
            cx.propagate();
            return;
        }
        self.toggle_sidebar(&ToggleSidebar, window, cx);
    }

    /// Forget a hand-shown narrow sidebar once the window is wide again, so
    /// the next narrowing auto-hides as usual.
    pub(crate) fn settle_sidebar(&mut self, window: &Window) {
        if !narrow(window) {
            self.sidebar.narrow_shown = false;
        }
    }

    pub(crate) fn resize_sidebar(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.sidebar.resizing {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_sidebar_resize(cx);
            return;
        }
        let width = f32::from(event.position.x)
            .clamp(SIDEBAR_MIN, SIDEBAR_MAX)
            .round();
        if width != self.sidebar.width {
            self.sidebar.width = width;
            cx.notify();
        }
    }

    pub(crate) fn end_sidebar_resize(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.sidebar.resizing) {
            return;
        }
        self.save_sidebar_width();
        cx.notify();
    }

    fn save_sidebar_width(&mut self) {
        let width = (self.sidebar.width != SIDEBAR_W).then_some(self.sidebar.width);
        if self.prefs.sidebar_width != width {
            self.prefs.sidebar_width = width;
            self.prefs.save();
        }
    }

    pub(crate) fn render_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let width = self.sidebar.width;
        let first_launch = self.first_launch();
        let mut body: Vec<AnyElement> = Vec::new();
        if first_launch {
            body.push(self.render_first_launch_sidebar());
        } else {
            body.push(self.render_library_row(window, cx));
            body.push(self.render_tree(window, cx));
            body.push(self.render_pins(window, cx));
        }
        let menu_open = matches!(self.browse.menu, Some(BrowseMenu::Settings));

        div()
            .id("sidebar")
            .relative()
            .w(px(width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgba(t.side))
            .border_r_1()
            .border_color(rgba(t.line))
            .text_size(px(13.))
            .text_color(rgba(t.tx))
            // Finder-style: a folder dropped on the sidebar is pinned. Before
            // any library is open it falls through and opens as the library.
            .when(!first_launch, |s| {
                s.can_drop(|value, _, _| {
                    value
                        .downcast_ref::<ExternalPaths>()
                        .is_some_and(|p| p.paths().iter().any(|p| p.is_dir()))
                })
                .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(rgba(Theme::current().selbg)))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.pin_dropped(paths, cx);
                }))
            })
            .child(
                div()
                    .h(px(TITLEBAR_H - 2.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .pt(px(14.))
                    .pr(px(10.))
                    .on_mouse_down(MouseButton::Left, |e, window, _| drag_region(e, window))
                    .child(
                        icon_button("side-toggle", Icon::Sidebar, true, "Hide Sidebar ⌃⌘S")
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_sidebar(&ToggleSidebar, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .px(px(8.))
                    .pb(px(12.))
                    .children(body),
            )
            .child(
                div()
                    .h(px(FOOTER_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .px(px(8.))
                    .bg(rgba(t.side))
                    .border_t_1()
                    .border_color(rgba(t.line))
                    .child(
                        icon_button("side-settings", Icon::Gear, true, "Settings")
                            .when(menu_open, |s| s.bg(rgba(t.hover)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_browse_menu(BrowseMenu::Settings, cx)
                            })),
                    )
                    .child(
                        icon_button("side-help", Icon::Help, true, "Keyboard Shortcuts ?")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_shortcuts(&ToggleShortcuts, window, cx)
                            })),
                    ),
            )
            .child(self.render_resize_handle(cx))
            .into_any_element()
    }

    /// The trailing-edge drag handle: drag to resize, double-click for 216 pt.
    fn render_resize_handle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::current();
        let resizing = self.sidebar.resizing;
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-4.))
            .w(px(8.))
            .cursor(CursorStyle::ResizeLeftRight)
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(1.))
                    .h_full()
                    .when(resizing, |s| s.bg(rgba(t.sel)))
                    .when(!resizing, |s| s.hover(|s| s.bg(rgba(t.line2)))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        this.sidebar.width = SIDEBAR_W;
                        this.sidebar.resizing = false;
                        this.save_sidebar_width();
                    } else {
                        this.sidebar.resizing = true;
                    }
                    cx.notify();
                }),
            )
    }

    fn render_first_launch_sidebar(&self) -> AnyElement {
        let t = Theme::current();
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .pl(px(9.))
                    .text_size(px(13.5))
                    .text_color(rgba(t.tx3))
                    .child(icon(Icon::Folder, 15., rgba(t.tx3)))
                    .child("No folder open"),
            )
            .child(section_header("Pinned"))
            .child(
                div()
                    .px(px(9.))
                    .pt(px(4.))
                    .text_size(px(12.))
                    .line_height(px(17.4))
                    .text_color(rgba(t.tx3))
                    .child(
                        "Pin the folders you visit often, like Keepers or Family, \
                         to jump to them in one click.",
                    ),
            )
            .into_any_element()
    }
}

/// "Folders", "Pinned": 11 pt semibold, tertiary text (§3).
fn section_header(label: &'static str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .pt(px(16.))
        .pb(px(6.))
        .px(px(9.))
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgba(Theme::current().tx3))
        .child(label)
}

/// A pin digit badge: dashed when the pin is inert (D15).
fn digit_badge(n: usize, inert: bool, lit: bool) -> impl IntoElement {
    let t = Theme::current();
    div()
        .w(px(18.))
        .h(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .when(inert, |s| s.border_dashed().border_color(rgba(t.tx2)))
        .when(!inert, |s| s.border_color(rgba(t.line2)))
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if lit { rgba(t.tx2) } else { rgba(t.tx3) })
        .child(n.to_string())
}

/// The bg of a sidebar row: lit, hovered or plain.
fn row_base(id: impl Into<gpui::ElementId>, lit: bool) -> gpui::Stateful<gpui::Div> {
    let t = Theme::current();
    div()
        .id(id)
        .h(px(27.))
        .flex()
        .items_center()
        .gap(px(6.))
        .pr(px(9.))
        .rounded(px(6.))
        .whitespace_nowrap()
        .cursor_pointer()
        .when(lit, |s| s.bg(rgba(t.rowsel)))
        .when(!lit, |s| s.hover(|s| s.bg(rgba(t.hover))))
}
