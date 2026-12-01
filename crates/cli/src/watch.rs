//! `homekeeper watch add|rm|list`: managing the watched folders.

use std::path::{Path, PathBuf};

use clap::Subcommand;
use homekeeper_core::allow::Case;
use homekeeper_core::config::watch_path_text;
use homekeeper_core::edit::{add_root, remove_root};
use homekeeper_core::store::Store;

use crate::{home, load_config, load_roots, take};

#[derive(Subcommand)]
pub enum Action {
    /// Watch a folder, and take its baseline: what is in it now is accepted.
    Add {
        /// The folder
        path: PathBuf,
        /// Check every entry below the folder, not only its direct children
        #[arg(long)]
        recursive: bool,
    },
    /// Stop watching a folder, and delete its baseline.
    Rm {
        /// The watched folder
        path: PathBuf,
    },
    /// List the watched folders.
    List,
}

pub fn run(store: &Store, action: Action) -> Result<u8, String> {
    match action {
        Action::Add { path, recursive } => add(store, &path, recursive),
        Action::Rm { path } => rm(store, &path),
        Action::List => list(store),
    }
}

fn add(store: &Store, path: &Path, recursive: bool) -> Result<u8, String> {
    let home = home()?;
    let absolute: PathBuf = std::path::absolute(path)
        .map_err(|error| error.to_string())?
        .components()
        .collect();
    if !absolute.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    let text = watch_path_text(&absolute, &home)
        .ok_or_else(|| format!("{} is not valid Unicode", path.display()))?;
    add_root(
        store,
        &home,
        |name| std::env::var_os(name),
        &text,
        recursive,
    )
    .map_err(|error| error.to_string())?;
    eprintln!("watching {}", absolute.display());
    let config = load_config(store, &home)?;
    let root = config
        .roots
        .iter()
        .find(|root| root.path == absolute)
        .ok_or("the added folder is missing from the config")?;
    Ok(if take(store, &config, root, Case::platform()) {
        0
    } else {
        crate::FAILED
    })
}

fn rm(store: &Store, path: &Path) -> Result<u8, String> {
    let home = home()?;
    let roots = load_roots(store)?;
    let index = roots
        .find_user_root(path)
        .ok_or_else(|| format!("{} is not a watched folder", path.display()))?;
    let root = roots.get(index).ok_or("no such root")?.root.path.clone();
    remove_root(store, &home, |name| std::env::var_os(name), &root)
        .map_err(|error| error.to_string())?;
    store
        .remove_baseline(&root)
        .map_err(|error| error.to_string())?;
    eprintln!("stopped watching {}", root.display());
    Ok(0)
}

fn list(store: &Store) -> Result<u8, String> {
    let roots = load_roots(store)?;
    let config = load_config(store, &home()?)?;
    for root in roots.iter() {
        let rules = config.allow.len() + root.root.allow.len();
        let baseline = if root.has_baseline {
            format!("baseline of {}", root.baseline.len())
        } else {
            "no baseline".to_owned()
        };
        println!(
            "{}\t{}\t{rules} {}\t{baseline}",
            root.root.path.display(),
            if root.root.recursive {
                "recursive"
            } else {
                "shallow"
            },
            if rules == 1 { "rule" } else { "rules" },
        );
    }
    if roots.is_empty() {
        eprintln!("no folders watched; `homekeeper watch add <PATH>` adds one");
    }
    Ok(0)
}
