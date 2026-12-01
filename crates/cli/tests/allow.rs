use std::fs;
use std::process::{Command, Output};

use tempfile::TempDir;

struct Setup {
    config: TempDir,
    state: TempDir,
    root: TempDir,
}

const HEADER: &str = "# Keep this comment.\n";

impl Setup {
    fn new() -> Self {
        let setup = Self {
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
            root: tempfile::tempdir().unwrap(),
        };
        let text = format!(
            "{HEADER}\n[[watch]]\npath = {:?}\n",
            setup.root.path().to_str().unwrap()
        );
        fs::write(setup.config_file(), text).unwrap();
        assert_eq!(setup.run(&["baseline"]).status.code(), Some(0));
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

    fn root(&self) -> &str {
        self.root.path().to_str().unwrap()
    }

    fn touch(&self, name: &str) {
        fs::write(self.root.path().join(name), "").unwrap();
    }

    fn check_lines(&self) -> Vec<String> {
        let stdout = String::from_utf8(self.run(&["check"]).stdout).unwrap();
        stdout.lines().map(str::to_owned).collect()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn root_rule_allows_matching_entries() {
    let setup = Setup::new();
    setup.touch("debug.log");
    setup.touch(".junk");
    let output = setup.run(&["allow", "*.log", "--root", setup.root()]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("allowed \"*.log\""));
    assert_eq!(setup.check_lines().len(), 1);
    let config = fs::read_to_string(setup.config_file()).unwrap();
    assert!(config.starts_with(HEADER), "{config}");
}

#[test]
fn global_rule_allows_matching_entries() {
    let setup = Setup::new();
    setup.touch(".DS_Store");
    assert_eq!(
        setup.run(&["allow", ".DS_Store", "--global"]).status.code(),
        Some(0)
    );
    assert!(setup.check_lines().is_empty());
}

#[test]
fn rule_already_there_is_not_added_twice() {
    let setup = Setup::new();
    setup.run(&["allow", "x", "--global"]);
    let before = fs::read_to_string(setup.config_file()).unwrap();
    let output = setup.run(&["allow", "x", "--global"]);
    assert!(stderr(&output).contains("was already allowed"));
    assert_eq!(fs::read_to_string(setup.config_file()).unwrap(), before);
}

#[test]
fn invalid_rule_leaves_config_alone() {
    let setup = Setup::new();
    let before = fs::read_to_string(setup.config_file()).unwrap();
    let output = setup.run(&["allow", "{a,b", "--global"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("invalid allow rule"));
    assert_eq!(fs::read_to_string(setup.config_file()).unwrap(), before);
}

#[test]
fn needs_root_or_global() {
    let setup = Setup::new();
    assert_eq!(setup.run(&["allow", "x"]).status.code(), Some(2));
}

#[test]
fn rejects_unwatched_root() {
    let setup = Setup::new();
    let elsewhere = tempfile::tempdir().unwrap();
    let output = setup.run(&["allow", "x", "--root", elsewhere.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is not a watched folder"));
}

#[cfg(unix)]
#[test]
fn symlinked_config_stays_a_symlink() {
    let setup = Setup::new();
    let dotfiles = tempfile::tempdir().unwrap();
    let real = dotfiles.path().join("config.toml");
    fs::rename(setup.config_file(), &real).unwrap();
    std::os::unix::fs::symlink(&real, setup.config_file()).unwrap();
    assert_eq!(
        setup.run(&["allow", "x", "--global"]).status.code(),
        Some(0)
    );
    assert!(
        fs::symlink_metadata(setup.config_file())
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(fs::read_to_string(&real).unwrap().contains("\"x\""));
}
