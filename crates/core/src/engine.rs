//! The engine: turns watcher signals into new items, after the settle delay.
//!
//! It never reads the clock itself; callers pass the time in, so it can be
//! tested without waiting.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::roots::{NewItem, Roots};
use crate::scan::find_new;
use crate::walk::ReadError;
use crate::watch::Signal;

/// Something the engine has to tell.
#[derive(Debug)]
pub enum Notice {
    /// A new entry, reported once until it is removed.
    New(NewItem),
    /// A folder below a root that a scan could not read.
    Unreadable(ReadError),
    /// A root that could not be scanned at all.
    ScanFailed { root: usize, error: ReadError },
    /// The watcher failed.
    WatchFailed(notify::Error),
}

pub struct Engine {
    roots: Roots,
    settle: Duration,
    /// Paths that changed, and when they will have settled.
    settling: HashMap<PathBuf, Instant>,
    /// Items already reported, so each is reported once.
    reported: HashSet<NewItem>,
}

impl Engine {
    pub fn new(roots: Roots, settle: Duration) -> Self {
        Self {
            roots,
            settle,
            settling: HashMap::new(),
            reported: HashSet::new(),
        }
    }

    pub fn roots(&self) -> &Roots {
        &self.roots
    }

    /// Scans every root, as at startup.
    pub fn scan_all(&mut self) -> Vec<Notice> {
        (0..self.roots.len())
            .flat_map(|index| self.scan(index))
            .collect()
    }

    /// Handles a watcher signal received at `now`.
    pub fn signal(&mut self, signal: Signal, now: Instant) -> Vec<Notice> {
        match signal {
            Signal::Changed(path) => {
                // A later change restarts the wait.
                self.settling.insert(path, now + self.settle);
                Vec::new()
            }
            Signal::Rescan(path) => {
                let affected: Vec<usize> = self
                    .roots
                    .iter()
                    .enumerate()
                    .filter(|(_, root)| match &path {
                        Some(path) => {
                            path.starts_with(&root.watch_path) || root.watch_path.starts_with(path)
                        }
                        None => true,
                    })
                    .map(|(index, _)| index)
                    .collect();
                affected
                    .into_iter()
                    .flat_map(|index| self.scan(index))
                    .collect()
            }
            Signal::Error(error) => vec![Notice::WatchFailed(error)],
        }
    }

    /// When the next settling path will be due, if any.
    pub fn next_due(&self) -> Option<Instant> {
        self.settling.values().min().copied()
    }

