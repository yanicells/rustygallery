//! The selection pill (D31): floats over the grid while two or more tiles, or
//! one explicit ⌘/⇧ pick, are selected. Reject and Share arrive with Areas 3/2b.

use gpui::{div, prelude::*, px, rgba, AnyElement, Context, MouseButton, SharedString};

use crate::gallery::{Gallery, MoveTo, MoveToTrash};
use crate::media::Entry;
use crate::ui::{icon, pill, Icon};

const PILL_TEXT: u32 = 0xe9e9eeff;
const PILL_DANGER: u32 = 0xff7b74ff;
const PILL_DIM: u32 = 0xa0a0a8ff;
const PILL_SEP: u32 = 0xffffff24;
const PILL_HOVER: u32 = 0xffffff14;

fn action(
    id: &'static str,
    glyph: Icon,
    label: Option<&'static str>,
    color: u32,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(32.))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(if label.is_some() { 10. } else { 8. }))
        .rounded(px(8.))
        .whitespace_nowrap()
        .text_color(rgba(color))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(PILL_HOVER)))
        .child(icon(glyph, 15., rgba(color)))
        .children(label)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn separator() -> impl IntoElement {
    div().w(px(1.)).h(px(20.)).mx(px(8.)).bg(rgba(PILL_SEP))
}

impl Gallery {
    /// Star every selected photo or video; if all are starred already, unstar them.
    fn star_selection(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<_> = self
            .checked
            .iter()
            .filter_map(|&i| match self.entries.get(i) {
                Some(Entry::Media(m)) => Some(m.path.clone()),
                _ => None,
            })
            .collect();
        let star = paths.iter().any(|p| !self.is_favorite(p));
        for path in paths {
            if self.is_favorite(&path) != star {
                self.star_path(path, cx);
            }
        }
    }

    /// The pill, bottom-centre of the grid area, or nothing without a selection.
    pub(crate) fn render_selection_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = self.checked.len();
        if n == 0 || self.selected.is_some() {
            return None;
        }
        let label: SharedString = format!("{n} selected").into();
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(24.))
                .flex()
                .justify_center()
                .child(
                    pill()
                        .id("selection-pill")
                        .h(px(44.))
                        .gap(px(2.))
                        .pl(px(16.))
                        .pr(px(6.))
                        .text_size(px(13.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .whitespace_nowrap()
                                .child(label),
                        )
                        .child(separator())
                        .child(
                            action("pill-star", Icon::Star, Some("Star"), PILL_TEXT)
                                .on_click(cx.listener(|this, _, _, cx| this.star_selection(cx))),
                        )
                        .child(
                            action("pill-move", Icon::FolderMove, Some("Move to"), PILL_TEXT)
                                .child(icon(Icon::ChevronDown, 11., rgba(PILL_TEXT)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.move_to(&MoveTo, window, cx)
                                })),
                        )
                        .child(
                            action("pill-trash", Icon::Trash, Some("Trash"), PILL_DANGER).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.move_to_trash(&MoveToTrash, window, cx)
                                }),
                            ),
                        )
                        .child(separator())
                        .child(
                            action("pill-clear", Icon::X, None, PILL_DIM)
                                .on_click(cx.listener(|this, _, _, cx| this.clear_selection(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
