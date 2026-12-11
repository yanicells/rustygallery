use std::{
    cmp::Ordering,
    fs::{self, Metadata},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use super::ignore::is_ignored;
use super::types::{is_hidden, is_package, media_kind, Entry, FolderItem, MediaItem, MediaKind};

fn folder_name(path: &Path) -> Option<&str> {
    path.file_name().and_then(|n| n.to_str())
}

fn skip_dir(path: &Path, extra: &[String]) -> bool {
    is_hidden(path) || folder_name(path).is_some_and(|n| is_ignored(n, extra))
}

fn stats(metadata: &Metadata) -> (u64, u64) {
    let modified = metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (modified, metadata.len())
}

/// Visit an unsorted listing without constructing UI entries. Directory symlinks
/// are never followed, matching `tree.rs` so the grid, tree and counts agree.
/// File symlinks work.
fn visit_listing(
    root: &Path,
    flat: bool,
    extra_ignore: &[String],
    mut visit: impl FnMut(PathBuf, Metadata, Option<MediaKind>),
) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_hidden(&path) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                let Ok(metadata) = fs::metadata(&path) else {
                    continue;
                };
                if metadata.is_file() {
                    if let Some(kind) = media_kind(&path) {
                        visit(path, metadata, Some(kind));
                    }
                }
            } else if kind.is_dir() {
                if skip_dir(&path, extra_ignore) || (flat && is_package(&path)) {
                    continue;
                }
                if flat {
                    stack.push(path);
                } else if let Ok(metadata) = entry.metadata() {
                    visit(path, metadata, None);
                }
            } else if kind.is_file() {
                if let Some(kind) = media_kind(&path) {
                    if let Ok(metadata) = entry.metadata() {
                        visit(path, metadata, Some(kind));
                    }
                }
            }
        }
    }
}

/// Current-directory listing: subfolders first, then media in this folder only.
pub fn scan_browse(dir: &Path, extra_ignore: &[String]) -> Vec<Entry> {
    let mut folders = Vec::new();
    let mut media = Vec::new();
    visit_listing(dir, false, extra_ignore, |path, metadata, kind| {
        let (modified, size) = stats(&metadata);
        let name = folder_name(&path).unwrap_or("untitled").to_string();
        if let Some(kind) = kind {
            media.push(MediaItem {
                path,
                name: name.into(),
                kind,
                modified,
                size,
            });
        } else if is_package(&path) {
            folders.push(FolderItem {
                path,
                name: name.into(),
                media_count: 0,
                modified,
                mosaic: Vec::new(),
                package: true,
            });
        } else {
            let peek = peek_folder(&path, extra_ignore);
            folders.push(FolderItem {
                path,
                name: name.into(),
                media_count: peek.media_count,
                modified,
                mosaic: peek.mosaic,
                package: false,
            });
        }
    });
    folders.sort_by_key(|a| a.name.to_lowercase());
    media.sort_by_key(|a| a.name.to_lowercase());
    folders
        .into_iter()
        .map(Entry::Folder)
        .chain(media.into_iter().map(Entry::Media))
        .collect()
}

const MOSAIC: usize = 4;
/// Subfolders read to top up a mosaic, so a folder of many near-empty
/// subfolders can't fan the listing out before first paint.
const MOSAIC_SUBFOLDERS: usize = 8;

struct FolderPeek {
    media_count: usize,
    mosaic: Vec<PathBuf>,
}

/// The folder's own media count, plus up to four mosaic paths: its own media
/// by name (photos before videos), topped up from its first subfolders.
fn peek_folder(dir: &Path, extra_ignore: &[String]) -> FolderPeek {
    let (media_count, mut mosaic, subdirs) = scan_dir_for_mosaic(dir, extra_ignore, MOSAIC, true);
    for sub in subdirs.into_iter().take(MOSAIC_SUBFOLDERS) {
        if mosaic.len() >= MOSAIC {
            break;
        }
        let need = MOSAIC - mosaic.len();
        let (_, sub_mosaic, _) = scan_dir_for_mosaic(&sub, extra_ignore, need, false);
        mosaic.extend(sub_mosaic);
    }
    FolderPeek {
        media_count,
        mosaic,
    }
}

fn cmp_name_against_lower(name: &str, lower: &str) -> Ordering {
    if name.is_ascii() && lower.is_ascii() {
        name.bytes()
            .map(|b| b.to_ascii_lowercase())
            .cmp(lower.bytes())
    } else {
        name.to_lowercase().as_str().cmp(lower)
    }
}

/// Keeps only the first `limit` mosaic entries (photos before videos, then
/// lowercase name) so peeking a large folder never allocates or sorts every file.
struct TopMosaic {
    limit: usize,
    items: Vec<(bool, String, PathBuf)>,
}

