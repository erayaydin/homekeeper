/// Prints a line to stdout, like `say!`, but exits quietly when the reader
/// went away, such as `head` after its first line: with 141, the code a Unix
/// tool gets from SIGPIPE, so scripts can still tell the output was cut short.
macro_rules! say {
    ($($arg:tt)*) => {
        $crate::say_line(format_args!($($arg)*))
    };
}

mod alert;
mod daemon;
mod lists;
mod service;
mod watch;

use std::fmt;
use std::io::{self, Write};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use homekeeper_core::accept::{Target, accept};
use homekeeper_core::allow::Case;
use homekeeper_core::check::{baseline_root, check_root};
use homekeeper_core::config::{
    Config, Root, default_allow, existing_default_roots, template, watch_path_text,
};
use homekeeper_core::edit::{Scope, allow};
use homekeeper_core::pause::{Pause, format_duration, parse_duration};
use homekeeper_core::pending::PendingItem;
use homekeeper_core::roots::Roots;
use homekeeper_core::scan::Problems;
use homekeeper_core::store::Store;

/// The program's name, for files, services and the command itself.
pub(crate) const NAME: &str = "homekeeper";

/// The program's name as people see it.
pub(crate) const TITLE: &str = homekeeper_core::TITLE;

/// Watch folders in your home directory and get notified about new files.
#[derive(Parser)]
#[command(name = NAME, version)]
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

    /// Create the config and take the baseline of every watched folder.
    ///
    /// Writes a default config unless one exists, then takes the baseline of
    /// each watched folder that has none yet: everything in it now is
    /// accepted. Existing baselines are kept.
    Init {
        /// Watch this folder instead of the defaults (repeatable)
        #[arg(long, value_name = "PATH")]
        watch: Vec<PathBuf>,
    },

    /// Watch the folders and report each new entry as it appears.
    ///
    /// Scans every folder once at start, then prints new entries in the same
    /// format as `check`, after they have existed for `settle_ms`, and shows
    /// desktop notifications, gathering entries that arrive within `batch_ms`.
    /// Runs until stopped.
    Daemon {
        /// Only print new entries; show no desktop notifications
        #[arg(long)]
        no_notifications: bool,
        /// Write everything to this file, each line with the time, instead of
        /// the terminal; set aside as FILE.1 once over 1 MiB
        #[arg(long, value_name = "FILE")]
        log_file: Option<PathBuf>,
        /// When the app or another daemon is already watching, exit
        /// successfully instead of failing; the user service runs with this
        #[arg(long)]
        skip_if_running: bool,
    },

    /// List new entries that were reported and not yet decided on.
    Pending,

    /// Accept entries on this machine, so they are no longer new.
    ///
    /// Adds them to their watched folder's baseline in the state folder. In a
    /// recursive folder, a folder's current contents are accepted too. To
    /// allow entries by name on every machine, use `allow` instead.
    Accept {
        /// Entries to accept
        #[arg(required_unless_present = "pending")]
        paths: Vec<PathBuf>,
        /// Accept every pending entry
        #[arg(long, conflicts_with = "paths")]
        pending: bool,
    },

    /// Allow entries by rule, on every machine that uses this config.
    ///
    /// Adds .gitignore-style rules, relative to the watched folder, to
    /// config.toml, keeping its comments. To accept particular entries on
    /// this machine only, use `accept` instead.
    Allow {
        /// Rules, such as `*.log`, `.cache` or `/Downloads/**/*.part`
        #[arg(required = true)]
        rules: Vec<String>,
        /// Add them to this watched folder's rules
        #[arg(
            long,
            value_name = "PATH",
            required_unless_present = "global",
            conflicts_with = "global"
        )]
        root: Option<PathBuf>,
        /// Add them to the rules of every watched folder
        #[arg(long)]
        global: bool,
    },

    /// Add, remove or list watched folders.
    Watch {
        #[command(subcommand)]
        action: watch::Action,
    },

    /// Show whether the daemon runs, and how many folders and pending
    /// entries there are.
    Status,

    /// Pause alerts. The daemon keeps tracking, and reports what appeared
    /// once the pause ends.
    Pause {
        /// How long, such as `30m`, `2h` or `1h30m` [default: until `resume`]
        #[arg(value_parser = duration)]
        duration: Option<std::time::Duration>,
    },

    /// End a pause.
    Resume,

    /// Run the daemon as a user service, started at every login.
    ///
    /// Uses a systemd user unit on Linux, a LaunchAgent on macOS and a Task
    /// Scheduler task on Windows.
    Service {
        #[command(subcommand)]
        action: service::Action,
    },

    /// Take the baseline again, accepting everything in the folder now.
    Baseline {
        /// Watched folders to take it for [default: all]
        roots: Vec<PathBuf>,
    },

    /// Show, set or delete allow lists: paths another tool manages here.
    ///
    /// A listed path, and every folder above it, is known like a baseline
    /// entry, so what a dotfiles manager puts in a watched folder is not
    /// reported. Lists are about this machine and live in the state folder.
    /// Without an action, shows each list and how many paths it has.
    Lists {
        #[command(subcommand)]
        action: Option<lists::Action>,
    },
}

