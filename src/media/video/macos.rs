use std::{
    ffi::CString,
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::NonNull,
    sync::{Arc, Mutex},
};

use block2::RcBlock;
use objc2::{rc::Retained, MainThreadMarker};
use objc2_av_foundation::{
    AVPlayer, AVPlayerActionAtItemEnd, AVPlayerItem, AVPlayerItemStatus, AVPlayerStatus,
    AVPlayerTimeControlStatus, AVURLAsset,
};
use objc2_core_media::{kCMTimeZero, CMTime};
use objc2_foundation::NSURL;

use super::{bounded_seek, PlaybackState, VideoSnapshot, Wake};

mod layer;
mod observer;

pub(crate) use layer::LayerHost;
use observer::{ItemEnd, Observation};

/// A stop this close to the end counts as having played through.
const END_SLOP: f64 = 0.05;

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
/// frames; this type tracks state, exact seeks and audio.
pub(crate) struct VideoPlayer {
    native: Option<NativePlayer>,
    snapshot: VideoSnapshot,
    wake: Wake,
    /// The newest id whose seek completion has run. After `dispose` nothing
    /// reads it, so late writes are harmless.
    seek_landed: Arc<Mutex<Option<u64>>>,
    last_seek_id: u64,
    /// The issued seek still to land, as `(id, target)`.
    in_flight: Option<(u64, f64)>,
    /// A target requested before the player was ready.
    queued_seek: Option<f64>,
    /// Playback stopped at the end, or a seek landed there.
    ended: bool,
    wants_playback: bool,
    ready: bool,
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
            last_seek_id: 0,
            in_flight: None,
            queued_seek: None,
            ended: false,
            wants_playback: false,
            ready: false,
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
        self.native.is_some() && self.snapshot.state == PlaybackState::Playing
    }

    pub(crate) fn snapshot(&self) -> &VideoSnapshot {
        &self.snapshot
    }

    /// True from Play until a pause, the end or a failure, including while
    /// loading, seeking or stalled.
    pub(crate) fn wants_playback(&self) -> bool {
        self.wants_playback
    }

    pub(crate) fn toggle_playback(&mut self) {
        if self.wants_playback {
            self.pause();
        } else {
            self.play();
        }
    }

    pub(crate) fn play(&mut self) {
        if self.native.is_none() {
            return;
        }
        self.wants_playback = true;
        if self.ended {
            // Replays from the start once that seek lands.
            self.seek(0.0);
        } else if self.ready && !self.seeking() {
            self.resume();
        }
        self.derive_state();
    }

    pub(crate) fn pause(&mut self) {
        self.wants_playback = false;
        if let Some(native) = &self.native {
            // SAFETY: NativePlayer is confined to this main-thread backend.
            unsafe { native.player.pause() };
        }
        self.derive_state();
    }

    /// Exact seek. The newest target wins and cancels any seek in flight.
    /// Seeking at or past the end of an ended video does nothing.
    pub(crate) fn seek(&mut self, seconds: f64) {
        let duration = self.snapshot.duration;
        let Some(target) = bounded_seek(seconds, duration) else {
            return;
        };
        if self.native.is_none() || (self.ended && duration.is_some_and(|end| target >= end)) {
            return;
        }
        self.ended = false;
        self.snapshot.position = target;
        if self.ready {
            self.issue_seek(target);
        } else {
            self.queued_seek = Some(target);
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
        self.in_flight = None;
        self.queued_seek = None;
        self.ended = false;
        self.wants_playback = false;
        self.ready = false;
        if self.snapshot.state != PlaybackState::Failed {
            self.snapshot.state = PlaybackState::Paused;
        }
    }

    fn fail(&mut self, message: String) {
        self.snapshot.state = PlaybackState::Failed;
        self.snapshot.error = Some(message);
        self.dispose();
    }

    /// Starts the native player at normal speed.
    fn resume(&self) {
        if let Some(native) = &self.native {
            // SAFETY: NativePlayer is confined to this main-thread backend.
            unsafe { native.player.play() };
        }
    }

    /// State from local flags only, so controls update before the next poll.
    fn derive_state(&mut self) {
        if self.snapshot.state == PlaybackState::Failed {
            return;
        }
        self.snapshot.state = if !self.ready {
            PlaybackState::Loading
        } else if self.ended {
            PlaybackState::Ended
        } else if !self.wants_playback {
            PlaybackState::Paused
        } else if self.snapshot.state == PlaybackState::Playing {
            PlaybackState::Playing
        } else {
            PlaybackState::Waiting
        };
    }

    /// True while a seek is in flight or waiting for the player to be ready.
    fn seeking(&self) -> bool {
        self.in_flight.is_some() || self.queued_seek.is_some()
    }

    /// Issues an exact seek to `target`, cancelling any still in flight.
    fn issue_seek(&mut self, target: f64) {
        if self.native.is_none() {
            return;
        }
        // Requests made before the duration was known are clamped here.
        let target = bounded_seek(target, self.snapshot.duration).unwrap_or(0.0);
        self.last_seek_id += 1;
        let id = self.last_seek_id;
        self.in_flight = Some((id, target));
        let landed = self.seek_landed.clone();
        let wake = self.wake.clone();
        // A cancelled seek completes too; only the newest id is kept.
        let completion = move |_finished: objc2::runtime::Bool| {
            if let Ok(mut landed) = landed.lock() {
                if landed.is_none_or(|newest| newest < id) {
                    *landed = Some(id);
                }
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
            let native = self.native.as_ref().unwrap();
            native.item.cancelPendingSeeks();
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
        // SAFETY: Status reads on the owning main thread.
        let failure = unsafe {
            let native = self.native.as_ref().unwrap();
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
        };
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
        let native = self.native.as_ref().unwrap();
        // SAFETY: Main-thread item reads.
        let (status, duration) = unsafe { (native.item.status(), native.item.duration()) };
        if status != AVPlayerItemStatus::ReadyToPlay {
            return false;
        }
        self.ready = true;
        self.snapshot.duration = finite_seconds(duration).filter(|d| *d > 0.0);
        if let Some(target) = self.queued_seek.take() {
            self.issue_seek(target);
        } else if self.wants_playback {
            self.resume();
        }
        true
    }

    /// Settles a landed seek: at the end it stops there, otherwise playback
    /// resumes if it was wanted.
    fn collect_seek(&mut self) {
        let Some((id, target)) = self.in_flight else {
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
        self.in_flight = None;
        match self.snapshot.duration.filter(|end| target >= *end) {
            Some(end) => {
                self.ended = true;
                self.wants_playback = false;
                self.snapshot.position = end;
            }
            None if self.wants_playback => self.resume(),
            None => {}
        }
    }

    fn sync_playback(&mut self) {
        let native = self.native.as_ref().unwrap();
        // SAFETY: Main-thread player/item reads.
        let (time, rate, control) = unsafe {
            (
                native.player.currentTime(),
                native.player.rate(),
                native.player.timeControlStatus(),
            )
        };
        let reached_end = native.item_end.take_reached();
        let duration = self.snapshot.duration;
        if !self.seeking() && !self.ended {
            if let Some(position) = finite_seconds(time) {
                self.snapshot.position = bounded_seek(position, duration).unwrap_or(0.0);
            }
            // Any stop but the end means something outside the app (for
            // example an audio route change) or AVPlayer itself paused it.
            if reached_end || (self.wants_playback && rate == 0.0) {
                self.wants_playback = false;
                // At the end when AVFoundation says so (which also covers an
                // unknown duration) or the stop is at the known duration.
                self.ended = reached_end
                    || duration.is_some_and(|end| self.snapshot.position >= end - END_SLOP);
                if self.ended {
                    self.snapshot.position = duration.unwrap_or(self.snapshot.position);
                }
            }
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

/// A file URL for `path`, made absolute first.
fn file_url(path: &Path) -> Result<Retained<NSURL>, String> {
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

fn finite_seconds(time: CMTime) -> Option<f64> {
    // SAFETY: CMTime is a value type returned by AVFoundation.
    let seconds = unsafe { time.seconds() };
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}
