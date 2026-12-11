//! The 52 pt Browse titlebar: back/forward, the breadcrumb, the count, and
//! the existing filter chips and search entry (2a-2 reworks those two).

use gpui::{div, prelude::*, px, rgba, AnyElement, Context, MouseButton, MouseDownEvent, Window};

use crate::gallery::{Filter, Gallery, HistoryBack, HistoryForward, ToggleSearch, ToggleSidebar};
use crate::media::{Entry, FolderCount, MediaKind};
use crate::ui::{icon, icon_button, text_tooltip, Icon, Theme, TITLEBAR_H};

use super::summary::{count_label, recursive_tip};

/// Room for the traffic lights when the titlebar starts at the window edge.
const LIGHTS_W: f32 = 78.0;

/// Window drag and double-click zoom for empty titlebar space.
pub(crate) fn drag_region(event: &MouseDownEvent, window: &mut Window) {
    if event.click_count >= 2 {
        window.titlebar_double_click();
    } else {
        window.start_window_move();
    }
}

impl Gallery {
    /// This folder's own media counts, from the listing (instant, D51).
    pub(super) fn own_count(&self) -> FolderCount {
        let mut own = FolderCount::default();
        for entry in &self.entries {
            if let Entry::Media(m) = entry {
                own.media += 1;
                if m.kind == MediaKind::Video {
                    own.videos += 1;
                }
            }
        }
        own
    }

    pub(crate) fn render_titlebar(
        &self,
        sidebar_shown: bool,
        shown: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = Theme::current();
        let first_launch = !self.prefs.seen_open;
        let has_subfolders = self.entries.iter().any(|e| matches!(e, Entry::Folder(_)));
        let count = (!self.loading && !first_launch).then(|| {
            let label = count_label(self.own_count(), self.filter, shown);
            div()
                .id("count")
                .ml(px(8.))
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(rgba(t.tx3))
                .whitespace_nowrap()
                .when(has_subfolders, |s| {
                    s.tooltip(text_tooltip(recursive_tip(
                        self.browse.counts.get(&self.folder),
                    )))
                })
                .child(label)
        });

        div()
            .id("titlebar")
            .h(px(TITLEBAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(if sidebar_shown { 10. } else { LIGHTS_W }))
            .pr(px(12.))
            .border_b_1()
            .border_color(rgba(t.line))
            .bg(gpui::rgb(t.bg))
            .on_mouse_down(MouseButton::Left, |e, window, _| drag_region(e, window))
            .when(!sidebar_shown, |s| {
                s.child(
                    icon_button("tb-sidebar", Icon::Sidebar, true, "Show Sidebar ⌃⌘S")
                        .mr(px(4.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_sidebar(&ToggleSidebar, window, cx)
                        })),
                )
            })
            .when(first_launch, |s| {
                s.child(
                    div()
                        .ml(px(4.))
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("rusty"),
                )
            })
            .when(!first_launch, |s| {
                s.child(
                    icon_button("back", Icon::ChevronLeft, self.can_go_back(), "Back ⌘[")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.history_back(&HistoryBack, window, cx)
                        })),
                )
                .child(
                    icon_button(
                        "forward",
                        Icon::ChevronRight,
                        self.can_go_forward(),
                        "Forward ⌘]",
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.history_forward(&HistoryForward, window, cx)
                    })),
                )
                .child(self.render_crumbs(cx))
                .children(count)
            })
            .child(div().flex_1().min_w(px(8.)).h_full())
            .when(!first_launch, |s| {
                s.child(self.render_chips(cx))
                    .child(self.render_search_entry(cx))
            })
    }

    fn render_chips(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::current();
        let chip = |id: &'static str, label: &'static str, glyph: Option<Icon>, filter: Filter| {
            let on = self.filter == filter;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(9.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .whitespace_nowrap()
                .cursor_pointer()
                .when(on, |s| {
                    s.bg(rgba(t.raise)).text_color(rgba(t.tx)).shadow_sm()
                })
                .when(!on, |s| {
                    s.text_color(rgba(t.tx2))
                        .hover(|s| s.text_color(rgba(t.tx)))
                })
                .children(glyph.map(|g| icon(g, 12., if on { rgba(t.tx) } else { rgba(t.tx2) })))
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| this.set_filter(filter, cx)))
        };
        div()
            .flex()
            .flex_shrink_0()
            .p(px(2.))
            .gap(px(1.))
            .mr(px(6.))
            .rounded(px(8.))
            .bg(rgba(t.hover))
            .border_1()
            .border_color(rgba(t.line))
            .child(chip("chip-all", "All", None, Filter::All))
            .child(chip(
                "chip-photos",
                "Photos",
                Some(Icon::Image),
                Filter::Images,
            ))
            .child(chip(
                "chip-videos",
                "Videos",
                Some(Icon::Video),
                Filter::Videos,
            ))
            .child(chip(
                "chip-starred",
                "Starred",
                Some(Icon::Star),
                Filter::Favorites,
            ))
            .into_any_element()
    }

    /// Opens today's search overlay; 2a-2 replaces it with the inline field.
    fn render_search_entry(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::current();
        let name = self
            .folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        div()
            .id("search-entry")
            .w(px(200.))
            .h(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(8.))
            .pr(px(5.))
            .rounded(px(7.))
            .bg(rgba(t.field))
            .border_1()
            .border_color(rgba(t.line2))
            .text_size(px(12.5))
            .text_color(rgba(t.tx3))
            .cursor_text()
            .child(icon(Icon::Search, 13., rgba(t.tx3)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(format!("Search {name}")),
            )
            .child(
                div()
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgba(t.line2))
                    .text_size(px(10.5))
                    .child("⌘K"),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(
                cx.listener(|this, _, window, cx| this.toggle_search(&ToggleSearch, window, cx)),
            )
            .into_any_element()
    }
}
