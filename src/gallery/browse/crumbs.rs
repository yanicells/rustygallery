//! The breadcrumb (D8): crumb names navigate, and the `›` before a crumb is a
//! button that lists that crumb's siblings with their recursive counts.

use std::path::{Path, PathBuf};

use gpui::{
    div, point, prelude::*, px, rgba, AnyElement, Context, FontWeight, MouseButton, MouseDownEvent,
    SharedString, Window,
};

use crate::gallery::Gallery;
use crate::ui::{icon, menu_header, menu_item, menu_panel, text_width, Icon, Theme};

use super::summary::group;
use super::BrowseMenu;

struct Crumb {
    label: SharedString,
    path: PathBuf,
}

fn label_of(path: &Path) -> SharedString {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
        .into()
}

/// Crumbs from `base` down to `folder`; just `folder` if it isn't under `base`.
fn crumbs(base: &Path, folder: &Path) -> Vec<Crumb> {
    let Ok(rel) = folder.strip_prefix(base) else {
        return vec![Crumb {
            label: label_of(folder),
            path: folder.to_path_buf(),
        }];
    };
    let mut path = base.to_path_buf();
    let mut out = vec![Crumb {
        label: label_of(base),
        path: path.clone(),
    }];
    for part in rel.components() {
        path.push(part);
        out.push(Crumb {
            label: part.as_os_str().to_string_lossy().into_owned().into(),
            path: path.clone(),
        });
    }
    out
}

impl Gallery {
    /// The breadcrumb's natural width, as `render_crumbs` lays it out.
    pub(super) fn crumbs_width(&self, window: &Window) -> f32 {
        let parts = crumbs(self.base(), &self.folder);
        let last = parts.len() - 1;
        let pin = if self.browse.visit.is_some() { 18. } else { 0. };
        let names: f32 = parts
            .iter()
            .enumerate()
            .map(|(i, crumb)| {
                let weight = if i == last {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                };
                let sep = if i > 0 { 18. + 2. } else { 0. };
                8. + f32::from(text_width(window, &crumb.label, 13.5, weight)) + sep
            })
            .sum();
        4. + pin + names
    }

    pub(super) fn render_crumbs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::current();
        let visiting = self.browse.visit.is_some();
        let parts = crumbs(self.base(), &self.folder);
        let last = parts.len() - 1;
        let open_crumb = match &self.browse.menu {
            Some(BrowseMenu::Siblings { crumb, .. }) => Some(crumb.clone()),
            _ => None,
        };
        let mut row: Vec<AnyElement> = Vec::new();
        for (i, crumb) in parts.into_iter().enumerate() {
            if i > 0 {
                let open = open_crumb.as_ref() == Some(&crumb.path);
                let group: SharedString = format!("csep-{i}").into();
                let target = crumb.path.clone();
                row.push(
                    div()
                        .id(("csep", i))
                        .group(group.clone())
                        .w(px(18.))
                        .h(px(22.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .when(open, |s| s.bg(rgba(t.rowsel)))
                        .hover(|s| s.bg(rgba(t.rowsel)))
                        .relative()
                        // Crossfade with opacity: toggling `display` from a hover
                        // style makes GPUI panic ("must call prepaint before paint").
                        .child(
                            div()
                                .absolute()
                                .when(open, |s| s.opacity(0.))
                                .group_hover(group.clone(), |s| s.opacity(0.))
                                .child(icon(Icon::ChevronRight, 11., rgba(t.tx3))),
                        )
                        .child(
                            div()
                                .absolute()
                                .when(!open, |s| s.opacity(0.))
                                .group_hover(group, |s| s.opacity(1.))
                                .child(icon(Icon::ChevronDown, 11., rgba(t.tx))),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.open_siblings(target.clone(), e, cx);
                            }),
                        )
                        .into_any_element(),
                );
            }
            let current = i == last;
            let pin = i == 0 && visiting;
            let path = crumb.path;
            row.push(
                div()
                    .id(("crumb", i))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(4.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(pin, |s| s.child(icon(Icon::Pin, 13., rgba(t.sel))))
                    .when(current, |s| {
                        s.flex_shrink_0()
                            .text_color(rgba(t.tx))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!current, |s| {
                        s.text_color(rgba(t.tx2))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(t.hover)).text_color(rgba(t.tx)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.navigate(path.clone(), None, cx)
                            }))
                    })
                    .child(crumb.label)
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .items_center()
            .gap(px(1.))
            .ml(px(4.))
            .min_w(px(0.))
            .flex_shrink()
            .overflow_hidden()
            .text_size(px(13.5))
            .children(row)
    }

    fn open_siblings(&mut self, crumb: PathBuf, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(parent) = crumb.parent() {
            self.load_tree_children(parent.to_path_buf(), cx);
        }
        let at = point(e.position.x - px(14.), px(44.));
        self.toggle_browse_menu(BrowseMenu::Siblings { crumb, at }, cx);
    }

    /// The `›` menu: the crumb's siblings with recursive counts, the crumb checked.
    pub(crate) fn render_siblings_menu(&self, crumb: &Path, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::current();
        let parent = crumb.parent().unwrap_or(crumb);
        let siblings = self.tree_children(parent).unwrap_or_default();
        menu_panel()
            .min_w(px(230.))
            .child(menu_header(format!("In {}", label_of(parent))))
            .children(siblings.into_iter().enumerate().map(|(i, path)| {
                let checked = path == crumb;
                let count = self
                    .browse
                    .counts
                    .get(&path)
                    .map(|c| group(c.media))
                    .unwrap_or_else(|| "…".into());
                let label = label_of(&path);
                menu_item(("sibling", i))
                    .pl(px(8.))
                    .child(
                        div()
                            .w(px(13.))
                            .when(checked, |s| s.child(icon(Icon::Check, 13., rgba(t.tx)))),
                    )
                    .child(icon(Icon::Folder, 15., rgba(t.sel)))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(
                        div()
                            .pl(px(20.))
                            .text_size(px(12.))
                            .text_color(rgba(t.tx3))
                            .child(count),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.browse.menu = None;
                        this.navigate(path.clone(), None, cx);
                    }))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::crumbs;
    use std::path::Path;

    #[test]
    fn crumbs_run_from_the_base_to_the_folder() {
        let parts = crumbs(Path::new("/Trips"), Path::new("/Trips/Japan/Kyoto"));
        let labels: Vec<_> = parts.iter().map(|c| c.label.to_string()).collect();
        assert_eq!(labels, ["Trips", "Japan", "Kyoto"]);
        assert_eq!(parts[1].path, Path::new("/Trips/Japan"));
        assert_eq!(crumbs(Path::new("/Trips"), Path::new("/Trips")).len(), 1);
    }
}
