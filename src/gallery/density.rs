use super::{GAP, PAD};

pub(crate) const PRESET_SMALL: f32 = 120.0;
pub(crate) const PRESET_MEDIUM: f32 = 160.0;
pub(crate) const PRESET_LARGE: f32 = 248.0;
pub(crate) const DEFAULT_TILE: f32 = PRESET_MEDIUM;
pub(crate) const MIN_TILE: f32 = 64.0;
pub(crate) const MIN_COLS: usize = 2;
const PINCH_STEP: f32 = 0.15;

/// Accumulates trackpad magnify deltas into discrete grid zoom steps.
#[derive(Default)]
pub(crate) struct PinchAccumulator {
    accum: f32,
}

impl PinchAccumulator {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn reset(&mut self) {
        self.accum = 0.0;
    }

    /// Feed one magnify sample; returns signed zoom steps (+N zoom in, -N zoom out).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn feed(&mut self, delta: f32, began: bool, ended: bool) -> isize {
        if began {
            self.accum = 0.0;
        }
        let mut steps = 0;
        if delta.is_finite() && delta != 0.0 {
            if self.accum != 0.0 && self.accum.signum() != delta.signum() {
                self.accum = 0.0;
            }
            self.accum += delta;
            while self.accum >= PINCH_STEP {
                self.accum -= PINCH_STEP;
                steps += 1;
            }
            while self.accum <= -PINCH_STEP {
                self.accum += PINCH_STEP;
                steps -= 1;
            }
        }
        if ended {
            self.accum = 0.0;
        }
        steps
    }
}

fn usable_width(content_width: f32) -> f32 {
    (content_width - PAD * 2.0).max(MIN_TILE)
}

fn max_columns(usable: f32) -> usize {
    ((usable + GAP) / (MIN_TILE + GAP)).floor().max(1.0) as usize
}

/// Column count and actual tile width for `content_width` at target `tile_size`.
pub(crate) fn layout(content_width: f32, tile_size: f32) -> (usize, f32) {
    let usable = usable_width(content_width);
    let target = tile_size.max(MIN_TILE);
    let cols = ((usable + GAP) / (target + GAP)).floor().max(1.0) as usize;
    let tile = (usable - GAP * (cols.saturating_sub(1) as f32)) / cols as f32;
    (cols, tile.max(48.0))
}

/// Tile size that changes the grid by exactly one column at `content_width`,
/// or `None` at the limit (`MIN_COLS` when zooming in, `MIN_TILE` when out).
pub(crate) fn step_zoom(content_width: f32, tile_size: f32, zoom_in: bool) -> Option<f32> {
    let usable = usable_width(content_width);
    let (cols, _) = layout(content_width, tile_size);
    let max_cols = max_columns(usable);
    let next_cols = if zoom_in {
        if cols <= MIN_COLS {
            return None;
        }
        cols - 1
    } else {
        if cols >= max_cols {
            return None;
        }
        cols + 1
    };

    if next_cols >= max_cols {
        return Some(MIN_TILE);
    }

    let hi = (usable + GAP) / (next_cols as f32) - GAP;
    let lo = (usable + GAP) / ((next_cols + 1) as f32) - GAP;
    let mid = ((lo + hi) * 0.5).max(MIN_TILE);
    let tidy = (mid * 10.0).round() / 10.0;
    let chosen = if tidy > lo && tidy <= hi && tidy >= MIN_TILE {
        tidy
    } else {
        mid
    };
    Some(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_zoom_changes_column_count_by_one_and_clamps() {
        for width in [400.0, 700.0, 984.0, 1200.0, 1920.0, 3840.0] {
            let mut size = DEFAULT_TILE;
            let mut cols = layout(width, size).0;

            while let Some(next) = step_zoom(width, size, true) {
                let (next_cols, _) = layout(width, next);
                assert_eq!(next_cols, cols - 1, "zoom in at width {width}");
                size = next;
                cols = next_cols;
            }
            assert_eq!(cols, MIN_COLS, "zoom in stops at MIN_COLS for {width}");
            assert!(step_zoom(width, size, true).is_none());

            while let Some(next) = step_zoom(width, size, false) {
                let (next_cols, tile) = layout(width, next);
                assert_eq!(next_cols, cols + 1, "zoom out at width {width}");
                assert!(
                    tile >= MIN_TILE - 0.01,
                    "tile {tile} below MIN_TILE at width {width}"
                );
                size = next;
                cols = next_cols;
            }
            assert!(step_zoom(width, size, false).is_none());
            // One more column would push tiles below MIN_TILE.
            let next_tile = (usable_width(width) - GAP * cols as f32) / (cols + 1) as f32;
            assert!(next_tile < MIN_TILE, "max cols missed a step at {width}");
        }
    }

    #[test]
    fn narrow_width_does_not_zoom_below_min_cols_but_can_zoom_out() {
        // Large preset on a narrow window yields 1 column; zoom in is clamped,
        // while zoom out can still step to 2 columns.
        assert_eq!(layout(300.0, PRESET_LARGE).0, 1);
        assert!(step_zoom(300.0, PRESET_LARGE, true).is_none());
        let out = step_zoom(300.0, PRESET_LARGE, false).expect("can zoom out to 2 cols");
        assert_eq!(layout(300.0, out).0, 2);
    }

    #[test]
    fn pinch_accumulator_steps_reverses_and_resets() {
        let mut acc = PinchAccumulator::default();
        assert_eq!(acc.feed(0.06, true, false), 0);
        assert_eq!(acc.feed(0.06, false, false), 0);
        assert_eq!(acc.feed(0.06, false, false), 1); // 0.18 -> +1, remainder 0.03

        // Direction change drops the positive remainder before accumulating negative.
        assert_eq!(acc.feed(-0.10, false, false), 0);
        assert_eq!(acc.feed(-0.06, false, false), -1); // -0.16 -> -1, remainder -0.01

        // Gesture end clears any leftover remainder.
        assert_eq!(acc.feed(-0.12, false, true), 0);
        assert_eq!(acc.feed(-0.10, false, false), 0);

        // Large single delta can trigger multiple steps.
        assert_eq!(acc.feed(0.35, true, false), 2);
    }
}
