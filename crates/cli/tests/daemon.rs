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
            .homekeeper(&["daemon", "--no-notifications"])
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

    /// Waits for a stderr line starting with `prefix`.
    fn wait_stderr(&self, prefix: &str) {
        loop {
            let line = self
                .stderr
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("no {prefix:?} on stderr"));
            if line.starts_with(prefix) {
                return;
            }
        }
    }

    /// Asserts that nothing new is printed for a while.
    fn assert_quiet(&self, wait: Duration) {
        if let Ok(line) = self.stdout.recv_timeout(wait) {
            panic!("printed {line:?}");
        }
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

#[test]
fn second_daemon_refuses_to_start() {
    let folders = Folders::new(&[]);
    let _daemon = Daemon::start(&folders);
    let output = folders
        .homekeeper(&["daemon", "--no-notifications"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr.matches("another daemon is running").count(),
        1,
        "{stderr}"
    );
}

#[test]
fn second_daemon_skips_quietly_when_asked() {
    let folders = Folders::new(&[]);
    let _daemon = Daemon::start(&folders);
    let output = folders
        .homekeeper(&["daemon", "--no-notifications", "--skip-if-running"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stderr = String::from_utf8(output.stderr).unwrap();
    // Windows does not let the PID be read from the locked file.
    assert!(stderr.contains("is already watching"), "{stderr}");
}

#[test]
fn picks_up_new_allow_rule() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    let root = folders.root.path().to_str().unwrap().to_owned();
    let output = folders
        .homekeeper(&["allow", "*.log", "--root", &root])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    daemon.wait_stderr("reloaded");
    thread::sleep(Duration::from_millis(500));
    fs::write(folders.root.path().join("debug.log"), "").unwrap();
    fs::write(folders.root.path().join(".junk"), "").unwrap();
    assert_eq!(daemon.next_line(), folders.path(".junk"));
}

#[test]
fn accepted_entry_leaves_pending_file() {
    let folders = Folders::new(&[".junk"]);
    let daemon = Daemon::start(&folders);
    assert_eq!(daemon.next_line(), folders.path(".junk"));
    let accepted = folders
        .homekeeper(&["accept", &folders.path(".junk")])
        .output()
        .unwrap();
    assert_eq!(accepted.status.code(), Some(0));
    daemon.wait_stderr("reloaded");
    // The reload saves the pending list; give a slow machine a moment.
    let store = homekeeper_core::store::Store::new(folders.config.path(), folders.state.path());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !store.load_pending().unwrap().is_empty() {
        assert!(std::time::Instant::now() < deadline, "still pending");
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn listed_entry_leaves_pending_file() {
    let folders = Folders::new(&[".zshenv"]);
    let daemon = Daemon::start(&folders);
    assert_eq!(daemon.next_line(), folders.path(".zshenv"));
    let mut set = folders
        .homekeeper(&["lists", "set", "chezmoi"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let paths = format!("{}\n", folders.path(".zshenv"));
    std::io::Write::write_all(&mut set.stdin.take().unwrap(), paths.as_bytes()).unwrap();
    assert!(set.wait().unwrap().success());
    daemon.wait_stderr("reloaded");
    let store = homekeeper_core::store::Store::new(folders.config.path(), folders.state.path());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !store.load_pending().unwrap().is_empty() {
        assert!(std::time::Instant::now() < deadline, "still pending");
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn watches_root_added_to_config() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    let added = tempfile::tempdir().unwrap();
    let config = folders.config.path().join("config.toml");
    let text = fs::read_to_string(&config).unwrap()
        + &format!("\n[[watch]]\npath = {:?}\n", added.path().to_str().unwrap());
    fs::write(&config, text).unwrap();
    daemon.wait_stderr("reloaded; watching 2 folders");
    thread::sleep(Duration::from_millis(500));
    fs::write(added.path().join(".junk"), "").unwrap();
    assert_eq!(
        daemon.next_line(),
        format!("{}{MAIN_SEPARATOR}.junk", added.path().display())
    );
}

#[test]
fn keeps_running_on_invalid_config() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    fs::write(folders.config.path().join("config.toml"), "not toml [").unwrap();
    daemon.wait_stderr("warning: kept the previous config");
    fs::write(folders.root.path().join(".junk"), "").unwrap();
    assert_eq!(daemon.next_line(), folders.path(".junk"));
}

#[test]
fn status_shows_running_daemon() {
    let folders = Folders::new(&[".junk"]);
    let daemon = Daemon::start(&folders);
    assert_eq!(daemon.next_line(), folders.path(".junk"));
    let output = folders.homekeeper(&["status"]).output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with("daemon   running"), "{stdout}");
    assert!(stdout.contains("\npending  1\n"), "{stdout}");
}

#[test]
fn holds_back_new_entries_while_paused() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    let paused = folders.homekeeper(&["pause"]).output().unwrap();
    assert_eq!(paused.status.code(), Some(0));
    daemon.wait_stderr("alerts paused");
    fs::write(folders.root.path().join(".junk"), "").unwrap();
    daemon.assert_quiet(Duration::from_millis(1000));
    let resumed = folders.homekeeper(&["resume"]).output().unwrap();
    assert_eq!(resumed.status.code(), Some(0));
    daemon.wait_stderr("resumed; 1 new while paused");
    assert_eq!(daemon.next_line(), folders.path(".junk"));
}

#[test]
fn timed_pause_ends_by_itself() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    folders.homekeeper(&["pause", "2s"]).output().unwrap();
    daemon.wait_stderr("alerts paused");
    fs::write(folders.root.path().join(".junk"), "").unwrap();
    daemon.assert_quiet(Duration::from_millis(500));
    daemon.wait_stderr("resumed; 1 new while paused");
    assert_eq!(daemon.next_line(), folders.path(".junk"));
}

#[test]
fn entry_removed_during_pause_is_not_reported_after() {
    let folders = Folders::new(&[]);
    let daemon = Daemon::start(&folders);
    folders.homekeeper(&["pause"]).output().unwrap();
    daemon.wait_stderr("alerts paused");
    fs::write(folders.root.path().join(".swap"), "").unwrap();
    thread::sleep(Duration::from_millis(1000));
    fs::remove_file(folders.root.path().join(".swap")).unwrap();
    thread::sleep(Duration::from_millis(1000));
    folders.homekeeper(&["resume"]).output().unwrap();
    daemon.wait_stderr("resumed; nothing new while paused");
}
