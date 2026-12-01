//! What the window's UI can ask of the app.

use std::path::{Path, PathBuf};

use homekeeper_core::accept::{Target, accept as accept_targets};
use homekeeper_core::allow::Case;
use homekeeper_core::batch::tilde;
use homekeeper_core::check::baseline_root;
use homekeeper_core::config::{Config, watch_path_text};
use homekeeper_core::edit::{
    Scope, add_root, allow as allow_rules, remove_root, remove_rules, set_recursive,
};
use homekeeper_core::roots::Roots;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::engine::Engine;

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
    let added = allow_rules(
        engine.store(),
        engine.home(),
        var,
        Case::platform(),
        &scope(root),
        &[rule],
    )
    .map_err(|error| error.to_string())?;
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
    remove_rules(engine.store(), engine.home(), var, &scope(root), &[rule])
        .map_err(|error| error.to_string())?;
    engine.changed();
    Ok(())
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
    engine.changed();
    Ok(())
}

/// Takes the folder's baseline again, accepting everything in it now.
#[tauri::command]
pub fn retake_baseline(engine: State<'_, Engine>, root: String) -> Result<(), String> {
    take_baseline(&engine, Path::new(&root))?;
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
