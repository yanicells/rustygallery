//! Folder structure for the sidebar tree and the recursive count walk (D51).
//! Pure filesystem reads; callers run them off the main thread.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use super::ignore::is_ignored;
use super::types::{is_hidden, is_package, media_kind, MediaKind};

/// Recursive media and video counts for one folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FolderCount {
    pub media: u32,
    pub videos: u32,
}

impl FolderCount {
    fn add(&mut self, other: FolderCount) {
        self.media += other.media;
        self.videos += other.videos;
    }
}

struct Listing {
    own: FolderCount,
    subdirs: Vec<PathBuf>,
}

fn sort_key(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// One directory: its own media counts and the subfolders a walk descends
/// into. Hidden, ignored and package folders are skipped, and directory
/// symlinks are never followed, so the tree, the walk and the grid agree.
fn list(dir: &Path, ignore: &[String]) -> Listing {
    let mut own = FolderCount::default();
    let mut subdirs = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return Listing { own, subdirs };
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_hidden(&path) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !is_ignored(name, ignore) && !is_package(&path) {
                subdirs.push(path);
            }
        } else if let Some(media) = media_kind(&path) {
            if kind.is_file() || (kind.is_symlink() && path.is_file()) {
                own.media += 1;
                if media == MediaKind::Video {
                    own.videos += 1;
                }
            }
        }
    }
    subdirs.sort_by_cached_key(|p| sort_key(p));
    Listing { own, subdirs }
}

/// The subfolders the sidebar tree shows under `dir`, sorted by name.
pub(crate) fn list_subfolders(dir: &Path, ignore: &[String]) -> Vec<PathBuf> {
    list(dir, ignore).subdirs
}

/// `dir`'s own counts (not recursive) and its subfolders, for a walk that
/// lands one subtree at a time.
pub(crate) fn own_counts(dir: &Path, ignore: &[String]) -> (FolderCount, Vec<PathBuf>) {
    let listing = list(dir, ignore);
    (listing.own, listing.subdirs)
}

/// Recursive counts for `dir` and every folder below it, pushed to `out`
/// children first. Never follows directory symlinks or enters packages.
pub(crate) fn walk_counts(
    dir: &Path,
    ignore: &[String],
    out: &mut Vec<(PathBuf, FolderCount)>,
) -> FolderCount {
    let listing = list(dir, ignore);
    let mut total = listing.own;
    for sub in &listing.subdirs {
        total.add(walk_counts(sub, ignore, out));
    }
    out.push((dir.to_path_buf(), total));
    total
}

