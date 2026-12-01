use std::path::{MAIN_SEPARATOR, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use homekeeper_core::allow::Case;
use homekeeper_core::check::check_root;
use homekeeper_core::store::Store;

/// Watch folders in your home directory and get notified about new files.
#[derive(Parser)]
#[command(name = "homekeeper", version)]
struct Cli {
    /// Folder that holds config.toml [default: homekeeper in the OS config
    /// folder]
    #[arg(long, global = true, value_name = "DIR")]
    config_dir: Option<PathBuf>,

    /// Folder that holds the baselines [default: homekeeper in the OS state
    /// folder]
    #[arg(long, global = true, value_name = "DIR")]
    state_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List entries that neither the allow rules nor the baseline cover.
    ///
    /// Prints one path per line, folders with a trailing separator. Exits
    /// with 0 when nothing is new, 1 when something is, 2 on an error.
    Check,
}

/// Something new was found.
const FOUND: u8 = 1;
/// Something went wrong.
const FAILED: u8 = 2;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(FAILED)
        }
    }
}

fn run(cli: Cli) -> Result<u8, String> {
    let store = match (cli.config_dir, cli.state_dir) {
        (Some(config), Some(state)) => Store::new(config, state),
        (config, state) => {
            let platform =
                Store::platform().ok_or("cannot find the OS config and state folders")?;
            Store::new(
                config.unwrap_or_else(|| platform.config_dir().to_owned()),
                state.unwrap_or_else(|| platform.state_dir().to_owned()),
            )
        }
    };
    match cli.command {
        Command::Check => check(&store),
    }
}

fn check(store: &Store) -> Result<u8, String> {
    let home = std::env::home_dir().ok_or("cannot find the home folder")?;
    let config = store
        .load_config(&home, |name| std::env::var_os(name))
        .map_err(|error| error.to_string())?;
    let case = Case::platform();
    let mut new = 0;
    let mut failed = false;
    for root in &config.roots {
        let result = match check_root(&config, root, store, case) {
            Ok(result) => result,
            Err(error) => {
                eprintln!("error: {}: {error}", root.path.display());
                failed = true;
                continue;
            }
        };
        if !result.has_baseline {
            eprintln!(
                "warning: {} has no baseline yet, so every entry the allow rules do not cover is new; run `homekeeper init`",
                root.path.display()
            );
        }
        for error in &result.unreadable {
            eprintln!("warning: {error}");
        }
        for entry in &result.new {
            let separator = if entry.is_dir {
                MAIN_SEPARATOR.to_string()
            } else {
                String::new()
            };
            println!("{}{separator}", root.path.join(&entry.path).display());
        }
        new += result.new.len();
    }
    if config.roots.is_empty() {
        eprintln!("warning: the config watches no folders");
    }
    eprintln!(
        "{} new {}",
        if new == 0 {
            "no".into()
        } else {
            new.to_string()
        },
        if new == 1 { "entry" } else { "entries" }
    );
    Ok(if failed {
        FAILED
    } else if new > 0 {
        FOUND
    } else {
        0
    })
}
