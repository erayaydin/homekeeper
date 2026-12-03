//! New versions of the app, through Tauri's updater. It can replace the
//! macOS app, the Windows installers' copy and the AppImage; copies from
//! Scoop, Homebrew or a Linux package are updated by those, so the app only
//! says how. When updates are on, the app looks for a new version a little
//! after it starts and every few hours, tells the person once per version,
//! and installs it when they choose.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::engine::{Engine, STATE_CHANGED};

/// How long after starting the first check waits.
const FIRST_CHECK: Duration = Duration::from_secs(30);
/// How often to check while the app runs.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Where the tray menu shows the update: below the status line.
const MENU_POSITION: usize = 1;
/// The release notes of a version, on GitHub.
const RELEASES: &str = "https://github.com/erayaydin/homekeeper/releases/tag/v";

pub struct Updates {
    app: AppHandle,
    /// Why this copy does not update itself, if it does not.
    managed: Option<String>,
    /// Where the switch is saved; `None` when there is no config folder.
    prefs: Option<PathBuf>,
    automatic: Mutex<bool>,
    state: Mutex<State>,
    menu: Menu<Wry>,
    menu_item: MenuItem<Wry>,
}

#[derive(Default)]
struct State {
    checking: bool,
    installing: bool,
    available: Option<Update>,
    /// When the last check ended, in milliseconds since the Unix epoch.
    checked_at: Option<u64>,
    error: Option<String>,
    /// The version the person was last told about, so they hear once.
    announced: Option<String>,
    in_menu: bool,
}

/// What Settings shows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    current: String,
    /// Why updates are off for this copy; `None` when the app updates itself.
    managed: Option<String>,
    automatic: bool,
    checking: bool,
    installing: bool,
    available: Option<String>,
    checked_at: Option<u64>,
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Prefs {
    automatic: bool,
}

