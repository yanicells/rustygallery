use gpui::{div, prelude::*, px, rgba, AnyView, App, SharedString, Window};

use super::Theme;

/// A one-line tooltip in the chrome style.
pub struct TextTooltip(SharedString);

impl Render for TextTooltip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = Theme::current();
        div()
            .px(px(7.))
            .py(px(4.))
            .rounded(px(5.))
            .bg(rgba(t.panel))
            .border_1()
            .border_color(rgba(t.line2))
            .shadow_md()
            .text_size(px(11.5))
            .text_color(rgba(t.tx))
            .whitespace_nowrap()
            .child(self.0.clone())
    }
}

/// Builder for `div().tooltip(...)` showing `text`.
pub fn text_tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| TextTooltip(text.clone())).into()
}
