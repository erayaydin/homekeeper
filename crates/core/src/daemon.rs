//! The daemon's main loop: watch the roots, the config, the baselines and
//! the pause, and report what happens as [`Event`]s. The CLI prints them;
//! the tray app shows them.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use crate::allow::Case;
use crate::batch::Batch;
use crate::check::CheckError;
use crate::config::Config;
use crate::engine::{Engine, Notice};
use crate::pause::Pause;
use crate::pending::PendingItem;
use crate::roots::Roots;
use crate::store::{Store, StoreError};
use crate::watch::{FolderWatcher, Signal, Watcher, describe, is_limit};

/// How long to wait after the config or a baseline changed before reloading,
/// since editors write a file in several steps.
const RELOAD_DELAY: Duration = Duration::from_millis(200);

/// Something the daemon reports.
#[derive(Debug)]
pub enum Event {
    /// The startup scan is done.
    Started {
        /// Roots being watched.
        watching: usize,
        /// Items pending from before this start.
        pending_before: usize,
    },
    /// A new entry, while alerts are not paused.
    New(PendingItem),
    /// Alerts are paused now: new entries are held back.
    Paused(Pause),
    /// The pause ended: the entries held back that are still pending.
    Resumed(Vec<PendingItem>),
    /// The config or a baseline changed, and the roots were loaded again.
    Reloaded { watching: usize },
    /// New entries to show as notifications, gathered over the batch window.
    Notify(Vec<PendingItem>),
    /// Something went wrong, and the daemon carries on.
    Warning(String),
}

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Check(#[from] CheckError),
    #[error("the config watches no folders")]
    NoRoots,
    #[error("cannot start watching: {0}")]
    Watch(#[from] notify::Error),
    #[error("the watcher stopped")]
    Disconnected,
}

enum Message {
    /// A change under a root.
    Signal(Signal),
    /// The config or a baseline changed.
    FilesChanged,
    /// Alerts were paused or resumed.
    PauseChanged,
    /// [`Control::stop`] was called.
    Stop,
}

/// Controls a running daemon from another thread.
#[derive(Clone)]
pub struct Control {
    sender: Sender<Message>,
}

impl Control {
    /// Ends [`Daemon::run`] soon after.
    pub fn stop(&self) {
        let _ = self.sender.send(Message::Stop);
    }
}

pub struct Daemon {
    sender: Sender<Message>,
    messages: Receiver<Message>,
}

impl Default for Daemon {
    fn default() -> Self {
        Self::new()
    }
}

impl Daemon {
    pub fn new() -> Self {
        let (sender, messages) = mpsc::channel();
        Self { sender, messages }
    }

    pub fn control(&self) -> Control {
        Control {
            sender: self.sender.clone(),
        }
    }

    /// Takes the daemon lock and runs until [`Control::stop`], reporting to
    /// `report`. Watch paths expand against `home` and `var`. Fails at once
    /// when another daemon runs, the config cannot be read, or nothing can
    /// be watched.
    pub fn run(
        self,
        store: &Store,
        home: &Path,
        var: &dyn Fn(&str) -> Option<OsString>,
        report: &mut dyn FnMut(Event),
    ) -> Result<(), DaemonError> {
        let _lock = store.lock_daemon()?;
        let (config, roots) = load(store, home, var, report)?;
        if roots.is_empty() {
            return Err(DaemonError::NoRoots);
        }
        let sender = self.sender;
        let _files = watch_files(store, sender.clone(), report);
        // Watch before the startup scan, so nothing created in between is
        // missed.
        let mut watcher = watch(&roots, &sender, report)?;

        let pending = store.load_pending()?;
        let mut engine = Engine::new(roots, config.settle, pending);
        let pending_before = engine.pending().len();
        let mut output = Output::new(load_pause(store, report), Batch::new(config.batch));
        if let Some(pause) = output.active_pause() {
            report(Event::Paused(pause));
        }
        let found = engine.scan_all();
        output.report(&engine, found, report);
        save(store, &mut engine, report);
        report(Event::Started {
            watching: watching(&engine, watcher.1),
            pending_before,
        });

        let mut reload_at: Option<Instant> = None;
        loop {
            let due = [
                engine.next_due(),
                reload_at,
                output.pause_ends(),
                output.batch.due(),
            ]
            .into_iter()
            .flatten()
            .min();
            let received = match due {
                Some(due) => self
                    .messages
                    .recv_timeout(due.saturating_duration_since(Instant::now())),
                None => self
                    .messages
                    .recv()
                    .map_err(|_| RecvTimeoutError::Disconnected),
            };
            match received {
                Ok(Message::Signal(signal)) => {
                    let notices = engine.signal(signal, Instant::now());
                    output.report(&engine, notices, report);
                }
                Ok(Message::FilesChanged) => reload_at = Some(Instant::now() + RELOAD_DELAY),
                Ok(Message::PauseChanged) => {
                    output.pause = load_pause(store, report);
                    if let Some(pause) = output.active_pause() {
                        report(Event::Paused(pause));
                    }
                }
                Ok(Message::Stop) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(DaemonError::Disconnected),
            }
            if reload_at.is_some_and(|at| at <= Instant::now()) {
                reload_at = None;
                match load(store, home, var, report) {
                    Ok((config, roots)) => {
                        // Watch the new roots before dropping the old
                        // watcher, so there is no gap.
                        match watch(&roots, &sender, report) {
                            Ok(new) => watcher = new,
                            Err(error) => report(Event::Warning(error.to_string())),
                        }
                        let notices = engine.replace_roots(roots, config.settle);
                        output.batch.set_window(config.batch);
                        output.limit_reported = false;
                        output.report(&engine, notices, report);
                        save(store, &mut engine, report);
                        report(Event::Reloaded {
                            watching: watching(&engine, watcher.1),
                        });
                    }
                    Err(error) => {
                        report(Event::Warning(format!("kept the previous config: {error}")));
                    }
                }
            }
            let settled = engine.settle_due(Instant::now(), kind);
            output.report(&engine, settled, report);
            output.catch_up(&engine, report);
            if let Some(items) = output.batch.take_due(Instant::now()) {
                report(Event::Notify(items));
            }
            save(store, &mut engine, report);
        }
    }
}

/// The saved pause; an unreadable one counts as none, with a warning.
fn load_pause(store: &Store, report: &mut dyn FnMut(Event)) -> Option<Pause> {
    store.load_pause().unwrap_or_else(|error| {
        report(Event::Warning(format!("{error}; alerts are not paused")));
        None
    })
}

/// Reports new entries, holding them back while alerts are paused, and
/// gathers them for notifications.
struct Output {
    batch: Batch,
    pause: Option<Pause>,
    /// Whether alerts were paused at the last [`Output::catch_up`].
    was_paused: bool,
    /// New entries held back during the pause.
    held: Vec<PendingItem>,
    /// Whether running out of watches was reported since the last reload; it
    /// would otherwise be reported for every new folder.
    limit_reported: bool,
}

impl Output {
    fn new(pause: Option<Pause>, batch: Batch) -> Self {
        let mut output = Self {
            batch,
            pause,
            was_paused: false,
            held: Vec::new(),
            limit_reported: false,
        };
        output.was_paused = output.is_paused();
        output
    }

    fn is_paused(&self) -> bool {
        self.pause
            .is_some_and(|pause| pause.active(SystemTime::now()))
    }

    fn active_pause(&self) -> Option<Pause> {
        self.pause.filter(|_| self.is_paused())
    }

    /// When a timed pause ends, so the daemon wakes up for it.
    fn pause_ends(&self) -> Option<Instant> {
        let left = self.active_pause()?.remaining(SystemTime::now())?;
        Some(Instant::now() + left)
    }

    fn report(&mut self, engine: &Engine, notices: Vec<Notice>, report: &mut dyn FnMut(Event)) {
        let paused = self.is_paused();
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
                        self.batch.push(item.clone(), Instant::now());
                        report(Event::New(item));
                    }
                }
                Notice::Unreadable(error) => report(Event::Warning(error.to_string())),
                Notice::ScanFailed { root, error } => {
                    let shown = engine
                        .roots()
                        .get(root)
                        .map(|root| root.root.path.display().to_string())
                        .unwrap_or_default();
                    report(Event::Warning(format!("cannot scan {shown}: {error}")));
                }
                Notice::WatchFailed(error) => {
                    if !is_limit(&error) {
                        report(Event::Warning(describe(&error)));
                    } else if !self.limit_reported {
                        self.limit_reported = true;
                        report(Event::Warning(describe(&error)));
                    }
                }
            }
        }
    }

    /// When the pause has just ended, by `resume` or by running out, reports
    /// the held entries that are still pending.
    fn catch_up(&mut self, engine: &Engine, report: &mut dyn FnMut(Event)) {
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
        for item in &held {
            self.batch.push(item.clone(), Instant::now());
        }
        report(Event::Resumed(held));
    }
}

