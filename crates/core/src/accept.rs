//! Accepting entries: adding them to their root's baseline, so they are no
//! longer new on this machine. Allow rules, in contrast, live in the config.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::allow::Case;
use crate::baseline::{Baseline, BaselineError};
use crate::roots::Roots;
use crate::scan::Problems;
use crate::store::{Store, StoreError};
use crate::walk::{Step, walk};

/// An entry to accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Index of the root in [`Roots::iter`].
    pub root: usize,
    /// Path relative to the root.
    pub path: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum AcceptError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Baseline(#[from] BaselineError),
}

/// Adds each target to its root's baseline. In a recursive root, a folder's
/// current contents are added too, except what the allow rules cover, so
/// they are not new either. Returns how many entries each target added.
///
/// Holds the state lock while it reads and writes the baselines.
pub fn accept(
    roots: &Roots,
    store: &Store,
    case: Case,
    targets: &[Target],
) -> Result<(Vec<usize>, Problems), AcceptError> {
    let _lock = store.lock_state()?;
    let mut added = vec![0; targets.len()];
    let mut problems = Problems::default();
    let mut by_root: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (index, target) in targets.iter().enumerate() {
        by_root.entry(target.root).or_default().push(index);
    }
    for (root_index, target_indexes) in by_root {
        let Some(root) = roots.get(root_index) else {
            continue;
        };
        let mut baseline = store
            .load_baseline(&root.root.path, case)?
            .unwrap_or_else(|| Baseline::new(case));
        let skip = roots.other_watch_paths(root_index);
        for index in target_indexes {
            let target = &targets[index];
            let before = baseline.len();
            baseline.insert(&target.path)?;
            let absolute = root.watch_path.join(&target.path);
            let is_dir = fs::symlink_metadata(&absolute).is_ok_and(|metadata| metadata.is_dir());
            if root.root.recursive && is_dir {
                let walked = walk(&absolute, true, &skip, |entry| {
                    let path = target.path.join(&entry.path);
                    if root.allow.allows(&path, entry.is_dir) {
                        return Step::Prune;
                    }
                    if let Err(error) = baseline.insert(&path) {
                        problems.unencodable.push(error);
                    }
                    Step::Descend
                });
                match walked {
                    Ok(unreadable) => problems.unreadable.extend(unreadable),
                    Err(error) => problems.unreadable.push(error),
                }
            }
            added[index] = baseline.len() - before;
        }
        store.save_baseline(&root.root.path, &baseline)?;
    }
    Ok((added, problems))
}
