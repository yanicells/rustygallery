//! The library row with its ▾ switcher (D6), and the footer's settings popover.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui::{
    div, prelude::*, px, rgba, AnyElement, AppContext, Context, MouseButton, SharedString, Window,
};

use crate::gallery::browse::{cached_total, group, BrowseMenu, LitRow};
use crate::gallery::{Gallery, ToggleVideoPref};

use super::{places::place_state, PlaceState};
use crate::ui::{
    fit, icon, menu_header, menu_item, menu_panel, menu_separator, text_tooltip, text_width, Icon,
    Theme,
};

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// `~/Pictures/Trips` for paths under home.
fn short_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(rest) = path.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    }
    path.display().to_string()
}

impl Gallery {
    pub(crate) fn library_paths(&self) -> (&[PathBuf], &[PathBuf]) {
        (&self.prefs.saved, &self.prefs.recents)
    }

    pub(crate) fn open_recent(&mut self, path: &Path, cx: &mut Context<Self>) {
        // Probe off the main thread so File › Open Recent never acts on a stale
        // cache (before the first refresh or after an eject) or blocks on a
        // dead mount.
        self.sidebar.open_recent_gen += 1;
        let generation = self.sidebar.open_recent_gen;
        let target = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            let probe = target.clone();
            let state = cx
                .background_spawn(async move { place_state(&probe) })
                .await;
            this.update(cx, |this, cx| {
                this.sidebar.places.insert(target.clone(), state);
                if this.sidebar.open_recent_gen != generation {
                    cx.notify();
                    return;
                }
                match state {
                    PlaceState::Ready => this.switch_library(target, cx),
                    PlaceState::Missing => this.pick_folder(cx),
                    PlaceState::Offline => this.show_toast(
                        format!("{} is not connected", display_name(&target)),
                        None,
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    /// The ▾ switcher. Opening it reads each recent library's cached total
    /// in the background; the menu never walks or reads files itself (D6).
    fn toggle_library_menu(&mut self, cx: &mut Context<Self>) {
        self.toggle_browse_menu(BrowseMenu::Libraries, cx);
        if self.browse.menu != Some(BrowseMenu::Libraries) {
            return;
        }
        self.refresh_places(cx);
        let recents = self.prefs.recents.clone();
        cx.spawn(async move |this, cx| {
            let totals: HashMap<_, _> = cx
                .background_spawn(async move {
                    recents
                        .into_iter()
                        .filter_map(|p| cached_total(&p).map(|c| (p, c)))
                        .collect()
                })
                .await;
            this.update(cx, |this, cx| {
                this.sidebar.library_totals = totals;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_library_row(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let lit = self.lit_row() == LitRow::Root;
        let open = matches!(self.browse.menu, Some(BrowseMenu::Libraries));
        let name = display_name(&self.root);
        let count = self
            .browse
            .counts
            .get(&self.root)
            .map(|c| group(c.media))
            .unwrap_or_else(|| "…".into());
        let count_w: f32 =
            text_width(window, &count.clone().into(), 12., gpui::FontWeight::NORMAL).into();
        let room = self.sidebar.width - 16. - 9. - 15. - 7. - 7. - count_w - 6. - 22. - 3.;
        let (label, cut) = fit(
            window,
            &name.clone().into(),
            13.5,
            gpui::FontWeight::SEMIBOLD,
            px(room),
        );
        let root = self.root.clone();

        div()
            .id("library-row")
            .h(px(30.))
            .mb(px(2.))
            .flex()
            .items_center()
            .gap(px(7.))
            .pl(px(9.))
            .pr(px(3.))
            .rounded(px(6.))
            .whitespace_nowrap()
            .cursor_pointer()
            .text_size(px(13.5))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .when(lit, |s| s.bg(rgba(t.rowsel)))
            .when(!lit, |s| s.hover(|s| s.bg(rgba(t.hover))))
            .when(cut, |s| s.tooltip(text_tooltip(name.clone())))
            .child(icon(
                Icon::Folder,
                15.,
                if lit { rgba(t.sel) } else { rgba(t.tx2) },
            ))
            .child(div().flex_1().min_w_0().overflow_hidden().child(label))
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui::FontWeight::NORMAL)
                    .text_size(px(12.))
                    .text_color(rgba(t.tx3))
                    .child(count),
            )
            .child(
                div()
                    .id("library-switch")
                    .size(px(22.))
                    .ml(px(6.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .border_1()
                    .when(open, |s| {
                        s.bg(rgba(t.sel)).border_color(gpui::transparent_black())
                    })
                    .when(!open, |s| {
                        s.bg(rgba(t.hover))
                            .border_color(rgba(t.line))
                            .tooltip(text_tooltip("Switch Library"))
                    })
                    .child(icon(
                        Icon::ChevronDown,
                        11.,
                        if open {
                            gpui::white().into()
                        } else {
                            rgba(t.tx2)
                        },
                    ))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_library_menu(cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigate(root.clone(), None, cx);
            }))
            .into_any_element()
    }

    /// Recent libraries with their last counts, then Open Folder… and Clear Recents.
    pub(crate) fn render_library_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let mut menu = menu_panel().w(px(318.)).child(menu_header("Libraries"));
        for (i, path) in self.prefs.recents.iter().enumerate() {
            let current = *path == self.root;
            let state = self.place(path);
            let offline = state == PlaceState::Offline;
            let missing = state == PlaceState::Missing;
            let status: SharedString = if offline {
                "Not connected".into()
            } else if missing {
                "Missing · Locate…".into()
            } else {
                let total = if current {
                    self.browse.counts.get(path)
                } else {
                    self.sidebar.library_totals.get(path).copied()
                };
                total.map(|c| group(c.media)).unwrap_or_default().into()
            };
            let glyph = if offline {
                Icon::DriveSlash
            } else if missing {
                Icon::FolderQuestion
            } else {
                Icon::Folder
            };
            let dim = offline || missing;
            let target = path.clone();
            // Panel 318 minus padding, icon, gaps and the status column.
            let status_w: f32 = text_width(window, &status, 12., gpui::FontWeight::NORMAL).into();
            let room = px(318. - 12. - 20. - 16. - 20. - 8. - status_w);
            let name = fit(
                window,
                &display_name(path).into(),
                13.,
                gpui::FontWeight::SEMIBOLD,
                room,
            )
            .0;
            let where_ = fit(
                window,
                &short_path(path).into(),
                11.5,
                gpui::FontWeight::NORMAL,
                room,
            )
            .0;
            menu = menu.child(
                menu_item(("library", i))
                    .h(px(44.))
                    .gap(px(10.))
                    .group("library-item")
                    .when(current, |s| s.bg(rgba(t.rowsel)))
                    .when(offline, |s| {
                        s.cursor_default()
                            .hover(|s| s.bg(rgba(t.hover)).text_color(rgba(t.tx)))
                    })
                    .child(icon(
                        glyph,
                        16.,
                        if dim { rgba(t.tx3) } else { rgba(t.sel) },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .when(dim, |s| s.text_color(rgba(t.tx2)))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(t.tx3))
                                    .group_hover("library-item", |s| s.text_color(rgba(0xffffffd9)))
                                    .child(where_),
                            ),
                    )
                    .child(
                        div()
                            .pl(px(8.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(rgba(t.tx3))
                            .group_hover("library-item", |s| s.text_color(rgba(0xffffffd9)))
                            .child(status),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if offline {
                            return;
                        }
                        this.browse.menu = None;
                        this.open_recent(&target, cx);
                    })),
            );
        }
        let can_clear = self.prefs.recents.len() > 1;
        menu.child(menu_separator())
            .child(
                menu_item("library-open")
                    .child("Open Folder…")
                    .child(
                        div()
                            .ml_auto()
                            .px(px(5.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgba(t.line2))
                            .text_size(px(10.5))
                            .text_color(rgba(t.tx3))
                            .child("⌘O"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.browse.menu = None;
                        this.pick_folder(cx);
                    })),
            )
            .child(if can_clear {
                menu_item("library-clear")
                    .child("Clear Recents")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.browse.menu = None;
                        let root = this.root.clone();
                        this.prefs.recents.retain(|p| *p == root);
                        this.prefs.save();
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div()
                    .id("library-clear")
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .rounded(px(6.))
                    .whitespace_nowrap()
                    .cursor_default()
                    .opacity(0.4)
                    .text_color(rgba(t.tx))
                    .child("Clear Recents")
                    .into_any_element()
            })
            .into_any_element()
    }

    /// Footer ⚙: appearance and video playback, until Settings (D35) lands.
    pub(crate) fn render_settings_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::current();
        let check = |on: bool| {
            div()
                .w(px(13.))
                .flex_none()
                .when(on, |s| s.child(icon(Icon::Check, 13., rgba(t.tx))))
        };
        let theme = self.prefs.theme.clone();
        let appearance = |id: &'static str, label: &'static str, value: &'static str| {
            menu_item(id)
                .child(check(theme == value))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.browse.menu = None;
                    this.prefs.theme = value.to_string();
                    this.prefs.save();
                    cx.notify();
                }))
        };
        menu_panel()
            .w(px(230.))
            .child(menu_header("Appearance"))
            .child(appearance("theme-system", "Match System", "system"))
            .child(appearance("theme-light", "Light", "light"))
            .child(appearance("theme-dark", "Dark", "dark"))
            .child(menu_separator())
            .child(
                menu_item("video-inline")
                    .child(check(self.prefs.video_inline))
                    .child("Play Videos in rusty")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.browse.menu = None;
                        this.toggle_video_pref(&ToggleVideoPref, window, cx);
                    })),
            )
            .into_any_element()
    }
}
