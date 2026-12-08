use std::fs;
use std::process::{Command, Output};

use tempfile::TempDir;

struct Setup {
    config: TempDir,
    state: TempDir,
}

impl Setup {
    /// A config that watches nothing yet.
    fn new() -> Self {
        let setup = Self {
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
        };
        fs::write(setup.config_file(), "# Keep this comment.\n").unwrap();
        setup
    }

    fn config_file(&self) -> std::path::PathBuf {
        self.config.path().join("config.toml")
    }

    fn run(&self, args: &[&str]) -> Output {
        let output = Command::new(env!("CARGO_BIN_EXE_homekeeper"))
            .arg("--config-dir")
            .arg(self.config.path())
            .arg("--state-dir")
            .arg(self.state.path())
            .args(args)
            .output()
            .unwrap();
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
        output
    }

    fn stdout(&self, args: &[&str]) -> String {
        String::from_utf8(self.run(args).stdout).unwrap()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn add_watches_folder_and_takes_baseline() {
    let setup = Setup::new();
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("old"), "").unwrap();
    let path = folder.path().to_str().unwrap();
    let output = setup.run(&["watch", "add", path]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("baseline of 1 entry"));
    assert!(
        fs::read_to_string(setup.config_file())
            .unwrap()
            .starts_with("# Keep this comment.\n")
    );
    assert_eq!(setup.stdout(&["check"]), "");
    fs::write(folder.path().join("new"), "").unwrap();
    assert!(setup.stdout(&["check"]).ends_with("new\n"));
}

#[test]
fn list_shows_folders() {
    let setup = Setup::new();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_str().unwrap();
    setup.run(&["watch", "add", path, "--recursive"]);
    assert_eq!(
        setup.stdout(&["watch", "list"]),
        format!("{path}\trecursive\t0 rules\tbaseline of 0\n")
    );
}

#[test]
fn add_rejects_folder_watched_already() {
    let setup = Setup::new();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_str().unwrap();
    setup.run(&["watch", "add", path]);
    let output = setup.run(&["watch", "add", path]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is watched twice"));
}

#[test]
fn add_rejects_missing_folder() {
    let setup = Setup::new();
    let folder = tempfile::tempdir().unwrap();
    let missing = folder.path().join("missing");
    let output = setup.run(&["watch", "add", missing.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is not a folder"));
}

#[test]
fn rm_stops_watching_and_deletes_baseline() {
    let setup = Setup::new();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_str().unwrap();
    setup.run(&["watch", "add", path]);
    let output = setup.run(&["watch", "rm", path]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(setup.stdout(&["watch", "list"]), "");
    let baselines = fs::read_dir(setup.state.path().join("baseline")).unwrap();
    assert_eq!(baselines.count(), 0);
}

#[test]
fn rm_rejects_unwatched_folder() {
    let setup = Setup::new();
    let folder = tempfile::tempdir().unwrap();
    let output = setup.run(&["watch", "rm", folder.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is not a watched folder"));
}

#[test]
fn status_without_daemon() {
    let setup = Setup::new();
    let folder = tempfile::tempdir().unwrap();
    setup.run(&["watch", "add", folder.path().to_str().unwrap()]);
    assert_eq!(
        setup.stdout(&["status"]),
        "daemon   not running\npaused   no\nfolders  1\npending  0\nlists    none\n"
    );
}
