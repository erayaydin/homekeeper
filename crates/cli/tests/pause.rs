use std::fs;
use std::process::{Command, Output};

use tempfile::TempDir;

struct Setup {
    config: TempDir,
    state: TempDir,
}

impl Setup {
    fn new() -> Self {
        let setup = Self {
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
        };
        fs::write(setup.config.path().join("config.toml"), "").unwrap();
        setup
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_homekeeper"))
            .arg("--config-dir")
            .arg(self.config.path())
            .arg("--state-dir")
            .arg(self.state.path())
            .args(args)
            .output()
            .unwrap()
    }

    fn status_line(&self, name: &str) -> String {
        let stdout = String::from_utf8(self.run(&["status"]).stdout).unwrap();
        stdout
            .lines()
            .find(|line| line.starts_with(name))
            .unwrap_or_else(|| panic!("no {name} in {stdout}"))
            .to_owned()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn pause_until_resumed() {
    let setup = Setup::new();
    let output = setup.run(&["pause"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("paused until `homekeeper resume`"));
    assert_eq!(
        setup.status_line("paused"),
        "paused   until `homekeeper resume`"
    );
    assert!(stderr(&setup.run(&["resume"])).contains("resumed"));
    assert_eq!(setup.status_line("paused"), "paused   no");
}

#[test]
fn pause_for_a_while() {
    let setup = Setup::new();
    let output = setup.run(&["pause", "1h30m"]);
    assert!(
        stderr(&output).contains("paused for another 1h 30m"),
        "{}",
        stderr(&output)
    );
    assert!(
        setup
            .status_line("paused")
            .starts_with("paused   for another 1h")
    );
}

#[test]
fn resume_without_pause_says_so() {
    let setup = Setup::new();
    assert!(stderr(&setup.run(&["resume"])).contains("were not paused"));
}

#[test]
fn rejects_bad_duration() {
    let setup = Setup::new();
    let output = setup.run(&["pause", "soon"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is not a duration"));
}
