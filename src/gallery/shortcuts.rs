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
}

struct ShortcutGroup {
    title: &'static str,
    rows: &'static [ShortcutRow],
}

const GROUPS: &[ShortcutGroup] = &[
    ShortcutGroup {
        title: "Browse",
        rows: &[
            ShortcutRow {
                label: "Move focus",
                actions: &[
                    ("Gallery", "MoveLeft"),
                    ("Gallery", "MoveRight"),
                    ("Gallery", "MoveUp"),
                    ("Gallery", "MoveDown"),
                ],
            },
            ShortcutRow {
                label: "Open / quick peek",
                actions: &[("Gallery", "OpenFocused"), ("Gallery", "NextItem")],
            },
            ShortcutRow {
                label: "Back / forward",
                actions: &[("Gallery", "HistoryBack"), ("Gallery", "HistoryForward")],
            },
            ShortcutRow {
                label: "Enclosing folder",
                actions: &[("Gallery", "GoUp")],
            },
            ShortcutRow {
                label: "Toggle sidebar",
                actions: &[("*", "ToggleSidebar"), ("Browse", "SidebarTab")],
            },
            ShortcutRow {
                label: "Search folder",
                actions: &[("Gallery", "ToggleSearch")],
            },
            ShortcutRow {
                label: "All / Photos / Videos",
                actions: &[
                    ("Gallery", "FilterAll"),
                    ("Gallery", "FilterImages"),
                    ("Gallery", "FilterVideos"),
                ],
            },
            ShortcutRow {
                label: "Starred filter",
                actions: &[("Gallery", "FilterFavorites")],
            },
            ShortcutRow {
                label: "Grid size",
                actions: &[
                    ("Browse", "GridZoomIn"),
                    ("Browse", "GridZoomOut"),
                    ("Browse", "GridZoomReset"),
                ],
            },
            ShortcutRow {
                label: "Tile size",
                actions: &[
                    ("Gallery", "DensitySmall"),
                    ("Gallery", "DensityMedium"),
                    ("Gallery", "DensityLarge"),
                ],
            },
            ShortcutRow {
                label: "Folders / flat view",
                actions: &[("Gallery", "ToggleFlat")],
            },
            ShortcutRow {
                label: "Select all",
                actions: &[("Browse", "SelectAll")],
            },
            ShortcutRow {
                label: "Open folder…",
                actions: &[("Gallery", "OpenFolder")],
            },
            ShortcutRow {
                label: "Move to Trash",
                actions: &[("Gallery", "MoveToTrash")],
            },
            ShortcutRow {
                label: "Undo",
                actions: &[("Gallery", "Undo")],
            },
        ],
    },
    ShortcutGroup {
        title: "Viewer",
        rows: &[
            ShortcutRow {
                label: "Previous / next",
                actions: &[("Gallery", "MoveLeft"), ("Gallery", "MoveRight")],
            },
            ShortcutRow {
                label: "Back to grid",
                actions: &[("Gallery", "CloseViewer")],
            },
            ShortcutRow {
                label: "Next / close peek",
                actions: &[("Gallery", "NextItem")],
            },
            ShortcutRow {
                label: "Info panel",
                actions: &[("Gallery", "FilterImages")],
            },
            ShortcutRow {
                label: "Reset zoom",
                actions: &[("Gallery", "ResetZoom")],
            },
            ShortcutRow {
                label: "Rotate left / right",
                actions: &[("Gallery", "RotateLeft"), ("Gallery", "RotateRight")],
            },
            ShortcutRow {
                label: "Slideshow",
                actions: &[("Gallery", "ToggleSlideshow")],
            },
            ShortcutRow {
                label: "Fullscreen",
                actions: &[
                    ("Stage", "ToggleFullscreen"),
                    ("Gallery", "ToggleFullscreen"),
                ],
            },
            ShortcutRow {
                label: "Star / unstar",
                actions: &[("Gallery", "ToggleStar")],
            },
            ShortcutRow {
                label: "Rename",
                actions: &[("Gallery", "RenameFocused")],
            },
            ShortcutRow {
                label: "Reveal in Finder",
                actions: &[("Gallery", "RevealInFinder")],
            },
            ShortcutRow {
                label: "Copy path",
                actions: &[("Gallery", "CopyPath")],
            },
        ],
    },
    ShortcutGroup {
        title: "Video",
        rows: &[
            ShortcutRow {
                label: "Play / pause",
                actions: &[("Gallery", "NextItem"), ("Video", "VideoTogglePlayback")],
            },
            ShortcutRow {
                label: "Previous / next item",
                actions: &[("Video", "MoveLeft"), ("Video", "MoveRight")],
            },
            ShortcutRow {
                label: "Back / forward 5 s",
                actions: &[("Video", "VideoSeekBack"), ("Video", "VideoSeekForward")],
            },
            ShortcutRow {
                label: "Back / forward 10 s",
                actions: &[
                    ("Video", "VideoSeekBack10"),
                    ("Video", "VideoSeekForward10"),
                ],
            },
            ShortcutRow {
                label: "Prev / next frame",
                actions: &[("Video", "VideoFrameBack"), ("Video", "VideoFrameForward")],
            },
            ShortcutRow {
                label: "Slower / faster",
                actions: &[("Video", "VideoSpeedDown"), ("Video", "VideoSpeedUp")],
            },
            ShortcutRow {
                label: "Start / end of clip",
                actions: &[("Video", "VideoSeekStart"), ("Video", "VideoSeekEnd")],
            },
            ShortcutRow {
                label: "Volume up / down",
                actions: &[("Gallery", "MoveUp"), ("Gallery", "MoveDown")],
            },
            ShortcutRow {
                label: "Mute",
                actions: &[("Video", "VideoMute")],
            },
            ShortcutRow {
                label: "Loop",
                actions: &[("Video", "VideoToggleLoop")],
            },
            ShortcutRow {
                label: "Hide / show controls",
                actions: &[("Video", "VideoToggleChrome")],
            },
            ShortcutRow {
                label: "Fullscreen",
                actions: &[("Video", "ToggleFullscreen")],
            },
            ShortcutRow {
                label: "Back to grid",
                actions: &[("Gallery", "CloseViewer")],
            },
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
