//! Checking the roots of a config for new entries, and taking their
//! baselines.

use std::fs;
use std::path::PathBuf;

use crate::allow::{AllowError, Allowlist, Case};
use crate::baseline::Baseline;
use crate::config::{Config, Root};
use crate::lists::{List, Listed};
use crate::scan::{Problems, find_new, take_baseline};
use crate::store::{Store, StoreError};
use crate::walk::{Entry, ReadError};

/// The result of checking one root.
#[derive(Debug)]
pub struct RootCheck {
    /// Entries neither the allow rules nor the baseline cover.
    pub new: Vec<Entry>,
    /// Folders below the root that could not be read.
    pub unreadable: Vec<ReadError>,
    /// Whether the root has a baseline yet.
    pub has_baseline: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error(transparent)]
    Allow(#[from] AllowError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Read(#[from] ReadError),
}

/// Checks `root`, one of `config`'s roots, against its allow rules and its
/// saved baseline.
pub fn check_root(
    config: &Config,
    root: &Root,
    store: &Store,
    case: Case,
) -> Result<RootCheck, CheckError> {
    let allow = allowlist(config, root, case)?;
    let baseline = store.load_baseline(&root.path, case)?;
    let has_baseline = baseline.is_some();
    let baseline = baseline.unwrap_or_else(|| Baseline::new(case));
    let listed = listed(root, &store.load_lists()?, case);
    let (new, unreadable) = find_new(
        &root.path,
        root.recursive,
        &allow,
        &baseline,
        &listed,
        &other_roots(config, root),
    )?;
    Ok(RootCheck {
        new,
        unreadable,
        has_baseline,
    })
}

/// Takes and saves the baseline of `root`, one of `config`'s roots,
/// replacing any saved one, while holding the state lock. Returns how many
/// entries it holds.
pub fn baseline_root(
    config: &Config,
    root: &Root,
    store: &Store,
    case: Case,
) -> Result<(usize, Problems), CheckError> {
    let allow = allowlist(config, root, case)?;
    let _lock = store.lock_state()?;
    let (baseline, problems) = take_baseline(
        &root.path,
        root.recursive,
        &allow,
        &other_roots(config, root),
        case,
    )?;
    store.save_baseline(&root.path, &baseline)?;
    Ok((baseline.len(), problems))
}

/// The global rules, then the root's own rules.
pub fn allowlist(config: &Config, root: &Root, case: Case) -> Result<Allowlist, AllowError> {
    let rules = config.allow.iter().chain(&root.allow).map(String::as_str);
    Allowlist::new(rules, case)
}

/// The paths of `lists` below `root`, as configured or with symlinks
/// resolved.
pub fn listed(root: &Root, lists: &[List], case: Case) -> Listed {
    let real = fs::canonicalize(&root.path).ok();
    let mut paths = vec![root.path.as_path()];
    paths.extend(real.as_deref());
    Listed::new(&paths, lists, case)
}

/// The paths of every other root, so a walk of `root` skips the ones nested
/// in it.
pub fn other_roots(config: &Config, root: &Root) -> Vec<PathBuf> {
    config
        .roots
        .iter()
        .filter(|other| other.path != root.path)
        .map(|other| other.path.clone())
        .collect()
}
