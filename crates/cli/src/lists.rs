//! `homekeeper lists [set|rm]`: allow lists, paths another tool manages.

use std::io::Read;

use clap::Subcommand;
use homekeeper_core::lists::{List, valid_name};
use homekeeper_core::store::Store;

#[derive(Subcommand)]
pub enum Action {
    /// Replace an allow list with the paths on stdin, one absolute path per
    /// line, such as `chezmoi managed --path-style=absolute | homekeeper
    /// lists set chezmoi`.
    Set {
        /// The list's name: letters, digits, `.`, `_` and `-`
        name: String,
    },
    /// Delete an allow list.
    Rm {
        /// The list's name
        name: String,
    },
}

pub fn run(store: &Store, action: Option<Action>) -> Result<u8, String> {
    match action {
        Some(Action::Set { name }) => set(store, &name),
        Some(Action::Rm { name }) => rm(store, &name),
        None => show(store),
    }
}

fn set(store: &Store, name: &str) -> Result<u8, String> {
    if !valid_name(name) {
        return Err(format!(
            "{name:?} is not a list name; use letters, digits, `.`, `_` and `-`"
        ));
    }
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|error| format!("cannot read stdin: {error}"))?;
    let list = List::parse(name, &text).map_err(|error| format!("stdin: {error}"))?;
    if list.paths.is_empty() {
        // A failed command before the pipe gives no paths: keep the old list.
        return Err(format!(
            "no paths on stdin; `homekeeper lists rm {name}` deletes the list"
        ));
    }
    let _lock = store.lock_state().map_err(|error| error.to_string())?;
    store.save_list(&list).map_err(|error| error.to_string())?;
    eprintln!("{name}: {}", paths(list.paths.len()));
    Ok(0)
}

fn rm(store: &Store, name: &str) -> Result<u8, String> {
    let _lock = store.lock_state().map_err(|error| error.to_string())?;
    if !store.remove_list(name).map_err(|error| error.to_string())? {
        return Err(format!("there is no allow list named {name:?}"));
    }
    eprintln!("deleted the allow list {name:?}");
    Ok(0)
}

fn show(store: &Store) -> Result<u8, String> {
    let lists = store.load_lists().map_err(|error| error.to_string())?;
    for list in &lists {
        say!("{}\t{}", list.name, paths(list.paths.len()));
    }
    if lists.is_empty() {
        eprintln!("no allow lists; `homekeeper lists set <NAME>` reads one from stdin");
    }
    Ok(0)
}

/// `count` paths, for people.
pub fn paths(count: usize) -> String {
    format!("{count} {}", if count == 1 { "path" } else { "paths" })
}