/// Something new was found.
const FOUND: u8 = 1;
/// Something went wrong.
pub(crate) const FAILED: u8 = 2;

/// Exit code after a closed stdout: 128 + SIGPIPE.
const CLOSED_OUTPUT: i32 = 141;

/// What `say!` runs.
pub(crate) fn say_line(line: fmt::Arguments) {
    let mut stdout = io::stdout().lock();
    let written = stdout
        .write_fmt(line)
        .and_then(|()| stdout.write_all(b"\n"))
        .and_then(|()| stdout.flush());
    match written {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
            std::process::exit(CLOSED_OUTPUT)
        }
        Err(error) => {
            eprintln!("error: cannot write the output: {error}");
            std::process::exit(i32::from(FAILED));
        }
    }
}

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
    // Folders given here, the service passes on to its daemon.
    let mut daemon_args = Vec::new();
    for (flag, dir) in [
        ("--config-dir", &cli.config_dir),
        ("--state-dir", &cli.state_dir),
    ] {
        if let Some(dir) = dir {
            let absolute = std::path::absolute(dir).map_err(|error| error.to_string())?;
            daemon_args.push(flag.to_owned());
            daemon_args.push(absolute.to_string_lossy().into_owned());
        }
    }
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
        Command::Daemon {
            no_notifications,
            log_file,
            skip_if_running,
        } => daemon::run(
            &store,
            &daemon::Options {
                notifications: !no_notifications,
                log_file: log_file.as_deref(),
                skip_if_running,
            },
        ),
        Command::Pending => pending(&store),
        Command::Accept { paths, pending } => accept_entries(&store, &paths, pending),
        Command::Allow { rules, root, .. } => allow_rules(&store, &rules, root.as_deref()),
        Command::Watch { action } => watch::run(&store, action),
        Command::Status => status(&store),
        Command::Service { action } => service::run(action, &store, &daemon_args),
        Command::Pause { duration } => pause(&store, duration),
        Command::Resume => resume(&store),
        Command::Init { watch } => init(&store, &watch),
        Command::Baseline { roots } => baseline(&store, &roots),
        Command::Lists { action } => lists::run(&store, action),
    }
}

/// How an entry is printed: its path, with a trailing separator for a folder.
fn show(path: &Path, is_dir: bool) -> String {
    let separator = if is_dir {
        MAIN_SEPARATOR.to_string()
    } else {
        String::new()
    };
    format!("{}{separator}", path.display())
}

fn home() -> Result<PathBuf, String> {
    std::env::home_dir().ok_or_else(|| "cannot find the home folder".to_owned())
}

fn load_config(store: &Store, home: &Path) -> Result<Config, String> {
    store
        .load_config(home, |name| std::env::var_os(name))
        .map_err(|error| error.to_string())
}