impl Updates {
    pub fn start(app: &AppHandle, menu: Menu<Wry>, menu_item: MenuItem<Wry>) {
        let prefs = app
            .path()
            .app_config_dir()
            .ok()
            .map(|dir| dir.join("updates.json"));
        let automatic = prefs
            .as_deref()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<Prefs>(&text).ok())
            .is_none_or(|prefs| prefs.automatic);
        app.manage(Updates {
            app: app.clone(),
            managed: managed(),
            prefs,
            automatic: Mutex::new(automatic),
            state: Mutex::new(State::default()),
            menu,
            menu_item,
        });
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FIRST_CHECK);
            loop {
                let updates = app.state::<Updates>();
                if updates.managed.is_none() && updates.automatic() {
                    let _ = tauri::async_runtime::block_on(updates.check());
                }
                std::thread::sleep(CHECK_EVERY);
            }
        });
    }

    pub fn status(&self) -> Status {
        let state = self.state.lock().expect("updates lock");
        Status {
            current: self.app.package_info().version.to_string(),
            managed: self.managed.clone(),
            automatic: self.managed.is_none() && self.automatic(),
            checking: state.checking,
            installing: state.installing,
            available: state
                .available
                .as_ref()
                .map(|update| update.version.clone()),
            checked_at: state.checked_at,
            error: state.error.clone(),
        }
    }

    fn automatic(&self) -> bool {
        *self.automatic.lock().expect("automatic lock")
    }

    /// Turns the regular checks on or off, and checks at once when turned on.
    pub async fn set_automatic(&self, automatic: bool) -> Result<(), String> {
        if let Some(reason) = &self.managed {
            return Err(reason.clone());
        }
        if let Some(path) = &self.prefs {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir).map_err(|error| error.to_string())?;
            }
            let text = serde_json::to_string(&Prefs { automatic }).expect("prefs serialize");
            fs::write(path, text).map_err(|error| error.to_string())?;
        }
        *self.automatic.lock().expect("automatic lock") = automatic;
        self.changed();
        if automatic {
            self.check().await?;
        }
        Ok(())
    }

    /// Looks for a new version now.
    pub async fn check(&self) -> Result<(), String> {
        if let Some(reason) = &self.managed {
            return Err(reason.clone());
        }
        {
            let mut state = self.state.lock().expect("updates lock");
            if state.checking || state.installing {
                return Ok(());
            }
            state.checking = true;
            state.error = None;
        }
        self.changed();
        let found = match self.app.updater() {
            Ok(updater) => updater.check().await.map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };
        let announce = {
            let mut state = self.state.lock().expect("updates lock");
            state.checking = false;
            state.checked_at = Some(now_millis());
            match &found {
                Ok(update) => state.available = update.clone(),
                Err(error) => state.error = Some(format!("Cannot check for updates: {error}")),
            }
            let version = state
                .available
                .as_ref()
                .map(|update| update.version.clone());
            match version {
                Some(version) if state.announced.as_ref() != Some(&version) => {
                    state.announced = Some(version.clone());
                    let first_time = !state.in_menu;
                    state.in_menu = true;
                    Some((version, first_time))
                }
                _ => None,
            }
        };
        if let Some((version, first_time)) = announce {
            self.announce(&version, first_time);
        }
        self.changed();
        found.map(|_| ())
    }

    /// Downloads and installs the new version, then starts it.
    pub async fn install(&self) -> Result<(), String> {
        let update = {
            let mut state = self.state.lock().expect("updates lock");
            if state.installing {
                return Ok(());
            }
            let update = state
                .available
                .clone()
                .ok_or_else(|| "There is no new version to install".to_owned())?;
            state.installing = true;
            state.error = None;
            update
        };
        self.changed();
        // On Windows the installer takes over from here and starts the app
        // again; elsewhere the app restarts itself.
        match update.download_and_install(|_, _| {}, || {}).await {
            Ok(()) => {
                if let Some(engine) = self.app.try_state::<Engine>() {
                    engine.stop();
                }
                self.app.restart();
            }
            Err(error) => {
                let message = format!("Cannot install the update: {error}");
                let mut state = self.state.lock().expect("updates lock");
                state.installing = false;
                state.error = Some(message.clone());
                drop(state);
                self.changed();
                Err(message)
            }
        }
    }

    /// The release notes of the new version, or of this one.
    pub fn notes_url(&self) -> String {
        let state = self.state.lock().expect("updates lock");
        let version = state
            .available
            .as_ref()
            .map(|update| update.version.clone())
            .unwrap_or_else(|| self.app.package_info().version.to_string());
        format!("{RELEASES}{version}")
    }

    /// Tells the person about a new version: in the tray menu and once as a
    /// notification.
    fn announce(&self, version: &str, first_time: bool) {
        let title = crate::TITLE;
        let _ = self
            .menu_item
            .set_text(format!("Install {title} {version} and restart"));
        if first_time {
            let _ = self.menu.insert(&self.menu_item, MENU_POSITION);
        }
        let shown = self
            .app
            .notification()
            .builder()
            .title(format!("{title} {version} is available"))
            .body("Install it from the tray menu or Settings.")
            .extra(crate::VIEW, "settings")
            .show();
        if let Err(error) = shown {
            eprintln!("warning: cannot show notifications: {error}");
        }
    }

    fn changed(&self) {
        let _ = self.app.emit(STATE_CHANGED, ());
    }
}

/// Why this copy of the app does not update itself, if it does not.
fn managed() -> Option<String> {
    if cfg!(debug_assertions) {
        return Some("This is a development build, which does not update itself.".to_owned());
    }
    let exe = std::env::current_exe().ok()?;
    managed_by(
        std::env::consts::OS,
        &exe,
        &|name| std::env::var_os(name),
        &|path| path.exists(),
    )
}

