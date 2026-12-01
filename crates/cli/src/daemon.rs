//! `homekeeper daemon`: watch the roots and print new entries as they appear.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use homekeeper_core::allow::Case;
use homekeeper_core::config::Config;
use homekeeper_core::engine::{Engine, Notice};
use homekeeper_core::pause::Pause;
use homekeeper_core::pending::PendingItem;
use homekeeper_core::roots::Roots;
use homekeeper_core::store::Store;
use homekeeper_core::watch::{FolderWatcher, Signal, Watcher};

use crate::alert::Alerts;
use crate::{home, load_config, show};

/// How long to wait after the config or a baseline changed before reloading,
/// since editors write a file in several steps.
const RELOAD_DELAY: Duration = Duration::from_millis(200);

enum Message {
    /// A change under a root.
    Signal(Signal),
    /// The config or a baseline changed.
    FilesChanged,
    /// Alerts were paused or resumed.
    PauseChanged,
}

pub fn run(store: &Store, notifications: bool) -> Result<u8, String> {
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
    let alerts = Alerts::new(notifications, config.batch, home().ok());
    let mut output = Output::new(load_pause(store), alerts);
    if let Some(pause) = output.paused() {
        eprintln!("alerts are paused {pause}");
    }
    let found = engine.scan_all();
    output.report(&engine, found);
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
        let due = [
            engine.next_due(),
            reload_at,
            output.pause_ends(),
            output.alerts.due(),
        ]
        .into_iter()
        .flatten()
        .min();
        let received = match due {
            Some(due) => messages.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match received {
            Ok(Message::Signal(signal)) => {
                let notices = engine.signal(signal, Instant::now());
                output.report(&engine, notices);
            }
            Ok(Message::FilesChanged) => reload_at = Some(Instant::now() + RELOAD_DELAY),
            Ok(Message::PauseChanged) => {
                output.set_pause(load_pause(store));
                if let Some(pause) = output.paused() {
                    eprintln!("alerts paused {pause}");
                }
            }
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
                    output.alerts.set_batch(config.batch);
                    output.report(&engine, notices);
                    save(store, &mut engine);
                    eprintln!("reloaded; {}", watching(&engine, watcher.1));
                }
                Err(error) => eprintln!("warning: kept the previous config: {error}"),
            }
        }
        let settled = engine.settle_due(Instant::now(), kind);
        output.report(&engine, settled);
        output.catch_up(&engine);
        output.alerts.flush_due(Instant::now());
        save(store, &mut engine);
    }
}

/// The saved pause; an unreadable one counts as none, with a warning.
fn load_pause(store: &Store) -> Option<Pause> {
    store.load_pause().unwrap_or_else(|error| {
        eprintln!("warning: {error}; alerts are not paused");
        None
    })
}

/// Prints notices and shows notifications for new entries, holding them
/// back while alerts are paused.
struct Output {
    alerts: Alerts,
    pause: Option<Pause>,
    /// Whether alerts were paused at the last [`Output::catch_up`].
    was_paused: bool,
    /// New entries held back during the pause.
    held: Vec<PendingItem>,
}

impl Output {
    fn new(pause: Option<Pause>, alerts: Alerts) -> Self {
        let mut output = Self {
            alerts,
            pause,
            was_paused: false,
            held: Vec::new(),
        };
        output.was_paused = output.is_paused();
        output
    }

    /// How the pause reads, when alerts are paused now.
    fn paused(&self) -> Option<String> {
        self.pause.as_ref().and_then(crate::describe)
    }

    fn is_paused(&self) -> bool {
        self.pause
            .is_some_and(|pause| pause.active(SystemTime::now()))
    }

    /// When a timed pause ends, so the daemon wakes up for it.
    fn pause_ends(&self) -> Option<Instant> {
        if !self.is_paused() {
            return None;
        }
        let left = self.pause?.remaining(SystemTime::now())?;
        Some(Instant::now() + left)
    }

    fn set_pause(&mut self, pause: Option<Pause>) {
        self.pause = pause;
    }

    fn report(&mut self, engine: &Engine, notices: Vec<Notice>) {
        let paused = self.is_paused();
        let mut stdout = std::io::stdout().lock();
        for notice in notices {
            match notice {
                Notice::New(item) => {
                    let Some(root) = engine.roots().get(item.root) else {
                        continue;
                    };
                    let item = PendingItem {
                        root: root.root.path.clone(),
                        path: item.path,
                        is_dir: item.is_dir,
                    };
                    if paused {
                        self.held.push(item);
                    } else {
                        let _ =
                            writeln!(stdout, "{}", show(&item.root.join(&item.path), item.is_dir));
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

    /// When the pause has just ended, by `resume` or by running out, prints
    /// the held entries that are still pending.
    fn catch_up(&mut self, engine: &Engine) {
        let paused = self.is_paused();
        let ended = self.was_paused && !paused;
        self.was_paused = paused;
        if !ended {
            return;
        }
        let held: Vec<PendingItem> = std::mem::take(&mut self.held)
            .into_iter()
            .filter(|item| engine.pending().contains(&item.root, &item.path))
            .collect();
        eprintln!(
            "resumed; {} new while paused",
            if held.is_empty() {
                "nothing".to_owned()
            } else {
                held.len().to_string()
            }
        );
        let mut stdout = std::io::stdout().lock();
        for item in held {
            let _ = writeln!(stdout, "{}", show(&item.root.join(&item.path), item.is_dir));
            self.alerts.push(item, Instant::now());
        }
        let _ = stdout.flush();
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

/// Watches the config file, the baseline folder and the pause file, so the
/// daemon reloads or pauses when they change. A symlinked config is watched where it points too. When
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
    let state_dir = real(store.state_dir());
    let pause_file = state_dir.join(
        store
            .pause_path()
            .file_name()
            .expect("the pause path has a file name"),
    );
    let mut folders: Vec<PathBuf> = vec![config_dir, baselines.clone(), state_dir];
    if let Some(parent) = config_target.as_deref().and_then(Path::parent) {
        folders.push(parent.to_owned());
    }
    folders.sort();
    folders.dedup();
    let started = FolderWatcher::start(&folders, move |path| {
        if path == pause_file {
            let _ = sender.send(Message::PauseChanged);
            return;
        }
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
