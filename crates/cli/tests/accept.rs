use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use homekeeper_core::pending::Pending;
use homekeeper_core::store::Store;
use tempfile::TempDir;

struct Setup {
    config: TempDir,
    state: TempDir,
    root: TempDir,
}

impl Setup {
    /// An initialized setup whose root is recursive or not.
    fn new(recursive: bool) -> Self {
        let setup = Self {
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
            root: tempfile::tempdir().unwrap(),
        };
        let text = format!(
            "[[watch]]\npath = {:?}\nrecursive = {recursive}\n",
            setup.root.path().to_str().unwrap()
        );
        fs::write(setup.config.path().join("config.toml"), text).unwrap();
        assert_eq!(setup.run(&["baseline"]).status.code(), Some(0));
        setup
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

    fn path(&self, name: &str) -> String {
        self.root.path().join(name).to_str().unwrap().to_owned()
    }

    fn check_lines(&self) -> Vec<String> {
        let stdout = String::from_utf8(self.run(&["check"]).stdout).unwrap();
        stdout.lines().map(str::to_owned).collect()
    }

    /// Writes a pending list holding `names`, as the daemon would.
    fn set_pending(&self, names: &[&str]) {
        let store = Store::new(self.config.path(), self.state.path());
        let mut pending = Pending::default();
        for name in names {
            pending.insert(self.root.path(), Path::new(name), false);
        }
        store.save_pending(&pending).unwrap();
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn accepted_entry_is_no_longer_new() {
    let setup = Setup::new(false);
    fs::write(setup.root.path().join(".junk"), "").unwrap();
    fs::write(setup.root.path().join(".other"), "").unwrap();
    let output = setup.run(&["accept", &setup.path(".junk")]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("accepted"));
    assert_eq!(setup.check_lines(), [setup.path(".other")]);
}

#[test]
fn accepting_twice_says_so() {
    let setup = Setup::new(false);
    fs::write(setup.root.path().join(".junk"), "").unwrap();
    setup.run(&["accept", &setup.path(".junk")]);
    let output = setup.run(&["accept", &setup.path(".junk")]);
    assert!(stderr(&output).contains("was already accepted"));
}

#[test]
fn recursive_root_accepts_folder_contents() {
    let setup = Setup::new(true);
    fs::create_dir_all(setup.root.path().join("app/cache")).unwrap();
    fs::write(setup.root.path().join("app/cache/x"), "").unwrap();
    let output = setup.run(&["accept", &setup.path("app")]);
    assert!(stderr(&output).contains("and 2 entries inside it"));
    assert!(setup.check_lines().is_empty());
}

#[test]
fn rejects_path_outside_watched_folders() {
    let setup = Setup::new(false);
    let elsewhere = tempfile::tempdir().unwrap();
    let output = setup.run(&["accept", elsewhere.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is not inside a watched folder"));
}

#[test]
fn accepts_every_pending_entry() {
    let setup = Setup::new(false);
    for name in [".a", ".b", ".c"] {
        fs::write(setup.root.path().join(name), "").unwrap();
    }
    setup.set_pending(&[".a", ".b"]);
    let output = setup.run(&["accept", "--pending"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(setup.check_lines(), [setup.path(".c")]);
}

#[test]
fn pending_hides_accepted_entries() {
    let setup = Setup::new(false);
    fs::write(setup.root.path().join(".a"), "").unwrap();
    fs::write(setup.root.path().join(".b"), "").unwrap();
    setup.set_pending(&[".a", ".b"]);
    setup.run(&["accept", &setup.path(".a")]);
    let stdout = String::from_utf8(setup.run(&["pending"]).stdout).unwrap();
    assert_eq!(stdout, format!("{}\n", setup.path(".b")));
}

#[test]
fn needs_paths_or_pending() {
    let setup = Setup::new(false);
    assert_eq!(setup.run(&["accept"]).status.code(), Some(2));
}
