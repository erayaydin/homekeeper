//! `homekeeper daemon`: watch the roots and print new entries as they appear.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use homekeeper_core::allow::Case;
use homekeeper_core::config::Config;
use homekeeper_core::engine::{Engine, Notice};
use homekeeper_core::roots::Roots;
use homekeeper_core::store::Store;
use homekeeper_core::watch::{FolderWatcher, Signal, Watcher};

use crate::{home, load_config, show};

/// How long to wait after the config or a baseline changed before reloading,
/// since editors write a file in several steps.
const RELOAD_DELAY: Duration = Duration::from_millis(200);

enum Message {
    /// A change under a root.
    Signal(Signal),
    /// The config or a baseline changed.
    FilesChanged,
}

pub fn run(store: &Store) -> Result<u8, String> {
    let _lock = store.lock_daemon().map_err(|error| error.to_string())?;
    let (config, roots) = load(store)?;
    if roots.is_empty() {
        return Err("the config watches no folders".into());
    }

    let (sender, messages) = mpsc::channel();
    let _files = watch_files(store, sender.clone());
    // Watch before the startup scan, so nothing created in between is missed.
    let mut watcher = watch(&roots, &sender)?;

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
    eprintln!("{}", watching(&engine, watcher.1));

    let mut reload_at: Option<Instant> = None;
    loop {
        let due = [engine.next_due(), reload_at].into_iter().flatten().min();
        let received = match due {
            Some(due) => messages.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match received {
            Ok(Message::Signal(signal)) => {
                let notices = engine.signal(signal, Instant::now());
                print(&engine, notices);
            }
            Ok(Message::FilesChanged) => reload_at = Some(Instant::now() + RELOAD_DELAY),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("the watcher stopped".into()),
        }
        if reload_at.is_some_and(|at| at <= Instant::now()) {
            reload_at = None;
            match load(store) {
                Ok((config, roots)) => {
                    // Watch the new roots before dropping the old watcher, so
                    // there is no gap.
                    match watch(&roots, &sender) {
                        Ok(new) => watcher = new,
                        Err(error) => eprintln!("warning: {error}"),
                    }
                    let notices = engine.replace_roots(roots, config.settle);
                    print(&engine, notices);
                    save(store, &mut engine);
                    eprintln!("reloaded; {}", watching(&engine, watcher.1));
                }
                Err(error) => eprintln!("warning: kept the previous config: {error}"),
            }
        }
        let settled = engine.settle_due(Instant::now(), kind);
        print(&engine, settled);
        save(store, &mut engine);
    }
}

/// The config and roots, warning about roots without a baseline.
fn load(store: &Store) -> Result<(Config, Roots), String> {
    let config = load_config(store, &home()?)?;
    let roots = Roots::load(&config, store, Case::platform()).map_err(|error| error.to_string())?;
    for root in roots.iter().filter(|root| !root.has_baseline) {
        eprintln!(
            "warning: {} has no baseline yet, so every entry the allow rules do not cover is new; run `homekeeper init`",
            root.root.path.display()
        );
    }
    Ok((config, roots))
}

/// Watches `roots`, warning about the ones that cannot be. Returns the
/// watcher and how many roots failed.
fn watch(roots: &Roots, sender: &Sender<Message>) -> Result<(Watcher, usize), String> {
    let sender = sender.clone();
    let (watcher, failed) = Watcher::start(roots, move |signal| {
        let _ = sender.send(Message::Signal(signal));
    })
    .map_err(|error| format!("cannot start watching: {error}"))?;
    for error in &failed {
        eprintln!("warning: {error}");
    }
    Ok((watcher, failed.len()))
}

fn watching(engine: &Engine, failed: usize) -> String {
    let watching = engine.roots().len().saturating_sub(failed);
    format!(
        "watching {watching} {}",
        if watching == 1 { "folder" } else { "folders" }
    )
}

/// Watches the config file and the baseline folder, so the daemon reloads
/// when they change. A symlinked config is watched where it points too. When
/// this fails, the daemon runs without reloading.
fn watch_files(store: &Store, sender: Sender<Message>) -> Option<FolderWatcher> {
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let baselines = store.state_dir().join("baseline");
    let _ = fs::create_dir_all(&baselines);
    let baselines = real(&baselines);
    let config_dir = real(store.config_dir());
    let config_file = config_dir.join(
        store
            .config_path()
            .file_name()
            .expect("the config path has a file name"),
    );
    let config_target = fs::canonicalize(store.config_path()).ok();
    let mut folders: Vec<PathBuf> = vec![config_dir, baselines.clone()];
    if let Some(parent) = config_target.as_deref().and_then(Path::parent) {
        folders.push(parent.to_owned());
    }
    folders.sort();
    folders.dedup();
    let started = FolderWatcher::start(&folders, move |path| {
        let relevant = path == config_file
            || config_target.as_ref() == Some(&path)
            || path.parent() == Some(baselines.as_path());
        if relevant {
            let _ = sender.send(Message::FilesChanged);
        }
    });
    match started {
        Ok((watcher, failed)) => {
            for error in failed {
                eprintln!("warning: {error}; changes there are not picked up until a restart");
            }
            Some(watcher)
        }
        Err(error) => {
            eprintln!(
                "warning: cannot watch the config: {error}; changes are not picked up until a restart"
            );
            None
        }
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
