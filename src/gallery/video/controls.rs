//! User commands on the inline player: play/pause, seeks, scrubbing, volume
//! and mute, plus the keyboard actions that trigger them.

use gpui::{Context, Window};

use crate::gallery::{
    Gallery, VideoMute, VideoSeekBack, VideoSeekForward, VideoTogglePlayback, VideoVolumeDown,
    VideoVolumeUp,
};
use crate::media::video::PlaybackState;

use super::VideoClose;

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
    }

    pub(super) fn seek_video_by(&mut self, delta: f64, cx: &mut Context<Self>) {
        if let Some(player) = &self.video.player {
            self.seek_video(player.snapshot().position + delta, cx);
        }
    }

    fn set_video_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked()
            || self.selected_video_path().is_none()
            || !volume.is_finite()
        {
            return;
        }
        self.video.volume = volume.clamp(0.0, 1.0);
        if let Some(player) = self
            .video
            .player
            .as_mut()
            .filter(|player| player.snapshot().state != PlaybackState::Failed)
        {
            player.set_volume(self.video.volume);
        }
        cx.notify();
    }

    pub(in crate::gallery) fn change_video_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.set_video_volume(self.video.volume + delta, cx);
    }

    pub(super) fn toggle_video_mute(&mut self, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        self.video.muted = !self.video.muted;
        if let Some(player) = self
            .video
            .player
            .as_mut()
            .filter(|player| player.snapshot().state != PlaybackState::Failed)
        {
            player.set_muted(self.video.muted);
        }
        cx.notify();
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
