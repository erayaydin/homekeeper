//! The config file: which roots to watch and which entries are allowed.
//!
//! ```toml
//! [global]
//! allow = [".DS_Store"]
//!
//! [[watch]]
//! path = "~"
//! allow = [".cache/**"]
//!
//! [[watch]]
//! path = "~/Documents"
//! recursive = true
//!
//! [[watch]]
//! path = "${XDG_STATE_HOME:-~/.local/state}"
//! ```
//!
//! Watch paths may use `~` and environment variables; see [`crate::expand`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::expand::{ExpandError, expand, variables};

/// The parsed config, with every root path expanded to an absolute path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Allow rules that apply to every root.
    pub allow: Vec<String>,
    /// The folders to watch, in the order the file lists them.
    pub roots: Vec<Root>,
    /// How long a new entry must exist before it is reported, so files that
    /// programs create and delete right away are not.
    pub settle: Duration,
    /// How long the daemon gathers new entries into one notification.
    pub batch: Duration,
}

/// The default of `settle_ms`.
pub const DEFAULT_SETTLE: Duration = Duration::from_secs(3);

/// The default of `batch_ms`.
pub const DEFAULT_BATCH: Duration = Duration::from_secs(2);

/// A watched folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    /// Absolute path of the folder.
    pub path: PathBuf,
    /// Check every entry below the folder, not only its direct children.
    pub recursive: bool,
    /// Allow rules relative to `path`.
    pub allow: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Boxed: the parser's error is large, and every error that holds a
    /// `ConfigError` would grow with it.
    #[error("invalid config: {0}")]
    Syntax(Box<toml::de::Error>),
    #[error("invalid watch path: {0}")]
    Path(#[from] ExpandError),
    #[error("{} is watched twice", .0.display())]
    DuplicateRoot(PathBuf),
}

impl From<toml::de::Error> for ConfigError {
    fn from(error: toml::de::Error) -> Self {
        Self::Syntax(Box::new(error))
    }
}

impl Config {
    /// Parses the config text. Watch paths expand against `home` and the
    /// environment variables `var` returns.
    pub fn parse(
        text: &str,
        home: &Path,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, ConfigError> {
        let raw: RawConfig = toml::from_str(text)?;
        let mut roots: Vec<Root> = Vec::with_capacity(raw.watch.len());
        for watch in raw.watch {
            let path = expand(&watch.path, home, &var)?;
            if roots.iter().any(|root| root.path == path) {
                return Err(ConfigError::DuplicateRoot(path));
            }
            roots.push(Root {
                path,
                recursive: watch.recursive,
                allow: watch.allow,
            });
        }
        Ok(Self {
            allow: raw.global.allow,
            roots,
            settle: raw
                .global
                .settle_ms
                .map_or(DEFAULT_SETTLE, Duration::from_millis),
            batch: raw
                .global
                .batch_ms
                .map_or(DEFAULT_BATCH, Duration::from_millis),
        })
    }
}

/// The environment variables the config's watch paths use, fallbacks
/// included, without repeats.
pub fn used_variables(text: &str) -> Result<Vec<String>, ConfigError> {
    let raw: RawConfig = toml::from_str(text)?;
    let mut names: Vec<String> = Vec::new();
    for watch in raw.watch {
        for name in variables(&watch.path) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    Ok(names)
}

/// The roots `init` watches by default, before checking they exist.
pub fn default_roots() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["~", "~/.config", "~/Library/Application Support"]
    } else if cfg!(windows) {
        &["~", "$APPDATA", "$LOCALAPPDATA"]
    } else {
        &[
            "~",
            "${XDG_CONFIG_HOME:-~/.config}",
            "${XDG_DATA_HOME:-~/.local/share}",
        ]
    }
}

/// The default roots whose folders exist on this machine, as written in the
/// config.
pub fn existing_default_roots(home: &Path, var: impl Fn(&str) -> Option<OsString>) -> Vec<String> {
    default_roots()
        .iter()
        .filter(|root| expand(root, home, &var).is_ok_and(|path| path.is_dir()))
        .map(|root| (*root).to_owned())
        .collect()
}

/// The global allow rules `init` writes: files the OS itself creates.
pub fn default_allow() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &[".DS_Store"]
    } else if cfg!(windows) {
        &["desktop.ini", "Thumbs.db"]
    } else {
        &[]
    }
}

/// Writes the absolute `path` as a watch path: `~/…` when it is under
/// `home`, so the config works for the same folder on other machines, and
/// `$` doubled so it is not read as a variable. `None` when the path is not
/// valid Unicode.
pub fn watch_path_text(path: &Path, home: &Path) -> Option<String> {
    let escape = |text: &str| text.replace('$', "$$");
    match path.strip_prefix(home) {
        Ok(rest) => {
            let parts = rest
                .iter()
                .map(|part| part.to_str().map(escape))
                .collect::<Option<Vec<_>>>()?;
            Some(if parts.is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", parts.join("/"))
            })
        }
        Err(_) => path.to_str().map(escape),
    }
}

