use gpui::{
    anchored, deferred, div, point, prelude::*, px, rgb, rgba, AnyElement, Context, Corner,
    ExternalPaths, MouseButton, Window,
};

use crate::ui::{btn, Theme};

use super::browse::BrowseMenu;
use super::{DropHint, Gallery};

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Theme::set_current(Theme::resolve(&self.prefs.theme, window.appearance()));
        if self.first_launch() {
            window.set_window_title("rusty gallery");
        } else {
            window.set_window_title(&format!("rusty gallery — {}", self.folder.display()));
        }
        self.settle_sidebar(window);

        let selected = self.selected;
        let visible = self.visible_indices();
        if self.loading || visible.is_empty() {
            self.queue_thumbs(std::iter::empty(), window, cx);
        }
        let search_open = self.search_open;
        let sidebar_shown = self.sidebar_shown(window);
        let t = Theme::current();
        let video_stage = self.video_stage_up();

        let sorting = matches!(self.browse.menu, Some(BrowseMenu::Sort { .. }));
        let key_context = if sorting {
            "SortMenu"
        } else if self.shortcuts_open {
            "Gallery"
        } else if self.selected_video_path().is_some() && !self.player_shortcuts_blocked() {
            "Gallery Video"
        } else if selected.is_none() {
            "Gallery Browse"
        } else {
            "Gallery Stage"
        };

        let root = div()
            .id("gallery")
            .key_context(key_context)
            .when(sorting, |s| s.on_key_down(cx.listener(Self::sort_key_down)))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::close_viewer))
            .on_action(cx.listener(Self::next_item))
            .on_action(cx.listener(Self::prev_item))
            .on_action(cx.listener(Self::open_focused))
            .on_action(cx.listener(Self::on_move_left))
            .on_action(cx.listener(Self::on_move_right))
            .on_action(cx.listener(Self::on_move_up))
            .on_action(cx.listener(Self::on_move_down))
            .on_action(cx.listener(Self::open_folder_action))
            .on_action(cx.listener(Self::go_up))
            .on_action(cx.listener(Self::density_small))
            .on_action(cx.listener(Self::density_medium))
            .on_action(cx.listener(Self::density_large))
            .on_action(cx.listener(Self::grid_zoom_in))
            .on_action(cx.listener(Self::grid_zoom_out))
            .on_action(cx.listener(Self::grid_zoom_reset))
            .on_action(cx.listener(Self::toggle_slideshow))
            .on_action(cx.listener(Self::toggle_flat))
            .on_action(cx.listener(Self::toggle_saved))
            .on_action(cx.listener(Self::reset_zoom))
            .on_action(cx.listener(Self::cycle_sort))
            .on_action(cx.listener(Self::toggle_sort_dir))
            .on_action(cx.listener(Self::filter_all))
            .on_action(cx.listener(Self::filter_images))
            .on_action(cx.listener(Self::filter_videos))
            .on_action(cx.listener(Self::filter_favorites))
            .on_action(cx.listener(Self::toggle_star))
            .on_action(cx.listener(Self::cycle_theme))
            .on_action(cx.listener(Self::toggle_video_pref))
            .on_action(cx.listener(Self::show_about))
            .on_action(cx.listener(Self::toggle_shortcuts))
            .on_action(cx.listener(Self::toggle_search))
            .on_action(cx.listener(Self::reveal_in_finder))
            .on_action(cx.listener(Self::copy_path))
            .on_action(cx.listener(Self::new_folder))
            .on_action(cx.listener(Self::rename_focused))
            .on_action(cx.listener(Self::move_to_trash))
            .on_action(cx.listener(Self::duplicate_selected))
            .on_action(cx.listener(Self::cut_selected))
            .on_action(cx.listener(Self::copy_selected))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::move_to))
            .on_action(cx.listener(Self::copy_to))
            .on_action(cx.listener(Self::undo_last))
            .on_action(cx.listener(Self::toggle_fullscreen))
            .on_action(cx.listener(Self::rotate_left))
            .on_action(cx.listener(Self::rotate_right))
            .on_action(cx.listener(Self::view_fit))
            .on_action(cx.listener(Self::view_fill))
            .on_action(cx.listener(Self::view_actual))
            .on_action(cx.listener(Self::video_toggle_playback))
            .on_action(cx.listener(Self::video_seek_back))
            .on_action(cx.listener(Self::video_seek_forward))
            .on_action(cx.listener(Self::video_seek_back_10))
            .on_action(cx.listener(Self::video_seek_forward_10))
            .on_action(cx.listener(Self::video_frame_back))
            .on_action(cx.listener(Self::video_frame_forward))
            .on_action(cx.listener(Self::video_speed_down))
            .on_action(cx.listener(Self::video_speed_up))
            .on_action(cx.listener(Self::video_seek_start))
            .on_action(cx.listener(Self::video_seek_end))
            .on_action(cx.listener(Self::video_toggle_loop))
            .on_action(cx.listener(Self::video_toggle_chrome))
            .on_action(cx.listener(Self::video_mute))
            .on_action(cx.listener(Self::video_volume_up))
            .on_action(cx.listener(Self::video_volume_down))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::tab_sidebar))
            .on_action(cx.listener(Self::history_back))
            .on_action(cx.listener(Self::history_forward))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::extend_left))
            .on_action(cx.listener(Self::extend_right))
            .on_action(cx.listener(Self::extend_up))
            .on_action(cx.listener(Self::extend_down))
            .on_action(cx.listener(Self::go_home))
            .on_action(cx.listener(Self::go_end))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .size_full()
            .flex()
            .flex_row()
            .when(!video_stage, |s| s.bg(rgb(t.bg)))
            .text_color(rgba(t.tx))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.drop_external(None, paths, window, cx);
            }))
            .on_drag_move::<ExternalPaths>(cx.listener(
                |this, event: &gpui::DragMoveEvent<ExternalPaths>, window, cx| {
                    let paths = event.drag(cx).clone();
                    if f32::from(event.event.position.x) < this.sidebar_width(window) {
                        this.hint_pin(&paths, cx);
                    } else {
                        this.hint_external(&paths, cx);
                    }
                },
            ))
            .on_mouse_move(cx.listener(|this, e, _, cx| this.resize_sidebar(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.end_sidebar_resize(cx);
                    this.clear_drop_hint(cx);
                }),
            )
            // The native video layer sits under GPUI, so the Stage hides
            // Browse instead of painting over it.
            .when(sidebar_shown && !video_stage, |s| {
                s.child(self.render_sidebar(window, cx))
            })
            .children((!video_stage).then(|| {
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(self.render_titlebar(sidebar_shown, visible.len(), window, cx))
                    .child(self.render_grid_area(visible, window, cx))
            }));

        let menu = self.browse.menu.clone();
        root.when_some(selected, |s, index| {
            s.child(self.render_lightbox(index, window, cx))
        })
        .when(search_open, |s| s.child(self.render_search(cx)))
        .when(self.name_kind.is_some(), |s| s.child(self.render_name(cx)))
        .when(self.collision.is_some(), |s| {
            s.child(self.render_collision(cx))
        })
        .when(self.context.is_some(), |s| {
            s.child(self.render_context(window, cx))
        })
        .when_some(menu, |s, menu| {
            s.child(self.render_browse_menu(menu, window, cx))
        })
        .when(self.toast.is_some(), |s| s.child(self.render_toast(cx)))
        .when(self.shortcuts_open, |s| s.child(self.render_shortcuts(cx)))
        .when(self.about_open, |s| s.child(self.render_about(cx)))
    }
}

