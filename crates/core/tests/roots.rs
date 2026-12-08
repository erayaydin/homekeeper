use std::fs;

use homekeeper_core::allow::Case;
use homekeeper_core::config::Config;
use homekeeper_core::roots::Roots;
use homekeeper_core::store::Store;

fn config(root: &std::path::Path) -> Config {
    let text = format!("[[watch]]\npath = {:?}\n", root.to_str().unwrap());
    Config::parse(&text, root, |_| None).unwrap()
}

#[test]
fn load_reads_rules_and_baseline() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let store = Store::new(state.path(), state.path());
    let config = config(root.path());
    let roots = Roots::load(&config, &store, Case::Sensitive).unwrap();
    let watched = roots.get(0).unwrap();
    assert!(!watched.has_baseline);
    assert_eq!(watched.watch_path, fs::canonicalize(root.path()).unwrap());
}

#[cfg(unix)]
#[test]
fn classifies_paths_under_real_root_path() {
    let real = tempfile::tempdir().unwrap();
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("home");
    std::os::unix::fs::symlink(real.path(), &link).unwrap();
    let state = tempfile::tempdir().unwrap();
    let store = Store::new(state.path(), state.path());
    let roots = Roots::load(&config(&link), &store, Case::Sensitive).unwrap();
    let real_path = fs::canonicalize(real.path()).unwrap();
    let item = roots.classify(&real_path.join(".junk"), false).unwrap();
    assert_eq!(item.path, std::path::Path::new(".junk"));
    assert_eq!(roots.get(item.root).unwrap().root.path, link);
}

#[test]
fn load_reads_allow_lists() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let store = Store::new(state.path(), state.path());
    fs::create_dir_all(store.lists_dir()).unwrap();
    let managed = root.path().join(".zshenv");
    fs::write(
        store.lists_dir().join("chezmoi.txt"),
        format!("{}\n", managed.display()),
    )
    .unwrap();
    let roots = Roots::load(&config(root.path()), &store, Case::Sensitive).unwrap();
    let real = fs::canonicalize(root.path()).unwrap();
    assert_eq!(roots.classify(&real.join(".zshenv"), false), None);
    assert!(roots.classify(&real.join(".junk"), false).is_some());
}
