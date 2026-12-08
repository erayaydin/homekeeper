//! The watched roots, loaded with their rules and baselines, and deciding
//! which entry, if any, a path the OS reports makes new.

use std::fs;
use std::path::{Path, PathBuf};

use crate::allow::{Allowlist, Case};
use crate::baseline::Baseline;
use crate::check::{CheckError, allowlist, listed};
use crate::config::{Config, Root};
use crate::lists::Listed;
use crate::pending::{Pending, PendingItem};
use crate::store::Store;

/// A root, ready to decide about paths below it.
#[derive(Debug, Clone)]
pub struct WatchedRoot {
    /// The root as the config has it.
    pub root: Root,
    /// The root's real path, with symlinks resolved, as the OS reports
    /// events under it (macOS reports `/private/var/…` for `/var/…`).
    pub watch_path: PathBuf,
    pub allow: Allowlist,
    pub baseline: Baseline,
    /// Whether a baseline was saved; without one, `baseline` is empty.
    pub has_baseline: bool,
    /// Paths of the allow lists below the root: known, like the baseline.
    pub listed: Listed,
}

impl WatchedRoot {
    /// Whether `relative` is in the baseline or on an allow list.
    pub fn knows(&self, relative: &Path) -> bool {
        self.baseline.contains(relative) || self.listed.contains(relative)
    }
}

/// An entry that is new: not allowed and not in its root's baseline.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NewItem {
    /// Index of the root in [`Roots::iter`].
    pub root: usize,
    /// Path relative to the root.
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct Roots {
    roots: Vec<WatchedRoot>,
}

impl Roots {
    pub fn new(roots: Vec<WatchedRoot>) -> Self {
        Self { roots }
    }

    /// Loads every root of `config` with its rules, saved baseline and the
    /// paths of the allow lists below it. A root whose real path cannot be
    /// found keeps its configured path.
    pub fn load(config: &Config, store: &Store, case: Case) -> Result<Self, CheckError> {
        let lists = store.load_lists()?;
        let mut roots = Vec::with_capacity(config.roots.len());
        for root in &config.roots {
            let baseline = store.load_baseline(&root.path, case)?;
            roots.push(WatchedRoot {
                root: root.clone(),
                watch_path: fs::canonicalize(&root.path).unwrap_or_else(|_| root.path.clone()),
                allow: allowlist(config, root, case)?,
                has_baseline: baseline.is_some(),
                baseline: baseline.unwrap_or_else(|| Baseline::new(case)),
                listed: listed(root, &lists, case),
            });
        }
        Ok(Self { roots })
    }

    pub fn iter(&self) -> impl Iterator<Item = &WatchedRoot> {
        self.roots.iter()
    }

    pub fn get(&self, index: usize) -> Option<&WatchedRoot> {
        self.roots.get(index)
    }

    /// The new entry that `path`, a real path the OS reported, makes, if any.
    /// `is_dir` is whether `path` itself is a folder.
    ///
    /// Walks down from the root: an allowed entry covers everything inside
    /// it; a baseline or listed entry is known, and in a recursive root its
    /// contents are checked too; the first entry that is neither is the new
    /// one. So a path inside a new folder makes the folder new, not the
    /// path.
    pub fn classify(&self, path: &Path, is_dir: bool) -> Option<NewItem> {
        let (index, relative) = self.locate(path)?;
        let root = &self.roots[index];
        let parts: Vec<_> = relative.iter().collect();
        let mut prefix = PathBuf::new();
        for (depth, part) in parts.iter().enumerate() {
            prefix.push(part);
            let last = depth + 1 == parts.len();
            let prefix_is_dir = !last || is_dir;
            if root.allow.allows(&prefix, prefix_is_dir) {
                return None;
            }
            if !root.knows(&prefix) {
                return Some(NewItem {
                    root: index,
                    path: prefix,
                    is_dir: prefix_is_dir,
                });
            }
            if !root.root.recursive {
                return None;
            }
        }
        None
    }

    /// The root `path`, a real path, belongs to, and the path relative to it.
    /// `None` when `path` is outside every root or is a root itself.
    pub fn locate(&self, path: &Path) -> Option<(usize, PathBuf)> {
        let (index, root) = self.root_of(path)?;
        let relative = path.strip_prefix(&root.watch_path).ok()?;
        Some((index, relative.to_owned()))
    }

