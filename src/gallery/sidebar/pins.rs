//! Pinned (D6, D15): folders you sort into. A pin inside the library lights
//! its tree row; one outside it is a visit. Drag a pin to reorder.

use std::path::{Path, PathBuf};

use gpui::{
    div, point, prelude::*, px, rgba, AnyElement, App, ClipboardItem, Context, ExternalPaths,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window,
};

use crate::gallery::browse::{BrowseMenu, LitRow};
use crate::gallery::{DropHint, Gallery};
use crate::media::Entry;
use crate::ui::{fit, icon, menu_item, menu_panel, menu_separator, text_tooltip, Icon, Theme};

use super::places::PlaceState;
use super::{digit_badge, row_base, section_header};

/// Pins past the ninth have no digit.
const DIGITS: usize = 9;

fn pin_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A pin being dragged to a new place in the list.
#[derive(Clone)]
pub(crate) struct PinDrag {
    index: usize,
    name: SharedString,
}

impl Render for PinDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::current();
        div()
            .h(px(27.))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(9.))
            .rounded(px(6.))
            .bg(rgba(t.sheet))
            .border_1()
            .border_color(rgba(t.line2))
            .shadow_lg()
            .text_size(px(13.))
            .text_color(rgba(t.tx))
            .child(icon(Icon::Folder, 15., rgba(t.tx2)))
            .child(self.name.clone())
    }
}

impl Gallery {
    /// The digit (1–9) a folder is pinned to, if any.
    pub(crate) fn pin_digit(&self, path: &Path) -> Option<usize> {
        self.prefs
            .saved
            .iter()
            .take(DIGITS)
            .position(|p| p == path)
            .map(|i| i + 1)
    }

    /// A pin that is the library, holds it, or is the folder in view is inert:
    /// its digit would move nothing (D15 b).
    pub(crate) fn pin_inert(&self, path: &Path) -> bool {
        self.root.starts_with(path) || self.folder == path
    }

    /// What `+` pins: the focused folder tile, else the folder in view.
    fn pin_target(&self) -> PathBuf {
        match self.focused.and_then(|i| self.entries.get(i)) {
            Some(Entry::Folder(f)) if !f.package => f.path.clone(),
            _ => self.folder.clone(),
        }
    }

    fn pin_current(&mut self, cx: &mut Context<Self>) {
        let target = self.pin_target();
        self.pin_folders([target], cx);
    }

    /// Pin each folder not pinned yet, in order, after the existing pins.
    fn pin_folders(&mut self, folders: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) {
        let mut added = false;
        for folder in folders {
            if !self.prefs.is_saved(&folder) {
                self.prefs.saved.push(folder);
                added = true;
            }
        }
        if added {
            self.prefs.save();
            self.refresh_places(cx);
        }
        cx.notify();
    }

    /// Folders dropped on the sidebar become pins; dropped files are ignored.
    pub(crate) fn pin_dropped(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        self.drop_hint = None;
        let dirs: Vec<PathBuf> = paths
            .paths()
            .iter()
            .filter(|p| p.is_dir())
            .cloned()
            .collect();
        self.pin_folders(dirs, cx);
    }

    /// The drop hint while something is held over the sidebar.
    pub(crate) fn hint_pin(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let pinnable = !self.first_launch() && paths.paths().iter().any(|p| p.is_dir());
        if !pinnable {
            return self.hint_external(paths, cx);
        }
        if self.drop_hint != Some(DropHint::Pin) {
            self.drop_hint = Some(DropHint::Pin);
            cx.notify();
        }
    }

    fn move_pin(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let saved = &mut self.prefs.saved;
        if from == to || from >= saved.len() || to >= saved.len() {
            return;
        }
        let pin = saved.remove(from);
        saved.insert(to, pin);
        self.prefs.save();
        cx.notify();
    }

    pub(super) fn render_pins(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let lit = self.lit_row();
        let pins = self.prefs.saved.clone();
        let target = self.pin_target();
        let target_name = pin_name(&target);
        let add_tip = if self.prefs.is_saved(&target) {
            format!("“{target_name}” is pinned")
        } else {
            format!("Pin “{target_name}”")
        };
        let header = section_header("Pinned").child(
            div()
                .id("pin-add")
                .size(px(20.))
                .mr(px(-5.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(t.hover)))
                .tooltip(text_tooltip(add_tip))
                .child(icon(Icon::Plus, 12., rgba(t.tx3)))
                .on_click(cx.listener(|this, _, _, cx| this.pin_current(cx))),
        );
        let mut list = div().flex().flex_col().child(header);
        if pins.is_empty() {
            list = list.child(
                div()
                    .px(px(9.))
                    .text_size(px(12.))
                    .line_height(px(17.4))
                    .text_color(rgba(t.tx3))
                    .child("Drop a folder here, or click + to pin one."),
            );
        }
        for (i, path) in pins.into_iter().enumerate() {
            let is_lit = lit == LitRow::Pin(i);
            list = list.child(self.render_pin_row(i, path, is_lit, window, cx));
        }
        list.into_any_element()
    }

