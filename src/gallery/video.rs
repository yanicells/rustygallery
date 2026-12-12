//! Inline playback stays on GPUI's main thread. AVFoundation presents frames
//! through a native layer under the stage; the gallery polls native state on
//! KVO wake-ups and, while something moves or the first frame is pending,
//! once per vsync.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use futures::StreamExt;
use gpui::{AnyView, AppContext, Bounds, Context, Entity, Pixels, Task, WeakEntity, Window};

use crate::media::{
    video::{should_auto_loop, LayerHost, PlaybackState, VideoPlayer, VideoSnapshot},
    Entry, MediaKind,
};
use crate::prefs::Prefs;

use super::Gallery;

mod chrome;
mod controls;
mod playhead;
pub(in crate::gallery) mod positions;
pub(in crate::gallery) mod time;
mod view;

use chrome::Chrome;
use playhead::Playhead;
use positions::{PositionStore, SavedPosition};
use view::STAGE_BG;

#[derive(Clone, PartialEq, Eq)]
struct SessionId {
    path: PathBuf,
    generation: u64,
}

impl SessionId {
    fn is_current(&self, current: Option<&Self>, selected: Option<&Path>) -> bool {
        current == Some(self) && selected == Some(self.path.as_path())
    }
}

/// How long the vsync poll waits for the layer's first frame once the player
/// is ready. A later frame still shows natively; only the overlay goes early.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(5);
/// A real playback stall shows the spinner only after this delay (§7).
pub(super) const STALL_DELAY: Duration = Duration::from_millis(300);

/// Where the last closed player stood, so reopening the same video (after a
/// folder refresh, hide/show, the system player or Retry) continues from there.
#[derive(Debug, PartialEq)]
struct Resume {
    path: PathBuf,
    position: f64,
    playing: bool,
}

/// What happens to the open video's position when its player closes.
#[derive(Clone, Copy, Debug)]
pub(super) enum VideoClose {
    /// The same clip reopens right away (folder refresh, Retry): keep the
    /// position and whether it was playing.
    Reopen,
    /// The clip comes back on Play (window hidden, handed to the system
    /// player): keep the position, paused.
    Suspend,
    /// The clip goes away (Esc, Close, filtered or unstarred, inline video
    /// off, another item opened): forget the position.
    Leave,
}

/// The position kept after `close`: the live player's (`live`), or with none
/// left, one an earlier close kept (`saved`).
fn kept_position(close: VideoClose, live: Option<Resume>, saved: Option<Resume>) -> Option<Resume> {
    let kept = live.or(saved);
    match close {
        VideoClose::Reopen => kept,
        VideoClose::Suspend => kept.map(|resume| Resume {
            playing: false,
            ..resume
        }),
        VideoClose::Leave => None,
    }
}

pub(super) struct VideoViewState {
    generation: u64,
    identity: Option<SessionId>,
    /// Presents `player`. Declared first so even an implicit drop detaches the
    /// layer before the player goes.
    layer: Option<LayerHost>,
    player: Option<VideoPlayer>,
    error: Option<String>,
    events: Option<Task<()>>,
    /// A vsync callback is scheduled for the current session.
    frames_running: bool,
    /// The layer has shown its first frame, or the wait for it timed out.
    first_frame: bool,
    /// When the wait for the first frame began (the player became ready).
    first_frame_wait: Option<Instant>,
    /// The snapshot as of the last poll-driven render.
    rendered: VideoSnapshot,
    // Audio settings persisted in `Prefs`; each new player gets them.
    volume: f32,
    muted: bool,
    volume_dragging: bool,
    /// Playback speed kept across clips during one Stage visit; resets on leave (§7).
    rate: f32,
    speed_menu_open: bool,
    /// Manual loop toggle for this Stage visit (`None` = auto for ≤ 30 s clips).
    loop_override: Option<bool>,
    /// Transient centered OSD pill (speed, volume, seek, loop).
    osd: Option<String>,
    osd_gen: u64,
    /// Status-slot resume pill ("Resumed at 1:04 · Start over [Home]"), 4 s (§7).
    resume_pill: Option<f64>,
    resume_pill_gen: u64,
    /// In-session + persisted clip positions (D45, §7).
    pub(in crate::gallery) positions: PositionStore,
    /// True after a frame step until play/seek/clip-change, showing tenths on the clock.
    stepping_tenths: bool,
    last_frame_step: Option<Instant>,
    /// When a real mid-playback stall (`Waiting` after first frame) started.
    stalled_since: Option<Instant>,
    stall_gen: u64,
    resume: Option<Resume>,
    /// Separate playhead view so playhead ticks never re-render the gallery.
    playhead: Entity<Playhead>,
    chrome: Chrome,
}

