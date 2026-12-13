//! Keyboard shortcuts sheet (D36): opened with `?` or the sidebar footer
//! button, dismissed with `Esc`, `?` or a click outside. Keycaps are read from
//! the live bindings in `app::keys` so the sheet never drifts from reality.

use gpui::{div, prelude::*, px, rgba, AnyElement, Context, MouseButton, Window};

use crate::app::keys;
use crate::ui::{icon_button, Icon, Theme};

use super::{Gallery, ToggleShortcuts};

struct ShortcutRow {
    label: &'static str,
    actions: &'static [(&'static str, &'static str)],
    extra: &'static [&'static str],
}

const fn row(label: &'static str, actions: &'static [(&'static str, &'static str)]) -> ShortcutRow {
    ShortcutRow {
        label,
        actions,
        extra: &[],
    }
}

const fn gesture_row(
    label: &'static str,
    actions: &'static [(&'static str, &'static str)],
    extra: &'static [&'static str],
) -> ShortcutRow {
    ShortcutRow {
        label,
        actions,
        extra,
    }
}

struct ShortcutGroup {
    title: &'static str,
    rows: &'static [ShortcutRow],
}

const GROUPS: &[ShortcutGroup] = &[
    ShortcutGroup {
        title: "Browse",
        rows: &[
            row(
                "Move focus",
                &[
                    ("Gallery", "MoveLeft"),
                    ("Gallery", "MoveRight"),
                    ("Gallery", "MoveUp"),
                    ("Gallery", "MoveDown"),
                ],
            ),
            row(
                "Open / quick peek",
                &[("Gallery", "OpenFocused"), ("Gallery", "NextItem")],
            ),
            row(
                "Back / forward",
                &[("Gallery", "HistoryBack"), ("Gallery", "HistoryForward")],
            ),
            row("Enclosing folder", &[("Gallery", "GoUp")]),
            row(
                "Toggle sidebar",
                &[("*", "ToggleSidebar"), ("Browse", "SidebarTab")],
            ),
            row("Search folder", &[("Gallery", "ToggleSearch")]),
            row(
                "All / Photos / Videos",
                &[
                    ("Gallery", "FilterAll"),
                    ("Gallery", "FilterImages"),
                    ("Gallery", "FilterVideos"),
                ],
            ),
            row("Starred filter", &[("Gallery", "FilterFavorites")]),
            gesture_row(
                "Grid size",
                &[
                    ("Browse", "GridZoomIn"),
                    ("Browse", "GridZoomOut"),
                    ("Browse", "GridZoomReset"),
                ],
                &["Pinch"],
            ),
            row(
                "Tile size",
                &[
                    ("Gallery", "DensitySmall"),
                    ("Gallery", "DensityMedium"),
                    ("Gallery", "DensityLarge"),
                ],
            ),
            row("Folders / flat view", &[("Gallery", "ToggleFlat")]),
            row("Select all", &[("Browse", "SelectAll")]),
            row("Open folder…", &[("Gallery", "OpenFolder")]),
            row("Move to Trash", &[("Gallery", "MoveToTrash")]),
            row("Undo", &[("Gallery", "Undo")]),
        ],
    },
    ShortcutGroup {
        title: "Viewer",
        rows: &[
            row(
                "Previous / next",
                &[("Gallery", "MoveLeft"), ("Gallery", "MoveRight")],
            ),
            row("Back to grid", &[("Gallery", "CloseViewer")]),
            row("Next / close peek", &[("Gallery", "NextItem")]),
            row("Info panel", &[("Gallery", "FilterImages")]),
            gesture_row("Zoom", &[], &["Pinch", "⌘-scroll"]),
            gesture_row("Zoom 2× / fit", &[], &["2-finger tap"]),
            gesture_row("Pan when zoomed", &[], &["Scroll", "Drag"]),
            row("Reset zoom", &[("Gallery", "ResetZoom")]),
            row(
                "Rotate left / right",
                &[("Gallery", "RotateLeft"), ("Gallery", "RotateRight")],
            ),
            row("Slideshow", &[("Gallery", "ToggleSlideshow")]),
            row(
                "Fullscreen",
                &[
                    ("Stage", "ToggleFullscreen"),
                    ("Gallery", "ToggleFullscreen"),
                ],
            ),
            row("Star / unstar", &[("Gallery", "ToggleStar")]),
            row("Rename", &[("Gallery", "RenameFocused")]),
            row("Reveal in Finder", &[("Gallery", "RevealInFinder")]),
            row("Copy path", &[("Gallery", "CopyPath")]),
        ],
    },
    ShortcutGroup {
        title: "Video",
        rows: &[
            row(
                "Play / pause",
                &[("Gallery", "NextItem"), ("Video", "VideoTogglePlayback")],
            ),
            row(
                "Previous / next item",
                &[("Video", "MoveLeft"), ("Video", "MoveRight")],
            ),
            row(
                "Back / forward 5 s",
                &[("Video", "VideoSeekBack"), ("Video", "VideoSeekForward")],
            ),
            row(
                "Back / forward 10 s",
                &[
                    ("Video", "VideoSeekBack10"),
                    ("Video", "VideoSeekForward10"),
                ],
            ),
            row(
                "Prev / next frame",
                &[("Video", "VideoFrameBack"), ("Video", "VideoFrameForward")],
            ),
            row(
                "Slower / faster",
                &[("Video", "VideoSpeedDown"), ("Video", "VideoSpeedUp")],
            ),
            row(
                "Start / end of clip",
                &[("Video", "VideoSeekStart"), ("Video", "VideoSeekEnd")],
            ),
            row(
                "Volume up / down",
                &[("Gallery", "MoveUp"), ("Gallery", "MoveDown")],
            ),
            row("Mute", &[("Video", "VideoMute")]),
            row("Loop", &[("Video", "VideoToggleLoop")]),
            row("Hide / show controls", &[("Video", "VideoToggleChrome")]),
            row("Fullscreen", &[("Video", "ToggleFullscreen")]),
            row("Back to grid", &[("Gallery", "CloseViewer")]),
        ],
    },
];

