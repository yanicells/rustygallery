//! The scrubber and the clock: the only player parts that change while a clip
//! plays. They are their own view so a playhead tick never re-renders the
//! gallery (see `app::shell`). The bar around them leaves their slots free;
//! the geometry below is shared with `view.rs`.

use std::{
    cell::Cell,
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use futures::StreamExt;
use gpui::{
    canvas, div, img, prelude::*, px, relative, rgba, Bounds, Context, DispatchPhase, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, RenderImage, ScrollDelta,
    ScrollWheelEvent, Task, WeakEntity, Window,
};

use crate::gallery::Gallery;
use crate::media::video::PreviewStrip;

use super::{chrome, time};

/// Side inset of the scrubber and the bar.
pub(super) const SIDE: f32 = 18.0;
/// The bar row and the space under it.
pub(super) const BAR_H: f32 = 44.0;
pub(super) const BAR_BOTTOM: f32 = 10.0;
/// The scrubber's hit area, sitting directly on the bar.
const SCRUB_H: f32 = 24.0;
pub(super) const SCRUB_BOTTOM: f32 = BAR_BOTTOM + BAR_H;
/// The play button, then the clock slot beside it.
pub(super) const PLAY_W: f32 = 38.0;
pub(super) const CLOCK_GAP: f32 = 6.0;
pub(super) const CLOCK_W: f32 = 148.0;

/// Pixel delta treated as one wheel notch on a trackpad.
const NOTCH_PX: f32 = 40.0;
/// Hover preview thumbnail long edge (§7) and LRU clip limit.
const PREVIEW_LONG_EDGE: f32 = 160.0;
const PREVIEW_BUCKETS: usize = 100;
const PREVIEW_LRU: usize = 2;

pub(in crate::gallery) struct Playhead {
    gallery: WeakEntity<Gallery>,
    /// The clock shows time left instead of time played.
    remaining: bool,
    /// Pointer over the scrubber, as a fraction of its width.
    hover: Option<f64>,
    /// The scrubber's painted bounds, for mapping pointer x to time.
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Pixel scroll not yet worth a whole notch.
    wheel: f32,
    /// Two-clip LRU of keyframe preview strips, opened lazily on hover (§7).
    strips: VecDeque<(PathBuf, Arc<PreviewStrip>)>,
    /// Keeps the preview wake task alive while a strip is filling.
    _preview_wake: Option<Task<()>>,
}

impl Playhead {
    pub(in crate::gallery) fn new(gallery: WeakEntity<Gallery>) -> Self {
        Self {
            gallery,
            remaining: false,
            hover: None,
            track: Rc::new(Cell::new(None)),
            wheel: 0.0,
            strips: VecDeque::new(),
            _preview_wake: None,
        }
    }

    fn ensure_strip(
        &mut self,
        path: &Path,
        duration: f64,
        cx: &mut Context<Self>,
    ) -> Arc<PreviewStrip> {
        if let Some(pos) = self.strips.iter().position(|(p, _)| p == path) {
            if pos > 0 {
                if let Some(entry) = self.strips.remove(pos) {
                    self.strips.push_front(entry);
                }
            }
            return self.strips[0].1.clone();
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let wake = Arc::new(move || {
            let _ = tx.unbounded_send(());
        });
        let strip = Arc::new(PreviewStrip::open(path, duration, PREVIEW_BUCKETS, wake));
        self.strips.push_front((path.to_path_buf(), strip.clone()));
        while self.strips.len() > PREVIEW_LRU {
            self.strips.pop_back();
        }
        self._preview_wake = Some(cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                while rx.try_recv().is_ok() {}
                let ok = this.update(cx, |_, cx| cx.notify()).is_ok();
                if !ok {
                    break;
                }
            }
        }));
        strip
    }

    /// Whole notches in `delta`, keeping the remainder of pixel scrolls.
    fn notches(&mut self, delta: ScrollDelta) -> i32 {
        let amount = match delta {
            ScrollDelta::Lines(lines) => lines.y + lines.x,
            ScrollDelta::Pixels(pixels) => {
                self.wheel += f32::from(pixels.y + pixels.x) / NOTCH_PX;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                return whole as i32;
            }
        };
        amount.round() as i32
    }
}

/// What the playhead shows, read from the gallery each render.
struct Shown {
    position: f64,
    duration: Option<f64>,
    buffered: Option<f64>,
    tenths: bool,
    seekable: bool,
    scrubbing: bool,
}

