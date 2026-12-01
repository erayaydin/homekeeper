//! Gathering new entries that arrive close together, so they make one
//! notification per watched folder instead of one each.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::pending::PendingItem;

/// How many names a notification lists before "and N more".
const LISTED: usize = 5;

/// New entries waiting for their batch window to close.
#[derive(Debug)]
pub struct Batch {
    window: Duration,
    queued: Vec<PendingItem>,
    due: Option<Instant>,
}

impl Batch {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            queued: Vec::new(),
            due: None,
        }
    }

    pub fn set_window(&mut self, window: Duration) {
        self.window = window;
    }

    /// Queues `item`; the first one of a batch opens its window.
    pub fn push(&mut self, item: PendingItem, now: Instant) {
        self.due.get_or_insert(now + self.window);
        self.queued.push(item);
    }

    /// When the current batch is due.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// The batch, once its window has closed by `now`.
    pub fn take_due(&mut self, now: Instant) -> Option<Vec<PendingItem>> {
        if self.due.is_none_or(|due| due > now) {
            return None;
        }
        self.due = None;
        Some(std::mem::take(&mut self.queued))
    }
}

/// A notification's `(summary, body)` per watched folder, in folder order:
/// "New in ~" or "3 new in ~/.config", and up to five names.
pub fn messages(items: &[PendingItem], home: Option<&Path>) -> Vec<(String, String)> {
    let mut by_root: BTreeMap<&Path, Vec<&PendingItem>> = BTreeMap::new();
    for item in items {
        by_root.entry(&item.root).or_default().push(item);
    }
    by_root
        .into_iter()
        .map(|(root, items)| {
            let place = tilde(root, home);
            let summary = match items.len() {
                1 => format!("New in {place}"),
                n => format!("{n} new in {place}"),
            };
            let mut names: Vec<String> = items
                .iter()
                .take(LISTED)
                .map(|item| {
                    let name = item.path.to_string_lossy().replace('\\', "/");
                    if item.is_dir { name + "/" } else { name }
                })
                .collect();
            if items.len() > LISTED {
                names.push(format!("and {} more", items.len() - LISTED));
            }
            (summary, names.join("\n"))
        })
        .collect()
}

/// `path` with the home folder written as `~`.
pub fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.to_string_lossy().replace('\\', "/")),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn home() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\Users\me"
        } else {
            "/home/me"
        })
    }

    fn item(root: &Path, path: &str, is_dir: bool) -> PendingItem {
        PendingItem {
            root: root.to_owned(),
            path: path.split('/').collect(),
            is_dir,
        }
    }

    #[test]
    fn one_entry() {
        let items = [item(&home(), ".junk", false)];
        assert_eq!(
            messages(&items, Some(&home())),
            [("New in ~".to_owned(), ".junk".to_owned())]
        );
    }

    #[test]
    fn several_entries_per_folder() {
        let config = home().join(".config");
        let items = [
            item(&config, "a", false),
            item(&home(), ".junk", false),
            item(&config, "b", true),
        ];
        assert_eq!(
            messages(&items, Some(&home())),
            [
                ("New in ~".to_owned(), ".junk".to_owned()),
                ("2 new in ~/.config".to_owned(), "a\nb/".to_owned()),
            ]
        );
    }

    #[test]
    fn long_lists_are_cut() {
        let items: Vec<_> = (0..8)
            .map(|index| item(&home(), &format!("f{index}"), false))
            .collect();
        let (summary, body) = messages(&items, Some(&home())).remove(0);
        assert_eq!(summary, "8 new in ~");
        assert_eq!(body, "f0\nf1\nf2\nf3\nf4\nand 3 more");
    }

    #[test]
    fn folders_outside_home_keep_their_path() {
        let elsewhere = home().parent().unwrap().join("shared");
        let items = [item(&elsewhere, "x", false)];
        assert_eq!(
            messages(&items, Some(&home()))[0].0,
            format!("New in {}", elsewhere.display())
        );
    }

    #[test]
    fn batch_closes_after_its_window() {
        let mut batch = Batch::new(Duration::from_secs(2));
        let start = Instant::now();
        batch.push(item(&home(), "a", false), start);
        batch.push(item(&home(), "b", false), start + Duration::from_secs(1));
        assert_eq!(batch.due(), Some(start + Duration::from_secs(2)));
        assert_eq!(batch.take_due(start + Duration::from_secs(1)), None);
        assert_eq!(
            batch
                .take_due(start + Duration::from_secs(2))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(batch.due(), None);
    }
}
