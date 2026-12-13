//! Trackpad pinch (magnify) and smart-magnify (two-finger double-tap) hook.
//! GPUI 0.2.2 does not map macOS magnify events, so listen locally via AppKit
//! and forward them to the gallery over a channel.

use gpui::{point, px, App, Pixels, Point, WindowHandle};

use super::shell::Shell;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Copy, Debug)]
pub(crate) enum PinchEvent {
    Magnify {
        delta: f32,
        position: Point<Pixels>,
        began: bool,
        ended: bool,
    },
    SmartMagnify {
        position: Point<Pixels>,
    },
}

/// Convert an AppKit window point (bottom-left origin, points) into GPUI
/// window coordinates (top-left origin).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn appkit_to_gpui(x: f64, y: f64, window_height: f32) -> Point<Pixels> {
    point(px(x as f32), px(window_height - y as f32))
}

#[cfg(target_os = "macos")]
pub(crate) fn install(handle: WindowHandle<Shell>, cx: &mut App) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use futures::StreamExt;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase, NSEventType, NSView};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::shell::update_gallery;

    if super::test_mode::enabled() || MainThreadMarker::new().is_none() {
        return;
    }

    let Ok(Some(target_window)) = handle.update(cx, |_, window, _| {
        let RawWindowHandle::AppKit(appkit) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: GPUI keeps this NSView alive while the window is open.
        let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        view.window()
    }) else {
        return;
    };

    enum RawPinch {
        Magnify {
            delta: f32,
            x: f64,
            y: f64,
            began: bool,
            ended: bool,
        },
        SmartMagnify {
            x: f64,
            y: f64,
        },
    }

    let (tx, mut rx) = futures::channel::mpsc::unbounded::<RawPinch>();
    let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid NSEvent pointer on the main thread.
        let ev = unsafe { event.as_ref() };
        if ev.windowNumber() == target_window.windowNumber() {
            let loc = ev.locationInWindow();
            match ev.r#type() {
                NSEventType::Magnify => {
                    let phase = ev.phase();
                    let _ = tx.unbounded_send(RawPinch::Magnify {
                        delta: ev.magnification() as f32,
                        x: loc.x,
                        y: loc.y,
                        began: phase.contains(NSEventPhase::Began),
                        ended: phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled),
                    });
                }
                NSEventType::SmartMagnify => {
                    let _ = tx.unbounded_send(RawPinch::SmartMagnify { x: loc.x, y: loc.y });
                }
                _ => {}
            }
        }
        // Return the original event unchanged so other AppKit handling continues.
        event.as_ptr()
    });

    // SAFETY: The block returns the valid original event pointer unchanged and
    // only sends on a channel. The monitor lives for the app's lifetime, which
    // matches the single gallery window's lifetime.
    let _monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            NSEventMask::Magnify | NSEventMask::SmartMagnify,
            &block,
        )
    };

    cx.spawn(async move |cx| {
        let _keep_monitor = _monitor;
        while let Some(raw) = rx.next().await {
            let _ = cx.update(|cx| {
                update_gallery(handle, cx, |gallery, window, cx| {
                    let height: f32 = window.viewport_size().height.into();
                    let event = match raw {
                        RawPinch::Magnify {
                            delta,
                            x,
                            y,
                            began,
                            ended,
                        } => PinchEvent::Magnify {
                            delta,
                            position: appkit_to_gpui(x, y, height),
                            began,
                            ended,
                        },
                        RawPinch::SmartMagnify { x, y } => PinchEvent::SmartMagnify {
                            position: appkit_to_gpui(x, y, height),
                        },
                    };
                    gallery.on_pinch(event, window, cx);
                })
            });
        }
    })
    .detach();
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn install(_: WindowHandle<Shell>, _: &mut App) {}

#[cfg(test)]
mod tests {
    use gpui::{point, px};

    use super::appkit_to_gpui;

    #[test]
    fn flips_appkit_bottom_left_y_to_gpui_top_left() {
        assert_eq!(appkit_to_gpui(120.0, 0.0, 800.0), point(px(120.), px(800.)));
        assert_eq!(appkit_to_gpui(120.0, 800.0, 800.0), point(px(120.), px(0.)));
        assert_eq!(
            appkit_to_gpui(320.5, 250.25, 800.0),
            point(px(320.5), px(549.75))
        );
    }
}
