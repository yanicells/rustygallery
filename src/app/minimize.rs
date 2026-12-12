//! Pauses inline video when the window is minimized. GPUI stops drawing a
//! minimized window but reports no event for it, so listen for AppKit's.

use std::ptr::NonNull;

use block2::RcBlock;
use futures::StreamExt;
use gpui::{App, WindowHandle};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSView, NSWindowDidMiniaturizeNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::shell::{update_gallery, Shell};

pub(crate) fn install(handle: WindowHandle<Shell>, cx: &mut App) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let Ok(Some(window)) = handle.update(cx, |_, window, _| {
        let RawWindowHandle::AppKit(appkit) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: GPUI keeps this NSView alive while the window is open.
        let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        view.window()
    }) else {
        return;
    };
    let (tx, mut minimized) = futures::channel::mpsc::unbounded::<()>();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = tx.unbounded_send(());
    });
    // SAFETY: The block only sends on a channel, and the main queue runs it on
    // the main thread. The center keeps the observer for the app's lifetime,
    // which is also the window's.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidMiniaturizeNotification),
            Some(&window),
            Some(&NSOperationQueue::mainQueue()),
            &block,
        );
    }
    cx.spawn(async move |cx| {
        while minimized.next().await.is_some() {
            let _ = cx.update(|cx| {
                update_gallery(handle, cx, |gallery, _, cx| gallery.pause_playback(cx))
            });
        }
    })
    .detach();
}
