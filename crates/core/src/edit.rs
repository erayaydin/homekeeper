//! Editing the config file: adding allow rules, keeping its comments and
//! formatting.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, Item, Table, value};

use crate::allow::{AllowError, Allowlist, Case};
use crate::config::{Config, ConfigError};
use crate::expand::expand;
use crate::store::{Store, StoreError};

/// Where a rule goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// `[global] allow`: every root.
    Global,
    /// The `allow` of the `[[watch]]` table whose path expands to this one.
    Root(PathBuf),
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Allow(#[from] AllowError),
    #[error("the config cannot be edited: {0}")]
    Syntax(#[from] toml_edit::TomlError),
    #[error("the edited config is not valid: {0}")]
    Invalid(#[from] ConfigError),
    #[error("{} is not a watched folder", .0.display())]
    NoSuchRoot(PathBuf),
    #[error("`allow` in {0} is not a list")]
    NotAList(String),
}

/// Adds `rules` to `scope` in the config, under the state lock. Returns, for
/// each rule, whether it was added (`false`: it was there already).
pub fn allow(
    store: &Store,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
    case: Case,
    scope: &Scope,
    rules: &[String],
) -> Result<Vec<bool>, EditError> {
    Allowlist::new(rules.iter().map(String::as_str), case)?;
    let _lock = store.lock_state()?;
    let text = store.read_config()?;
    let (edited, added) = add_rules(&text, scope, rules, home, &var)?;
    Config::parse(&edited, home, &var)?;
    if added.iter().any(|added| *added) {
        store.write_config(&edited)?;
    }
    Ok(added)
}

/// Adds `rules` to `scope` in the config `text`. Returns the new text and,
/// for each rule, whether it was added.
pub fn add_rules(
    text: &str,
    scope: &Scope,
    rules: &[String],
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<(String, Vec<bool>), EditError> {
    let mut document: DocumentMut = text.parse()?;
    let (table, name) = match scope {
        Scope::Global => {
            let global = document
                .entry("global")
                .or_insert_with(|| Item::Table(Table::new()));
            let global = global
                .as_table_mut()
                .ok_or_else(|| EditError::NotAList("[global]".into()))?;
            (global, "[global]".to_owned())
        }
        Scope::Root(root) => {
            let watches = document
                .get_mut("watch")
                .and_then(Item::as_array_of_tables_mut)
                .ok_or_else(|| EditError::NoSuchRoot(root.clone()))?;
            let table = watches
                .iter_mut()
                .find(|watch| {
                    watch
                        .get("path")
                        .and_then(Item::as_str)
                        .and_then(|path| expand(path, home, &var).ok())
                        .is_some_and(|path| path == *root)
                })
                .ok_or_else(|| EditError::NoSuchRoot(root.clone()))?;
            (table, format!("the [[watch]] of {}", root.display()))
        }
    };
    let list = table
        .entry("allow")
        .or_insert_with(|| value(Array::new()))
        .as_array_mut()
        .ok_or(EditError::NotAList(name))?;
    let added = rules
        .iter()
        .map(|rule| {
            let present = list.iter().any(|item| item.as_str() == Some(rule));
            if !present {
                list.push(rule.as_str());
            }
            !present
        })
        .collect();
    Ok((document.to_string(), added))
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

    fn add(text: &str, scope: &Scope, rules: &[&str]) -> Result<(String, Vec<bool>), EditError> {
        let rules: Vec<String> = rules.iter().map(|rule| rule.to_string()).collect();
        add_rules(text, scope, &rules, &home(), |_| None)
    }

    fn parse(text: &str) -> Config {
        Config::parse(text, &home(), |_| None).unwrap()
    }

    const CONFIG: &str = "# My config.

[global]
# Allowed everywhere.
allow = [\".DS_Store\"]

[[watch]]
path = \"~\" # home

[[watch]]
path = \"~/.config\"
allow = [\"nvim\"]
";

    #[test]
    fn adds_global_rule_keeping_comments() {
        let (text, added) = add(CONFIG, &Scope::Global, &["*.log"]).unwrap();
        assert_eq!(added, [true]);
        assert!(
            text.contains("allow = [\".DS_Store\", \"*.log\"]"),
            "{text}"
        );
        assert!(text.contains("# My config."));
        assert!(text.contains("# Allowed everywhere."));
        assert!(text.contains("path = \"~\" # home"));
    }

    #[test]
    fn adds_root_rule_to_matching_watch() {
        let scope = Scope::Root(home().join(".config"));
        let (text, _) = add(CONFIG, &scope, &["fish"]).unwrap();
        let config = parse(&text);
        assert_eq!(config.roots[1].allow, ["nvim", "fish"]);
        assert!(config.roots[0].allow.is_empty());
    }

    #[test]
    fn creates_missing_allow_list() {
        let (text, _) = add(CONFIG, &Scope::Root(home()), &[".cache"]).unwrap();
        assert_eq!(parse(&text).roots[0].allow, [".cache"]);
    }

    #[test]
    fn creates_missing_global_table() {
        let (text, _) = add("[[watch]]\npath = \"~\"\n", &Scope::Global, &["x"]).unwrap();
        assert_eq!(parse(&text).allow, ["x"]);
    }

    #[test]
    fn skips_rules_already_there() {
        let (text, added) = add(CONFIG, &Scope::Global, &[".DS_Store", "x"]).unwrap();
        assert_eq!(added, [false, true]);
        assert_eq!(parse(&text).allow, [".DS_Store", "x"]);
    }

    #[test]
    fn rejects_unwatched_root() {
        let scope = Scope::Root(home().join("Documents"));
        assert!(matches!(
            add(CONFIG, &scope, &["x"]),
            Err(EditError::NoSuchRoot(path)) if path == home().join("Documents")
        ));
    }

    #[test]
    fn rejects_allow_that_is_not_a_list() {
        assert!(matches!(
            add("[global]\nallow = 3\n", &Scope::Global, &["x"]),
            Err(EditError::NotAList(_))
        ));
    }
}
