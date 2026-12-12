use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{
    canvas, div, img, point, prelude::*, px, relative, rgb, Bounds, Context, ImageSource,
    MouseButton, ObjectFit, Pixels, SharedString, Window,
};

use crate::media::{is_animated, Entry, MediaKind};
use crate::ui::{icon, seg, segmented, text_tooltip, Icon, Theme};

use super::exif::read_exif;
use super::viewer::ViewMode;
use super::{
    CopyPath, Gallery, MoveToTrash, RevealInFinder, RotateLeft, RotateRight, ToggleFullscreen,
    ToggleSlideshow, ToggleStar, ViewActual, ViewFill, ViewFit,
};

impl Gallery {
    fn visible_image_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                (self.entry_visible(e) && matches!(e, Entry::Media(_))).then_some(i)
            })
            .collect()
    }

    /// "5 of 32": the Stage subtitle and status-pill format (D10).
    pub(super) fn stage_position(&self, current: usize) -> String {
        let imgs = self.visible_image_indices();
        let Some(pos) = imgs.iter().position(|&i| i == current) else {
            return String::new();
        };
        format!("{} of {}", pos + 1, imgs.len())
    }

    /// The next visible media item in sequence order, without wrapping.
    pub(super) fn next_media_non_wrapping(&self, current: usize) -> Option<usize> {
        let imgs = self.visible_image_indices();
        let pos = imgs.iter().position(|&i| i == current)?;
        imgs.get(pos + 1).copied()
    }

    pub(super) fn filmstrip_indices(&self, current: usize) -> Vec<usize> {
        let imgs = self.visible_image_indices();
        let Some(pos) = imgs.iter().position(|&i| i == current) else {
            return Vec::new();
        };
        let start = pos.saturating_sub(4);
        let end = (start + 9).min(imgs.len());
        let start = end.saturating_sub(9);
        imgs[start..end].to_vec()
    }

    pub(super) fn render_lightbox(
        &self,
        index: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let Entry::Media(item) = &self.entries[index] else {
            return div().into_any_element();
        };
        if item.kind == MediaKind::Video {
            return self.render_video(index, item, window, cx);
        }
        let t = Theme::current();
        // Keep the grid thumbnail on screen until the original decodes. Only
        // substitute while pending, so a decode error still shows the fallback.
        let thumb = self.thumbs.get(&item.path).cloned();
        let source = match (self.viewer.source.clone(), thumb) {
            (None, Some(thumb)) => Some(ImageSource::from(thumb)),
            (Some(ImageSource::Resource(path)), Some(thumb)) => {
                Some(ImageSource::Custom(Arc::new(move |window, cx| {
                    window
                        .use_asset::<gpui::ImgResourceLoader>(&path, cx)
                        .or_else(|| thumb.clone().get_render_image(window, cx).map(Ok))
                })))
            }
            (source, _) => source,
        };
        let Some(source) = source else {
            return div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(t.lightbox))
                .child("Loading preview…")
                .into_any_element();
        };
        if self.viewer.peek {
            return self.render_peek(source, self.preview_gen, item.name.clone(), cx);
        }

        let zoom = self.viewer.zoom;
        let pan = self.viewer.pan;
        let slideshow = self.slideshow;
        let fullscreen = window.is_fullscreen();
        let mode = self.viewer.mode;
        let animated = is_animated(&item.path);
        let starred = self.is_favorite(&item.path);
        let mut meta = self.stage_position(index);
        if (zoom - 1.0).abs() > 0.01 {
            meta.push_str(&format!("  ·  {:.0}%", zoom * 100.0));
        }
        if slideshow {
            meta.push_str("  ·  slideshow");
        }
        let strip = self.filmstrip_indices(index);
        let exif = self.viewer.exif.then(|| read_exif(&item.path));
        let hint = if animated {
            "← → previous / next  ·  Space pause  ·  I info  ·  F full screen  ·  Esc back to grid"
        } else {
            "← → previous / next  ·  scroll to zoom  ·  I info  ·  F full screen  ·  Esc back to grid"
        };

        div()
            .id("lightbox")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(rgb(t.lightbox))
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(self.render_lightbox_header(
                &item.name, &meta, slideshow, fullscreen, mode, starred, cx,
            ))
            .child(
                div()
                    .id("lightbox-mid")
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_row()
                    .min_h_0()
                    .child(self.render_lightbox_body(
                        source,
                        self.preview_gen,
                        zoom,
                        pan,
                        mode,
                        animated,
                        animated && self.viewer.anim_paused,
                        strip.len() > 1,
                        cx,
                    ))
                    .when_some(exif, |s, info| s.child(render_exif_panel(&info))),
            )
            .child(self.render_filmstrip(index, &strip, cx))
            .child(
                div()
                    .px_4()
                    .py_2()
                    .text_xs()
                    .text_color(rgb(t.text_dim))
                    .child(hint),
            )
            .into_any_element()
    }

    /// Quick Look (Space on a tile): the photo alone, captioned with its name
    /// and the keys that leave or open it.
    fn render_peek(
        &self,
        source: ImageSource,
        generation: u64,
        name: SharedString,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let t = Theme::current();
        div()
            .id("peek")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(t.lightbox))
            .on_scroll_wheel(cx.listener(|this, event, _, cx| {
                this.on_viewer_scroll(event, point(px(0.), px(0.)), cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_viewer_down))
            .child(
                img(source)
                    .with_fallback(preview_unavailable)
                    .id(("peek-img", generation))
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(20.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .max_w(px(560.))
                            .px_3()
                            .py(px(6.))
                            .rounded(px(12.))
                            .bg(gpui::black().opacity(0.72))
                            .border_1()
                            .border_color(gpui::white().opacity(0.12))
                            .text_xs()
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(gpui::white())
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(gpui::white().opacity(0.7))
                                    .child("Return opens  ·  Space or Esc closes"),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Where Esc lands, for the Stage's back pill: the folder in view.
    pub(super) fn stage_back_label(&self) -> SharedString {
        self.folder
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Back".into())
            .into()
    }

    /// The photo Stage's top bar, laid out like the player's: the back pill
    /// (clear of the traffic lights) and the title on the left, the photo's
    /// controls on the right, each with its key in the tooltip.
    #[allow(clippy::too_many_arguments)]
    fn render_lightbox_header(
        &self,
        name: &SharedString,
        meta: &str,
        slideshow: bool,
        fullscreen: bool,
        mode: ViewMode,
        starred: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = Theme::current();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .pl(px(if fullscreen { 16. } else { 80. }))
            .pr_4()
            .py_2()
            .gap_x_3()
            .gap_y_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .id("lightbox-back")
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(2.))
                            .h(px(28.))
                            .pl(px(6.))
                            .pr(px(11.))
                            .rounded(px(8.))
                            .bg(rgb(t.btn))
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(t.btn_text))
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(t.btn_hover)))
                            .child(icon(Icon::ChevronLeft, 15., rgb(t.btn_text)))
                            .child(self.stage_back_label())
                            .tooltip(text_tooltip("Back to grid (Esc)"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_stage(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("lightbox-name")
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(t.text))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .tooltip(text_tooltip("Rename (R)"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.rename_focused(&super::RenameFocused, window, cx);
                            }))
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_sm()
                            .text_color(rgb(t.text_dim))
                            .whitespace_nowrap()
                            .child(meta.to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        segmented().child(
                            seg(
                                "star-btn",
                                if starred { "★ Starred" } else { "☆ Star" },
                                starred,
                                cx,
                                |this, _, window, cx| this.toggle_star(&ToggleStar, window, cx),
                            )
                            .tooltip(text_tooltip("Star (⌘⇧S)")),
                        ),
                    )
                    .child(
                        segmented()
                            .child(
                                seg(
                                    "fit-btn",
                                    "Fit",
                                    mode == ViewMode::Fit,
                                    cx,
                                    |this, _, window, cx| this.view_fit(&ViewFit, window, cx),
                                )
                                .tooltip(text_tooltip("Zoom to Fit (0)")),
                            )
                            .child(
                                seg(
                                    "fill-btn",
                                    "Fill",
                                    mode == ViewMode::Fill,
                                    cx,
                                    |this, _, window, cx| this.view_fill(&ViewFill, window, cx),
                                )
                                .tooltip(text_tooltip("Fill the window")),
                            )
                            .child(
                                seg(
                                    "actual-btn",
                                    "100%",
                                    mode == ViewMode::Actual,
                                    cx,
                                    |this, _, window, cx| this.view_actual(&ViewActual, window, cx),
                                )
                                .tooltip(text_tooltip("Actual Size")),
                            ),
                    )
                    .child(
                        segmented()
                            .child(
                                seg("rot-l-btn", "↺", false, cx, |this, _, window, cx| {
                                    this.rotate_left(&RotateLeft, window, cx)
                                })
                                .tooltip(text_tooltip("Rotate Left ([)")),
                            )
                            .child(
                                seg("rot-r-btn", "↻", false, cx, |this, _, window, cx| {
                                    this.rotate_right(&RotateRight, window, cx)
                                })
                                .tooltip(text_tooltip("Rotate Right (])")),
                            ),
                    )
                    .child(
                        segmented()
                            .child(
                                seg("reveal-btn", "Reveal", false, cx, |this, _, window, cx| {
                                    this.reveal_in_finder(&RevealInFinder, window, cx);
                                })
                                .tooltip(text_tooltip("Reveal in Finder (⌘R)")),
                            )
                            .child(
                                seg(
                                    "copy-path-btn",
                                    "Copy path",
                                    false,
                                    cx,
                                    |this, _, window, cx| {
                                        this.copy_path(&CopyPath, window, cx);
                                    },
                                )
                                .tooltip(text_tooltip("Copy Path (⌘⇧C)")),
                            )
                            .child(
                                seg("trash-btn", "Trash", false, cx, |this, _, window, cx| {
                                    this.move_to_trash(&MoveToTrash, window, cx);
                                })
                                .tooltip(text_tooltip("Move to Trash (⌘⌫)")),
                            ),
                    )
                    .child(
                        segmented()
                            .child(
                                seg(
                                    "slide-btn",
                                    if slideshow {
                                        "Stop slideshow"
                                    } else {
                                        "Slideshow"
                                    },
                                    slideshow,
                                    cx,
                                    |this, _, window, cx| {
                                        this.toggle_slideshow(&ToggleSlideshow, window, cx);
                                    },
                                )
                                .tooltip(text_tooltip("Slideshow (S)")),
                            )
                            .child(
                                seg(
                                    "full-btn",
                                    if fullscreen {
                                        "Exit full screen"
                                    } else {
                                        "Full screen"
                                    },
                                    fullscreen,
                                    cx,
                                    |this, _, window, cx| {
                                        this.toggle_fullscreen(&ToggleFullscreen, window, cx);
                                    },
                                )
                                .tooltip(text_tooltip("Full Screen (F)")),
                            ),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_lightbox_body(
        &self,
        source: ImageSource,
        generation: u64,
        zoom: f32,
        pan: gpui::Point<gpui::Pixels>,
        mode: ViewMode,
        animated: bool,
        paused: bool,
        can_step: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let painted_bounds = bounds.clone();
        let still = paused.then(|| self.viewer.still.clone()).flatten();
        let image = if let Some(frame) = still {
            match mode {
                ViewMode::Fit => img(frame)
                    .id(("full-pause", generation))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                ViewMode::Fill => img(frame)
                    .id(("full-pause-fill", generation))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                ViewMode::Actual => {
                    let (w, h) = self.viewer.px.unwrap_or((800, 600));
                    img(frame)
                        .id(("full-pause-actual", generation))
                        .w(px(w as f32 * zoom))
                        .h(px(h as f32 * zoom))
                        .into_any_element()
                }
            }
        } else {
            match mode {
                ViewMode::Fit => img(source)
                    .with_fallback(preview_unavailable)
                    .id(("full", generation))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                ViewMode::Fill => img(source)
                    .with_fallback(preview_unavailable)
                    .id(("full-fill", generation))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                ViewMode::Actual => {
                    let (w, h) = self.viewer.px.unwrap_or((800, 600));
                    img(source)
                        .with_fallback(preview_unavailable)
                        .id(("full-actual", generation))
                        .w(px(w as f32 * zoom))
                        .h(px(h as f32 * zoom))
                        .into_any_element()
                }
            }
        };
        // Fit/Fill images are absolute so their 100% size resolves against the
        // frame's final box. As block children, GPUI's intrinsic aspect ratio
        // won and Fit filled the width, cropping portrait and square images.
        let frame = match mode {
            ViewMode::Actual => div().absolute().left(pan.x).top(pan.y).child(image),
            _ => div()
                .absolute()
                .left(pan.x)
                .top(pan.y)
                .w(relative(zoom))
                .h(relative(zoom))
                .child(image),
        };
        div()
            .id("lightbox-body")
            .flex_1()
            .w_full()
            .relative()
            .overflow_hidden()
            .on_scroll_wheel(cx.listener(move |this, event, _, cx| {
                if let Some(area) = bounds.get() {
                    this.on_viewer_scroll(event, area.origin, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_viewer_down))
            .on_mouse_move(cx.listener(Self::on_viewer_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_viewer_up))
            .child(frame)
            .child(
                canvas(
                    move |area, _, _| painted_bounds.set(Some(area)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .when(can_step, |s| {
                s.child(step_arrow("step-prev", "‹", true, cx))
                    .child(step_arrow("step-next", "›", false, cx))
            })
            .when(animated, |s| {
                let t = Theme::current();
                s.child(
                    div()
                        .absolute()
                        .top_3()
                        .left_3()
                        .px_2()
                        .py_0p5()
                        .rounded_md()
                        .bg(rgb(t.btn_active))
                        .text_xs()
                        .text_color(rgb(t.accent_soft))
                        .child(if paused { "GIF paused" } else { "GIF" }),
                )
            })
    }

    pub(super) fn render_filmstrip(
        &self,
        current: usize,
        strip: &[usize],
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = Theme::current();
        div()
            .id("filmstrip")
            .h(px(72.))
            .px_3()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .children(strip.iter().copied().map(|i| {
                let active = i == current;
                let thumb = match &self.entries[i] {
                    Entry::Media(item) => {
                        if let Some(thumb) = self.thumbs.get(&item.path).cloned() {
                            img(thumb)
                                .id(("strip-thumb", i))
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element()
                        } else {
                            div().size_full().bg(rgb(t.tile_media)).into_any_element()
                        }
                    }
                    Entry::Folder(_) => div().into_any_element(),
                };
                div()
                    .id(("strip", i))
                    .w(px(56.))
                    .h(px(56.))
                    .rounded_sm()
                    .overflow_hidden()
                    .border_2()
                    .border_color(if active { rgb(t.accent) } else { rgb(t.border) })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.jump_to_image(i, cx);
                    }))
                    .child(thumb)
            }))
    }
}

/// Round previous/next control floating over the image edge.
fn step_arrow(
    id: &'static str,
    glyph: &'static str,
    prev: bool,
    cx: &Context<Gallery>,
) -> impl IntoElement {
    let t = Theme::current();
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .when(prev, |s| s.left_3())
        .when(!prev, |s| s.right_3())
        .flex()
        .items_center()
        .child(
            div()
                .id(id)
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(rgb(t.btn))
                .text_color(rgb(t.btn_text))
                .text_xl()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(t.btn_hover)).text_color(rgb(t.on_accent)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.step_image(if prev { -1 } else { 1 }, cx);
                }))
                .child(glyph),
        )
}

fn render_exif_panel(info: &super::exif::ExifInfo) -> impl IntoElement {
    let t = Theme::current();
    div()
        .id("exif")
        .w(px(240.))
        .h_full()
        .px_3()
        .py_3()
        .border_l_1()
        .border_color(rgb(t.border))
        .bg(rgb(t.surface))
        .overflow_y_scroll()
        .child(
            div()
                .text_xs()
                .text_color(rgb(t.text_faint))
                .mb_2()
                .child("INFO"),
        )
        .when(info.rows.len() <= 1, |s| {
            s.child(
                div()
                    .text_xs()
                    .text_color(rgb(t.text_dim))
                    .child("No camera metadata on this file."),
            )
        })
        .children(info.rows.iter().map(|(k, v)| {
            div()
                .mb_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_faint))
                        .child(k.clone()),
                )
                .child(div().text_sm().text_color(rgb(t.text)).child(v.clone()))
        }))
}

fn preview_unavailable() -> gpui::AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(Theme::current().text_muted))
        .child("Preview unavailable")
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn filmstrip_window_stays_near_nine() {
        let imgs: Vec<usize> = (0..20).collect();
        let pos: usize = 10;
        let start = pos.saturating_sub(4);
        let end = (start + 9).min(imgs.len());
        let start = end.saturating_sub(9);
        assert_eq!(imgs[start..end].len(), 9);
        assert!(imgs[start..end].contains(&10));
    }
}