/// The config and roots, warning about roots without a baseline.
fn load(
    store: &Store,
    home: &Path,
    var: &dyn Fn(&str) -> Option<OsString>,
    report: &mut dyn FnMut(Event),
) -> Result<(Config, Roots), DaemonError> {
    let config = store.load_config(home, var)?;
    let roots = Roots::load(&config, store, Case::platform())?;
    for root in roots.iter().filter(|root| !root.has_baseline) {
        report(Event::Warning(format!(
            "{} has no baseline yet, so every entry the allow rules do not cover is new; run `homekeeper init`",
            root.root.path.display()
        )));
    }
    Ok((config, roots))
}

/// Watches `roots`, warning about the ones that cannot be. Returns the
/// watcher and how many roots failed.
fn watch(
    roots: &Roots,
    sender: &Sender<Message>,
    report: &mut dyn FnMut(Event),
) -> Result<(Watcher, usize), DaemonError> {
    let sender = sender.clone();
    let (watcher, failed) = Watcher::start(roots, move |signal| {
        let _ = sender.send(Message::Signal(signal));
    })?;
    for error in &failed {
        report(Event::Warning(error.to_string()));
    }
    Ok((watcher, failed.len()))
}

fn watching(engine: &Engine, failed: usize) -> usize {
    engine.roots().len().saturating_sub(failed)
}