impl Render for Playhead {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(gallery) = self.gallery.upgrade() else {
            return div().into_any_element();
        };
        let g = gallery.read(cx);
        if !g.video_stage_up() || !g.video.chrome.drawn() {
            self.hover = None;
            return div().into_any_element();
        }
        let Some(player) = g.video.player.as_ref() else {
            return div().into_any_element();
        };
        let snapshot = player.snapshot();
        let clip_path = g.current_video_path().map(Path::to_path_buf);
        let shown = Shown {
            position: snapshot.position,
            duration: snapshot.duration.filter(|d| d.is_finite() && *d > 0.0),
            buffered: snapshot.buffered,
            tenths: g.video.stepping_tenths,
            seekable: snapshot.duration.is_some(),
            scrubbing: player.is_scrubbing(),
        };
        let fade_shown = g.video.chrome.shown;
        let fade_gen = g.video.chrome.gen;
        let preview_frac = self.hover.or_else(|| {
            shown
                .scrubbing
                .then(|| f64::from(fraction_of(shown.position, shown.duration)))
        });
        let hover_preview = match (preview_frac, shown.duration, clip_path.as_deref()) {
            (Some(frac), Some(duration), Some(path)) => {
                let seconds = (duration * frac).clamp(0.0, duration);
                let strip = self.ensure_strip(path, duration, cx);
                let thumb = strip.nearest(seconds);
                Some(self.render_hover_preview(frac, seconds, duration, thumb))
            }
            _ => None,
        };
        let root = div()
            .absolute()
            .inset_0()
            .children(hover_preview)
            .child(self.render_scrubber(&shown, cx))
            .child(self.render_clock(&shown, cx));
        chrome::fade_state(root, "playhead-fade", fade_shown, fade_gen).into_any_element()
    }
}

impl Playhead {
    fn render_hover_preview(
        &self,
        fraction: f64,
        seconds: f64,
        duration: f64,
        thumb: Option<Arc<RenderImage>>,
    ) -> impl IntoElement {
        let (thumb_w, thumb_h) = preview_dimensions(thumb.as_deref());
        let track_w = self
            .track
            .get()
            .map_or(0.0_f32, |b| f32::from(b.size.width));
        let card_w = thumb_w.max(108.0);
        let center_x = SIDE + track_w * fraction as f32;
        let max_left = (SIDE + track_w - card_w).max(SIDE);
        let left_x = (center_x - card_w / 2.0).clamp(SIDE, max_left);
        let hours = duration >= 3600.0;
        let at = time::clock(seconds, hours, false);
        let left_label = time::remaining(seconds, duration, hours);

        div()
            .absolute()
            .left(px(left_x))
            .bottom(px(SCRUB_BOTTOM + SCRUB_H + 6.0))
            .w(px(card_w))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .child(
                div()
                    .w(px(thumb_w))
                    .h(px(thumb_h))
                    .rounded(px(7.0))
                    .overflow_hidden()
                    .bg(rgba(0x141418f0))
                    .border(px(1.5))
                    .border_color(rgba(0xffffffe8))
                    .shadow_lg()
                    .when_some(thumb, |s, thumb| {
                        s.child(img(thumb).size_full().object_fit(ObjectFit::Contain))
                    }),
            )
            .child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x18181ceb))
                    .border_1()
                    .border_color(rgba(0xffffff24))
                    .shadow_md()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(11.5))
                    .map(with_tabular)
                    .whitespace_nowrap()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(0xffffffff))
                            .child(at),
                    )
                    .child(div().text_color(rgba(0xffffff99)).child(left_label)),
            )
    }

    fn render_scrubber(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement {
        let fraction = fraction_of(shown.position, shown.duration);
        let buffered = shown
            .buffered
            .map_or(0.0, |b| fraction_of(b, shown.duration))
            .max(fraction);
        let hot = shown.seekable && (self.hover.is_some() || shown.scrubbing);
        let track_h = if hot { 8.0 } else { 4.0 };
        let track = self.track.clone();
        let painted = self.track.clone();
        let gallery = self.gallery.clone();
        let seekable = shown.seekable;
        div()
            .id("scrubber")
            .occlude()
            .absolute()
            .left(px(SIDE))
            .right(px(SIDE))
            .bottom(px(SCRUB_BOTTOM))
            .h(px(SCRUB_H))
            .when(seekable, |s| s.cursor_pointer())
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px((SCRUB_H - track_h) / 2.0))
                    .h(px(track_h))
                    .rounded(px(track_h / 2.0))
                    .bg(rgba(0xffffff38))
                    .overflow_hidden()
                    .when(buffered > 0.0, |s| {
                        s.child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(relative(buffered))
                                .bg(rgba(0xffffff42)),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(relative(fraction))
                            .bg(rgba(0xffffffff)),
                    ),
            )
            .when(hot, |s| {
                s.child(
                    div()
                        .absolute()
                        .left(relative(fraction))
                        .top(px(SCRUB_H / 2.0 - 8.0))
                        .ml(px(-8.0))
                        .size(px(16.0))
                        .rounded_full()
                        .bg(rgba(0xffffffff))
                        .shadow_md(),
                )
            })
            .child(
                canvas(
                    move |area, _, _| painted.set(Some(area)),
                    move |area, _, window, _| follow_scrub(gallery, area, window),
                )
                .absolute()
                .inset_0(),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.hover = None;
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let hover = seek_fraction(track.get(), event.position.x);
                if this.hover != hover {
                    this.hover = hover;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let Some(fraction) = seek_fraction(this.track.get(), event.position.x) else {
                        return;
                    };
                    if let Some(gallery) = this.gallery.upgrade() {
                        gallery.update(cx, |g, cx| g.scrub_video(fraction, cx));
                    }
                }),
            )
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                cx.stop_propagation();
                let notches = this.notches(event.delta);
                if notches == 0 {
                    return;
                }
                if let Some(gallery) = this.gallery.upgrade() {
                    gallery.update(cx, |g, cx| g.seek_video_by(5.0 * f64::from(notches), cx));
                }
            }))
    }

    fn render_clock(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement {
        let (current, total) =
            time::position_label(shown.position, shown.duration, self.remaining, shown.tenths);
        div()
            .id("clock")
            .occlude()
            .absolute()
            .left(px(SIDE + PLAY_W + CLOCK_GAP))
            .bottom(px(BAR_BOTTOM))
            .h(px(BAR_H))
            .w(px(CLOCK_W))
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(13.0))
            .whitespace_nowrap()
            .cursor_pointer()
            .map(with_tabular)
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffff))
                    .child(current),
            )
            .child(
                div()
                    .text_color(rgba(0xffffff8c))
                    .child(format!("/ {total}")),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.remaining = !this.remaining;
                cx.notify();
            }))
    }
}

