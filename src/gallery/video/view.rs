//! The Stage for video: full-window black, the native layer underneath, and
//! GPUI chrome floating above it in two scrims (spec §3 Stage, §7).

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    canvas, div, img, linear_color_stop, linear_gradient, prelude::*, px, relative, rgba,
    Animation, AnimationExt, AnyElement, Bounds, Context, DispatchPhase, Entity, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, SharedString, Window,
};

use crate::media::{
    video::{PlaybackState, VideoPlayer, SPEED_PRESETS},
    Entry, MediaItem, MediaKind,
};
use crate::ui::{icon, pill, text_tooltip, Icon, STAR};

use super::super::{Gallery, RenameFocused, RevealInFinder, ToggleFullscreen, ToggleStar};
use super::chrome;
use super::playhead::{seek_fraction, with_tabular, BAR_BOTTOM, BAR_H, PLAY_W, SIDE};
use super::{speed_label, time, STALL_DELAY};

/// The stage is black in every theme (D28).
pub(super) const STAGE_BG: u32 = 0x000000;
const TOP_H: f32 = 56.0;
const TOP_SCRIM_H: f32 = 120.0;
const BOTTOM_SCRIM_H: f32 = 200.0;
/// Pointer within this distance of the bottom counts as over the bar.
const BOTTOM_CHROME_H: f32 = BAR_BOTTOM + BAR_H + 34.0;
const ICON_BTN: f32 = 34.0;
const SPEED_BTN_W: f32 = 46.0;
const VOL_SLIDER_W: f32 = 80.0;
/// Below this width the key legend would run into the clock or the controls.
const LEGEND_MIN_W: f32 = 1000.0;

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
        let state = snapshot.map(|s| s.state);
        let failed = error.is_some() || state == Some(PlaybackState::Failed);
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
        } else if failed {
            self.render_video_failed(item, error.map(String::as_str), cx)
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_sm()
                .text_color(white(0.65))
                .child("Paused. Press Space to play.")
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
        let resume_pill = self
            .video
            .resume_pill
            .map(|pos| self.render_resume_pill(pos, cx));
        let ended = (!failed && state == Some(PlaybackState::Ended))
            .then(|| self.render_ended_overlay(index, cx));
        let spinner = (transparent
            && self
                .video
                .stalled_since
                .is_some_and(|since| since.elapsed() >= STALL_DELAY))
        .then(render_stall_spinner);
        let speed_menu = self
            .video
            .speed_menu_open
            .then(|| self.render_speed_menu(cx));
        let osd = self.video.osd.as_ref().map(|text| render_osd(text.clone()));

        div()
            .id("video-stage")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .when(!transparent, |s| s.bg(gpui::rgb(STAGE_BG)))
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(body)
            .children(poster)
            .when(transparent, |s| s.child(self.render_media_hits(cx)))
            .children(chrome)
            .children(resume_pill)
            .children(ended)
            .children(spinner)
            .children(speed_menu)
            .children(osd)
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
        let back = self.stage_back_label();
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
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(20.0))
                    .flex()
                    .items_center()
                    .child(edge("video-prev", Icon::ChevronLeft, -1)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(20.0))
                    .flex()
                    .items_center()
                    .child(edge("video-next", Icon::ChevronRight, 1)),
            )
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
        let legend = (state != Some(PlaybackState::Ended)
            && f32::from(window.viewport_size().width) >= LEGEND_MIN_W)
            .then(render_key_legend);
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
            .children(legend)
            .child(self.render_video_speed_button(cx))
            .child(self.render_video_loop_button(cx))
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

    fn render_video_speed_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let rate = self.video.rate;
        let lit = (rate - 1.0).abs() > 0.01 || self.video.speed_menu_open;
        div()
            .id("video-speed")
            .w(px(SPEED_BTN_W))
            .h(px(30.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.0))
            .text_size(px(12.5))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(if lit { white(1.0) } else { white(0.88) })
            .map(with_tabular)
            .whitespace_nowrap()
            .cursor_pointer()
            .when(lit, |s| s.bg(white(0.18)))
            .hover(|s| s.bg(white(0.14)))
            .tooltip(text_tooltip("Playback speed (< / >)"))
            .child(speed_label(rate))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_speed_menu(cx);
            }))
    }

    fn render_video_loop_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let (will_loop, is_auto) = self.effective_video_loop();
        let tip = if is_auto {
            "Looping automatically (30 s or less) · ⌘L"
        } else if will_loop {
            "Loop On (⌘L)"
        } else {
            "Loop Off (⌘L)"
        };
        div()
            .id("video-loop")
            .relative()
            .size(px(ICON_BTN))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .cursor_pointer()
            .when(will_loop, |s| s.bg(white(0.18)))
            .hover(|s| s.bg(white(0.14)))
            .child(icon(
                Icon::Repeat,
                18.0,
                if will_loop { white(1.0) } else { white(0.6) },
            ))
            .when(is_auto, |s| {
                s.child(
                    div()
                        .absolute()
                        .right(px(3.0))
                        .bottom(px(2.0))
                        .px(px(2.5))
                        .rounded(px(3.0))
                        .bg(rgba(0x18181cf0))
                        .text_size(px(8.5))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(white(0.95))
                        .child("A"),
                )
            })
            .tooltip(text_tooltip(tip))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_video_loop(cx);
            }))
    }

    fn render_video_volume(&self, cx: &Context<Self>) -> impl IntoElement {
        let muted = self.video.muted || self.video.volume <= 0.0;
        let fill = if muted { 0.0 } else { self.video.volume };
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let painted = bounds.clone();
        let entity = cx.entity();
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .flex_none()
            .child(stage_icon_button(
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
            ))
            .child(
                div()
                    .id("video-volume-slider")
                    .w(px(VOL_SLIDER_W))
                    .h(px(28.0))
                    .flex_none()
                    .relative()
                    .cursor_pointer()
                    .tooltip(text_tooltip("Volume (↑ / ↓)"))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(12.5))
                            .h(px(3.0))
                            .rounded(px(1.5))
                            .bg(white(0.28))
                            .overflow_hidden()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .bottom_0()
                                    .w(relative(fill))
                                    .bg(white(1.0)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(fill))
                            .top(px(9.0))
                            .ml(px(-5.0))
                            .size(px(10.0))
                            .rounded_full()
                            .bg(white(1.0))
                            .shadow_sm(),
                    )
                    .child(
                        canvas(
                            move |area, _, _| painted.set(Some(area)),
                            move |area, _, window, _| follow_volume_drag(entity, area, window),
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(fraction) = seek_fraction(bounds.get(), event.position.x) {
                                this.drag_video_volume(fraction as f32, cx);
                            }
                        }),
                    ),
            )
    }

    /// Unsupported or failed video card (D33): offers default app and Reveal in Finder.
    fn render_video_failed(
        &self,
        item: &MediaItem,
        error: Option<&str>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let ext = item
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_uppercase());
        let reason = match ext.as_deref() {
            Some("MKV") => {
                "macOS can't decode MKV (Matroska) files. The file itself is fine.".to_string()
            }
            Some("WEBM") => "macOS can't decode WebM files. The file itself is fine.".to_string(),
            Some("AVI") => "macOS can't decode AVI files. The file itself is fine.".to_string(),
            _ => error
                .unwrap_or("AVFoundation could not play this video.")
                .to_string(),
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .max_w(px(420.0))
                    .px(px(28.0))
                    .py(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(icon(Icon::VideoBroken, 38.0, white(0.5)))
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(16.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(white(0.95))
                            .child("This video can't play here"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(white(0.6))
                            .text_center()
                            .child(reason),
                    )
                    .child(
                        div()
                            .mt(px(8.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("video-open-default")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(rgba(0x0a84ffff))
                                    .hover(|s| s.bg(rgba(0x3d9bffff)))
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(white(1.0))
                                    .cursor_pointer()
                                    .child("Open in Default App")
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.play_in_system(window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("video-reveal-failed")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(white(0.12))
                                    .border_1()
                                    .border_color(white(0.14))
                                    .hover(|s| s.bg(white(0.2)))
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(white(0.92))
                                    .cursor_pointer()
                                    .child("Reveal in Finder")
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.reveal_in_finder(&RevealInFinder, window, cx);
                                    })),
                            ),
                    ),
            )
    }

    /// Centred ended overlay: Replay (Space) beside Next item card (or end-of-folder).
    fn render_ended_overlay(&self, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let next = self.next_media_non_wrapping(index);
        let next_card = if let Some(next_idx) = next {
            let next_pos = self.stage_position(next_idx).to_uppercase();
            let (name, is_video, thumb, next_dur) = match self.entries.get(next_idx) {
                Some(Entry::Media(item)) => (
                    item.name.clone(),
                    item.kind == MediaKind::Video,
                    self.thumbs.get(&item.path).cloned(),
                    self.video_durations
                        .get(&item.path)
                        .copied()
                        .and_then(time::duration_label),
                ),
                _ => (SharedString::from("Next"), false, None, None),
            };
            div()
                .id("video-ended-next")
                .flex()
                .items_center()
                .gap(px(12.0))
                .p(px(8.0))
                .pr(px(16.0))
                .rounded(px(10.0))
                .bg(white(0.08))
                .border_2()
                .border_color(rgba(0x0a84ffff))
                .hover(|s| s.bg(white(0.14)))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_entry(next_idx, cx);
                }))
                .child(
                    div()
                        .w(px(96.0))
                        .h(px(60.0))
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .bg(rgba(0x282830ff))
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(thumb, |s, thumb| {
                            s.child(img(thumb).size_full().object_fit(ObjectFit::Cover))
                        })
                        .when(is_video, |s| {
                            s.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon(Icon::Play, 18.0, white(0.95))),
                            )
                        })
                        .when_some(next_dur, |s, dur| {
                            s.child(
                                div()
                                    .absolute()
                                    .right(px(4.0))
                                    .bottom(px(4.0))
                                    .px(px(4.0))
                                    .py(px(1.5))
                                    .rounded(px(3.5))
                                    .bg(rgba(0x000000b8))
                                    .text_size(px(9.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(white(0.96))
                                    .map(with_tabular)
                                    .child(dur),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .max_w(px(180.0))
                        .overflow_hidden()
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(white(0.58))
                                .child(format!("NEXT · {next_pos}")),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(white(0.96))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(name),
                        )
                        .child(div().mt(px(2.0)).flex().child(keycap("→"))),
                )
                .into_any_element()
        } else {
            let folder_name = self
                .folder
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Folder".into());
            div()
                .id("video-ended-grid")
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.0))
                .px(px(18.0))
                .py(px(12.0))
                .rounded(px(10.0))
                .bg(white(0.08))
                .border_2()
                .border_color(rgba(0x0a84ffff))
                .hover(|s| s.bg(white(0.14)))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_stage(cx);
                }))
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(white(0.58))
                        .child(format!("END OF {}", folder_name.to_uppercase())),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(white(0.96))
                        .child("Back to grid"),
                )
                .child(div().mt(px(2.0)).flex().child(keycap("Esc")))
                .into_any_element()
        };

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                pill()
                    .id("video-ended-pill")
                    .occlude()
                    .p(px(8.0))
                    .gap(px(8.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .id("video-ended-replay")
                            .w(px(94.0))
                            .h(px(76.0))
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(white(0.16))
                            .bg(white(0.06))
                            .hover(|s| s.bg(white(0.14)))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(5.0))
                            .cursor_pointer()
                            .child(icon(Icon::Replay, 18.0, white(0.95)))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(white(0.95))
                                    .child("Replay"),
                            )
                            .child(keycap("Space"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_video_playback(cx);
                            })),
                    )
                    .child(next_card),
            )
    }

    /// Status-slot resume pill (top-centre, 58 px from top, outside scrims; D10, §7).
    fn render_resume_pill(&self, position: f64, cx: &Context<Self>) -> impl IntoElement {
        let hours = self
            .video
            .player
            .as_ref()
            .and_then(|p| p.snapshot().duration)
            .is_some_and(|d| d >= 3600.0);
        let at = time::clock(position, hours, false);
        div()
            .absolute()
            .top(px(58.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                pill()
                    .id("video-resume-pill")
                    .occlude()
                    .pl(px(14.0))
                    .pr(px(6.0))
                    .py(px(5.0))
                    .gap(px(10.0))
                    .text_size(px(12.5))
                    .map(with_tabular)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(white(0.92))
                            .child(format!("Resumed at {at}")),
                    )
                    .child(
                        div()
                            .id("video-start-over")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(9.0))
                            .py(px(4.0))
                            .rounded(px(7.0))
                            .bg(white(0.12))
                            .border_1()
                            .border_color(white(0.14))
                            .hover(|s| s.bg(white(0.22)))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(white(0.96))
                            .child("Start over")
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(white(0.22))
                                    .text_size(px(10.5))
                                    .text_color(white(0.75))
                                    .child("Home"),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.restart_video_from_start(cx);
                            })),
                    ),
            )
    }

    fn render_speed_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let current = self.video.rate;
        let menu_right =
            SIDE + ICON_BTN + 13.0 + 4.0 + VOL_SLIDER_W + 4.0 + ICON_BTN + 4.0 + ICON_BTN;
        div()
            .id("video-speed-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_video_menus(cx);
                }),
            )
            .child(
                div()
                    .id("video-speed-popover")
                    .occlude()
                    .absolute()
                    .bottom(px(BAR_BOTTOM + BAR_H + 10.0))
                    .right(px(menu_right - 40.0))
                    .w(px(196.0))
                    .p(px(6.0))
                    .rounded(px(12.0))
                    .bg(rgba(0x1f1f24f5))
                    .border_1()
                    .border_color(white(0.14))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px(px(10.0))
                            .pt(px(5.0))
                            .pb(px(6.0))
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(white(0.55))
                            .child("Speed"),
                    )
                    .children(SPEED_PRESETS.iter().copied().map(|preset| {
                        let active = (current - preset).abs() < 0.01;
                        let is_normal = (preset - 1.0).abs() < 0.01;
                        div()
                            .id(("speed-preset", (preset * 100.0).round() as usize))
                            .h(px(30.0))
                            .px(px(8.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .map(with_tabular)
                            .when(active, |s| s.bg(rgba(0x0a84ffff)).text_color(white(1.0)))
                            .when(!active, |s| {
                                s.text_color(white(0.92)).hover(|h| h.bg(white(0.1)))
                            })
                            .child(
                                div()
                                    .w(px(14.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(active, |s| s.child(icon(Icon::Check, 13.0, white(1.0)))),
                            )
                            .child(div().flex_1().child(speed_label(preset)))
                            .when(is_normal, |s| {
                                s.child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(if active { white(0.85) } else { white(0.5) })
                                        .child("Normal"),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.set_video_rate(preset, cx);
                                this.video.speed_menu_open = false;
                                cx.notify();
                            }))
                    }))
                    .child(div().my(px(6.0)).mx(px(6.0)).h(px(1.0)).bg(white(0.12)))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(3.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(white(0.52))
                                    .child("Pitch is kept"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(speed_step_cap("speed-slower", "<", -1, cx))
                                    .child(speed_step_cap("speed-faster", ">", 1, cx)),
                            ),
                    ),
            )
    }
}