    /// Handles the paths that have settled by `now`. `kind` tells whether a
    /// path exists and is a folder: `None` when it is gone, `Some(is_dir)`
    /// otherwise. A path that exists is classified; a path that is gone
    /// forgets what was reported at or inside it, so it is reported again if
    /// it comes back.
    pub fn settle_due(
        &mut self,
        now: Instant,
        kind: impl Fn(&Path) -> Option<bool>,
    ) -> Vec<Notice> {
        let mut due: Vec<PathBuf> = self
            .settling
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(path, _)| path.clone())
            .collect();
        due.sort();
        let mut notices = Vec::new();
        for path in due {
            self.settling.remove(&path);
            match kind(&path) {
                Some(is_dir) => {
                    if let Some(item) = self.roots.classify(&path, is_dir)
                        && self.reported.insert(item.clone())
                    {
                        notices.push(Notice::New(item));
                    }
                }
                None => {
                    if let Some((root, relative)) = self.roots.locate(&path) {
                        self.reported
                            .retain(|item| item.root != root || !item.path.starts_with(&relative));
                    }
                }
            }
        }
        notices
    }

    /// Scans the root at `index`: reports what is new and not yet reported,
    /// and forgets reported items that are no longer new.
    fn scan(&mut self, index: usize) -> Vec<Notice> {
        let Some(root) = self.roots.get(index) else {
            return Vec::new();
        };
        let skip = self.roots.other_watch_paths(index);
        let (entries, unreadable) = match find_new(
            &root.watch_path,
            root.root.recursive,
            &root.allow,
            &root.baseline,
            &skip,
        ) {
            Ok(found) => found,
            Err(error) => return vec![Notice::ScanFailed { root: index, error }],
        };
        let found: HashSet<NewItem> = entries
            .into_iter()
            .map(|entry| NewItem {
                root: index,
                path: entry.path,
                is_dir: entry.is_dir,
            })
            .collect();
        self.reported
            .retain(|item| item.root != index || found.contains(item));
        let mut new: Vec<NewItem> = found
            .into_iter()
            .filter(|item| self.reported.insert(item.clone()))
            .collect();
        new.sort_by(|a, b| a.path.cmp(&b.path));
        new.into_iter()
            .map(Notice::New)
            .chain(unreadable.into_iter().map(Notice::Unreadable))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::allow::{Allowlist, Case};
    use crate::baseline::Baseline;
    use crate::config::Root;
    use crate::roots::WatchedRoot;

    const SETTLE: Duration = Duration::from_secs(3);

    fn absolute(slashed: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        slashed
            .split('/')
            .fold(PathBuf::from(root), |path, part| path.join(part))
    }

    /// An engine for one shallow root at `/home/me` with an empty baseline,
    /// allowing `*.log`.
    fn engine() -> Engine {
        let root = WatchedRoot {
            root: Root {
                path: absolute("home/me"),
                recursive: false,
                allow: vec!["*.log".into()],
            },
            watch_path: absolute("home/me"),
            allow: Allowlist::new(["*.log"], Case::Sensitive).unwrap(),
            baseline: Baseline::new(Case::Sensitive),
            has_baseline: true,
        };
        Engine::new(Roots::new(vec![root]), SETTLE)
    }

    fn changed(engine: &mut Engine, name: &str, at: Instant) {
        let notices = engine.signal(Signal::Changed(absolute(&format!("home/me/{name}"))), at);
        assert!(notices.is_empty());
    }

    fn new_paths(notices: &[Notice]) -> Vec<String> {
        notices
            .iter()
            .map(|notice| match notice {
                Notice::New(item) => item.path.to_str().unwrap().to_owned(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn files(_: &Path) -> Option<bool> {
        Some(false)
    }

    fn gone(_: &Path) -> Option<bool> {
        None
    }

    #[test]
    fn reports_after_settle_delay() {
        let mut engine = engine();
        let start = Instant::now();
        changed(&mut engine, ".junk", start);
        assert_eq!(engine.next_due(), Some(start + SETTLE));
        assert!(engine.settle_due(start + SETTLE / 2, files).is_empty());
        assert_eq!(
            new_paths(&engine.settle_due(start + SETTLE, files)),
            [".junk"]
        );
        assert_eq!(engine.next_due(), None);
    }

    #[test]
    fn later_change_restarts_wait() {
        let mut engine = engine();
        let start = Instant::now();
        changed(&mut engine, ".junk", start);
        changed(&mut engine, ".junk", start + SETTLE / 2);
        assert!(engine.settle_due(start + SETTLE, files).is_empty());
        assert_eq!(
            new_paths(&engine.settle_due(start + SETTLE + SETTLE / 2, files)),
            [".junk"]
        );
    }

    #[test]
    fn entry_gone_before_settling_is_not_reported() {
        let mut engine = engine();
        let start = Instant::now();
        changed(&mut engine, ".swap", start);
        assert!(engine.settle_due(start + SETTLE, gone).is_empty());
    }

    #[test]
    fn allowed_entry_is_not_reported() {
        let mut engine = engine();
        let start = Instant::now();
        changed(&mut engine, "debug.log", start);
        assert!(engine.settle_due(start + SETTLE, files).is_empty());
    }

    #[test]
    fn reports_each_item_once() {
        let mut engine = engine();
        let start = Instant::now();
        changed(&mut engine, ".junk", start);
        engine.settle_due(start + SETTLE, files);
        changed(&mut engine, ".junk", start + SETTLE);
        assert!(engine.settle_due(start + SETTLE * 2, files).is_empty());
    }

    #[test]
    fn removed_item_is_reported_again_when_it_comes_back() {
        let mut engine = engine();
        let start = Instant::now();
        changed(&mut engine, ".junk", start);
        engine.settle_due(start + SETTLE, files);
        changed(&mut engine, ".junk", start + SETTLE);
        engine.settle_due(start + SETTLE * 2, gone);
        changed(&mut engine, ".junk", start + SETTLE * 2);
        assert_eq!(
            new_paths(&engine.settle_due(start + SETTLE * 3, files)),
            [".junk"]
        );
    }

    #[test]
    fn path_inside_reported_folder_is_not_reported_again() {
        let mut engine = engine();
        let start = Instant::now();
        changed(&mut engine, ".app", start);
        let folders = |_: &Path| Some(true);
        assert_eq!(
            new_paths(&engine.settle_due(start + SETTLE, folders)),
            [".app"]
        );
        changed(&mut engine, ".app/cache", start + SETTLE);
        assert!(engine.settle_due(start + SETTLE * 2, folders).is_empty());
    }

    #[test]
    fn outside_roots_is_ignored() {
        let mut engine = engine();
        let start = Instant::now();
        engine.signal(Signal::Changed(absolute("etc/passwd")), start);
        assert!(engine.settle_due(start + SETTLE, files).is_empty());
    }

    #[test]
    fn watcher_errors_pass_through() {
        let mut engine = engine();
        let notices = engine.signal(
            Signal::Error(notify::Error::generic("boom")),
            Instant::now(),
        );
        assert!(matches!(notices.as_slice(), [Notice::WatchFailed(_)]));
    }
}
