//! User commands on the inline player: play/pause, seeks, scrubbing, volume
//! and mute, plus the keyboard actions that trigger them.

use std::time::{Duration, Instant};

use gpui::{Context, Window};

use crate::gallery::{
    Gallery, VideoFrameBack, VideoFrameForward, VideoMute, VideoSeekBack, VideoSeekBack10,
    VideoSeekEnd, VideoSeekForward, VideoSeekForward10, VideoSeekStart, VideoSpeedDown,
    VideoSpeedUp, VideoToggleChrome, VideoToggleLoop, VideoTogglePlayback, VideoVolumeDown,
    VideoVolumeUp,
};
use crate::media::video::{step_speed_preset, PlaybackState, RATE_RANGE};

use super::{speed_label, VideoClose};

/// Coalesce rapid held frame-step key repeats.
const FRAME_STEP_COALESCE: Duration = Duration::from_millis(30);

impl Gallery {
    pub(in crate::gallery) fn toggle_video_playback(&mut self, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked()
            || self.selected_video_path().is_none()
            || !self.prefs.video_inline
        {
            return;
        }
        let retry = self
            .video
            .player
            .as_ref()
            .is_none_or(|player| matches!(player.snapshot().state, PlaybackState::Failed));
        if retry {
            self.close_video(VideoClose::Reopen);
            self.prepare_video(cx);
        }
        if let Some(player) = self.video.player.as_mut() {
            player.toggle_playback();
        }
        self.video.stepping_tenths = false;
        self.wake_chrome(cx);
        self.notify_playhead(cx);
        cx.notify();
    }

    fn seek_video(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        if let Some(player) = self.video.player.as_mut() {
            player.seek(seconds);
            self.video.stepping_tenths = false;
            self.notify_playhead(cx);
            cx.notify();
        }
    }

    /// Timeline drag: chases `fraction` of the duration while the button is held.
    pub(super) fn scrub_video(&mut self, fraction: f64, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        if let Some(player) = self.video.player.as_mut() {
            if let Some(duration) = player.snapshot().duration {
                player.scrub(duration * fraction);
                self.video.stepping_tenths = false;
                self.notify_playhead(cx);
            }
        }
    }

    pub(super) fn end_video_scrub(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = self.video.player.as_mut().filter(|p| p.is_scrubbing()) {
            player.end_scrub();
            self.notify_playhead(cx);
            cx.notify();
        }
    }

    /// Drops a drag whose release may never arrive, such as when the window
    /// loses focus mid-drag. The video stays paused where the drag left it.
    pub(in crate::gallery) fn cancel_video_scrub(&mut self) {
        if let Some(player) = self.video.player.as_mut() {
            player.cancel_scrub();
        }
        self.video.volume_dragging = false;
    }

    pub(super) fn seek_video_by(&mut self, delta: f64, cx: &mut Context<Self>) {
        if let Some(player) = &self.video.player {
            self.seek_video(player.snapshot().position + delta, cx);
        }
    }

    pub(super) fn step_video_frame(&mut self, frames: i32, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        let now = Instant::now();
        if self
            .video
            .last_frame_step
            .is_some_and(|last| now.duration_since(last) < FRAME_STEP_COALESCE)
        {
            return;
        }
        self.video.last_frame_step = Some(now);
        if let Some(player) = self.video.player.as_mut() {
            player.step_frame(frames);
            self.video.stepping_tenths = true;
            self.wake_chrome(cx);
            self.notify_playhead(cx);
            cx.notify();
        }
    }

    pub(super) fn set_video_rate(&mut self, rate: f32, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked()
            || self.selected_video_path().is_none()
            || !rate.is_finite()
        {
            return;
        }
        let clamped = rate.clamp(RATE_RANGE.0, RATE_RANGE.1);
        self.video.rate = clamped;
        if let Some(player) = self.video.player.as_mut() {
            player.set_rate(clamped);
        }
        self.show_video_osd(speed_label(clamped), cx);
    }

    pub(super) fn step_video_speed(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = step_speed_preset(self.video.rate, delta);
        self.set_video_rate(next, cx);
    }

    pub(super) fn toggle_speed_menu(&mut self, cx: &mut Context<Self>) {
        if self.selected_video_path().is_none() {
            return;
        }
        self.video.speed_menu_open = !self.video.speed_menu_open;
        self.wake_chrome(cx);
        cx.notify();
    }

    pub(super) fn toggle_video_loop(&mut self, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        let (currently_looping, _) = self.effective_video_loop();
        let next = !currently_looping;
        self.video.loop_override = Some(next);
        self.sync_video_loop();
        self.show_video_osd(if next { "Loop On" } else { "Loop Off" }, cx);
    }

