//! The Stage for video: full-window black, the native layer underneath, and
//! GPUI chrome floating above it in two scrims (spec §3 Stage, §7).

use gpui::{
    canvas, div, img, linear_color_stop, linear_gradient, prelude::*, px, rgba, AnyElement,
    Context, DispatchPhase, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit,
    SharedString, Window,
};

use crate::media::{
    video::{PlaybackState, VideoPlayer},
    MediaItem,
};
use crate::ui::{icon, text_tooltip, Icon, STAR};

use super::super::{Gallery, RenameFocused, ToggleFullscreen, ToggleStar};
use super::chrome;
use super::playhead::{with_tabular, BAR_BOTTOM, BAR_H, PLAY_W, SIDE};
use super::time;

/// The stage is black in every theme (D28).
pub(super) const STAGE_BG: u32 = 0x000000;
const TOP_H: f32 = 56.0;
const TOP_SCRIM_H: f32 = 120.0;
const BOTTOM_SCRIM_H: f32 = 200.0;
/// Pointer within this distance of the bottom counts as over the bar.
const BOTTOM_CHROME_H: f32 = BAR_BOTTOM + BAR_H + 34.0;
const ICON_BTN: f32 = 34.0;

pub(super) fn white(alpha: f32) -> Hsla {
    gpui::white().opacity(alpha)
}

pub(super) fn black(alpha: f32) -> Hsla {
    gpui::black().opacity(alpha)
}

/// A square icon button with a fixed size, so it never shifts the bar.
pub(super) fn stage_icon_button(
    id: &'static str,
    glyph: Icon,
    on: bool,
    tint: Hsla,
    tooltip: &'static str,
    cx: &Context<Gallery>,
    action: impl Fn(&mut Gallery, &mut Window, &mut Context<Gallery>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(ICON_BTN))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .cursor_pointer()
        .when(on, |s| s.bg(white(0.16)))
        .hover(|s| s.bg(white(0.12)))
        .child(icon(glyph, 18.0, tint))
        .tooltip(text_tooltip(tooltip))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
}

impl Gallery {
    pub(in crate::gallery) fn render_video(
        &self,
        index: usize,
        item: &MediaItem,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let player = self.video.player.as_ref();
        let snapshot = player.map(VideoPlayer::snapshot);
        let error = self
            .video
            .error
            .as_ref()
            .or_else(|| snapshot.and_then(|s| s.error.as_ref()));
        // A live player shows through a transparent stage.
        let transparent = self.video_layer_wanted();
        let entity = cx.entity();
        let body = if transparent {
            canvas(
                move |bounds, window, cx| {
                    entity.update(cx, |this, cx| this.sync_video_stage(bounds, window, cx))
                },
                |_, _, _, _| {},
            )
            .size_full()
            .into_any_element()
        } else {
            let message = if error.is_some() {
                "This video can't play here."
            } else {
                "Paused. Press Space to play."
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_sm()
                .text_color(white(0.65))
                .child(message)
                .children(error.map(|e| div().text_xs().text_color(white(0.45)).child(e.clone())))
                .into_any_element()
        };
        // Until the layer shows a frame, the grid's poster stands in for it.
        let poster = (transparent && !self.video.first_frame)
            .then(|| self.thumbs.get(&item.path).cloned())
            .flatten()
            .map(|thumb| {
                img(thumb)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            });
        let chrome = self
            .video
            .chrome
            .drawn()
            .then(|| self.render_video_chrome(index, item, window, cx));

        div()
            .id("video-stage")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .when(!transparent, |s| s.bg(gpui::rgb(STAGE_BG)))
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(body)
            .children(poster)
            .child(self.render_media_hits(cx))
            .children(chrome)
            .into_any_element()
    }

    /// The click target over the media: a single click toggles playback at once,
    /// a double-click reverts that toggle and enters fullscreen (§7). A window-
    /// level listener wakes the chrome on pointer movement over the stage.
    fn render_media_hits(&self, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .id("video-media")
            .absolute()
            .inset_0()
            .child(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| {
                        let entity = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let y = f32::from(event.position.y - area.origin.y);
                            let height = f32::from(area.size.height);
                            entity.update(cx, |this, cx| {
                                if !this.video_stage_up() {
                                    return;
                                }
                                this.set_pointer_over_chrome(
                                    y < TOP_H || y > height - BOTTOM_CHROME_H,
                                );
                                this.wake_chrome(cx);
                            });
                        });
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(
                    |this, event: &MouseDownEvent, window, cx| match event.click_count {
                        1 => this.toggle_video_playback(cx),
                        2 => {
                            this.toggle_video_playback(cx);
                            this.toggle_fullscreen(&ToggleFullscreen, window, cx);
                        }
                        _ => {}
                    },
                ),
            )
    }

