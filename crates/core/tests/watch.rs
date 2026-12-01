//! Real OS events: these run on Linux, macOS and Windows in CI.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use homekeeper_core::allow::Case;
use homekeeper_core::config::Config;
use homekeeper_core::roots::Roots;
use homekeeper_core::store::Store;
use homekeeper_core::watch::{Signal, Watcher};
use tempfile::TempDir;

struct Setup {
    root: TempDir,
    _state: TempDir,
    roots: Roots,
}

impl Setup {
    fn new(recursive: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let text = format!(
            "[[watch]]\npath = {:?}\nrecursive = {recursive}\n",
            root.path().to_str().unwrap()
        );
        let config = Config::parse(&text, root.path(), |_| None).unwrap();
        let store = Store::new(state.path(), state.path());
        let roots = Roots::load(&config, &store, Case::platform()).unwrap();
        Self {
            root,
            _state: state,
            roots,
        }
    }

    /// The path events report for `name` under the root.
    fn reported(&self, name: &str) -> PathBuf {
        let watch_path = &self.roots.get(0).unwrap().watch_path;
        name.split('/')
            .fold(watch_path.clone(), |path, part| path.join(part))
    }

    fn start(&self) -> (Watcher, mpsc::Receiver<Signal>) {
        let (sender, receiver) = mpsc::channel();
        let (watcher, failed) = Watcher::start(&self.roots, move |signal| {
            let _ = sender.send(signal);
        })
        .unwrap();
        assert!(failed.is_empty(), "{failed:?}");
        // FSEvents only reports changes made after its stream has started.
        std::thread::sleep(Duration::from_millis(500));
        (watcher, receiver)
    }
}

/// Waits until every path in `expected` has changed, or fails after a while.
fn wait_for(receiver: &mpsc::Receiver<Signal>, expected: &[PathBuf]) {
    let mut missing: HashSet<&Path> = expected.iter().map(PathBuf::as_path).collect();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !missing.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(left) {
            Ok(Signal::Changed(path)) => {
                missing.remove(path.as_path());
            }
            Ok(_) => {}
            Err(_) => panic!("no event for {missing:?}"),
        }
    }
}

#[test]
fn reports_created_file_and_folder() {
    let setup = Setup::new(false);
    let (_watcher, receiver) = setup.start();
    fs::write(setup.root.path().join(".junk"), "").unwrap();
    fs::create_dir(setup.root.path().join(".new-app")).unwrap();
    wait_for(
        &receiver,
        &[setup.reported(".junk"), setup.reported(".new-app")],
    );
}

#[test]
fn reports_entry_moved_in() {
    let setup = Setup::new(false);
    let outside = tempfile::tempdir_in(setup.root.path().parent().unwrap()).unwrap();
    fs::write(outside.path().join("moved"), "").unwrap();
    let (_watcher, receiver) = setup.start();
    fs::rename(
        outside.path().join("moved"),
        setup.root.path().join("moved"),
    )
    .unwrap();
    wait_for(&receiver, &[setup.reported("moved")]);
}

#[test]
fn recursive_reports_inside_new_folders() {
    let setup = Setup::new(true);
    let (_watcher, receiver) = setup.start();
    fs::create_dir(setup.root.path().join("a")).unwrap();
    // Give the watcher time to start watching the new folder.
    std::thread::sleep(Duration::from_millis(500));
    fs::write(setup.root.path().join("a").join("b"), "").unwrap();
    wait_for(&receiver, &[setup.reported("a"), setup.reported("a/b")]);
}

#[test]
fn reports_removed_entry() {
    let setup = Setup::new(false);
    fs::write(setup.root.path().join("doomed"), "").unwrap();
    let (_watcher, receiver) = setup.start();
    fs::remove_file(setup.root.path().join("doomed")).unwrap();
    wait_for(&receiver, &[setup.reported("doomed")]);
}

#[test]
fn missing_root_is_reported() {
    let setup = Setup::new(false);
    let path = setup.root.path().to_owned();
    let (sender, _receiver) = mpsc::channel();
    fs::remove_dir(&path).unwrap();
    let (_watcher, failed) = Watcher::start(&setup.roots, move |signal| {
        let _ = sender.send(signal);
    })
    .unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].path, path);
}