    fn apply_video_volume(
        &mut self,
        volume: f32,
        persist: bool,
        show_osd: bool,
        cx: &mut Context<Self>,
    ) {
        if self.player_shortcuts_blocked()
            || self.selected_video_path().is_none()
            || !volume.is_finite()
        {
            return;
        }
        let clamped = volume.clamp(0.0, 1.0);
        self.video.volume = clamped;
        if clamped > 0.0 && self.video.muted {
            self.video.muted = false;
            self.prefs.video_muted = false;
            if let Some(player) = self
                .video
                .player
                .as_mut()
                .filter(|player| player.snapshot().state != PlaybackState::Failed)
            {
                player.set_muted(false);
            }
        }
        self.prefs.video_volume = clamped;
        if persist {
            self.prefs.save();
        }
        if let Some(player) = self
            .video
            .player
            .as_mut()
            .filter(|player| player.snapshot().state != PlaybackState::Failed)
        {
            player.set_volume(self.video.volume);
        }
        if show_osd {
            self.show_video_osd(format!("Volume {:.0}%", clamped * 100.0), cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn drag_video_volume(&mut self, fraction: f32, cx: &mut Context<Self>) {
        self.video.volume_dragging = true;
        self.apply_video_volume(fraction, false, false, cx);
    }

    pub(super) fn end_video_volume_drag(&mut self, cx: &mut Context<Self>) {
        if self.video.volume_dragging {
            self.video.volume_dragging = false;
            self.prefs.save();
            cx.notify();
        }
    }

    pub(in crate::gallery) fn change_video_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.apply_video_volume(self.video.volume + delta, true, true, cx);
    }

    pub(super) fn toggle_video_mute(&mut self, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        self.video.muted = !self.video.muted;
        self.prefs.video_muted = self.video.muted;
        self.prefs.save();
        if let Some(player) = self
            .video
            .player
            .as_mut()
            .filter(|player| player.snapshot().state != PlaybackState::Failed)
        {
            player.set_muted(self.video.muted);
        }
        let label = if self.video.muted {
            "Muted".into()
        } else {
            format!("Volume {:.0}%", self.video.volume * 100.0)
        };
        self.show_video_osd(label, cx);
    }

    pub(in crate::gallery) fn video_toggle_playback(
        &mut self,
        _: &VideoTogglePlayback,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_video_playback(cx);
    }

    pub(in crate::gallery) fn video_seek_back(
        &mut self,
        _: &VideoSeekBack,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seek_video_by(-5.0, cx);
    }

    pub(in crate::gallery) fn video_seek_forward(
        &mut self,
        _: &VideoSeekForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seek_video_by(5.0, cx);
    }

    pub(in crate::gallery) fn video_seek_back_10(
        &mut self,
        _: &VideoSeekBack10,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seek_video_by(-10.0, cx);
        self.show_video_osd("−10s", cx);
    }

    pub(in crate::gallery) fn video_seek_forward_10(
        &mut self,
        _: &VideoSeekForward10,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seek_video_by(10.0, cx);
        self.show_video_osd("+10s", cx);
    }

    pub(in crate::gallery) fn video_frame_back(
        &mut self,
        _: &VideoFrameBack,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frame(-1, cx);
    }

    pub(in crate::gallery) fn video_frame_forward(
        &mut self,
        _: &VideoFrameForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frame(1, cx);
    }

    pub(in crate::gallery) fn video_speed_down(
        &mut self,
        _: &VideoSpeedDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_speed(-1, cx);
    }

    pub(in crate::gallery) fn video_speed_up(
        &mut self,
        _: &VideoSpeedUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_speed(1, cx);
    }

    pub(super) fn restart_video_from_start(&mut self, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        self.dismiss_resume_pill();
        if let Some(path) = self.video.identity.as_ref().map(|id| id.path.clone()) {
            if self.video.positions.clear_clip(&path) {
                self.sync_persisted_positions();
            }
        }
        self.seek_video(0.0, cx);
    }

    pub(in crate::gallery) fn video_seek_start(
        &mut self,
        _: &VideoSeekStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.restart_video_from_start(cx);
    }

    pub(in crate::gallery) fn video_seek_end(
        &mut self,
        _: &VideoSeekEnd,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(duration) = self
            .video
            .player
            .as_ref()
            .and_then(|p| p.snapshot().duration)
        {
            self.seek_video(duration, cx);
        }
    }

    pub(in crate::gallery) fn video_toggle_loop(
        &mut self,
        _: &VideoToggleLoop,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_video_loop(cx);
    }

    pub(in crate::gallery) fn video_toggle_chrome(
        &mut self,
        _: &VideoToggleChrome,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        self.toggle_chrome_now(cx);
    }

    pub(in crate::gallery) fn video_mute(
        &mut self,
        _: &VideoMute,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_video_mute(cx);
    }

    pub(in crate::gallery) fn video_volume_up(
        &mut self,
        _: &VideoVolumeUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_video_volume(0.05, cx);
    }

    pub(in crate::gallery) fn video_volume_down(
        &mut self,
        _: &VideoVolumeDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_video_volume(-0.05, cx);
    }
}
