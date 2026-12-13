use std::borrow::Cow;

use gpui::{prelude::*, px, svg, AssetSource, Hsla, SharedString, Svg};

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// The chrome's line icons, embedded at build time and drawn as a
        /// mask in the current text color.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Icon {
            $($variant),*
        }

        impl Icon {
            fn path(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!("icons/", $file, ".svg")),*
                }
            }
        }

        fn embedded(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file, ".svg") => {
                    Some(include_bytes!(concat!("../../assets/icons/", $file, ".svg")))
                })*
                _ => None,
            }
        }
    };
}

icons! {
    Ban => "ban",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    DriveSlash => "drive-slash",
    ExitFullscreen => "exit-fullscreen",
    Folder => "folder",
    FolderMove => "folder-move",
    FolderQuestion => "folder-question",
    Fullscreen => "fullscreen",
    Gear => "gear",
    Help => "help",
    Image => "image",
    ImageBroken => "image-broken",
    Minus => "minus",
    Package => "package",
    Pause => "pause",
    Pin => "pin",
    Play => "play",
    Plus => "plus",
    Repeat => "repeat",
    Replay => "replay",
    Search => "search",
    Sidebar => "sidebar",
    Star => "star",
    StarFill => "star-fill",
    Trash => "trash",
    Video => "video",
    VideoBroken => "video-broken",
    Volume => "volume",
    VolumeMuted => "volume-muted",
    X => "x",
}

/// Serves the embedded icons to GPUI's `svg()` element.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(embedded(path).map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// A square icon of `size` points in `color`.
pub fn icon(icon: Icon, size: f32, color: impl Into<Hsla>) -> Svg {
    svg()
        .path(icon.path())
        .size(px(size))
        .flex_none()
        .text_color(color.into())
}

#[cfg(test)]
mod tests {
    use super::{embedded, Icon};

    #[test]
    fn every_icon_is_embedded() {
        for icon in [
            Icon::Folder,
            Icon::ChevronRight,
            Icon::Minus,
            Icon::Plus,
            Icon::StarFill,
            Icon::X,
        ] {
            assert!(embedded(icon.path()).is_some(), "{icon:?}");
        }
    }
}
