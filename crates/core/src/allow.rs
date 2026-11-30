//! Allow rules, written like `.gitignore` lines, relative to a root:
//!
//! - `name` matches an entry with that name at any depth.
//! - A `/` at the start or in the middle anchors the rule to the root:
//!   `/Documents`, `Library/Caches`.
//! - A trailing `/` matches folders only: `.cache/`.
//! - `*`, `?`, `[abc]`, `{a,b}` and `**` are wildcards.
//! - An allowed folder allows everything inside it.
//! - `!rule` takes back what an earlier rule allowed.

use std::path::Path;

use ignore::gitignore::{Gitignore, GitignoreBuilder};

/// Whether rules match names regardless of letter case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Sensitive,
    Insensitive,
}

impl Case {
    /// The default file system's behavior: insensitive on macOS and Windows,
    /// sensitive elsewhere.
    pub fn platform() -> Self {
        if cfg!(any(target_os = "macos", windows)) {
            Self::Insensitive
        } else {
            Self::Sensitive
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AllowError {
    #[error("invalid allow rule {rule:?}: {source}")]
    Rule {
        rule: String,
        #[source]
        source: ignore::Error,
    },
    #[error("cannot build the allow rules: {0}")]
    Build(#[from] ignore::Error),
}

/// The rules for one root. Later rules win over earlier ones, so global rules
/// go first and the root's own rules after them.
#[derive(Debug, Clone)]
pub struct Allowlist {
    matcher: Gitignore,
}

impl Allowlist {
    pub fn new<'a>(
        rules: impl IntoIterator<Item = &'a str>,
        case: Case,
    ) -> Result<Self, AllowError> {
        let mut builder = GitignoreBuilder::new("");
        builder.case_insensitive(case == Case::Insensitive)?;
        for rule in rules {
            builder
                .add_line(None, rule)
                .map_err(|source| AllowError::Rule {
                    rule: rule.to_owned(),
                    source,
                })?;
        }
        let matcher = builder.build()?;
        Ok(Self { matcher })
    }

    /// Whether the entry at `relative`, a path relative to the root, is
    /// allowed, by a rule for it or for a folder it is in.
    pub fn allows(&self, relative: &Path, is_dir: bool) -> bool {
        self.matcher
            .matched_path_or_any_parents(relative, is_dir)
            .is_ignore()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const FILE: bool = false;
    const DIR: bool = true;

    fn allowlist(rules: &[&str]) -> Allowlist {
        Allowlist::new(rules.iter().copied(), Case::Sensitive).unwrap()
    }

    /// `a/b/c` as a native relative path.
    fn path(slashed: &str) -> PathBuf {
        slashed.split('/').collect()
    }

    #[test]
    fn empty_allows_nothing() {
        assert!(!allowlist(&[]).allows(&path(".bashrc"), FILE));
    }

    #[test]
    fn name_matches_at_any_depth() {
        let allow = allowlist(&[".DS_Store"]);
        assert!(allow.allows(&path(".DS_Store"), FILE));
        assert!(allow.allows(&path("Documents/Work/.DS_Store"), FILE));
        assert!(!allow.allows(&path("DS_Store"), FILE));
    }

    #[test]
    fn leading_slash_anchors_to_root() {
        let allow = allowlist(&["/Documents"]);
        assert!(allow.allows(&path("Documents"), DIR));
        assert!(!allow.allows(&path("Backup/Documents"), DIR));
    }

    #[test]
    fn middle_slash_anchors_to_root() {
        let allow = allowlist(&["Library/Caches"]);
        assert!(allow.allows(&path("Library/Caches"), DIR));
        assert!(!allow.allows(&path("Old/Library/Caches"), DIR));
    }

    #[test]
    fn trailing_slash_matches_folders_only() {
        let allow = allowlist(&[".cache/"]);
        assert!(allow.allows(&path(".cache"), DIR));
        assert!(!allow.allows(&path(".cache"), FILE));
    }

    #[test]
    fn allowed_folder_allows_its_contents() {
        let allow = allowlist(&[".cache"]);
        assert!(allow.allows(&path(".cache/fontconfig/x.cache"), FILE));
        assert!(allow.allows(&path(".cache/new-folder"), DIR));
    }

    #[test]
    fn wildcards() {
        let allow = allowlist(&[".zcompdump*", "*.sw?", "/Downloads/**/*.part"]);
        assert!(allow.allows(&path(".zcompdump-host-5.9"), FILE));
        assert!(allow.allows(&path(".notes.md.swp"), FILE));
        assert!(allow.allows(&path("Downloads/a/b/file.part"), FILE));
        assert!(!allow.allows(&path("Downloads/file.zip"), FILE));
    }

    #[test]
    fn alternatives() {
        let allow = allowlist(&[".{bash,zsh}_history"]);
        assert!(allow.allows(&path(".bash_history"), FILE));
        assert!(allow.allows(&path(".zsh_history"), FILE));
        assert!(!allow.allows(&path(".fish_history"), FILE));
    }

    #[test]
    fn negation_takes_back_earlier_rule() {
        let allow = allowlist(&[".config/**", "!.config/autostart"]);
        assert!(allow.allows(&path(".config/nvim"), DIR));
        assert!(!allow.allows(&path(".config/autostart"), DIR));
    }

    #[test]
    fn case_follows_setting() {
        let rules = [".DS_Store"];
        let sensitive = Allowlist::new(rules, Case::Sensitive).unwrap();
        let insensitive = Allowlist::new(rules, Case::Insensitive).unwrap();
        assert!(!sensitive.allows(&path(".ds_store"), FILE));
        assert!(insensitive.allows(&path(".ds_store"), FILE));
    }

    #[test]
    fn comments_and_blank_rules_match_nothing() {
        let allow = allowlist(&["# .bashrc", ""]);
        assert!(!allow.allows(&path(".bashrc"), FILE));
        assert!(!allow.allows(&path("# .bashrc"), FILE));
    }

    #[test]
    fn rejects_invalid_rule() {
        let error = Allowlist::new(["{a,b"], Case::Sensitive).unwrap_err();
        assert!(matches!(error, AllowError::Rule { rule, .. } if rule == "{a,b"));
    }
}
