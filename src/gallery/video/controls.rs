//! User commands on the inline player: play/pause, seeks, volume and mute,
//! plus the keyboard actions that trigger them.

use gpui::{Context, Window};

use crate::gallery::{
    Gallery, VideoMute, VideoSeekBack, VideoSeekForward, VideoTogglePlayback, VideoVolumeDown,
    VideoVolumeUp,
};
use crate::media::video::PlaybackState;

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
            self.prepare_video(cx);
        }
        if let Some(player) = self.video.player.as_mut() {
            player.toggle_playback();
            self.video.play_requested = !self.video.play_requested;
        }
        cx.notify();
    }

    pub(super) fn seek_video(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if self.player_shortcuts_blocked() || self.selected_video_path().is_none() {
            return;
        }
        if let Some(player) = self.video.player.as_mut() {
            if let Some(target) = seek_target(seconds, player.snapshot().duration) {
                player.seek(target);
                cx.notify();
            }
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
        if let Some(player) = self.video.player.as_mut().filter(|player| {
            player.snapshot().state != PlaybackState::Failed
                && player.snapshot().muted != self.video.muted
        }) {
            player.toggle_mute();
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

fn seek_target(seconds: f64, duration: Option<f64>) -> Option<f64> {
    if !seconds.is_finite() {
        return None;
    }
    let end = duration.filter(|value| value.is_finite() && *value >= 0.0);
    Some(seconds.max(0.0).min(end.unwrap_or(f64::MAX)))
}

#[cfg(test)]
mod tests {
    use super::seek_target;

    #[test]
    fn seeking_rejects_invalid_values_and_clamps_to_known_duration() {
        assert_eq!(seek_target(f64::NAN, Some(10.0)), None);
        assert_eq!(seek_target(f64::INFINITY, Some(10.0)), None);
        assert_eq!(seek_target(-5.0, Some(10.0)), Some(0.0));
        assert_eq!(seek_target(15.0, Some(10.0)), Some(10.0));
        assert_eq!(seek_target(5.0, None), Some(5.0));
        assert_eq!(seek_target(5.0, Some(f64::NAN)), Some(5.0));
    }
}
