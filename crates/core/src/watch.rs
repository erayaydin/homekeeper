//! Watching roots with the OS's own file events: inotify on Linux, FSEvents
//! on macOS, ReadDirectoryChangesW on Windows. Nothing is polled.

use std::path::PathBuf;

use notify::event::ModifyKind;
use notify::{Config, Event, EventKind, EventKindMask, RecommendedWatcher, RecursiveMode};

use crate::roots::Roots;

/// What the OS reported, reduced to what Homekeeper needs.
#[derive(Debug)]
pub enum Signal {
    /// Something changed at this path: it was created, moved in, moved out
    /// or removed. Whether it exists now tells which.
    Changed(PathBuf),
    /// The OS lost events, so the reported changes can no longer be trusted;
    /// scan again. `Some` when the OS says which folder.
    Rescan(Option<PathBuf>),
    /// The watcher failed, for example when a root was removed.
    Error(notify::Error),
}

/// The signals one OS event makes.
pub fn signals(event: notify::Result<Event>) -> Vec<Signal> {
    let event = match event {
        Ok(event) => event,
        Err(error) => return vec![Signal::Error(error)],
    };
    if event.need_rescan() {
        return vec![Signal::Rescan(event.paths.into_iter().next())];
    }
    let paths = match event.kind {
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) => {
            event.paths
        }
        _ => Vec::new(),
    };
    paths.into_iter().map(Signal::Changed).collect()
}

/// A root that could not be watched.
#[derive(Debug, thiserror::Error)]
#[error("cannot watch {}: {source}", path.display())]
pub struct WatchError {
    pub path: PathBuf,
    #[source]
    pub source: notify::Error,
}

/// Watches every root until dropped.
pub struct Watcher {
    _watcher: RecommendedWatcher,
}

impl Watcher {
    /// Starts watching each root's real path, recursively when the root is
    /// recursive, and hands every signal to `send`, on the watcher's own
    /// thread. Roots that cannot be watched are returned and the rest are
    /// watched anyway.
    pub fn start(
        roots: &Roots,
        mut send: impl FnMut(Signal) + Send + 'static,
    ) -> Result<(Self, Vec<WatchError>), notify::Error> {
        let config = Config::default()
            .with_follow_symlinks(false)
            .with_event_kinds(
                EventKindMask::CREATE | EventKindMask::REMOVE | EventKindMask::MODIFY_NAME,
            );
        let mut watcher = <RecommendedWatcher as notify::Watcher>::new(
            move |event| signals(event).into_iter().for_each(&mut send),
            config,
        )?;
        let mut failed = Vec::new();
        for root in roots.iter() {
            let mode = if root.root.recursive {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            };
            if let Err(source) = notify::Watcher::watch(&mut watcher, &root.watch_path, mode) {
                failed.push(WatchError {
                    path: root.root.path.clone(),
                    source,
                });
            }
        }
        Ok((Self { _watcher: watcher }, failed))
    }
}

/// Watches a few folders, not recursively, for any change to their entries,
/// in-place writes included: for the daemon's own config and baselines.
pub struct FolderWatcher {
    _watcher: RecommendedWatcher,
}

impl FolderWatcher {
    /// Starts watching `folders` and hands every changed path to `send`, on
    /// the watcher's own thread. Folders that cannot be watched are returned.
    pub fn start(
        folders: &[PathBuf],
        mut send: impl FnMut(PathBuf) + Send + 'static,
    ) -> Result<(Self, Vec<WatchError>), notify::Error> {
        let config = Config::default().with_event_kinds(EventKindMask::CORE);
        let mut watcher = <RecommendedWatcher as notify::Watcher>::new(
            move |event: notify::Result<Event>| {
                if let Ok(event) = event {
                    event.paths.into_iter().for_each(&mut send);
                }
            },
            config,
        )?;
        let mut failed = Vec::new();
        for folder in folders {
            if let Err(source) =
                notify::Watcher::watch(&mut watcher, folder, RecursiveMode::NonRecursive)
            {
                failed.push(WatchError {
                    path: folder.clone(),
                    source,
                });
            }
        }
        Ok((Self { _watcher: watcher }, failed))
    }
}

#[cfg(test)]
mod tests {
    use notify::event::{CreateKind, Flag, ModifyKind, RemoveKind, RenameMode};

    use super::*;

    fn event(kind: EventKind, paths: &[&str]) -> Event {
        paths
            .iter()
            .fold(Event::new(kind), |event, path| event.add_path(path.into()))
    }

    fn changed(event: Event) -> Vec<PathBuf> {
        signals(Ok(event))
            .into_iter()
            .map(|signal| match signal {
                Signal::Changed(path) => path,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn create_and_remove_change() {
        assert_eq!(
            changed(event(EventKind::Create(CreateKind::File), &["a"])),
            [PathBuf::from("a")]
        );
        assert_eq!(
            changed(event(EventKind::Remove(RemoveKind::File), &["a"])),
            [PathBuf::from("a")]
        );
    }

    #[test]
    fn rename_changes_both_paths() {
        for mode in [RenameMode::To, RenameMode::From, RenameMode::Any] {
            let kind = EventKind::Modify(ModifyKind::Name(mode));
            assert_eq!(changed(event(kind, &["x"])), [PathBuf::from("x")]);
        }
        let both = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
        assert_eq!(
            changed(event(both, &["old", "new"])),
            [PathBuf::from("old"), PathBuf::from("new")]
        );
    }

    #[test]
    fn content_changes_do_not_count() {
        let data = EventKind::Modify(ModifyKind::Data(notify::event::DataChange::Any));
        assert!(changed(event(data, &["a"])).is_empty());
    }

    #[test]
    fn lost_events_ask_for_rescan() {
        let lost = Event::new(EventKind::Other).set_flag(Flag::Rescan);
        assert!(matches!(
            signals(Ok(lost)).as_slice(),
            [Signal::Rescan(None)]
        ));
        let lost_in = Event::new(EventKind::Other)
            .set_flag(Flag::Rescan)
            .add_path("dir".into());
        assert!(matches!(
            signals(Ok(lost_in)).as_slice(),
            [Signal::Rescan(Some(path))] if path == &PathBuf::from("dir")
        ));
    }

    #[test]
    fn errors_pass_through() {
        let error = notify::Error::generic("boom");
        assert!(matches!(signals(Err(error)).as_slice(), [Signal::Error(_)]));
    }
}
