//! The Browse grid: folder and media tiles in one `uniform_list`, with
//! thumbnail demand from the viewport and a drawn scroll thumb.

use std::{ops::Range, path::PathBuf, sync::Arc};

use gpui::{
    div, prelude::*, px, rgba, uniform_list, AnyElement, App, Bounds, Context, Pixels, Point,
    ScrollStrategy, UniformListDecoration, WeakEntity, Window,
};

use crate::ui::Theme;

use super::{Gallery, GAP, PAD, PAD_TOP};

mod folder_tile;
mod tile;

const THUMB_MARGIN_ROWS: usize = 2;

// A decoration receives the actual viewport range, unlike the row renderer,
// which GPUI also calls for measuring the first row before layout.
struct GridDemand {
    gallery: WeakEntity<Gallery>,
    indices: Arc<[usize]>,
    columns: usize,
    generation: u64,
}

impl UniformListDecoration for GridDemand {
    fn compute(
        &self,
        rows: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        _: Pixels,
        _: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let positions = demand_positions(rows, self.columns, self.indices.len());
        self.gallery
            .update(cx, |this, cx| {
                if this.load_gen == self.generation && !this.loading {
                    this.queue_thumbs(
                        positions
                            .into_iter()
                            .flat_map(|range| self.indices[range].iter().copied()),
                        window,
                        cx,
                    );
                }
            })
            .ok();
        div().into_any_element()
    }
}

fn demand_positions(rows: Range<usize>, columns: usize, count: usize) -> [Range<usize>; 3] {
    let start = rows.start.saturating_mul(columns).min(count);
    let end = rows.end.saturating_mul(columns).min(count);
    let before = rows.start.saturating_sub(THUMB_MARGIN_ROWS) * columns;
    let after = rows
        .end
        .saturating_add(THUMB_MARGIN_ROWS)
        .saturating_mul(columns)
        .min(count);
    [start..end, before.min(start)..start, end..after]
}

/// Size and offset of the scroll thumb for a viewport over taller content.
fn thumb_geometry(viewport: f32, offset: f32, max_offset: f32) -> Option<(f32, f32)> {
    if max_offset <= 0.5 || viewport <= 0.0 {
        return None;
    }
    let height = (viewport * viewport / (viewport + max_offset)).max(28.0);
    let top = (viewport - height) * (offset / max_offset).clamp(0.0, 1.0);
    Some((top, height))
}

/// New row index for the first item of the top visible row after a column change.
fn top_anchor_row(
    scroll_y: f32,
    prev_row_height: f32,
    prev_columns: usize,
    new_columns: usize,
    item_count: usize,
) -> Option<usize> {
    if prev_columns == 0 || new_columns == 0 || prev_row_height <= 0.0 || item_count == 0 {
        return None;
    }
    let top_row = ((scroll_y - PAD_TOP).max(0.0) / prev_row_height).floor() as usize;
    let first_item = (top_row.saturating_mul(prev_columns)).min(item_count - 1);
    Some(first_item / new_columns)
}

impl Gallery {
    pub(super) fn render_grid(
        &mut self,
        indices: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (columns, tile) = self.layout(window);
        let row_height = tile + GAP;
        if self.take_pending_scroll() {
            self.grid_focus = self.focused;
            self.grid_columns = columns;
            self.grid_row_height = row_height;
        }
        let columns_changed = self.grid_columns != columns;
        if self.grid_focus != self.focused || columns_changed {
            if let Some(position) = self
                .focused
                .and_then(|index| indices.iter().position(|&i| i == index))
            {
                self.grid_scroll
                    .scroll_to_item(position / columns, ScrollStrategy::Top);
            } else if columns_changed {
                let scroll_y: f32 = (-self.grid_scroll.0.borrow().base_handle.offset().y).into();
                if let Some(row) = top_anchor_row(
                    scroll_y,
                    self.grid_row_height,
                    self.grid_columns,
                    columns,
                    indices.len(),
                ) {
                    self.grid_scroll
                        .scroll_to_item_strict(row, ScrollStrategy::Top);
                }
            }
            self.grid_focus = self.focused;
            self.grid_columns = columns;
        }
        self.grid_row_height = row_height;
        let row_count = indices.len().div_ceil(columns);
        let indices: Arc<[usize]> = indices.into();
        let rows = indices.clone();
        let selected_drag = self.selected_drag_paths();
        let generation = self.load_gen;
        let list = uniform_list(
            "grid-rows",
            row_count,
            cx.processor(move |this, range: Range<usize>, window, cx| {
                range
                    .map(|row| {
                        let start = row * columns;
                        let end = (start + columns).min(rows.len());
                        div()
                            .id(("grid-row", row))
                            .h(px(row_height))
                            .w_full()
                            .flex()
                            .flex_row()
                            .gap(px(GAP))
                            .pb(px(GAP))
                            .children(rows[start..end].iter().map(|&index| {
                                this.render_tile(index, tile, &selected_drag, window, cx)
                            }))
                    })
                    .collect()
            }),
        )
        .size_full()
        .px(px(PAD))
        .pt(px(PAD_TOP))
        .pb(px(PAD))
        .track_scroll(self.grid_scroll.clone())
        .with_decoration(GridDemand {
            gallery: cx.entity().downgrade(),
            indices,
            columns,
            generation,
        });

        div()
            .size_full()
            .relative()
            .child(list)
            .children(self.render_scroll_thumb())
            .into_any_element()
    }

