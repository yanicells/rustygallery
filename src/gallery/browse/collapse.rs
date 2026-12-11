//! Titlebar collapse (D42): measured on every layout, each step applies only
//! when the titlebar still overflows: the count hides, then the chips go
//! icon-only, then search becomes a button. The current crumb always stays.

use gpui::{FontWeight, SharedString, Window};

use crate::ui::text_width;

/// Search field width, and its collapsed button.
pub(super) const SEARCH_W: f32 = 200.0;
const SEARCH_BUTTON_W: f32 = 28.0;
/// Chip labels with an icon in front, as `render_chips` draws them.
pub(super) const CHIP_LABELS: [&str; 4] = ["All", "Photos", "Videos", "Starred"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Collapse {
    pub hide_count: bool,
    pub icon_chips: bool,
    pub search_button: bool,
}

/// Widths of the parts that can collapse, full and collapsed.
pub(super) struct Parts {
    pub count: f32,
    pub chips: (f32, f32),
    pub search: (f32, f32),
}

impl Collapse {
    fn width(self, parts: &Parts) -> f32 {
        let count = if self.hide_count { 0.0 } else { parts.count };
        let chips = if self.icon_chips {
            parts.chips.1
        } else {
            parts.chips.0
        };
        let search = if self.search_button {
            parts.search.1
        } else {
            parts.search.0
        };
        count + chips + search
    }

    /// The fewest steps that fit the collapsible parts into `room`.
    pub(super) fn fit(room: f32, parts: &Parts) -> Self {
        let mut c = Self::default();
        if c.width(parts) > room {
            c.hide_count = true;
        }
        if c.width(parts) > room {
            c.icon_chips = true;
        }
        if c.width(parts) > room {
            c.search_button = true;
        }
        c
    }
}

/// Measure the chips (full and icon-only) and the count label.
pub(super) fn measure(window: &Window, count: Option<&str>) -> Parts {
    let label = |text: &str| -> f32 {
        let text: SharedString = text.to_string().into();
        text_width(window, &text, 12., FontWeight::MEDIUM).into()
    };
    // Each chip: 9 pt padding a side; an icon chip adds a 12 pt glyph + 5 gap.
    // The well: 2 pt padding, hairline border, 1 pt gaps, 6 pt trailing margin.
    let well = 4. + 2. + 3. + 6.;
    let all = 18. + label(CHIP_LABELS[0]);
    let full = CHIP_LABELS[1..]
        .iter()
        .map(|l| 18. + 17. + label(l))
        .sum::<f32>();
    let icons = 3. * (18. + 12.);
    let count = count.map_or(0., |c| {
        let c: SharedString = c.to_string().into();
        8. + f32::from(text_width(window, &c, 12., FontWeight::NORMAL))
    });
    Parts {
        count,
        chips: (well + all + full, well + all + icons),
        search: (SEARCH_W, SEARCH_BUTTON_W),
    }
}

#[cfg(test)]
mod tests {
    use super::{Collapse, Parts};

    const PARTS: Parts = Parts {
        count: 100.,
        chips: (300., 120.),
        search: (200., 28.),
    };

    #[test]
    fn collapses_count_then_chips_then_search() {
        assert_eq!(Collapse::fit(700., &PARTS), Collapse::default());
        let count_only = Collapse {
            hide_count: true,
            ..Collapse::default()
        };
        assert_eq!(Collapse::fit(550., &PARTS), count_only);
        let chips = Collapse {
            icon_chips: true,
            ..count_only
        };
        assert_eq!(Collapse::fit(400., &PARTS), chips);
        let all = Collapse {
            search_button: true,
            ..chips
        };
        assert_eq!(Collapse::fit(200., &PARTS), all);
        assert_eq!(
            Collapse::fit(0., &PARTS),
            all,
            "never more than three steps"
        );
    }
}
