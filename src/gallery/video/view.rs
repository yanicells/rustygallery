use std::{cell::Cell, rc::Rc};

use gpui::{
    canvas, div, prelude::*, px, relative, rgb, AnyElement, Bounds, Context, DispatchPhase, Entity,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Window,
};

use crate::media::{
    video::{PlaybackState, VideoPlayer, VideoSnapshot},
    MediaItem,
};
use crate::ui::{btn, seg, seg_disabled, segmented, Theme};

use super::super::{Gallery, RenameFocused, ToggleFullscreen, ToggleStar};

impl Gallery {
    pub(in crate::gallery) fn render_video(
        &self,
        index: usize,
        item: &MediaItem,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let player = self.video.player.as_ref();
        let snapshot = player.map(|player| player.snapshot());
        let error = self
            .video
            .error
            .as_ref()
            .or_else(|| snapshot.and_then(|s| s.error.as_ref()));
        let state = snapshot.map(|s| &s.state);
        let failed = error.is_some() || matches!(state, Some(PlaybackState::Failed));
        let status = if failed {
            "Unavailable"
        } else {
            state_label(state)
        };
        // A live player shows through a transparent stage; everything GPUI
        // paints around it carries its own background instead.
        let transparent = self.video_layer_wanted();
        let message = if failed {
            "Cannot play this video in the gallery. Try the system player."
        } else {
            "Paused. Press Play to reopen this video."
        };
        let strip = self.filmstrip_indices(index);
        let lightbox = rgb(t.lightbox);
        let centered = || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(rgb(t.text_muted))
        };

        let header = div()
            .bg(lightbox)
            .child(self.render_video_header(index, item, status, window, cx));
        let body = if transparent {
            let entity = cx.entity();
            canvas(
                move |bounds, window, cx| {
                    entity.update(cx, |this, cx| this.sync_video_stage(bounds, window, cx))
                },
                |_, _, _, _| {},
            )
            .size_full()
            .into_any_element()
        } else {
            centered().size_full().child(message).into_any_element()
        };
        let loading = (transparent && !self.video.first_frame)
            .then(|| centered().absolute().inset_0().child("Loading video…"));
        let error_note = error.map(|error| {
            div()
                .absolute()
                .bottom_4()
                .left_4()
                .right_4()
                .p_3()
                .rounded_md()
                .bg(rgb(t.surface))
                .text_sm()
                .child(error.clone())
        });
        let stage = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .child(body)
            .children(loading)
            .children(error_note);
        let controls = div()
            .bg(lightbox)
            .child(self.render_video_controls(snapshot, failed, cx));
        let filmstrip = div()
            .bg(lightbox)
            .child(self.render_filmstrip(index, &strip, cx));
        let hints = div()
            .px_4()
            .py_2()
            .bg(lightbox)
            .text_xs()
            .text_color(rgb(t.text_dim))
            .child("Space play/pause  ·  ← → prev/next  ·  Shift ← → seek  ·  ↑ ↓ volume  ·  M mute  ·  Esc back");

