use gpui::{div, prelude::*, px, rgba, Div, ElementId, SharedString, Stateful};

use super::Theme;

/// The card every GPUI-drawn menu and popover sits in.
pub fn menu_panel() -> Div {
    let t = Theme::current();
    div()
        .flex()
        .flex_col()
        .p(px(5.))
        .rounded(px(10.))
        .bg(rgba(t.sheet))
        .border_1()
        .border_color(rgba(t.line2))
        .shadow_lg()
        .text_size(px(13.))
        .text_color(rgba(t.tx))
}

/// Title-case section header: 11 pt semibold, secondary colour (§3).
pub fn menu_header(label: impl Into<SharedString>) -> Div {
    div()
        .px(px(10.))
        .pt(px(6.))
        .pb(px(6.))
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgba(Theme::current().tx3))
        .child(label.into())
}

/// A 30 pt menu row that turns accent on hover; callers add content and a click.
pub fn menu_item(id: impl Into<ElementId>) -> Stateful<Div> {
    let t = Theme::current();
    div()
        .id(id)
        .h(px(30.))
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(10.))
        .rounded(px(6.))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(rgba(t.sel)).text_color(gpui::white()))
}

pub fn menu_separator() -> Div {
    div()
        .my(px(4.))
        .mx(px(8.))
        .h(px(1.))
        .bg(rgba(Theme::current().line2))
}

/// A floating pill: near-black, hairline border, 12 pt radius (§3 Stage).
pub fn pill() -> Div {
    div()
        .flex()
        .items_center()
        .rounded(px(12.))
        .bg(rgba(super::theme::PILL))
        .border_1()
        .border_color(rgba(super::theme::PILL_LINE))
        .shadow_lg()
        .text_color(rgba(0xf2f2f4ff))
}
