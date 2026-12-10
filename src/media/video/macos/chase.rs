//! Seek and end-of-video bookkeeping for `VideoPlayer`, kept free of
//! native calls so the rules can be tested.

/// A stop this close to the end counts as having played through.
const END_SLOP: f64 = 0.05;

/// Exact seeks are coalesced: at most one is in flight, and when it lands the
/// newest requested target (if any) is issued next, so a burst of seeks never
/// cancels one that is about to land.
#[derive(Default)]
pub(super) struct SeekChase {
    last_id: u64,
    in_flight: Option<(u64, f64)>,
    pending: Option<f64>,
    ended: bool,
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
    fn unknown_duration_ends_only_when_avfoundation_reports_it() {
        let mut chase = SeekChase::default();
        assert!(!chase.stopped(3.0, None, false), "paused outside the app");
        assert!(chase.stopped(3.0, None, true));
        assert!(chase.request(0.0, None), "replay seeks back to the start");
        assert!(!chase.ended());
        assert!(chase.stopped(9.98, END, false), "a stop at the known end");
    }
}