/// Fresh counts for `dir` and its ancestors up to `root` after `dir`'s
/// contents changed. Each folder's own files are re-read; a subfolder's total
/// comes from `known` and is walked only when `known` lacks it (new, moved in,
/// or marked stale), so a change at a big root never re-walks the library.
/// Every result is also written back to `known`.
pub(crate) fn recount(
    dir: &Path,
    root: &Path,
    ignore: &[String],
    known: &mut HashMap<PathBuf, FolderCount>,
) -> Vec<(PathBuf, FolderCount)> {
    let mut out = Vec::new();
    for folder in dir.ancestors().take_while(|a| a.starts_with(root)) {
        let listing = list(folder, ignore);
        // Drop cached descendants for subfolders that were deleted or moved out.
        known.retain(|path, _| {
            !path.starts_with(folder)
                || path == folder
                || listing.subdirs.iter().any(|sub| path.starts_with(sub))
        });
        let mut total = listing.own;
        for sub in &listing.subdirs {
            let count = match known.get(sub) {
                Some(&count) => count,
                None => {
                    let start = out.len();
                    let count = walk_counts(sub, ignore, &mut out);
                    known.extend(out[start..].iter().cloned());
                    count
                }
            };
            total.add(count);
        }
        known.insert(folder.to_path_buf(), total);
        out.push((folder.to_path_buf(), total));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rusty-tree-{}-{id}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("Japan/Kyoto/Temples")).unwrap();
        fs::create_dir_all(dir.join("Japan/Nara")).unwrap();
        fs::create_dir_all(dir.join("Album.photoslibrary/originals")).unwrap();
        fs::create_dir_all(dir.join(".hidden")).unwrap();
        for f in [
            "a.jpg",
            "Japan/b.jpg",
            "Japan/c.mov",
            "Japan/Kyoto/d.jpg",
            "Japan/Kyoto/Temples/e.mp4",
            "Japan/Nara/notes.txt",
            "Album.photoslibrary/originals/x.jpg",
            ".hidden/y.jpg",
        ] {
            fs::write(dir.join(f), []).unwrap();
        }
        dir
    }

    #[test]
    fn walk_counts_are_recursive_and_skip_packages_and_hidden_folders() {
        let dir = tree();
        let mut out = Vec::new();
        let total = walk_counts(&dir, &[], &mut out);
        assert_eq!(
            total,
            FolderCount {
                media: 5,
                videos: 2
            }
        );
        let get = |p: &str| out.iter().find(|(path, _)| path == &dir.join(p)).unwrap().1;
        assert_eq!(
            get("Japan"),
            FolderCount {
                media: 4,
                videos: 2
            }
        );
        assert_eq!(
            get("Japan/Kyoto"),
            FolderCount {
                media: 2,
                videos: 1
            }
        );
        assert_eq!(get("Japan/Nara"), FolderCount::default());
        assert!(!out
            .iter()
            .any(|(p, _)| p.starts_with(dir.join("Album.photoslibrary"))));
        assert_eq!(out.last().unwrap().0, dir, "the root lands last");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recount_rereads_only_the_changed_folder_and_its_ancestors() {
        let dir = tree();
        let mut known: HashMap<_, _> = {
            let mut out = Vec::new();
            walk_counts(&dir, &[], &mut out);
            out.into_iter().collect()
        };
        // Nara's cached count is deliberately wrong: a recount of Kyoto must
        // reuse it, not walk Nara again.
        let nara = dir.join("Japan/Nara");
        known.insert(
            nara.clone(),
            FolderCount {
                media: 7,
                videos: 0,
            },
        );
        fs::write(dir.join("Japan/Kyoto/f.jpg"), []).unwrap();

        let out = recount(&dir.join("Japan/Kyoto"), &dir, &[], &mut known);
        let paths: Vec<_> = out.iter().map(|(p, _)| p.clone()).collect();
        assert_eq!(
            paths,
            [dir.join("Japan/Kyoto"), dir.join("Japan"), dir.clone()]
        );
        assert_eq!(known[&dir.join("Japan/Kyoto")].media, 3);
        assert_eq!(
            known[&dir.join("Japan")].media,
            5 + 7,
            "Nara came from the cache"
        );
        assert_eq!(known[&dir].media, 6 + 7);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recount_walks_a_subfolder_it_has_not_seen() {
        let dir = tree();
        let mut known = HashMap::new();
        fs::create_dir_all(dir.join("Japan/Osaka/Night")).unwrap();
        fs::write(dir.join("Japan/Osaka/Night/g.mov"), []).unwrap();
        known.insert(
            dir.join("Japan/Kyoto"),
            FolderCount {
                media: 2,
                videos: 1,
            },
        );
        known.insert(dir.join("Japan/Nara"), FolderCount::default());

        recount(&dir.join("Japan"), &dir, &[], &mut known);
        assert_eq!(
            known[&dir.join("Japan/Osaka/Night")],
            FolderCount {
                media: 1,
                videos: 1
            }
        );
        assert_eq!(
            known[&dir.join("Japan")],
            FolderCount {
                media: 5,
                videos: 3
            }
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn subfolders_are_sorted_and_exclude_packages() {
        let dir = tree();
        let names: Vec<_> = list_subfolders(&dir.join("Japan"), &[])
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["Kyoto", "Nara"]);
        assert_eq!(list_subfolders(&dir, &[]).len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recount_prunes_removed_subfolders_from_known() {
        let dir = tree();
        let mut known: HashMap<_, _> = {
            let mut out = Vec::new();
            walk_counts(&dir, &[], &mut out);
            out.into_iter().collect()
        };
        let kyoto = dir.join("Japan/Kyoto");
        let temples = dir.join("Japan/Kyoto/Temples");
        assert!(known.contains_key(&kyoto));
        assert!(known.contains_key(&temples));

        fs::remove_dir_all(&kyoto).unwrap();
        recount(&dir.join("Japan"), &dir, &[], &mut known);
        assert!(!known.contains_key(&kyoto));
        assert!(!known.contains_key(&temples));
        assert_eq!(
            known[&dir.join("Japan")],
            FolderCount {
                media: 2,
                videos: 1
            }
        );
        assert_eq!(
            known[&dir],
            FolderCount {
                media: 3,
                videos: 1
            }
        );
        let _ = fs::remove_dir_all(dir);
    }
}