/// Watches the config file, the baseline and allow list folders and the
/// pause file, so the daemon reloads or pauses when they change. A symlinked config is watched
/// where it points too. When this fails, the daemon runs without reloading.
fn watch_files(
    store: &Store,
    sender: Sender<Message>,
    report: &mut dyn FnMut(Event),
) -> Option<FolderWatcher> {
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let baselines = store.state_dir().join("baseline");
    let _ = fs::create_dir_all(&baselines);
    let baselines = real(&baselines);
    let lists = store.lists_dir();
    let _ = fs::create_dir_all(&lists);
    let lists = real(&lists);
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
    let mut folders: Vec<PathBuf> = vec![config_dir, baselines.clone(), lists.clone(), state_dir];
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
        // Only finished files: a save writes `….txt.tmp` first, and
        // reloading on that would read the old one.
        let finished = |folder: &Path| {
            path.parent() == Some(folder)
                && path.extension().is_some_and(|extension| extension == "txt")
        };
        let relevant = path == config_file
            || config_target.as_ref() == Some(&path)
            || finished(&baselines)
            || finished(&lists);
        if relevant {
            let _ = sender.send(Message::FilesChanged);
        }
    });
    match started {
        Ok((watcher, failed)) => {
            for error in failed {
                report(Event::Warning(format!(
                    "{error}; changes there are not picked up until a restart"
                )));
            }
            Some(watcher)
        }
        Err(error) => {
            report(Event::Warning(format!(
                "cannot watch the config: {error}; changes are not picked up until a restart"
            )));
            None
        }
    }
}

/// Saves the pending list when it changed. A failure is reported and retried
/// on the next change.
fn save(store: &Store, engine: &mut Engine, report: &mut dyn FnMut(Event)) {
    if engine.take_changed()
        && let Err(error) = store.save_pending(engine.pending())
    {
        report(Event::Warning(error.to_string()));
    }
}

/// `None` when nothing is at `path`, otherwise whether it is a folder. A
/// symlink is never a folder.
fn kind(path: &Path) -> Option<bool> {
    fs::symlink_metadata(path)
        .ok()
        .map(|metadata| metadata.is_dir())
}
