use std::path::PathBuf;

use gpui::{
    point, prelude::*, px, size, App, Bounds, Pixels, TitlebarOptions, WindowBounds, WindowOptions,
};

use crate::gallery::{Gallery, Quit};
use crate::prefs::Prefs;
use shell::Shell;

#[cfg(target_os = "macos")]
mod fullscreen;
pub(crate) mod keys;
mod menus;
#[cfg(target_os = "macos")]
mod minimize;
pub(crate) mod pinch;
mod shell;
mod test_mode;

#[cfg(target_os = "macos")]
gpui::actions!(gallery, [CloseWindow, Hide, Show]);

#[cfg(target_os = "macos")]
fn deminiaturize(window: &gpui::Window) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSView;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if MainThreadMarker::new().is_none() {
        return;
    }
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // SAFETY: GPUI keeps this NSView alive while the window is open, and
    // the main-thread check above makes AppKit access valid.
    let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    if let Some(native_window) = view.window() {
        if native_window.isMiniaturized() {
            native_window.deminiaturize(None);
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn reopen(cx: &mut App) {
    if test_mode::enabled() {
        return;
    }
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Shell>()) {
        test_mode::activate(cx);
        let _ = shell::update_gallery(handle, cx, |gallery, window, cx| {
            deminiaturize(window);
            gallery.show_playback(cx);
            test_mode::activate_window(window);
        });
    }
}

#[cfg(target_os = "macos")]
fn install_window_actions(handle: gpui::WindowHandle<Shell>, cx: &mut App) {
    cx.on_action(move |_: &CloseWindow, cx| {
        let _ = shell::update_gallery(handle, cx, |gallery, window, cx| {
            gallery.close_window(window, cx);
        });
    });
    cx.on_action(move |_: &Hide, cx| {
        let _ = shell::update_gallery(handle, cx, |gallery, window, cx| {
            gallery.hide_window(window, cx);
        });
    });
    cx.on_action(|_: &Show, cx| cx.defer(reopen));
}

pub(crate) fn is_hidden() -> bool {
    #[cfg(target_os = "macos")]
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        return objc2_app_kit::NSApplication::sharedApplication(mtm).isHidden();
    }
    false
}

/// Whether Full Keyboard Access is on; then `Tab` moves focus and never
/// toggles the sidebar (D3). Read at each press so turning it on applies live.
pub(crate) fn full_keyboard_access() -> bool {
    #[cfg(target_os = "macos")]
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        return objc2_app_kit::NSApplication::sharedApplication(mtm).isFullKeyboardAccessEnabled();
    }
    false
}

/// Hides the pointer until it next moves, as video players do when chrome fades.
pub(crate) fn hide_cursor_until_moved() {
    #[cfg(target_os = "macos")]
    objc2_app_kit::NSCursor::setHiddenUntilMouseMoves(true);
}

pub fn resolve_folder() -> PathBuf {
    if let Some(arg) = std::env::args().nth(1) {
        let path = PathBuf::from(arg);
        if path.is_dir() {
            return path.canonicalize().unwrap_or(path);
        }
    }
    let prefs = Prefs::load();
    if let Some(folder) = prefs
        .recents
        .iter()
        .chain(&prefs.saved)
        .find(|p| p.is_dir())
    {
        return folder.clone();
    }
    let media = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("media");
    if media.is_dir() {
        return media.canonicalize().unwrap_or(media);
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        let pictures = home.join("Pictures");
        if pictures.is_dir() {
            return pictures;
        }
        if home.is_dir() {
            return home;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir())
}

pub fn start(folder: PathBuf, cx: &mut App) {
    test_mode::activate(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    keys::install(cx);
    keys::watch(cx);

    let opened = std::env::args().nth(1).is_some() || Prefs::load().seen_open;
    let title = if opened {
        format!("rusty gallery — {}", folder.display())
    } else {
        "rusty gallery".to_string()
    };
    let bounds = restore_bounds(cx);

    let handle = cx
        .open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(18.), px(19.))),
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                focus: !test_mode::enabled(),
                show: !test_mode::enabled(),
                ..Default::default()
            },
            |window, cx| {
                #[cfg(target_os = "macos")]
                fullscreen::enable(window);
                let gallery = cx.new(|cx| Gallery::new(folder.clone(), window, cx));
                menus::install(&gallery, cx);
                cx.new(|cx| Shell::new(gallery, cx))
            },
        )
        .unwrap();

    #[cfg(target_os = "macos")]
    install_window_actions(handle, cx);

    // Re-activate after the window exists so the macOS menu bar
    // switches away from the parent (Terminal / IDE) to this app.
    test_mode::activate(cx);
    test_mode::install(handle, cx);

    #[cfg(target_os = "macos")]
    minimize::install(handle, cx);
    pinch::install(handle, cx);
}

fn restore_bounds(cx: &App) -> Bounds<Pixels> {
    let prefs = Prefs::load();
    if let Some((x, y, w, h)) = prefs.window {
        return Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w), px(h)),
        };
    }
    Bounds::centered(None, size(px(1200.), px(800.)), cx)
}
