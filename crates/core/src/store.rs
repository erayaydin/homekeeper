//! Where Homekeeper keeps its files, and reading them:
//!
//! ```text
//! <config dir>/          hand-written, fine to sync between machines
//!   config.toml
//! <state dir>/           written by Homekeeper, about this machine only
//!   baseline/<root name>-<hash>.txt
//!   pending.json
//!   lists/<name>.txt     allow lists, written by other tools
//!   lock                 held while the config or baselines are rewritten
//!   daemon.lock          held by the running daemon, holding its PID
//!   paused               while alerts are paused
//! ```

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::allow::Case;
use crate::baseline::{Baseline, BaselineError};
use crate::config::{Config, ConfigError};
use crate::lists::{List, ListError};
use crate::pause::Pause;
use crate::pending::{Pending, PendingError};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("cannot read {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot write {}: {source}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot lock {}: {source}", path.display())]
    Lock {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("another daemon is running{}", .pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default())]
    DaemonRunning { pid: Option<u32> },
    #[error("{} is not a valid pause", .0.display())]
    InvalidPause(PathBuf),
    #[error("no config at {}; run `homekeeper init` to create one", .0.display())]
    NoConfig(PathBuf),
    #[error("{}: {source}", path.display())]
    Config {
        path: PathBuf,
        #[source]
        source: ConfigError,
    },
    #[error("{}: {source}", path.display())]
    Baseline {
        path: PathBuf,
        #[source]
        source: BaselineError,
    },
    #[error("{}: {source}", path.display())]
    List {
        path: PathBuf,
        #[source]
        source: ListError,
    },
    #[error("{}: {source}", path.display())]
    Pending {
        path: PathBuf,
        #[source]
        source: PendingError,
    },
}

/// Holds the state lock until dropped.
#[derive(Debug)]
pub struct StateLock {
    _file: fs::File,
}

/// Held by the running daemon until dropped.
#[derive(Debug)]
pub struct DaemonLock {
    _file: fs::File,
}

/// The config and state folders.
#[derive(Debug, Clone)]
pub struct Store {
    config_dir: PathBuf,
    state_dir: PathBuf,
}

