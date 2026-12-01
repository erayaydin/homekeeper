//! The daemon loop on real folders, as the tray app runs it: on a thread of
//! its own, stopped through its control.

use std::fs;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use homekeeper_core::daemon::{Daemon, DaemonError, Event};
use homekeeper_core::store::{Store, StoreError};
use tempfile::TempDir;

struct Folders {
    root: TempDir,
    config: TempDir,
    state: TempDir,
}

impl Folders {
    fn new() -> Self {
        let folders = Self {
            root: tempfile::tempdir().unwrap(),
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
        };
        let text = format!(
            "[global]\nsettle_ms = 200\nbatch_ms = 200\n\n[[watch]]\npath = {:?}\n",
            folders.root.path().to_str().unwrap()
        );
        fs::write(folders.config.path().join("config.toml"), text).unwrap();
        folders
    }

    fn store(&self) -> Store {
        Store::new(self.config.path(), self.state.path())
    }
}

/// Runs a daemon on a thread, sending its events to the returned receiver.
fn start(
    folders: &Folders,
) -> (
    homekeeper_core::daemon::Control,
    mpsc::Receiver<Event>,
    thread::JoinHandle<Result<(), DaemonError>>,
) {
    let daemon = Daemon::new();
    let control = daemon.control();
    let (sender, events) = mpsc::channel();
    let store = folders.store();
    let home = folders.root.path().to_owned();
    let running = thread::spawn(move || {
        daemon.run(&store, &home, &|_| None, &mut |event| {
            let _ = sender.send(event);
        })
    });
    (control, events, running)
}

/// Waits for the first event `matches` accepts.
fn wait_for(events: &mpsc::Receiver<Event>, matches: impl Fn(&Event) -> bool) -> Event {
    loop {
        let event = events
            .recv_timeout(Duration::from_secs(10))
            .expect("no such event");
        if matches(&event) {
            return event;
        }
    }
}

#[test]
fn reports_new_entries_and_notifies_then_stops() {
    let folders = Folders::new();
    let (control, events, running) = start(&folders);
    wait_for(&events, |event| matches!(event, Event::Started { .. }));
    // FSEvents only reports changes made after its stream has started.
    thread::sleep(Duration::from_millis(500));
    fs::write(folders.root.path().join(".junk"), "").unwrap();
    let new = wait_for(&events, |event| matches!(event, Event::New(_)));
    let Event::New(item) = new else {
        unreachable!()
    };
    assert_eq!(item.path, std::path::Path::new(".junk"));
    let notify = wait_for(&events, |event| matches!(event, Event::Notify(_)));
    assert!(matches!(notify, Event::Notify(items) if items.len() == 1));
    control.stop();
    assert!(running.join().unwrap().is_ok());
}

#[test]
fn second_daemon_fails_while_first_runs() {
    let folders = Folders::new();
    let (control, events, running) = start(&folders);
    wait_for(&events, |event| matches!(event, Event::Started { .. }));
    let second = Daemon::new().run(
        &folders.store(),
        folders.root.path(),
        &|_| None,
        &mut |_| {},
    );
    assert!(matches!(
        second,
        Err(DaemonError::Store(StoreError::DaemonRunning { .. }))
    ));
    control.stop();
    running.join().unwrap().unwrap();
}
