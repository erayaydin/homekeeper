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

use serde::Deserialize;

use crate::expand::{ExpandError, expand};

/// The parsed config, with every root path expanded to an absolute path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Allow rules that apply to every root.
    pub allow: Vec<String>,
    /// The folders to watch, in the order the file lists them.
    pub roots: Vec<Root>,
}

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
    #[error("invalid config: {0}")]
    Syntax(#[from] toml::de::Error),
    #[error("invalid watch path: {0}")]
    Path(#[from] ExpandError),
    #[error("{} is watched twice", .0.display())]
    DuplicateRoot(PathBuf),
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
        })
    }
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