/// Collect keycaps for a row. Single-action rows show up to two bindings;
/// multi-action rows pick the shortest binding per action so keycaps never
/// crowd the label.
fn resolve_row(row: &ShortcutRow, lookup: impl Fn(&str, &str) -> Vec<String>) -> Vec<String> {
    let mut caps = Vec::new();
    let multi = row.actions.len() > 1;
    for &(ctx, action) in row.actions {
        let mut found = lookup(ctx, action);
        if multi {
            if let Some(best) = found.into_iter().min_by_key(|k| k.chars().count()) {
                if !caps.contains(&best) {
                    caps.push(best);
                }
            }
        } else {
            found.truncate(2);
            for key in found {
                if !caps.contains(&key) {
                    caps.push(key);
                }
            }
        }
    }
    for &label in row.extra {
        if !caps.iter().any(|c| c == label) {
            caps.push(label.to_string());
        }
    }
    caps
}

fn keycap(label: String) -> impl IntoElement {
    let t = Theme::current();
    div()
        .h(px(20.))
        .min_w(px(20.))
        .px(px(5.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(rgba(t.field))
        .border_1()
        .border_color(rgba(t.line2))
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgba(t.tx2))
        .whitespace_nowrap()
        .child(label)
}

impl Gallery {
    pub(super) fn toggle_shortcuts(
        &mut self,
        _: &ToggleShortcuts,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search_open || self.name_kind.is_some() {
            cx.propagate();
            return;
        }
        self.shortcuts_open = !self.shortcuts_open;
        if self.shortcuts_open {
            self.about_open = false;
            self.browse.menu = None;
            self.context = None;
        }
        cx.notify();
    }

    pub(super) fn close_shortcuts(&mut self, cx: &mut Context<Self>) {
        if self.shortcuts_open {
            self.shortcuts_open = false;
            cx.notify();
        }
    }

    pub(super) fn render_shortcuts(&self, cx: &Context<Self>) -> AnyElement {
        let t = Theme::current();
        let columns = GROUPS.iter().map(|group| {
            let rows = group.rows.iter().enumerate().map(|(i, row)| {
                let caps = resolve_row(row, keys::keys_for);
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .py(px(5.))
                    .when(i > 0, |s| s.border_t_1().border_color(rgba(t.line)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(rgba(t.tx))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(row.label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .children(caps.into_iter().map(keycap)),
                    )
            });
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb(px(6.))
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgba(t.tx3))
                        .child(group.title),
                )
                .children(rows)
        });

        div()
            .id("shortcuts-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .p(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0000008c))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_shortcuts(cx)),
            )
            .child(
                div()
                    .id("shortcuts-sheet")
                    .w(px(800.))
                    .max_w_full()
                    .max_h_full()
                    .flex()
                    .flex_col()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(rgba(t.line2))
                    .bg(rgba(t.sheet))
                    .shadow_lg()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(20.))
                            .py(px(12.))
                            .border_b_1()
                            .border_color(rgba(t.line))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgba(t.tx))
                                    .child("Keyboard Shortcuts"),
                            )
                            .child(
                                icon_button("shortcuts-close", Icon::X, true, "Close Esc")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.close_shortcuts(cx)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("shortcuts-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(20.))
                            .py(px(14.))
                            .flex()
                            .flex_row()
                            .gap(px(24.))
                            .children(columns),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(20.))
                            .py(px(10.))
                            .border_t_1()
                            .border_color(rgba(t.line))
                            .text_size(px(11.5))
                            .text_color(rgba(t.tx3))
                            .child("Press Esc or ? to close. Keys never fire while you type."),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{resolve_row, GROUPS};
    use crate::app::keys;

    #[test]
    fn every_listed_shortcut_exists_in_default_keymap() {
        for group in GROUPS {
            for row in group.rows {
                for &(ctx, action) in row.actions {
                    let bound = keys::default_keys_for(ctx, action);
                    assert!(
                        !bound.is_empty(),
                        "shortcut {:?} in {} references unbound ({ctx}, {action})",
                        row.label,
                        group.title
                    );
                }
                let caps = resolve_row(row, keys::default_keys_for);
                assert!(!caps.is_empty(), "empty keycaps for {:?}", row.label);
            }
        }
    }

    #[test]
    fn key_shortcuts_format_truthfully() {
        assert_eq!(keys::default_keys_for("Gallery", "ToggleShortcuts"), ["?"]);
        assert_eq!(keys::default_keys_for("*", "ToggleSidebar"), ["⌃⌘S"]);
        assert_eq!(
            keys::default_keys_for("Video", "VideoTogglePlayback"),
            ["K"]
        );
        assert_eq!(keys::default_keys_for("Gallery", "OpenFolder"), ["⌘O"]);
        assert_eq!(keys::default_keys_for("Video", "VideoSpeedDown"), ["<"]);
        assert_eq!(keys::default_keys_for("Video", "VideoSpeedUp"), [">"]);
    }
}
