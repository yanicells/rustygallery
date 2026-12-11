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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SubfolderSnap {
    media_count: usize,
    modified: u64,
}

#[derive(Default)]
pub(crate) struct Counts {
    map: HashMap<PathBuf, FolderCount>,
    /// Roots walked (or walking) this session; each is walked once.
    walked: HashSet<PathBuf>,
    /// Roots whose walk finished, so their cache can be rewritten.
    complete: HashSet<PathBuf>,
    /// Folders waiting for a recount once the current listing lands.
    queued: Vec<PathBuf>,
    /// The open folder's subfolders before a reload, to spot which changed.
    before: Option<(PathBuf, HashMap<PathBuf, SubfolderSnap>)>,
    /// One recount runs at a time, so results land in order.
    recounting: bool,
    /// Incremented whenever a recount lands, so an in-flight full walk won't
    /// overwrite fresher numbers at the end.
    recount_gen: u64,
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
        self.before = Some((folder.to_path_buf(), own_subfolders(entries).collect()));
    }

    /// After `folder` reloads, prune removed subfolders and queue any new or
    /// changed ones so they recount shallowly without re-walking unchanged
    /// nested subtrees.
    pub fn compare_after_reload(&mut self, folder: &Path, entries: &[Entry]) {
        let Some((before_folder, before)) = self.before.take() else {
            return;
        };
        if before_folder != folder {
            return;
        }
        let after: Vec<_> = own_subfolders(entries).collect();
        for removed in removed_subfolders(&before, &after) {
            self.map.retain(|path, _| !path.starts_with(&removed));
        }
        for changed in changed_subfolders(&before, &after) {
            self.queue(changed);
        }
    }
}

/// Each subfolder tile's path, immediate media count and modified timestamp.
fn own_subfolders(entries: &[Entry]) -> impl Iterator<Item = (PathBuf, SubfolderSnap)> + '_ {
    entries.iter().filter_map(|e| match e {
        Entry::Folder(f) if !f.package => Some((
            f.path.clone(),
            SubfolderSnap {
                media_count: f.media_count,
                modified: f.modified,
            },
        )),
        _ => None,
    })
}

/// Subfolders that are new or whose immediate media count or mtime changed.
fn changed_subfolders(
    before: &HashMap<PathBuf, SubfolderSnap>,
    after: &[(PathBuf, SubfolderSnap)],
) -> Vec<PathBuf> {
    after
        .iter()
        .filter(|(path, snap)| before.get(path) != Some(snap))
        .map(|(path, _)| path.clone())
        .collect()
}

/// Subfolders that existed before the reload and are gone after.
fn removed_subfolders(
    before: &HashMap<PathBuf, SubfolderSnap>,
    after: &[(PathBuf, SubfolderSnap)],
) -> Vec<PathBuf> {
    before
        .keys()
        .filter(|path| !after.iter().any(|(after_path, _)| after_path == *path))
        .cloned()
        .collect()
}

