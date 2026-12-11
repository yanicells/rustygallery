//! Recursive counts (D51): one background walk per library root, landing one
//! top-level subtree at a time, cached on disk so a later launch shows the
//! last numbers at once. Until a count lands the UI shows "…". After a file
//! change only the changed folders and their ancestors are recounted.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

use gpui::{AppContext, Context};

use crate::gallery::Gallery;
use crate::media::{own_counts, recount, walk_counts, Entry, FolderCount};
use crate::prefs::Prefs;

#[derive(Default)]
pub(crate) struct Counts {
    map: HashMap<PathBuf, FolderCount>,
    /// Roots walked (or walking) this session; each is walked once.
    walked: HashSet<PathBuf>,
    /// Roots whose walk finished, so their cache can be rewritten.
    complete: HashSet<PathBuf>,
    /// Folders waiting for a recount once the current listing lands.
    queued: Vec<PathBuf>,
    /// Folders whose cached count is known to be wrong, re-walked on recount.
    stale: HashSet<PathBuf>,
    /// The open folder's subfolders and their own media counts before a
    /// reload, to spot which of them changed.
    before: Option<(PathBuf, HashMap<PathBuf, usize>)>,
    /// One recount runs at a time, so results land in order.
    recounting: bool,
}

impl Counts {
    pub fn get(&self, path: &Path) -> Option<FolderCount> {
        self.map.get(path).copied()
    }

    fn merge(&mut self, entries: impl IntoIterator<Item = (PathBuf, FolderCount)>) {
        self.map.extend(entries);
    }

    /// Recount `dir` after its contents changed.
    pub fn queue(&mut self, dir: PathBuf) {
        if !self.queued.contains(&dir) {
            self.queued.push(dir);
        }
    }

    /// Remember the subfolders of `folder` as listed before it reloads.
    pub fn note_before_reload(&mut self, folder: &Path, entries: &[Entry]) {
        self.before = Some((folder.to_path_buf(), own_media(entries).collect()));
    }

    /// After `folder` reloads, mark subfolders whose own media changed (or
    /// that are new) stale, so their subtree is walked again.
    pub fn compare_after_reload(&mut self, folder: &Path, entries: &[Entry]) {
        let Some((before_folder, before)) = self.before.take() else {
            return;
        };
        if before_folder == folder {
            let after: Vec<_> = own_media(entries).collect();
            self.stale.extend(changed_subfolders(&before, &after));
        }
    }
}

/// Each subfolder tile's path and own media count.
fn own_media(entries: &[Entry]) -> impl Iterator<Item = (PathBuf, usize)> + '_ {
    entries.iter().filter_map(|e| match e {
        Entry::Folder(f) if !f.package => Some((f.path.clone(), f.media_count)),
        _ => None,
    })
}

/// Subfolders that are new or whose own media count changed.
fn changed_subfolders(
    before: &HashMap<PathBuf, usize>,
    after: &[(PathBuf, usize)],
) -> Vec<PathBuf> {
    after
        .iter()
        .filter(|(path, count)| before.get(path) != Some(count))
        .map(|(path, _)| path.clone())
        .collect()
}

impl Gallery {
    /// Whether a walk of `root` is still wanted: it is the library or the visit.
    fn counts_wanted(&self, root: &Path) -> bool {
        self.root == root || self.browse.visit.as_deref() == Some(root)
    }