        div()
            .id("video-lightbox")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .when(!transparent, |s| s.bg(lightbox))
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(header)
            .child(stage)
            .child(controls)
            .child(filmstrip)
            .child(hints)
            .into_any_element()
    }

    fn render_video_header(
        &self,
        index: usize,
        item: &MediaItem,
        status: &str,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = Theme::current();
        let starred = self.is_favorite(&item.path);
        let fullscreen = window.is_fullscreen();
        div()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .px_4()
            .py_2()
            .gap_x_3()
            .gap_y_2()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .id("video-name")
                            .text_sm()
                            .text_color(rgb(t.accent_soft))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.rename_focused(&RenameFocused, window, cx);
                            }))
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_sm()
                            .text_color(rgb(t.text_dim))
                            .whitespace_nowrap()
                            .child(format!("{}  ·  {status}", self.media_position(index))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(segmented().child(seg(
                        "video-star",
                        if starred { "★ Starred" } else { "☆ Star" },
                        starred,
                        cx,
                        |this, _, window, cx| this.toggle_star(&ToggleStar, window, cx),
                    )))
                    .child(
                        segmented()
                            .child(seg(
                                "video-external",
                                "Open in system player",
                                false,
                                cx,
                                |this, _, window, cx| this.play_in_system(window, cx),
                            ))
                            .child(seg(
                                "video-fullscreen",
                                if fullscreen {
                                    "Exit full screen"
                                } else {
                                    "Full screen"
                                },
                                fullscreen,
                                cx,
                                |this, _, window, cx| {
                                    this.toggle_fullscreen(&ToggleFullscreen, window, cx)
                                },
                            )),
                    )
                    .child(segmented().child(seg(
                        "video-close",
                        "Close",
                        false,
                        cx,
                        |this, _, _, cx| {
                            this.reset_viewer(cx);
                            this.selected = None;
                            this.stop_slideshow();
                            cx.notify();
                        },
                    ))),
            )
    }

    fn render_video_controls(
        &self,
        snapshot: Option<&VideoSnapshot>,
        failed: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = Theme::current();
        let state = snapshot.map(|s| &s.state);
        let position = snapshot.map_or(0.0, |s| s.position);
        let duration = snapshot
            .and_then(|s| s.duration)
            .filter(|d| d.is_finite() && *d > 0.0);
        let volume = self.video.volume;
        let muted = self.video.muted;
        let playing = self
            .video
            .player
            .as_ref()
            .is_some_and(VideoPlayer::wants_playback);
        let play_label = if failed {
            "Retry"
        } else if playing {
            "Pause"
        } else if matches!(state, Some(PlaybackState::Ended)) {
            "Replay"
        } else {
            "Play"
        };
        let can_seek = snapshot.is_some() && !failed && duration.is_some();
        div()
            .px_4()
            .py_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.render_video_seek(position, duration, can_seek, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(segmented().child(seg(
                                "video-prev",
                                "← Prev",
                                false,
                                cx,
                                |this, _, _, cx| this.step_image(-1, cx),
                            )))
                            .child(btn(
                                "video-play",
                                play_label,
                                playing,
                                true,
                                cx,
                                |this, _, _, cx| this.toggle_video_playback(cx),
                            ))
                            .child(segmented().child(seg(
                                "video-next",
                                "Next →",
                                false,
                                cx,
                                |this, _, _, cx| this.step_image(1, cx),
                            )))
                            .child(
                                segmented()
                                    .child(self.video_seek_button(
                                        "video-back",
                                        "−5s",
                                        -5.0,
                                        can_seek,
                                        cx,
                                    ))
                                    .child(self.video_seek_button(
                                        "video-forward",
                                        "+5s",
                                        5.0,
                                        can_seek,
                                        cx,
                                    )),
                            )
                            .child(div().text_sm().text_color(rgb(t.text_muted)).child(format!(
                                "{} / {}",
                                time_label(Some(position)),
                                time_label(duration)
                            ))),
                    )
                    .child(
                        segmented()
                            .child(seg(
                                "video-mute",
                                if muted { "Unmute" } else { "Mute" },
                                muted,
                                cx,
                                |this, _, _, cx| this.toggle_video_mute(cx),
                            ))
                            .child(seg(
                                "video-volume-down",
                                "−",
                                false,
                                cx,
                                |this, _, _, cx| this.change_video_volume(-0.05, cx),
                            ))
                            .child(
                                div()
                                    .w(px(40.))
                                    .flex()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child(format!("{:.0}%", volume * 100.0)),
                            )
                            .child(seg("video-volume-up", "+", false, cx, |this, _, _, cx| {
                                this.change_video_volume(0.05, cx)
                            })),
                    ),
            )
    }

    fn video_seek_button(
        &self,
        id: &'static str,
        label: &'static str,
        delta: f64,
        enabled: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        if enabled {
            seg(id, label, false, cx, move |this, _, _, cx| {
                this.seek_video_by(delta, cx)
            })
            .into_any_element()
        } else {
            seg_disabled(id, label).into_any_element()
        }
    }

    /// Use the actual painted bounds so a click seeks correctly after window resizing.
    /// A press starts the scrub; after that the drag follows the pointer at
    /// window level, so it keeps tracking (and clamps) off the 20 px bar and
    /// any release ends it.
    fn render_video_seek(
        &self,
        position: f64,
        duration: Option<f64>,
        enabled: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = Theme::current();
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let painted_bounds = bounds.clone();
        let identity = self.video.identity.clone();
        let entity = cx.entity();
        div()
            .id("video-seek")
            .h(px(20.0))
            .w_full()
            .relative()
            .when(enabled, |s| s.cursor_pointer())
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(8.0))
                    .h(px(4.0))
                    .rounded_md()
                    .bg(rgb(t.btn_active)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(8.0))
                    .h(px(4.0))
                    .w(relative(timeline_fraction(position, duration)))
                    .rounded_md()
                    .bg(rgb(t.accent)),
            )
            .child(
                canvas(
                    move |area, _, _| painted_bounds.set(Some(area)),
                    move |area, _, window, _| follow_scrub(entity, area, window),
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if !enabled
                        || !identity
                            .as_ref()
                            .is_some_and(|id| this.video_session_current(id))
                    {
                        return;
                    }
                    if let Some(fraction) = seek_fraction(bounds.get(), event.position.x) {
                        this.scrub_video(fraction, cx);
                    }
                }),
            )
    }
}

