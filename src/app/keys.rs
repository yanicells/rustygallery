use std::{fs, time::SystemTime};

use gpui::{Action, App, DummyKeyboardMapper, KeyBinding, KeyBindingContextPredicate};

use crate::gallery::{
    About, CloseName, CloseSearch, CloseViewer, ConfirmName, ConfirmSearch, CopyPath,
    CopySelection, CopyTo, CutSelection, CycleSort, CycleTheme, DensityLarge, DensityMedium,
    DensitySmall, Duplicate, ExtendDown, ExtendLeft, ExtendRight, ExtendUp, FilterAll,
    FilterFavorites, FilterImages, FilterVideos, GoEnd, GoHome, GoUp, HistoryBack, HistoryForward,
    MoveDown, MoveLeft, MoveRight, MoveTo, MoveToTrash, MoveUp, NewFolder, NextItem, OpenFocused,
    OpenFolder, PageDown, PageUp, PasteSelection, Quit, RenameFocused, ResetZoom, RevealInFinder,
    RotateLeft, RotateRight, SelectAll, SidebarTab, ToggleFlat, ToggleFullscreen, ToggleSaved,
    ToggleSearch, ToggleSidebar, ToggleSlideshow, ToggleSortDir, ToggleStar, ToggleVideoPref, Undo,
    VideoFrameBack, VideoFrameForward, VideoMute, VideoSeekBack, VideoSeekBack10, VideoSeekEnd,
    VideoSeekForward, VideoSeekForward10, VideoSeekStart, VideoSpeedDown, VideoSpeedUp,
    VideoToggleChrome, VideoToggleLoop, VideoTogglePlayback, VideoVolumeDown, VideoVolumeUp,
    ViewActual, ViewFill, ViewFit,
};
use crate::prefs::Prefs;

pub const DEFAULT_KEYS: &str = r#"# rusty-gallery keys
# line: <keystroke> <Context|*> <Action>
# Restart is not required — the file reloads when it changes.

cmd-q * Quit
cmd-o Gallery OpenFolder
cmd-up Gallery GoUp
backspace Gallery GoUp
escape Gallery CloseViewer
right Gallery MoveRight
left Gallery MoveLeft
up Gallery MoveUp
down Gallery MoveDown
enter Gallery OpenFocused
space Gallery NextItem
1 Gallery DensitySmall
2 Gallery DensityMedium
3 Gallery DensityLarge
s Gallery ToggleSlideshow
f Gallery ToggleFlat
0 Gallery ResetZoom
cmd-k Gallery ToggleSearch
a Gallery FilterAll
i Gallery FilterImages
v Gallery FilterVideos
cmd-shift-f Gallery FilterFavorites
cmd-shift-s Gallery ToggleStar
cmd-shift-t Gallery CycleTheme
cmd-shift-v Gallery ToggleVideoPref
escape Search CloseSearch
enter Search ConfirmSearch
cmd-r Gallery RevealInFinder
cmd-shift-c Gallery CopyPath
cmd-n Gallery NewFolder
r Gallery RenameFocused
escape NamePrompt CloseName
enter NamePrompt ConfirmName
cmd-d Gallery Duplicate
cmd-x Gallery CutSelection
cmd-c Gallery CopySelection
cmd-v Gallery PasteSelection
cmd-z Gallery Undo
cmd-backspace Gallery MoveToTrash
delete Gallery MoveToTrash
f11 Gallery ToggleFullscreen
cmd-ctrl-f Gallery ToggleFullscreen
[ Gallery RotateLeft
] Gallery RotateRight
shift-left Video VideoSeekBack
shift-right Video VideoSeekForward
left Video VideoSeekBack
right Video VideoSeekForward
k Video VideoTogglePlayback
j Video VideoSeekBack10
l Video VideoSeekForward10
, Video VideoFrameBack
. Video VideoFrameForward
< Video VideoSpeedDown
> Video VideoSpeedUp
home Video VideoSeekStart
end Video VideoSeekEnd
cmd-l Video VideoToggleLoop
alt-cmd-l Video VideoToggleLoop
h Video VideoToggleChrome
f Video ToggleFullscreen
m Video VideoMute
ctrl-cmd-s * ToggleSidebar
tab Browse SidebarTab
cmd-[ Gallery HistoryBack
cmd-] Gallery HistoryForward
cmd-a Browse SelectAll
shift-left Browse ExtendLeft
shift-right Browse ExtendRight
shift-up Browse ExtendUp
shift-down Browse ExtendDown
home Browse GoHome
end Browse GoEnd
pageup Browse PageUp
pagedown Browse PageDown
"#;