/// Pair each queued folder with its deepest walked root, ordered deepest
/// first so children recount before parents and redundant ancestors under the
/// same root are skipped.
fn plan_recount_jobs(queued: Vec<PathBuf>, walked: &HashSet<PathBuf>) -> Vec<(PathBuf, PathBuf)> {
    let mut jobs: Vec<(PathBuf, PathBuf)> = queued
        .into_iter()
        .filter_map(|dir| {
            let root = walked
                .iter()
                .filter(|r| dir.starts_with(r))
                .max_by_key(|r| r.components().count())?;
            Some((dir, root.clone()))
        })
        .collect();
    jobs.sort_by(|(a, _), (b, _)| {
        b.components()
            .count()
            .cmp(&a.components().count())
            .then_with(|| a.cmp(b))
    });
    let mut planned: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(jobs.len());
    for (dir, root) in jobs {
        let covered = planned
            .iter()
            .any(|(deeper, deeper_root)| deeper_root == &root && deeper.starts_with(&dir));
        if !covered {
            planned.push((dir, root));
        }
    }
    planned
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
        let start_gen = self.browse.counts.recount_gen;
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
            let should_save = this
                .update(cx, |this, cx| {
                    if !this.counts_wanted(&root) {
                        this.browse.counts.walked.remove(&root);
                        return false;
                    }
                    this.browse.counts.complete.insert(root.clone());
                    if this.browse.counts.recount_gen == start_gen {
                        this.browse.counts.merge([(root.clone(), total)]);
                        cx.notify();
                        true
                    } else {
                        // A recount ran mid-walk; recompute the root from the
                        // fresh map and let flush_recounts write the cache.
                        this.browse.counts.queue(root.clone());
                        this.flush_recounts(cx);
                        false
                    }
                })
                .unwrap_or(false);
            if should_save {
                cx.background_spawn(async move { save_cache(&root, &all) })
                    .await;
            }
        })
        .detach();
    }

    /// Recount the queued folders and their ancestors, one batch at a time.
    pub(crate) fn flush_recounts(&mut self, cx: &mut Context<Self>) {
        let counts = &mut self.browse.counts;
        if counts.recounting || counts.queued.is_empty() {
            return;
        }
        let jobs = plan_recount_jobs(std::mem::take(&mut counts.queued), &counts.walked);
        if jobs.is_empty() {
            return;
        }
        let mut known: HashMap<PathBuf, FolderCount> = counts
            .map
            .iter()
            .filter(|(path, _)| jobs.iter().any(|(_, root)| path.starts_with(root)))
            .map(|(path, count)| (path.clone(), *count))
            .collect();
        counts.recounting = true;
        let ignore = self.prefs.ignore.clone();
        cx.spawn(async move |this, cx| {
            let (fresh, removed, roots) = cx
                .background_spawn(async move {
                    let start_keys: Vec<PathBuf> = known.keys().cloned().collect();
                    let mut fresh = Vec::new();
                    let mut roots = Vec::new();
                    for (dir, root) in jobs {
                        fresh.extend(recount(&dir, &root, &ignore, &mut known));
                        if !roots.contains(&root) {
                            roots.push(root);
                        }
                    }
                    let removed: Vec<PathBuf> = start_keys
                        .into_iter()
                        .filter(|k| !known.contains_key(k))
                        .collect();
                    (fresh, removed, roots)
                })
                .await;
            this.update(cx, |this, cx| {
                let counts = &mut this.browse.counts;
                for path in removed {
                    counts.map.remove(&path);
                }
                counts.merge(fresh);
                counts.recount_gen += 1;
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
    fn a_reload_spots_new_removed_and_modified_subfolders() {
        let snap = |media_count, modified| SubfolderSnap {
            media_count,
            modified,
        };
        let before: HashMap<_, _> = [
            ("/Trips/Japan".into(), snap(4, 100)),
            ("/Trips/Nara".into(), snap(2, 100)),
            ("/Trips/Old".into(), snap(5, 100)),
        ]
        .into();
        let after = [
            // Same count, newer mtime (e.g. a nested subfolder was added or removed).
            ("/Trips/Japan".into(), snap(4, 200)),
            ("/Trips/Nara".into(), snap(2, 100)),
            ("/Trips/Oslo".into(), snap(0, 300)),
        ];
        assert_eq!(
            changed_subfolders(&before, &after),
            [PathBuf::from("/Trips/Japan"), "/Trips/Oslo".into()]
        );
        assert_eq!(
            removed_subfolders(&before, &after),
            [PathBuf::from("/Trips/Old")]
        );
    }

    #[test]
    fn recount_jobs_run_deepest_first_and_skip_covered_ancestors() {
        let walked: HashSet<PathBuf> = ["/Trips".into(), "/Family".into()].into();
        let jobs = plan_recount_jobs(
            vec![
                "/Trips".into(),
                "/Trips/Japan".into(),
                "/Trips/Japan/Kyoto".into(),
                "/Trips/Iceland".into(),
                "/Family/2024".into(),
                "/Outside/Other".into(),
            ],
            &walked,
        );
        assert_eq!(
            jobs,
            [
                ("/Trips/Japan/Kyoto".into(), "/Trips".into()),
                ("/Family/2024".into(), "/Family".into()),
                ("/Trips/Iceland".into(), "/Trips".into()),
            ]
        );
    }
}
