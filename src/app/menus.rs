//! Application menus, including the current library shortcuts.

use std::path::PathBuf;

use gpui::{Action, App, Entity, Menu, MenuItem, SystemMenuType};

#[cfg(target_os = "macos")]
use super::{CloseWindow, Hide, Show};
use crate::gallery::{
    About, CopyPath, CopySelection, CopyTo, CutSelection, CycleSort, CycleTheme, DensityLarge,
    DensityMedium, DensitySmall, Duplicate, FilterAll, FilterFavorites, FilterImages, FilterVideos,
    Gallery, GoUp, GridZoomIn, GridZoomOut, GridZoomReset, HistoryBack, HistoryForward, MoveTo,
    MoveToTrash, NewFolder, OpenFolder, PasteSelection, Quit, RenameFocused, ResetZoom,
    RevealInFinder, RotateLeft, RotateRight, SelectAll, ToggleFlat, ToggleFullscreen, ToggleSaved,
    ToggleSearch, ToggleShortcuts, ToggleSidebar, ToggleSlideshow, ToggleSortDir, ToggleStar,
    ToggleVideoPref, Undo, ViewActual, ViewFill, ViewFit,
};

#[derive(Clone, PartialEq, Action)]
#[action(namespace = gallery, no_json)]
struct OpenLibrary(PathBuf);

pub(super) fn install(gallery: &Entity<Gallery>, cx: &mut App) {
    let target = gallery.downgrade();
    cx.on_action(move |action: &OpenLibrary, cx| {
        let _ = target.update(cx, |gallery, cx| gallery.open_recent(&action.0, cx));
    });

    // Compare the in-memory lists so only pin and history changes rebuild
    // the native menus. No polling or filesystem reads on the UI thread.
    let (saved, recents) = gallery.read(cx).library_paths();
    set_menus(saved, recents, cx);
    let mut previous = (saved.to_vec(), recents.to_vec());
    cx.observe(gallery, move |gallery, cx| {
        let (saved, recents) = gallery.read(cx).library_paths();
        if saved != previous.0 || recents != previous.1 {
            set_menus(saved, recents, cx);
            previous = (saved.to_vec(), recents.to_vec());
        }
    })
    .detach();
}

fn open_recent(saved: &[PathBuf], recents: &[PathBuf]) -> MenuItem {
    let mut items = Vec::new();
    for path in saved {
        items.push(MenuItem::action(
            format!("Pinned — {}", path.display()),
            OpenLibrary(path.clone()),
        ));
    }
    let mut unpinned = recents
        .iter()
        .filter(|path| !saved.contains(path))
        .peekable();
    if !saved.is_empty() && unpinned.peek().is_some() {
        items.push(MenuItem::separator());
    }
    for path in unpinned {
        items.push(MenuItem::action(
            path.display().to_string(),
            OpenLibrary(path.clone()),
        ));
    }
    if items.is_empty() {
        items.push(MenuItem::action("No Recent Libraries", gpui::NoAction));
    }
    MenuItem::submenu(Menu {
        name: "Open Recent".into(),
        items,
    })
}

fn set_menus(saved: &[PathBuf], recents: &[PathBuf], cx: &App) {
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
                open_recent(saved, recents),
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
                MenuItem::action("Zoom In", GridZoomIn),
                MenuItem::action("Zoom Out", GridZoomOut),
                MenuItem::action("Default Size", GridZoomReset),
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_libraries_appear_once_and_same_named_folders_keep_their_paths() {
        let pinned = PathBuf::from("/a/Photos");
        let other = PathBuf::from("/b/Photos");
        let MenuItem::Submenu(menu) = open_recent(
            std::slice::from_ref(&pinned),
            &[other.clone(), pinned.clone()],
        ) else {
            panic!("expected an Open Recent submenu");
        };
        let paths: Vec<_> = menu
            .items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { action, .. } => {
                    Some(&action.as_any().downcast_ref::<OpenLibrary>().unwrap().0)
                }
                _ => None,
            })
            .collect();
        assert_eq!(paths, [&pinned, &other]);
    }
}
