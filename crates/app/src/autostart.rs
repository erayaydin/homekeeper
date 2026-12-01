//! Starting the app at login. On Linux the app writes its XDG autostart
//! entry itself, in `$XDG_CONFIG_HOME/autostart` as the spec says; the
//! autostart plugin, used on macOS and Windows, always writes to
//! `~/.config/autostart`.

#[cfg(target_os = "linux")]
pub use linux::{is_enabled, set_enabled};

#[cfg(not(target_os = "linux"))]
pub use other::{is_enabled, set_enabled};

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};
    use std::{env, fs, io};

    use tauri::AppHandle;

    pub fn is_enabled(_app: &AppHandle) -> Result<bool, String> {
        Ok(entry_path()?.exists())
    }

    pub fn set_enabled(_app: &AppHandle, enabled: bool) -> Result<(), String> {
        let path = entry_path()?;
        let result = if enabled {
            let program = program()?;
            path.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&path, entry(crate::TITLE, &program)))
        } else {
            match fs::remove_file(&path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                other => other,
            }
        };
        result.map_err(|error| format!("{}: {error}", path.display()))
    }

    fn entry_path() -> Result<PathBuf, String> {
        let config = autostart_folder(
            env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            env::home_dir().ok_or("cannot find the home folder")?,
        );
        Ok(config.join(format!("{}.desktop", crate::TITLE)))
    }

    /// `$XDG_CONFIG_HOME/autostart` when that is an absolute path, else
    /// `~/.config/autostart`.
    fn autostart_folder(config_home: Option<PathBuf>, home: PathBuf) -> PathBuf {
        config_home
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"))
            .join("autostart")
    }

    /// The program to start: the AppImage file when run from one, since the
    /// running binary sits in a mount that is gone after it exits.
    fn program() -> Result<PathBuf, String> {
        match env::var_os("APPIMAGE") {
            Some(appimage) => Ok(PathBuf::from(appimage)),
            None => env::current_exe().map_err(|error| error.to_string()),
        }
    }

    fn entry(name: &str, program: &Path) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={}\nX-GNOME-Autostart-enabled=true\n",
            quote(&program.to_string_lossy())
        )
    }

    /// Quotes a word for an `Exec=` line, as the desktop entry spec asks.
    fn quote(word: &str) -> String {
        let mut quoted = String::from("\"");
        for c in word.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        quoted.push('"');
        quoted.replace('%', "%%")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn follows_xdg_config_home() {
            assert_eq!(
                autostart_folder(Some("/home/me/.local/etc".into()), "/home/me".into()),
                Path::new("/home/me/.local/etc/autostart")
            );
            assert_eq!(
                autostart_folder(None, "/home/me".into()),
                Path::new("/home/me/.config/autostart")
            );
            assert_eq!(
                autostart_folder(Some("relative".into()), "/home/me".into()),
                Path::new("/home/me/.config/autostart")
            );
        }

        #[test]
        fn writes_a_quoted_entry() {
            assert_eq!(
                entry("Homekeeper", Path::new("/opt/My Apps/hk$1")),
                "[Desktop Entry]\nType=Application\nName=Homekeeper\nExec=\"/opt/My Apps/hk\\$1\"\nX-GNOME-Autostart-enabled=true\n"
            );
            assert_eq!(quote("100%"), "\"100%%\"");
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod other {
    use tauri::AppHandle;
    use tauri_plugin_autostart::ManagerExt;

    pub fn is_enabled(app: &AppHandle) -> Result<bool, String> {
        app.autolaunch()
            .is_enabled()
            .map_err(|error| error.to_string())
    }

    pub fn set_enabled(app: &AppHandle, enabled: bool) -> Result<(), String> {
        let manager = app.autolaunch();
        if enabled {
            manager.enable()
        } else {
            manager.disable()
        }
        .map_err(|error| error.to_string())
    }
}
