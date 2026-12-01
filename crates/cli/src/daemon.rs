//! `homekeeper daemon`: watch the roots and print new entries as they appear.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Instant;

use homekeeper_core::allow::Case;
use homekeeper_core::engine::{Engine, Notice};
use homekeeper_core::roots::Roots;
use homekeeper_core::store::Store;
use homekeeper_core::watch::Watcher;

use crate::{home, load_config, show};

pub fn run(store: &Store) -> Result<u8, String> {
    let config = load_config(store, &home()?)?;
    let roots = Roots::load(&config, store, Case::platform()).map_err(|error| error.to_string())?;
    for root in roots.iter().filter(|root| !root.has_baseline) {
        eprintln!(
            "warning: {} has no baseline yet, so every entry the allow rules do not cover is new; run `homekeeper init`",
            root.root.path.display()
        );
    }
    if roots.is_empty() {
        return Err("the config watches no folders".into());
    }

    // Watch before the startup scan, so nothing created in between is missed.
    let (sender, signals) = mpsc::channel();
    let (_watcher, failed) = Watcher::start(&roots, move |signal| {
        let _ = sender.send(signal);
    })
    .map_err(|error| format!("cannot start watching: {error}"))?;
    for error in &failed {
        eprintln!("warning: {error}");
    }

    let pending = store.load_pending().map_err(|error| error.to_string())?;
    let mut engine = Engine::new(roots, config.settle, pending);
    let found = engine.scan_all();
    print(&engine, found);
    save(store, &mut engine);
    if !engine.pending().is_empty() {
        eprintln!(
            "{} pending from before; `homekeeper pending` lists them",
            engine.pending().len()
        );
    }
    let watching = engine.roots().len() - failed.len();
    eprintln!(
        "watching {watching} {}",
        if watching == 1 { "folder" } else { "folders" }
    );

    loop {
        let received = match engine.next_due() {
            Some(due) => signals.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => signals.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let notices = match received {
            Ok(signal) => engine.signal(signal, Instant::now()),
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return Err("the watcher stopped".into()),
        };
        print(&engine, notices);
        let settled = engine.settle_due(Instant::now(), kind);
        print(&engine, settled);
        save(store, &mut engine);
    }
}

/// Saves the pending list when it changed. A failure is reported and retried
/// on the next change.
fn save(store: &Store, engine: &mut Engine) {
    if engine.take_changed()
        && let Err(error) = store.save_pending(engine.pending())
    {
        eprintln!("warning: {error}");
    }
}

/// `None` when nothing is at `path`, otherwise whether it is a folder. A
/// symlink is never a folder.
fn kind(path: &Path) -> Option<bool> {
    fs::symlink_metadata(path)
        .ok()
        .map(|metadata| metadata.is_dir())
}

fn print(engine: &Engine, notices: Vec<Notice>) {
    let mut stdout = std::io::stdout().lock();
    for notice in notices {
        match notice {
            Notice::New(item) => {
                if let Some(root) = engine.roots().get(item.root) {
                    let _ = writeln!(
                        stdout,
                        "{}",
                        show(&root.root.path.join(&item.path), item.is_dir)
                    );
                }
            }
            Notice::Unreadable(error) => eprintln!("warning: {error}"),
            Notice::ScanFailed { root, error } => {
                let shown = engine
                    .roots()
                    .get(root)
                    .map(|root| root.root.path.display().to_string())
                    .unwrap_or_default();
                eprintln!("warning: cannot scan {shown}: {error}");
            }
            Notice::WatchFailed(error) => eprintln!("warning: {error}"),
        }
    }
    let _ = stdout.flush();
}
