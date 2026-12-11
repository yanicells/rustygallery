//! The window's root view. It draws the gallery as a cached view and the
//! video playhead beside it, so a playhead tick re-renders only the playhead:
//! GPUI re-renders every ancestor of a notified view, and the playhead is not
//! a descendant of the gallery.

use gpui::{div, prelude::*, AnyView, App, Context, Entity, StyleRefinement, Window, WindowHandle};

use crate::gallery::Gallery;

pub(crate) struct Shell {
    gallery: Entity<Gallery>,
    playhead: AnyView,
}

impl Shell {
    pub(crate) fn new(gallery: Entity<Gallery>, cx: &App) -> Self {
        let playhead = gallery.read(cx).playhead_view();
        Self { gallery, playhead }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn gallery(&self) -> &Entity<Gallery> {
        &self.gallery
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut full = StyleRefinement::default();
        full.size.width = Some(gpui::relative(1.).into());
        full.size.height = Some(gpui::relative(1.).into());
        div()
            .size_full()
            .relative()
            .child(AnyView::from(self.gallery.clone()).cached(full))
            .child(self.playhead.clone())
    }
}

/// Runs `f` on the gallery inside `handle`'s window.
#[cfg(target_os = "macos")]
pub(crate) fn update_gallery<R>(
    handle: WindowHandle<Shell>,
    cx: &mut App,
    f: impl FnOnce(&mut Gallery, &mut Window, &mut Context<Gallery>) -> R,
) -> gpui::Result<R> {
    handle.update(cx, |shell, window, cx| {
        shell
            .gallery
            .clone()
            .update(cx, |gallery, cx| f(gallery, window, cx))
    })
}
