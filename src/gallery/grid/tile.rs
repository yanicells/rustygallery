//! A media tile (D7): the cover-cropped thumbnail with its star badge, video
//! pill or format pill, hover ring, focus ring and selection state.

use std::{path::PathBuf, sync::Arc};

use gpui::{
    div, img, prelude::*, px, relative, rgba, AnyElement, ClickEvent, Context, MouseButton,
    MouseDownEvent, ObjectFit, Window,
};

use crate::media::{MediaItem, MediaKind};
use crate::ui::{fit, icon, text_tooltip, Icon, Theme, STAR};

use super::super::drag::{drag_preview, TileDrag};
use super::super::video::time::duration_label;
use super::super::Gallery;

/// Formats the video engine can't play inline (AVFoundation).
const UNPLAYABLE: &[&str] = &["mkv", "webm", "avi"];

/// Dark pills on thumbnails: the same in both themes.
const SCRIM_PILL: u32 = 0x000000a8;
const BADGE_BG: u32 = 0x0000008c;
/// Resume bar track (black 45%) in both themes (D26).
const RESUME_TRACK: u32 = 0x00000073;
/// The selection wash: the accent at 16%.
const SELECT_TINT: u32 = 0x0a84ff29;

pub(super) fn unplayable_format(item: &MediaItem) -> Option<String> {
    let ext = item.path.extension()?.to_str()?.to_ascii_lowercase();
    (item.kind == MediaKind::Video && UNPLAYABLE.contains(&ext.as_str()))
        .then(|| ext.to_ascii_uppercase())
}

/// The ▶ pill shared by video tiles and folder captions.
pub(super) fn play_pill(label: Option<String>, size: f32) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(3.))
        .pl(px(4.))
        .pr(px(if label.is_some() { 5. } else { 4. }))
        .py(px(3.))
        .rounded(px(4.))
        .bg(rgba(SCRIM_PILL))
        .text_size(px(size))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(gpui::white())
        .child(icon(Icon::Play, 7., gpui::white()))
        .children(label)
}

/// The focus ring: 2 pt of background, then 2 pt of text colour (§3).
pub(super) fn focus_ring() -> impl IntoElement {
    let t = Theme::current();
    div()
        .absolute()
        .inset(px(-4.))
        .rounded(px(10.))
        .border_2()
        .border_color(rgba(t.tx))
        .child(
            div()
                .size_full()
                .rounded(px(8.))
                .border_2()
                .border_color(gpui::rgb(t.bg)),
        )
}

/// The 1 pt pointer-hover ring, drawn while the tile's group is hovered.
pub(super) fn hover_ring() -> impl IntoElement {
    let t = Theme::current();
    div()
        .absolute()
        .inset_0()
        .rounded(px(6.))
        .border_1()
        .border_color(gpui::transparent_black())
        .group_hover("tile", move |s| s.border_color(rgba(t.ring_hover)))
}

impl Gallery {
    pub(super) fn render_media_tile(
        &self,
        index: usize,
        item: &MediaItem,
        tile: f32,
        selected_drag: &Arc<[PathBuf]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let focused = self.focused == Some(index);
        let checked = self.checked.contains(&index);
        let cut = self.is_cut(&item.path);
        let starred = self.is_favorite(&item.path);
        let failed = self.failed_thumbs.contains(&item.path);
        let thumb = self.thumbs.get(&item.path).cloned();
        let drag = self.drag_paths(index, selected_drag);
        let format = unplayable_format(item);
        let duration = (item.kind == MediaKind::Video && format.is_none())
            .then(|| self.video_durations.get(&item.path).copied())
            .flatten();
        let duration_text = duration.and_then(duration_label);
        let resume_frac = (item.kind == MediaKind::Video && format.is_none())
            .then(|| self.video.positions.resume_fraction(&item.path, duration))
            .flatten();
        let name = item.name.clone();

        let body = if let Some(thumb) = thumb {
            img(thumb)
                .id(("thumb", index))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else if failed {
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .px(px(10.))
                .bg(rgba(t.panel))
                .child(icon(
                    if item.kind == MediaKind::Video {
                        Icon::VideoBroken
                    } else {
                        Icon::ImageBroken
                    },
                    26.,
                    rgba(t.tx3),
                ))
                .child(
                    div()
                        .mt(px(12.))
                        .whitespace_nowrap()
                        .text_size(px(11.5))
                        .text_color(rgba(t.tx2))
                        .child(
                            fit(
                                window,
                                &name,
                                11.5,
                                gpui::FontWeight::NORMAL,
                                px(tile - 20.),
                            )
                            .0,
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgba(t.tx3))
                        .child("Can't open"),
                )
                .into_any_element()
        } else {
            div().size_full().bg(rgba(t.ph)).into_any_element()
        };

        let star_path = item.path.clone();
        div()
            .id(("tile", index))
            .group("tile")
            .relative()
            .size(px(tile))
            .flex_none()
            .when(cut, |s| s.opacity(0.45))
            .tooltip(text_tooltip(name))
            .when(!drag.is_empty(), |s| {
                s.on_drag(TileDrag { paths: drag }, drag_preview)
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.click_tile(index, event, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_tile_menu(index, event.position, cx);
                }),
            )
            .child(
                div()
                    .size_full()
                    .relative()
                    .overflow_hidden()
                    .rounded(px(6.))
                    .bg(rgba(t.ph))
                    .child(body)
                    .when(checked, |s| {
                        s.child(div().absolute().inset_0().bg(rgba(SELECT_TINT)))
                    })
                    .when(starred, |s| {
                        s.child(
                            div()
                                .id(("star", index))
                                .absolute()
                                .top(px(7.))
                                .left(px(7.))
                                .size(px(20.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgba(BADGE_BG))
                                .cursor_pointer()
                                .child(icon(Icon::StarFill, 12., rgba(STAR)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.star_path(star_path.clone(), cx);
                                })),
                        )
                    })
                    .when(item.kind == MediaKind::Video, |s| {
                        s.child(
                            div()
                                .absolute()
                                .right(px(6.))
                                .bottom(px(7.))
                                .child(match format {
                                    Some(ext) => format_pill(ext).into_any_element(),
                                    None => play_pill(duration_text, 11.).into_any_element(),
                                }),
                        )
                    })
                    .when_some(resume_frac, |s, frac| {
                        s.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(3.))
                                .bg(rgba(RESUME_TRACK))
                                .child(div().h_full().w(relative(frac)).bg(gpui::white())),
                        )
                    })
                    .when(checked, |s| {
                        s.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(6.))
                                .border(px(3.))
                                .border_color(rgba(t.sel)),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px(7.))
                                .right(px(7.))
                                .size(px(20.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgba(t.sel))
                                .border_2()
                                .border_color(gpui::white())
                                .child(icon(Icon::Check, 11., gpui::white())),
                        )
                    }),
            )
            .when(!checked, |s| s.child(hover_ring()))
            .when(focused, |s| s.child(focus_ring()))
            .into_any_element()
    }
}

/// "⊘ MKV": a format the app can't play, dashed so it reads as a warning.
fn format_pill(ext: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(5.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(rgba(SCRIM_PILL))
        .border_1()
        .border_dashed()
        .border_color(rgba(0xffffff8c))
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(gpui::white())
        .child(icon(Icon::Ban, 10., gpui::white()))
        .child(ext)
}
