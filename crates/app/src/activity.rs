//! What happened since the app started, for the Activity view.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// How many entries the log keeps.
const KEPT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A new entry was reported.
    New,
    /// Someone did something in the window.
    Action,
    /// The engine started, paused, reloaded…
    Info,
    Warning,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    pub kind: Kind,
    pub text: String,
}

#[derive(Default)]
pub struct Log {
    entries: Mutex<VecDeque<Activity>>,
}

impl Log {
    pub fn push(&self, kind: Kind, text: impl Into<String>) {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis() as u64)
            .unwrap_or(0);
        let mut entries = self.entries.lock().expect("activity lock");
        if entries.len() == KEPT {
            entries.pop_back();
        }
        entries.push_front(Activity {
            at,
            kind,
            text: text.into(),
        });
    }

    /// The entries, newest first.
    pub fn list(&self) -> Vec<Activity> {
        self.entries
            .lock()
            .expect("activity lock")
            .iter()
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_newest_first() {
        let log = Log::default();
        log.push(Kind::Info, "first");
        log.push(Kind::New, "second");
        let texts: Vec<_> = log.list().into_iter().map(|entry| entry.text).collect();
        assert_eq!(texts, ["second", "first"]);
    }

    #[test]
    fn keeps_the_latest_entries() {
        let log = Log::default();
        for index in 0..KEPT + 5 {
            log.push(Kind::Info, index.to_string());
        }
        let list = log.list();
        assert_eq!(list.len(), KEPT);
        assert_eq!(list[0].text, (KEPT + 4).to_string());
        assert_eq!(list[KEPT - 1].text, "5");
    }
}
