//! Editing the config file: adding allow rules and watched folders, keeping
//! its comments and formatting.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, value};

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
    #[error("`watch` in the config is not a list of [[watch]] tables")]
    NotWatchTables,
    #[error("{0} is too large for the config")]
    TooLarge(u64),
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

/// Sets the `[global]` number `key`, such as `settle_ms`, under the state
/// lock; `None` removes it, so its default applies.
pub fn set_global_number(
    store: &Store,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
    key: &str,
    number: Option<u64>,
) -> Result<(), EditError> {
    let _lock = store.lock_state()?;
    let edited = set_global_number_text(&store.read_config()?, key, number)?;
    Config::parse(&edited, home, &var)?;
    store.write_config(&edited)?;
    Ok(())
}

/// Sets the `[global]` number `key` in the config `text`; `None` removes it.
pub fn set_global_number_text(
    text: &str,
    key: &str,
    number: Option<u64>,
) -> Result<String, EditError> {
    let mut document: DocumentMut = text.parse()?;
    let global = document
        .entry("global")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| EditError::NotAList("[global]".into()))?;
    match number {
        Some(number) => {
            let number = i64::try_from(number).map_err(|_| EditError::TooLarge(number))?;
            global.insert(key, value(number));
        }
        None => {
            global.remove(key);
        }
    }
    Ok(document.to_string())
}

/// Adds a `[[watch]]` table for `path`, written as in the config (see
/// [`crate::config::watch_path_text`]), under the state lock. Fails when the
/// folder is watched already.
pub fn add_root(
    store: &Store,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
    path: &str,
    recursive: bool,
) -> Result<(), EditError> {
    let _lock = store.lock_state()?;
    let edited = add_root_text(&store.read_config()?, path, recursive)?;
    Config::parse(&edited, home, &var)?;
    store.write_config(&edited)?;
    Ok(())
}

/// Removes the `[[watch]]` table whose path expands to `root`, under the
/// state lock.
pub fn remove_root(
    store: &Store,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
    root: &Path,
) -> Result<(), EditError> {
    let _lock = store.lock_state()?;
    let edited = remove_root_text(&store.read_config()?, root, home, &var)?;
    Config::parse(&edited, home, &var)?;
    store.write_config(&edited)?;
    Ok(())
}

/// Sets whether the root is recursive, under the state lock. Its baseline
/// should be taken again afterwards: it holds different entries in each mode.
pub fn set_recursive(
    store: &Store,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
    root: &Path,
    recursive: bool,
) -> Result<(), EditError> {
    let _lock = store.lock_state()?;
    let edited = set_recursive_text(&store.read_config()?, root, recursive, home, &var)?;
    Config::parse(&edited, home, &var)?;
    store.write_config(&edited)?;
    Ok(())
}

/// Sets `recursive` in the `[[watch]]` table whose path expands to `root`,
/// leaving the key out when false, its default.
pub fn set_recursive_text(
    text: &str,
    root: &Path,
    recursive: bool,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<String, EditError> {
    let mut document: DocumentMut = text.parse()?;
    let watch = document
        .get_mut("watch")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|watches| {
            watches
                .iter_mut()
                .find(|watch| watch_matches(watch, root, home, &var))
        })
        .ok_or_else(|| EditError::NoSuchRoot(root.to_owned()))?;
    if recursive {
        watch.insert("recursive", value(true));
    } else {
        watch.remove("recursive");
    }
    Ok(document.to_string())
}

/// Adds a `[[watch]]` table for `path` to the config `text`.
pub fn add_root_text(text: &str, path: &str, recursive: bool) -> Result<String, EditError> {
    let mut document: DocumentMut = text.parse()?;
    // Comments after the last table belong to the document's end; keep them
    // above the new table, where they were, instead of below it.
    let trailing = document.trailing().as_str().unwrap_or_default().to_owned();
    document.set_trailing("");
    let watches = document
        .entry("watch")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or(EditError::NotWatchTables)?;
    let mut table = Table::new();
    if !trailing.trim().is_empty() {
        let blank = if trailing.ends_with("\n\n") { "" } else { "\n" };
        table.decor_mut().set_prefix(format!("{trailing}{blank}"));
    }
    table.insert("path", value(path));
    if recursive {
        table.insert("recursive", value(true));
    }
    watches.push(table);
    Ok(document.to_string())
}

/// Removes the `[[watch]]` table whose path expands to `root` from the
/// config `text`.
pub fn remove_root_text(
    text: &str,
    root: &Path,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<String, EditError> {
    let mut document: DocumentMut = text.parse()?;
    let watches = document
        .get_mut("watch")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| EditError::NoSuchRoot(root.to_owned()))?;
    let index = watches
        .iter()
        .position(|watch| watch_matches(watch, root, home, &var))
        .ok_or_else(|| EditError::NoSuchRoot(root.to_owned()))?;
    watches.remove(index);
    Ok(document.to_string())
}

