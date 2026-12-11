//! The first-launch screen (J1, D47): before any library is chosen, Browse
//! lists nothing and offers a drop zone, Open Folder… and four starting places.

use std::path::PathBuf;

use gpui::{div, prelude::*, px, rgba, AnyElement, Context};

use crate::gallery::Gallery;
use crate::ui::{icon, Icon, Theme};

/// `~/Pictures`, `~/Movies`, `~/Desktop`, `~/Downloads`: label, glyph, folder.
fn starting_places() -> Vec<(&'static str, Icon, PathBuf)> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    [
        ("Pictures", Icon::Image),
        ("Movies", Icon::Video),
        ("Desktop", Icon::Folder),
        ("Downloads", Icon::Folder),
    ]
    .into_iter()
    .map(|(name, glyph)| (name, glyph, home.join(name)))
    .filter(|(_, _, path)| path.is_dir())
    .collect()
}

impl Gallery {
    /// The body shown instead of the grid until a folder is opened.
    pub(crate) fn render_first_launch(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::current();
        let drop_zone = div()
            .w(px(560.))
            .max_w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .px(px(32.))
            .py(px(44.))
            .rounded(px(14.))
            .border_1()
            .border_dashed()
            .border_color(rgba(t.line2))
            .bg(rgba(t.hover))
            .child(
                div()
                    .size(px(64.))
                    .mb(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.))
                    .bg(rgba(t.selbg))
                    .child(icon(Icon::Folder, 30., rgba(t.sel))),
            )
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgba(t.tx))
                    .child("Drop a folder of photos or videos"),
            )
            .child(
                div()
                    .max_w(px(420.))
                    .text_center()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(rgba(t.tx2))
                    .child(
                        "It opens right here. Nothing is imported or copied, \
                         and your folders stay as they are.",
                    ),
            )
            .child(
                div()
                    .id("first-open")
                    .mt(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(16.))
                    .py(px(7.))
                    .rounded(px(7.))
                    .bg(rgba(t.sel))
                    .text_color(gpui::white())
                    .text_size(px(13.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .child("Open Folder…")
                    .child(
                        div()
                            .px(px(5.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgba(0xffffff66))
                            .text_size(px(10.5))
                            .child("⌘O"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx))),
            );

        let picks = starting_places()
            .into_iter()
            .enumerate()
            .map(|(i, (name, glyph, path))| {
                div()
                    .id(("first-place", i))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgba(t.line2))
                    .bg(rgba(t.panel))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(t.rowsel)))
                    .text_size(px(13.))
                    .child(icon(glyph, 15., rgba(t.sel)))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(t.tx))
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(t.tx3))
                            .child(format!("~/{name}")),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.switch_library(path.clone(), cx);
                    }))
            });

        div()
            .id("first-launch")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(28.))
            .px(px(24.))
            .child(drop_zone)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .mr(px(4.))
                            .text_size(px(12.5))
                            .text_color(rgba(t.tx3))
                            .child("Or start with"),
                    )
                    .children(picks),
            )
            .into_any_element()
    }
}
