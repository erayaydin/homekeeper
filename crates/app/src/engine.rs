//! Runs the watcher engine on a background thread, or attaches to a running
//! `homekeeper daemon`, and keeps the tray's status line current.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use homekeeper_core::batch::{messages, tilde};
use homekeeper_core::daemon::{Control, Daemon, DaemonError, Event};
use homekeeper_core::pending::PendingItem;
use homekeeper_core::store::{Store, StoreError};
use homekeeper_core::watch::FolderWatcher;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_notification::NotificationExt;

use crate::activity::{Kind, Log};
use crate::status::{Mode, Snapshot};

/// The event the window gets when the config or the state files may have
/// changed.
pub const STATE_CHANGED: &str = "state-changed";

pub struct Engine {
    app: AppHandle,
    store: Store,
    home: PathBuf,
    mode: Mutex<Mode>,
    control: Mutex<Option<Control>>,
    status_item: MenuItem<Wry>,
    /// The status line's latest text.
    status: Mutex<String>,
    activity: Log,
    /// When the pause timer wakes up, so it is set once per pause.
    pause_timer: Mutex<Option<SystemTime>>,
    _files: Option<FolderWatcher>,
}

impl Engine {
    /// Starts the engine and the watch on its files. Call once, from setup.
    pub fn start(app: &AppHandle, status_item: MenuItem<Wry>) {
        let store = Store::platform();
        let home = std::env::home_dir();
        let (Some(store), Some(home)) = (store, home) else {
            let _ = status_item.set_text("Not watching: cannot find the home folder");
            return;
        };
        let files = watch_files(app, &store);
        app.manage(Engine {
            app: app.clone(),
            store,
            home,
            mode: Mutex::new(Mode::Starting),
            control: Mutex::new(None),
            status_item,
            status: Mutex::new(Snapshot::starting().line()),
            activity: Log::default(),
            pause_timer: Mutex::new(None),
            _files: files,
        });
        run(app.clone());
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Updates the status line and tells the window to reload, after
    /// something changed the state files.
    pub fn changed(&self) {
        self.refresh(&self.app);
    }

    pub fn activity(&self) -> &Log {
        &self.activity
    }

    /// The status line, as the tray shows it.
    pub fn status_line(&self) -> String {
        self.status.lock().expect("status lock").clone()
    }

    /// Whether there is no config yet, so the window should set one up.
    pub fn needs_setup(&self) -> bool {
        !self.store.config_path().exists()
    }

    pub fn is_attached(&self) -> bool {
        self.mode() == Mode::Attached
    }

    /// `path` with the home folder written as `~`.
    pub fn shown(&self, path: &Path) -> String {
        tilde(path, Some(&self.home))
    }

    /// Stops the engine, if this app runs it.
    pub fn stop(&self) {
        if let Some(control) = self.control.lock().expect("control lock").take() {
            control.stop();
        }
    }

    fn set_mode(&self, mode: Mode) {
        *self.mode.lock().expect("mode lock") = mode;
    }

    fn mode(&self) -> Mode {
        self.mode.lock().expect("mode lock").clone()
    }

    /// Reads the state files again and updates the status line.
    fn refresh(&self, app: &AppHandle) {
        let mode = self.mode();
        let folders = self
            .store
            .load_config(&self.home, |name| std::env::var_os(name))
            .map(|config| config.roots.len())
            .unwrap_or(0);
        let pending = self
            .store
            .load_pending()
            .map(|pending| pending.len())
            .unwrap_or(0);
        let now = SystemTime::now();
        let pause = self
            .store
            .load_pause()
            .ok()
            .flatten()
            .filter(|pause| pause.active(now));
        if let Some(end) = pause
            .and_then(|pause| pause.remaining(now))
            .map(|left| now + left)
        {
            self.wake_at(app, end);
        }
        let snapshot = Snapshot {
            mode,
            folders,
            pending,
            paused: pause.is_some(),
        };
        let line = snapshot.line();
        let _ = self.status_item.set_text(&line);
        *self.status.lock().expect("status lock") = line;
        let _ = app.emit(STATE_CHANGED, ());
    }

    /// Refreshes once at `end`, when a timed pause runs out.
    fn wake_at(&self, app: &AppHandle, end: SystemTime) {
        let mut timer = self.pause_timer.lock().expect("pause timer lock");
        if *timer == Some(end) {
            return;
        }
        *timer = Some(end);
        let app = app.clone();
        std::thread::spawn(move || {
            if let Ok(left) = end.duration_since(SystemTime::now()) {
                std::thread::sleep(left);
            }
            refresh(&app);
        });
    }
}

fn refresh(app: &AppHandle) {
    if let Some(engine) = app.try_state::<Engine>() {
        engine.refresh(app);
    }
}

/// Runs the daemon on its own thread until stopped. When another daemon
/// holds the lock, the app attaches to it instead, and takes over once it
/// exits.
fn run(app: AppHandle) {
    std::thread::spawn(move || {
        let engine = app.state::<Engine>();
        loop {
            engine.set_mode(Mode::Starting);
            engine.refresh(&app);
            let daemon = Daemon::new();
            *engine.control.lock().expect("control lock") = Some(daemon.control());
            let result = daemon.run(
                &engine.store,
                &engine.home,
                &|name| std::env::var_os(name),
                &mut |event| {
                    record(&engine, &event);
                    match event {
                        Event::Started { .. } => engine.set_mode(Mode::Running),
                        Event::Notify(items) => notify(&app, &engine.home, &items),
                        Event::Warning(message) => eprintln!("warning: {message}"),
                        _ => {}
                    }
                    engine.refresh(&app);
                },
            );
            engine.control.lock().expect("control lock").take();
            match result {
                Ok(()) => return,
                Err(DaemonError::Store(StoreError::DaemonRunning { .. })) => {
                    engine.set_mode(Mode::Attached);
                    engine.refresh(&app);
                    engine.activity.push(
                        Kind::Info,
                        format!("{}'s background service does the watching", crate::TITLE),
                    );
                    // Take over once that daemon exits, crashes included.
                    if let Err(error) = engine.store.wait_until_no_daemon() {
                        engine.set_mode(Mode::Failed(error.to_string()));
                        engine.refresh(&app);
                        return;
                    }
                    engine.activity.push(
                        Kind::Info,
                        "The background service stopped; watching here now",
                    );
                }
                Err(DaemonError::Store(StoreError::NoConfig(_))) => {
                    engine.set_mode(Mode::NotSetUp);
                    engine.refresh(&app);
                    return;
                }
                Err(error) => {
                    engine.set_mode(Mode::Failed(error.to_string()));
                    engine.refresh(&app);
                    return;
                }
            }
        }
    });
}

/// Adds the engine's `event` to the activity log.
fn record(engine: &Engine, event: &Event) {
    let folders =
        |count: usize| format!("{count} {}", if count == 1 { "folder" } else { "folders" });
    let (kind, text) = match event {
        Event::Started { watching, .. } => (
            Kind::Info,
            format!("Started watching {}", folders(*watching)),
        ),
        Event::New(item) => (Kind::New, engine.shown(&item.root.join(&item.path))),
        Event::Paused(_) => (Kind::Info, "Alerts paused".to_owned()),
        Event::Resumed(held) => (
            Kind::Info,
            format!("Alerts resumed; {} new while paused", held.len()),
        ),
        Event::Reloaded { watching } => (
            Kind::Info,
            format!("Config reloaded; watching {}", folders(*watching)),
        ),
        Event::Warning(message) => (Kind::Warning, message.clone()),
        Event::Notify(_) => return,
    };
    engine.activity.push(kind, text);
}

/// Shows one notification per watched folder for `items`.
fn notify(app: &AppHandle, home: &Path, items: &[PendingItem]) {
    for (title, body) in messages(items, Some(home)) {
        let shown = app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .extra(crate::VIEW, "pending")
            .show();
        if let Err(error) = shown {
            eprintln!("warning: cannot show notifications: {error}");
        }
    }
}

/// Watches the config, state and allow list folders, so the status line
/// and the window follow the config, the pending list, the pause and the
/// allow lists, whoever changes them. An engine
/// that is not set up or failed starts again when the config changes, e.g.
/// after the first-run setup.
fn watch_files(app: &AppHandle, store: &Store) -> Option<FolderWatcher> {
    let _ = fs::create_dir_all(store.config_dir());
    let _ = fs::create_dir_all(store.state_dir());
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let _ = fs::create_dir_all(store.lists_dir());
    let lists = real(&store.lists_dir());
    let folders = vec![
        real(store.config_dir()),
        real(store.state_dir()),
        lists.clone(),
    ];
    let config_file = store.config_path().file_name().map(ToOwned::to_owned);
    let watched = [
        store.config_path(),
        store.pending_path(),
        store.pause_path(),
    ]
    .map(|path| path.file_name().map(ToOwned::to_owned));
    let app = app.clone();
    let started = FolderWatcher::start(&folders, move |path| {
        let name = path.file_name().map(ToOwned::to_owned);
        // Finished lists only, not the `….txt.tmp` a save writes first.
        let list = path.parent() == Some(lists.as_path())
            && path.extension().is_some_and(|extension| extension == "txt");
        if !watched.contains(&name) && !list {
            return;
        }
        let Some(engine) = app.try_state::<Engine>() else {
            return;
        };
        if name == config_file && matches!(engine.mode(), Mode::NotSetUp | Mode::Failed(_)) {
            run(app.clone());
        } else {
            engine.refresh(&app);
        }
    });
    match started {
        Ok((watcher, failed)) => {
            for error in failed {
                eprintln!("warning: {error}");
            }
            Some(watcher)
        }
        Err(error) => {
            eprintln!("warning: cannot watch the state files: {error}");
            None
        }
    }
}
