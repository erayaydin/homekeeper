//! The status line at the top of the tray menu.

/// Who watches the folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Starting,
    /// This app runs the engine.
    Running,
    /// The background service (`homekeeper daemon`) runs it; the app only
    /// shows its state.
    Attached,
    /// No config yet: the window's first-run setup makes one.
    NotSetUp,
    /// Nothing watches; the reason.
    Failed(String),
}

/// What the status line shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub mode: Mode,
    pub folders: usize,
    pub pending: usize,
    pub paused: bool,
}

impl Snapshot {
    pub fn starting() -> Self {
        Self {
            mode: Mode::Starting,
            folders: 0,
            pending: 0,
            paused: false,
        }
    }

    pub fn line(&self) -> String {
        let activity = match &self.mode {
            Mode::Starting => return "Starting…".to_owned(),
            Mode::NotSetUp => return format!("Not set up yet: open {}", crate::TITLE),
            Mode::Failed(reason) => return format!("Not watching: {reason}"),
            Mode::Running | Mode::Attached if self.paused => "Alerts paused".to_owned(),
            Mode::Running | Mode::Attached => format!(
                "Watching {} {}",
                self.folders,
                if self.folders == 1 {
                    "folder"
                } else {
                    "folders"
                }
            ),
        };
        let pending = match self.pending {
            0 => "nothing pending".to_owned(),
            n => format!("{n} pending"),
        };
        let by = if self.mode == Mode::Attached {
            format!(" (by {}'s background service)", crate::TITLE)
        } else {
            String::new()
        };
        format!("{activity} · {pending}{by}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(mode: Mode, pending: usize, paused: bool) -> Snapshot {
        Snapshot {
            mode,
            folders: 3,
            pending,
            paused,
        }
    }

    #[test]
    fn running() {
        assert_eq!(
            snapshot(Mode::Running, 2, false).line(),
            "Watching 3 folders · 2 pending"
        );
        assert_eq!(
            snapshot(Mode::Running, 0, false).line(),
            "Watching 3 folders · nothing pending"
        );
    }

    #[test]
    fn paused() {
        assert_eq!(
            snapshot(Mode::Running, 1, true).line(),
            "Alerts paused · 1 pending"
        );
    }

    #[test]
    fn attached() {
        assert_eq!(
            snapshot(Mode::Attached, 0, false).line(),
            "Watching 3 folders · nothing pending (by Homekeeper's background service)"
        );
    }

    #[test]
    fn failed_and_starting() {
        assert_eq!(
            snapshot(Mode::Failed("no config".into()), 0, false).line(),
            "Not watching: no config"
        );
        assert_eq!(snapshot(Mode::Starting, 0, false).line(), "Starting…");
        assert_eq!(
            snapshot(Mode::NotSetUp, 0, false).line(),
            "Not set up yet: open Homekeeper"
        );
    }
}
