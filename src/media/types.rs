use std::path::{Path, PathBuf};

use gpui::SharedString;

pub(crate) const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif", "jxl",
    "cr2", "cr3", "nef", "arw", "dng", "raf", "orf", "rw2", "raw",
];
pub(crate) const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "m4v"];
pub(crate) const HEIC_EXTS: &[&str] = &["heic", "heif"];
pub(crate) const RAW_EXTS: &[&str] = &[
    "cr2", "cr3", "nef", "arw", "dng", "raf", "orf", "rw2", "raw",
];
pub(crate) const JXL_EXTS: &[&str] = &["jxl"];
/// Folder extensions that are packages: one opaque tile, never scanned (D34).
/// Media libraries and apps only; words a folder name might end in (`.key`,
/// `.pages`, `.bundle`) are left out so "Kyoto.key" stays a folder.
pub(crate) const PACKAGE_EXTS: &[&str] = &[
    "photoslibrary",
    "migratedphotolibrary",
    "photolibrary",
    "aplibrary",
    "fcpbundle",
    "imovielibrary",
    "tvlibrary",
    "musiclibrary",
    "logicx",
    "app",
];

pub(crate) fn ext_is(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
}

#[derive(Clone)]
pub struct MediaItem {
    pub path: PathBuf,
    pub name: SharedString,
    pub kind: MediaKind,
    pub modified: u64,
    pub size: u64,
}

#[derive(Clone)]
pub struct FolderItem {
    pub path: PathBuf,
    pub name: SharedString,
    /// Media directly inside (not recursive); recursive counts come from the walk.
    pub media_count: usize,
    pub modified: u64,
    /// Up to four media paths for the tile's 2×2 mosaic.
    pub mosaic: Vec<PathBuf>,
    /// An opaque package that opens in its own app (D34).
    pub package: bool,
}

#[derive(Clone)]
pub enum Entry {
    Folder(FolderItem),
    Media(MediaItem),
}

impl Entry {
    pub fn name(&self) -> &SharedString {
        match self {
            Self::Folder(f) => &f.name,
            Self::Media(m) => &m.name,
        }
    }

    pub fn modified(&self) -> u64 {
        match self {
            Self::Folder(f) => f.modified,
            Self::Media(m) => m.modified,
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Self::Folder(f) => f.media_count as u64,
            Self::Media(m) => m.size,
        }
    }

    pub fn type_key(&self) -> u8 {
        match self {
            Self::Folder(_) => 0,
            Self::Media(m) if m.kind == MediaKind::Image => 1,
            Self::Media(_) => 2,
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Folder(f) => &f.path,
            Self::Media(m) => &m.path,
        }
    }
}

pub(super) fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.starts_with('.'))
        .unwrap_or(false)
}

/// A directory macOS treats as one document, such as a Photos library.
pub(crate) fn is_package(path: &Path) -> bool {
    ext_is(path, PACKAGE_EXTS)
}

pub(crate) fn is_media_path(path: &Path) -> bool {
    media_kind(path).is_some()
}

pub(super) fn media_kind(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?;
    if IMAGE_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
        Some(MediaKind::Image)
    } else if VIDEO_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
        Some(MediaKind::Video)
    } else {
        None
    }
}
