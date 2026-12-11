//! Native video playback. AVFoundation decodes and presents frames through an
//! `AVPlayerLayer` under GPUI's view; the gallery owns controls and wakes `poll`
//! from KVO events and, while something is moving, from GPUI's vsync.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod preview;

#[cfg(target_os = "macos")]
#[allow(unused_imports)]
pub(crate) use macos::{probe_video_duration, LayerHost, VideoPlayer};
#[cfg(target_os = "macos")]
#[allow(unused_imports)]
pub(crate) use preview::PreviewStrip;

/// Wakes the owner after a native state change. Called from any thread.
pub(crate) type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

/// Supported playback rates; AVFoundation preserves pitch across the range.
#[allow(dead_code)]
pub(crate) const RATE_RANGE: (f32, f32) = (0.25, 4.0);
/// Speed menu presets (§6/§7).
#[allow(dead_code)]
pub(crate) const SPEED_PRESETS: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// Clips of 30 seconds or less auto-loop (§7).
#[allow(dead_code)]
pub(crate) const AUTO_LOOP_MAX_SECS: f64 = 30.0;

#[allow(dead_code)]
pub(crate) fn should_auto_loop(duration: Option<f64>) -> bool {
    duration.is_some_and(|d| d.is_finite() && d > 0.0 && d <= AUTO_LOOP_MAX_SECS)
}

/// Steps to the next slower (`delta < 0`) or faster (`delta > 0`) preset.
#[allow(dead_code)]
pub(crate) fn step_speed_preset(current: f32, delta: i32) -> f32 {
    let idx = SPEED_PRESETS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - current)
                .abs()
                .partial_cmp(&(*b - current).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or(2, |(i, _)| i);
    let next = (idx as i32 + delta).clamp(0, SPEED_PRESETS.len() as i32 - 1) as usize;
    SPEED_PRESETS[next]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackState {
    Loading,
    Paused,
    Playing,
    Waiting,
    Ended,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VideoSnapshot {
    pub(crate) state: PlaybackState,
    /// Seconds. While a seek is in flight this is the requested target.
    pub(crate) position: f64,
    pub(crate) duration: Option<f64>,
    /// End of the loaded range containing the playhead, in seconds.
    pub(crate) buffered: Option<f64>,
    pub(crate) rate: f32,
    pub(crate) looping: bool,
    pub(crate) error: Option<String>,
}

impl Default for VideoSnapshot {
    fn default() -> Self {
        Self {
            state: PlaybackState::Loading,
            position: 0.0,
            duration: None,
            buffered: None,
            rate: 1.0,
            looping: false,
            error: None,
        }
    }
}

fn bounded_seek(seconds: f64, duration: Option<f64>) -> Option<f64> {
    if !seconds.is_finite() {
        return None;
    }
    let end = duration.filter(|d| d.is_finite() && *d >= 0.0);
    Some(seconds.max(0.0).min(end.unwrap_or(f64::MAX)))
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn probe_video_duration(_: &std::path::Path) -> Option<f64> {
    None
}

#[cfg(not(target_os = "macos"))]
pub(crate) struct PreviewStrip;

#[cfg(not(target_os = "macos"))]
impl PreviewStrip {
    pub(crate) fn open(_: &std::path::Path, _: f64, _: usize, _: Wake) -> Self {
        Self
    }
    pub(crate) fn nearest(&self, _: f64) -> Option<std::sync::Arc<gpui::RenderImage>> {
        None
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) struct VideoPlayer {
    snapshot: VideoSnapshot,
}

#[cfg(not(target_os = "macos"))]
impl VideoPlayer {
    pub(crate) fn new(_: &std::path::Path, _: Wake) -> Result<Self, String> {
        Err("In-app video playback is supported on macOS only.".into())
    }

    pub(crate) fn poll(&mut self) -> bool {
        false
    }
    pub(crate) fn needs_frames(&self) -> bool {
        false
    }
    pub(crate) fn snapshot(&self) -> &VideoSnapshot {
        &self.snapshot
    }
    pub(crate) fn is_scrubbing(&self) -> bool {
        false
    }
    pub(crate) fn wants_playback(&self) -> bool {
        false
    }
    pub(crate) fn toggle_playback(&mut self) {}
    pub(crate) fn play(&mut self) {}
    pub(crate) fn pause(&mut self) {}
    pub(crate) fn seek(&mut self, _: f64) {}
    pub(crate) fn scrub(&mut self, _: f64) {}
    pub(crate) fn end_scrub(&mut self) {}
    pub(crate) fn cancel_scrub(&mut self) {}
    pub(crate) fn step_frame(&mut self, _: i32) {}
    pub(crate) fn set_rate(&mut self, _: f32) {}
    pub(crate) fn set_looping(&mut self, _: bool) {}
    pub(crate) fn set_volume(&mut self, _: f32) {}
    pub(crate) fn set_muted(&mut self, _: bool) {}
    pub(crate) fn dispose(&mut self) {}
}

#[cfg(not(target_os = "macos"))]
pub(crate) struct LayerHost;

#[cfg(not(target_os = "macos"))]
impl LayerHost {
    pub(crate) fn install(_: &gpui::Window, _: &VideoPlayer) -> Option<Self> {
        None
    }
    pub(crate) fn sync(&self, _: gpui::Bounds<gpui::Pixels>, _: f32, _: u32) {}
    pub(crate) fn is_ready_for_display(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{bounded_seek, should_auto_loop, step_speed_preset};

    #[test]
    fn seeks_reject_nonfinite_values_and_stay_in_bounds() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(bounded_seek(value, Some(12.0)), None);
        }
        assert_eq!(bounded_seek(-2.0, Some(12.0)), Some(0.0));
        assert_eq!(bounded_seek(50.0, Some(12.0)), Some(12.0));
        assert_eq!(bounded_seek(5.5, Some(12.0)), Some(5.5));
        assert_eq!(bounded_seek(5.5, None), Some(5.5));
    }

    #[test]
    fn auto_loop_applies_to_clips_of_30_seconds_or_less() {
        assert!(!should_auto_loop(None));
        assert!(!should_auto_loop(Some(0.0)));
        assert!(!should_auto_loop(Some(-5.0)));
        assert!(!should_auto_loop(Some(f64::NAN)));
        assert!(should_auto_loop(Some(0.5)));
        assert!(should_auto_loop(Some(14.0)));
        assert!(should_auto_loop(Some(30.0)));
        assert!(!should_auto_loop(Some(30.01)));
        assert!(!should_auto_loop(Some(188.0)));
    }

    #[test]
    fn speed_preset_stepping_clamps_to_endpoints() {
        assert_eq!(step_speed_preset(1.0, 1), 1.25);
        assert_eq!(step_speed_preset(1.25, 1), 1.5);
        assert_eq!(step_speed_preset(1.5, 1), 2.0);
        assert_eq!(step_speed_preset(2.0, 1), 2.0);
        assert_eq!(step_speed_preset(1.0, -1), 0.75);
        assert_eq!(step_speed_preset(0.75, -1), 0.5);
        assert_eq!(step_speed_preset(0.5, -1), 0.5);
    }
}
