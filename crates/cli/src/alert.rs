//! Desktop notifications from the daemon: new entries arriving close
//! together are gathered into one notification per watched folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use homekeeper_core::pending::PendingItem;

/// How many names a notification lists before "and N more".
const LISTED: usize = 5;

/// Gathers new entries for `batch`, then shows them.
pub struct Alerts {
    enabled: bool,
    batch: Duration,
    home: Option<PathBuf>,
    queued: Vec<PendingItem>,
    due: Option<Instant>,
}

impl Alerts {
    pub fn new(enabled: bool, batch: Duration, home: Option<PathBuf>) -> Self {
        Self {
            enabled,
            batch,
            home,
            queued: Vec::new(),
            due: None,
        }
    }

    pub fn set_batch(&mut self, batch: Duration) {
        self.batch = batch;
    }

    /// Queues `item`; the first one of a batch starts its window.
    pub fn push(&mut self, item: PendingItem, now: Instant) {
        if !self.enabled {
            return;
        }
        self.due.get_or_insert(now + self.batch);
        self.queued.push(item);
    }

    /// When the current batch is due.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Shows the batch once it is due.
    pub fn flush_due(&mut self, now: Instant) {
        if self.due.is_none_or(|due| due > now) {
            return;
        }
        self.due = None;
        for (summary, body) in messages(&std::mem::take(&mut self.queued), self.home.as_deref()) {
            show(summary, body);
        }
    }
}

/// One `(summary, body)` per watched folder, in folder order.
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
fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.to_string_lossy().replace('\\', "/")),
        None => path.display().to_string(),
    }
}

/// Whether a failure to notify was reported already.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Shows a notification on its own thread, so a slow notification service
/// never holds up the daemon. The first failure is reported; later ones are
/// not, since they would only repeat it.
fn show(summary: String, body: String) {
    std::thread::spawn(move || {
        let shown = notify_rust::Notification::new()
            .appname(crate::TITLE)
            .summary(&summary)
            .body(&body)
            .show();
        if let Err(error) = shown
            && !FAILED.swap(true, Ordering::Relaxed)
        {
            eprintln!("warning: cannot show notifications: {error}; new entries are still printed");
        }
    });
}

#[cfg(test)]
mod tests {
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
    fn batch_waits_for_its_window() {
        let mut alerts = Alerts::new(true, Duration::from_secs(2), None);
        let start = Instant::now();
        alerts.push(item(&home(), "a", false), start);
        alerts.push(item(&home(), "b", false), start + Duration::from_secs(1));
        assert_eq!(alerts.due(), Some(start + Duration::from_secs(2)));
    }

    #[test]
    fn disabled_alerts_queue_nothing() {
        let mut alerts = Alerts::new(false, Duration::from_secs(2), None);
        alerts.push(item(&home(), "a", false), Instant::now());
        assert_eq!(alerts.due(), None);
    }
}