    fn render_video_chrome(
        &self,
        index: usize,
        item: &MediaItem,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let top_scrim = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(TOP_SCRIM_H))
            .bg(linear_gradient(
                180.,
                linear_color_stop(black(0.62), 0.),
                linear_color_stop(black(0.0), 1.),
            ));
        let bottom_scrim = div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .h(px(BOTTOM_SCRIM_H))
            .bg(linear_gradient(
                180.,
                linear_color_stop(black(0.0), 0.),
                linear_color_stop(black(0.84), 1.),
            ));
        let layer = div()
            .absolute()
            .inset_0()
            .child(top_scrim)
            .child(bottom_scrim)
            .child(self.render_video_top(index, item, window, cx))
            .child(self.render_video_edges(cx))
            .child(self.render_video_bar(window, cx));
        chrome::fade(layer, "video-chrome", &self.video.chrome)
    }

    fn render_video_top(
        &self,
        index: usize,
        item: &MediaItem,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let starred = self.is_favorite(&item.path);
        let fullscreen = window.is_fullscreen();
        let left_inset = if fullscreen { 14.0 } else { 80.0 };
        let back: SharedString = self
            .folder
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Back".into())
            .into();
        div()
            .id("video-top")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(TOP_H))
            .pl(px(left_inset))
            .pr(px(14.0))
            .flex()
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("video-back")
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .h(px(28.0))
                    .pl(px(6.0))
                    .pr(px(11.0))
                    .rounded(px(8.0))
                    .bg(white(0.14))
                    .border_1()
                    .border_color(white(0.1))
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(white(1.0))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(|s| s.bg(white(0.22)))
                    .child(icon(Icon::ChevronLeft, 15.0, white(1.0)))
                    .child(back)
                    .tooltip(text_tooltip("Back to grid (Esc)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_stage(cx);
                    })),
            )
            .child(
                div()
                    .absolute()
                    .left(px(180.0))
                    .right(px(180.0))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("video-name")
                            .text_size(px(13.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(white(0.96))
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.rename_focused(&RenameFocused, window, cx);
                            }))
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(11.0))
                            .map(with_tabular)
                            .text_color(white(0.65))
                            .whitespace_nowrap()
                            .child(self.video_subtitle(index)),
                    ),
            )
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(stage_icon_button(
                        "video-star",
                        if starred { Icon::StarFill } else { Icon::Star },
                        false,
                        if starred {
                            rgba(STAR).into()
                        } else {
                            white(0.92)
                        },
                        "Star (⌘⇧S)",
                        cx,
                        |this, window, cx| this.toggle_star(&ToggleStar, window, cx),
                    )),
            )
    }

    /// "5 of 32 · 3:08".
    fn video_subtitle(&self, index: usize) -> String {
        let mut parts = vec![self.stage_position(index)];
        if let Some(duration) = self
            .video
            .player
            .as_ref()
            .and_then(|p| p.snapshot().duration)
            .and_then(time::duration_label)
        {
            parts.push(duration);
        }
        parts.retain(|p| !p.is_empty());
        parts.join(" · ")
    }

    fn render_video_edges(&self, cx: &Context<Self>) -> impl IntoElement {
        let edge = |id: &'static str, glyph: Icon, step: isize| {
            div()
                .id(id)
                .occlude()
                .absolute()
                .top_1_2()
                .mt(px(-22.0))
                .size(px(44.0))
                .rounded_full()
                .bg(rgba(0x14141880))
                .border_1()
                .border_color(white(0.14))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0x141418c0)))
                .child(icon(glyph, 20.0, white(1.0)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.step_image(step, cx);
                }))
        };
        div()
            .child(edge("video-prev", Icon::ChevronLeft, -1).left(px(20.0)))
            .child(edge("video-next", Icon::ChevronRight, 1).right(px(20.0)))
    }

    fn render_video_bar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let player = self.video.player.as_ref();
        let state = player.map(|p| p.snapshot().state);
        let playing = player.is_some_and(VideoPlayer::wants_playback);
        let (glyph, tip) = if playing {
            (Icon::Pause, "Pause (Space)")
        } else if state == Some(PlaybackState::Ended) {
            (Icon::Replay, "Replay (Space)")
        } else {
            (Icon::Play, "Play (Space)")
        };
        let fullscreen = window.is_fullscreen();
        div()
            .id("video-bar")
            .occlude()
            .absolute()
            .left(px(SIDE))
            .right(px(SIDE))
            .bottom(px(BAR_BOTTOM))
            .h(px(BAR_H))
            .flex()
            .items_center()
            .gap(px(4.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("video-play")
                    .size(px(PLAY_W))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(white(0.12)))
                    .child(icon(glyph, 20.0, white(1.0)))
                    .tooltip(text_tooltip(tip))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_video_playback(cx);
                    })),
            )
            // Clock sits in this left slot, rendered by `Playhead`.
            .child(div().flex_1())
            .child(self.render_video_volume(cx))
            .child(div().w(px(1.0)).h(px(18.0)).mx(px(6.0)).bg(white(0.2)))
            .child(stage_icon_button(
                "video-fullscreen",
                if fullscreen {
                    Icon::ExitFullscreen
                } else {
                    Icon::Fullscreen
                },
                false,
                white(0.92),
                if fullscreen {
                    "Exit Full Screen (F)"
                } else {
                    "Full Screen (F)"
                },
                cx,
                |this, window, cx| this.toggle_fullscreen(&ToggleFullscreen, window, cx),
            ))
    }

    fn render_video_volume(&self, cx: &Context<Self>) -> impl IntoElement {
        let muted = self.video.muted || self.video.volume <= 0.0;
        stage_icon_button(
            "video-mute",
            if muted {
                Icon::VolumeMuted
            } else {
                Icon::Volume
            },
            false,
            white(0.92),
            "Mute (M)",
            cx,
            |this, _, cx| this.toggle_video_mute(cx),
        )
    }
}
