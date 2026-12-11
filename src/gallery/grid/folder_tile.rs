//! A folder tile (D7): a 2×2 mosaic with the caption "Kyoto · 63 · ▶ 8".
//! A long name takes a second line, growing the band over the mosaic, then
//! ends in "…" with a tooltip. Packages are one opaque tile (D34).

use gpui::{
    div, img, prelude::*, px, rgba, AnyElement, ClickEvent, Context, ExternalPaths, FontWeight,
    MouseButton, MouseDownEvent, ObjectFit, SharedString, Window,
};

use crate::gallery::browse::group;
use crate::media::FolderItem;
use crate::ui::{fit, icon, line_break, text_tooltip, text_width, Icon, Theme};

use super::super::drag::TileDrag;
use super::super::Gallery;
use super::tile::{focus_ring, hover_ring, play_pill};

const BAND_H: f32 = 36.0;
const LINE_H: f32 = 16.0;
const MOSAIC_GAP: f32 = 2.0;
const CAPTION_PAD: f32 = 9.0;
const NAME_SIZE: f32 = 12.5;

impl Gallery {
    pub(super) fn render_folder_tile(
        &self,
        index: usize,
        folder: &FolderItem,
        tile: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let focused = self.focused == Some(index);
        let checked = self.checked.contains(&index);
        let name = folder.name.clone();

        // Count and ▶ pill, right-aligned on the caption's last line.
        let count = (!folder.package).then(|| self.browse.counts.get(&folder.path));
        let count_text: Option<SharedString> = count.map(|c| match c {
            Some(c) => group(c.media).into(),
            None => "…".into(),
        });
        let videos = count.flatten().map(|c| c.videos).filter(|&v| v > 0);
        let count_w: f32 = count_text
            .as_ref()
            .map(|s| f32::from(text_width(window, s, 11., FontWeight::NORMAL)))
            .unwrap_or(0.);
        let pill_w = videos.map_or(0., |v| 26. + 6. * v.to_string().len() as f32);
        let meta_w = count_w + pill_w + 8.;

        // Name lines: one if it fits beside the count, else up to two.
        let text_room = tile - CAPTION_PAD * 2. - 14. - 6.;
        let (line1, line2, truncated) = match line_break(
            window,
            &name,
            NAME_SIZE,
            FontWeight::SEMIBOLD,
            px(text_room - meta_w),
        ) {
            None => (name.clone(), None, false),
            Some(_) => match line_break(
                window,
                &name,
                NAME_SIZE,
                FontWeight::SEMIBOLD,
                px(text_room),
            ) {
                None => (name.clone(), Some(SharedString::default()), false),
                Some(cut) => {
                    let rest: SharedString = name[cut..].to_string().into();
                    let (rest, truncated) = fit(
                        window,
                        &rest,
                        NAME_SIZE,
                        FontWeight::SEMIBOLD,
                        px(text_room - meta_w),
                    );
                    (name[..cut].to_string().into(), Some(rest), truncated)
                }
            },
        };
        let band_h = if line2.is_some() {
            BAND_H + LINE_H
        } else {
            BAND_H
        };

        let meta = |count: Option<SharedString>| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(6.))
                .text_size(px(11.))
                .font_weight(FontWeight::NORMAL)
                .text_color(rgba(t.tx3))
                .children(count)
                .children(videos.map(|v| play_pill(Some(v.to_string()), 10.)))
        };

        let caption = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(band_h))
            .flex()
            .flex_col()
            .justify_center()
            .px(px(CAPTION_PAD))
            .bg(rgba(t.panel))
            .border_t_1()
            .border_color(rgba(t.line))
            .text_size(px(NAME_SIZE))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(
                        if folder.package {
                            Icon::Package
                        } else {
                            Icon::Folder
                        },
                        14.,
                        rgba(t.sel),
                    ))
                    .child(div().flex_1().min_w_0().overflow_hidden().child(line1))
                    .when(line2.is_none(), |s| s.child(meta(count_text.clone()))),
            )
            .when_some(line2, |s, rest| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .pl(px(20.))
                        .child(div().flex_1().min_w_0().overflow_hidden().child(rest))
                        .child(meta(count_text.clone())),
                )
            });

        let mosaic_h = tile - BAND_H;
        let cell_w = (tile - 2. - MOSAIC_GAP) / 2.;
        let cell_h = (mosaic_h - MOSAIC_GAP) / 2.;
        let body = if folder.package {
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(mosaic_h))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Package, 40., rgba(t.tx3)))
                .into_any_element()
        } else {
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(mosaic_h))
                // Cells sit at fixed spots so a thicker selected or drop-target
                // border clips them instead of reflowing the 2x2 into one column.
                .children((0..4).map(|cell| {
                    let thumb = folder
                        .mosaic
                        .get(cell)
                        .and_then(|p| self.thumbs.get(p).cloned());
                    div()
                        .absolute()
                        .left(px((cell % 2) as f32 * (cell_w + MOSAIC_GAP)))
                        .top(px((cell / 2) as f32 * (cell_h + MOSAIC_GAP)))
                        .w(px(cell_w))
                        .h(px(cell_h))
                        .overflow_hidden()
                        .bg(rgba(if folder.mosaic.len() > cell {
                            t.ph
                        } else {
                            t.hover
                        }))
                        .children(
                            thumb.map(|thumb| img(thumb).size_full().object_fit(ObjectFit::Cover)),
                        )
                }))
                .into_any_element()
        };

        let dest = folder.path.clone();
        let dest_tiles = dest.clone();
        div()
            .id(("tile", index))
            .group("tile")
            .relative()
            .size(px(tile))
            .flex_none()
            .when(truncated, |s| s.tooltip(text_tooltip(name.clone())))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.click_tile(index, event, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_tile_menu(index, event.position, cx);
                }),
            )
            .child(
                div()
                    .size_full()
                    .relative()
                    .overflow_hidden()
                    .rounded(px(6.))
                    .bg(rgba(t.panel))
                    .border_1()
                    .border_color(rgba(t.line))
                    .when(checked, |s| s.border_color(rgba(t.sel)).border(px(3.)))
                    .when(!folder.package, |s| {
                        s.drag_over::<TileDrag>(|s, _, _, _| {
                            s.border(px(3.)).border_color(rgba(Theme::current().sel))
                        })
                        .drag_over::<ExternalPaths>(|s, _, _, _| {
                            s.border(px(3.)).border_color(rgba(Theme::current().sel))
                        })
                        .on_drop(cx.listener(move |this, drag: &TileDrag, window, cx| {
                            this.drop_tiles(dest_tiles.clone(), drag, window, cx);
                        }))
                        .on_drop(cx.listener(
                            move |this, paths: &ExternalPaths, window, cx| {
                                this.drop_external(Some(dest.clone()), paths, window, cx);
                            },
                        ))
                    })
                    .child(body)
                    .child(caption),
            )
            .when(!checked, |s| s.child(hover_ring()))
            .when(focused, |s| s.child(focus_ring()))
            .into_any_element()
    }
}
