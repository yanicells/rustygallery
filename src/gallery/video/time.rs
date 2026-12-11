//! Clock labels for the player: "1:12", "1:02:03", "1:12.4" while stepping,
//! and "−1:56" for remaining time.

/// `seconds` as m:ss, or h:mm:ss when `hours` (the clip is an hour or longer,
/// so every label of that clip has the same shape). `tenths` adds ".d".
pub(crate) fn clock(seconds: f64, hours: bool, tenths: bool) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    // Whole tenths, so 59.96 s never reads "0:59.10".
    let total_tenths = (seconds * 10.0).floor() as u64;
    let whole = total_tenths / 10;
    let mut label = if hours {
        format!("{}:{:02}:{:02}", whole / 3600, whole / 60 % 60, whole % 60)
    } else {
        format!("{}:{:02}", whole / 60, whole % 60)
    };
    if tenths {
        label.push_str(&format!(".{}", total_tenths % 10));
    }
    label
}

/// Time left until `duration`, with a leading minus sign.
pub(crate) fn remaining(position: f64, duration: f64, hours: bool) -> String {
    // Round up so the label reaches −0:00 only at the very end.
    let left = (duration - position).max(0.0).ceil();
    format!("−{}", clock(left, hours, false))
}

/// The player's main label: ("1:12", "3:08"), or ("−1:56", "3:08").
pub(crate) fn position_label(
    position: f64,
    duration: Option<f64>,
    show_remaining: bool,
    tenths: bool,
) -> (String, String) {
    let Some(duration) = duration.filter(|d| d.is_finite() && *d > 0.0) else {
        return (clock(position, false, tenths), "--:--".into());
    };
    let hours = duration >= 3600.0;
    let current = if show_remaining {
        remaining(position, duration, hours)
    } else {
        clock(position, hours, tenths)
    };
    (current, clock(duration, hours, false))
}

/// Compact duration label for grid pills and subtitles: "0:42", "3:08", "1:02:03".
pub(crate) fn duration_label(seconds: f64) -> Option<String> {
    (seconds.is_finite() && seconds > 0.0).then(|| clock(seconds, seconds >= 3600.0, false))
}

#[cfg(test)]
mod tests {
    use super::{clock, duration_label, position_label, remaining};

    #[test]
    fn clocks_use_minutes_until_the_clip_reaches_an_hour() {
        assert_eq!(clock(72.0, false, false), "1:12");
        assert_eq!(clock(5.0, false, false), "0:05");
        assert_eq!(clock(3723.0, true, false), "1:02:03");
        assert_eq!(clock(72.0, true, false), "0:01:12");
        assert_eq!(clock(f64::NAN, false, false), "0:00");
        assert_eq!(clock(-3.0, false, false), "0:00");
    }

    #[test]
    fn stepping_shows_tenths_without_rounding_up() {
        assert_eq!(clock(72.46, false, true), "1:12.4");
        assert_eq!(clock(59.96, false, true), "0:59.9");
    }

    #[test]
    fn remaining_counts_down_to_zero() {
        assert_eq!(remaining(72.0, 188.0, false), "−1:56");
        assert_eq!(remaining(187.2, 188.0, false), "−0:01");
        assert_eq!(remaining(190.0, 188.0, false), "−0:00");
    }

    #[test]
    fn the_label_pairs_position_and_duration() {
        let label = |pos, dur, rem| position_label(pos, dur, rem, false);
        assert_eq!(
            label(72.0, Some(188.0), false),
            ("1:12".into(), "3:08".into())
        );
        assert_eq!(
            label(72.0, Some(188.0), true),
            ("−1:56".into(), "3:08".into())
        );
        assert_eq!(label(4.0, None, false), ("0:04".into(), "--:--".into()));
    }

    #[test]
    fn duration_label_formats_positive_finite_durations() {
        assert_eq!(duration_label(42.0).as_deref(), Some("0:42"));
        assert_eq!(duration_label(188.0).as_deref(), Some("3:08"));
        assert_eq!(duration_label(3661.0).as_deref(), Some("1:01:01"));
        assert_eq!(duration_label(0.0), None);
        assert_eq!(duration_label(f64::NAN), None);
    }
}
