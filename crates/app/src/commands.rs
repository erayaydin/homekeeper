//! What the window's UI can ask of the app.

use std::path::{Path, PathBuf};

use homekeeper_core::accept::{Target, accept as accept_targets};
use homekeeper_core::allow::Case;
use homekeeper_core::batch::tilde;
use homekeeper_core::check::baseline_root;
use homekeeper_core::config::{
    Config, default_allow, existing_default_roots, template, watch_path_text,
};
use homekeeper_core::edit::{
    Scope, add_root, allow as allow_rules, remove_root, remove_rules, set_global_number,
    set_recursive,
};
use homekeeper_core::login;
use homekeeper_core::pause::Pause;
use homekeeper_core::roots::Roots;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::activity::{Activity, Kind};
use crate::engine::Engine;
use crate::updates::{Status as UpdateStatus, Updates};

/// A pending entry, as the UI shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingEntry {
    /// The watched folder as the config has it; identifies the root.
    root: String,
    /// The watched folder for people, with `~`.
    root_shown: String,
    /// Path relative to the root, with `/` between folders.
    path: String,
    is_dir: bool,
}

/// An entry the UI acts on: [`PendingEntry::root`] and [`PendingEntry::path`].
#[derive(Deserialize)]
pub struct EntryRef {
    root: String,
    path: String,
}

impl EntryRef {
    fn full_path(&self) -> PathBuf {
        Path::new(&self.root).join(self.path.split('/').collect::<PathBuf>())
    }
}

#[tauri::command]
pub fn pending(engine: State<'_, Engine>) -> Result<Vec<PendingEntry>, String> {
    let roots = load_roots(&engine)?;
    let pending = engine
        .store()
        .load_pending()
        .map_err(|error| error.to_string())?;
    Ok(roots
        .still_pending(&pending)
        .into_iter()
        .filter(|item| std::fs::symlink_metadata(item.root.join(&item.path)).is_ok())
        .map(|item| PendingEntry {
            root: item.root.to_string_lossy().into_owned(),
            root_shown: tilde(&item.root, Some(engine.home())),
            path: item
                .path
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/"),
            is_dir: item.is_dir,
        })
        .collect())
}

