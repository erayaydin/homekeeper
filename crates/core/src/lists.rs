//! Allow lists: paths another tool manages on this machine, such as a
//! dotfiles manager, saved as `lists/<name>.txt` in the state folder.
//!
//! One absolute path per line; blank lines and lines starting with `#` are
//! ignored. A listed path is allowed, and so is every folder above it, but
//! not what is inside it: a tool lists its files, and the folders that hold
//! them are allowed with them.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::allow::Case;
use crate::baseline::{encode, fold};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ListError {
    #[error("line {line} is not an absolute path: {text:?}")]
    NotAbsolute { line: usize, text: String },
}

/// One allow list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// The file name without `.txt`.
    pub name: String,
    pub paths: Vec<PathBuf>,
}

impl List {
    /// Reads a list's text. A UTF-8 BOM and `\r\n` line ends, as PowerShell
    /// writes them, are fine.
    pub fn parse(name: &str, text: &str) -> Result<Self, ListError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut paths = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let path = PathBuf::from(line);
            if !path.is_absolute() {
                return Err(ListError::NotAbsolute {
                    line: index + 1,
                    text: line.to_owned(),
                });
            }
            paths.push(path);
        }
        Ok(Self {
            name: name.to_owned(),
            paths,
        })
    }

    /// The list as saved: one path per line.
    pub fn to_text(&self) -> String {
        self.paths
            .iter()
            .map(|path| format!("{}\n", path.display()))
            .collect()
    }
}

/// Whether `name` can name a list, and so a file: letters, digits, `.`, `_`
/// and `-`, not starting with `.`.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The listed paths below one root, relative to it, with every folder above
/// them.
#[derive(Debug, Clone)]
pub struct Listed {
    case: Case,
    /// Encoded relative paths, folded when `case` is insensitive.
    keys: HashSet<String>,
}

impl Listed {
    pub fn empty(case: Case) -> Self {
        Self {
            case,
            keys: HashSet::new(),
        }
    }

