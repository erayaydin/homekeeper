//! The pending list: new entries that were reported and not yet decided on,
//! so a restarted daemon does not report them again.
//!
//! Saved as JSON in the state folder:
//!
//! ```json
//! {"pending": [{"root": "/home/me", "path": ".junk", "is_dir": false}]}
//! ```
//!
//! `root` is the root's path as the config has it; `path` is relative to it,
//! escaped like a baseline line.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::baseline::{decode, encode};

/// A pending item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingItem {
    /// The root, as the config has it.
    pub root: PathBuf,
    /// Path relative to the root.
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pending {
    /// `(root, path)` → is a folder.
    items: BTreeMap<(PathBuf, PathBuf), bool>,
}

#[derive(Debug, thiserror::Error)]
pub enum PendingError {
    #[error("invalid pending list: {0}")]
    Syntax(#[from] serde_json::Error),
    #[error("invalid pending path {0:?}")]
    InvalidPath(String),
}

impl Pending {
    pub fn parse(text: &str) -> Result<Self, PendingError> {
        let raw: RawPending = serde_json::from_str(text)?;
        let mut pending = Self::default();
        for item in raw.pending {
            let path = decode(&item.path).ok_or(PendingError::InvalidPath(item.path))?;
            pending.insert(Path::new(&item.root), &path, item.is_dir);
        }
        Ok(pending)
    }

    /// The list as JSON. Items whose names cannot be written (only on
    /// Windows, for names that are not valid UTF-16) are left out.
    pub fn to_json(&self) -> String {
        let pending = self
            .items
            .iter()
            .filter_map(|((root, path), is_dir)| {
                Some(RawItem {
                    root: root.to_str()?.to_owned(),
                    path: encode(path)?,
                    is_dir: *is_dir,
                })
            })
            .collect();
        let mut json = serde_json::to_string_pretty(&RawPending { pending })
            .expect("serializing strings and booleans cannot fail");
        json.push('\n');
        json
    }

    /// Adds an item. Returns whether it is new to the list.
    pub fn insert(&mut self, root: &Path, path: &Path, is_dir: bool) -> bool {
        self.items
            .insert((root.to_owned(), path.to_owned()), is_dir)
            .is_none()
    }

    pub fn contains(&self, root: &Path, path: &Path) -> bool {
        self.items.contains_key(&(root.to_owned(), path.to_owned()))
    }

    /// Removes the items of `root` at or inside `path`. Returns whether any
    /// were removed.
    pub fn forget_under(&mut self, root: &Path, path: &Path) -> bool {
        self.retain(|item_root, item_path| item_root != root || !item_path.starts_with(path))
    }

    /// Keeps only the items `keep` returns true for. Returns whether any
    /// were removed.
    pub fn retain(&mut self, mut keep: impl FnMut(&Path, &Path) -> bool) -> bool {
        let before = self.items.len();
        self.items.retain(|(root, path), _| keep(root, path));
        self.items.len() != before
    }

    /// The items, sorted by root and path.
    pub fn iter(&self) -> impl Iterator<Item = PendingItem> + '_ {
        self.items.iter().map(|((root, path), is_dir)| PendingItem {
            root: root.clone(),
            path: path.clone(),
            is_dir: *is_dir,
        })
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPending {
    pending: Vec<RawItem>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    root: String,
    path: String,
    is_dir: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absolute(slashed: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        slashed
            .split('/')
            .fold(PathBuf::from(root), |path, part| path.join(part))
    }

    fn relative(slashed: &str) -> PathBuf {
        slashed.split('/').collect()
    }

    #[test]
    fn insert_reports_new_items_only() {
        let mut pending = Pending::default();
        let home = absolute("home/me");
        assert!(pending.insert(&home, &relative(".junk"), false));
        assert!(!pending.insert(&home, &relative(".junk"), false));
        assert!(pending.contains(&home, &relative(".junk")));
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn same_path_under_two_roots_is_two_items() {
        let mut pending = Pending::default();
        assert!(pending.insert(&absolute("a"), &relative("x"), false));
        assert!(pending.insert(&absolute("b"), &relative("x"), false));
        assert_eq!(pending.len(), 2);
    }

    #[test]
    fn forget_under_removes_item_and_contents() {
        let mut pending = Pending::default();
        let home = absolute("home/me");
        pending.insert(&home, &relative(".app"), true);
        pending.insert(&home, &relative(".app/cache"), true);
        pending.insert(&home, &relative(".apple"), false);
        assert!(pending.forget_under(&home, &relative(".app")));
        assert_eq!(
            pending.iter().map(|item| item.path).collect::<Vec<_>>(),
            [relative(".apple")]
        );
        assert!(!pending.forget_under(&home, &relative(".app")));
    }

    #[test]
    fn json_round_trips() {
        let mut pending = Pending::default();
        let home = absolute("home/me");
        pending.insert(&home, &relative(".app"), true);
        pending.insert(&home, &relative("100%/line\nbreak"), false);
        let json = pending.to_json();
        assert!(json.contains("100%25/line%0Abreak"), "{json}");
        assert_eq!(Pending::parse(&json).unwrap(), pending);
    }

    #[test]
    fn rejects_invalid_files() {
        assert!(matches!(
            Pending::parse("{\"pending\": 3}"),
            Err(PendingError::Syntax(_))
        ));
        assert!(matches!(
            Pending::parse(r#"{"pending": [{"root": "/", "path": "a//b", "is_dir": false}]}"#),
            Err(PendingError::InvalidPath(path)) if path == "a//b"
        ));
    }
}
