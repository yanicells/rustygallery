//! Seek, scrub and end-of-video bookkeeping for `VideoPlayer`, kept free of
//! native calls so the rules can be tested.

/// A stop this close to the end counts as having played through.
const END_SLOP: f64 = 0.05;

/// Exact seeks are coalesced: at most one is in flight, and when it lands the
/// newest requested target (if any) is issued next. Dragging therefore chases
/// the pointer without ever cancelling a seek that is about to land.
#[derive(Default)]
pub(super) struct SeekChase {
    last_id: u64,
    in_flight: Option<(u64, f64)>,
    pending: Option<f64>,
    ended: bool,
    /// While dragging: whether playback resumes when the drag ends.
    scrub_resume: Option<bool>,
}

/// What a landed seek leaves to do.
#[derive(Debug, PartialEq)]
pub(super) enum Landed {
    /// A newer target is waiting; issue it.
    Next,
    /// The seek reached the end of the video.
    Ended,
    /// Nothing else is pending; playback may resume.
    Settled,
}

impl SeekChase {
    /// Records `target` as the newest wanted position. False when there is
    /// nothing to do: the video already ended and `target` is at or past it.
    pub(super) fn request(&mut self, target: f64, duration: Option<f64>) -> bool {
        if self.ended && duration.is_some_and(|end| target >= end) {
            return false;
        }
        self.ended = false;
        self.pending = Some(target);
        true
    }

    /// The seek to issue now as `(id, target)`, unless one is still in flight.
    pub(super) fn issue(&mut self) -> Option<(u64, f64)> {
        if self.in_flight.is_some() {
            return None;
        }
        let target = self.pending.take()?;
        self.last_id += 1;
        self.in_flight = Some((self.last_id, target));
        self.in_flight
    }

    /// The id of the seek in flight, if any.
    pub(super) fn in_flight(&self) -> Option<u64> {
        self.in_flight.map(|(id, _)| id)
    }

    /// Settles seek `id`. None when it is not the seek in flight.
    pub(super) fn land(&mut self, id: u64, duration: Option<f64>) -> Option<Landed> {
        let (_, target) = self.in_flight.filter(|(current, _)| *current == id)?;
        self.in_flight = None;
        Some(if self.pending.is_some() {
            Landed::Next
        } else if duration.is_some_and(|end| target >= end) {
            self.ended = true;
            Landed::Ended
        } else {
            Landed::Settled
        })
    }

    /// Playback stopped on its own at `position`. True when that was the end:
    /// AVFoundation said so (`reached_end`), or the stop is at the known
    /// duration. Otherwise something outside the app paused it.
    pub(super) fn stopped(
        &mut self,
        position: f64,
        duration: Option<f64>,
        reached_end: bool,
    ) -> bool {
        self.ended = reached_end || duration.is_some_and(|end| position >= end - END_SLOP);
        self.ended
    }

    /// True while a seek is in flight or waiting to be issued.
    pub(super) fn busy(&self) -> bool {
        self.in_flight.is_some() || self.pending.is_some()
    }

    pub(super) fn ended(&self) -> bool {
        self.ended
    }

    #[allow(dead_code)]
    pub(super) fn clear_ended(&mut self) {
        self.ended = false;
    }

    /// Starts a drag unless one is running. True when it just started.
    pub(super) fn begin_scrub(&mut self, playing: bool) -> bool {
        let first = self.scrub_resume.is_none();
        if first {
            self.scrub_resume = Some(playing);
        }
        first
    }

    /// True while a drag will resume playback on release: it was playing
    /// when the drag began, and the drag is not at the end of the video.
    pub(super) fn resumes_after_scrub(&self) -> bool {
        self.scrub_resume == Some(true) && !self.ended
    }

    /// Ends a drag. True when playback should resume (see `resumes_after_scrub`).
    pub(super) fn end_scrub(&mut self) -> bool {
        let resume = self.resumes_after_scrub();
        self.scrub_resume = None;
        resume
    }

    /// Drops a drag without resuming playback.
    pub(super) fn cancel_scrub(&mut self) {
        self.scrub_resume = None;
    }

    pub(super) fn is_scrubbing(&self) -> bool {
        self.scrub_resume.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{Landed, SeekChase};

    const END: Option<f64> = Some(10.0);

    #[test]
    fn a_newer_target_replaces_the_pending_one_and_waits_for_the_landing() {
        let mut chase = SeekChase::default();
        assert!(chase.request(1.0, END));
        assert_eq!(chase.issue(), Some((1, 1.0)));
        chase.request(2.0, END);
        chase.request(3.0, END);
        assert_eq!(chase.issue(), None, "one seek in flight at a time");
        assert_eq!(chase.land(7, END), None, "stale landings are ignored");
        assert_eq!(chase.land(1, END), Some(Landed::Next));
        assert_eq!(chase.issue(), Some((2, 3.0)), "only the newest target");
        assert_eq!(chase.land(2, END), Some(Landed::Settled));
        assert!(!chase.busy());
    }

    #[test]
    fn landing_at_the_duration_ends_and_further_seeks_past_it_do_nothing() {
        let mut chase = SeekChase::default();
        chase.request(10.0, END);
        chase.issue();
        assert_eq!(chase.land(1, END), Some(Landed::Ended));
        assert!(chase.ended());
        assert!(!chase.request(15.0, END));
        assert_eq!(chase.issue(), None);
        assert!(chase.request(4.0, END), "seeking back leaves the end");
        assert!(!chase.ended());
    }

    #[test]
    fn a_drag_that_ends_at_the_end_does_not_resume() {
        let mut chase = SeekChase::default();
        assert!(chase.begin_scrub(true));
        assert!(!chase.begin_scrub(false), "one drag at a time");
        chase.request(10.0, END);
        chase.issue();
        chase.land(1, END);
        assert!(!chase.end_scrub());

        // Released before the last seek lands: resume is asked for, and the
        // landing at the end then stops playback instead.
        let mut chase = SeekChase::default();
        chase.begin_scrub(true);
        chase.request(10.0, END);
        chase.issue();
        assert!(chase.end_scrub());
        assert_eq!(chase.land(1, END), Some(Landed::Ended));
    }

    #[test]
    fn a_drag_of_a_playing_video_still_counts_as_playing_until_the_end() {
        let mut chase = SeekChase::default();
        chase.begin_scrub(true);
        assert!(chase.resumes_after_scrub());
        chase.request(10.0, END);
        chase.issue();
        chase.land(1, END);
        assert!(!chase.resumes_after_scrub(), "not once it reaches the end");
        let mut chase = SeekChase::default();
        chase.begin_scrub(false);
        assert!(!chase.resumes_after_scrub());
    }

    #[test]
    fn a_cancelled_drag_never_resumes() {
        let mut chase = SeekChase::default();
        chase.begin_scrub(true);
        chase.cancel_scrub();
        assert!(!chase.is_scrubbing());
        assert!(!chase.end_scrub(), "a lost release can't resume later");
        assert!(chase.begin_scrub(false), "the next press starts a new drag");
    }

    #[test]
    fn unknown_duration_ends_only_when_avfoundation_reports_it() {
        let mut chase = SeekChase::default();
        assert!(!chase.stopped(3.0, None, false), "paused outside the app");
        assert!(chase.stopped(3.0, None, true));
        assert!(chase.request(0.0, None), "replay seeks back to the start");
        assert!(!chase.ended());
        assert!(chase.stopped(9.98, END, false), "a stop at the known end");
    }
}
