use std::fs;
use std::process::{Command, Output};

use tempfile::TempDir;

struct Setup {
    config: TempDir,
    state: TempDir,
    root: TempDir,
}

impl Setup {
    fn new() -> Self {
        Self {
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
            root: tempfile::tempdir().unwrap(),
        }
    }

    fn touch(&self, name: &str) {
        fs::write(self.root.path().join(name), "").unwrap();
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

    fn init(&self) -> Output {
        self.run(&["init", "--watch", self.root.path().to_str().unwrap()])
    }

    fn new_entries(&self) -> String {
        String::from_utf8(self.run(&["check"]).stdout).unwrap()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn init_creates_config_and_baseline() {
    let setup = Setup::new();
    setup.touch(".bashrc");
    let output = setup.init();
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("created"));
    assert!(stderr(&output).contains("baseline of 1 entry"));
    let config = fs::read_to_string(setup.config.path().join("config.toml")).unwrap();
    assert!(config.contains("[[watch]]"));
    assert_eq!(setup.new_entries(), "");
    let baselines = fs::read_dir(setup.state.path().join("baseline"))
        .unwrap()
        .count();
    assert_eq!(baselines, 1);
}

#[test]
fn check_after_init_reports_only_later_entries() {
    let setup = Setup::new();
    setup.touch(".bashrc");
    setup.init();
    setup.touch(".junk");
    let new = setup.new_entries();
    assert!(new.ends_with(".junk\n"), "{new}");
    assert!(!new.contains(".bashrc"));
}

#[test]
fn second_init_keeps_config_and_baseline() {
    let setup = Setup::new();
    setup.init();
    fs::write(setup.config.path().join("config.toml"), {
        let text = fs::read_to_string(setup.config.path().join("config.toml")).unwrap();
        text + "# mine\n"
    })
    .unwrap();
    setup.touch(".junk");
    let output = setup.init();
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("keeping the existing"));
    assert!(stderr(&output).contains("keeping its baseline"));
    let config = fs::read_to_string(setup.config.path().join("config.toml")).unwrap();
    assert!(config.ends_with("# mine\n"));
    assert!(setup.new_entries().ends_with(".junk\n"));
}

#[test]
fn baseline_command_accepts_current_entries() {
    let setup = Setup::new();
    setup.init();
    setup.touch(".junk");
    let output = setup.run(&["baseline", setup.root.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("baseline of 1 entry"));
    assert_eq!(setup.new_entries(), "");
}

#[test]
fn baseline_without_roots_takes_all() {
    let setup = Setup::new();
    setup.init();
    setup.touch(".junk");
    assert_eq!(setup.run(&["baseline"]).status.code(), Some(0));
    assert_eq!(setup.new_entries(), "");
}

#[test]
fn baseline_rejects_unwatched_folder() {
    let setup = Setup::new();
    setup.init();
    let other = tempfile::tempdir().unwrap();
    let output = setup.run(&["baseline", other.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is not a watched folder"));
}

#[test]
fn watch_path_with_dollar_sign_round_trips() {
    let setup = Setup::new();
    let weird = setup.root.path().join("$HOME");
    fs::create_dir(&weird).unwrap();
    let output = setup.run(&["init", "--watch", weird.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0));
    fs::write(weird.join(".junk"), "").unwrap();
    assert!(setup.new_entries().ends_with(".junk\n"));
}
