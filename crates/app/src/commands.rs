//! What the window's UI can ask of the app.

use std::path::{Path, PathBuf};

use homekeeper_core::accept::{Target, accept as accept_targets};
use homekeeper_core::allow::Case;
use homekeeper_core::batch::tilde;
use homekeeper_core::edit::{Scope, allow as allow_rules};
use homekeeper_core::roots::Roots;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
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

/// Adds `rule` to the allow rules of the watched folder `root` in the
/// config. Returns whether it was added, not there already.
#[tauri::command]
pub fn allow(engine: State<'_, Engine>, root: String, rule: String) -> Result<bool, String> {
    let added = allow_rules(
        engine.store(),
        engine.home(),
        |name| std::env::var_os(name),
        Case::platform(),
        &Scope::Root(PathBuf::from(root)),
        &[rule],
    )
    .map_err(|error| error.to_string())?;
    engine.changed();
    Ok(added.first().copied().unwrap_or(false))
}

fn load_roots(engine: &Engine) -> Result<Roots, String> {
    let config = engine
        .store()
        .load_config(engine.home(), |name| std::env::var_os(name))
        .map_err(|error| error.to_string())?;
    Roots::load(&config, engine.store(), Case::platform()).map_err(|error| error.to_string())
}