impl Store {
    pub fn new(config_dir: impl Into<PathBuf>, state_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            state_dir: state_dir.into(),
        }
    }

    /// The OS folders, each with a `homekeeper` folder inside:
    ///
    /// | OS | Config | State |
    /// |---|---|---|
    /// | Linux | `$XDG_CONFIG_HOME` or `~/.config` | `$XDG_STATE_HOME` or `~/.local/state` |
    /// | macOS | `~/Library/Application Support` | the same |
    /// | Windows | `%APPDATA%` | `%LOCALAPPDATA%` |
    pub fn platform() -> Option<Self> {
        let dirs = directories::BaseDirs::new()?;
        let state = dirs.state_dir().unwrap_or(dirs.data_local_dir());
        Some(Self::new(
            dirs.config_dir().join("homekeeper"),
            state.join("homekeeper"),
        ))
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// The baseline file of the root at `root`: the root's folder name, for
    /// people, and a hash of its whole path, so two roots never share a file.
    pub fn baseline_path(&self, root: &Path) -> PathBuf {
        let name: String = root
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let name = if name.is_empty() { "root" } else { &name };
        let hash = fnv1a(root.as_os_str().as_encoded_bytes());
        self.state_dir
            .join("baseline")
            .join(format!("{name}-{:08x}.txt", hash as u32))
    }

    /// Reads the config. Watch paths expand against `home` and `var`.
    pub fn load_config(
        &self,
        home: &Path,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Config, StoreError> {
        let text = self.read_config()?;
        let path = self.config_path();
        Config::parse(&text, home, var).map_err(|source| StoreError::Config { path, source })
    }

    /// The config file's text.
    pub fn read_config(&self) -> Result<String, StoreError> {
        let path = self.config_path();
        match fs::read_to_string(&path) {
            Ok(text) => Ok(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(StoreError::NoConfig(path))
            }
            Err(source) => Err(StoreError::Read { path, source }),
        }
    }

    /// Replaces the config file's text in one step. When the config is a
    /// symlink, as dotfile managers make it, the file it points to is
    /// replaced and the symlink stays.
    pub fn write_config(&self, text: &str) -> Result<(), StoreError> {
        let path = self.config_path();
        let target = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        replace_file(&target, text.as_bytes()).map_err(|source| StoreError::Write { path, source })
    }

    /// Reads the root's baseline, or `None` when it has none yet.
    pub fn load_baseline(&self, root: &Path, case: Case) -> Result<Option<Baseline>, StoreError> {
        let path = self.baseline_path(root);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(StoreError::Read { path, source }),
        };
        Baseline::parse(&text, case)
            .map(Some)
            .map_err(|source| StoreError::Baseline { path, source })
    }

    /// The folder of the allow lists.
    pub fn lists_dir(&self) -> PathBuf {
        self.state_dir.join("lists")
    }

    /// The file of the allow list `name`.
    pub fn list_path(&self, name: &str) -> PathBuf {
        self.lists_dir().join(format!("{name}.txt"))
    }

    /// Saves `list`, replacing the one with its name in one step.
    pub fn save_list(&self, list: &List) -> Result<(), StoreError> {
        let path = self.list_path(&list.name);
        replace_file(&path, list.to_text().as_bytes())
            .map_err(|source| StoreError::Write { path, source })
    }

    /// Deletes the allow list `name`. Returns whether there was one.
    pub fn remove_list(&self, name: &str) -> Result<bool, StoreError> {
        let path = self.list_path(name);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(source) => Err(StoreError::Write { path, source }),
        }
    }

    /// Reads every allow list (`*.txt` in [`Store::lists_dir`]), sorted by
    /// name. No folder means no lists.
    pub fn load_lists(&self) -> Result<Vec<List>, StoreError> {
        let dir = self.lists_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(StoreError::Read { path: dir, source }),
        };
        let mut lists = Vec::new();
        for entry in entries {
            let path = entry
                .map_err(|source| StoreError::Read {
                    path: dir.clone(),
                    source,
                })?
                .path();
            if path.extension().is_none_or(|extension| extension != "txt") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                // Removed since the folder was listed.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => return Err(StoreError::Read { path, source }),
            };
            let list = List::parse(name, &text).map_err(|source| StoreError::List {
                path: path.clone(),
                source,
            })?;
            lists.push(list);
        }
        lists.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(lists)
    }

    /// Waits for and takes the state lock, so only one process at a time
    /// reads and rewrites the config or the baselines. The OS releases it if the process
    /// dies.
    pub fn lock_state(&self) -> Result<StateLock, StoreError> {
        let path = self.state_dir.join("lock");
        let lock = |source| StoreError::Lock {
            path: path.clone(),
            source,
        };
        fs::create_dir_all(&self.state_dir).map_err(lock)?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(lock)?;
        file.lock().map_err(lock)?;
        Ok(StateLock { _file: file })
    }

    /// Takes the daemon lock and writes this process's PID into it, or
    /// fails at once when another daemon holds it. The OS releases it if the
    /// daemon dies.
    pub fn lock_daemon(&self) -> Result<DaemonLock, StoreError> {
        let path = self.state_dir.join("daemon.lock");
        let lock = |source| StoreError::Lock {
            path: path.clone(),
            source,
        };
        fs::create_dir_all(&self.state_dir).map_err(lock)?;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(lock)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                // Windows does not let others read a locked file.
                let pid = fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| text.trim().parse().ok());
                return Err(StoreError::DaemonRunning { pid });
            }
            Err(fs::TryLockError::Error(source)) => return Err(lock(source)),
        }
        file.set_len(0).map_err(lock)?;
        writeln!(file, "{}", std::process::id()).map_err(lock)?;
        Ok(DaemonLock { _file: file })
    }

    pub fn pause_path(&self) -> PathBuf {
        self.state_dir.join("paused")
    }

    /// The saved pause, or `None` when alerts are not paused. A pause that
    /// has ended is still returned; check [`Pause::active`].
    pub fn load_pause(&self) -> Result<Option<Pause>, StoreError> {
        let path = self.pause_path();
        match fs::read_to_string(&path) {
            Ok(text) => Pause::parse(&text)
                .map(Some)
                .ok_or(StoreError::InvalidPause(path)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(StoreError::Read { path, source }),
        }
    }

    pub fn save_pause(&self, pause: &Pause) -> Result<(), StoreError> {
        let path = self.pause_path();
        replace_file(&path, pause.to_text().as_bytes())
            .map_err(|source| StoreError::Write { path, source })
    }

    /// Ends the pause. Returns whether there was one.
    pub fn clear_pause(&self) -> Result<bool, StoreError> {
        let path = self.pause_path();
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(source) => Err(StoreError::Write { path, source }),
        }
    }

    pub fn pending_path(&self) -> PathBuf {
        self.state_dir.join("pending.json")
    }

    /// Reads the pending list; empty when there is none yet.
    pub fn load_pending(&self) -> Result<Pending, StoreError> {
        let path = self.pending_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Pending::default()),
            Err(source) => return Err(StoreError::Read { path, source }),
        };
        Pending::parse(&text).map_err(|source| StoreError::Pending { path, source })
    }

    /// Saves the pending list, replacing the old one in one step.
    pub fn save_pending(&self, pending: &Pending) -> Result<(), StoreError> {
        let path = self.pending_path();
        replace_file(&path, pending.to_json().as_bytes())
            .map_err(|source| StoreError::Write { path, source })
    }

    /// Writes a new config, unless one exists. Returns whether it wrote one.
    pub fn create_config(&self, text: &str) -> Result<bool, StoreError> {
        let path = self.config_path();
        let write = |source| StoreError::Write {
            path: path.clone(),
            source,
        };
        fs::create_dir_all(&self.config_dir).map_err(write)?;
        let mut file = match fs::File::create_new(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
            Err(source) => return Err(write(source)),
        };
        io::Write::write_all(&mut file, text.as_bytes()).map_err(write)?;
        file.sync_all().map_err(write)?;
        Ok(true)
    }

    /// Saves the root's baseline, replacing the old one in one step: a crash
    /// leaves either the old file or the new one, never half of one.
    pub fn save_baseline(&self, root: &Path, baseline: &Baseline) -> Result<(), StoreError> {
        let path = self.baseline_path(root);
        replace_file(&path, baseline.to_text().as_bytes())
            .map_err(|source| StoreError::Write { path, source })
    }

    /// Deletes the root's baseline, if it has one.
    pub fn remove_baseline(&self, root: &Path) -> Result<(), StoreError> {
        let path = self.baseline_path(root);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(StoreError::Write { path, source }),
        }
    }

    /// Waits until no daemon runs: returns at once when none does, otherwise
    /// when it exits, crashes included. The OS wakes it; nothing is polled.
    pub fn wait_until_no_daemon(&self) -> Result<(), StoreError> {
        let path = self.state_dir.join("daemon.lock");
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(source) => return Err(StoreError::Lock { path, source }),
        };
        // A shared lock waits for the daemon's exclusive one to go.
        file.lock_shared()
            .map_err(|source| StoreError::Lock { path, source })
    }

    /// Whether a daemon is running: `Some` with its PID when known. Only
    /// tests the daemon lock; neither keeps nor changes it.
    pub fn daemon_running(&self) -> Result<Option<Option<u32>>, StoreError> {
        let path = self.state_dir.join("daemon.lock");
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(StoreError::Lock { path, source }),
        };
        match file.try_lock_shared() {
            Ok(()) => Ok(None),
            Err(fs::TryLockError::WouldBlock) => Ok(Some(
                fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| text.trim().parse().ok()),
            )),
            Err(fs::TryLockError::Error(source)) => Err(StoreError::Lock { path, source }),
        }
    }
}

