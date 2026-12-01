//! Walking the entries of a root, without following symlinks.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// An entry below a root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Path relative to the root.
    pub path: PathBuf,
    /// A folder. A symlink is never a folder, even when it points to one.
    pub is_dir: bool,
}

/// What to do after visiting a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Visit the folder's contents too (only in a recursive walk).
    Descend,
    /// Skip the folder's contents.
    Prune,
}

#[derive(Debug, thiserror::Error)]
#[error("cannot read {}: {source}", path.display())]
pub struct ReadError {
    pub path: PathBuf,
    #[source]
    pub source: io::Error,
}

/// Visits the root's direct children, and with `recursive`, the contents of
/// every folder for which `visit` returns [`Step::Descend`], right after the
/// folder itself. Children are visited in name order. Entries whose absolute
/// path is in `skip`, such as other roots nested in this one, are not visited.
///
/// Fails only when the root itself cannot be read; entries below it that
/// cannot be read are returned instead.
pub fn walk(
    root: &Path,
    recursive: bool,
    skip: &[PathBuf],
    mut visit: impl FnMut(&Entry) -> Step,
) -> Result<Vec<ReadError>, ReadError> {
    let (children, unreadable) = read_folder(root)?;
    let mut walker = Walker {
        root,
        recursive,
        skip,
        visit: &mut visit,
        unreadable,
    };
    walker.visit_children(Path::new(""), children);
    Ok(walker.unreadable)
}

struct Walker<'a, F> {
    root: &'a Path,
    recursive: bool,
    skip: &'a [PathBuf],
    visit: &'a mut F,
    unreadable: Vec<ReadError>,
}

impl<F: FnMut(&Entry) -> Step> Walker<'_, F> {
    fn visit_children(&mut self, folder: &Path, children: Vec<Child>) {
        for child in children {
            let path = folder.join(&child.name);
            let absolute = self.root.join(&path);
            if self.skip.contains(&absolute) {
                continue;
            }
            let entry = Entry {
                path,
                is_dir: child.is_dir,
            };
            let step = (self.visit)(&entry);
            if step == Step::Descend && self.recursive && entry.is_dir {
                match read_folder(&absolute) {
                    Ok((children, unreadable)) => {
                        self.unreadable.extend(unreadable);
                        self.visit_children(&entry.path, children);
                    }
                    Err(error) => self.unreadable.push(error),
                }
            }
        }
    }
}

struct Child {
    name: OsString,
    is_dir: bool,
}

/// The folder's children sorted by name, and the children that could not be
/// read. Fails when the folder itself cannot be read.
fn read_folder(path: &Path) -> Result<(Vec<Child>, Vec<ReadError>), ReadError> {
    let mut children = Vec::new();
    let mut unreadable = Vec::new();
    let items = fs::read_dir(path).map_err(|source| ReadError {
        path: path.to_owned(),
        source,
    })?;
    for item in items {
        let child = item.and_then(|item| {
            Ok(Child {
                is_dir: item.file_type()?.is_dir(),
                name: item.file_name(),
            })
        });
        match child {
            Ok(child) => children.push(child),
            Err(source) => unreadable.push(ReadError {
                path: path.to_owned(),
                source,
            }),
        }
    }
    children.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((children, unreadable))
}
