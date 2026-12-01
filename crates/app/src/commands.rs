//! What the window's UI can ask of the app.

use std::path::{Path, PathBuf};

use homekeeper_core::accept::{Target, accept as accept_targets};
use homekeeper_core::allow::Case;
use homekeeper_core::batch::tilde;
use homekeeper_core::roots::Roots;
use serde::{Deserialize, Serialize};
use tauri::State;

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

/// An entry to accept: [`PendingEntry::root`] and [`PendingEntry::path`].
#[derive(Deserialize)]
pub struct EntryRef {
    root: String,
    path: String,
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

fn load_roots(engine: &Engine) -> Result<Roots, String> {
    let config = engine
        .store()
        .load_config(engine.home(), |name| std::env::var_os(name))
        .map_err(|error| error.to_string())?;
    Roots::load(&config, engine.store(), Case::platform()).map_err(|error| error.to_string())
}