    /// The items of `pending` that are still new: the daemon may not have
    /// caught up with entries accepted or allowed since it reported them,
    /// and items of roots no longer watched are left out.
    pub fn still_pending(&self, pending: &Pending) -> Vec<PendingItem> {
        pending
            .iter()
            .filter(|item| {
                self.find(&item.root)
                    .and_then(|index| self.get(index))
                    .is_some_and(|root| {
                        !root.allow.allows(&item.path, item.is_dir) && !root.knows(&item.path)
                    })
            })
            .collect()
    }

    /// The index of the root whose configured path is `path`.
    pub fn find(&self, path: &Path) -> Option<usize> {
        self.roots.iter().position(|root| root.root.path == path)
    }

    /// The index of the root a person named, by its configured path or its
    /// real path.
    pub fn find_user_root(&self, path: &Path) -> Option<usize> {
        let absolute: PathBuf = std::path::absolute(path).ok()?.components().collect();
        let real = fs::canonicalize(&absolute).ok();
        self.roots
            .iter()
            .position(|root| root.root.path == absolute || real.as_ref() == Some(&root.watch_path))
    }

    /// Like [`Roots::locate`], for a path a person typed: made absolute
    /// against the current folder, with symlinks resolved. The entry itself
    /// need not exist.
    pub fn locate_user_path(&self, path: &Path) -> Option<(usize, PathBuf)> {
        let absolute = std::path::absolute(path).ok()?;
        let real = fs::canonicalize(&absolute).ok().or_else(|| {
            let parent = fs::canonicalize(absolute.parent()?).ok()?;
            Some(parent.join(absolute.file_name()?))
        });
        self.locate(&real.unwrap_or(absolute))
    }