fn speed_step_cap(
    id: &'static str,
    label: &'static str,
    delta: i32,
    cx: &Context<Gallery>,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(20.0))
        .h(px(20.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(white(0.18))
        .bg(white(0.06))
        .hover(|s| s.bg(white(0.16)))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.0))
        .text_color(white(0.85))
        .cursor_pointer()
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.step_video_speed(delta, cx);
        }))
}

fn keycap(label: &'static str) -> impl IntoElement {
    div()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(white(0.22))
        .text_size(px(10.5))
        .text_color(white(0.75))
        .child(label)
}

/// Minimal activity indicator shown only after 300 ms of a real stall; no words (§7).
fn render_stall_spinner() -> impl IntoElement {
    const DOTS: usize = 8;
    const RADIUS: f32 = 12.0;
    const BOX: f32 = 32.0;
    let ring = div().size(px(BOX)).relative().with_animation(
        "video-stall-spinner",
        Animation::new(Duration::from_millis(800)).repeat(),
        move |el, delta| {
            let head = delta * DOTS as f32;
            el.children((0..DOTS).map(|i| {
                let angle = (i as f32 / DOTS as f32) * std::f32::consts::TAU;
                let x = BOX / 2.0 + RADIUS * angle.cos() - 2.5;
                let y = BOX / 2.0 + RADIUS * angle.sin() - 2.5;
                let dist = (head - i as f32).rem_euclid(DOTS as f32);
                let alpha = (1.0 - dist / DOTS as f32).clamp(0.18, 0.95);
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .size(px(5.0))
                    .rounded_full()
                    .bg(white(alpha))
            }))
        },
    );
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(pill().p(px(12.0)).rounded_full().child(ring))
}

