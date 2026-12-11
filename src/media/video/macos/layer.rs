//! Presents video through an `AVPlayerLayer` hosted in an NSView placed just
//! under GPUI's view. GPUI's Metal layer is transparent wherever it paints
//! nothing, so the video shows through a hole GPUI leaves in its layout and
//! GPUI chrome composites on top. Dropping the host removes the view.

use std::cell::Cell;

use gpui::{Bounds, Pixels};
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView, NSWindowOrderingMode};
use objc2_av_foundation::{AVLayerVideoGravityResizeAspect, AVPlayerLayer};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_quartz_core::CATransaction;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::VideoPlayer;

#[derive(Clone, Copy, PartialEq)]
struct Applied {
    frame: CGRect,
    scale: f64,
    background: u32,
}

pub(crate) struct LayerHost {
    view: Retained<NSView>,
    layer: Retained<AVPlayerLayer>,
    /// GPUI's view; the host sits directly below it in the same superview.
    content: Retained<NSView>,
    /// Whether that superview's origin is top-left.
    flipped: bool,
    applied: Cell<Option<Applied>>,
}

impl LayerHost {
    /// Inserts a hidden layer for `player` under GPUI's view; `sync` shows it.
    /// The owner polls `is_ready_for_display` for the first frame.
    pub(crate) fn install(window: &impl HasWindowHandle, player: &VideoPlayer) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let player = player.av_player()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: GPUI keeps its NSView alive as long as the window, and the
        // host retains it while installed.
        let content: Retained<NSView> =
            unsafe { Retained::retain(handle.ns_view.cast().as_ptr()) }?;
        // SAFETY: Main-thread view hierarchy read.
        let superview = unsafe { content.superview() }?;
        let flipped = superview.isFlipped();
        // SAFETY: Main thread; the layer retains the player it presents.
        let layer = unsafe { AVPlayerLayer::playerLayerWithPlayer(Some(player)) };
        // SAFETY: A gravity constant AVFoundation defines for this property.
        if let Some(gravity) = unsafe { AVLayerVideoGravityResizeAspect } {
            // SAFETY: Main thread; a fresh layer nothing else references yet.
            unsafe { layer.setVideoGravity(gravity) };
        }
        let view = NSView::initWithFrame(mtm.alloc(), CGRect::ZERO);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        view.setHidden(true);
        // The stage is the window minus fixed-height chrome, so keeping every
        // margin fixed tracks it while AppKit resizes the window, before
        // GPUI's next prepaint lands the exact frame through `sync`.
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        superview.addSubview_positioned_relativeTo(
            &view,
            NSWindowOrderingMode::Below,
            Some(&content),
        );
        Some(Self {
            view,
            layer,
            content,
            flipped,
            applied: Cell::new(None),
        })
    }

    /// Moves the layer onto `bounds` (GPUI window coordinates), with the
    /// letterbox painted in `background` (0xRRGGBB). Cheap when nothing changed.
    pub(crate) fn sync(&self, bounds: Bounds<Pixels>, scale: f32, background: u32) {
        let x = f64::from(f32::from(bounds.origin.x));
        let y = f64::from(f32::from(bounds.origin.y));
        let w = f64::from(f32::from(bounds.size.width));
        let h = f64::from(f32::from(bounds.size.height));
        let content = self.content.frame();
        // GPUI's origin is top-left; AppKit superviews are usually bottom-left.
        let origin_y = if self.flipped {
            content.origin.y + y
        } else {
            content.origin.y + content.size.height - (y + h)
        };
        let next = Applied {
            frame: CGRect::new(
                CGPoint::new(content.origin.x + x, origin_y),
                CGSize::new(w, h),
            ),
            scale: f64::from(scale),
            background,
        };
        let previous = self.applied.replace(Some(next));
        // Autoresizing may have moved the view since; that still needs a fix-up.
        if previous == Some(next) && self.view.frame() == next.frame {
            return;
        }
        // Geometry follows GPUI's layout; implicit animations would make it lag.
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.view.setFrame(next.frame);
        self.layer.setContentsScale(next.scale);
        if previous.is_none_or(|previous| previous.background != background) {
            let channel = |shift: u32| f64::from((background >> shift) & 0xff) / 255.0;
            let color = CGColor::new_srgb(channel(16), channel(8), channel(0), 1.0);
            self.layer.setBackgroundColor(Some(&color));
        }
        self.view.setHidden(w <= 0.0 || h <= 0.0);
        CATransaction::commit();
    }

    /// True once the layer has a frame to show. Polled on the main thread:
    /// AVFoundation doesn't promise main-thread KVO for this property, and
    /// a change arriving elsewhere could race the layer's teardown.
    pub(crate) fn is_ready_for_display(&self) -> bool {
        // SAFETY: Main-thread property read.
        unsafe { self.layer.isReadyForDisplay() }
    }
}

impl Drop for LayerHost {
    fn drop(&mut self) {
        // SAFETY: Main thread; detaching the player stops presentation at once.
        unsafe { self.layer.setPlayer(None) };
        self.view.removeFromSuperview();
    }
}
