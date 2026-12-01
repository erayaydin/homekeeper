//! Expanding watch paths: `~` and environment variables.
//!
//! - `~` or `~/…` at the start is the home folder (`~\…` too on Windows).
//! - `$NAME` and `${NAME}` are environment variables; unset or empty is an
//!   error, so a missing variable never turns `$X/foo` into `/foo`.
//! - `${NAME:-fallback}` uses `fallback` when the variable is unset or empty.
//!   The fallback is expanded too, e.g. `${XDG_STATE_HOME:-~/.local/state}`.
//!   It cannot contain `}`.
//! - `$$` is a literal `$`.
//!
//! The syntax is the same on every OS, so one config works everywhere.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ExpandError {
    #[error(
        "path {path:?} uses ${name}, which is not set (use ${{{name}:-fallback}} for a default)"
    )]
    UnsetVariable { path: String, name: String },
    #[error("path {path:?} uses ${name}, whose value is not valid Unicode")]
    NotUnicode { path: String, name: String },
    #[error(
        "path {path:?} has an invalid variable; write $NAME, ${{NAME}} or ${{NAME:-fallback}}, or $$ for a literal $"
    )]
    InvalidVariable { path: String },
    #[error("path {0:?} must be absolute or start with ~")]
    Relative(String),
}

/// Expands `path` against `home` and the variables `var` returns, and
/// normalizes the result, e.g. drops a trailing separator, so the same folder
/// always compares equal.
pub fn expand(
    path: &str,
    home: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, ExpandError> {
    let text = substitute(path, path, &var)?;
    let rest = if text == "~" {
        Some("")
    } else {
        text.strip_prefix("~/")
            .or_else(|| text.strip_prefix("~\\").filter(|_| cfg!(windows)))
    };
    let expanded = match rest {
        Some(rest) => home.join(rest),
        None => PathBuf::from(&text),
    };
    if !expanded.is_absolute() {
        return Err(ExpandError::Relative(path.to_owned()));
    }
    Ok(expanded.components().collect())
}

/// A piece of a path as written.
enum Token<'a> {
    Text(&'a str),
    /// `$$`.
    Dollar,
    /// `$NAME`, `${NAME}` or `${NAME:-fallback}`.
    Variable {
        name: &'a str,
        fallback: Option<&'a str>,
    },
}

/// Splits `text` into tokens, or `None` when a variable is invalid.
fn tokens(text: &str) -> Option<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(dollar) = rest.find('$') {
        if dollar > 0 {
            tokens.push(Token::Text(&rest[..dollar]));
        }
        rest = &rest[dollar + 1..];
        if let Some(after) = rest.strip_prefix('$') {
            tokens.push(Token::Dollar);
            rest = after;
            continue;
        }
        let (name, fallback, after) = if let Some(braced) = rest.strip_prefix('{') {
            let end = braced.find('}')?;
            let (name, fallback) = match braced[..end].split_once(":-") {
                Some((name, fallback)) => (name, Some(fallback)),
                None => (&braced[..end], None),
            };
            (name, fallback, &braced[end + 1..])
        } else {
            let end = rest.find(|c: char| !is_name_char(c)).unwrap_or(rest.len());
            (&rest[..end], None, &rest[end..])
        };
        if !is_name(name) {
            return None;
        }
        tokens.push(Token::Variable { name, fallback });
        rest = after;
    }
    if !rest.is_empty() {
        tokens.push(Token::Text(rest));
    }
    Some(tokens)
}

/// The names of the variables `path` uses, fallbacks included, in order and
/// without repeats. Empty when `path` is invalid.
pub fn variables(path: &str) -> Vec<String> {
    let mut names = Vec::new();
    collect_variables(path, &mut names);
    names
}

fn collect_variables(text: &str, names: &mut Vec<String>) {
    for token in tokens(text).unwrap_or_default() {
        if let Token::Variable { name, fallback } = token {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
            if let Some(fallback) = fallback {
                collect_variables(fallback, names);
            }
        }
    }
}

/// Replaces the variables in `text`. `path` is the whole original path, for
/// error messages.
fn substitute(
    text: &str,
    path: &str,
    var: &impl Fn(&str) -> Option<OsString>,
) -> Result<String, ExpandError> {
    let tokens = tokens(text).ok_or_else(|| ExpandError::InvalidVariable {
        path: path.to_owned(),
    })?;
    let mut out = String::with_capacity(text.len());
    for token in tokens {
        match token {
            Token::Text(text) => out.push_str(text),
            Token::Dollar => out.push('$'),
            Token::Variable { name, fallback } => match lookup(name, path, var)? {
                Some(value) => out.push_str(&value),
                None => match fallback {
                    Some(fallback) => out.push_str(&substitute(fallback, path, var)?),
                    None => {
                        return Err(ExpandError::UnsetVariable {
                            path: path.to_owned(),
                            name: name.to_owned(),
                        });
                    }
                },
            },
        }
    }
    Ok(out)
}

