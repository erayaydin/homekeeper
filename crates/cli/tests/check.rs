use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

struct Setup {
    config: TempDir,
    state: TempDir,
    root: TempDir,
}

impl Setup {
    /// A config folder whose config watches a fresh temp folder with `extra`
    /// appended to its `[[watch]]` table.
    fn new(extra: &str) -> Self {
        let config = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let text = format!(
            "[[watch]]\npath = {:?}\n{extra}",
            root.path().to_str().unwrap()
        );
        fs::write(config.path().join("config.toml"), text).unwrap();
        Self {
            config,
            state,
            root,
        }
    }

    fn touch(&self, name: &str) {
        fs::write(self.root.path().join(name), "").unwrap();
    }

    fn check(&self) -> Output {
        homekeeper(self.config.path(), self.state.path(), &["check"])
    }
}

fn homekeeper(config_dir: &Path, state_dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_homekeeper"))
        .arg("--config-dir")
        .arg(config_dir)
        .arg("--state-dir")
        .arg(state_dir)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn nothing_new_exits_zero() {
    let setup = Setup::new("");
    let output = setup.check();
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("no new entries"));
}

#[test]
fn lists_new_entries_and_exits_one() {
    let setup = Setup::new("allow = [\"*.log\"]\n");
    setup.touch(".junk");
    setup.touch("debug.log");
    fs::create_dir(setup.root.path().join(".new-app")).unwrap();
    let output = setup.check();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let separator = std::path::MAIN_SEPARATOR;
    let root = setup.root.path().display();
    assert_eq!(
        stdout(&output),
        format!("{root}{separator}.junk\n{root}{separator}.new-app{separator}\n")
    );
    assert!(stderr(&output).contains("2 new entries"));
}

#[test]
fn no_files_are_allowed_unless_the_config_says_so() {
    let setup = Setup::new("");
    for name in [".DS_Store", "desktop.ini", "Thumbs.db"] {
        setup.touch(name);
    }
    let output = setup.check();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains("3 new entries"));
}

#[test]
fn root_rule_takes_back_global_rule() {
    let setup = Setup::new("allow = [\"!.DS_Store\"]\n");
    let config = setup.config.path().join("config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        format!("[global]\nallow = [\".DS_Store\"]\n\n{text}"),
    )
    .unwrap();
    setup.touch(".DS_Store");
    let output = setup.check();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stdout(&output).ends_with(".DS_Store\n"));
}

#[test]
fn warns_when_root_has_no_baseline() {
    let setup = Setup::new("");
    let output = setup.check();
    assert!(stderr(&output).contains("has no baseline yet"));
}

#[test]
fn baseline_entries_are_not_new() {
    let setup = Setup::new("");
    setup.touch(".bashrc");
    setup.touch(".junk");
    let store = homekeeper_core::store::Store::new(setup.config.path(), setup.state.path());
    let path = store.baseline_path(setup.root.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, ".bashrc\n").unwrap();
    let output = setup.check();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stdout(&output).ends_with(".junk\n"));
    assert!(!stdout(&output).contains(".bashrc"));
    assert!(!stderr(&output).contains("has no baseline yet"));
}

#[test]
fn missing_config_exits_two() {
    let empty = tempfile::tempdir().unwrap();
    let output = homekeeper(empty.path(), empty.path(), &["check"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("run `homekeeper init`"));
}

#[test]
fn missing_root_exits_two() {
    let setup = Setup::new("");
    let missing = setup.root.path().to_owned();
    drop(setup.root);
    let output = homekeeper(setup.config.path(), setup.state.path(), &["check"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains(&missing.display().to_string()));
}