/// Returns `(will_loop, is_auto)` for a clip's `duration` and optional session override.
pub(super) fn resolve_loop(duration: Option<f64>, override_state: Option<bool>) -> (bool, bool) {
    match override_state {
        Some(manual) => (manual, false),
        None => {
            let auto = should_auto_loop(duration);
            (auto, auto)
        }
    }
}

/// Formats a speed multiplier concisely: "0.5×", "0.75×", "1×", "1.25×", "1.5×", "2×".
pub(super) fn speed_label(rate: f32) -> String {
    let rounded = (rate * 100.0).round() as i32;
    if rounded % 100 == 0 {
        format!("{}×", rounded / 100)
    } else if rounded % 10 == 0 {
        format!("{:.1}×", f32::from(rounded as i16) / 100.0)
    } else {
        format!("{:.2}×", f32::from(rounded as i16) / 100.0)
    }
}

impl VideoViewState {
    pub(super) fn new(
        gallery: WeakEntity<Gallery>,
        prefs: &Prefs,
        cx: &mut Context<Gallery>,
    ) -> Self {
        let playhead = cx.new(|_| Playhead::new(gallery));
        let persisted = prefs
            .video_positions
            .iter()
            .map(|(path, position, duration)| SavedPosition {
                path: path.clone(),
                position: *position,
                duration: *duration,
            })
            .collect();
        Self {
            generation: 0,
            identity: None,
            layer: None,
            player: None,
            error: None,
            events: None,
            frames_running: false,
            first_frame: false,
            first_frame_wait: None,
            rendered: VideoSnapshot::default(),
            volume: prefs.video_volume.clamp(0.0, 1.0),
            muted: prefs.video_muted,
            volume_dragging: false,
            rate: 1.0,
            speed_menu_open: false,
            loop_override: None,
            osd: None,
            osd_gen: 0,
            resume_pill: None,
            resume_pill_gen: 0,
            positions: PositionStore::new(persisted),
            stepping_tenths: false,
            last_frame_step: None,
            stalled_since: None,
            stall_gen: 0,
            resume: None,
            playhead,
            chrome: Chrome::default(),
        }
    }
}

impl Gallery {
    pub(crate) fn playhead_view(&self) -> AnyView {
        self.video.playhead.clone().into()
    }

    pub(super) fn current_video_path(&self) -> Option<&Path> {
        self.video.identity.as_ref().map(|id| id.path.as_path())
    }

    /// Redraws the playhead. Notifies by id rather than `update`, because the
    /// playhead's own listeners (scrubber click, wheel) call into the gallery
    /// while the playhead is leased, and a nested `update` panics.
    pub(super) fn notify_playhead(&self, cx: &mut Context<Self>) {
        gpui::App::notify(cx, self.video.playhead.entity_id());
    }

    /// Resets per-Stage-visit settings (speed resets to 1×, loop override and menus clear).
    pub(super) fn reset_video_visit(&mut self) {
        self.video.rate = 1.0;
        self.video.loop_override = None;
        self.video.speed_menu_open = false;
        self.video.volume_dragging = false;
        self.video.osd = None;
        self.video.osd_gen += 1;
        self.dismiss_resume_pill();
    }

    pub(super) fn dismiss_resume_pill(&mut self) {
        self.video.resume_pill = None;
        self.video.resume_pill_gen += 1;
    }

