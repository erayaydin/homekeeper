//! What starts Homekeeper at login: the app's own login entry, or the
//! command line tool's user service. Only one of them watches, whichever
//! starts first, so each mentions the other when both are set up.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::TITLE;

/// The systemd user unit of the service.
pub const SYSTEMD_UNIT: &str = "homekeeper.service";

/// The service's launchd label, which also names its file. Not `Homekeeper`:
/// the app's login entry is `Homekeeper.plist`, and macOS file names ignore
/// case, so the two would be one file.
pub const LAUNCHD_LABEL: &str = "in.yayd.era.homekeeper.daemon";

/// The Task Scheduler task of the service, and the registry value under
/// `HKCU\...\Run` that starts the app.
pub const WINDOWS_NAME: &str = TITLE;

/// `$XDG_CONFIG_HOME` when it is an absolute path, else `~/.config`.
pub fn xdg_config_home(home: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
}

/// The app's XDG autostart entry on Linux.
pub fn linux_app_entry(home: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    xdg_config_home(home, var)
        .join("autostart")
        .join(format!("{TITLE}.desktop"))
}

/// Where the service's systemd unit may be: in `$XDG_CONFIG_HOME` as this
/// process sees it, or in `~/.config`, since the user manager's may differ.
fn systemd_units(home: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut folders = vec![xdg_config_home(home, var), home.join(".config")];
    folders.dedup();
    folders
        .into_iter()
        .map(|folder| folder.join("systemd").join("user").join(SYSTEMD_UNIT))
        .collect()
}

fn launch_agent(home: &Path, name: &str) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{name}.plist"))
}

/// Whether the app is set to start at login.
pub fn app_starts_at_login(home: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> bool {
    if cfg!(windows) {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        succeeds(&["reg", "query", key, "/v", WINDOWS_NAME])
    } else if cfg!(target_os = "macos") {
        launch_agent(home, TITLE).exists()
    } else {
        linux_app_entry(home, var).exists()
    }
}

/// Whether the command line tool's user service is installed.
pub fn service_installed(home: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> bool {
    if cfg!(windows) {
        succeeds(&["schtasks", "/Query", "/TN", WINDOWS_NAME])
    } else if cfg!(target_os = "macos") {
        launch_agent(home, LAUNCHD_LABEL).exists()
    } else {
        systemd_units(home, var).iter().any(|unit| unit.exists())
    }
}

/// Runs `command` without a window, and tells whether it succeeded.
fn succeeds(command: &[&str]) -> bool {
    let mut process = std::process::Command::new(command[0]);
    process
        .args(&command[1..])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the app has no console to lend.
        process.creation_flags(0x0800_0000);
    }
    process.status().is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The tests that use it compare Unix paths.
    #[cfg(unix)]
    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), OsString::from(value)))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(known, _)| known == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[cfg(unix)]
    #[test]
    fn xdg_config_home_must_be_absolute() {
        let home = Path::new("/home/me");
        assert_eq!(
            xdg_config_home(home, &vars(&[("XDG_CONFIG_HOME", "/home/me/.local/etc")])),
            Path::new("/home/me/.local/etc")
        );
        assert_eq!(
            xdg_config_home(home, &vars(&[("XDG_CONFIG_HOME", "relative")])),
            Path::new("/home/me/.config")
        );
        assert_eq!(
            linux_app_entry(home, &vars(&[])),
            Path::new("/home/me/.config/autostart/Homekeeper.desktop")
        );
    }

    #[cfg(unix)]
    #[test]
    fn systemd_unit_is_looked_for_in_both_config_folders() {
        let home = Path::new("/home/me");
        assert_eq!(
            systemd_units(home, &vars(&[("XDG_CONFIG_HOME", "/home/me/.local/etc")])),
            [
                Path::new("/home/me/.local/etc/systemd/user/homekeeper.service"),
                Path::new("/home/me/.config/systemd/user/homekeeper.service"),
            ]
        );
        assert_eq!(systemd_units(home, &vars(&[])).len(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_the_app_entry_and_the_unit() {
        let home = tempfile::tempdir().unwrap();
        let none = vars(&[]);
        assert!(!app_starts_at_login(home.path(), &none));
        assert!(!service_installed(home.path(), &none));
        let entry = linux_app_entry(home.path(), &none);
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(&entry, "").unwrap();
        assert!(app_starts_at_login(home.path(), &none));
        let unit = &systemd_units(home.path(), &none)[0];
        std::fs::create_dir_all(unit.parent().unwrap()).unwrap();
        std::fs::write(unit, "").unwrap();
        assert!(service_installed(home.path(), &none));
    }
}