    /// A 6 pt thumb at the right edge whenever the grid overflows.
    fn render_scroll_thumb(&self) -> Option<impl IntoElement> {
        let handle = self.grid_scroll.0.borrow().base_handle.clone();
        let viewport: f32 = handle.bounds().size.height.into();
        let offset: f32 = (-handle.offset().y).into();
        let max: f32 = handle.max_offset().height.into();
        let (top, height) = thumb_geometry(viewport, offset, max)?;
        Some(
            div()
                .absolute()
                .right(px(3.))
                .top(px(top))
                .w(px(6.))
                .h(px(height))
                .rounded(px(3.))
                .bg(rgba(Theme::current().line2)),
        )
    }

    fn render_tile(
        &self,
        index: usize,
        tile: f32,
        selected_drag: &Arc<[PathBuf]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.entries.get(index) {
            Some(super::Entry::Folder(folder)) => {
                self.render_folder_tile(index, folder, tile, window, cx)
            }
            Some(super::Entry::Media(item)) => {
                self.render_media_tile(index, item, tile, selected_drag, window, cx)
            }
            None => div().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{demand_positions, thumb_geometry, top_anchor_row};

    #[test]
    fn viewport_demand_preserves_filtered_entry_indices_and_prioritizes_visible_rows() {
        let indices = [1, 3, 5, 8, 9, 12, 14, 17, 18, 20, 22];
        let requested: Vec<_> = demand_positions(2..3, 3, indices.len())
            .into_iter()
            .flat_map(|range| indices[range].iter().copied())
            .collect();
        assert_eq!(requested, [14, 17, 18, 1, 3, 5, 8, 9, 12, 20, 22]);
    }

    #[test]
    fn viewport_margin_stops_at_listing_edges() {
        assert_eq!(demand_positions(0..1, 4, 5), [0..4, 0..0, 4..5]);
        assert_eq!(demand_positions(1..2, 4, 5), [4..5, 0..4, 5..5]);
    }

    #[test]
    fn scroll_thumb_tracks_the_offset_and_hides_without_overflow() {
        assert_eq!(thumb_geometry(800.0, 0.0, 0.0), None);
        assert_eq!(thumb_geometry(800.0, 0.0, 800.0), Some((0.0, 400.0)));
        assert_eq!(thumb_geometry(800.0, 800.0, 800.0), Some((400.0, 400.0)));
    }

    #[test]
    fn top_anchor_row_tracks_first_item_across_column_changes() {
        // Row 4 at 5 columns starts at item 20; at 4 columns item 20 is on row 5.
        assert_eq!(
            top_anchor_row(14.0 + 4.0 * 166.0, 166.0, 5, 4, 100),
            Some(5)
        );
        // At 6 columns item 20 is on row 3.
        assert_eq!(
            top_anchor_row(14.0 + 4.0 * 166.0, 166.0, 5, 6, 100),
            Some(3)
        );
        // Initial layout has no previous column count.
        assert_eq!(top_anchor_row(0.0, 0.0, 0, 5, 100), None);
    }
}