    fn render_pin_row(
        &self,
        i: usize,
        path: PathBuf,
        lit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let name = pin_name(&path);
        let state = self.place(&path);
        let ready = state == PlaceState::Ready;
        let digit = (i < DIGITS).then_some(i + 1);
        let inert = !ready || self.pin_inert(&path);
        let glyph = match state {
            PlaceState::Ready => Icon::Folder,
            PlaceState::Offline => Icon::DriveSlash,
            PlaceState::Missing => Icon::FolderQuestion,
        };
        let room =
            self.sidebar.width - 16. - 9. - 15. - 6. - 9. - if digit.is_some() { 25. } else { 0. };
        let (label, cut) = fit(
            window,
            &name.clone().into(),
            13.,
            gpui::FontWeight::NORMAL,
            px(room),
        );
        let tip: Option<SharedString> = match state {
            PlaceState::Offline => Some("Not connected".into()),
            PlaceState::Missing => Some(format!("{name} was moved or deleted").into()),
            PlaceState::Ready => cut.then(|| name.clone().into()),
        };
        let drag = PinDrag {
            index: i,
            name: name.clone().into(),
        };
        let open = path.clone();
        row_base(("pin", i), lit)
            .pl(px(9.))
            .when(!ready, |s| s.text_color(rgba(t.tx3)))
            .when_some(tip, |s, tip| s.tooltip(text_tooltip(tip)))
            .child(
                div()
                    .flex_none()
                    .when(!ready, |s| s.opacity(0.6))
                    .child(icon(
                        glyph,
                        15.,
                        if lit {
                            rgba(t.sel)
                        } else if ready {
                            rgba(t.tx2)
                        } else {
                            rgba(t.tx3)
                        },
                    )),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().child(label))
            .children(digit.map(|n| {
                div()
                    .when(!ready, |s| s.opacity(0.7))
                    .child(digit_badge(n, inert, lit))
            }))
            .on_drag(
                drag,
                |drag: &PinDrag, _: Point<Pixels>, _: &mut Window, cx: &mut App| {
                    cx.new(|_| drag.clone())
                },
            )
            .drag_over::<PinDrag>(|s, _, _, _| {
                let t = Theme::current();
                s.bg(rgba(t.selbg))
            })
            .on_drop(cx.listener(move |this, drag: &PinDrag, _, cx| {
                this.move_pin(drag.index, i, cx);
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open_pin(open.clone(), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.toggle_browse_menu(
                        BrowseMenu::Pin {
                            index: i,
                            at: point(e.position.x, e.position.y),
                        },
                        cx,
                    );
                }),
            )
            .into_any_element()
    }

    /// Right-click on a pin: Show, Reveal in Finder, Open as Library, Copy Path, Unpin.
    pub(crate) fn render_pin_menu(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(path) = self.prefs.saved.get(index).cloned() else {
            return div().into_any_element();
        };
        let ready = self.place(&path) == PlaceState::Ready;
        let name = pin_name(&path);
        let item = |id: &'static str, label: String, enabled: bool| {
            let t = Theme::current();
            if enabled {
                menu_item(id).px(px(12.)).child(label)
            } else {
                div()
                    .id(id)
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .whitespace_nowrap()
                    .cursor_default()
                    .opacity(0.4)
                    .text_color(rgba(t.tx))
                    .child(label)
            }
        };
        let (show, reveal, library, copy, unpin) =
            (path.clone(), path.clone(), path.clone(), path.clone(), path);
        menu_panel()
            .min_w(px(200.))
            // A dimmed item does nothing: it has no click handler.
            .child(item("pin-show", "Show".into(), ready).when(ready, |s| {
                s.on_click(cx.listener(move |this, _, _, cx| {
                    this.browse.menu = None;
                    this.open_pin(show.clone(), cx);
                }))
            }))
            .child(
                item("pin-reveal", "Reveal in Finder".into(), ready).when(ready, |s| {
                    s.on_click(cx.listener(move |this, _, _, cx| {
                        this.browse.menu = None;
                        cx.reveal_path(&reveal);
                        cx.notify();
                    }))
                }),
            )
            .child(
                item("pin-library", "Open as Library".into(), ready).when(ready, |s| {
                    s.on_click(cx.listener(move |this, _, _, cx| {
                        this.browse.menu = None;
                        if this.place(&library) == PlaceState::Ready {
                            this.switch_library(library.clone(), cx);
                        }
                    }))
                }),
            )
            .child(
                item("pin-copy", "Copy Path".into(), true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.browse.menu = None;
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            copy.display().to_string(),
                        ));
                        cx.notify();
                    },
                )),
            )
            .child(menu_separator())
            .child(
                item("pin-unpin", format!("Unpin “{name}”"), true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.browse.menu = None;
                        this.unpin(&unpin, cx);
                    },
                )),
            )
            .into_any_element()
    }
}
