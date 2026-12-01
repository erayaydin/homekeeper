//! `homekeeper service`: running the daemon as a user service, started at
//! login by the OS: a systemd user unit on Linux, a LaunchAgent on macOS, a
//! Task Scheduler task on Windows.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::Subcommand;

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

pub fn run(action: Action, daemon_args: &[String]) -> Result<u8, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot find the homekeeper program: {error}"))?;
    let plan = plan(&exe, daemon_args)?;
    match action {
        Action::Install { dry_run: true } => {
            if let Some((path, text)) = &plan.file {
                println!("# {}\n{text}", path.display());
            }
            for command in &plan.install {
                println!("$ {}", command.join(" "));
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

/// The plan for this OS, for the program at `exe` run as `exe daemon
/// <daemon_args>`.
fn plan(exe: &Path, daemon_args: &[String]) -> Result<Plan, String> {
    let mut args = vec![exe.to_string_lossy().into_owned(), "daemon".to_owned()];
    args.extend(daemon_args.iter().cloned());
    if cfg!(target_os = "macos") {
        let home = std::env::home_dir().ok_or("cannot find the home folder")?;
        let uid = uid()?;
        Ok(launchd_plan(&home, &uid, &args))
    } else if cfg!(windows) {
        Ok(schtasks_plan(&args))
    } else {
        Ok(systemd_plan(&systemd_config_dir()?, &args))
    }
}

/// The config folder systemd searches for user units: `$XDG_CONFIG_HOME`
/// as the user manager has it, which may differ from the shell's, or
/// `~/.config`.
fn systemd_config_dir() -> Result<PathBuf, String> {
    let from_manager = Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .find_map(|line| line.strip_prefix("XDG_CONFIG_HOME="))
                .filter(|value| Path::new(value).is_absolute())
                .map(PathBuf::from)
        });
    match from_manager {
        Some(dir) => Ok(dir),
        None => Ok(std::env::home_dir()
            .ok_or("cannot find the home folder")?
            .join(".config")),
    }
}

pub fn systemd_plan(config_dir: &Path, args: &[String]) -> Plan {
    let unit = format!("{NAME}.service");
    let path = config_dir.join("systemd").join("user").join(&unit);
    let exec: Vec<String> = args.iter().map(|arg| systemd_quote(arg)).collect();
    let text = format!(
        "[Unit]
Description={TITLE}, catches the litterbugs dumping junk in your home

[Service]
ExecStart={}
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
            systemctl(&["enable", "--now", &unit]),
        ],
        uninstall: vec![systemctl(&["disable", "--now", &unit])],
        after_uninstall: vec![systemctl(&["daemon-reload"])],
        start: vec![systemctl(&["start", &unit])],
        stop: vec![systemctl(&["stop", &unit])],
        status: systemctl(&["status", "--no-pager", &unit]),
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

pub fn launchd_plan(home: &Path, uid: &str, args: &[String]) -> Plan {
    let path = home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{NAME}.plist"));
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
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{NAME}</string>
  <key>ProgramArguments</key>
  <array>
{program}  </array>
  <key>RunAtLoad</key>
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
    let service = format!("{domain}/{NAME}");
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

pub fn schtasks_plan(args: &[String]) -> Plan {
    // A console program started at logon opens a window; a headless
    // console host runs it without one.
    let command: Vec<String> = std::iter::once("conhost.exe --headless".to_owned())
        .chain(args.iter().map(|arg| windows_quote(arg)))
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
                TITLE,
                "/TR",
                &command.join(" "),
            ]),
            schtasks(&["/Run", "/TN", TITLE]),
        ],
        uninstall: vec![schtasks(&["/End", "/TN", TITLE])],
        after_uninstall: vec![schtasks(&["/Delete", "/F", "/TN", TITLE])],
        start: vec![schtasks(&["/Run", "/TN", TITLE])],
        stop: vec![schtasks(&["/End", "/TN", TITLE])],
        status: schtasks(&["/Query", "/V", "/FO", "LIST", "/TN", TITLE]),
        logs: None,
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
        );
        let (path, text) = plan.file.unwrap();
        assert_eq!(
            path,
            Path::new("/Users/me/Library/LaunchAgents/homekeeper.plist")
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
                "/Users/me/Library/LaunchAgents/homekeeper.plist"
            ])
        );
        assert_eq!(
            plan.stop[0],
            args(&["launchctl", "bootout", "gui/501/homekeeper"])
        );
    }

    #[test]
    fn scheduled_task() {
        let plan = schtasks_plan(&args(&[r"C:\Program Files\hk.exe", "daemon"]));
        assert_eq!(plan.file, None);
        let create = &plan.install[0];
        assert_eq!(create[0], "schtasks");
        assert_eq!(
            create.last().unwrap(),
            r#"conhost.exe --headless "C:\Program Files\hk.exe" daemon"#
        );
        assert!(create.contains(&"ONLOGON".to_owned()));
    }
}