/// Whether the `[[watch]]` table's path expands to `root`.
fn watch_matches(
    watch: &Table,
    root: &Path,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> bool {
    watch
        .get("path")
        .and_then(Item::as_str)
        .and_then(|path| expand(path, home, var).ok())
        .is_some_and(|path| path == root)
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
    let list = allow_list(&mut document, scope, home, &var)?;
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

/// Removes `rules` from `scope` in the config, under the state lock.
/// Returns, for each rule, whether it was removed (`false`: it was not
/// there).
pub fn remove_rules(
    store: &Store,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
    scope: &Scope,
    rules: &[String],
) -> Result<Vec<bool>, EditError> {
    let _lock = store.lock_state()?;
    let text = store.read_config()?;
    let (edited, removed) = remove_rules_text(&text, scope, rules, home, &var)?;
    Config::parse(&edited, home, &var)?;
    if removed.iter().any(|removed| *removed) {
        store.write_config(&edited)?;
    }
    Ok(removed)
}

/// Removes `rules` from `scope` in the config `text`. Returns the new text
/// and, for each rule, whether it was removed.
pub fn remove_rules_text(
    text: &str,
    scope: &Scope,
    rules: &[String],
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<(String, Vec<bool>), EditError> {
    let mut document: DocumentMut = text.parse()?;
    let list = allow_list(&mut document, scope, home, &var)?;
    let removed = rules
        .iter()
        .map(|rule| {
            let before = list.len();
            list.retain(|item| item.as_str() != Some(rule));
            list.len() != before
        })
        .collect();
    Ok((document.to_string(), removed))
}

/// The `allow` list of `scope`, created when missing.
fn allow_list<'a>(
    document: &'a mut DocumentMut,
    scope: &Scope,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<&'a mut Array, EditError> {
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
                .find(|watch| watch_matches(watch, root, home, &var))
                .ok_or_else(|| EditError::NoSuchRoot(root.clone()))?;
            (table, format!("the [[watch]] of {}", root.display()))
        }
    };
    table
        .entry("allow")
        .or_insert_with(|| value(Array::new()))
        .as_array_mut()
        .ok_or(EditError::NotAList(name))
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
    fn adds_watch_table_keeping_comments() {
        let text = add_root_text(CONFIG, "~/Documents", true).unwrap();
        assert!(text.contains("# My config."));
        assert!(
            text.ends_with("[[watch]]\npath = \"~/Documents\"\nrecursive = true\n"),
            "{text}"
        );
        let config = parse(&text);
        assert_eq!(config.roots[2].path, home().join("Documents"));
        assert!(config.roots[2].recursive);
    }

    #[test]
    fn adds_first_watch_table() {
        let text = add_root_text("", "~", false).unwrap();
        assert_eq!(parse(&text).roots[0].path, home());
    }

    #[test]
    fn keeps_comment_only_header_on_top() {
        let text = add_root_text("# Header.\n", "~", false).unwrap();
        assert_eq!(text, "# Header.\n\n[[watch]]\npath = \"~\"\n");
    }

    #[test]
    fn removes_matching_watch_table() {
        let text = remove_root_text(CONFIG, &home().join(".config"), &home(), |_| None).unwrap();
        let config = parse(&text);
        assert_eq!(config.roots.len(), 1);
        assert_eq!(config.roots[0].path, home());
        assert!(text.contains("# Allowed everywhere."));
    }

    #[test]
    fn sets_and_clears_recursive() {
        let root = home().join(".config");
        let on = set_recursive_text(CONFIG, &root, true, &home(), |_| None).unwrap();
        assert!(parse(&on).roots[1].recursive);
        assert!(!parse(&on).roots[0].recursive);
        let off = set_recursive_text(&on, &root, false, &home(), |_| None).unwrap();
        assert!(!off.contains("recursive"), "{off}");
        assert!(off.contains("# Allowed everywhere."));
    }

    #[test]
    fn removing_unwatched_root_fails() {
        assert!(matches!(
            remove_root_text(CONFIG, &home().join("Documents"), &home(), |_| None),
            Err(EditError::NoSuchRoot(_))
        ));
    }

    #[test]
    fn removes_rules_keeping_comments() {
        let rules = [".DS_Store".to_owned(), "missing".to_owned()];
        let (text, removed) =
            remove_rules_text(CONFIG, &Scope::Global, &rules, &home(), |_| None).unwrap();
        assert_eq!(removed, [true, false]);
        assert!(parse(&text).allow.is_empty());
        assert!(text.contains("# Allowed everywhere."));
        let scope = Scope::Root(home().join(".config"));
        let (text, _) =
            remove_rules_text(CONFIG, &scope, &["nvim".to_owned()], &home(), |_| None).unwrap();
        assert!(parse(&text).roots[1].allow.is_empty());
    }

    #[test]
    fn sets_and_clears_global_number() {
        let text = set_global_number_text(CONFIG, "settle_ms", Some(500)).unwrap();
        assert_eq!(parse(&text).settle, std::time::Duration::from_millis(500));
        assert!(text.contains("# Allowed everywhere."));
        let text = set_global_number_text(&text, "settle_ms", None).unwrap();
        assert!(!text.contains("settle_ms"), "{text}");
    }

    #[test]
    fn rejects_allow_that_is_not_a_list() {
        assert!(matches!(
            add("[global]\nallow = 3\n", &Scope::Global, &["x"]),
            Err(EditError::NotAList(_))
        ));
    }
}
