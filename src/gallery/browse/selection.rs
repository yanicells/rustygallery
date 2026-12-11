//! Selection and grid focus (D31): click selects, double-click or Return
//! opens, `⌘`/`⇧`-click and `⇧`-arrows extend, `⌘A`, and Esc collapses then
//! clears. The selection is `checked`; with none, the focused tile is the target.

use gpui::{ClickEvent, Context, Window};

use crate::gallery::{
    range_select, ExtendDown, ExtendLeft, ExtendRight, ExtendUp, Gallery, GoEnd, GoHome, PageDown,
    PageUp, SelectAll,
};
use crate::ui::TITLEBAR_H;

impl Gallery {
    pub(crate) fn click_tile(&mut self, index: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        self.browse.menu = None;
        let mods = event.modifiers();
        if mods.secondary() {
            self.toggle_checked(index, cx);
        } else if mods.shift {
            self.range_check(index, cx);
        } else if event.click_count() >= 2 {
            self.open_entry(index, cx);
        } else {
            self.checked.clear();
            self.focused = Some(index);
            self.anchor = Some(index);
            cx.notify();
        }
    }

    fn toggle_checked(&mut self, index: usize, cx: &mut Context<Self>) {
        // A first ⌘-click keeps the focused tile in the selection, as Finder does.
        if self.checked.is_empty() {
            if let Some(f) = self.focused.filter(|&f| f != index) {
                self.checked.insert(f);
            }
        }
        if !self.checked.remove(&index) {
            self.checked.insert(index);
        }
        self.focused = Some(index);
        self.anchor = Some(index);
        cx.notify();
    }

    fn range_check(&mut self, index: usize, cx: &mut Context<Self>) {
        let vis = self.visible_indices();
        if vis.is_empty() {
            return;
        }
        let start = self.anchor.or(self.focused).unwrap_or(index);
        self.checked = range_select(&vis, start, index).into_iter().collect();
        self.focused = Some(index);
        cx.notify();
    }

    /// Esc in Browse: a multi-selection collapses to the focused tile, then a
    /// single selection clears. Returns whether Esc was used.
    pub(crate) fn collapse_selection(&mut self, cx: &mut Context<Self>) -> bool {
        match self.checked.len() {
            0 => false,
            1 => {
                self.checked.clear();
                cx.notify();
                true
            }
            _ => {
                self.checked.clear();
                if let Some(f) = self.focused {
                    self.checked.insert(f);
                }
                cx.notify();
                true
            }
        }
    }

    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.checked.clear();
        cx.notify();
    }

    pub(crate) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            return;
        }
        self.checked = self.visible_indices().into_iter().collect();
        cx.notify();
    }

    /// Move focus by `delta` visible positions without wrapping and extend the
    /// selection from the anchor.
    fn extend_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            return;
        }
        let vis = self.visible_indices();
        let Some(&first) = vis.first() else {
            return;
        };
        let focused = self.focused.unwrap_or(first);
        let anchor = self.anchor.unwrap_or(focused);
        let cur = vis.iter().position(|&i| i == focused).unwrap_or(0) as isize;
        let next = vis[(cur + delta).clamp(0, vis.len() as isize - 1) as usize];
        self.checked = range_select(&vis, anchor, next).into_iter().collect();
        self.anchor = Some(anchor);
        self.focused = Some(next);
        cx.notify();
    }

    pub(crate) fn extend_left(&mut self, _: &ExtendLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.extend_by(-1, cx);
    }

    pub(crate) fn extend_right(&mut self, _: &ExtendRight, _: &mut Window, cx: &mut Context<Self>) {
        self.extend_by(1, cx);
    }

    pub(crate) fn extend_up(&mut self, _: &ExtendUp, window: &mut Window, cx: &mut Context<Self>) {
        let cols = self.columns(window) as isize;
        self.extend_by(-cols, cx);
    }

    pub(crate) fn extend_down(
        &mut self,
        _: &ExtendDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cols = self.columns(window) as isize;
        self.extend_by(cols, cx);
    }

    /// Focus an absolute visible position, collapsing the selection.
    fn focus_position(&mut self, position: isize, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            return;
        }
        let vis = self.visible_indices();
        if vis.is_empty() {
            return;
        }
        let index = vis[position.clamp(0, vis.len() as isize - 1) as usize];
        self.checked.clear();
        self.focused = Some(index);
        self.anchor = Some(index);
        cx.notify();
    }

    fn focused_position(&self) -> isize {
        let vis = self.visible_indices();
        self.focused
            .and_then(|f| vis.iter().position(|&i| i == f))
            .unwrap_or(0) as isize
    }

    fn page_items(&self, window: &Window) -> isize {
        let (cols, tile) = self.layout(window);
        let height: f32 = window.viewport_size().height.into();
        let rows = ((height - TITLEBAR_H) / (tile + crate::gallery::GAP))
            .floor()
            .max(1.0);
        rows as isize * cols as isize
    }

    pub(crate) fn go_home(&mut self, _: &GoHome, _: &mut Window, cx: &mut Context<Self>) {
        self.focus_position(0, cx);
    }

    pub(crate) fn go_end(&mut self, _: &GoEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.focus_position(isize::MAX, cx);
    }

    pub(crate) fn page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.focused_position() - self.page_items(window);
        self.focus_position(target, cx);
    }

    pub(crate) fn page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.focused_position() + self.page_items(window);
        self.focus_position(target, cx);
    }
}
