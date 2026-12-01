use std::fs;
use std::io::{BufRead, BufReader};
use std::path::MAIN_SEPARATOR;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

/// A running `homekeeper daemon`, killed when dropped.
struct Daemon {
    child: Child,
    stdout: mpsc::Receiver<String>,
    stderr: mpsc::Receiver<String>,
    root: TempDir,
    _config: TempDir,
    _state: TempDir,
}

impl Daemon {
    /// Starts the daemon on a fresh root holding `existing`, with a short
    /// settle delay, and waits until it watches.
    fn start(existing: &[&str]) -> Self {
        let config = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        for name in existing {
            fs::write(root.path().join(name), "").unwrap();
        }
        let text = format!(
            "[global]\nsettle_ms = 300\n\n[[watch]]\npath = {:?}\n",
            root.path().to_str().unwrap()
        );
        fs::write(config.path().join("config.toml"), text).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_homekeeper"))
            .arg("--config-dir")
            .arg(config.path())
            .arg("--state-dir")
            .arg(state.path())
            .arg("daemon")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let daemon = Self {
            stdout: lines(child.stdout.take().unwrap()),
            stderr: lines(child.stderr.take().unwrap()),
            child,
            root,
            _config: config,
            _state: state,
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

    fn path(&self, name: &str) -> String {
        format!("{}{MAIN_SEPARATOR}{name}", self.root.path().display())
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
    let daemon = Daemon::start(&[".junk"]);
    // Printed before "watching", so already waiting in the channel.
    assert_eq!(daemon.next_line(), daemon.path(".junk"));
}

#[test]
fn prints_entry_created_while_running() {
    let daemon = Daemon::start(&[]);
    fs::create_dir(daemon.root.path().join(".new-app")).unwrap();
    assert_eq!(
        daemon.next_line(),
        format!("{}{MAIN_SEPARATOR}", daemon.path(".new-app"))
    );
}

#[test]
fn skips_entry_removed_before_settling() {
    let daemon = Daemon::start(&[]);
    fs::write(daemon.root.path().join(".swap"), "").unwrap();
    fs::remove_file(daemon.root.path().join(".swap")).unwrap();
    fs::write(daemon.root.path().join(".kept"), "").unwrap();
    assert_eq!(daemon.next_line(), daemon.path(".kept"));
}