/// Writes `bytes` to a temporary file next to `path`, then renames it over
/// `path`.
fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        io::Write::write_all(&mut file, bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// 64-bit FNV-1a: tiny, and stable across Rust versions, unlike std's hasher.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::new("config", "state")
    }

    fn absolute(slashed: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        slashed
            .split('/')
            .fold(PathBuf::from(root), |path, part| path.join(part))
    }

    #[test]
    fn state_lock_excludes_others_until_dropped() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        let lock = store.lock_state().unwrap();
        let other = fs::File::open(state.path().join("lock")).unwrap();
        assert!(other.try_lock().is_err());
        drop(lock);
        assert!(other.try_lock().is_ok());
    }

    #[test]
    fn second_daemon_lock_fails_with_pid() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        let lock = store.lock_daemon().unwrap();
        let error = store.lock_daemon().unwrap_err();
        assert!(matches!(error, StoreError::DaemonRunning { .. }), "{error}");
        if cfg!(unix) {
            assert!(matches!(
                error,
                StoreError::DaemonRunning { pid: Some(pid) } if pid == std::process::id()
            ));
        }
        drop(lock);
        assert!(store.lock_daemon().is_ok());
    }

    #[test]
    fn waiting_returns_when_the_daemon_exits() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        store.wait_until_no_daemon().unwrap();
        let lock = store.lock_daemon().unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(lock);
        });
        let start = std::time::Instant::now();
        store.wait_until_no_daemon().unwrap();
        assert!(start.elapsed() >= std::time::Duration::from_millis(250));
        release.join().unwrap();
        assert_eq!(store.daemon_running().unwrap(), None);
    }

    #[test]
    fn daemon_running_follows_the_lock() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        assert_eq!(store.daemon_running().unwrap(), None);
        let lock = store.lock_daemon().unwrap();
        assert!(store.daemon_running().unwrap().is_some());
        drop(lock);
        assert_eq!(store.daemon_running().unwrap(), None);
    }

    #[test]
    fn baseline_file_is_named_after_root_folder() {
        let path = store().baseline_path(&absolute("home/me/.config"));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(".config-"), "{name}");
        assert!(name.ends_with(".txt"), "{name}");
        assert_eq!(path.parent().unwrap(), Path::new("state").join("baseline"));
    }

    #[test]
    fn same_folder_name_in_two_places_gets_two_files() {
        let one = store().baseline_path(&absolute("a/Documents"));
        let two = store().baseline_path(&absolute("b/Documents"));
        assert_ne!(one, two);
    }

    #[test]
    fn baseline_file_name_is_stable() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn unusual_characters_become_underscores() {
        let path = store().baseline_path(&absolute("home/me/My Files"));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("My_Files-"), "{name}");
    }

    #[test]
    fn filesystem_root_is_named_root() {
        let path = store().baseline_path(&absolute(""));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("root-"), "{name}");
    }

    #[test]
    fn no_lists_folder_means_no_lists() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        assert!(store.load_lists().unwrap().is_empty());
    }

    #[test]
    fn loads_finished_lists_by_name() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        let dir = store.lists_dir();
        fs::create_dir_all(&dir).unwrap();
        let zshenv = absolute("home/me/.zshenv");
        fs::write(dir.join("yadm.txt"), "").unwrap();
        fs::write(dir.join("chezmoi.txt"), format!("{}\n", zshenv.display())).unwrap();
        fs::write(dir.join("chezmoi.txt.tmp"), "half written").unwrap();
        fs::write(dir.join("notes.md"), "not a list").unwrap();
        let lists = store.load_lists().unwrap();
        let names: Vec<&str> = lists.iter().map(|list| list.name.as_str()).collect();
        assert_eq!(names, ["chezmoi", "yadm"]);
        assert_eq!(lists[0].paths, [zshenv]);
    }

    #[test]
    fn saves_and_removes_lists() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        let list = List {
            name: "chezmoi".into(),
            paths: vec![absolute("home/me/.zshenv")],
        };
        store.save_list(&list).unwrap();
        assert_eq!(store.load_lists().unwrap(), [list]);
        assert!(store.remove_list("chezmoi").unwrap());
        assert!(!store.remove_list("chezmoi").unwrap());
        assert!(store.load_lists().unwrap().is_empty());
    }

    #[test]
    fn invalid_list_names_its_file() {
        let state = tempfile::tempdir().unwrap();
        let store = Store::new("config", state.path());
        let dir = store.lists_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("bad.txt"), ".zshenv\n").unwrap();
        let error = store.load_lists().unwrap_err();
        assert!(
            matches!(&error, StoreError::List { path, .. } if path == &dir.join("bad.txt")),
            "{error}"
        );
    }
}
