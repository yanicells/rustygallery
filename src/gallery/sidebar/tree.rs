//! The lazy folder tree: folders are read when their row opens (plus one
//! level ahead, so chevrons are right), and the current folder is revealed.

use std::path::{Path, PathBuf};

use gpui::{div, prelude::*, px, rgba, AnyElement, AppContext, Context, MouseButton, Window};

use crate::gallery::browse::LitRow;
use crate::gallery::Gallery;
use crate::media::{list_subfolders, Entry};
use crate::ui::{fit, icon, text_tooltip, text_width, Icon, Theme};

use super::{digit_badge, row_base, section_header};

/// Indentation stops growing here so deep rows keep room for their names.
const MAX_INDENT_DEPTH: usize = 4;
const INDENT: f32 = 14.0;

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

impl Gallery {
    pub(crate) fn tree_children(&self, dir: &Path) -> Option<Vec<PathBuf>> {
        self.sidebar.children.get(dir).cloned()
    }

    /// Read `dir`'s subfolders in the background, then one level beyond them.
    pub(crate) fn load_tree_children(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.read_children(dir, true, cx);
    }

    fn read_children(&mut self, dir: PathBuf, look_ahead: bool, cx: &mut Context<Self>) {
        if let Some(kids) = self.sidebar.children.get(&dir) {
            if look_ahead {
                for kid in kids.clone() {
                    self.read_children(kid, false, cx);
                }
            }
            return;
        }
        if !self.sidebar.reading.insert(dir.clone()) {
            return;
        }
        let ignore = self.prefs.ignore.clone();
        cx.spawn(async move |this, cx| {
            let read = dir.clone();
            let kids = cx
                .background_spawn(async move { list_subfolders(&read, &ignore) })
                .await;
            this.update(cx, |this, cx| {
                this.sidebar.reading.remove(&dir);
                this.sidebar.children.insert(dir, kids.clone());
                if look_ahead {
                    for kid in kids {
                        this.read_children(kid, false, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open every row from the library root down to `folder`, so the lit row
    /// is on screen. Outside visits leave the tree alone (D6).
    pub(crate) fn reveal_in_tree(&mut self, folder: &Path, cx: &mut Context<Self>) {
        if !folder.starts_with(&self.root) {
            return;
        }
        let chain: Vec<PathBuf> = folder
            .ancestors()
            .take_while(|a| a.starts_with(&self.root))
            .map(Path::to_path_buf)
            .collect();
        for dir in chain.into_iter().rev() {
            if dir != self.root {
                self.sidebar.expanded.insert(dir.clone());
            }
            self.load_tree_children(dir, cx);
        }
    }

    /// The listing just read is the freshest word on this folder's subfolders.
    pub(crate) fn sync_tree_children(&mut self) {
        if self.prefs.flat_mode {
            return;
        }
        let mut kids: Vec<PathBuf> = self
            .entries
            .iter()
            .filter_map(|e| match e {
                Entry::Folder(f) if !f.package => Some(f.path.clone()),
                _ => None,
            })
            .collect();
        kids.sort_by_key(|p| folder_name(p).to_lowercase());
        self.sidebar.children.insert(self.folder.clone(), kids);
    }

    fn toggle_expanded(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        if !self.sidebar.expanded.remove(&dir) {
            self.sidebar.expanded.insert(dir.clone());
            self.load_tree_children(dir, cx);
        }
        cx.notify();
    }

    /// Visible rows, depth first: (path, depth).
    fn tree_rows(&self) -> Vec<(PathBuf, usize)> {
        let mut out = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> = self
            .sidebar
            .children
            .get(&self.root)
            .map(|kids| kids.iter().rev().map(|k| (k.clone(), 0)).collect())
            .unwrap_or_default();
        while let Some((path, depth)) = stack.pop() {
            if self.sidebar.expanded.contains(&path) {
                if let Some(kids) = self.sidebar.children.get(&path) {
                    stack.extend(kids.iter().rev().map(|k| (k.clone(), depth + 1)));
                }
            }
            out.push((path, depth));
        }
        out
    }

    pub(super) fn render_tree(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.tree_rows();
        let lit = self.lit_row();
        let mut list = div().flex().flex_col().child(section_header("Folders"));
        for (i, (path, depth)) in rows.into_iter().enumerate() {
            let is_lit = lit == LitRow::Tree(path.clone());
            list = list.child(self.render_tree_row(i, path, depth, is_lit, window, cx));
        }
        list.into_any_element()
    }

    fn render_tree_row(
        &self,
        i: usize,
        path: PathBuf,
        depth: usize,
        lit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::current();
        let name = folder_name(&path);
        let pad = 8. + depth.min(MAX_INDENT_DEPTH) as f32 * INDENT;
        let expanded = self.sidebar.expanded.contains(&path);
        let has_kids = self
            .sidebar
            .children
            .get(&path)
            .is_none_or(|kids| !kids.is_empty());
        let count = self
            .browse
            .counts
            .get(&path)
            .map(|c| crate::gallery::browse::group(c.media))
            .unwrap_or_else(|| "…".into());
        let pin = self.pin_digit(&path);
        let inert = pin.is_some() && self.pin_inert(&path);

        // Room for the name: sidebar minus padding, twist, icon, gaps, count, badge.
        let count_w: f32 =
            text_width(window, &count.clone().into(), 12., gpui::FontWeight::NORMAL).into();
        let badge_w = if pin.is_some() { 25. } else { 0. };
        let room = self.sidebar.width - 16. - pad - 11. - 15. - 18. - 9. - count_w - badge_w;
        let full: gpui::SharedString = name.into();
        let (label, truncated) = fit(window, &full, 13., gpui::FontWeight::NORMAL, px(room));
        // Past the last indent stop the row's depth can't be seen, so its
        // tooltip names the path from the library (§3); else the cut name.
        let tip: Option<gpui::SharedString> = if depth >= MAX_INDENT_DEPTH {
            path.strip_prefix(&self.root)
                .ok()
                .map(|rel| rel.display().to_string().into())
        } else {
            truncated.then(|| full.clone())
        };

        let toggle_path = path.clone();
        row_base(("tree", i), lit)
            .pl(px(pad))
            .when_some(tip, |s, tip| s.tooltip(text_tooltip(tip)))
            .child(
                div()
                    .id(("twist", i))
                    .w(px(11.))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(has_kids, |s| {
                        s.child(icon(
                            if expanded {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            },
                            10.,
                            rgba(t.tx3),
                        ))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_expanded(toggle_path.clone(), cx);
                        }))
                    }),
            )
            .child(icon(
                Icon::Folder,
                15.,
                if lit { rgba(t.sel) } else { rgba(t.tx2) },
            ))
            .child(div().flex_1().min_w_0().overflow_hidden().child(label))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(rgba(t.tx3))
                    .child(count),
            )
            .children(pin.map(|n| div().ml(px(1.)).child(digit_badge(n, inert, lit))))
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(path.clone(), None, cx)))
            .into_any_element()
    }
}