fn init(store: &Store, watch: &[PathBuf]) -> Result<u8, String> {
    let home = home()?;
    let roots = if watch.is_empty() {
        existing_default_roots(&home, |name| std::env::var_os(name))
    } else {
        watch
            .iter()
            .map(|path| {
                let absolute: PathBuf = std::path::absolute(path)
                    .map_err(|error| error.to_string())?
                    .components()
                    .collect();
                watch_path_text(&absolute, &home)
                    .ok_or_else(|| format!("{} is not valid Unicode", path.display()))
            })
            .collect::<Result<_, _>>()?
    };
    let config_path = store.config_path();
    let created = store
        .create_config(&template(&roots, default_allow()))
        .map_err(|error| error.to_string())?;
    if created {
        eprintln!("created {}", config_path.display());
    } else {
        eprintln!("keeping the existing {}", config_path.display());
        if !watch.is_empty() {
            eprintln!(
                "warning: --watch only applies to a new config; edit the existing one to change folders"
            );
        }
    }
    let config = load_config(store, &home)?;
    let case = Case::platform();
    let mut failed = false;
    for root in &config.roots {
        let shown = root.path.display();
        let has_baseline = match store.load_baseline(&root.path, case) {
            Ok(baseline) => baseline.is_some(),
            Err(error) => {
                eprintln!("error: {error}");
                failed = true;
                continue;
            }
        };
        if has_baseline {
            eprintln!("{shown}: keeping its baseline (`homekeeper baseline` takes it again)");
            continue;
        }
        failed |= !take(store, &config, root, case);
    }
    eprintln!("run `homekeeper check` to list new entries");
    Ok(if failed { FAILED } else { 0 })
}

fn baseline(store: &Store, paths: &[PathBuf]) -> Result<u8, String> {
    let home = home()?;
    let config = load_config(store, &home)?;
    let mut selected = Vec::new();
    for path in paths {
        let absolute: PathBuf = std::path::absolute(path)
            .map_err(|error| error.to_string())?
            .components()
            .collect();
        let root = config
            .roots
            .iter()
            .find(|root| root.path == absolute)
            .ok_or_else(|| format!("{} is not a watched folder", path.display()))?;
        selected.push(root);
    }
    if paths.is_empty() {
        selected.extend(&config.roots);
    }
    let case = Case::platform();
    let mut failed = false;
    for root in selected {
        failed |= !take(store, &config, root, case);
    }
    Ok(if failed { FAILED } else { 0 })
}

/// Takes and saves one root's baseline, reporting on stderr. Returns whether
/// it worked.
fn take(store: &Store, config: &Config, root: &Root, case: Case) -> bool {
    match baseline_root(config, root, store, case) {
        Ok((count, problems)) => {
            warn(&problems);
            eprintln!(
                "{}: baseline of {count} {}",
                root.path.display(),
                if count == 1 { "entry" } else { "entries" }
            );
            true
        }
        Err(error) => {
            eprintln!("error: {}: {error}", root.path.display());
            false
        }
    }
}

fn warn(problems: &Problems) {
    for error in &problems.unreadable {
        eprintln!("warning: {error}");
    }
    for error in &problems.unencodable {
        eprintln!("warning: {error}");
    }
}

fn load_roots(store: &Store) -> Result<Roots, String> {
    let config = load_config(store, &home()?)?;
    Roots::load(&config, store, Case::platform()).map_err(|error| error.to_string())
}

/// The pending items that are still new.
fn still_pending(store: &Store, roots: &Roots) -> Result<Vec<PendingItem>, String> {
    let pending = store.load_pending().map_err(|error| error.to_string())?;
    Ok(roots.still_pending(&pending))
}

fn duration(text: &str) -> Result<std::time::Duration, String> {
    parse_duration(text)
        .ok_or_else(|| format!("{text:?} is not a duration; write e.g. 90s, 30m, 2h, 1d or 1h30m"))
}

/// How a pause reads for people, or `None` when it has ended.
fn describe(pause: &Pause) -> Option<String> {
    let now = std::time::SystemTime::now();
    if !pause.active(now) {
        return None;
    }
    Some(match pause.remaining(now) {
        Some(left) => format!("for another {}", format_duration(left)),
        None => "until `homekeeper resume`".to_owned(),
    })
}

fn pause(store: &Store, duration: Option<std::time::Duration>) -> Result<u8, String> {
    let pause = Pause::starting(std::time::SystemTime::now(), duration);
    store
        .save_pause(&pause)
        .map_err(|error| error.to_string())?;
    eprintln!(
        "paused {}",
        describe(&pause).unwrap_or_else(|| "for no time".to_owned())
    );
    Ok(0)
}

