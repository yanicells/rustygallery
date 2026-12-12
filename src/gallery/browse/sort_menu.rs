//! Browse's sort picker, sharing selection and persistence with the View menu.

use gpui::{div, prelude::*, px, rgba, AnyElement, Context, KeyDownEvent, MouseButton, Window};

use super::BrowseMenu;
use crate::gallery::{Gallery, SortKey};
use crate::ui::{
    icon, menu_header, menu_item, menu_panel, menu_separator, text_tooltip, text_width, Icon, Theme,
};

const KEYS: [SortKey; 4] = [
    SortKey::Name,
    SortKey::Modified,
    SortKey::Size,
    SortKey::Type,
];
const DIRECTIONS: [&str; 2] = ["Ascending", "Descending"];

impl SortKey {
    fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Modified => "Date modified",
            Self::Size => "Size",
            Self::Type => "Type",
        }
    }
}

impl Gallery {
    pub(super) fn sort_button(&self, window: &Window, cx: &Context<Self>) -> (AnyElement, f32) {
        let t = Theme::current();
        let arrow = if self.sort_desc { "↓" } else { "↑" };
        let label = format!("{} {arrow}", self.sort.label()).into();
        let weight = gpui::FontWeight::MEDIUM;
        // Two 9 pt insets, a 5 pt gap and the chevron.
        let width = f32::from(text_width(window, &label, 12., weight)).ceil() + 33.;
        let button = div()
            .id("sort")
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(width))
            .h(px(28.))
            .gap(px(5.))
            .rounded(px(7.))
            .text_size(px(12.))
            .font_weight(weight)
            .whitespace_nowrap()
            .bg(rgba(t.hover))
            .hover(|s| s.bg(rgba(t.raise)))
            .cursor_pointer()
            .child(label)
            .child(icon(Icon::ChevronDown, 10., rgba(t.tx2)))
            .tooltip(text_tooltip(format!(
                "Sort by {} · {}",
                self.sort.label(),
                DIRECTIONS[self.sort_desc as usize]
            )))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle_browse_menu(BrowseMenu::Sort { active: None }, cx)
            }))
            .into_any_element();
        (button, width)
    }

    fn choose_sort(&mut self, index: usize, cx: &mut Context<Self>) {
        self.browse.menu = None;
        if let Some(&key) = KEYS.get(index) {
            self.set_sort(key, self.sort_desc, cx);
        } else {
            self.set_sort(self.sort, index == KEYS.len() + 1, cx);
        }
    }

    pub(crate) fn sort_key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(BrowseMenu::Sort { active }) = &mut self.browse.menu else {
            return;
        };
        let count = KEYS.len() + DIRECTIONS.len();
        match event.keystroke.key.as_str() {
            "escape" => self.close_browse_menu(cx),
            "enter" | "space" => {
                if let Some(i) = *active {
                    self.choose_sort(i, cx);
                }
            }
            "up" | "left" => *active = Some((active.unwrap_or(0) + count - 1) % count),
            "down" | "right" | "tab" => *active = Some(active.map_or(0, |i| (i + 1) % count)),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn render_sort_menu(&self, active: Option<usize>, cx: &Context<Self>) -> AnyElement {
        let t = Theme::current();
        let row = |i: usize, label: &'static str, checked: bool| {
            menu_item(("sort-option", i))
                .when(active == Some(i), |s| s.bg(rgba(t.rowsel)))
                .child(
                    div()
                        .w(px(13.))
                        .when(checked, |s| s.child(icon(Icon::Check, 13., rgba(t.tx)))),
                )
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_sort(i, cx)))
        };
        menu_panel()
            .w(px(182.))
            .child(menu_header("Sort by"))
            .children(
                KEYS.into_iter()
                    .enumerate()
                    .map(|(i, key)| row(i, key.label(), self.sort == key)),
            )
            .child(menu_separator())
            .children(
                DIRECTIONS
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| row(KEYS.len() + i, label, self.sort_desc as usize == i)),
            )
            .into_any_element()
    }
}
