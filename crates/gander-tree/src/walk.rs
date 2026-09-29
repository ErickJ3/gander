//! Walking a directory argument and reading each file it counts.

use crate::listing::Hidden;
use crate::query::{Fold, Query};
use crate::tree::{self, Tree};
use ignore::WalkBuilder;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// A walked directory plus the first entry inside it that could not be read.
#[derive(Debug)]
pub struct Walked {
    /// Everything read, with failures below the root recorded.
    pub tree: Tree,
    /// The first entry that could not be read, and why.
    pub first_failure: Option<(PathBuf, io::Error)>,
}

/// Walks `root`, skipping ignored and hidden entries and anything that is neither a regular
/// file nor a directory, and reads each file `query` selects once.
///
/// Skipped entries are counted as listed minus yielded: the walker never reports what it
/// ignores, and a skipped directory is never listed, so nothing below it counts. The skipped
/// direct children are the root entries left after removing each one the walker yields.
/// Files the query leaves out are yielded, so they never count as skipped.
///
/// # Errors
///
/// Returns the error from listing `root` itself. Failures below it are recorded in the tree.
pub fn walk(root: &Path, query: &Query) -> io::Result<Walked> {
    // `DirEntry::file_type` does not follow symlinks, so a link to a directory gets no `/`.
    let mut unyielded: HashMap<OsString, bool> = fs::read_dir(root)?
        .flatten()
        .map(|e| (e.file_name(), e.file_type().is_ok_and(|t| t.is_dir())))
        .collect();
    let mut listed = unyielded.len();
    let mut yielded = 0;
    let name = root.display().to_string();
    let mut walked = Walked {
        tree: if query.is_active() {
            Tree::with_fold(name, Fold::new(query.top))
        } else {
            Tree::new(name)
        },
        first_failure: None,
    };
    for entry in WalkBuilder::new(root).build() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                let path = error_path(&error).unwrap_or(root).to_path_buf();
                walked.fail(root, &path, into_io_error(error));
                continue;
            }
        };
        if entry.depth() == 0 {
            continue;
        }
        yielded += 1;
        if entry.depth() == 1 {
            unyielded.remove(entry.file_name());
        }
        let Some(kind) = entry.file_type() else {
            continue;
        };
        let path = relative(root, entry.path());
        if kind.is_dir() {
            walked.tree.record_dir(path);
            // A listing that fails here is reported by the walker as its own error.
            listed += fs::read_dir(entry.path()).map_or(0, |dir| dir.flatten().count());
        } else if kind.is_file() {
            if let Some(selection) = &query.selection
                && !selection.selects(path)
            {
                continue;
            }
            match File::open(entry.path()).and_then(tree::scan) {
                Ok(file) => walked.tree.record(path, &file),
                Err(source) => walked.fail(root, entry.path(), source),
            }
        } else {
            log::trace!(
                "skipping {}: neither a regular file nor a directory",
                entry.path().display()
            );
        }
    }
    walked.tree.hide(
        listed.saturating_sub(yielded) as u64,
        unyielded
            .into_iter()
            .map(|(name, dir)| Hidden { name, dir }),
    );
    Ok(walked)
}

impl Walked {
    fn fail(&mut self, root: &Path, path: &Path, source: io::Error) {
        log::debug!("cannot read {}: {source}", path.display());
        self.tree.fail(relative(root, path));
        self.first_failure
            .get_or_insert_with(|| (path.to_path_buf(), source));
    }
}

/// Returns `path` relative to `root`; a path outside it counts at the root only.
fn relative<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root).unwrap_or(Path::new(""))
}

/// Returns the I/O error inside `error`, or `error` itself as one when it wraps none (a bad
/// glob in an ignore file).
fn into_io_error(error: ignore::Error) -> io::Error {
    if error.io_error().is_none() {
        return io::Error::other(error);
    }
    error
        .into_io_error()
        .unwrap_or_else(|| io::Error::other("ignore error lost its I/O cause"))
}

fn error_path(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::Loop { child, .. } => Some(child),
        ignore::Error::WithLineNumber { err, .. } | ignore::Error::WithDepth { err, .. } => {
            error_path(err)
        }
        ignore::Error::Partial(errors) => errors.iter().find_map(error_path),
        ignore::Error::Io(_)
        | ignore::Error::Glob { .. }
        | ignore::Error::UnrecognizedFileType(_)
        | ignore::Error::InvalidDefinition => None,
    }
}