/// Bindings added after the first keymap shipped. Older key files get each
/// one whose key isn't already used in its own context or in `Gallery`.
const ADDED_DEFAULTS: &[(&str, &str, &str)] = &[
    ("shift-left", "Video", "VideoSeekBack"),
    ("shift-right", "Video", "VideoSeekForward"),
    ("k", "Video", "VideoTogglePlayback"),
    ("j", "Video", "VideoSeekBack10"),
    ("l", "Video", "VideoSeekForward10"),
    (",", "Video", "VideoFrameBack"),
    (".", "Video", "VideoFrameForward"),
    ("<", "Video", "VideoSpeedDown"),
    (">", "Video", "VideoSpeedUp"),
    ("home", "Video", "VideoSeekStart"),
    ("end", "Video", "VideoSeekEnd"),
    ("cmd-l", "Video", "VideoToggleLoop"),
    ("alt-cmd-l", "Video", "VideoToggleLoop"),
    ("h", "Video", "VideoToggleChrome"),
    ("m", "Video", "VideoMute"),
    ("ctrl-cmd-s", "*", "ToggleSidebar"),
    ("tab", "Browse", "SidebarTab"),
    ("cmd-[", "Gallery", "HistoryBack"),
    ("cmd-]", "Gallery", "HistoryForward"),
    ("cmd-a", "Browse", "SelectAll"),
    ("shift-left", "Browse", "ExtendLeft"),
    ("shift-right", "Browse", "ExtendRight"),
    ("shift-up", "Browse", "ExtendUp"),
    ("shift-down", "Browse", "ExtendDown"),
    ("home", "Browse", "GoHome"),
    ("end", "Browse", "GoEnd"),
    ("pageup", "Browse", "PageUp"),
    ("pagedown", "Browse", "PageDown"),
];

/// Added bindings that deliberately take over a `Gallery` key while a video is
/// shown. Older key files get each one unless the key is already bound in its
/// own context.
const ADDED_OVERRIDES: &[(&str, &str, &str)] = &[
    ("left", "Video", "VideoSeekBack"),
    ("right", "Video", "VideoSeekForward"),
    ("f", "Video", "ToggleFullscreen"),
];

pub fn path() -> std::path::PathBuf {
    Prefs::support_dir().join("keys.txt")
}

pub fn install(cx: &mut App) {
    ensure_file();
    let bindings =
        load().unwrap_or_else(|()| parse(DEFAULT_KEYS).expect("built-in keymap must be valid"));
    cx.clear_key_bindings();
    cx.bind_keys(with_added_defaults(bindings));
}

pub fn watch(cx: &App) {
    let mut stamp = mtime();
    cx.spawn(async move |cx| loop {
        cx.background_executor()
            .timer(std::time::Duration::from_secs(1))
            .await;
        let next = mtime();
        if next == stamp {
            continue;
        }
        stamp = next;
        let Ok(bindings) = load() else {
            continue;
        };
        let _ = cx.update(|cx| {
            cx.clear_key_bindings();
            cx.bind_keys(with_added_defaults(bindings));
        });
    })
    .detach();
}

fn ensure_file() {
    let path = path();
    if path.exists() {
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, DEFAULT_KEYS);
}

