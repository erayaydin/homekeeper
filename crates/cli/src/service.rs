//! `homekeeper service`: running the daemon as a user service, started at
//! login by the OS: a systemd user unit on Linux, a LaunchAgent on macOS, a
//! Task Scheduler task on Windows.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::Subcommand;
use homekeeper_core::config::used_variables;
use homekeeper_core::login::{self, LAUNCHD_LABEL, SYSTEMD_UNIT, WINDOWS_NAME};
use homekeeper_core::store::Store;

use crate::{NAME, TITLE};

#[derive(Subcommand)]
pub enum Action {
    /// Install the service, start it, and start it at every login.
    Install {
        /// Print the service definition and the commands, and change nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Stop the service and remove it.
    Uninstall,
    /// Start the installed service.
    Start,
    /// Stop the installed service until the next login or `start`.
    Stop,
    /// Show the OS's view of the service.
    Status,
}

/// A command line: the program, then its arguments.
type Cmd = Vec<String>;

/// Environment variables passed to the service, as name and value.
type Env = [(String, String)];

/// How to manage the service on this OS.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    /// The service definition file and its text, if the OS uses one.
    pub file: Option<(PathBuf, String)>,
    /// Run after writing the file.
    pub install: Vec<Cmd>,
    /// Run before removing the file; failures are reported, not fatal.
    pub uninstall: Vec<Cmd>,
    /// Run after removing the file.
    pub after_uninstall: Vec<Cmd>,
    pub start: Vec<Cmd>,
    pub stop: Vec<Cmd>,
    pub status: Cmd,
    /// Where the daemon's output goes, for people.
    pub logs: Option<String>,
}

pub fn run(action: Action, store: &Store, daemon_args: &[String]) -> Result<u8, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot find the homekeeper program: {error}"))?;
    let variables = Variables::of(store);
    let log = store.state_dir().join("daemon.log");
    let plan = plan(&exe, daemon_args, &variables.passed, &log)?;
    if matches!(action, Action::Install { .. }) {
        variables.explain();
        warn_about_app();
    }
    match action {
        Action::Install { dry_run: true } => {
            if let Some((path, text)) = &plan.file {
                say!("# {}\n{text}", path.display());
            }
            for command in &plan.install {
                say!("$ {}", command.join(" "));
            }
            Ok(0)
        }
        Action::Install { dry_run: false } => {
            if let Some((path, text)) = &plan.file {
                if let Some(folder) = path.parent() {
                    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
                }
                fs::write(path, text)
                    .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
                eprintln!("wrote {}", path.display());
            }
            for command in &plan.install {
                execute(command)?;
            }
            eprintln!("installed; the daemon runs now and at every login");
            if let Some(logs) = &plan.logs {
                eprintln!("logs: {logs}");
            }
            Ok(0)
        }
        Action::Uninstall => {
            for command in &plan.uninstall {
                if let Err(error) = execute(command) {
                    eprintln!("warning: {error}");
                }
            }
            if let Some((path, _)) = &plan.file {
                match fs::remove_file(path) {
                    Ok(()) => eprintln!("removed {}", path.display()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(format!("cannot remove {}: {error}", path.display())),
                }
            }
            for command in &plan.after_uninstall {
                execute(command)?;
            }
            eprintln!("uninstalled");
            Ok(0)
        }
        Action::Start => run_all(&plan.start),
        Action::Stop => run_all(&plan.stop),
        Action::Status => {
            let status = Command::new(&plan.status[0])
                .args(&plan.status[1..])
                .status()
                .map_err(|error| format!("cannot run {}: {error}", plan.status[0]))?;
            Ok(if status.success() { 0 } else { crate::FAILED })
        }
    }
}

fn run_all(commands: &[Cmd]) -> Result<u8, String> {
    for command in commands {
        execute(command)?;
    }
    Ok(0)
}

