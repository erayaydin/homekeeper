//! `homekeeper daemon`: run the daemon in the foreground, printing new
//! entries to stdout and everything else to stderr.

use std::path::{Path, PathBuf};

use homekeeper_core::daemon::{Daemon, Event};
use homekeeper_core::pending::PendingItem;
use homekeeper_core::store::Store;

use crate::{alert, describe, home, show};

pub fn run(store: &Store, notifications: bool) -> Result<u8, String> {
    let home = home()?;
    let mut report = |event| print(event, notifications, &home);
    Daemon::new()
        .run(store, &home, &|name| std::env::var_os(name), &mut report)
        .map_err(|error| error.to_string())?;
    Ok(0)
}

fn print(event: Event, notifications: bool, home: &Path) {
    match event {
        Event::Started {
            watching,
            pending_before,
        } => {
            if pending_before > 0 {
                eprintln!("{pending_before} pending from before; `homekeeper pending` lists them");
            }
            eprintln!("watching {}", folders(watching));
        }
        Event::New(item) => println!("{}", line(&item)),
        Event::Paused(pause) => {
            if let Some(pause) = describe(&pause) {
                eprintln!("alerts paused {pause}");
            }
        }
        Event::Resumed(held) => {
            eprintln!(
                "resumed; {} new while paused",
                if held.is_empty() {
                    "nothing".to_owned()
                } else {
                    held.len().to_string()
                }
            );
            for item in &held {
                println!("{}", line(item));
            }
        }
        Event::Reloaded { watching } => eprintln!("reloaded; watching {}", folders(watching)),
        Event::Notify(items) => {
            if notifications {
                alert::show(&items, Some(home));
            }
        }
        Event::Warning(message) => eprintln!("warning: {message}"),
    }
}

fn line(item: &PendingItem) -> String {
    let path: PathBuf = item.root.join(&item.path);
    show(&path, item.is_dir)
}

fn folders(count: usize) -> String {
    format!("{count} {}", if count == 1 { "folder" } else { "folders" })
}