fn render_osd(text: String) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            pill()
                .px(px(16.0))
                .py(px(8.0))
                .text_size(px(15.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .map(with_tabular)
                .child(text),
        )
}

fn follow_volume_drag(entity: Entity<Gallery>, area: Bounds<Pixels>, window: &mut Window) {
    let moves = entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        moves.update(cx, |g, cx| {
            if !g.video.volume_dragging {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                g.end_video_volume_drag(cx);
            } else if let Some(fraction) = seek_fraction(Some(area), event.position.x) {
                g.drag_video_volume(fraction as f32, cx);
            }
        });
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            entity.update(cx, |g, cx| g.end_video_volume_drag(cx));
        }
    });
}

/// The player's keys, centred in the bar while the chrome is up, so they
/// can be learned without a manual. Plain arrows seek here, not flip.
fn render_key_legend() -> impl IntoElement {
    let key = |k: &'static str| {
        div()
            .px(px(4.0))
            .rounded(px(3.0))
            .bg(white(0.14))
            .text_color(white(0.9))
            .child(k)
    };
    let item = |keys: &'static [&'static str], what: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .children(keys.iter().map(|k| key(k)))
            .child(div().ml(px(2.0)).child(what))
    };
    div()
        .absolute()
        .left_0()
        .right_0()
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .text_size(px(11.0))
        .text_color(white(0.6))
        .whitespace_nowrap()
        .child(item(&["←", "→"], "5 s"))
        .child(item(&["J", "L"], "10 s"))
        .child(item(&[",", "."], "frame"))
        .child(item(&["<", ">"], "speed"))
        .child(item(&["M"], "mute"))
}
