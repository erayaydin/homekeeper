use std::fs;
use std::path::{Path, PathBuf};

use homekeeper_core::walk::{Entry, Step, walk};
use tempfile::TempDir;

/// A temp folder with the given entries; names ending in `/` are folders.
fn tree(entries: &[&str]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for entry in entries {
        let path = dir.path().join(entry.trim_end_matches('/'));
        if entry.ends_with('/') {
            fs::create_dir_all(path).unwrap();
        } else {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
    }
    dir
}

/// Walks `root`, descending into every folder, and returns the visited
/// entries as `a/b` strings, folders with a trailing `/`.
fn visited(root: &Path, recursive: bool, skip: &[PathBuf]) -> Vec<String> {
    let mut seen = Vec::new();
    let unreadable = walk(root, recursive, skip, |entry| {
        seen.push(show(entry));
        Step::Descend
    })
    .unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    seen
}

fn show(entry: &Entry) -> String {
    let parts: Vec<_> = entry
        .path
        .iter()
        .map(|part| part.to_str().unwrap())
        .collect();
    parts.join("/") + if entry.is_dir { "/" } else { "" }
}

#[test]
fn shallow_visits_direct_children_only() {
    let root = tree(&[".bashrc", ".config/nvim/init.lua", "Documents/"]);
    assert_eq!(
        visited(root.path(), false, &[]),
        [".bashrc", ".config/", "Documents/"]
    );
}

#[test]
fn recursive_visits_every_entry_in_name_order() {
    let root = tree(&["b/x", "a/c/y", "a/b", "z"]);
    assert_eq!(
        visited(root.path(), true, &[]),
        ["a/", "a/b", "a/c/", "a/c/y", "b/", "b/x", "z"]
    );
}

#[test]
fn prune_skips_folder_contents() {
    let root = tree(&["keep/inside", "prune/inside"]);
    let mut seen = Vec::new();
    walk(root.path(), true, &[], |entry| {
        seen.push(show(entry));
        if entry.path == Path::new("prune") {
            Step::Prune
        } else {
            Step::Descend
        }
    })
    .unwrap();
    assert_eq!(seen, ["keep/", "keep/inside", "prune/"]);
}

#[test]
fn skips_nested_roots() {
    let root = tree(&[".bashrc", ".config/nvim/"]);
    let nested = root.path().join(".config");
    assert_eq!(visited(root.path(), true, &[nested]), [".bashrc"]);
}

#[test]
fn missing_root_fails() {
    let root = tree(&[]);
    let missing = root.path().join("missing");
    let error = walk(&missing, false, &[], |_| Step::Descend).unwrap_err();
    assert_eq!(error.path, missing);
}

#[cfg(unix)]
#[test]
fn does_not_follow_symlinks() {
    let root = tree(&["real/inside"]);
    std::os::unix::fs::symlink(root.path().join("real"), root.path().join("link")).unwrap();
    assert_eq!(
        visited(root.path(), true, &[]),
        ["link", "real/", "real/inside"]
    );
}

#[cfg(unix)]
#[test]
fn reports_unreadable_folder_and_continues() {
    use std::os::unix::fs::PermissionsExt;

    let root = tree(&["locked/secret", "open/file"]);
    let locked = root.path().join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&locked).is_ok() {
        // Running as root: permissions do not apply.
        return;
    }
    let mut seen = Vec::new();
    let unreadable = walk(root.path(), true, &[], |entry| {
        seen.push(show(entry));
        Step::Descend
    })
    .unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(seen, ["locked/", "open/", "open/file"]);
    assert_eq!(unreadable.len(), 1);
    assert_eq!(unreadable[0].path, locked);
}