    /// The paths of `lists` below the root. `root_paths` are the root's
    /// paths a tool may have used: as configured, and with symlinks
    /// resolved. Paths outside the root, and the root itself, are left out.
    pub fn new<'a>(
        root_paths: &[&Path],
        lists: impl IntoIterator<Item = &'a List>,
        case: Case,
    ) -> Self {
        let mut listed = Self::empty(case);
        for path in lists.into_iter().flat_map(|list| &list.paths) {
            let Some(relative) = root_paths
                .iter()
                .find_map(|root| relative_to(path, root, case))
            else {
                continue;
            };
            let mut prefix = PathBuf::new();
            for part in &relative {
                prefix.push(part);
                if let Some(encoded) = encode(&prefix) {
                    listed.keys.insert(fold(&encoded, case));
                }
            }
        }
        listed
    }

    /// Whether `relative`, a path relative to the root, is listed or is a
    /// folder above a listed path.
    pub fn contains(&self, relative: &Path) -> bool {
        encode(relative).is_some_and(|encoded| self.keys.contains(&fold(&encoded, self.case)))
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// `path` relative to `root`, comparing names the way `case` says. `None`
/// when `path` is not below `root` or has `..` in its rest.
fn relative_to(path: &Path, root: &Path, case: Case) -> Option<PathBuf> {
    let mut parts = path.components();
    for root_part in root.components() {
        if !same(parts.next()?, root_part, case) {
            return None;
        }
    }
    let rest = parts.as_path();
    let plain = rest
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (plain && !rest.as_os_str().is_empty()).then(|| rest.to_owned())
}

fn same(a: Component, b: Component, case: Case) -> bool {
    match case {
        Case::Sensitive => a == b,
        Case::Insensitive => {
            a.as_os_str().to_string_lossy().to_lowercase()
                == b.as_os_str().to_string_lossy().to_lowercase()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absolute(slashed: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        slashed
            .split('/')
            .fold(PathBuf::from(root), |path, part| path.join(part))
    }

    fn relative(slashed: &str) -> PathBuf {
        slashed.split('/').collect()
    }

    fn list(paths: &[&str]) -> List {
        List {
            name: "test".into(),
            paths: paths.iter().map(|path| absolute(path)).collect(),
        }
    }

    fn listed(root: &str, paths: &[&str]) -> Listed {
        Listed::new(&[&absolute(root)], [&list(paths)], Case::Sensitive)
    }

    #[test]
    fn parses_paths_skipping_comments_and_blank_lines() {
        let home = absolute("home/me/.zshenv");
        let text = format!("# managed\n\n{}\n  \n", home.display());
        let parsed = List::parse("chezmoi", &text).unwrap();
        assert_eq!(parsed.name, "chezmoi");
        assert_eq!(parsed.paths, [home]);
    }

    #[test]
    fn parses_bom_and_crlf() {
        let home = absolute("home/me/.zshenv");
        let text = format!("\u{feff}{}\r\n# end\r\n", home.display());
        assert_eq!(List::parse("pwsh", &text).unwrap().paths, [home]);
    }

    #[test]
    fn rejects_relative_path() {
        let error = List::parse("bad", "# ok\n.zshenv\n").unwrap_err();
        assert_eq!(
            error,
            ListError::NotAbsolute {
                line: 2,
                text: ".zshenv".into()
            }
        );
    }

    #[test]
    fn text_round_trips() {
        let original = list(&["home/me/.zshenv", "home/me/.local/etc"]);
        let parsed = List::parse("test", &original.to_text()).unwrap();
        assert_eq!(parsed, original);
    }

    #[test]
    fn names_are_plain_file_names() {
        for name in ["chezmoi", "yadm-2", "work.dots", "a_b"] {
            assert!(valid_name(name), "{name}");
        }
        for name in ["", ".hidden", "a/b", r"a\b", "my list", "..", "ü"] {
            assert!(!valid_name(name), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn parses_forward_slashes_on_windows() {
        let parsed = List::parse("chezmoi", "C:/Users/me/.gitconfig\n").unwrap();
        let listed = Listed::new(&[Path::new(r"C:\Users\me")], [&parsed], Case::Insensitive);
        assert!(listed.contains(Path::new(".gitconfig")));
    }

    #[test]
    fn contains_listed_path_and_folders_above_it() {
        let listed = listed("home/me", &["home/me/.local/etc/nvim/init.lua"]);
        assert!(listed.contains(&relative(".local")));
        assert!(listed.contains(&relative(".local/etc/nvim")));
        assert!(listed.contains(&relative(".local/etc/nvim/init.lua")));
    }

    #[test]
    fn leaves_out_what_is_inside_or_beside_a_listed_path() {
        let listed = listed("home/me", &["home/me/.local/etc/nvim"]);
        assert!(!listed.contains(&relative(".local/etc/nvim/lazy-lock.json")));
        assert!(!listed.contains(&relative(".local/etc/zsh")));
    }

    #[test]
    fn leaves_out_paths_outside_the_root_and_the_root_itself() {
        let listed = listed("home/me/.config", &["home/me/.zshenv", "home/me/.config"]);
        assert!(listed.is_empty());
    }

    #[test]
    fn leaves_out_paths_with_parent_parts() {
        let path = absolute("home/me").join("..").join("other");
        let list = List {
            name: "test".into(),
            paths: vec![path],
        };
        let listed = Listed::new(&[&absolute("home/me")], [&list], Case::Sensitive);
        assert!(listed.is_empty());
    }

    #[test]
    fn matches_any_of_the_root_paths() {
        let list = list(&["private/var/home/.zshenv"]);
        let roots = [absolute("var/home"), absolute("private/var/home")];
        let roots: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
        let listed = Listed::new(&roots, [&list], Case::Sensitive);
        assert!(listed.contains(&relative(".zshenv")));
    }

    #[test]
    fn case_follows_setting() {
        let list = list(&["Home/Me/.Gitconfig"]);
        let root = absolute("home/me");
        let sensitive = Listed::new(&[&root], [&list], Case::Sensitive);
        let insensitive = Listed::new(&[&root], [&list], Case::Insensitive);
        assert!(sensitive.is_empty());
        assert!(insensitive.contains(&relative(".gitconfig")));
    }

    #[test]
    fn merges_lists() {
        let a = list(&["home/me/.zshenv"]);
        let b = list(&["home/me/.gitconfig"]);
        let listed = Listed::new(&[&absolute("home/me")], [&a, &b], Case::Sensitive);
        assert!(listed.contains(&relative(".zshenv")));
        assert!(listed.contains(&relative(".gitconfig")));
    }
}
