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
    assert!(stdout.contains("--skip-if-running"), "{stdout}");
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

#[test]
fn dry_run_passes_variables_the_config_uses() {
    let config = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let watched = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("config.toml"),
        "[[watch]]\npath = \"$HOMEKEEPER_TEST_DIR\"\n\n[[watch]]\npath = \"${HOMEKEEPER_TEST_UNSET:-~}\"\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_homekeeper"))
        .arg("--config-dir")
        .arg(config.path())
        .arg("--state-dir")
        .arg(state.path())
        .args(["service", "install", "--dry-run"])
        .env("HOMEKEEPER_TEST_DIR", watched.path())
        .env_remove("HOMEKEEPER_TEST_UNSET")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("$HOMEKEEPER_TEST_UNSET is not set here"),
        "{stderr}"
    );
    if cfg!(windows) {
        assert!(stderr.contains("user environment variables"), "{stderr}");
    } else {
        assert!(
            stderr.contains("passing $HOMEKEEPER_TEST_DIR to the service"),
            "{stderr}"
        );
        let passed = if cfg!(target_os = "macos") {
            "<key>HOMEKEEPER_TEST_DIR</key>"
        } else {
            "Environment=\"HOMEKEEPER_TEST_DIR="
        };
        assert!(stdout.contains(passed), "{stdout}");
    }
}
