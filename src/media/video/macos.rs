use std::{
    ffi::CString,
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::NonNull,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use block2::RcBlock;
use objc2::{
    rc::{autoreleasepool, Retained},
    MainThreadMarker,
};
use objc2_av_foundation::{
    AVAudioTimePitchAlgorithmSpectral, AVMediaTypeVideo, AVPlayer, AVPlayerActionAtItemEnd,
    AVPlayerItem, AVPlayerItemStatus, AVPlayerStatus, AVPlayerTimeControlStatus, AVURLAsset,
    NSValueAVFoundationExtensions,
};
use objc2_core_media::{kCMTimeZero, CMTime};
use objc2_foundation::NSURL;

use super::{bounded_seek, PlaybackState, VideoSnapshot, Wake, RATE_RANGE};

/// How long a frame step keeps the playhead polling for the landed position.
#[allow(dead_code)]
const STEP_SETTLE: Duration = Duration::from_millis(300);

mod chase;
mod layer;
mod observer;

use chase::{Landed, SeekChase};
pub(crate) use layer::LayerHost;
use observer::{ItemEnd, Observation};

struct NativePlayer {
    /// Wakes on readiness/failure and play/pause/stall transitions (including
    /// stopping at the end).
    observation: Observation,
    item_end: ItemEnd,
    asset: Retained<AVURLAsset>,
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
}

/// Main-thread-only AVPlayer. An `AVPlayerLayer` (see `LayerHost`) presents
/// frames; this type tracks state, exact seeks (see `SeekChase`) and audio.
pub(crate) struct VideoPlayer {
    native: Option<NativePlayer>,
    snapshot: VideoSnapshot,
    wake: Wake,
    /// The id of the seek whose completion has run. One seek is in flight at
    /// a time, and after `dispose` nothing reads it, so late writes are harmless.
    seek_landed: Arc<Mutex<Option<u64>>>,
    chase: SeekChase,
    wants_playback: bool,
    ready: bool,
    /// Keeps vsync polling briefly after a frame step so `currentTime` updates.
    step_until: Option<Instant>,
}

impl VideoPlayer {
    /// Opens asynchronously, paused at the start. `wake` runs (on any thread)
    /// whenever native state changes and `poll` has something to pick up.
    pub(crate) fn new(path: &Path, wake: Wake) -> Result<Self, String> {
        let mtm =
            MainThreadMarker::new().ok_or("Video playback must be created on the main thread.")?;
        let url = file_url(path)?;
        // SAFETY: MainThreadMarker guards player/item creation, and the
        // retained types keep this backend !Send.
        let (asset, item, player) = unsafe {
            let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
            let item = AVPlayerItem::playerItemWithAsset(&asset, mtm);
            // Preserve pitch across all supported playback speeds.
            if let Some(algorithm) = AVAudioTimePitchAlgorithmSpectral {
                item.setAudioTimePitchAlgorithm(algorithm);
            }
            let player = AVPlayer::playerWithPlayerItem(Some(&item), mtm);
            player.setActionAtItemEnd(AVPlayerActionAtItemEnd::Pause);
            (asset, item, player)
        };
        let observation = Observation::new(
            wake.clone(),
            &[(&item, "status"), (&player, "timeControlStatus")],
        );
        let item_end = ItemEnd::new(&item, wake.clone());
        let native = NativePlayer {
            observation,
            item_end,
            asset,
            player,
            item,
        };
        Ok(Self {
            native: Some(native),
            snapshot: VideoSnapshot::default(),
            wake,
            seek_landed: Arc::new(Mutex::new(None)),
            chase: SeekChase::default(),
            wants_playback: false,
            ready: false,
            step_until: None,
        })
    }

    /// The AVPlayer a layer presents.
    fn av_player(&self) -> Option<&AVPlayer> {
        self.native.as_ref().map(|native| &*native.player)
    }

    /// Reads native state into the snapshot. True when the snapshot changed.
    pub(crate) fn poll(&mut self) -> bool {
        if self.native.is_none() {
            return false;
        }
        let before = self.snapshot.clone();
        self.poll_native();
        before != self.snapshot
    }

    /// True while the playhead moves, which no native event reports. Loading,
    /// stalls, landed seeks and play/pause all wake the owner by themselves.
    pub(crate) fn needs_frames(&self) -> bool {
        self.native.is_some()
            && (self.snapshot.state == PlaybackState::Playing || self.step_until.is_some())
    }

    pub(crate) fn snapshot(&self) -> &VideoSnapshot {
        &self.snapshot
    }

    pub(crate) fn is_scrubbing(&self) -> bool {
        self.chase.is_scrubbing()
    }

    /// True from Play until a pause, the end or a failure, including while
    /// loading, seeking, stalled or paused by a drag that resumes on release.
    /// The Play/Pause label and a reopen of the same clip both follow it.
    pub(crate) fn wants_playback(&self) -> bool {
        self.wants_playback || self.chase.resumes_after_scrub()
    }

    pub(crate) fn toggle_playback(&mut self) {
        if self.wants_playback() {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Play, pause and seek commands end any drag, so a release that never
    /// arrived can't resume playback later.
    pub(crate) fn play(&mut self) {
        self.chase.cancel_scrub();
        self.start_playback();
    }

    pub(crate) fn pause(&mut self) {
        self.chase.cancel_scrub();
        self.stop_playback();
    }

    /// Exact seek. The newest target wins; see `SeekChase` for coalescing.
    pub(crate) fn seek(&mut self, seconds: f64) {
        self.chase.cancel_scrub();
        self.seek_to(seconds);
    }

    /// Follows a drag: pauses on the first call, then chases `seconds`.
    pub(crate) fn scrub(&mut self, seconds: f64) {
        if self.native.is_none() || !self.ready {
            return;
        }
        if self.chase.begin_scrub(self.wants_playback) {
            self.stop_playback();
        }
        self.seek_to(seconds);
    }

    /// Ends a drag. The last chased seek is exact; playback resumes after it
    /// lands if it was playing when the drag began, unless it ended there.
    pub(crate) fn end_scrub(&mut self) {
        if self.chase.end_scrub() {
            self.start_playback();
        }
    }

    /// Drops a drag without resuming, for when its release may never arrive
    /// (the window lost focus mid-drag).
    pub(crate) fn cancel_scrub(&mut self) {
        self.chase.cancel_scrub();
    }

    /// Pauses and steps `frames` frames (negative steps back).
    #[allow(dead_code)]
    pub(crate) fn step_frame(&mut self, frames: i32) {
        if !self.ready || frames == 0 {
            return;
        }
        self.pause();
        let Some(native) = &self.native else { return };
        // SAFETY: Main-thread item calls; stepping is only issued when supported.
        unsafe {
            let supported = if frames > 0 {
                native.item.canStepForward()
            } else {
                native.item.canStepBackward()
            };
            if !supported {
                return;
            }
            native.item.stepByCount(frames as isize);
        }
        self.chase.clear_ended();
        self.step_until = Some(Instant::now() + STEP_SETTLE);
        self.derive_state();
    }

    /// Playback speed clamped to `RATE_RANGE`. Pitch is preserved.
    #[allow(dead_code)]
    pub(crate) fn set_rate(&mut self, rate: f32) {
        if !rate.is_finite() {
            return;
        }
        self.snapshot.rate = rate.clamp(RATE_RANGE.0, RATE_RANGE.1);
        if self.wants_playback && self.ready && !self.chase.busy() {
            self.resume();
        }
    }

    #[allow(dead_code)]
    pub(crate) fn set_looping(&mut self, looping: bool) {
        self.snapshot.looping = looping;
    }

    fn start_playback(&mut self) {
        if self.native.is_none() {
            return;
        }
        self.wants_playback = true;
        if self.chase.ended() {
            // Replays from the start once that seek lands.
            self.seek_to(0.0);
        } else if self.ready && !self.chase.busy() {
            self.resume();
        }
        self.derive_state();
    }

    fn stop_playback(&mut self) {
        self.wants_playback = false;
        if let Some(native) = &self.native {
            // SAFETY: NativePlayer is confined to this main-thread backend.
            unsafe { native.player.pause() };
        }
        self.derive_state();
    }

    fn seek_to(&mut self, seconds: f64) {
        let Some(target) = bounded_seek(seconds, self.snapshot.duration) else {
            return;
        };
        if self.native.is_none() || !self.chase.request(target, self.snapshot.duration) {
            return;
        }
        self.snapshot.position = target;
        if self.ready {
            self.issue_next_seek();
        }
        self.derive_state();
    }

    /// Applies the owner's volume; the owner keeps the setting itself.
    pub(crate) fn set_volume(&mut self, volume: f32) {
        if let (Some(native), true) = (&self.native, volume.is_finite()) {
            // SAFETY: Finite AVPlayer volume in its supported [0, 1] range.
            unsafe { native.player.setVolume(volume.clamp(0.0, 1.0)) };
        }
    }

    /// Applies the owner's mute setting.
    pub(crate) fn set_muted(&mut self, muted: bool) {
        if let Some(native) = &self.native {
            // SAFETY: NativePlayer is confined to this main-thread backend.
            unsafe { native.player.setMuted(muted) };
        }
    }

    /// Synchronously stops audio and detaches native work. Safe to call repeatedly.
    pub(crate) fn dispose(&mut self) {
        if let Some(native) = self.native.take() {
            let NativePlayer {
                observation,
                item_end,
                asset,
                player,
                item,
            } = native;
            drop((observation, item_end));
            // SAFETY: Main thread; abandoned seek callbacks own only Send-safe
            // mailboxes, which nothing reads once `native` is gone.
            unsafe {
                player.pause();
                item.cancelPendingSeeks();
                player.cancelPendingPrerolls();
                asset.cancelLoading();
                player.replaceCurrentItemWithPlayerItem(None);
            }
        }
        self.chase = SeekChase::default();
        self.wants_playback = false;
        self.ready = false;
        self.step_until = None;
        if self.snapshot.state != PlaybackState::Failed {
            self.snapshot.state = PlaybackState::Paused;
        }
    }

    fn fail(&mut self, message: String) {
        self.snapshot.state = PlaybackState::Failed;
        self.snapshot.error = Some(message);
        self.dispose();
    }

    /// Starts or updates the native player at the active playback rate.
    fn resume(&self) {
        if let Some(native) = &self.native {
            // SAFETY: NativePlayer is confined to this main-thread backend.
            unsafe { native.player.setRate(self.snapshot.rate) };
        }
    }

    /// State from local flags only, so controls update before the next poll.
    fn derive_state(&mut self) {
        if self.snapshot.state == PlaybackState::Failed {
            return;
        }
        self.snapshot.state = if !self.ready {
            PlaybackState::Loading
        } else if self.chase.ended() {
            PlaybackState::Ended
        } else if !self.wants_playback {
            PlaybackState::Paused
        } else if self.snapshot.state == PlaybackState::Playing {
            PlaybackState::Playing
        } else {
            PlaybackState::Waiting
        };
    }

    /// Issues the newest requested target unless a seek is still in flight.
    fn issue_next_seek(&mut self) {
        let Some(native) = &self.native else { return };
        let Some((id, target)) = self.chase.issue() else {
            return;
        };
        // Requests made before the duration was known are clamped here.
        let target = bounded_seek(target, self.snapshot.duration).unwrap_or(0.0);
        let landed = self.seek_landed.clone();
        let wake = self.wake.clone();
        let completion = move |_finished: objc2::runtime::Bool| {
            if let Ok(mut landed) = landed.lock() {
                *landed = Some(id);
            }
            wake();
        };
        // Compile-time check: AVFoundation may run the completion on any thread
        // while this thread still holds the block.
        fn require_send_sync<T: Send + Sync>(_: &T) {}
        require_send_sync(&completion);
        let completion = RcBlock::new(completion);
        // Ask for the final frame just before the duration rather than an absent
        // frame at the exclusive end of the video's timeline.
        let decode_target = self
            .snapshot
            .duration
            .filter(|d| target >= *d)
            .map_or(target, |end| (end - 1.0 / 600.0).max(0.0));
        // SAFETY: Finite bounded time; zero tolerances request the exact frame.
        // The callback is Send + Sync and never captures a native or GPUI object.
        unsafe {
            native
                .player
                .seekToTime_toleranceBefore_toleranceAfter_completionHandler(
                    CMTime::with_seconds(decode_target, 600),
                    kCMTimeZero,
                    kCMTimeZero,
                    &completion,
                );
        }
    }

    fn poll_native(&mut self) {
        let Some(native) = self.native.as_ref() else {
            return;
        };
        // SAFETY: Status reads on the owning main thread.
        let failure = native.item_end.take_failure().or_else(|| unsafe {
            (native.item.status() == AVPlayerItemStatus::Failed
                || native.player.status() == AVPlayerStatus::Failed)
                .then(|| {
                    native
                        .item
                        .error()
                        .or_else(|| native.player.error())
                        .map(|e| e.localizedDescription().to_string())
                        .unwrap_or_else(|| "AVFoundation could not play this video.".into())
                })
        });
        if let Some(error) = failure {
            self.fail(error);
            return;
        }
        if !self.ready && !self.become_ready() {
            return;
        }
        self.collect_seek();
        self.sync_playback();
    }

    /// Picks up `ReadyToPlay`, then applies any seek or play requested early.
    /// Waits as long as AVFoundation keeps loading; only a failed item fails.
    fn become_ready(&mut self) -> bool {
        let Some(native) = self.native.as_ref() else {
            return false;
        };
        // SAFETY: Main-thread item reads.
        let (status, duration) = unsafe { (native.item.status(), native.item.duration()) };
        if status != AVPlayerItemStatus::ReadyToPlay {
            return false;
        }
        // Without one (audio-only, FFV1, AV1 without a decoder) the layer
        // would never show a frame.
        if !has_playable_video(&native.item) {
            self.fail("This file has no video track that macOS can play.".into());
            return false;
        }
        self.ready = true;
        self.snapshot.duration = finite_seconds(duration).filter(|d| *d > 0.0);
        if self.chase.busy() {
            self.issue_next_seek();
        } else if self.wants_playback {
            self.resume();
        }
        true
    }

    /// Handles a landed seek: issues the newest pending target, or settles.
    fn collect_seek(&mut self) {
        let Some(id) = self.chase.in_flight() else {
            return;
        };
        // AVFoundation always calls the completion, so no timeout is needed.
        let landed = self
            .seek_landed
            .lock()
            .ok()
            .and_then(|mut landed| landed.take_if(|landed| *landed == id));
        if landed.is_none() {
            return;
        }
        match self.chase.land(id, self.snapshot.duration) {
            Some(Landed::Next) => self.issue_next_seek(),
            Some(Landed::Ended) => {
                // Pause now instead of relying on AVFoundation's pause at the
                // item's end, which comes a moment after the seek lands. A
                // drag stays open, so it can still move back from the end.
                self.stop_playback();
                if let Some(end) = self.snapshot.duration {
                    self.snapshot.position = end;
                }
            }
            Some(Landed::Settled) if self.wants_playback => self.resume(),
            Some(Landed::Settled) | None => {}
        }
    }

    fn sync_playback(&mut self) {
        let Some(native) = self.native.as_ref() else {
            return;
        };
        // SAFETY: Main-thread player/item reads.
        let (time, rate, control, item_duration, ranges) = unsafe {
            (
                native.player.currentTime(),
                native.player.rate(),
                native.player.timeControlStatus(),
                native.item.duration(),
                native.item.loadedTimeRanges(),
            )
        };
        // Some files only know their duration after ReadyToPlay; without one
        // seeking stays disabled, so keep asking until it arrives.
        if self.snapshot.duration.is_none() {
            self.snapshot.duration = finite_seconds(item_duration).filter(|d| *d > 0.0);
        }
        let reached_end = native.item_end.take_reached();
        let duration = self.snapshot.duration;
        if !self.chase.busy() && !self.chase.ended() {
            if let Some(position) = finite_seconds(time) {
                self.snapshot.position = bounded_seek(position, duration).unwrap_or(0.0);
            }
            // Any stop but the end means something outside the app (for
            // example an audio route change) or AVPlayer itself paused it.
            if reached_end || (self.wants_playback && rate == 0.0) {
                if self
                    .chase
                    .stopped(self.snapshot.position, duration, reached_end)
                {
                    if self.snapshot.looping {
                        // Replay from the start seamlessly when looping is active.
                        self.wants_playback = true;
                        self.seek_to(0.0);
                    } else {
                        self.wants_playback = false;
                        self.snapshot.position = duration.unwrap_or(self.snapshot.position);
                    }
                } else {
                    self.wants_playback = false;
                }
            }
        }
        self.snapshot.buffered = ranges
            .iter()
            .filter_map(|value| {
                // SAFETY: loadedTimeRanges holds NSValue-wrapped CMTimeRanges.
                let range = unsafe { value.CMTimeRangeValue() };
                let start = finite_seconds(range.start)?;
                let end = start + finite_seconds(range.duration)?;
                (start <= self.snapshot.position + 0.5).then_some(end)
            })
            .reduce(f64::max);
        if self.step_until.is_some_and(|until| Instant::now() >= until) {
            self.step_until = None;
        }
        self.derive_state();
        if self.snapshot.state == PlaybackState::Waiting
            && control == AVPlayerTimeControlStatus::Playing
        {
            self.snapshot.state = PlaybackState::Playing;
        } else if self.snapshot.state == PlaybackState::Playing
            && control != AVPlayerTimeControlStatus::Playing
        {
            self.snapshot.state = PlaybackState::Waiting;
        }
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.dispose();
    }
}

/// Reads a video's duration in seconds off the main thread.
#[allow(dead_code)]
pub(crate) fn probe_video_duration(path: &Path) -> Option<f64> {
    autoreleasepool(|_| {
        let url = file_url(path).ok()?;
        // SAFETY: Local AVURLAsset created and queried solely on this thread.
        #[allow(deprecated)]
        let duration = unsafe {
            let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
            asset.duration()
        };
        finite_seconds(duration).filter(|d| *d > 0.0)
    })
}

/// A file URL for `path`, made absolute first.
pub(super) fn file_url(path: &Path) -> Result<Retained<NSURL>, String> {
    let path = std::path::absolute(path).map_err(|e| format!("Could not open video: {e}"))?;
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "The video path contains an invalid character.")?;
    // SAFETY: A NUL-terminated file system path that outlives the call.
    Ok(unsafe {
        NSURL::fileURLWithFileSystemRepresentation_isDirectory_relativeToURL(
            NonNull::new_unchecked(path.as_ptr().cast_mut()),
            false,
            None,
        )
    })
}

/// True when the ready `item` has a video track this Mac can decode.
///
/// `isPlayable` is deprecated since macOS 13 in favor of async loading. A
/// ReadyToPlay item has loaded its tracks, but not explicitly each track's
/// `playable` key, so this read may block while AVFoundation loads it. For
/// local files that is effectively instant, and the async API would add a
/// callback and a state for little gain.
fn has_playable_video(item: &AVPlayerItem) -> bool {
    // SAFETY: Main-thread reads of a ready item's tracks; the media type
    // constant is a static AVFoundation defines.
    unsafe {
        let Some(video) = AVMediaTypeVideo else {
            return false;
        };
        item.tracks().iter().any(|track| {
            track
                .assetTrack()
                .is_some_and(|asset| asset.isPlayable() && &*asset.mediaType() == video)
        })
    }
}

fn finite_seconds(time: CMTime) -> Option<f64> {
    // SAFETY: CMTime is a value type returned by AVFoundation.
    let seconds = unsafe { time.seconds() };
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}
