//! Scanning a root: taking its baseline and finding new entries.

use std::path::{Path, PathBuf};

use crate::allow::{Allowlist, Case};
use crate::baseline::{Baseline, BaselineError};
use crate::lists::Listed;
use crate::walk::{Entry, ReadError, Step, walk};

/// What a scan could not do, without stopping it.
#[derive(Debug, Default)]
pub struct Problems {
    /// Folders below the root that could not be read.
    pub unreadable: Vec<ReadError>,
    /// Entries whose names cannot be saved in the baseline.
    pub unencodable: Vec<BaselineError>,
}

impl Problems {
    pub fn is_empty(&self) -> bool {
        self.unreadable.is_empty() && self.unencodable.is_empty()
    }
}

/// Records every entry of the root that `allow` does not allow. With
/// `recursive`, also the contents of those folders.
pub fn take_baseline(
    root: &Path,
    recursive: bool,
    allow: &Allowlist,
    skip: &[PathBuf],
    case: Case,
) -> Result<(Baseline, Problems), ReadError> {
    let mut baseline = Baseline::new(case);
    let mut problems = Problems::default();
    problems.unreadable = walk(root, recursive, skip, |entry| {
        if allow.allows(&entry.path, entry.is_dir) {
            return Step::Prune;
        }
        if let Err(error) = baseline.insert(&entry.path) {
            problems.unencodable.push(error);
        }
        Step::Descend
    })?;
    Ok((baseline, problems))
}

/// Entries that neither `allow` allows nor `baseline` or `listed` holds. A
/// new folder is reported alone, not with its contents.
pub fn find_new(
    root: &Path,
    recursive: bool,
    allow: &Allowlist,
    baseline: &Baseline,
    listed: &Listed,
    skip: &[PathBuf],
) -> Result<(Vec<Entry>, Vec<ReadError>), ReadError> {
    let mut new = Vec::new();
    let unreadable = walk(root, recursive, skip, |entry| {
        if allow.allows(&entry.path, entry.is_dir) {
            Step::Prune
        } else if baseline.contains(&entry.path) || listed.contains(&entry.path) {
            Step::Descend
        } else {
            new.push(entry.clone());
            Step::Prune
        }
    })?;
    Ok((new, unreadable))
}
