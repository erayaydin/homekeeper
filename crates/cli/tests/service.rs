//! Only the dry run: installing for real would change this machine.

use std::process::Command;

#[test]
fn dry_run_prints_definition_with_folders() {
    let config = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_homekeeper"))
        .arg("--config-dir")
        .arg(config.path())
        .arg("--state-dir")
        .arg(state.path())
        .args(["service", "install", "--dry-run"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("daemon"), "{stdout}");
    assert!(stdout.contains("--config-dir"), "{stdout}");
    assert!(stdout.contains(state.path().file_name().unwrap().to_str().unwrap()));
    let installer = if cfg!(target_os = "macos") {
        "$ launchctl bootstrap"
    } else if cfg!(windows) {
        "$ schtasks /Create"
    } else {
        "$ systemctl --user enable --now homekeeper.service"
    };
    assert!(stdout.contains(installer), "{stdout}");
}
