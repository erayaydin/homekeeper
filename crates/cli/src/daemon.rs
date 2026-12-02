//! `homekeeper daemon`: run the daemon in the foreground, printing new
//! entries to stdout and everything else to stderr, or both to a log file.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use homekeeper_core::daemon::{Daemon, DaemonError, Event};
use homekeeper_core::pending::PendingItem;
use homekeeper_core::store::{Store, StoreError};

use crate::{TITLE, alert, describe, home, show};

/// A log grown past this is set aside as `<name>.1` when the daemon starts.
const LOG_LIMIT: u64 = 1024 * 1024;

/// How `homekeeper daemon` runs.
pub struct Options<'a> {
    pub notifications: bool,
    pub log_file: Option<&'a Path>,
    /// When the app or another daemon already watches, say so and succeed
    /// instead of failing, so the user service is not restarted in a loop.
    pub skip_if_running: bool,
}

pub fn run(store: &Store, options: &Options) -> Result<u8, String> {
    let mut out = match options.log_file {
        Some(path) => Out::File(open_log(path)?),
        None => Out::Terminal,
    };
    let home = home()?;
    let mut report = |event| print(&mut out, event, options.notifications, &home);
    let result = Daemon::new().run(store, &home, &|name| std::env::var_os(name), &mut report);
    match result {
        Ok(()) => Ok(0),
        Err(DaemonError::Store(StoreError::DaemonRunning { pid })) if options.skip_if_running => {
            let by = pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default();
            out.note(&format!(
                "{TITLE} is already watching{by}, in the app or another daemon; exiting"
            ));
            Ok(0)
        }
        Err(error) => {
            // In a terminal, the error is printed by the caller.
            if let Out::File(file) = &mut out {
                log(file, &format!("error: {error}"));
            }
            Err(error.to_string())
        }
    }
}

/// Where the daemon's output goes.
enum Out {
    /// New entries to stdout, the rest to stderr.
    Terminal,
    /// Everything to the log, each line with the time.
    File(File),
}

impl Out {
    /// A new entry.
    fn entry(&mut self, line: &str) {
        match self {
            Out::Terminal => say!("{line}"),
            Out::File(file) => log(file, line),
        }
    }

    /// Anything else: progress, warnings, errors.
    fn note(&mut self, line: &str) {
        match self {
            Out::Terminal => eprintln!("{line}"),
            Out::File(file) => log(file, line),
        }
    }
}

fn log(file: &mut File, line: &str) {
    // A full disk must not stop the watching.
    let _ = writeln!(file, "{} {line}", timestamp(SystemTime::now()));
}

/// Opens the log for appending, first setting it aside as `<name>.1` when it
/// has grown past [`LOG_LIMIT`].
fn open_log(path: &Path) -> Result<File, String> {
    let fail = |error: std::io::Error| format!("cannot open the log {}: {error}", path.display());
    if fs::metadata(path).is_ok_and(|metadata| metadata.len() > LOG_LIMIT) {
        let mut previous = path.as_os_str().to_owned();
        previous.push(".1");
        fs::rename(path, previous).map_err(fail)?;
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(fail)?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(fail)
}

/// `time` as `YYYY-MM-DD HH:MM:SS`, in UTC.
fn timestamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_date(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// The calendar date `days` after 1970-01-01, by Howard Hinnant's
/// `civil_from_days`.
fn civil_date(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

fn print(out: &mut Out, event: Event, notifications: bool, home: &Path) {
    match event {
        Event::Started {
            watching,
            pending_before,
        } => {
            if pending_before > 0 {
                out.note(&format!(
                    "{pending_before} pending from before; `homekeeper pending` lists them"
                ));
            }
            out.note(&format!("watching {}", folders(watching)));
        }
        Event::New(item) => out.entry(&line(&item)),
        Event::Paused(pause) => {
            if let Some(pause) = describe(&pause) {
                out.note(&format!("alerts paused {pause}"));
            }
        }
        Event::Resumed(held) => {
            out.note(&format!(
                "resumed; {} new while paused",
                if held.is_empty() {
                    "nothing".to_owned()
                } else {
                    held.len().to_string()
                }
            ));
            for item in &held {
                out.entry(&line(item));
            }
        }
        Event::Reloaded { watching } => {
            out.note(&format!("reloaded; watching {}", folders(watching)))
        }
        Event::Notify(items) => {
            if notifications {
                alert::show(&items, Some(home));
            }
        }
        Event::Warning(message) => out.note(&format!("warning: {message}")),
    }
}

fn line(item: &PendingItem) -> String {
    let path: PathBuf = item.root.join(&item.path);
    show(&path, item.is_dir)
}

fn folders(count: usize) -> String {
    format!("{count} {}", if count == 1 { "folder" } else { "folders" })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn timestamps_are_utc_calendar_times() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01 00:00:00");
        let leap_day = UNIX_EPOCH + Duration::from_secs(951_782_400 + 3_723);
        assert_eq!(timestamp(leap_day), "2000-02-29 01:02:03");
        let late = UNIX_EPOCH + Duration::from_secs(1_796_166_873);
        assert_eq!(timestamp(late), "2026-12-01 23:14:33");
    }

    #[test]
    fn large_log_is_set_aside() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("daemon.log");
        fs::write(&path, vec![b'x'; LOG_LIMIT as usize + 1]).unwrap();
        let mut file = open_log(&path).unwrap();
        log(&mut file, "fresh");
        assert!(folder.path().join("daemon.log.1").exists());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.ends_with(" fresh\n"), "{text}");
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn small_log_is_appended_to() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("logs").join("daemon.log");
        log(&mut open_log(&path).unwrap(), "one");
        log(&mut open_log(&path).unwrap(), "two");
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(!folder.path().join("logs").join("daemon.log.1").exists());
    }
}
