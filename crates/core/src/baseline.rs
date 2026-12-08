//! The baseline: entries that already existed when the root was first
//! scanned, so they are not reported as new.
//!
//! Saved as text, one path per line, relative to the root, with `/` between
//! folders on every OS. `%`, line breaks and bytes that are not UTF-8 are
//! written as `%HH`, so every name round-trips.

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::allow::Case;

#[derive(Debug, Clone)]
pub struct Baseline {
    case: Case,
    /// Encoded paths, as written to the file.
    paths: BTreeSet<String>,
    /// Encoded paths, folded when `case` is insensitive, for lookups.
    keys: HashSet<String>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BaselineError {
    #[error("baseline line {line} is not a valid path: {text:?}")]
    InvalidLine { line: usize, text: String },
    #[error("{} has a name that cannot be saved in the baseline", .0.display())]
    Unencodable(PathBuf),
}

impl Baseline {
    pub fn new(case: Case) -> Self {
        Self {
            case,
            paths: BTreeSet::new(),
            keys: HashSet::new(),
        }
    }

    /// Reads a baseline saved with [`Baseline::to_text`]. Empty lines are
    /// ignored.
    pub fn parse(text: &str, case: Case) -> Result<Self, BaselineError> {
        let mut baseline = Self::new(case);
        for (index, line) in text.lines().enumerate() {
            if line.is_empty() {
                continue;
            }
            if decode(line).is_none() {
                return Err(BaselineError::InvalidLine {
                    line: index + 1,
                    text: line.to_owned(),
                });
            }
            baseline.insert_encoded(line.to_owned());
        }
        Ok(baseline)
    }

    /// The baseline as text, sorted, one path per line.
    pub fn to_text(&self) -> String {
        self.paths.iter().map(|path| format!("{path}\n")).collect()
    }

    /// Adds `path`, relative to the root.
    pub fn insert(&mut self, path: &Path) -> Result<(), BaselineError> {
        let encoded = encode(path).ok_or_else(|| BaselineError::Unencodable(path.to_owned()))?;
        self.insert_encoded(encoded);
        Ok(())
    }

    /// Whether `path`, relative to the root, is in the baseline.
    pub fn contains(&self, path: &Path) -> bool {
        encode(path).is_some_and(|encoded| self.keys.contains(&self.key(&encoded)))
    }

    /// The entries, sorted, relative to the root.
    pub fn paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.paths.iter().filter_map(|encoded| decode(encoded))
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    fn insert_encoded(&mut self, encoded: String) {
        if self.keys.insert(self.key(&encoded)) {
            self.paths.insert(encoded);
        }
    }