    /// The real paths of every root but the one at `index`, so a walk of it
    /// skips the ones nested in it.
    pub fn other_watch_paths(&self, index: usize) -> Vec<PathBuf> {
        self.roots
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(_, root)| root.watch_path.clone())
            .collect()
    }

    pub fn len(&self) -> usize {
        self.roots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// The deepest root strictly containing `path`. `None` when `path` is
    /// outside every root or is a root itself.
    fn root_of(&self, path: &Path) -> Option<(usize, &WatchedRoot)> {
        if self.roots.iter().any(|root| root.watch_path == path) {
            return None;
        }
        self.roots
            .iter()
            .enumerate()
            .filter(|(_, root)| path.starts_with(&root.watch_path))
            .max_by_key(|(_, root)| root.watch_path.components().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists::List;

    fn absolute(slashed: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        slashed
            .split('/')
            .filter(|part| !part.is_empty())
            .fold(PathBuf::from(root), |path, part| path.join(part))
    }

    fn relative(slashed: &str) -> PathBuf {
        slashed.split('/').collect()
    }

    fn watched(path: &str, recursive: bool, allow: &[&str], baseline: &[&str]) -> WatchedRoot {
        let mut known = Baseline::new(Case::Sensitive);
        for entry in baseline {
            known.insert(&relative(entry)).unwrap();
        }
        WatchedRoot {
            root: Root {
                path: absolute(path),
                recursive,
                allow: allow.iter().map(|rule| rule.to_string()).collect(),
            },
            watch_path: absolute(path),
            allow: Allowlist::new(allow.iter().copied(), Case::Sensitive).unwrap(),
            baseline: known,
            has_baseline: true,
            listed: Listed::empty(Case::Sensitive),
        }
    }

    /// `watched`, with `listed` (absolute) on an allow list.
    fn listing(path: &str, recursive: bool, listed: &[&str]) -> WatchedRoot {
        let list = List {
            name: "test".into(),
            paths: listed.iter().map(|path| absolute(path)).collect(),
        };
        WatchedRoot {
            listed: Listed::new(&[&absolute(path)], [&list], Case::Sensitive),
            ..watched(path, recursive, &[], &[])
        }
    }

    fn new(root: usize, path: &str, is_dir: bool) -> Option<NewItem> {
        Some(NewItem {
            root,
            path: relative(path),
            is_dir,
        })
    }

    #[test]
    fn new_direct_child() {
        let roots = Roots::new(vec![watched("home/me", false, &[], &[".bashrc"])]);
        assert_eq!(
            roots.classify(&absolute("home/me/.junk"), false),
            new(0, ".junk", false)
        );
        assert_eq!(roots.classify(&absolute("home/me/.bashrc"), false), None);
    }

    #[test]
    fn allowed_child_is_not_new() {
        let roots = Roots::new(vec![watched("home/me", false, &["*.log"], &[])]);
        assert_eq!(roots.classify(&absolute("home/me/x.log"), false), None);
    }

    #[test]
    fn outside_every_root_is_not_new() {
        let roots = Roots::new(vec![watched("home/me", false, &[], &[])]);
        assert_eq!(roots.classify(&absolute("etc/passwd"), false), None);
        assert_eq!(roots.classify(&absolute("home/meme/x"), false), None);
    }

    #[test]
    fn root_itself_is_not_new() {
        let roots = Roots::new(vec![
            watched("home/me", false, &[], &[]),
            watched("home/me/.config", false, &[], &[]),
        ]);
        assert_eq!(roots.classify(&absolute("home/me"), true), None);
        assert_eq!(roots.classify(&absolute("home/me/.config"), true), None);
    }

    #[test]
    fn deepest_root_decides() {
        let roots = Roots::new(vec![
            watched("home/me", false, &[".config"], &[]),
            watched("home/me/.config", false, &[], &[]),
        ]);
        assert_eq!(
            roots.classify(&absolute("home/me/.config/new-app"), true),
            new(1, "new-app", true)
        );
    }

    #[test]
    fn path_inside_new_folder_makes_folder_new() {
        let roots = Roots::new(vec![watched("home/me", true, &[], &[])]);
        assert_eq!(
            roots.classify(&absolute("home/me/.new-app/cache/x"), false),
            new(0, ".new-app", true)
        );
    }

    #[test]
    fn path_inside_allowed_folder_is_not_new() {
        let roots = Roots::new(vec![watched("home/me", true, &[".cache"], &[])]);
        assert_eq!(roots.classify(&absolute("home/me/.cache/a/b"), false), None);
    }

    #[test]
    fn recursive_checks_inside_known_folders() {
        let roots = Roots::new(vec![watched(
            "home/me",
            true,
            &[],
            &["Documents", "Documents/old"],
        )]);
        assert_eq!(
            roots.classify(&absolute("home/me/Documents/fresh"), false),
            new(0, "Documents/fresh", false)
        );
        assert_eq!(
            roots.classify(&absolute("home/me/Documents/old"), false),
            None
        );
    }

    #[test]
    fn shallow_ignores_inside_known_folders() {
        let roots = Roots::new(vec![watched("home/me", false, &[], &["Documents"])]);
        assert_eq!(
            roots.classify(&absolute("home/me/Documents/fresh"), false),
            None
        );
    }

    #[test]
    fn still_pending_leaves_out_covered_items() {
        let roots = Roots::new(vec![watched("home/me", false, &["*.log"], &["known"])]);
        let mut pending = Pending::default();
        for name in ["new", "debug.log", "known"] {
            pending.insert(&absolute("home/me"), &relative(name), false);
        }
        pending.insert(&absolute("elsewhere"), &relative("x"), false);
        let left: Vec<_> = roots
            .still_pending(&pending)
            .into_iter()
            .map(|item| item.path)
            .collect();
        assert_eq!(left, [relative("new")]);
    }

    #[test]
    fn listed_entry_and_folders_above_it_are_not_new() {
        let roots = Roots::new(vec![listing(
            "home/me",
            false,
            &["home/me/.local/etc/nvim/init.lua"],
        )]);
        assert_eq!(roots.classify(&absolute("home/me/.local"), true), None);
        assert_eq!(
            roots.classify(&absolute("home/me/.junk"), false),
            new(0, ".junk", false)
        );
    }

    #[test]
    fn recursive_checks_inside_listed_folders() {
        let roots = Roots::new(vec![listing(
            "home/me/.config",
            true,
            &["home/me/.config/nvim/init.lua"],
        )]);
        assert_eq!(
            roots.classify(&absolute("home/me/.config/nvim/init.lua"), false),
            None
        );
        assert_eq!(
            roots.classify(&absolute("home/me/.config/nvim/lazy-lock.json"), false),
            new(0, "nvim/lazy-lock.json", false)
        );
    }

    #[test]
    fn still_pending_leaves_out_listed_items() {
        let roots = Roots::new(vec![listing("home/me", false, &["home/me/.zshenv"])]);
        let mut pending = Pending::default();
        for name in [".zshenv", ".junk"] {
            pending.insert(&absolute("home/me"), &relative(name), false);
        }
        let left: Vec<_> = roots
            .still_pending(&pending)
            .into_iter()
            .map(|item| item.path)
            .collect();
        assert_eq!(left, [relative(".junk")]);
    }

    #[test]
    fn folder_only_rule_needs_folder() {
        let roots = Roots::new(vec![watched("home/me", false, &["build/"], &[])]);
        assert_eq!(roots.classify(&absolute("home/me/build"), true), None);
        assert_eq!(
            roots.classify(&absolute("home/me/build"), false),
            new(0, "build", false)
        );
    }
}