#[tauri::command]
pub fn accept(engine: State<'_, Engine>, entries: Vec<EntryRef>) -> Result<(), String> {
    let roots = load_roots(&engine)?;
    let targets = entries
        .iter()
        .map(|entry| {
            let root = roots
                .find(Path::new(&entry.root))
                .ok_or_else(|| format!("{} is not a watched folder", entry.root))?;
            Ok(Target {
                root,
                path: entry.path.split('/').collect::<PathBuf>(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (_, problems) = accept_targets(&roots, engine.store(), Case::platform(), &targets)
        .map_err(|error| error.to_string())?;
    for error in problems.unreadable {
        eprintln!("warning: {error}");
    }
    for entry in &entries {
        engine.activity().push(
            Kind::Action,
            format!("Accepted {}", engine.shown(&entry.full_path())),
        );
    }
    engine.changed();
    Ok(())
}

/// Shows the entry in the file manager.
#[tauri::command]
pub fn reveal(app: AppHandle, entry: EntryRef) -> Result<(), String> {
    app.opener()
        .reveal_item_in_dir(entry.full_path())
        .map_err(|error| error.to_string())
}

/// Moves the entries to the system trash.
#[tauri::command]
pub fn trash(engine: State<'_, Engine>, entries: Vec<EntryRef>) -> Result<(), String> {
    trash::delete_all(entries.iter().map(EntryRef::full_path))
        .map_err(|error| error.to_string())?;
    for entry in &entries {
        engine.activity().push(
            Kind::Action,
            format!("Moved {} to the trash", engine.shown(&entry.full_path())),
        );
    }
    engine.changed();
    Ok(())
}

/// Adds `rule` to the allow rules of the watched folder `root`, or to the
/// global ones without `root`. Returns whether it was added, not there
/// already.
#[tauri::command]
pub fn allow(
    engine: State<'_, Engine>,
    root: Option<String>,
    rule: String,
) -> Result<bool, String> {
    let (rule_shown, root_shown) = (rule.clone(), root.clone());
    let added = allow_rules(
        engine.store(),
        engine.home(),
        var,
        Case::platform(),
        &scope(root),
        &[rule],
    )
    .map_err(|error| error.to_string())?;
    engine.activity().push(
        Kind::Action,
        format!(
            "Allowed {rule_shown} {}",
            place(&engine, root_shown.as_deref())
        ),
    );
    engine.changed();
    Ok(added.first().copied().unwrap_or(false))
}

/// Removes `rule` from the allow rules of the watched folder `root`, or
/// from the global ones without `root`.
#[tauri::command]
pub fn remove_rule(
    engine: State<'_, Engine>,
    root: Option<String>,
    rule: String,
) -> Result<(), String> {
    let (rule_shown, root_shown) = (rule.clone(), root.clone());
    remove_rules(engine.store(), engine.home(), var, &scope(root), &[rule])
        .map_err(|error| error.to_string())?;
    engine.activity().push(
        Kind::Action,
        format!(
            "Removed rule {rule_shown} {}",
            place(&engine, root_shown.as_deref())
        ),
    );
    engine.changed();
    Ok(())
}

/// Where a rule applies, for the activity log.
fn place(engine: &Engine, root: Option<&str>) -> String {
    match root {
        Some(root) => format!("in {}", engine.shown(Path::new(root))),
        None => "everywhere".to_owned(),
    }
}

fn scope(root: Option<String>) -> Scope {
    match root {
        Some(root) => Scope::Root(PathBuf::from(root)),
        None => Scope::Global,
    }
}

/// The allow rules, as the UI shows them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    global: Vec<String>,
    folders: Vec<FolderRules>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRules {
    root: String,
    root_shown: String,
    rules: Vec<String>,
}

#[tauri::command]
pub fn rules(engine: State<'_, Engine>) -> Result<Rules, String> {
    let config = load_config(&engine)?;
    Ok(Rules {
        global: config.allow.clone(),
        folders: config
            .roots
            .iter()
            .map(|root| FolderRules {
                root: root.path.to_string_lossy().into_owned(),
                root_shown: tilde(&root.path, Some(engine.home())),
                rules: root.allow.clone(),
            })
            .collect(),
    })
}

/// An allow list, as the UI shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowList {
    name: String,
    /// How many paths it has.
    paths: usize,
    /// When it last changed, in milliseconds since the Unix epoch.
    changed: Option<u64>,
}

#[tauri::command]
pub fn lists(engine: State<'_, Engine>) -> Result<Vec<AllowList>, String> {
    let store = engine.store();
    let lists = store.load_lists().map_err(|error| error.to_string())?;
    Ok(lists
        .into_iter()
        .map(|list| AllowList {
            changed: modified(&store.list_path(&list.name)),
            paths: list.paths.len(),
            name: list.name,
        })
        .collect())
}

/// When the file at `path` last changed, in milliseconds since the Unix
/// epoch.
fn modified(path: &Path) -> Option<u64> {
    let time = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()?;
    let since = time.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// The entries in the watched folder's baseline, with `/` between folders.
#[tauri::command]
pub fn baseline(engine: State<'_, Engine>, root: String) -> Result<Vec<String>, String> {
    let baseline = engine
        .store()
        .load_baseline(Path::new(&root), Case::platform())
        .map_err(|error| error.to_string())?;
    Ok(baseline
        .map(|baseline| {
            baseline
                .paths()
                .map(|path| {
                    path.iter()
                        .map(|part| part.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .collect()
        })
        .unwrap_or_default())
}

/// A watched folder, as the UI shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// The folder as the config has it; identifies it.
    root: String,
    root_shown: String,
    recursive: bool,
    /// Allow rules that apply, global ones included.
    rules: usize,
    /// Entries in its baseline, or `None` without one.
    baseline: Option<usize>,
}

#[tauri::command]
pub fn folders(engine: State<'_, Engine>) -> Result<Vec<Folder>, String> {
    let config = load_config(&engine)?;
    let roots = Roots::load(&config, engine.store(), Case::platform())
        .map_err(|error| error.to_string())?;
    Ok(roots
        .iter()
        .map(|root| Folder {
            root: root.root.path.to_string_lossy().into_owned(),
            root_shown: tilde(&root.root.path, Some(engine.home())),
            recursive: root.root.recursive,
            rules: config.allow.len() + root.root.allow.len(),
            baseline: root.has_baseline.then(|| root.baseline.len()),
        })
        .collect())
}

/// Asks for a folder, watches it and takes its baseline. Returns whether a
/// folder was picked. Async, so the dialog does not block the main thread.
#[tauri::command]
pub async fn add_folder(app: AppHandle, recursive: bool) -> Result<bool, String> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Watch a folder")
        .blocking_pick_folder()
    else {
        return Ok(false);
    };
    let path: PathBuf = picked
        .into_path()
        .map_err(|error| error.to_string())?
        .components()
        .collect();
    let engine = app.state::<Engine>();
    let text = watch_path_text(&path, engine.home())
        .ok_or_else(|| format!("{} is not valid Unicode", path.display()))?;
    add_root(engine.store(), engine.home(), var, &text, recursive)
        .map_err(|error| error.to_string())?;
    take_baseline(&engine, &path)?;
    engine.activity().push(
        Kind::Action,
        format!("Started watching {}", engine.shown(&path)),
    );
    engine.changed();
    Ok(true)
}

/// Stops watching the folder and deletes its baseline.
#[tauri::command]
pub fn remove_folder(engine: State<'_, Engine>, root: String) -> Result<(), String> {
    let root = PathBuf::from(root);
    remove_root(engine.store(), engine.home(), var, &root).map_err(|error| error.to_string())?;
    engine
        .store()
        .remove_baseline(&root)
        .map_err(|error| error.to_string())?;
    engine.activity().push(
        Kind::Action,
        format!("Stopped watching {}", engine.shown(&root)),
    );
    engine.changed();
    Ok(())
}

/// Makes the folder recursive or not, and takes its baseline again.
#[tauri::command]
pub fn set_folder_recursive(
    engine: State<'_, Engine>,
    root: String,
    recursive: bool,
) -> Result<(), String> {
    let root = PathBuf::from(root);
    set_recursive(engine.store(), engine.home(), var, &root, recursive)
        .map_err(|error| error.to_string())?;
    take_baseline(&engine, &root)?;
    engine.activity().push(
        Kind::Action,
        format!(
            "Made {} {}",
            engine.shown(&root),
            if recursive { "recursive" } else { "shallow" }
        ),
    );
    engine.changed();
    Ok(())
}

/// Takes the folder's baseline again, accepting everything in it now.
#[tauri::command]
pub fn retake_baseline(engine: State<'_, Engine>, root: String) -> Result<(), String> {
    take_baseline(&engine, Path::new(&root))?;
    engine.activity().push(
        Kind::Action,
        format!(
            "Took the baseline of {} again",
            engine.shown(Path::new(&root))
        ),
    );
    engine.changed();
    Ok(())
}

fn take_baseline(engine: &Engine, root: &Path) -> Result<(), String> {
    let config = load_config(engine)?;
    let watched = config
        .roots
        .iter()
        .find(|watched| watched.path == root)
        .ok_or_else(|| format!("{} is not a watched folder", root.display()))?;
    let (_, problems) = baseline_root(&config, watched, engine.store(), Case::platform())
        .map_err(|error| error.to_string())?;
    for error in problems.unreadable {
        eprintln!("warning: {error}");
    }
    Ok(())
}

fn var(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name)
}

fn load_config(engine: &Engine) -> Result<Config, String> {
    engine
        .store()
        .load_config(engine.home(), var)
        .map_err(|error| error.to_string())
}

fn load_roots(engine: &Engine) -> Result<Roots, String> {
    Roots::load(&load_config(engine)?, engine.store(), Case::platform())
        .map_err(|error| error.to_string())
}

/// The activity log, and whether a `homekeeper daemon` runs the engine
/// instead, so the log misses its events.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityView {
    attached: bool,
    entries: Vec<Activity>,
}

#[tauri::command]
pub fn activity(engine: State<'_, Engine>) -> ActivityView {
    ActivityView {
        attached: engine.is_attached(),
        entries: engine.activity().list(),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    status: String,
    settle_ms: u64,
    batch_ms: u64,
    /// Whether alerts are paused now.
    paused: bool,
    /// When a timed pause ends, in milliseconds since the Unix epoch.
    paused_until: Option<u64>,
}

#[tauri::command]
pub fn settings(engine: State<'_, Engine>) -> Result<Settings, String> {
    let config = load_config(&engine)?;
    let now = std::time::SystemTime::now();
    let pause = engine
        .store()
        .load_pause()
        .map_err(|error| error.to_string())?
        .filter(|pause| pause.active(now));
    let paused_until = match pause {
        Some(Pause::Until(end)) => end
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|since| since.as_millis() as u64),
        _ => None,
    };
    Ok(Settings {
        status: engine.status_line(),
        settle_ms: config.settle.as_millis() as u64,
        batch_ms: config.batch.as_millis() as u64,
        paused: pause.is_some(),
        paused_until,
    })
}

/// The longest settle delay or batch window, in milliseconds.
const LONGEST: u64 = 60 * 60 * 1000;

/// Sets `settle_ms` and `batch_ms`; `None` brings back a default.
#[tauri::command]
pub fn set_timing(
    engine: State<'_, Engine>,
    settle_ms: Option<u64>,
    batch_ms: Option<u64>,
) -> Result<(), String> {
    for (key, value) in [("settle_ms", settle_ms), ("batch_ms", batch_ms)] {
        if value.is_some_and(|value| value > LONGEST) {
            return Err(format!("{key} can be at most an hour ({LONGEST})"));
        }
        set_global_number(engine.store(), engine.home(), var, key, value)
            .map_err(|error| error.to_string())?;
    }
    engine.activity().push(Kind::Action, "Changed the timing");
    engine.changed();
    Ok(())
}

/// Pauses alerts for `minutes`, or until resumed without it.
#[tauri::command]
pub fn pause(engine: State<'_, Engine>, minutes: Option<u64>) -> Result<(), String> {
    let duration = minutes.map(|minutes| std::time::Duration::from_secs(minutes * 60));
    let pause = Pause::starting(std::time::SystemTime::now(), duration);
    engine
        .store()
        .save_pause(&pause)
        .map_err(|error| error.to_string())?;
    let how = match minutes {
        Some(minutes) => format!("for {minutes} minutes"),
        None => "until resumed".to_owned(),
    };
    engine
        .activity()
        .push(Kind::Action, format!("Paused alerts {how}"));
    engine.changed();
    Ok(())
}

#[tauri::command]
pub fn resume(engine: State<'_, Engine>) -> Result<(), String> {
    engine
        .store()
        .clear_pause()
        .map_err(|error| error.to_string())?;
    engine.activity().push(Kind::Action, "Resumed alerts");
    engine.changed();
    Ok(())
}

/// A folder the first-run setup offers.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// As written in the config, e.g. `~/.config`.
    path: String,
    shown: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupState {
    needed: bool,
    suggestions: Vec<Suggestion>,
}

/// Whether the first-run setup is needed, and the default folders that
/// exist on this machine.
#[tauri::command]
pub fn setup_state(engine: State<'_, Engine>) -> SetupState {
    let suggestions = existing_default_roots(engine.home(), var)
        .into_iter()
        .map(|path| {
            let shown = homekeeper_core::expand::expand(&path, engine.home(), var)
                .map(|expanded| engine.shown(&expanded))
                .unwrap_or_else(|_| path.clone());
            Suggestion { path, shown }
        })
        .collect();
    SetupState {
        needed: engine.needs_setup(),
        suggestions,
    }
}

/// Asks for a folder, for the first-run setup. Async, so the dialog does not
/// block the main thread.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<Suggestion>, String> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Watch a folder")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let path: PathBuf = picked
        .into_path()
        .map_err(|error| error.to_string())?
        .components()
        .collect();
    let engine = app.state::<Engine>();
    let written = watch_path_text(&path, engine.home())
        .ok_or_else(|| format!("{} is not valid Unicode", path.display()))?;
    Ok(Some(Suggestion {
        path: written,
        shown: engine.shown(&path),
    }))
}

/// Writes the first config, watching `paths` (as written in the config),
/// and takes their baselines: what is in them now is accepted.
#[tauri::command]
pub fn set_up(engine: State<'_, Engine>, paths: Vec<String>) -> Result<(), String> {
    if paths.is_empty() {
        return Err("Pick at least one folder".into());
    }
    let created = engine
        .store()
        .create_config(&template(&paths, default_allow()))
        .map_err(|error| error.to_string())?;
    if !created {
        return Err(format!("{} is set up already", crate::TITLE));
    }
    let config = load_config(&engine)?;
    for root in &config.roots {
        take_baseline(&engine, &root.path)?;
    }
    let count = config.roots.len();
    let folders = if count == 1 { "folder" } else { "folders" };
    engine
        .activity()
        .push(Kind::Action, format!("Set up {count} {folders}"));
    engine.changed();
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Autostart {
    enabled: bool,
    /// A development build registers itself, not the installed app.
    dev_build: bool,
    /// On Linux, some desktops and window managers run no login apps by
    /// themselves.
    linux: bool,
    /// The command line tool's user service is installed, and starts at
    /// login too.
    service_installed: bool,
}

#[tauri::command]
pub fn autostart(app: AppHandle) -> Result<Autostart, String> {
    Ok(Autostart {
        enabled: crate::autostart::is_enabled(&app)?,
        dev_build: cfg!(debug_assertions),
        linux: cfg!(target_os = "linux"),
        service_installed: std::env::home_dir()
            .is_some_and(|home| login::service_installed(&home, &|name| std::env::var_os(name))),
    })
}

/// Starts the app at login, or stops doing so.
#[tauri::command]
pub fn set_autostart(
    app: AppHandle,
    engine: State<'_, Engine>,
    enabled: bool,
) -> Result<(), String> {
    crate::autostart::set_enabled(&app, enabled)?;
    let text = if enabled {
        "Turned on start at login"
    } else {
        "Turned off start at login"
    };
    engine.activity().push(Kind::Action, text);
    engine.changed();
    Ok(())
}

/// Whether there is a new version, and whether this copy updates itself.
#[tauri::command]
pub fn updates(updates: State<'_, Updates>) -> UpdateStatus {
    updates.status()
}

/// Turns the regular update checks on or off.
#[tauri::command]
pub async fn set_automatic_updates(
    updates: State<'_, Updates>,
    enabled: bool,
) -> Result<(), String> {
    updates.set_automatic(enabled).await
}

/// Looks for a new version now.
#[tauri::command]
pub async fn check_for_updates(updates: State<'_, Updates>) -> Result<(), String> {
    updates.check().await
}

/// Installs the new version and restarts the app.
#[tauri::command]
pub async fn install_update(updates: State<'_, Updates>) -> Result<(), String> {
    updates.install().await
}

/// Opens the release notes of the new version, or of this one.
#[tauri::command]
pub fn open_release_notes(app: AppHandle, updates: State<'_, Updates>) -> Result<(), String> {
    app.opener()
        .open_url(updates.notes_url(), None::<&str>)
        .map_err(|error| error.to_string())
}
