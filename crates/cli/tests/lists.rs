use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

struct Setup {
    config: TempDir,
    state: TempDir,
    root: TempDir,
}

impl Setup {
    /// A config that watches `root`, with a baseline of nothing.
    fn new() -> Self {
        let setup = Self {
            config: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
            root: tempfile::tempdir().unwrap(),
        };
        let text = format!(
            "[[watch]]\npath = {:?}\n",
            setup.root.path().to_str().unwrap()
        );
        fs::write(setup.config.path().join("config.toml"), text).unwrap();
        assert_eq!(setup.run(&["baseline"], "").status.code(), Some(0));
        setup
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_homekeeper"))
            .arg("--config-dir")
            .arg(self.config.path())
            .arg("--state-dir")
            .arg(self.state.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
        output
    }

    fn stdout(&self, args: &[&str]) -> String {
        String::from_utf8(self.run(args, "").stdout).unwrap()
    }

    fn in_root(&self, name: &str) -> std::path::PathBuf {
        self.root.path().join(name)
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn lines(paths: &[&Path]) -> String {
    paths
        .iter()
        .map(|path| format!("{}\n", path.display()))
        .collect()
}

#[test]
fn set_list_covers_its_paths_in_check() {
    let setup = Setup::new();
    fs::write(setup.in_root(".zshenv"), "").unwrap();
    fs::write(setup.in_root(".junk"), "").unwrap();
    let output = setup.run(
        &["lists", "set", "chezmoi"],
        &lines(&[&setup.in_root(".zshenv")]),
    );
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("chezmoi: 1 path"));
    let check = setup.stdout(&["check"]);
    assert!(check.ends_with(".junk\n"), "{check}");
    assert!(!check.contains(".zshenv"), "{check}");
}

#[test]
fn show_lists_names_and_counts() {
    let setup = Setup::new();
    let paths = lines(&[&setup.in_root("a"), &setup.in_root("b")]);
    setup.run(&["lists", "set", "yadm"], &paths);
    setup.run(&["lists", "set", "chezmoi"], &paths);
    assert_eq!(
        setup.stdout(&["lists"]),
        "chezmoi\t2 paths\nyadm\t2 paths\n"
    );
    let status = setup.stdout(&["status"]);
    assert!(
        status.contains("lists    chezmoi (2 paths), yadm (2 paths)\n"),
        "{status}"
    );
}

#[test]
fn set_replaces_the_list() {
    let setup = Setup::new();
    setup.run(&["lists", "set", "chezmoi"], &lines(&[&setup.in_root("a")]));
    setup.run(&["lists", "set", "chezmoi"], &lines(&[&setup.in_root("b")]));
    let saved = fs::read_to_string(setup.state.path().join("lists").join("chezmoi.txt")).unwrap();
    assert_eq!(saved, lines(&[&setup.in_root("b")]));
}

#[test]
fn set_refuses_empty_input_and_keeps_the_list() {
    let setup = Setup::new();
    setup.run(&["lists", "set", "chezmoi"], &lines(&[&setup.in_root("a")]));
    let output = setup.run(&["lists", "set", "chezmoi"], "# nothing\n");
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("no paths on stdin"));
    assert_eq!(setup.stdout(&["lists"]), "chezmoi\t1 path\n");
}

#[test]
fn set_refuses_relative_paths_and_bad_names() {
    let setup = Setup::new();
    let output = setup.run(&["lists", "set", "chezmoi"], ".zshenv\n");
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("line 1 is not an absolute path"));
    let output = setup.run(&["lists", "set", "../x"], &lines(&[&setup.in_root("a")]));
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("is not a list name"));
    assert_eq!(setup.stdout(&["lists"]), "");
}

#[test]
fn rm_deletes_the_list() {
    let setup = Setup::new();
    setup.run(&["lists", "set", "chezmoi"], &lines(&[&setup.in_root("a")]));
    assert_eq!(
        setup.run(&["lists", "rm", "chezmoi"], "").status.code(),
        Some(0)
    );
    assert_eq!(setup.stdout(&["lists"]), "");
    let output = setup.run(&["lists", "rm", "chezmoi"], "");
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("no allow list named"));
}
