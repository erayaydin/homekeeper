use std::fs;
use std::io::{BufRead, BufReader};
use std::path::MAIN_SEPARATOR;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

/// The folders a daemon runs with, kept across restarts.
struct Folders {
    root: TempDir,
    config: TempDir,
    state: TempDir,
}

impl Folders {
    /// A fresh root holding `existing`, and a config with a short settle
    /// delay.
    fn new(existing: &[&str]) -> Self {
        let folders = Self {
            root: tempfile::tempdir().unwrap(),
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
        };
        for name in existing {
            fs::write(folders.root.path().join(name), "").unwrap();
        }
        let text = format!(
            "[global]\nsettle_ms = 300\n\n[[watch]]\npath = {:?}\n",
            folders.root.path().to_str().unwrap()
        );
        fs::write(folders.config.path().join("config.toml"), text).unwrap();
        folders
    }

    fn homekeeper(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_homekeeper"));
        command
            .arg("--config-dir")
            .arg(self.config.path())
            .arg("--state-dir")
            .arg(self.state.path())
            .args(args);
        command
    }

    fn path(&self, name: &str) -> String {
        format!("{}{MAIN_SEPARATOR}{name}", self.root.path().display())
    }
}

/// A running `homekeeper daemon`, killed when dropped.
struct Daemon {
    child: Child,
    stdout: mpsc::Receiver<String>,
    stderr: mpsc::Receiver<String>,
}

impl Daemon {
    /// Starts the daemon on `folders` and waits until it watches.
    fn start(folders: &Folders) -> Self {
        let mut child = folders
            .homekeeper(&["daemon"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let daemon = Self {
            stdout: lines(child.stdout.take().unwrap()),
            stderr: lines(child.stderr.take().unwrap()),
            child,
        };
        loop {
            let line = daemon
                .stderr
                .recv_timeout(Duration::from_secs(10))
                .expect("daemon did not start");
            if line.starts_with("watching") {
                break;
            }
        }
        // FSEvents only reports changes made after its stream has started.
        thread::sleep(Duration::from_millis(500));
        daemon
    }

    fn next_line(&self) -> String {
        self.stdout
            .recv_timeout(Duration::from_secs(10))
            .expect("no new entry printed")
    }

    fn stop(self) {
        drop(self);
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lines(stream: impl std::io::Read + Send + 'static) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    receiver
}

#[test]
fn prints_entries_found_at_start() {
    let folders = Folders::new(&[".junk"]);
    let daemon = Daemon::start(&folders);
    // Printed before "watching", so already waiting in the channel.
    assert_eq!(daemon.next_line(), folders.path(".junk"));
}

#[test]
fn prints_entry_created_while_running() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    fs::create_dir(folders.root.path().join(".new-app")).unwrap();
    assert_eq!(
        daemon.next_line(),
        format!("{}{MAIN_SEPARATOR}", folders.path(".new-app"))
    );
}

#[test]
fn skips_entry_removed_before_settling() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    fs::write(folders.root.path().join(".swap"), "").unwrap();
    fs::remove_file(folders.root.path().join(".swap")).unwrap();
    fs::write(folders.root.path().join(".kept"), "").unwrap();
    assert_eq!(daemon.next_line(), folders.path(".kept"));
}

#[test]
fn restart_does_not_report_pending_items_again() {
    let folders = Folders::new(&[".junk"]);
    let daemon = Daemon::start(&folders);
    assert_eq!(daemon.next_line(), folders.path(".junk"));
    daemon.stop();
    let daemon = Daemon::start(&folders);
    fs::write(folders.root.path().join(".later"), "").unwrap();
    assert_eq!(daemon.next_line(), folders.path(".later"));
}

#[test]
fn removed_pending_item_is_reported_again_after_restart() {
    let folders = Folders::new(&[".junk"]);
    let daemon = Daemon::start(&folders);
    assert_eq!(daemon.next_line(), folders.path(".junk"));
    fs::remove_file(folders.root.path().join(".junk")).unwrap();
    // Let the removal settle and be saved.
    thread::sleep(Duration::from_millis(1000));
    daemon.stop();
    fs::write(folders.root.path().join(".junk"), "").unwrap();
    let daemon = Daemon::start(&folders);
    assert_eq!(daemon.next_line(), folders.path(".junk"));
}

#[test]
fn pending_lists_reported_items() {
    let folders = Folders::new(&[".junk"]);
    let daemon = Daemon::start(&folders);
    assert_eq!(daemon.next_line(), folders.path(".junk"));
    let output = folders.homekeeper(&["pending"]).output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{}\n", folders.path(".junk"))
    );
}

#[test]
fn pending_is_empty_before_any_daemon() {
    let folders = Folders::new(&[".junk"]);
    let output = folders.homekeeper(&["pending"]).output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"");
}
