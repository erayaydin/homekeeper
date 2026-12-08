use std::fs;
use std::path::{Path, PathBuf};

use homekeeper_core::allow::{Allowlist, Case};
use homekeeper_core::baseline::Baseline;
use homekeeper_core::lists::{List, Listed};
use homekeeper_core::scan::{find_new, take_baseline};
use homekeeper_core::walk::Entry;
use tempfile::TempDir;

/// A temp folder with the given entries; names ending in `/` are folders.
fn tree(entries: &[&str]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), entries);
    dir
}

fn add(root: &Path, entries: &[&str]) {
    for entry in entries {
        let path = root.join(entry.trim_end_matches('/'));
        if entry.ends_with('/') {
            fs::create_dir_all(path).unwrap();
        } else {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
    }
}

fn allow(rules: &[&str]) -> Allowlist {
    Allowlist::new(rules.iter().copied(), Case::Sensitive).unwrap()
}

fn baseline(root: &Path, recursive: bool, allow: &Allowlist) -> Baseline {
    let (baseline, problems) = take_baseline(root, recursive, allow, &[], Case::Sensitive).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    baseline
}

fn new(root: &Path, recursive: bool, allow: &Allowlist, baseline: &Baseline) -> Vec<String> {
    new_skipping(root, recursive, allow, baseline, &[])
}

fn new_skipping(
    root: &Path,
    recursive: bool,
    allow: &Allowlist,
    baseline: &Baseline,
    skip: &[PathBuf],
) -> Vec<String> {
    let listed = Listed::empty(Case::Sensitive);
    let (new, unreadable) = find_new(root, recursive, allow, baseline, &listed, skip).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    new.iter().map(show).collect()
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
fn baseline_skips_allowed_entries() {
    let root = tree(&[".bashrc", ".cache/fonts/x", "Documents/a"]);
    let baseline = baseline(root.path(), true, &allow(&[".cache"]));
    assert_eq!(baseline.to_text(), ".bashrc\nDocuments\nDocuments/a\n");
}

#[test]
fn shallow_baseline_holds_direct_children() {
    let root = tree(&[".bashrc", "Documents/a"]);
    let baseline = baseline(root.path(), false, &allow(&[]));
    assert_eq!(baseline.to_text(), ".bashrc\nDocuments\n");
}

#[test]
fn nothing_is_new_right_after_baseline() {
    let root = tree(&[".bashrc", ".config/nvim/init.lua"]);
    let allow = allow(&[]);
    let baseline = baseline(root.path(), true, &allow);
    assert!(new(root.path(), true, &allow, &baseline).is_empty());
}

#[test]
fn reports_entries_added_after_baseline() {
    let root = tree(&[".bashrc", "Documents/"]);
    let allow = allow(&[]);
    let baseline = baseline(root.path(), false, &allow);
    add(root.path(), &[".junk", ".new-app/"]);
    assert_eq!(
        new(root.path(), false, &allow, &baseline),
        [".junk", ".new-app/"]
    );
}

#[test]
fn allow_rules_win_over_new() {
    let root = tree(&[]);
    let allow = allow(&[".zcompdump*"]);
    let baseline = baseline(root.path(), false, &allow);
    add(root.path(), &[".zcompdump-host", ".junk"]);
    assert_eq!(new(root.path(), false, &allow, &baseline), [".junk"]);
}

#[test]
fn reports_new_folder_without_its_contents() {
    let root = tree(&[]);
    let allow = allow(&[]);
    let baseline = baseline(root.path(), true, &allow);
    add(root.path(), &[".new-app/a/b", ".new-app/c"]);
    assert_eq!(new(root.path(), true, &allow, &baseline), [".new-app/"]);
}

#[test]
fn recursive_finds_new_entries_in_known_folders() {
    let root = tree(&["Documents/old"]);
    let allow = allow(&[]);
    let baseline = baseline(root.path(), true, &allow);
    add(root.path(), &["Documents/fresh", "Documents/sub/deep"]);
    assert_eq!(
        new(root.path(), true, &allow, &baseline),
        ["Documents/fresh", "Documents/sub/"]
    );
}

#[test]
fn listed_entries_are_known_and_their_folders_still_checked() {
    let root = tree(&[]);
    let allow = allow(&[]);
    let baseline = baseline(root.path(), true, &allow);
    add(
        root.path(),
        &[
            ".zshenv",
            ".config/nvim/init.lua",
            ".config/nvim/lazy-lock.json",
            ".junk",
        ],
    );
    let list = List {
        name: "chezmoi".into(),
        paths: vec![
            root.path().join(".zshenv"),
            root.path().join(".config").join("nvim").join("init.lua"),
        ],
    };
    let listed = Listed::new(&[root.path()], [&list], Case::Sensitive);
    let (new, unreadable) = find_new(root.path(), true, &allow, &baseline, &listed, &[]).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let new: Vec<String> = new.iter().map(show).collect();
    assert_eq!(new, [".config/nvim/lazy-lock.json", ".junk"]);
}

#[test]
fn shallow_ignores_changes_inside_known_folders() {
    let root = tree(&["Documents/old"]);
    let allow = allow(&[]);
    let baseline = baseline(root.path(), false, &allow);
    add(root.path(), &["Documents/fresh"]);
    assert!(new(root.path(), false, &allow, &baseline).is_empty());
}

#[test]
fn skips_nested_roots() {
    let root = tree(&[]);
    let allow = allow(&[]);
    let baseline = baseline(root.path(), false, &allow);
    add(root.path(), &[".config/", ".junk"]);
    let nested = root.path().join(".config");
    assert_eq!(
        new_skipping(root.path(), false, &allow, &baseline, &[nested]),
        [".junk"]
    );
}