fn mtime() -> Option<SystemTime> {
    fs::metadata(path()).and_then(|m| m.modified()).ok()
}

fn load() -> Result<Vec<KeyBinding>, ()> {
    let text = fs::read_to_string(path()).map_err(|_| ())?;
    parse(&text)
}

/// Extend older maps in memory, preserving every key the user has already bound.
fn with_added_defaults(mut bindings: Vec<KeyBinding>) -> Vec<KeyBinding> {
    add_missing(&mut bindings, ADDED_DEFAULTS, true);
    add_missing(&mut bindings, ADDED_OVERRIDES, false);
    bindings
}

/// Push each entry whose key isn't bound in its own context (or in `Gallery`
/// too, when `gallery_blocks` is set).
fn add_missing(
    bindings: &mut Vec<KeyBinding>,
    entries: &[(&str, &str, &str)],
    gallery_blocks: bool,
) {
    let gallery = KeyBindingContextPredicate::parse("Gallery").ok();
    for &(keys, context, action) in entries {
        let context = (context != "*").then_some(context);
        let extra = binding(keys, context, action).expect("valid added default");
        let taken = bindings.iter().any(|existing| {
            existing.keystrokes() == extra.keystrokes()
                && (existing.predicate() == extra.predicate()
                    || (gallery_blocks && existing.predicate().as_deref() == gallery.as_ref()))
        });
        if !taken {
            bindings.push(extra);
        }
    }
}

fn parse(text: &str) -> Result<Vec<KeyBinding>, ()> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let keys = parts.next().ok_or(())?;
        let context = parts.next().ok_or(())?;
        let action = parts.next().ok_or(())?;
        if parts.next().is_some() {
            return Err(());
        }
        let ctx = if context == "*" {
            None
        } else {
            Some(context.to_string())
        };
        out.push(binding(keys, ctx.as_deref(), action).ok_or(())?);
    }
    if out.is_empty() {
        return Err(());
    }
    Ok(out)
}

fn binding(keys: &str, context: Option<&str>, action: &str) -> Option<KeyBinding> {
    let action = action_named(action)?;
    let predicate = context
        .map(KeyBindingContextPredicate::parse)
        .transpose()
        .ok()?
        .map(Into::into);
    KeyBinding::load(keys, action, predicate, false, None, &DummyKeyboardMapper).ok()
}

