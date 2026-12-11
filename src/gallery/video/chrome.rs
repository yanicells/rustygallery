//! Auto-hide timing for player chrome (D10, §7): hides 2.5 s after the last
//! pointer move while playing, never while paused, over chrome, scrubbing, or
//! with a menu open. Both the gallery and the playhead read this state so
//! their 150 ms fades stay in step.

use std::time::{Duration, Instant};

use gpui::{Animation, AnimationExt, Context, IntoElement, Styled};

use crate::gallery::Gallery;

/// Chrome fades out after this long without pointer movement.
const IDLE: Duration = Duration::from_millis(2500);
/// Chrome fades in and out together over this long.
pub(super) const FADE: Duration = Duration::from_millis(150);

pub(in crate::gallery) struct Chrome {
    /// Shown, or fading in.
    pub(super) shown: bool,
    /// Still drawn while fading out.
    pub(super) fading_out: bool,
    /// Bumped on every show or hide, so each fade is a new animation.
    pub(super) gen: u64,
    /// The pointer is over a chrome surface (top bar, bottom bar, scrubber).
    pub(super) over: bool,
    last_move: Instant,
    timer_running: bool,
}

impl Default for Chrome {
    fn default() -> Self {
        Self {
            shown: true,
            fading_out: false,
            gen: 0,
            over: false,
            last_move: Instant::now(),
            timer_running: false,
        }
    }
}

impl Chrome {
    /// Whether chrome is drawn at all this frame.
    pub(super) fn drawn(&self) -> bool {
        self.shown || self.fading_out
    }

    pub(super) fn reset_visible(&mut self) {
        self.shown = true;
        self.fading_out = false;
        self.over = false;
        self.last_move = Instant::now();
        self.gen += 1;
    }
}

/// Wraps chrome in the shared fade: in when shown, out while hiding.
pub(super) fn fade<E: IntoElement + Styled + 'static>(
    element: E,
    id: &'static str,
    chrome: &Chrome,
) -> impl IntoElement {
    fade_state(element, id, chrome.shown, chrome.gen)
}

pub(super) fn fade_state<E: IntoElement + Styled + 'static>(
    element: E,
    id: &'static str,
    showing: bool,
    gen: u64,
) -> impl IntoElement {
    element.with_animation((id, gen), Animation::new(FADE), move |element, delta| {
        element.opacity(if showing { delta } else { 1.0 - delta })
    })
}

impl Gallery {
    /// Shows chrome now and restarts the idle countdown. Cheap to call on
    /// every pointer move: it renders only when visibility changes.
    pub(in crate::gallery) fn wake_chrome(&mut self, cx: &mut Context<Self>) {
        let chrome = &mut self.video.chrome;
        chrome.last_move = Instant::now();
        if !chrome.shown {
            chrome.shown = true;
            chrome.fading_out = false;
            chrome.gen += 1;
            self.notify_playhead(cx);
            cx.notify();
        }
        self.arm_chrome_timer(cx);
    }

    /// Tracks whether the pointer sits on chrome, which keeps it up.
    pub(in crate::gallery) fn set_pointer_over_chrome(&mut self, over: bool) {
        self.video.chrome.over = over;
    }

    /// Chrome may hide only while a clip plays with nothing holding it up:
    /// never while paused, over chrome, scrubbing, dragging volume, or with a menu open.
    fn chrome_may_hide(&self) -> bool {
        self.video_stage_up()
            && !self.video.chrome.over
            && !self.video.speed_menu_open
            && !self.video.volume_dragging
            && self
                .video
                .player
                .as_ref()
                .is_some_and(|player| player.wants_playback() && !player.is_scrubbing())
    }

    pub(super) fn arm_chrome_timer(&mut self, cx: &mut Context<Self>) {
        if self.video.chrome.timer_running {
            return;
        }
        self.video.chrome.timer_running = true;
        cx.spawn(async move |this, cx| loop {
            let wait = this
                .update(cx, |this, _| {
                    IDLE.saturating_sub(this.video.chrome.last_move.elapsed())
                })
                .unwrap_or_default();
            cx.background_executor()
                .timer(wait.max(Duration::from_millis(50)))
                .await;
            let done = this
                .update(cx, |this, cx| {
                    if this.selected.is_none() || !this.video_stage_up() {
                        this.video.chrome.timer_running = false;
                        return true;
                    }
                    if this.video.chrome.last_move.elapsed() < IDLE {
                        return false;
                    }
                    if !this.chrome_may_hide() {
                        // Check again later: playback may start, or the
                        // pointer leave the bar, without moving.
                        this.video.chrome.last_move = Instant::now();
                        return false;
                    }
                    this.hide_chrome(cx);
                    this.video.chrome.timer_running = false;
                    true
                })
                .unwrap_or(true);
            if done {
                break;
            }
        })
        .detach();
    }

    /// `H`: hides or shows the chrome immediately (D10).
    pub(super) fn toggle_chrome_now(&mut self, cx: &mut Context<Self>) {
        if self.video.chrome.shown {
            self.video.speed_menu_open = false;
            self.hide_chrome(cx);
        } else {
            self.wake_chrome(cx);
        }
    }

    pub(super) fn hide_chrome(&mut self, cx: &mut Context<Self>) {
        let chrome = &mut self.video.chrome;
        chrome.shown = false;
        chrome.fading_out = true;
        chrome.gen += 1;
        let gen = chrome.gen;
        crate::app::hide_cursor_until_moved();
        self.notify_playhead(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FADE).await;
            this.update(cx, |this, cx| {
                if this.video.chrome.gen == gen {
                    this.video.chrome.fading_out = false;
                    this.notify_playhead(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
