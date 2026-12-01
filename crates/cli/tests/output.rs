use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

/// A reader that stops early, like `homekeeper check | head -1`, ends the
/// CLI quietly instead of with a panic.
#[test]
fn closed_output_ends_quietly() {
    let config = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    // Far more output than a pipe buffers, so the CLI is still writing when
    // the reader goes away.
    for index in 0..3000 {
        fs::write(root.path().join(format!("new-entry-{index:05}")), "").unwrap();
    }
    let text = format!("[[watch]]\npath = {:?}\n", root.path().to_str().unwrap());
    fs::write(config.path().join("config.toml"), text).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_homekeeper"))
        .arg("--config-dir")
        .arg(config.path())
        .arg("--state-dir")
        .arg(state.path())
        .arg("check")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    assert!(first.contains("new-entry-"), "{first}");
    let output = child.wait_with_output().unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    #[cfg(unix)]
    assert_eq!(output.status.code(), Some(141), "{stderr}");
}
