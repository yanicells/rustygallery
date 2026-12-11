use gpui::{px, FontWeight, Pixels, ShapedLine, SharedString, TextRun, Window};

fn shape(window: &Window, text: &SharedString, size: f32, weight: FontWeight) -> ShapedLine {
    let mut font = window.text_style().font();
    font.weight = weight;
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.clone(), px(size), &[run], None)
}

/// Width of `text` on one line in the window's font at `size` and `weight`.
pub fn text_width(window: &Window, text: &SharedString, size: f32, weight: FontWeight) -> Pixels {
    shape(window, text, size, weight).width
}

/// `text` cut to fit `width` with a trailing "…", plus whether it was cut.
/// GPUI's own `text_ellipsis` keeps the unconstrained width it measured first,
/// so names in flexible rows clip instead of truncating; this measures directly.
pub fn fit(
    window: &Window,
    text: &SharedString,
    size: f32,
    weight: FontWeight,
    width: Pixels,
) -> (SharedString, bool) {
    let line = shape(window, text, size, weight);
    if line.width <= width {
        return (text.clone(), false);
    }
    let ellipsis = shape(window, &"…".into(), size, weight).width;
    let room = (width - ellipsis).max(px(0.));
    let mut cut = line.closest_index_for_x(room).min(text.len());
    while cut > 0 && (!text.is_char_boundary(cut) || line.x_for_index(cut) > room) {
        cut -= 1;
    }
    (format!("{}…", text[..cut].trim_end()).into(), true)
}