/// Window-wide listeners for an active scrub, registered on every paint of
/// the bar. Capture phase so no element can swallow the events. A move with
/// the button already up means the release was lost (e.g. Cmd-Tab mid-drag).
fn follow_scrub(entity: Entity<Gallery>, area: Bounds<Pixels>, window: &mut Window) {
    let move_entity = entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        move_entity.update(cx, |this, cx| {
            if !this.video.player.as_ref().is_some_and(|p| p.is_scrubbing()) {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                this.end_video_scrub(cx);
            } else if let Some(fraction) = seek_fraction(Some(area), event.position.x) {
                this.scrub_video(fraction, cx);
            }
        });
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            entity.update(cx, |this, cx| this.end_video_scrub(cx));
        }
    });
}

/// Where `x` falls along the painted bar, as a fraction of its width.
fn seek_fraction(area: Option<Bounds<Pixels>>, x: Pixels) -> Option<f64> {
    let area = area?;
    click_fraction((x - area.origin.x).into(), area.size.width.into())
}

fn state_label(state: Option<&PlaybackState>) -> &'static str {
    match state {
        Some(PlaybackState::Loading) => "Loading",
        Some(PlaybackState::Playing) => "Playing",
        Some(PlaybackState::Waiting) => "Waiting",
        Some(PlaybackState::Ended) => "Ended",
        Some(PlaybackState::Failed) => "Unavailable",
        Some(PlaybackState::Paused) | None => "Paused",
    }
}

fn timeline_fraction(position: f64, duration: Option<f64>) -> f32 {
    match duration {
        Some(duration) if duration.is_finite() && duration > 0.0 && position.is_finite() => {
            (position / duration).clamp(0.0, 1.0) as f32
        }
        _ => 0.0,
    }
}

fn click_fraction(offset: f32, width: f32) -> Option<f64> {
    (offset.is_finite() && width.is_finite() && width > 0.0)
        .then(|| f64::from((offset / width).clamp(0.0, 1.0)))
}

fn time_label(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| s.is_finite() && *s >= 0.0) else {
        return "--:--".into();
    };
    let seconds = seconds as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size, Bounds};

    use super::{click_fraction, seek_fraction, timeline_fraction};

    #[test]
    fn timeline_uses_actual_width_and_clamps_clicks_and_playhead() {
        assert_eq!(click_fraction(150.0, 300.0), Some(0.5));
        assert_eq!(click_fraction(150.0, 600.0), Some(0.25));
        assert_eq!(click_fraction(-5.0, 300.0), Some(0.0));
        assert_eq!(click_fraction(350.0, 300.0), Some(1.0));
        assert_eq!(click_fraction(0.0, 0.0), None);
        assert_eq!(timeline_fraction(12.0, Some(10.0)), 1.0);
        assert_eq!(timeline_fraction(5.0, None), 0.0);
    }

    #[test]
    fn drag_past_either_end_of_the_bar_clamps_to_start_and_end() {
        let bar = Some(Bounds::new(point(px(16.), px(0.)), size(px(200.), px(20.))));
        assert_eq!(seek_fraction(bar, px(116.)), Some(0.5));
        assert_eq!(seek_fraction(bar, px(-40.)), Some(0.0));
        assert_eq!(seek_fraction(bar, px(900.)), Some(1.0));
        assert_eq!(seek_fraction(None, px(50.)), None);
    }
}
