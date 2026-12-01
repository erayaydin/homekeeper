//! Scans with real folders.

use std::fs;
use std::time::{Duration, Instant};

use homekeeper_core::allow::Case;
use homekeeper_core::config::Config;
use homekeeper_core::engine::{Engine, Notice};
use homekeeper_core::pending::Pending;
use homekeeper_core::roots::Roots;
use homekeeper_core::store::Store;
use homekeeper_core::watch::Signal;
use tempfile::TempDir;

struct Setup {
    root: TempDir,
    _state: TempDir,
    engine: Engine,
}

fn setup(names: &[&str]) -> Setup {
    let root = tempfile::tempdir().unwrap();
    for name in names {
        fs::write(root.path().join(name), "").unwrap();
    }
    let state = tempfile::tempdir().unwrap();
    let text = format!("[[watch]]\npath = {:?}\n", root.path().to_str().unwrap());
    let config = Config::parse(&text, root.path(), |_| None).unwrap();
    let store = Store::new(state.path(), state.path());
    let roots = Roots::load(&config, &store, Case::platform()).unwrap();
    Setup {
        root,
        _state: state,
        engine: Engine::new(roots, Duration::from_secs(1), Pending::default()),
    }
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

#[test]
fn startup_reports_everything_new() {
    let mut setup = setup(&["b", "a"]);
    assert_eq!(new_paths(&setup.engine.scan_all()), ["a", "b"]);
}

#[test]
fn rescan_reports_only_unreported_items() {
    let mut setup = setup(&["a"]);
    setup.engine.scan_all();
    fs::write(setup.root.path().join("b"), "").unwrap();
    let notices = setup.engine.signal(Signal::Rescan(None), Instant::now());
    assert_eq!(new_paths(&notices), ["b"]);
}

#[test]
fn rescan_forgets_removed_items() {
    let mut setup = setup(&["a"]);
    setup.engine.scan_all();
    fs::remove_file(setup.root.path().join("a")).unwrap();
    setup.engine.signal(Signal::Rescan(None), Instant::now());
    fs::write(setup.root.path().join("a"), "").unwrap();
    let notices = setup.engine.signal(Signal::Rescan(None), Instant::now());
    assert_eq!(new_paths(&notices), ["a"]);
}

#[test]
fn rescan_of_other_folder_leaves_root_alone() {
    let mut setup = setup(&["a"]);
    let elsewhere = tempfile::tempdir().unwrap();
    let notices = setup.engine.signal(
        Signal::Rescan(Some(elsewhere.path().into())),
        Instant::now(),
    );
    assert!(notices.is_empty());
}

#[test]
fn replacing_roots_drops_items_now_accepted() {
    let mut setup = setup(&["a", "b"]);
    setup.engine.scan_all();
    let state = tempfile::tempdir().unwrap();
    let store = Store::new(state.path(), state.path());
    let text = format!(
        "[[watch]]\npath = {:?}\nallow = [\"a\"]\n",
        setup.root.path().to_str().unwrap()
    );
    let config = Config::parse(&text, setup.root.path(), |_| None).unwrap();
    let roots = Roots::load(&config, &store, Case::platform()).unwrap();
    let notices = setup.engine.replace_roots(roots, Duration::from_secs(1));
    assert!(notices.is_empty());
    let left: Vec<_> = setup
        .engine
        .pending()
        .iter()
        .map(|item| item.path.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(left, ["b"]);
}

#[test]
fn missing_root_fails_its_scan() {
    let mut setup = setup(&[]);
    let root = setup.root.path().to_owned();
    fs::remove_dir(&root).unwrap();
    let notices = setup.engine.scan_all();
    assert!(matches!(
        notices.as_slice(),
        [Notice::ScanFailed { root: 0, .. }]
    ));
}
