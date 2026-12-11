//! Dev/test harness, off unless `GALLERY_BACKGROUND=1`. Not a user feature.
//!
//! In background mode the app never activates itself and its window opens
//! unfocused behind every other window, so a scripted run never takes focus
//! from whoever is using the Mac. Posted key events only reach a frontmost
//! app, so input comes from `<support dir>/commands` instead: append one
//! command per line and the app runs one per tick (~100 ms).
//!
//! - `<Action>`: a keys.txt action name such as `MoveRight`, dispatched on the
//!   focused gallery view as if its key were pressed.
//! - `click <x> <y>`: a left click at window points (macOS only).
//!
//! Pair it with `GALLERY_SUPPORT_DIR` so prefs go to a throwaway folder.

use std::{
    collections::VecDeque,
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::OnceLock,
    time::Duration,
};

use gpui::{Action, App, WindowHandle};

use super::{keys, shell::Shell};
use crate::prefs::Prefs;

/// Whether `GALLERY_BACKGROUND=1` was set at launch.
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("GALLERY_BACKGROUND").is_some_and(|v| v == "1"))
}

/// `cx.activate(true)`, skipped in background mode.
pub(crate) fn activate(cx: &mut App) {
    if !enabled() {
        cx.activate(true);
    }
}

/// `window.activate_window()`, skipped in background mode.
#[cfg(target_os = "macos")]
pub(crate) fn activate_window(window: &gpui::Window) {
    if !enabled() {
        window.activate_window();
    }
}

enum Command {
    Action(Box<dyn Action>),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Click(f64, f64),
}

/// Orders the window behind everything and starts reading commands.
pub(crate) fn install(handle: WindowHandle<Shell>, cx: &mut App) {
    if !enabled() {
        return;
    }
    #[cfg(target_os = "macos")]
    let view = handle
        .update(cx, |_, window, _| macos::order_back(window))
        .ok()
        .flatten();
    let path = Prefs::support_dir().join("commands");
    cx.spawn(async move |cx| {
        let mut offset = 0;
        let mut pending = VecDeque::new();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            pending.extend(read_new_lines(&path, &mut offset));
            if let Some(line) = pending.pop_front() {
                match parse(&line) {
                    Some(Command::Action(action)) => {
                        let _ =
                            handle.update(cx, |_, window, cx| window.dispatch_action(action, cx));
                    }
                    // Sent outside any GPUI update: the view's handlers re-enter GPUI.
                    #[cfg(target_os = "macos")]
                    Some(Command::Click(x, y)) => {
                        if let Some(view) = &view {
                            macos::click(view, x, y);
                        }
                    }
                    _ => eprintln!("test mode: unknown command {line:?}"),
                }
            }
            #[cfg(target_os = "macos")]
            if let Some(view) = &view {
                macos::draw_if_occluded(view);
            }
        }
    })
    .detach();
}

/// Complete lines appended since `offset`; a shrunk file is read from the start.
fn read_new_lines(path: &Path, offset: &mut u64) -> Vec<String> {
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len < *offset {
        *offset = 0;
    }
    let mut text = String::new();
    if file.seek(SeekFrom::Start(*offset)).is_err() || file.read_to_string(&mut text).is_err() {
        return Vec::new();
    }
    let Some(end) = text.rfind('\n') else {
        return Vec::new();
    };
    *offset += end as u64 + 1;
    text[..end]
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

fn parse(line: &str) -> Option<Command> {
    match line.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["click", x, y] => Some(Command::Click(x.parse().ok()?, y.parse().ok()?)),
        [name] => keys::action_named(name).map(Command::Action),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use gpui::Window;
    use objc2::{msg_send, rc::Retained, runtime::AnyObject, MainThreadMarker, Message};
    use objc2_app_kit::{
        NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindowOcclusionState,
    };
    use objc2_foundation::NSPoint;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// Puts the (not yet shown) window behind every other window without
    /// making it key, and returns its content view.
    pub(super) fn order_back(window: &Window) -> Option<Retained<NSView>> {
        MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(appkit) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // SAFETY: GPUI keeps this NSView alive while the window is open, and
        // the main-thread check above makes AppKit access valid.
        let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        view.window()?.orderBack(None);
        Some(view.retain())
    }

    /// Feeds a left click straight to GPUI's view. Going through NSWindow or
    /// the window server would make the window key and activate the app.
    pub(super) fn click(view: &NSView, x: f64, y: f64) {
        let Some(window) = view.window() else {
            return;
        };
        // AppKit window coordinates start at the bottom left.
        let location = NSPoint::new(x, view.frame().size.height - y);
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                location,
                NSEventModifierFlags::empty(),
                0.0,
                window.windowNumber(),
                None,
                0,
                1,
                1.0,
            )
        };
        if let Some(e) = event(NSEventType::MouseMoved) {
            view.mouseMoved(&e);
        }
        if let Some(e) = event(NSEventType::LeftMouseDown) {
            view.mouseDown(&e);
        }
        if let Some(e) = event(NSEventType::LeftMouseUp) {
            view.mouseUp(&e);
        }
    }

    /// GPUI stops its display link while a window is fully covered, which
    /// would freeze window screenshots. Asking the layer to redisplay makes
    /// GPUI draw any pending frame anyway.
    pub(super) fn draw_if_occluded(view: &NSView) {
        let Some(window) = view.window() else {
            return;
        };
        if window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible)
        {
            return;
        }
        // SAFETY: main thread (this runs on GPUI's foreground executor), and
        // `layer` is the CAMetalLayer GPUI's view owns.
        unsafe {
            let layer: *mut AnyObject = msg_send![view, layer];
            if let Some(layer) = layer.as_ref() {
                let _: () = msg_send![layer, setNeedsDisplay];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_action_names_and_clicks() {
        let Some(Command::Action(action)) = parse("VideoTogglePlayback") else {
            panic!("expected an action");
        };
        assert_eq!(action.name(), "gallery::VideoTogglePlayback");
        assert!(
            matches!(parse("click 40 60.5"), Some(Command::Click(x, y)) if x == 40. && y == 60.5)
        );
        assert!(parse("NotAnAction").is_none());
        assert!(parse("MoveRight extra").is_none());
        assert!(parse("click 40").is_none());
        assert!(parse("click 40 y").is_none());
    }

    #[test]
    fn reads_only_complete_new_lines() {
        let dir = std::env::temp_dir().join(format!("gallery-test-mode-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("commands");
        fs::write(&path, "MoveRight\n# note\n\nOpenFo").unwrap();
        let mut offset = 0;
        assert_eq!(read_new_lines(&path, &mut offset), ["MoveRight"]);
        fs::write(&path, "MoveRight\n# note\n\nOpenFocused\n").unwrap();
        assert_eq!(read_new_lines(&path, &mut offset), ["OpenFocused"]);
        assert!(read_new_lines(&path, &mut offset).is_empty());
        fs::write(&path, "Quit\n").unwrap();
        assert_eq!(read_new_lines(&path, &mut offset), ["Quit"]);
        fs::remove_dir_all(dir).unwrap();
    }
}
