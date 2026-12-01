//! Watching roots with the OS's own file events: inotify on Linux, FSEvents
//! on macOS, ReadDirectoryChangesW on Windows. Nothing is polled.

use std::path::PathBuf;

use notify::event::{ModifyKind, RenameMode};
use notify::{Config, Event, EventKind, EventKindMask, RecommendedWatcher, RecursiveMode};

use crate::roots::Roots;

/// What the OS reported, reduced to what Homekeeper needs.
#[derive(Debug)]
pub enum Signal {
    /// Something may have appeared at this path: it was created or moved in.
    /// It may be gone again by the time the signal is handled.
    Appeared(PathBuf),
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
        EventKind::Create(_)
        | EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Any)) => event.paths,
        // The old path, then the new one.
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            event.paths.into_iter().skip(1).collect()
        }
        _ => Vec::new(),
    };
    paths.into_iter().map(Signal::Appeared).collect()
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
            .with_event_kinds(EventKindMask::CREATE | EventKindMask::MODIFY_NAME);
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

#[cfg(test)]
mod tests {
    use notify::event::{CreateKind, Flag, ModifyKind, RemoveKind};

    use super::*;

    fn event(kind: EventKind, paths: &[&str]) -> Event {
        paths
            .iter()
            .fold(Event::new(kind), |event, path| event.add_path(path.into()))
    }

    fn appeared(event: Event) -> Vec<PathBuf> {
        signals(Ok(event))
            .into_iter()
            .map(|signal| match signal {
                Signal::Appeared(path) => path,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn create_appears() {
        assert_eq!(
            appeared(event(EventKind::Create(CreateKind::File), &["a"])),
            [PathBuf::from("a")]
        );
    }

    #[test]
    fn rename_target_appears() {
        let to = EventKind::Modify(ModifyKind::Name(RenameMode::To));
        assert_eq!(appeared(event(to, &["new"])), [PathBuf::from("new")]);
        let both = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
        assert_eq!(
            appeared(event(both, &["old", "new"])),
            [PathBuf::from("new")]
        );
    }

    #[test]
    fn rename_of_unknown_direction_may_appear() {
        let any = EventKind::Modify(ModifyKind::Name(RenameMode::Any));
        assert_eq!(appeared(event(any, &["x"])), [PathBuf::from("x")]);
    }

    #[test]
    fn rename_source_and_removal_do_not_appear() {
        let from = EventKind::Modify(ModifyKind::Name(RenameMode::From));
        assert!(appeared(event(from, &["old"])).is_empty());
        let remove = EventKind::Remove(RemoveKind::File);
        assert!(appeared(event(remove, &["gone"])).is_empty());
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