/// Fitted preview size with `PREVIEW_LONG_EDGE` as the longest side (§7).
fn preview_dimensions(thumb: Option<&RenderImage>) -> (f32, f32) {
    let Some(thumb) = thumb else {
        return (PREVIEW_LONG_EDGE, PREVIEW_LONG_EDGE * 9.0 / 16.0);
    };
    let size = thumb.size(0);
    let w = size.width.0.max(1) as f32;
    let h = size.height.0.max(1) as f32;
    let scale = PREVIEW_LONG_EDGE / w.max(h);
    ((w * scale).round(), (h * scale).round())
}

/// Tabular digits, so a ticking clock keeps its width.
pub(super) fn with_tabular<E: Styled>(mut element: E) -> E {
    element.style().text.get_or_insert_default().font_features = Some(gpui::FontFeatures(
        std::sync::Arc::new(vec![("tnum".into(), 1)]),
    ));
    element
}

/// Window-wide listeners for an active scrub, registered on every paint of
/// the scrubber. Capture phase so no element can swallow the events. A move
/// with the button already up means the release was lost (e.g. Cmd-Tab
/// mid-drag).
fn follow_scrub(gallery: WeakEntity<Gallery>, area: Bounds<Pixels>, window: &mut Window) {
    let moves = gallery.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let _ = moves.update(cx, |g, cx| {
            if !g.video.player.as_ref().is_some_and(|p| p.is_scrubbing()) {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                g.end_video_scrub(cx);
            } else if let Some(fraction) = seek_fraction(Some(area), event.position.x) {
                g.scrub_video(fraction, cx);
            }
        });
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            let _ = gallery.update(cx, |g, cx| g.end_video_scrub(cx));
        }
    });
}

/// Where `x` falls along the painted track, as a fraction of its width.
pub(super) fn seek_fraction(area: Option<Bounds<Pixels>>, x: Pixels) -> Option<f64> {
    let area = area?;
    let offset = f32::from(x - area.origin.x);
    let width = f32::from(area.size.width);
    (offset.is_finite() && width.is_finite() && width > 0.0)
        .then(|| f64::from((offset / width).clamp(0.0, 1.0)))
}

fn fraction_of(position: f64, duration: Option<f64>) -> f32 {
    match duration {
        Some(duration) if position.is_finite() => (position / duration).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size, Bounds};

    use super::{fraction_of, seek_fraction};

    #[test]
    fn pointer_positions_clamp_to_the_track() {
        let bar = Some(Bounds::new(point(px(18.), px(0.)), size(px(200.), px(24.))));
        assert_eq!(seek_fraction(bar, px(118.)), Some(0.5));
        assert_eq!(seek_fraction(bar, px(-40.)), Some(0.0));
        assert_eq!(seek_fraction(bar, px(900.)), Some(1.0));
        assert_eq!(seek_fraction(None, px(50.)), None);
        assert_eq!(fraction_of(12.0, Some(10.0)), 1.0);
        assert_eq!(fraction_of(5.0, None), 0.0);
    }
}