impl TopMosaic {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            items: Vec::with_capacity(limit),
        }
    }

    fn consider(&mut self, is_video: bool, name: &str, path: impl FnOnce() -> PathBuf) {
        if self.limit == 0 {
            return;
        }
        if let Some((last_video, last_lower, _)) = (self.items.len() == self.limit)
            .then(|| self.items.last())
            .flatten()
        {
            let ord = is_video
                .cmp(last_video)
                .then_with(|| cmp_name_against_lower(name, last_lower));
            if ord != Ordering::Less {
                return;
            }
        }
        let lower = name.to_lowercase();
        let pos = self
            .items
            .iter()
            .position(|(v, n, _)| (is_video, lower.as_str()) < (*v, n.as_str()))
            .unwrap_or(self.items.len());
        if pos < self.limit {
            if self.items.len() == self.limit {
                self.items.pop();
            }
            self.items.insert(pos, (is_video, lower, path()));
        }
    }

    fn into_paths(self) -> Vec<PathBuf> {
        self.items.into_iter().map(|(_, _, path)| path).collect()
    }
}

/// One directory's immediate media count, up to `limit` mosaic paths, and
/// optionally its browseable subfolders sorted by name.
fn scan_dir_for_mosaic(
    dir: &Path,
    extra_ignore: &[String],
    limit: usize,
    collect_subdirs: bool,
) -> (usize, Vec<PathBuf>, Vec<PathBuf>) {
    let mut media_count = 0;
    let mut top = TopMosaic::new(limit);
    let mut subdirs = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, Vec::new(), subdirs);
    };
    for entry in entries.flatten() {
        let name_os = entry.file_name();
        let name_path = Path::new(&name_os);
        if is_hidden(name_path) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if collect_subdirs {
                let path = entry.path();
                if !skip_dir(&path, extra_ignore) && !is_package(&path) {
                    subdirs.push(path);
                }
            }
        } else if let Some(kind_media) = media_kind(name_path) {
            if kind.is_file() || (kind.is_symlink() && entry.path().is_file()) {
                media_count += 1;
                let name = name_os.to_str().unwrap_or("");
                top.consider(kind_media == MediaKind::Video, name, || entry.path());
            }
        }
    }
    subdirs.sort_by_cached_key(|p| folder_name(p).unwrap_or("").to_lowercase());
    (media_count, top.into_paths(), subdirs)
}

fn count_immediate_media(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            if is_hidden(&path) || media_kind(&path).is_none() {
                return false;
            }
            entry
                .file_type()
                .is_ok_and(|kind| kind.is_file() || (kind.is_symlink() && path.is_file()))
        })
        .count()
}

/// Flattened recursive media-only listing (no directory symlink traversal).
pub fn scan_folder_recursive(root: &Path, extra_ignore: &[String]) -> Vec<Entry> {
    let mut media = Vec::new();
    visit_listing(root, true, extra_ignore, |path, metadata, kind| {
        let Some(kind) = kind else { return };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let (modified, size) = stats(&metadata);
        media.push(MediaItem {
            path,
            name: rel.into(),
            kind,
            modified,
            size,
        });
    });
    media.sort_by_key(|a| a.name.to_lowercase());
    media.into_iter().map(Entry::Media).collect()
}

// Combining per-entry hashes makes stamps independent of read_dir order without
// sorting paths or building names, entry vectors, or folder tile data each poll.
#[derive(Default)]
struct ListingStamp {
    count: u64,
    xor: u64,
    sum: u64,
}

impl ListingStamp {
    fn add(&mut self, path: &Path, modified: u64, size: u64) {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (path, modified, size).hash(&mut hasher);
        let hash = hasher.finish();
        self.count += 1;
        self.xor ^= hash;
        self.sum = self.sum.wrapping_add(hash);
    }

    fn finish(self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (self.count, self.xor, self.sum).hash(&mut hasher);
        hasher.finish()
    }
}

pub fn listing_stamp(dir: &Path, flat: bool, extra_ignore: &[String]) -> u64 {
    let mut stamp = ListingStamp::default();
    visit_listing(dir, flat, extra_ignore, |path, metadata, kind| {
        let (modified, size) = stats(&metadata);
        let size = if kind.is_none() && !is_package(&path) {
            count_immediate_media(&path) as u64
        } else if kind.is_none() {
            0
        } else {
            size
        };
        stamp.add(&path, modified, size);
    });
    stamp.finish()
}