    fn show_resume_pill(&mut self, position: f64, cx: &mut Context<Self>) {
        self.video.resume_pill = Some(position);
        self.video.resume_pill_gen += 1;
        let gen = self.video.resume_pill_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            this.update(cx, |this, cx| {
                if this.video.resume_pill_gen == gen {
                    this.video.resume_pill = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn sync_persisted_positions(&mut self) {
        self.prefs.video_positions = self
            .video
            .positions
            .persisted()
            .iter()
            .map(|e| (e.path.clone(), e.position, e.duration))
            .collect();
        self.prefs.save();
    }

    fn record_live_video_position(&mut self) {
        let Some((player, identity)) = self.video.player.as_ref().zip(self.video.identity.as_ref())
        else {
            return;
        };
        let snap = player.snapshot();
        if snap.state == PlaybackState::Failed {
            return;
        }
        let ended = snap.state == PlaybackState::Ended;
        if self
            .video
            .positions
            .record(&identity.path, snap.position, snap.duration, ended)
        {
            self.sync_persisted_positions();
        }
    }

    pub(super) fn close_video_menus(&mut self, cx: &mut Context<Self>) -> bool {
        if self.video.speed_menu_open {
            self.video.speed_menu_open = false;
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn effective_video_loop(&self) -> (bool, bool) {
        let duration = self
            .video
            .player
            .as_ref()
            .and_then(|p| p.snapshot().duration);
        resolve_loop(duration, self.video.loop_override)
    }

    pub(super) fn sync_video_loop(&mut self) {
        let (will_loop, _) = self.effective_video_loop();
        if let Some(player) = self.video.player.as_mut() {
            if player.snapshot().looping != will_loop {
                player.set_looping(will_loop);
            }
        }
    }

    pub(super) fn show_video_osd(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.video.osd = Some(text.into());
        self.video.osd_gen += 1;
        let gen = self.video.osd_gen;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1100))
                .await;
            this.update(cx, |this, cx| {
                if this.video.osd_gen == gen {
                    this.video.osd = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
    pub(super) fn selected_video_path(&self) -> Option<PathBuf> {
        self.selected.and_then(|i| match self.entries.get(i) {
            Some(Entry::Media(item)) if item.kind == MediaKind::Video => Some(item.path.clone()),
            _ => None,
        })
    }

    pub(super) fn player_shortcuts_blocked(&self) -> bool {
        self.search_open
            || self.name_kind.is_some()
            || self.collision.is_some()
            || self.about_open
            || self.playback_hidden
    }

    fn video_session_current(&self, identity: &SessionId) -> bool {
        identity.is_current(
            self.video.identity.as_ref(),
            self.selected_video_path().as_deref(),
        ) && self.prefs.video_inline
            && !self.playback_hidden
    }

    /// True when a live player owns the stage, so GPUI must leave it transparent
    /// for the native layer underneath.
    pub(super) fn video_layer_wanted(&self) -> bool {
        self.video.error.is_none()
            && self
                .video
                .player
                .as_ref()
                .is_some_and(|player| player.snapshot().state != PlaybackState::Failed)
    }

    /// True while a live video owns the viewer. The root then paints nothing
    /// opaque beneath its stage and skips the hidden browser entirely, which
    /// also keeps per-frame renders cheap.
    pub(super) fn video_stage_up(&self) -> bool {
        self.selected_video_path().is_some() && self.video_layer_wanted()
    }

    /// Closes the player for `close`, keeping where it stood only when the
    /// same clip comes back (see `kept_position`).
    pub(super) fn close_video(&mut self, close: VideoClose) {
        self.record_live_video_position();
        let live = self
            .video
            .player
            .as_ref()
            .zip(self.video.identity.as_ref())
            .map(|(player, identity)| Resume {
                path: identity.path.clone(),
                position: player.snapshot().position,
                playing: player.wants_playback(),
            });
        self.video.resume = kept_position(close, live, self.video.resume.take());
        self.dispose_video();
    }

    /// Removes the native layer, then releases audio and the player.
    pub(super) fn dispose_video(&mut self) {
        self.video.generation += 1;
        self.video.events.take();
        self.video.layer.take();
        if let Some(mut player) = self.video.player.take() {
            player.dispose();
        }
        self.video.identity = None;
        self.video.error = None;
        self.video.frames_running = false;
        self.video.first_frame = false;
        self.video.first_frame_wait = None;
        self.video.speed_menu_open = false;
        self.video.volume_dragging = false;
        self.video.stepping_tenths = false;
        self.video.last_frame_step = None;
        self.video.stalled_since = None;
        self.video.stall_gen += 1;
        self.dismiss_resume_pill();
    }

    /// Hiding retains the selection and position, but reopening native
    /// playback requires Play.
    pub(crate) fn hide_playback(&mut self, cx: &mut Context<Self>) {
        self.playback_hidden = true;
        self.stop_slideshow();
        self.close_video(VideoClose::Suspend);
        self.notify_playhead(cx);
        cx.notify();
    }

    /// Pauses a playing video and stops any slideshow, without hiding playback.
    pub(crate) fn pause_playback(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.slideshow {
            self.stop_slideshow();
            changed = true;
        }
        if let Some(player) = self.video.player.as_mut() {
            player.pause();
            self.wake_chrome(cx);
            self.notify_playhead(cx);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Drops a saved position unless `selected` is the video it belongs to,
    /// so passing through a photo or another video starts this one over.
    pub(super) fn keep_video_position_for(&mut self, selected: Option<&Path>) {
        let resume = self.video.resume.take();
        self.video.resume = resume.filter(|resume| Some(resume.path.as_path()) == selected);
    }

    pub(crate) fn show_playback(&mut self, cx: &mut Context<Self>) {
        if self.playback_hidden {
            self.playback_hidden = false;
            cx.notify();
        }
    }

    pub(super) fn prepare_video(&mut self, cx: &mut Context<Self>) {
        self.dispose_video();
        self.stop_slideshow();
        let Some(path) = self.selected_video_path() else {
            return;
        };
        if !self.prefs.video_inline || self.playback_hidden {
            return;
        }
        let resume = self
            .video
            .resume
            .take()
            .filter(|resume| resume.path == path);
        let saved_resume = if resume.is_none() {
            self.video.positions.get(&path)
        } else {
            None
        };
        let identity = SessionId {
            path,
            generation: self.video.generation,
        };
        self.video.identity = Some(identity.clone());
        let (wake, mut events) = futures::channel::mpsc::unbounded::<()>();
        let wake = Arc::new(move || {
            let _ = wake.unbounded_send(());
        });
        match VideoPlayer::new(&identity.path, wake) {
            Ok(mut player) => {
                player.set_volume(self.video.volume);
                player.set_muted(self.video.muted);
                player.set_rate(self.video.rate);
                let (will_loop, _) = resolve_loop(None, self.video.loop_override);
                player.set_looping(will_loop);
                // Both are queued until the player is ready. Autoplay by default
                // unless a suspend explicitly parked the clip paused.
                let autoplay = resume.as_ref().is_none_or(|r| r.playing);
                if let Some(resume) = resume {
                    player.seek(resume.position);
                } else if let Some(saved_pos) = saved_resume {
                    player.seek(saved_pos);
                    self.show_resume_pill(saved_pos, cx);
                }
                if autoplay {
                    player.play();
                }
                self.video.player = Some(player);
                self.video.chrome.reset_visible();
                self.arm_chrome_timer(cx);
                // The stage hides the grid that normally drives thumb demand.
                if let Some(index) = self.selected {
                    let strip = self.filmstrip_indices(index);
                    self.queue_strip_thumbs(&strip, cx);
                }
            }
            Err(error) => {
                self.video.error = Some(error);
                self.notify_playhead(cx);
                return;
            }
        }
        // Native events (readiness, play/pause/stall, landed seeks) arrive here
        // even while paused, when no vsync loop runs.
        self.video.events = Some(cx.spawn(async move |this, cx| {
            while events.next().await.is_some() {
                while events.try_recv().is_ok() {}
                let current = this
                    .update(cx, |this, cx| {
                        let current = this.video_session_current(&identity);
                        if current {
                            this.poll_video(cx);
                        }
                        current
                    })
                    .unwrap_or(false);
                if !current {
                    break;
                }
            }
        }));
        self.notify_playhead(cx);
        cx.notify();
    }

    fn poll_video(&mut self, cx: &mut Context<Self>) {
        let Some(player) = self.video.player.as_mut() else {
            return;
        };
        let before = player.snapshot().clone();
        let polled = player.poll();
        let duration_now = player.snapshot().duration;
        if let (Some(dur), Some(path)) = (
            duration_now,
            self.video.identity.as_ref().map(|id| id.path.clone()),
        ) {
            self.video_durations.insert(path, dur);
        }
        let (will_loop, _) = resolve_loop(duration_now, self.video.loop_override);
        if player.snapshot().looping != will_loop {
            player.set_looping(will_loop);
        }
        let need = if polled || player.snapshot().looping != self.video.rendered.looping {
            render_need(&self.video.rendered, &before, player.snapshot())
        } else {
            RenderNeed::None
        };
        if player.snapshot().state == PlaybackState::Failed {
            // The stage falls back to a message; nothing may show through it.
            self.video.layer = None;
        }
        let mut stage_notify = false;
        if !self.video.first_frame && player.snapshot().state != PlaybackState::Loading {
            let wait = *self.video.first_frame_wait.get_or_insert_with(Instant::now);
            let shown = self
                .video
                .layer
                .as_ref()
                .is_some_and(LayerHost::is_ready_for_display);
            if shown || wait.elapsed() >= FIRST_FRAME_WAIT {
                self.video.first_frame = true;
                stage_notify = true;
            }
        }
        let snapshot_now = player.snapshot().clone();
        let restart_frames = player.needs_frames() && !self.video.frames_running;
        let is_stalled = snapshot_now.state == PlaybackState::Waiting
            && self.video.first_frame
            && !player.is_scrubbing();
        self.update_stall_state(is_stalled, cx);
        match need {
            RenderNeed::Stage => {
                self.video.rendered = snapshot_now;
                if self.video.rendered.state == PlaybackState::Ended {
                    if let Some(path) = self.video.identity.as_ref().map(|id| id.path.clone()) {
                        if self.video.positions.clear_clip(&path) {
                            self.sync_persisted_positions();
                        }
                    }
                }
                if matches!(
                    self.video.rendered.state,
                    PlaybackState::Paused | PlaybackState::Ended
                ) {
                    self.wake_chrome(cx);
                }
                self.notify_playhead(cx);
                cx.notify();
            }
            RenderNeed::Playhead => {
                self.video.rendered = snapshot_now;
                self.notify_playhead(cx);
                if stage_notify || restart_frames {
                    cx.notify();
                }
            }
            RenderNeed::None => {
                if stage_notify || restart_frames {
                    self.video.rendered = snapshot_now;
                    self.notify_playhead(cx);
                    cx.notify();
                }
            }
        }
    }

    /// Keeps the native layer on the stage GPUI just laid out and starts the
    /// vsync loop when needed. Runs in prepaint, so the layer follows resizes,
    /// fullscreen and scale changes in the same frame GPUI draws them.
    pub(super) fn sync_video_stage(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(player) = self.video.player.as_ref() else {
            return;
        };
        if self.video.layer.is_none() {
            self.video.layer = LayerHost::install(window, player);
            if self.video.layer.is_none() {
                // Without a layer nothing would ever show; say so instead of
                // leaving "Loading video…" over a clip that plays only audio.
                self.dispose_video();
                self.video.error =
                    Some("The video layer could not be attached to this window.".into());
                cx.notify();
                return;
            }
        }
        if let Some(layer) = &self.video.layer {
            layer.sync(bounds, window.scale_factor(), STAGE_BG);
        }
        if !self.video.frames_running && self.video_wants_frames() {
            if let Some(identity) = self.video.identity.clone() {
                self.video.frames_running = true;
                cx.on_next_frame(window, move |this, window, cx| {
                    this.video_frame(identity, window, cx)
                });
            }
        }
    }

    /// The layer's first frame has no event (see `LayerHost`), so once the
    /// player is ready polls run until it shows or `FIRST_FRAME_WAIT` passes,
    /// and afterwards only while the playhead moves.
    fn video_wants_frames(&self) -> bool {
        let Some(player) = self.video.player.as_ref() else {
            return false;
        };
        let first_frame_pending = self.video.layer.is_some()
            && !self.video.first_frame
            && player.snapshot().state != PlaybackState::Loading;
        self.video_layer_wanted() && (first_frame_pending || player.needs_frames())
    }

    /// One vsync step: moves the playhead in the frame it changes. Stops
    /// itself once playback stops; native events take over from there.
    fn video_frame(&mut self, identity: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.video_session_current(&identity) {
            return;
        }
        self.poll_video(cx);
        if self.video_wants_frames() {
            cx.on_next_frame(window, move |this, window, cx| {
                this.video_frame(identity, window, cx)
            });
        } else {
            self.video.frames_running = false;
        }
    }

    fn update_stall_state(&mut self, stalled: bool, cx: &mut Context<Self>) {
        if stalled {
            if self.video.stalled_since.is_none() {
                self.video.stalled_since = Some(Instant::now());
                self.video.stall_gen += 1;
                let gen = self.video.stall_gen;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(STALL_DELAY).await;
                    this.update(cx, |this, cx| {
                        if this.video.stall_gen == gen && this.video.stalled_since.is_some() {
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        } else if self.video.stalled_since.take().is_some() {
            self.video.stall_gen += 1;
            cx.notify();
        }
    }
}

/// Which view(s) a snapshot transition needs to re-render.
///
/// Any change besides playhead/buffered requires the full stage (play/pause
/// icon, duration subtitle, ended/error state). Playhead-only ticks notify
/// only `Playhead`, so `Gallery` never re-renders while a clip plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenderNeed {
    None,
    Playhead,
    Stage,
}

fn render_need(
    rendered: &VideoSnapshot,
    before: &VideoSnapshot,
    after: &VideoSnapshot,
) -> RenderNeed {
    const TIMELINE_STEPS: f64 = 1000.0;
    // At most ~30 playhead renders per second at 1x, even on short clips.
    const MIN_STEP: f64 = 1.0 / 30.0;
    let stage_differs = |shown: &VideoSnapshot| {
        VideoSnapshot {
            position: after.position,
            buffered: after.buffered,
            ..shown.clone()
        } != *after
    };
    if stage_differs(rendered) || stage_differs(before) {
        return RenderNeed::Stage;
    }
    let step = after
        .duration
        .map_or(0.0, |d| d / TIMELINE_STEPS)
        .max(MIN_STEP);
    let moved = (after.position - rendered.position).abs() >= step
        || after.position.floor() != rendered.position.floor()
        || after.buffered != rendered.buffered;
    if moved {
        RenderNeed::Playhead
    } else {
        RenderNeed::None
    }
}

pub(super) fn opens_inline(kind: MediaKind, video_inline: bool) -> bool {
    kind == MediaKind::Image || video_inline
}

pub(super) fn slideshow_eligible(entry: &Entry) -> bool {
    matches!(entry, Entry::Media(item) if item.kind == MediaKind::Image)
}

#[cfg(test)]
mod tests {
    use super::{
        kept_position, opens_inline, render_need, resolve_loop, slideshow_eligible, speed_label,
        RenderNeed, Resume, SessionId, VideoClose,
    };
    use crate::media::{
        video::{PlaybackState, VideoSnapshot},
        Entry, MediaItem, MediaKind,
    };

    #[test]
    fn playhead_renders_only_when_it_moves_visibly() {
        let at = |position| VideoSnapshot {
            position,
            duration: Some(100.0),
            ..Default::default()
        };
        let need = |rendered: &VideoSnapshot, after: &VideoSnapshot| {
            render_need(rendered, rendered, after)
        };
        // 100 s over 1000 steps: 100 ms is the smallest visible move.
        assert_eq!(need(&at(10.0), &at(10.05)), RenderNeed::None);
        assert_eq!(need(&at(10.0), &at(10.15)), RenderNeed::Playhead);
        assert_eq!(
            need(&at(10.99), &at(11.0)),
            RenderNeed::Playhead,
            "clock label ticks"
        );
        let playing = VideoSnapshot {
            state: PlaybackState::Playing,
            ..at(10.0)
        };
        assert_eq!(need(&at(10.0), &playing), RenderNeed::Stage);
        let short = |position| VideoSnapshot {
            duration: Some(5.0),
            ..at(position)
        };
        assert_eq!(
            need(&short(1.0), &short(1.0 + 1.0 / 60.0)),
            RenderNeed::None
        );
        assert_eq!(
            need(&short(1.0), &short(1.0 + 1.0 / 30.0)),
            RenderNeed::Playhead
        );
    }

    #[test]
    fn a_poll_back_to_the_last_rendered_state_still_renders() {
        // Shift+→ at the end: the poll rendered Ended, the seek command then
        // showed Paused, and the landing returns to Ended.
        let ended = VideoSnapshot {
            state: PlaybackState::Ended,
            position: 30.0,
            duration: Some(30.0),
            ..Default::default()
        };
        let seeking = VideoSnapshot {
            state: PlaybackState::Paused,
            ..ended.clone()
        };
        assert_eq!(render_need(&ended, &seeking, &ended), RenderNeed::Stage);
        assert_eq!(render_need(&ended, &ended, &ended), RenderNeed::None);
    }

    #[test]
    fn video_preference_controls_routing_and_slideshows_accept_only_photos() {
        assert!(opens_inline(MediaKind::Image, false));
        assert!(opens_inline(MediaKind::Image, true));
        assert!(!opens_inline(MediaKind::Video, false));
        assert!(opens_inline(MediaKind::Video, true));
        let mut entry = Entry::Media(MediaItem {
            path: "/library/clip.mov".into(),
            name: "clip.mov".into(),
            kind: MediaKind::Video,
            modified: 0,
            size: 0,
        });
        assert!(!slideshow_eligible(&entry));
        if let Entry::Media(item) = &mut entry {
            item.kind = MediaKind::Image;
        }
        assert!(slideshow_eligible(&entry));
    }

    #[test]
    fn only_closes_that_bring_the_same_clip_back_keep_its_position() {
        let at = |position, playing| {
            Some(Resume {
                path: "/library/clip.mov".into(),
                position,
                playing,
            })
        };
        let kept = |close| kept_position(close, at(12.0, true), None);
        assert_eq!(kept(VideoClose::Reopen), at(12.0, true));
        assert_eq!(kept(VideoClose::Suspend), at(12.0, false), "waits for Play");
        // Hidden, then refreshed: the player is gone but its position stays.
        let after_hide = kept_position(VideoClose::Reopen, None, at(12.0, false));
        assert_eq!(after_hide, at(12.0, false));
        assert_eq!(kept(VideoClose::Leave), None);
        let saved = kept_position(VideoClose::Leave, None, at(12.0, false));
        assert_eq!(saved, None, "leaving forgets a hidden clip's position");
    }

    #[test]
    fn loop_resolution_auto_loops_short_clips_until_manually_overridden() {
        assert_eq!(resolve_loop(Some(14.0), None), (true, true));
        assert_eq!(resolve_loop(Some(30.0), None), (true, true));
        assert_eq!(resolve_loop(Some(30.1), None), (false, false));
        assert_eq!(resolve_loop(None, None), (false, false));
        assert_eq!(resolve_loop(Some(14.0), Some(false)), (false, false));
        assert_eq!(resolve_loop(Some(188.0), Some(true)), (true, false));
    }

    #[test]
    fn speed_labels_drop_trailing_zeros() {
        assert_eq!(speed_label(0.5), "0.5×");
        assert_eq!(speed_label(0.75), "0.75×");
        assert_eq!(speed_label(1.0), "1×");
        assert_eq!(speed_label(1.25), "1.25×");
        assert_eq!(speed_label(1.5), "1.5×");
        assert_eq!(speed_label(2.0), "2×");
    }

    #[test]
    fn late_ticks_cannot_target_a_reopened_path_or_a_different_selection() {
        let first = SessionId {
            path: "/library/clip.mov".into(),
            generation: 1,
        };
        let reopened = SessionId {
            generation: 2,
            ..first.clone()
        };
        let other = SessionId {
            path: "/library/other.mov".into(),
            ..first.clone()
        };
        assert!(first.is_current(Some(&first), Some(first.path.as_path())));
        assert!(!first.is_current(Some(&reopened), Some(first.path.as_path())));
        assert!(!first.is_current(Some(&other), Some(other.path.as_path())));
        assert!(!first.is_current(Some(&first), Some(other.path.as_path())));
        assert!(!first.is_current(None, Some(first.path.as_path())));
        assert!(!first.is_current(Some(&first), None));
    }
}