/// Runs `command`, failing with its output when it fails.
fn execute(command: &Cmd) -> Result<(), String> {
    let output = Command::new(&command[0])
        .args(&command[1..])
        .output()
        .map_err(|error| format!("cannot run {}: {error}", command[0]))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "`{}` failed: {}",
            command.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// The environment variables the config's watch paths use, and what the
/// service gets of them.
struct Variables {
    /// Set here, so passed to the service.
    passed: Vec<(String, String)>,
    /// Not set here, so the service does not get them either.
    unset: Vec<String>,
    /// Set here, and seen by the service already: the systemd user manager
    /// has the same value.
    seen: Vec<String>,
}

impl Variables {
    fn of(store: &Store) -> Self {
        let names = store
            .read_config()
            .ok()
            .and_then(|text| used_variables(&text).ok())
            .unwrap_or_default();
        let manager = if cfg!(any(target_os = "macos", windows)) {
            Vec::new()
        } else {
            systemd_environment()
        };
        let mut variables = Self {
            passed: Vec::new(),
            unset: Vec::new(),
            seen: Vec::new(),
        };
        for name in names {
            match std::env::var(&name) {
                Ok(value) if !value.is_empty() => {
                    if manager
                        .iter()
                        .any(|(known, known_value)| *known == name && *known_value == value)
                    {
                        variables.seen.push(name);
                    } else {
                        variables.passed.push((name, value));
                    }
                }
                _ => variables.unset.push(name),
            }
        }
        if cfg!(windows) {
            // A task cannot be given variables; it sees the user's own.
            variables
                .seen
                .extend(variables.passed.drain(..).map(|(name, _)| name));
        }
        variables
    }

    fn explain(&self) {
        for name in &self.unset {
            eprintln!(
                "warning: ${name} is not set here, so the service does not get it either; a watch path using it falls back or fails"
            );
        }
        if cfg!(windows) && !self.seen.is_empty() {
            eprintln!(
                "the config uses {}; the service sees them only as user environment variables (System Properties > Environment Variables), not ones set in a terminal",
                dollars(&self.seen)
            );
        }
        if !self.passed.is_empty() {
            let names: Vec<String> = self.passed.iter().map(|(name, _)| name.clone()).collect();
            eprintln!(
                "passing {} to the service as they are now; run `homekeeper service install` again after changing them",
                dollars(&names)
            );
        }
    }
}

/// Says that the app starts at login too, when it does.
fn warn_about_app() {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    if login::app_starts_at_login(&home, &|name| std::env::var_os(name)) {
        eprintln!(
            "warning: the {TITLE} app starts at login too, and only one of them watches, whichever starts first; you need just one: turn off Start at login in the app's Settings, or run `homekeeper service uninstall`"
        );
    }
}

/// `$A, $B`.
fn dollars(names: &[String]) -> String {
    names
        .iter()
        .map(|name| format!("${name}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The plan for this OS, for the program at `exe` run as `exe daemon
/// --skip-if-running <daemon_args>` with the variables `env`. On Windows,
/// where the service has no console, the daemon writes to the log file `log`.
///
/// When the app is already watching, the daemon exits successfully, which
/// systemd (`Restart=on-failure`) and launchd (`SuccessfulExit`) leave be.
fn plan(exe: &Path, daemon_args: &[String], env: &Env, log: &Path) -> Result<Plan, String> {
    let mut args = vec![
        exe.to_string_lossy().into_owned(),
        "daemon".to_owned(),
        "--skip-if-running".to_owned(),
    ];
    args.extend(daemon_args.iter().cloned());
    if cfg!(target_os = "macos") {
        let home = std::env::home_dir().ok_or("cannot find the home folder")?;
        let uid = uid()?;
        Ok(launchd_plan(&home, &uid, &args, env))
    } else if cfg!(windows) {
        Ok(schtasks_plan(&args, log))
    } else {
        Ok(systemd_plan(&systemd_config_dir()?, &args, env))
    }
}

/// The systemd user manager's environment, which services get; empty when
/// it cannot be read.
fn systemd_environment() -> Vec<(String, String)> {
    Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| line.split_once('='))
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// The config folder systemd searches for user units: `$XDG_CONFIG_HOME`
/// as the user manager has it, which may differ from the shell's, or
/// `~/.config`.
fn systemd_config_dir() -> Result<PathBuf, String> {
    let from_manager = systemd_environment()
        .into_iter()
        .find(|(name, value)| name == "XDG_CONFIG_HOME" && Path::new(value).is_absolute())
        .map(|(_, value)| PathBuf::from(value));
    match from_manager {
        Some(dir) => Ok(dir),
        None => Ok(std::env::home_dir()
            .ok_or("cannot find the home folder")?
            .join(".config")),
    }
}

pub fn systemd_plan(config_dir: &Path, args: &[String], env: &Env) -> Plan {
    let path = config_dir.join("systemd").join("user").join(SYSTEMD_UNIT);
    let exec: Vec<String> = args.iter().map(|arg| systemd_quote(arg)).collect();
    let environment: String = env
        .iter()
        .map(|(name, value)| {
            let assignment = format!("{name}={value}")
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('%', "%%");
            format!("Environment=\"{assignment}\"\n")
        })
        .collect();
    let text = format!(
        "[Unit]
Description={TITLE}, catches the litterbugs dumping junk in your home

[Service]
{environment}ExecStart={}
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
",
        exec.join(" "),
    );
    let systemctl = |words: &[&str]| -> Cmd {
        ["systemctl", "--user"]
            .iter()
            .chain(words)
            .map(|word| word.to_string())
            .collect()
    };
    Plan {
        file: Some((path, text)),
        install: vec![
            systemctl(&["daemon-reload"]),
            systemctl(&["enable", "--now", SYSTEMD_UNIT]),
        ],
        uninstall: vec![systemctl(&["disable", "--now", SYSTEMD_UNIT])],
        after_uninstall: vec![systemctl(&["daemon-reload"])],
        start: vec![systemctl(&["start", SYSTEMD_UNIT])],
        stop: vec![systemctl(&["stop", SYSTEMD_UNIT])],
        status: systemctl(&["status", "--no-pager", SYSTEMD_UNIT]),
        logs: Some(format!("journalctl --user -u {NAME}")),
    }
}

/// Quotes a word for a systemd `ExecStart=` line.
fn systemd_quote(word: &str) -> String {
    let escaped = word
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    if escaped.is_empty() || escaped.contains(char::is_whitespace) || escaped != word {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

pub fn launchd_plan(home: &Path, uid: &str, args: &[String], env: &Env) -> Plan {
    let path = home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCHD_LABEL}.plist"));
    let log = home
        .join("Library")
        .join("Logs")
        .join(NAME)
        .join("daemon.log");
    let program: String = args
        .iter()
        .map(|arg| format!("    <string>{}</string>\n", xml_escape(arg)))
        .collect();
    let log_text = xml_escape(&log.to_string_lossy());
    let environment = if env.is_empty() {
        String::new()
    } else {
        let entries: String = env
            .iter()
            .map(|(name, value)| {
                format!(
                    "    <key>{}</key>\n    <string>{}</string>\n",
                    xml_escape(name),
                    xml_escape(value)
                )
            })
            .collect();
        format!("  <key>EnvironmentVariables</key>\n  <dict>\n{entries}  </dict>\n")
    };
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCHD_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
{program}  </array>
{environment}  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>StandardOutPath</key>
  <string>{log_text}</string>
  <key>StandardErrorPath</key>
  <string>{log_text}</string>
</dict>
</plist>
"#
    );
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{LAUNCHD_LABEL}");
    let plist = path.to_string_lossy().into_owned();
    let launchctl = |words: &[&str]| -> Cmd {
        std::iter::once("launchctl")
            .chain(words.iter().copied())
            .map(str::to_owned)
            .collect()
    };
    Plan {
        file: Some((path, text)),
        install: vec![
            vec![
                "mkdir".to_owned(),
                "-p".to_owned(),
                log.parent()
                    .expect("the log has a folder")
                    .to_string_lossy()
                    .into_owned(),
            ],
            launchctl(&["bootstrap", &domain, &plist]),
        ],
        uninstall: vec![launchctl(&["bootout", &service])],
        after_uninstall: Vec::new(),
        start: vec![launchctl(&["bootstrap", &domain, &plist])],
        stop: vec![launchctl(&["bootout", &service])],
        status: launchctl(&["print", &service]),
        logs: Some(log.display().to_string()),
    }
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The current user's id, for launchd's `gui/<uid>` domain.
fn uid() -> Result<String, String> {
    let output = Command::new("id")
        .arg("-u")
        .output()
        .map_err(|error| format!("cannot run id: {error}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub fn schtasks_plan(args: &[String], log: &Path) -> Plan {
    // A console program started at logon opens a window; a headless
    // console host runs it without one, and without anywhere to print, so
    // the daemon writes to a log file.
    let log_text = log.to_string_lossy().into_owned();
    let command: Vec<String> = std::iter::once("conhost.exe --headless".to_owned())
        .chain(args.iter().map(|arg| windows_quote(arg)))
        .chain(["--log-file".to_owned(), windows_quote(&log_text)])
        .collect();
    let schtasks = |words: &[&str]| -> Cmd {
        std::iter::once("schtasks")
            .chain(words.iter().copied())
            .map(str::to_owned)
            .collect()
    };
    Plan {
        file: None,
        install: vec![
            schtasks(&[
                "/Create",
                "/F",
                "/SC",
                "ONLOGON",
                "/RL",
                "LIMITED",
                "/TN",
                WINDOWS_NAME,
                "/TR",
                &command.join(" "),
            ]),
            schtasks(&["/Run", "/TN", WINDOWS_NAME]),
        ],
        uninstall: vec![schtasks(&["/End", "/TN", WINDOWS_NAME])],
        after_uninstall: vec![schtasks(&["/Delete", "/F", "/TN", WINDOWS_NAME])],
        start: vec![schtasks(&["/Run", "/TN", WINDOWS_NAME])],
        stop: vec![schtasks(&["/End", "/TN", WINDOWS_NAME])],
        status: schtasks(&["/Query", "/V", "/FO", "LIST", "/TN", WINDOWS_NAME]),
        logs: Some(log_text),
    }
}

/// Quotes a word for a Windows command line when it needs it.
fn windows_quote(word: &str) -> String {
    if !word.is_empty() && !word.contains([' ', '\t', '"']) {
        return word.to_owned();
    }
    format!("\"{}\"", word.replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    // Paths compared as text use `/`.
    #[cfg(unix)]
    #[test]
    fn systemd_unit() {
        let plan = systemd_plan(
            Path::new("/home/me/.config"),
            &args(&["/usr/bin/homekeeper", "daemon"]),
            &[],
        );
        let (path, text) = plan.file.unwrap();
        assert_eq!(
            path,
            Path::new("/home/me/.config/systemd/user/homekeeper.service")
        );
        assert_eq!(
            text,
            "[Unit]
Description=Homekeeper, catches the litterbugs dumping junk in your home

[Service]
ExecStart=/usr/bin/homekeeper daemon
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
"
        );
        assert_eq!(
            plan.install[1],
            args(&[
                "systemctl",
                "--user",
                "enable",
                "--now",
                "homekeeper.service"
            ])
        );
    }

    #[test]
    fn systemd_quotes_unusual_words() {
        assert_eq!(systemd_quote("/opt/My Apps/hk"), "\"/opt/My Apps/hk\"");
        assert_eq!(systemd_quote("100%"), "\"100%%\"");
        assert_eq!(systemd_quote("$HOME"), "\"$$HOME\"");
        assert_eq!(systemd_quote("plain"), "plain");
    }

    #[cfg(unix)]
    #[test]
    fn launchd_plist() {
        let plan = launchd_plan(
            Path::new("/Users/me"),
            "501",
            &args(&["/Applications/A & B/hk", "daemon"]),
            &[],
        );
        let (path, text) = plan.file.unwrap();
        assert_eq!(
            path,
            Path::new("/Users/me/Library/LaunchAgents/in.yayd.era.homekeeper.daemon.plist")
        );
        assert!(
            text.contains("<key>Label</key>\n  <string>in.yayd.era.homekeeper.daemon</string>")
        );
        assert!(
            text.contains(
                "<string>/Applications/A &amp; B/hk</string>\n    <string>daemon</string>"
            )
        );
        assert!(text.contains("<string>/Users/me/Library/Logs/homekeeper/daemon.log</string>"));
        assert_eq!(
            plan.install[1],
            args(&[
                "launchctl",
                "bootstrap",
                "gui/501",
                "/Users/me/Library/LaunchAgents/in.yayd.era.homekeeper.daemon.plist"
            ])
        );
        assert_eq!(
            plan.stop[0],
            args(&[
                "launchctl",
                "bootout",
                "gui/501/in.yayd.era.homekeeper.daemon"
            ])
        );
    }

    #[test]
    fn systemd_unit_passes_variables() {
        let env = [
            ("DATA".to_owned(), "/srv/data".to_owned()),
            ("ODD".to_owned(), r#"a "quoted" 100% \ path"#.to_owned()),
        ];
        let (_, text) = systemd_plan(Path::new("/c"), &args(&["hk", "daemon"]), &env)
            .file
            .unwrap();
        assert!(
            text.contains(
                "[Service]\nEnvironment=\"DATA=/srv/data\"\nEnvironment=\"ODD=a \\\"quoted\\\" 100%% \\\\ path\"\nExecStart=hk daemon\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn launchd_plist_passes_variables() {
        let env = [("DATA".to_owned(), "/srv/a&b".to_owned())];
        let (_, text) = launchd_plan(Path::new("/Users/me"), "501", &args(&["hk"]), &env)
            .file
            .unwrap();
        assert!(text.contains(
            "  <key>EnvironmentVariables</key>\n  <dict>\n    <key>DATA</key>\n    <string>/srv/a&amp;b</string>\n  </dict>\n"
        ));
    }

    #[test]
    fn scheduled_task() {
        let plan = schtasks_plan(
            &args(&[r"C:\Program Files\hk.exe", "daemon"]),
            Path::new(r"C:\Users\me\AppData\Local\homekeeper\daemon.log"),
        );
        assert_eq!(plan.file, None);
        let create = &plan.install[0];
        assert_eq!(create[0], "schtasks");
        assert_eq!(
            create.last().unwrap(),
            r#"conhost.exe --headless "C:\Program Files\hk.exe" daemon --log-file C:\Users\me\AppData\Local\homekeeper\daemon.log"#
        );
        assert!(create.contains(&"ONLOGON".to_owned()));
        assert_eq!(
            plan.logs.as_deref(),
            Some(r"C:\Users\me\AppData\Local\homekeeper\daemon.log")
        );
    }
}