    /// Start the count walk for `root` unless this session already has.
    /// Callers start it once the open folder is listed, never before (D51).
    pub(crate) fn ensure_counts(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if !self.browse.counts.walked.insert(root.clone()) {
            return;
        }
        let ignore = self.prefs.ignore.clone();
        cx.spawn(async move |this, cx| {
            let cache_root = root.clone();
            let cached = cx
                .background_spawn(async move { load_cache(&cache_root) })
                .await;
            if !cached.is_empty() {
                this.update(cx, |this, cx| {
                    this.browse.counts.merge(cached);
                    cx.notify();
                })
                .ok();
            }

            let (dir, ig) = (root.clone(), ignore.clone());
            let (mut total, subdirs) = cx
                .background_spawn(async move { own_counts(&dir, &ig) })
                .await;
            let mut all = Vec::new();
            for sub in subdirs {
                let ig = ignore.clone();
                let (sub_total, entries) = cx
                    .background_spawn(async move {
                        let mut out = Vec::new();
                        let total = walk_counts(&sub, &ig, &mut out);
                        (total, out)
                    })
                    .await;
                total.media += sub_total.media;
                total.videos += sub_total.videos;
                all.extend(entries.iter().cloned());
                // Stop once another library replaced this one; it walks
                // again when it comes back.
                let wanted = this
                    .update(cx, |this, cx| {
                        if !this.counts_wanted(&root) {
                            this.browse.counts.walked.remove(&root);
                            return false;
                        }
                        this.browse.counts.merge(entries);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !wanted {
                    return;
                }
            }
            all.push((root.clone(), total));
            this.update(cx, |this, cx| {
                this.browse.counts.merge([(root.clone(), total)]);
                this.browse.counts.complete.insert(root.clone());
                cx.notify();
            })
            .ok();
            cx.background_spawn(async move { save_cache(&root, &all) })
                .await;
        })
        .detach();
    }

    /// Recount the queued folders and their ancestors, one batch at a time.
    pub(crate) fn flush_recounts(&mut self, cx: &mut Context<Self>) {
        let counts = &mut self.browse.counts;
        if counts.recounting || counts.queued.is_empty() {
            return;
        }
        // Each folder is recounted under the deepest walked root holding it.
        let jobs: Vec<(PathBuf, PathBuf)> = std::mem::take(&mut counts.queued)
            .into_iter()
            .filter_map(|dir| {
                let root = counts
                    .walked
                    .iter()
                    .filter(|r| dir.starts_with(r))
                    .max_by_key(|r| r.components().count())?;
                Some((dir, root.clone()))
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        let stale = std::mem::take(&mut counts.stale);
        let mut known: HashMap<PathBuf, FolderCount> = counts
            .map
            .iter()
            .filter(|(path, _)| {
                !stale.contains(*path) && jobs.iter().any(|(_, root)| path.starts_with(root))
            })
            .map(|(path, count)| (path.clone(), *count))
            .collect();
        counts.recounting = true;
        let ignore = self.prefs.ignore.clone();
        cx.spawn(async move |this, cx| {
            let (fresh, roots) = cx
                .background_spawn(async move {
                    let mut fresh = Vec::new();
                    let mut roots = Vec::new();
                    for (dir, root) in jobs {
                        fresh.extend(recount(&dir, &root, &ignore, &mut known));
                        if !roots.contains(&root) {
                            roots.push(root);
                        }
                    }
                    (fresh, roots)
                })
                .await;
            this.update(cx, |this, cx| {
                let counts = &mut this.browse.counts;
                counts.merge(fresh);
                counts.recounting = false;
                for root in roots.into_iter().filter(|r| counts.complete.contains(r)) {
                    let entries: Vec<_> = counts
                        .map
                        .iter()
                        .filter(|(path, _)| path.starts_with(&root))
                        .map(|(path, count)| (path.clone(), *count))
                        .collect();
                    cx.background_spawn(async move { save_cache(&root, &entries) })
                        .detach();
                }
                cx.notify();
                this.flush_recounts(cx);
            })
            .ok();
        })
        .detach();
    }
}

/// FNV-1a: a file name that stays the same across Rust releases.
fn stable_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn cache_path(root: &Path) -> PathBuf {
    let hash = stable_hash(root.as_os_str().as_encoded_bytes());
    Prefs::support_dir()
        .join("counts")
        .join(format!("{hash:016x}.txt"))
}

/// The last-known recursive total for a library, read from the first line of
/// its cache; the library switcher uses it and never walks (D6).
pub(crate) fn cached_total(root: &Path) -> Option<FolderCount> {
    let file = fs::File::open(cache_path(root)).ok()?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).ok()?;
    let (path, count) = parse_line(line.trim_end())?;
    (path == root).then_some(count)
}

fn load_cache(root: &Path) -> Vec<(PathBuf, FolderCount)> {
    fs::read_to_string(cache_path(root))
        .map(|text| parse(&text, root))
        .unwrap_or_default()
}

fn save_cache(root: &Path, entries: &[(PathBuf, FolderCount)]) {
    let path = cache_path(root);
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, serialize(root, entries));
}

/// One line per folder, `media<TAB>videos<TAB>path`, the root first. A path
/// with a newline can't be one line, so it is left out (and counted again).
fn serialize(root: &Path, entries: &[(PathBuf, FolderCount)]) -> String {
    let mut lines: Vec<_> = entries
        .iter()
        .filter(|(path, _)| !path.as_os_str().as_encoded_bytes().contains(&b'\n'))
        .collect();
    lines.sort_by_key(|(path, _)| path != root);
    let mut out = String::new();
    for (path, count) in lines {
        out.push_str(&format!(
            "{}\t{}\t{}\n",
            count.media,
            count.videos,
            path.display()
        ));
    }
    out
}

fn parse_line(line: &str) -> Option<(PathBuf, FolderCount)> {
    let mut parts = line.splitn(3, '\t');
    let media = parts.next()?.parse().ok()?;
    let videos = parts.next()?.parse().ok()?;
    Some((PathBuf::from(parts.next()?), FolderCount { media, videos }))
}

/// Entries for folders inside `root`; a stale or foreign line is dropped.
fn parse(text: &str, root: &Path) -> Vec<(PathBuf, FolderCount)> {
    text.lines()
        .filter_map(parse_line)
        .filter(|(path, _)| path.starts_with(root))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_round_trips_with_the_root_first() {
        let root = Path::new("/Trips");
        let entries = vec![
            (
                PathBuf::from("/Trips/Japan\tTab"),
                FolderCount {
                    media: 214,
                    videos: 41,
                },
            ),
            (PathBuf::from("/Trips/Bad\nName"), FolderCount::default()),
            (
                root.to_path_buf(),
                FolderCount {
                    media: 1204,
                    videos: 90,
                },
            ),
        ];
        let text = serialize(root, &entries);
        assert!(text.starts_with("1204\t90\t/Trips\n"));
        let back = parse(&text, root);
        assert_eq!(back.len(), 2, "the newline path is dropped");
        assert!(back.contains(&entries[0]));
        assert!(parse(&text, Path::new("/Other")).is_empty());
    }

    #[test]
    fn cache_names_are_stable() {
        assert_eq!(stable_hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(stable_hash(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn a_reload_marks_only_changed_or_new_subfolders_stale() {
        let before: HashMap<_, _> = [("/Trips/Japan".into(), 4), ("/Trips/Nara".into(), 2)].into();
        let after = [
            ("/Trips/Japan".into(), 4),
            ("/Trips/Nara".into(), 3),
            ("/Trips/Oslo".into(), 0),
        ];
        assert_eq!(
            changed_subfolders(&before, &after),
            [PathBuf::from("/Trips/Nara"), "/Trips/Oslo".into()]
        );
    }
}