/// A commented config file watching `roots` (watch paths as written in the
/// file) with the global rules `allow`.
pub fn template(roots: &[String], allow: &[&str]) -> String {
    let quote = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let allow: Vec<String> = allow.iter().map(|rule| quote(rule)).collect();
    let mut text = String::from(
        "# Homekeeper config.
#
# Each [[watch]] table is a folder to watch. Only its direct children are
# checked unless it has `recursive = true`. Paths may start with ~ and use
# environment variables: $NAME, ${NAME} or ${NAME:-fallback}.
#
# Allow rules use .gitignore syntax, relative to the watched folder:
#   allow = [\".cache\", \"*.log\", \"/Downloads/**/*.part\"]

[global]
# How long a new entry must exist before it is reported, in milliseconds.
# settle_ms = 3000
# How long new entries are gathered into one notification, in milliseconds.
# batch_ms = 2000

# Allowed in every watched folder.
",
    );
    text.push_str(&format!("allow = [{}]\n", allow.join(", ")));
    for root in roots {
        text.push_str(&format!("\n[[watch]]\npath = {}\n", quote(root)));
    }
    text
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    global: RawGlobal,
    #[serde(default)]
    watch: Vec<RawWatch>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGlobal {
    #[serde(default)]
    allow: Vec<String>,
    settle_ms: Option<u64>,
    batch_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWatch {
    path: String,
    #[serde(default)]
    recursive: bool,
    #[serde(default)]
    allow: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\Users\test"
        } else {
            "/home/test"
        })
    }

    fn parse(text: &str) -> Result<Config, ConfigError> {
        Config::parse(text, &home(), |_| None)
    }

    #[test]
    fn empty_file_has_no_roots() {
        let config = parse("").unwrap();
        assert!(config.allow.is_empty());
        assert!(config.roots.is_empty());
        assert_eq!(config.settle, DEFAULT_SETTLE);
        assert_eq!(config.batch, DEFAULT_BATCH);
    }

    #[test]
    fn reads_global_rules_and_roots() {
        let config = parse(
            r#"
            [global]
            allow = [".DS_Store"]

            [[watch]]
            path = "~"
            allow = [".cache/**"]

            [[watch]]
            path = "~/Documents"
            recursive = true
            "#,
        )
        .unwrap();
        assert_eq!(config.allow, [".DS_Store"]);
        assert_eq!(
            config.roots,
            [
                Root {
                    path: home(),
                    recursive: false,
                    allow: vec![".cache/**".into()],
                },
                Root {
                    path: home().join("Documents"),
                    recursive: true,
                    allow: vec![],
                },
            ]
        );
    }

    #[test]
    fn expands_variables_in_watch_paths() {
        let config = Config::parse("[[watch]]\npath = \"$DATA/app\"\n", &home(), |name| {
            (name == "DATA").then(|| home().join("data").into_os_string())
        })
        .unwrap();
        assert_eq!(config.roots[0].path, home().join("data").join("app"));
    }

    #[test]
    fn rejects_invalid_watch_path() {
        let error = parse("[[watch]]\npath = \"Documents\"\n").unwrap_err();
        assert!(matches!(error, ConfigError::Path(ExpandError::Relative(_))));
    }

    #[test]
    fn lists_used_variables() {
        let text = "[[watch]]\npath = \"${XDG_CONFIG_HOME:-~/.config}\"\n\
                    [[watch]]\npath = \"$DATA/a\"\n\
                    [[watch]]\npath = \"$DATA/b\"\n";
        assert_eq!(used_variables(text).unwrap(), ["XDG_CONFIG_HOME", "DATA"]);
    }

    #[test]
    fn reads_settle_delay_and_batch_window() {
        let config = parse("[global]\nsettle_ms = 250\nbatch_ms = 500\n").unwrap();
        assert_eq!(config.settle, Duration::from_millis(250));
        assert_eq!(config.batch, Duration::from_millis(500));
    }

    #[test]
    fn template_parses_back() {
        let roots = vec!["~".to_owned(), "${XDG_CONFIG_HOME:-~/.config}".to_owned()];
        let text = template(&roots, &[".DS_Store", "say \"hi\""]);
        let config = parse(&text).unwrap();
        assert_eq!(config.allow, [".DS_Store", "say \"hi\""]);
        assert_eq!(
            config
                .roots
                .iter()
                .map(|root| &root.path)
                .collect::<Vec<_>>(),
            [&home(), &home().join(".config")]
        );
        assert!(config.roots.iter().all(|root| !root.recursive));
    }

    #[test]
    fn watch_path_text_keeps_dollar_signs() {
        let path = home().join("$weird");
        let text = template(&[watch_path_text(&path, &home()).unwrap()], &[]);
        assert_eq!(parse(&text).unwrap().roots[0].path, path);
    }

    #[test]
    fn watch_path_text_uses_tilde_under_home() {
        assert_eq!(watch_path_text(&home(), &home()).unwrap(), "~");
        assert_eq!(
            watch_path_text(&home().join(".config").join("app"), &home()).unwrap(),
            "~/.config/app"
        );
        let elsewhere = home().parent().unwrap().join("shared");
        assert_eq!(
            watch_path_text(&elsewhere, &home()).unwrap(),
            elsewhere.to_str().unwrap()
        );
    }

    #[test]
    fn default_roots_expand() {
        for root in default_roots() {
            let expanded = expand(root, &home(), |name| match name {
                "APPDATA" | "LOCALAPPDATA" => Some(home().join(name).into_os_string()),
                _ => None,
            });
            assert!(expanded.is_ok(), "{root}: {expanded:?}");
        }
    }

    #[test]
    fn rejects_duplicate_root() {
        let error = parse("[[watch]]\npath = \"~\"\n[[watch]]\npath = \"~/\"\n").unwrap_err();
        assert!(matches!(error, ConfigError::DuplicateRoot(path) if path == home()));
    }

    #[test]
    fn rejects_unknown_keys() {
        let error = parse("[[watch]]\npath = \"~\"\nrecursiv = true\n").unwrap_err();
        assert!(matches!(error, ConfigError::Syntax(_)));
    }
}