    fn key(&self, encoded: &str) -> String {
        fold(encoded, self.case)
    }
}

/// `encoded` as a lookup key: lowercased when `case` is insensitive.
pub(crate) fn fold(encoded: &str, case: Case) -> String {
    match case {
        Case::Sensitive => encoded.to_owned(),
        Case::Insensitive => encoded.to_lowercase(),
    }
}

/// `path` as a baseline line, or `None` when a name cannot be represented
/// (only on Windows, for names that are not valid UTF-16).
pub(crate) fn encode(path: &Path) -> Option<String> {
    let mut out = String::new();
    for (index, part) in path.iter().enumerate() {
        if index > 0 {
            out.push('/');
        }
        encode_name(part, &mut out)?;
    }
    Some(out)
}

#[cfg(unix)]
fn encode_name(name: &std::ffi::OsStr, out: &mut String) -> Option<()> {
    use std::os::unix::ffi::OsStrExt;

    for chunk in name.as_bytes().utf8_chunks() {
        encode_str(chunk.valid(), out);
        for byte in chunk.invalid() {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(())
}

#[cfg(not(unix))]
fn encode_name(name: &std::ffi::OsStr, out: &mut String) -> Option<()> {
    encode_str(name.to_str()?, out);
    Some(())
}

fn encode_str(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '%' | '\n' | '\r' => out.push_str(&format!("%{:02X}", c as u32)),
            c => out.push(c),
        }
    }
}

/// The path a baseline line stands for, or `None` when the line is invalid.
pub(crate) fn decode(line: &str) -> Option<PathBuf> {
    line.split('/').map(decode_name).collect()
}

fn decode_name(name: &str) -> Option<OsString> {
    if name.is_empty() {
        return None;
    }
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let hex = std::str::from_utf8(after.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &after[2..];
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    bytes_to_name(bytes)
}

#[cfg(unix)]
fn bytes_to_name(bytes: Vec<u8>) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;

    Some(OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn bytes_to_name(bytes: Vec<u8>) -> Option<OsString> {
    String::from_utf8(bytes).ok().map(OsString::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(slashed: &str) -> PathBuf {
        slashed.split('/').collect()
    }

    #[test]
    fn contains_inserted_paths_only() {
        let mut baseline = Baseline::new(Case::Sensitive);
        baseline.insert(&path(".config/nvim")).unwrap();
        assert!(baseline.contains(&path(".config/nvim")));
        assert!(!baseline.contains(&path(".config")));
        assert!(!baseline.contains(&path(".config/nvim/init.lua")));
    }

    #[test]
    fn case_follows_setting() {
        let mut sensitive = Baseline::new(Case::Sensitive);
        let mut insensitive = Baseline::new(Case::Insensitive);
        sensitive.insert(&path("Documents")).unwrap();
        insensitive.insert(&path("Documents")).unwrap();
        assert!(!sensitive.contains(&path("documents")));
        assert!(insensitive.contains(&path("documents")));
    }

    #[test]
    fn insensitive_keeps_first_spelling() {
        let mut baseline = Baseline::new(Case::Insensitive);
        baseline.insert(&path("Documents")).unwrap();
        baseline.insert(&path("documents")).unwrap();
        assert_eq!(baseline.to_text(), "Documents\n");
    }

    #[test]
    fn lists_paths_sorted() {
        let mut baseline = Baseline::new(Case::Sensitive);
        for entry in ["b", "a/c", "100%"] {
            baseline.insert(&path(entry)).unwrap();
        }
        assert_eq!(
            baseline.paths().collect::<Vec<_>>(),
            [path("100%"), path("a/c"), path("b")]
        );
    }

    #[test]
    fn text_is_sorted_with_slashes() {
        let mut baseline = Baseline::new(Case::Sensitive);
        for entry in ["b", "a/c", "a"] {
            baseline.insert(&path(entry)).unwrap();
        }
        assert_eq!(baseline.to_text(), "a\na/c\nb\n");
        assert_eq!(baseline.len(), 3);
    }

    #[test]
    fn round_trips_special_names() {
        let mut baseline = Baseline::new(Case::Sensitive);
        for entry in [
            "100%",
            "line\nbreak",
            "carriage\rreturn",
            "über",
            "# not a comment",
        ] {
            baseline.insert(Path::new(entry)).unwrap();
        }
        let text = baseline.to_text();
        assert_eq!(text.lines().count(), 5, "{text:?}");
        assert!(text.contains("100%25\n"));
        assert!(text.contains("line%0Abreak\n"));
        let parsed = Baseline::parse(&text, Case::Sensitive).unwrap();
        for entry in [
            "100%",
            "line\nbreak",
            "carriage\rreturn",
            "über",
            "# not a comment",
        ] {
            assert!(parsed.contains(Path::new(entry)), "{entry:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn round_trips_non_utf8_names() {
        use std::os::unix::ffi::OsStringExt;

        let name = PathBuf::from(OsString::from_vec(vec![b'a', 0xff, b'b']));
        let mut baseline = Baseline::new(Case::Sensitive);
        baseline.insert(&name).unwrap();
        assert_eq!(baseline.to_text(), "a%FFb\n");
        let parsed = Baseline::parse(&baseline.to_text(), Case::Sensitive).unwrap();
        assert!(parsed.contains(&name));
    }

    #[test]
    fn parse_skips_empty_lines() {
        let baseline = Baseline::parse("a\n\nb\n", Case::Sensitive).unwrap();
        assert_eq!(baseline.len(), 2);
    }

    #[test]
    fn parse_rejects_invalid_lines() {
        for line in ["%", "%G0", "a%2", "/a", "a//b", "a/"] {
            assert_eq!(
                Baseline::parse(&format!("ok\n{line}\n"), Case::Sensitive).unwrap_err(),
                BaselineError::InvalidLine {
                    line: 2,
                    text: line.into()
                },
                "{line:?}"
            );
        }
    }
}