impl Gallery {
    fn render_grid_area(
        &mut self,
        visible: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.first_launch() {
            return self.render_first_launch(cx);
        }
        let t = Theme::current();
        let loading = self.loading;
        let count = self.entries.len();
        let visible_count = visible.len();
        let name = self
            .folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.folder.display().to_string());
        let can_go_up = self.folder != self.base();
        div()
            .id("grid")
            .flex_1()
            .w_full()
            .relative()
            .overflow_hidden()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_browse_menu(cx)),
            )
            .when_some(self.drop_hint, |s, hint| {
                let text = match hint {
                    DropHint::OpenLibrary => "Drop to open this folder",
                    DropHint::ImportHere => "Drop to add to this folder",
                    DropHint::Pin => "Drop to pin this folder",
                };
                s.child(
                    div()
                        .id("drop-hint")
                        .absolute()
                        .top_3()
                        .left_0()
                        .right_0()
                        .mx_auto()
                        .w(px(280.))
                        .py_2()
                        .rounded_md()
                        .bg(rgba(t.sheet))
                        .border_1()
                        .border_color(rgba(t.sel))
                        .text_color(rgba(t.tx))
                        .text_xs()
                        .flex()
                        .justify_center()
                        .child(text),
                )
            })
            .when(loading, |s| {
                s.flex()
                    .items_center()
                    .justify_center()
                    .child(div().text_color(rgba(t.tx3)).child("Loading folder…"))
            })
            .when(!loading && count == 0, |s| {
                s.flex().items_center().justify_center().child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(format!("“{name}” has no photos or videos")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgba(t.tx2))
                                .child("Add some in Finder and they show up here."),
                        )
                        .child(if can_go_up {
                            btn("empty-up", "Back to Enclosing Folder", false, true, cx, {
                                |this, _, _, cx| this.go_parent(cx)
                            })
                            .into_any_element()
                        } else {
                            btn("empty-open", "Open Another Folder…", false, true, cx, {
                                |this, _, _, cx| this.pick_folder(cx)
                            })
                            .into_any_element()
                        }),
                )
            })
            .when(!loading && count > 0 && visible_count == 0, |s| {
                s.flex().items_center().justify_center().child(
                    div()
                        .text_color(rgba(t.tx2))
                        .child("Nothing matches this filter."),
                )
            })
            .when(!loading && visible_count > 0, |s| {
                s.child(self.render_grid(visible, window, cx))
            })
            .children(self.render_selection_pill(cx))
            .into_any_element()
    }

    /// The open Browse menu over a click-catcher that closes it.
    fn render_browse_menu(
        &self,
        menu: BrowseMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let height: f32 = window.viewport_size().height.into();
        let (panel, at, corner) = match menu {
            BrowseMenu::Siblings { crumb, at } => {
                (self.render_siblings_menu(&crumb, cx), at, Corner::TopLeft)
            }
            BrowseMenu::Libraries => (
                self.render_library_menu(window, cx),
                point(px(14.), px(84.)),
                Corner::TopLeft,
            ),
            BrowseMenu::Pin { index, at } => (self.render_pin_menu(index, cx), at, Corner::TopLeft),
            BrowseMenu::Sort { active } => (
                self.render_sort_menu(active, cx),
                point(window.viewport_size().width - px(12.), px(46.)),
                Corner::TopRight,
            ),
            BrowseMenu::Settings => (
                self.render_settings_menu(cx),
                point(px(8.), px(height - 48.)),
                Corner::BottomLeft,
            ),
        };
        div()
            .id("browse-menu-layer")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_browse_menu(cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.close_browse_menu(cx)),
            )
            .child(deferred(
                anchored()
                    .position(at)
                    .anchor(corner)
                    .snap_to_window()
                    .child(
                        div()
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(panel),
                    ),
            ))
            .into_any_element()
    }
}