/// The action a keys.txt line names, e.g. `MoveRight`.
pub(super) fn action_named(name: &str) -> Option<Box<dyn Action>> {
    Some(match name {
        "Quit" => Box::new(Quit),
        "OpenFolder" => Box::new(OpenFolder),
        "GoUp" => Box::new(GoUp),
        "CloseViewer" => Box::new(CloseViewer),
        "MoveRight" => Box::new(MoveRight),
        "MoveLeft" => Box::new(MoveLeft),
        "MoveUp" => Box::new(MoveUp),
        "MoveDown" => Box::new(MoveDown),
        "OpenFocused" => Box::new(OpenFocused),
        "NextItem" => Box::new(NextItem),
        "DensitySmall" => Box::new(DensitySmall),
        "DensityMedium" => Box::new(DensityMedium),
        "DensityLarge" => Box::new(DensityLarge),
        "ToggleSlideshow" => Box::new(ToggleSlideshow),
        "ToggleFlat" => Box::new(ToggleFlat),
        "ResetZoom" => Box::new(ResetZoom),
        "ToggleSearch" => Box::new(ToggleSearch),
        "FilterAll" => Box::new(FilterAll),
        "FilterImages" => Box::new(FilterImages),
        "FilterVideos" => Box::new(FilterVideos),
        "FilterFavorites" => Box::new(FilterFavorites),
        "ToggleStar" => Box::new(ToggleStar),
        "CycleTheme" => Box::new(CycleTheme),
        "ToggleVideoPref" => Box::new(ToggleVideoPref),
        "VideoTogglePlayback" => Box::new(VideoTogglePlayback),
        "VideoSeekBack" => Box::new(VideoSeekBack),
        "VideoSeekForward" => Box::new(VideoSeekForward),
        "VideoSeekBack10" => Box::new(VideoSeekBack10),
        "VideoSeekForward10" => Box::new(VideoSeekForward10),
        "VideoFrameBack" => Box::new(VideoFrameBack),
        "VideoFrameForward" => Box::new(VideoFrameForward),
        "VideoSpeedDown" => Box::new(VideoSpeedDown),
        "VideoSpeedUp" => Box::new(VideoSpeedUp),
        "VideoSeekStart" => Box::new(VideoSeekStart),
        "VideoSeekEnd" => Box::new(VideoSeekEnd),
        "VideoToggleLoop" => Box::new(VideoToggleLoop),
        "VideoToggleChrome" => Box::new(VideoToggleChrome),
        "VideoMute" => Box::new(VideoMute),
        "VideoVolumeUp" => Box::new(VideoVolumeUp),
        "VideoVolumeDown" => Box::new(VideoVolumeDown),
        "CloseSearch" => Box::new(CloseSearch),
        "ConfirmSearch" => Box::new(ConfirmSearch),
        "RevealInFinder" => Box::new(RevealInFinder),
        "CopyPath" => Box::new(CopyPath),
        "NewFolder" => Box::new(NewFolder),
        "RenameFocused" => Box::new(RenameFocused),
        "CloseName" => Box::new(CloseName),
        "ConfirmName" => Box::new(ConfirmName),
        "Duplicate" => Box::new(Duplicate),
        "CutSelection" => Box::new(CutSelection),
        "CopySelection" => Box::new(CopySelection),
        "PasteSelection" => Box::new(PasteSelection),
        "Undo" => Box::new(Undo),
        "MoveToTrash" => Box::new(MoveToTrash),
        "ToggleFullscreen" => Box::new(ToggleFullscreen),
        "RotateLeft" => Box::new(RotateLeft),
        "RotateRight" => Box::new(RotateRight),
        "ToggleSaved" => Box::new(ToggleSaved),
        "CycleSort" => Box::new(CycleSort),
        "ToggleSortDir" => Box::new(ToggleSortDir),
        "MoveTo" => Box::new(MoveTo),
        "CopyTo" => Box::new(CopyTo),
        "ViewFit" => Box::new(ViewFit),
        "ViewFill" => Box::new(ViewFill),
        "ViewActual" => Box::new(ViewActual),
        "About" => Box::new(About),
        "ToggleSidebar" => Box::new(ToggleSidebar),
        "SidebarTab" => Box::new(SidebarTab),
        "HistoryBack" => Box::new(HistoryBack),
        "HistoryForward" => Box::new(HistoryForward),
        "SelectAll" => Box::new(SelectAll),
        "ExtendLeft" => Box::new(ExtendLeft),
        "ExtendRight" => Box::new(ExtendRight),
        "ExtendUp" => Box::new(ExtendUp),
        "ExtendDown" => Box::new(ExtendDown),
        "GoHome" => Box::new(GoHome),
        "GoEnd" => Box::new(GoEnd),
        "PageUp" => Box::new(PageUp),
        "PageDown" => Box::new(PageDown),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_parses() {
        assert!(parse(DEFAULT_KEYS).is_ok());
    }

    #[test]
    fn rejects_invalid_keystroke_and_context() {
        assert!(parse("command-q Gallery Quit\n").is_err());
        assert!(parse("cmd-q ( Quit\n").is_err());
    }

    #[test]
    fn rejects_empty_or_incomplete_maps() {
        assert!(parse("# only a comment\n").is_err());
        assert!(parse("cmd-q *\n").is_err());
        assert!(parse("cmd-q * Quit extra\n").is_err());
    }

    #[test]
    fn rejects_unknown_action() {
        assert!(parse("cmd-q * NotAnAction\n").is_err());
    }

    #[test]
    fn video_defaults_fill_unused_keys_without_replacing_custom_bindings() {
        let original = binding("m", Some("Gallery"), "ToggleStar").unwrap();
        let key = original.keystrokes().to_vec();
        let action = original.action().name();
        let bindings = with_added_defaults(vec![original]);
        let m: Vec<_> = bindings
            .iter()
            .filter(|binding| binding.keystrokes() == key)
            .collect();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].action().name(), action);
        let added = bindings.len();
        assert_eq!(added, ADDED_DEFAULTS.len() + ADDED_OVERRIDES.len());
        assert_eq!(with_added_defaults(bindings).len(), added);
    }

    #[test]
    fn browse_extend_keys_coexist_with_video_seek_keys() {
        let bindings = with_added_defaults(parse("cmd-q * Quit\n").unwrap());
        let shift_left: Vec<_> = bindings
            .iter()
            .filter(|b| b.keystrokes() == binding("shift-left", None, "Quit").unwrap().keystrokes())
            .map(|b| b.action().name())
            .collect();
        assert_eq!(shift_left.len(), 2);
    }

    fn actions_for(bindings: &[KeyBinding], key: &str) -> Vec<&'static str> {
        let keystrokes = binding(key, None, "Quit").unwrap().keystrokes().to_vec();
        bindings
            .iter()
            .filter(|b| b.keystrokes() == keystrokes)
            .map(|b| b.action().name())
            .collect()
    }

    #[test]
    fn old_keys_file_gets_plain_arrow_seek_in_video() {
        let bindings =
            with_added_defaults(parse("left Gallery MoveLeft\nright Gallery MoveRight\n").unwrap());
        assert_eq!(
            actions_for(&bindings, "left"),
            ["gallery::MoveLeft", "gallery::VideoSeekBack"]
        );
        assert_eq!(
            actions_for(&bindings, "right"),
            ["gallery::MoveRight", "gallery::VideoSeekForward"]
        );

        let custom = with_added_defaults(parse("left Video VideoMute\n").unwrap());
        assert_eq!(actions_for(&custom, "left"), ["gallery::VideoMute"]);
    }

    #[test]
    fn video_keymap_binds_spec_keys_and_never_seeks_on_digits() {
        let bindings = parse(DEFAULT_KEYS).unwrap();
        assert_eq!(actions_for(&bindings, "j"), ["gallery::VideoSeekBack10"]);
        assert_eq!(
            actions_for(&bindings, "k"),
            ["gallery::VideoTogglePlayback"]
        );
        assert_eq!(actions_for(&bindings, "l"), ["gallery::VideoSeekForward10"]);
        assert_eq!(actions_for(&bindings, ","), ["gallery::VideoFrameBack"]);
        assert_eq!(actions_for(&bindings, "."), ["gallery::VideoFrameForward"]);
        assert_eq!(actions_for(&bindings, "<"), ["gallery::VideoSpeedDown"]);
        assert_eq!(actions_for(&bindings, ">"), ["gallery::VideoSpeedUp"]);
        assert_eq!(
            actions_for(&bindings, "cmd-l"),
            ["gallery::VideoToggleLoop"]
        );
        assert_eq!(
            actions_for(&bindings, "alt-cmd-l"),
            ["gallery::VideoToggleLoop"]
        );
        assert_eq!(actions_for(&bindings, "h"), ["gallery::VideoToggleChrome"]);
        assert!(actions_for(&bindings, "home").contains(&"gallery::VideoSeekStart"));
        assert!(actions_for(&bindings, "end").contains(&"gallery::VideoSeekEnd"));
        assert!(actions_for(&bindings, "f").contains(&"gallery::ToggleFullscreen"));

        for digit in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"] {
            for action in actions_for(&bindings, digit) {
                assert!(
                    !action.contains("VideoSeek"),
                    "digit {digit} must never seek, got {action}"
                );
            }
        }
    }
}