pub(crate) fn stamp_entries(entries: &[Entry]) -> u64 {
    let mut stamp = ListingStamp::default();
    for entry in entries {
        stamp.add(entry.path(), entry.modified(), entry.size());
    }
    stamp.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_tree() -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rusty-scan-count-{}-{id}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("empty")).unwrap();
        fs::create_dir_all(dir.join("pics")).unwrap();
        fs::create_dir_all(dir.join("node_modules/nested")).unwrap();
        fs::write(dir.join("pics/a.jpg"), []).unwrap();
        fs::write(dir.join("pics/b.png"), []).unwrap();
        fs::write(dir.join("pics/notes.txt"), []).unwrap();
        fs::write(dir.join("node_modules/nested/skip.jpg"), []).unwrap();
        dir
    }

    #[test]
    fn folder_tiles_count_immediate_media_only() {
        let dir = temp_tree();
        let ignore = crate::media::default_ignore_list();
        let entries = scan_browse(&dir, &ignore);
        let counts: Vec<(String, usize)> = entries
            .into_iter()
            .filter_map(|e| match e {
                Entry::Folder(f) => Some((f.name.to_string(), f.media_count)),
                Entry::Media(_) => None,
            })
            .collect();
        assert!(counts.contains(&("empty".into(), 0)));
        assert!(counts.contains(&("pics".into(), 2)));
        assert!(!counts.iter().any(|(n, _)| n == "node_modules"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recursive_scan_skips_ignored_trees() {
        let dir = temp_tree();
        let ignore = crate::media::default_ignore_list();
        let entries = scan_folder_recursive(&dir, &ignore);
        assert_eq!(entries.len(), 2);
        let mut only_pics = ignore;
        only_pics.push("pics".into());
        let noisy = scan_folder_recursive(&dir, &only_pics);
        assert!(noisy.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unsorted_poll_stamp_matches_listing_and_detects_media_changes() {
        let dir = temp_tree();
        let ignore = crate::media::default_ignore_list();
        for flat in [false, true] {
            let mut entries = if flat {
                scan_folder_recursive(&dir, &ignore)
            } else {
                scan_browse(&dir, &ignore)
            };
            let original = listing_stamp(&dir, flat, &ignore);
            assert_eq!(original, stamp_entries(&entries));
            entries.reverse();
            assert_eq!(original, stamp_entries(&entries));
            fs::write(dir.join("new.jpg"), b"photo").unwrap();
            assert_ne!(original, listing_stamp(&dir, flat, &ignore));
            fs::remove_file(dir.join("new.jpg")).unwrap();
        }
        let before = listing_stamp(&dir, false, &ignore);
        fs::write(dir.join("pics/c.jpg"), []).unwrap();
        assert_ne!(before, listing_stamp(&dir, false, &ignore));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn recursive_scan_skips_directory_symlink_cycles_and_keeps_media_symlinks() {
        use std::os::unix::fs::symlink;

        let dir = temp_tree();
        symlink(&dir, dir.join("pics/back-to-root")).unwrap();
        symlink(dir.join("pics/a.jpg"), dir.join("linked.jpg")).unwrap();
        symlink(dir.join("missing.jpg"), dir.join("broken.jpg")).unwrap();
        let ignore = crate::media::default_ignore_list();
        let entries = scan_folder_recursive(&dir, &ignore);
        assert_eq!(entries.len(), 3);
        assert!(entries
            .iter()
            .any(|entry| entry.path() == dir.join("linked.jpg")));
        assert_eq!(listing_stamp(&dir, true, &ignore), stamp_entries(&entries));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn browse_listing_skips_directory_symlinks_like_tree_and_counts() {
        use std::os::unix::fs::symlink;

        let dir = temp_tree();
        symlink(dir.join("pics"), dir.join("linked-dir")).unwrap();
        symlink(dir.join("pics/a.jpg"), dir.join("linked.jpg")).unwrap();
        let ignore = crate::media::default_ignore_list();

        let entries = scan_browse(&dir, &ignore);
        let folders: Vec<_> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Folder(f) => Some(f.path.clone()),
                Entry::Media(_) => None,
            })
            .collect();
        assert!(!folders.contains(&dir.join("linked-dir")));
        assert_eq!(folders, crate::media::list_subfolders(&dir, &ignore));
        assert!(entries.iter().any(|e| e.path() == dir.join("linked.jpg")));
        assert_eq!(listing_stamp(&dir, false, &ignore), stamp_entries(&entries));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn mosaic_prefers_photos_by_name_and_tops_up_from_subfolders() {
        let dir = temp_tree();
        fs::create_dir_all(dir.join("album/sub")).unwrap();
        for f in [
            "album/z.jpg",
            "album/A.mov",
            "album/b.jpg",
            "album/sub/d.jpg",
            "album/sub/c.jpg",
            "album/sub/e.mov",
        ] {
            fs::write(dir.join(f), []).unwrap();
        }
        let peek = peek_folder(&dir.join("album"), &[]);
        let names: Vec<_> = peek
            .mosaic
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(peek.media_count, 3);
        assert_eq!(names, ["b.jpg", "z.jpg", "A.mov", "c.jpg"]);
        let _ = fs::remove_dir_all(dir);
    }
}