fn resume(store: &Store) -> Result<u8, String> {
    let was = store.load_pause().ok().flatten();
    store.clear_pause().map_err(|error| error.to_string())?;
    if was.as_ref().and_then(describe).is_some() {
        eprintln!("resumed");
    } else {
        eprintln!("alerts were not paused");
    }
    Ok(0)
}

fn status(store: &Store) -> Result<u8, String> {
    let daemon = match store.daemon_running().map_err(|error| error.to_string())? {
        Some(Some(pid)) => format!("running (pid {pid})"),
        Some(None) => "running".to_owned(),
        None => "not running".to_owned(),
    };
    say!("daemon   {daemon}");
    let paused = store
        .load_pause()
        .map_err(|error| error.to_string())?
        .as_ref()
        .and_then(describe)
        .unwrap_or_else(|| "no".to_owned());
    say!("paused   {paused}");
    let roots = load_roots(store)?;
    say!("folders  {}", roots.len());
    say!("pending  {}", still_pending(store, &roots)?.len());
    let lists = store.load_lists().map_err(|error| error.to_string())?;
    let lists: Vec<String> = lists
        .iter()
        .map(|list| format!("{} ({})", list.name, lists::paths(list.paths.len())))
        .collect();
    say!(
        "lists    {}",
        if lists.is_empty() {
            "none".to_owned()
        } else {
            lists.join(", ")
        }
    );
    Ok(0)
}

fn pending(store: &Store) -> Result<u8, String> {
    let roots = load_roots(store)?;
    let pending = still_pending(store, &roots)?;
    for item in &pending {
        say!("{}", show(&item.root.join(&item.path), item.is_dir));
    }
    eprintln!(
        "{} pending",
        if pending.is_empty() {
            "nothing".to_owned()
        } else {
            pending.len().to_string()
        }
    );
    Ok(0)
}

fn allow_rules(store: &Store, rules: &[String], root: Option<&Path>) -> Result<u8, String> {
    let home = home()?;
    let (scope, place) = match root {
        None => (Scope::Global, "every watched folder".to_owned()),
        Some(path) => {
            let roots = load_roots(store)?;
            let index = roots
                .find_user_root(path)
                .ok_or_else(|| format!("{} is not a watched folder", path.display()))?;
            let root = &roots.get(index).ok_or("no such root")?.root.path;
            (Scope::Root(root.clone()), root.display().to_string())
        }
    };
    let added = allow(
        store,
        &home,
        |name| std::env::var_os(name),
        Case::platform(),
        &scope,
        rules,
    )
    .map_err(|error| error.to_string())?;
    for (rule, added) in rules.iter().zip(added) {
        if added {
            eprintln!("allowed {rule:?} in {place}");
        } else {
            eprintln!("{rule:?} was already allowed in {place}");
        }
    }
    Ok(0)
}

fn accept_entries(store: &Store, paths: &[PathBuf], all_pending: bool) -> Result<u8, String> {
    let roots = load_roots(store)?;
    let targets: Vec<Target> = if all_pending {
        still_pending(store, &roots)?
            .into_iter()
            .filter_map(|item| {
                Some(Target {
                    root: roots.find(&item.root)?,
                    path: item.path,
                })
            })
            .collect()
    } else {
        paths
            .iter()
            .map(|path| {
                let (root, path) = roots
                    .locate_user_path(path)
                    .ok_or_else(|| format!("{} is not inside a watched folder", path.display()))?;
                Ok(Target { root, path })
            })
            .collect::<Result<_, String>>()?
    };
    let (added, problems) =
        accept(&roots, store, Case::platform(), &targets).map_err(|error| error.to_string())?;
    warn(&problems);
    for (target, added) in targets.iter().zip(added) {
        let Some(root) = roots.get(target.root) else {
            continue;
        };
        let shown = root.root.path.join(&target.path);
        match added {
            0 => eprintln!("{} was already accepted", shown.display()),
            1 => eprintln!("accepted {}", shown.display()),
            n => eprintln!(
                "accepted {} and {} entries inside it",
                shown.display(),
                n - 1
            ),
        }
    }
    if targets.is_empty() {
        eprintln!("nothing pending to accept");
    }
    Ok(0)
}

fn check(store: &Store) -> Result<u8, String> {
    let config = load_config(store, &home()?)?;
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
            say!("{}", show(&root.path.join(&entry.path), entry.is_dir));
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