/// The variable's value; an empty value counts as unset.
fn lookup(
    name: &str,
    path: &str,
    var: &impl Fn(&str) -> Option<OsString>,
) -> Result<Option<String>, ExpandError> {
    match var(name) {
        Some(value) if !value.is_empty() => {
            value
                .into_string()
                .map(Some)
                .map_err(|_| ExpandError::NotUnicode {
                    path: path.to_owned(),
                    name: name.to_owned(),
                })
        }
        _ => Ok(None),
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| !c.is_ascii_digit()) && name.chars().all(is_name_char)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn root() -> &'static str {
        if cfg!(windows) { r"C:\" } else { "/" }
    }

    fn home() -> PathBuf {
        Path::new(root()).join("home").join("test")
    }

    fn expand_with(path: &str, vars: &[(&str, &str)]) -> Result<PathBuf, ExpandError> {
        let vars: HashMap<String, OsString> = vars
            .iter()
            .map(|(name, value)| (name.to_string(), OsString::from(value)))
            .collect();
        expand(path, &home(), |name| vars.get(name).cloned())
    }

    fn state() -> String {
        Path::new(root()).join("state").to_str().unwrap().to_owned()
    }

    #[test]
    fn tilde_is_home() {
        assert_eq!(expand_with("~", &[]).unwrap(), home());
        assert_eq!(
            expand_with("~/.config", &[]).unwrap(),
            home().join(".config")
        );
    }

    #[test]
    fn keeps_absolute_path() {
        let absolute = home().join("Projects");
        assert_eq!(
            expand_with(absolute.to_str().unwrap(), &[]).unwrap(),
            absolute
        );
    }

    #[test]
    fn drops_trailing_separator() {
        assert_eq!(
            expand_with("~/.config/", &[]).unwrap(),
            home().join(".config")
        );
    }

    #[test]
    fn rejects_relative_path() {
        assert_eq!(
            expand_with("Documents", &[]),
            Err(ExpandError::Relative("Documents".into()))
        );
    }

    #[test]
    fn rejects_other_users_home() {
        assert_eq!(
            expand_with("~root", &[]),
            Err(ExpandError::Relative("~root".into()))
        );
    }

    #[test]
    fn replaces_plain_and_braced_variables() {
        let state = state();
        let vars = [("STATE", state.as_str())];
        let expected = Path::new(&state).join("app");
        assert_eq!(expand_with("$STATE/app", &vars).unwrap(), expected);
        assert_eq!(expand_with("${STATE}/app", &vars).unwrap(), expected);
    }

    #[test]
    fn plain_variable_name_ends_at_first_other_character() {
        let state = state();
        let vars = [("STATE", state.as_str())];
        assert_eq!(
            expand_with("$STATE.d", &vars).unwrap(),
            PathBuf::from(format!("{state}.d"))
        );
    }

    #[test]
    fn variable_may_hold_tilde() {
        assert_eq!(
            expand_with("$DIR/app", &[("DIR", "~/.local")]).unwrap(),
            home().join(".local").join("app")
        );
    }

    #[test]
    fn rejects_unset_variable() {
        assert_eq!(
            expand_with("$XDG_STATE_HOME/app", &[]),
            Err(ExpandError::UnsetVariable {
                path: "$XDG_STATE_HOME/app".into(),
                name: "XDG_STATE_HOME".into(),
            })
        );
    }

    #[test]
    fn empty_variable_counts_as_unset() {
        assert!(matches!(
            expand_with("$XDG_STATE_HOME/app", &[("XDG_STATE_HOME", "")]),
            Err(ExpandError::UnsetVariable { .. })
        ));
    }

    #[test]
    fn fallback_is_used_when_unset_or_empty() {
        let path = "${XDG_STATE_HOME:-~/.local/state}/app";
        let expected = home().join(".local").join("state").join("app");
        assert_eq!(expand_with(path, &[]).unwrap(), expected);
        assert_eq!(
            expand_with(path, &[("XDG_STATE_HOME", "")]).unwrap(),
            expected
        );
    }

    #[test]
    fn fallback_is_ignored_when_set() {
        assert_eq!(
            expand_with("${S:-~/fallback}/app", &[("S", state().as_str())]).unwrap(),
            Path::new(&state()).join("app")
        );
    }

    #[test]
    fn fallback_may_use_variables() {
        assert_eq!(
            expand_with("${A:-$B/x}", &[("B", state().as_str())]).unwrap(),
            Path::new(&state()).join("x")
        );
    }

    #[test]
    fn double_dollar_is_literal() {
        assert_eq!(expand_with("~/$$cash", &[]).unwrap(), home().join("$cash"));
    }

    #[test]
    fn rejects_invalid_variables() {
        for path in [
            "~/$", "~/$/x", "~/${}", "~/${X", "~/$1", "~/${A-B}", "~/${:-x}",
        ] {
            assert_eq!(
                expand_with(path, &[]),
                Err(ExpandError::InvalidVariable { path: path.into() }),
                "{path}"
            );
        }
    }

    #[test]
    fn lists_variables_with_fallbacks() {
        assert_eq!(variables("${A:-$B/x}/$A/$$C/${D}"), ["A", "B", "D"]);
        assert!(variables("~/.config").is_empty());
        assert!(variables("~/${broken").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_unicode_value() {
        use std::os::unix::ffi::OsStringExt;

        let error = expand("$BAD/x", &home(), |_| Some(OsString::from_vec(vec![0xff])));
        assert_eq!(
            error,
            Err(ExpandError::NotUnicode {
                path: "$BAD/x".into(),
                name: "BAD".into(),
            })
        );
    }
}