/// Who updates the app at `exe` instead of the app, on `os`.
fn managed_by(
    os: &str,
    exe: &Path,
    var: &dyn Fn(&str) -> Option<OsString>,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<String> {
    match os {
        // Only the AppImage can be replaced; the .deb, the .rpm and the AUR
        // packages belong to the package manager.
        "linux" if var("APPIMAGE").is_none() => Some(
            "Installed by your package manager, which updates it. Only the AppImage updates itself."
                .to_owned(),
        ),
        "windows" if in_scoop(exe, var) => Some(
            "Installed with Scoop, which updates it: scoop update homekeeper-app".to_owned(),
        ),
        "macos" if in_homebrew(var, exists) => Some(
            "Installed with Homebrew, which updates it: brew upgrade --cask homekeeper-app"
                .to_owned(),
        ),
        _ => None,
    }
}

/// Whether Scoop installed the app: its apps live in `<scoop>\apps`, where
/// `<scoop>` is `$SCOOP`, `$SCOOP_GLOBAL`, or a folder named `scoop`.
fn in_scoop(exe: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> bool {
    let lower = |text: &str| text.replace('/', "\\").to_lowercase();
    let exe = lower(&exe.to_string_lossy());
    let roots = ["SCOOP", "SCOOP_GLOBAL"]
        .into_iter()
        .filter_map(var)
        .map(|root| {
            lower(&root.to_string_lossy())
                .trim_end_matches('\\')
                .to_owned()
        });
    exe.contains("\\scoop\\apps\\")
        || roots
            .into_iter()
            .any(|root| exe.starts_with(&format!("{root}\\apps\\")))
}

/// Whether Homebrew installed the app: its cask has a folder in the
/// Caskroom. The app itself sits in /Applications either way.
fn in_homebrew(var: &dyn Fn(&str) -> Option<OsString>, exists: &dyn Fn(&Path) -> bool) -> bool {
    let prefixes = var("HOMEBREW_PREFIX")
        .map(PathBuf::from)
        .into_iter()
        .chain(["/opt/homebrew", "/usr/local"].map(PathBuf::from));
    prefixes
        .map(|prefix| prefix.join("Caskroom").join("homekeeper-app"))
        .any(|cask| exists(&cask))
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    const NOTHING: &dyn Fn(&Path) -> bool = &|_| false;

    #[test]
    fn linux_updates_only_the_appimage() {
        let exe = Path::new("/usr/bin/homekeeper-app");
        assert!(managed_by("linux", exe, &vars(&[]), NOTHING).is_some());
        let appimage = vars(&[("APPIMAGE", "/home/me/Homekeeper.AppImage")]);
        assert_eq!(managed_by("linux", exe, &appimage, NOTHING), None);
    }

    #[test]
    fn windows_leaves_scoop_installs_to_scoop() {
        let scoop = Path::new(r"C:\Users\Me\scoop\apps\homekeeper-app\0.2.0\homekeeper-app.exe");
        let reason = managed_by("windows", scoop, &vars(&[]), NOTHING).unwrap();
        assert!(reason.contains("scoop update homekeeper-app"));
        let custom = Path::new(r"D:\Tools\apps\homekeeper-app\current\homekeeper-app.exe");
        assert!(
            managed_by(
                "windows",
                custom,
                &vars(&[("SCOOP", r"D:\Tools\")]),
                NOTHING
            )
            .is_some()
        );
        let installer = Path::new(r"C:\Users\Me\AppData\Local\Homekeeper\homekeeper-app.exe");
        assert_eq!(managed_by("windows", installer, &vars(&[]), NOTHING), None);
    }

    #[test]
    fn macos_leaves_homebrew_installs_to_homebrew() {
        let exe = Path::new("/Applications/Homekeeper.app/Contents/MacOS/homekeeper-app");
        assert_eq!(managed_by("macos", exe, &vars(&[]), NOTHING), None);
        let cask = |path: &Path| path == Path::new("/opt/homebrew/Caskroom/homekeeper-app");
        let reason = managed_by("macos", exe, &vars(&[]), &cask).unwrap();
        assert!(reason.contains("brew upgrade --cask homekeeper-app"));
        let custom = |path: &Path| path == Path::new("/brew/Caskroom/homekeeper-app");
        assert!(
            managed_by(
                "macos",
                exe,
                &vars(&[("HOMEBREW_PREFIX", "/brew")]),
                &custom
            )
            .is_some()
        );
    }
}
