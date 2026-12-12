use std::path::PathBuf;

use gpui::{
    point, prelude::*, px, size, App, Bounds, Menu, MenuItem, Pixels, SystemMenuType,
    TitlebarOptions, WindowBounds, WindowOptions,
};

use crate::gallery::{
    About, CopyPath, CopySelection, CopyTo, CutSelection, CycleSort, CycleTheme, DensityLarge,
    DensityMedium, DensitySmall, Duplicate, FilterAll, FilterFavorites, FilterImages, FilterVideos,
    Gallery, GoUp, HistoryBack, HistoryForward, MoveTo, MoveToTrash, NewFolder, OpenFolder,
    PasteSelection, Quit, RenameFocused, ResetZoom, RevealInFinder, RotateLeft, RotateRight,
    SelectAll, ToggleFlat, ToggleFullscreen, ToggleSaved, ToggleSearch, ToggleShortcuts,
    ToggleSidebar, ToggleSlideshow, ToggleSortDir, ToggleStar, ToggleVideoPref, Undo, ViewActual,
    ViewFill, ViewFit,
};
use crate::prefs::Prefs;
use shell::Shell;

#[cfg(target_os = "macos")]
mod fullscreen;
pub(crate) mod keys;
#[cfg(target_os = "macos")]
mod minimize;
mod shell;
mod test_mode;

#[cfg(target_os = "macos")]
gpui::actions!(gallery, [CloseWindow, Hide, Show]);

#[cfg(target_os = "macos")]
pub(crate) fn reopen(cx: &mut App) {
    if test_mode::enabled() {
        return;
    }
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Shell>()) {
        test_mode::activate(cx);
        let _ = shell::update_gallery(handle, cx, |gallery, window, cx| {
            gallery.show_playback(cx);
            test_mode::activate_window(window);
        });
    }
}

#[cfg(target_os = "macos")]
fn install_window_actions(gallery: &gpui::Entity<Gallery>, cx: &mut App) {
    let close = gallery.downgrade();
    cx.on_action(move |_: &CloseWindow, cx| {
        let _ = close.update(cx, Gallery::close_window);
    });
    let hide = gallery.downgrade();
    cx.on_action(move |_: &Hide, cx| {
        let _ = hide.update(cx, Gallery::close_window);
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
    cx.set_menus(vec![
        Menu {
            name: "gallery".into(),
            items: vec![
                MenuItem::action("About gallery", About),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                #[cfg(target_os = "macos")]
                MenuItem::action("Hide gallery", Hide),
                MenuItem::action("Quit gallery", Quit),
            ],
        },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("Open Folder…", OpenFolder),
                MenuItem::action("New Folder", NewFolder),
                MenuItem::action("Rename", RenameFocused),
                MenuItem::separator(),
                MenuItem::action("Pin Folder", ToggleSaved),
                MenuItem::action("Star / Unstar", ToggleStar),
                MenuItem::separator(),
                MenuItem::action("Reveal in Finder", RevealInFinder),
                MenuItem::action("Copy Path", CopyPath),
                #[cfg(target_os = "macos")]
                MenuItem::separator(),
                #[cfg(target_os = "macos")]
                MenuItem::action("Close Window", CloseWindow),
            ],
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::action("Undo", Undo),
                MenuItem::separator(),
                MenuItem::action("Select All", SelectAll),
                MenuItem::separator(),
                MenuItem::action("Cut", CutSelection),
                MenuItem::action("Copy", CopySelection),
                MenuItem::action("Paste", PasteSelection),
                MenuItem::action("Duplicate", Duplicate),
                MenuItem::separator(),
                MenuItem::action("Move to…", MoveTo),
                MenuItem::action("Copy to…", CopyTo),
                MenuItem::action("Move to Trash", MoveToTrash),
            ],
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Toggle Sidebar", ToggleSidebar),
                MenuItem::separator(),
                MenuItem::action("Folders / Flat", ToggleFlat),
                MenuItem::separator(),
                MenuItem::action("Density Small", DensitySmall),
                MenuItem::action("Density Medium", DensityMedium),
                MenuItem::action("Density Large", DensityLarge),
                MenuItem::separator(),
                MenuItem::action("All", FilterAll),
                MenuItem::action("Images", FilterImages),
                MenuItem::action("Videos", FilterVideos),
                MenuItem::action("Stars", FilterFavorites),
                MenuItem::separator(),
                MenuItem::action("Cycle Theme", CycleTheme),
                MenuItem::action("Video: built-in / system", ToggleVideoPref),
                MenuItem::separator(),
                MenuItem::action("Cycle Sort", CycleSort),
                MenuItem::action("Sort Direction", ToggleSortDir),
                MenuItem::action("Search…", ToggleSearch),
                MenuItem::separator(),
                MenuItem::action("Fullscreen", ToggleFullscreen),
                MenuItem::action("Fit", ViewFit),
                MenuItem::action("Fill", ViewFill),
                MenuItem::action("Actual Size", ViewActual),
            ],
        },
        Menu {
            name: "Go".into(),
            items: vec![
                MenuItem::action("Back", HistoryBack),
                MenuItem::action("Forward", HistoryForward),
                MenuItem::action("Enclosing Folder", GoUp),
            ],
        },
        Menu {
            name: "Playback".into(),
            items: vec![
                MenuItem::action("Slideshow", ToggleSlideshow),
                MenuItem::action("Reset Zoom", ResetZoom),
                MenuItem::separator(),
                MenuItem::action("Rotate Left", RotateLeft),
                MenuItem::action("Rotate Right", RotateRight),
            ],
        },
        #[cfg(target_os = "macos")]
        Menu {
            name: "Window".into(),
            items: vec![MenuItem::action("Show gallery", Show)],
        },
        Menu {
            name: "Help".into(),
            items: vec![MenuItem::action("Keyboard Shortcuts", ToggleShortcuts)],
        },
    ]);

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
                #[cfg(target_os = "macos")]
                install_window_actions(&gallery, cx);
                cx.new(|cx| Shell::new(gallery, cx))
            },
        )
        .unwrap();

    // Re-activate after the window exists so the macOS menu bar
    // switches away from the parent (Terminal / IDE) to this app.
    test_mode::activate(cx);
    test_mode::install(handle, cx);

    #[cfg(target_os = "macos")]
    minimize::install(handle, cx);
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
