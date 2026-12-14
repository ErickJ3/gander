//! `gander init`: puts the rules that make coding agents use `gander` into an instructions file.
//!
//! Owns the rules [`BLOCK`], the marker edit, and the atomic write behind [`update`]. It knows
//! nothing of summaries, the command line or stdout; `gander-cli` sits above it and reports
//! the [`Edit`] made.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;

const START: &[u8] = b"<!-- gander:start -->";
const END: &[u8] = b"<!-- gander:end -->";

/// Puts the block into the file at `path`, creating the file if missing, and returns the edit
/// made.
///
/// # Errors
///
/// Returns [`InitError::Read`] when the file exists but cannot be read,
/// [`InitError::Malformed`] when its markers are malformed, and [`InitError::Write`] when it
/// cannot be written. The file is unchanged in each case.
///
/// # Examples
///
/// ```
/// use gander_init::{Edit, update};
///
/// let path = std::env::temp_dir().join(format!("gander-init-{}.md", std::process::id()));
/// let _ = std::fs::remove_file(&path);
/// assert!(matches!(update(&path)?, Edit::Create(_)));
/// assert_eq!(update(&path)?, Edit::Unchanged);
/// std::fs::remove_file(&path)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn update(path: &Path) -> Result<Edit, InitError> {
    let existing = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(InitError::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    let edit = edit(existing.as_deref()).map_err(|Malformed| InitError::Malformed {
        path: path.to_owned(),
    })?;
    let content = match &edit {
        Edit::Create(content) | Edit::Append(content) | Edit::Replace(content) => content,
        Edit::Unchanged => {
            log::debug!("{}: unchanged, not written", path.display());
            return Ok(edit);
        }
    };
    let write = || -> io::Result<PathBuf> {
        if existing.is_none() {
            write_atomic(path, content, None)?;
            return Ok(path.to_owned());
        }
        // A symlinked target is written through, so the link stays a link.
        let real = fs::canonicalize(path)?;
        let permissions = fs::metadata(&real)?.permissions();
        write_atomic(&real, content, Some(permissions))?;
        Ok(real)
    };
    let real = write().map_err(|source| InitError::Write {
        path: path.to_owned(),
        source,
    })?;
    log::debug!(
        "{}: {}, wrote {}",
        path.display(),
        edit.action(),
        real.display()
    );
    Ok(edit)
}

/// Replaces the file at `path` with `content` through a temporary file and a rename, so the
/// file holds its old or its new content, never a mix.
fn write_atomic(path: &Path, content: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    let Some(name) = path.file_name() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a file path",
        ));
    };
    let mut temporary = OsString::from(".");
    temporary.push(name);
    temporary.push(format!(".gander-{}.tmp", process::id()));
    let temporary = path.with_file_name(temporary);
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = fill(file, content, permissions).and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        _ = fs::remove_file(&temporary);
    }
    written
}

fn fill(mut file: File, content: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    file.write_all(content)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    file.sync_all()
}

/// The rules block, markers included, identical for every target.
pub const BLOCK: &str = "\
<!-- gander:start -->
## Exploring files with gander

These rules are required, not suggestions. `gander` is installed and prints a short,
size-capped summary of any directory or file.

- Explore with `gander`: `gander <dir>` shows a directory's totals and one line per entry,
  `gander <file>` shows a file's line count, size, and first and last lines. For Rust,
  Python, Go and JS/TS files it adds an outline: each definition with its `START-END` lines.
- Do not use `ls`, `find`, `tree`, `wc`, `du` or `file` to explore. `gander` answers the same
  questions in one short call.
- To count, use `gander -s`: it prints one totals line per argument and no entry lines.
  Count several directories in one call with `gander -s <dir1> <dir2>`, and the lines of
  several files with `gander -s <file1> <file2>`. Do not list a whole directory just to count
  it.
- To count and locate files by pattern, use `gander <dir> --glob 'PATTERN'` instead of `find`
  and `wc`, with `-s` when you need only the count. `--glob` repeats and a leading `!`
  excludes: `--glob '*.rs' --glob '!tests'`. For the files with the most lines anywhere in
  the tree, use `gander <dir> --top K`.
- For the modules the most other files import, use `gander <dir> --top K --by fan-in` instead
  of grepping import lines: the number after each row's arrow counts the other files that
  import it, each once, tests included and the module's own files left out (`x/` for `x.rs`,
  the directory of a `lib.rs`, `mod.rs`, `__init__.py` or `index` file). Go ranks package
  directories.
- Run `gander <file>` before reading a file. Then read only the part you need with
  `sed -n 'START,ENDp' <file>`, taking the range from the outline, or `grep -n PATTERN <file>`,
  instead of the whole file.
- Use `gander -n 5 <file>` for more sample lines from each end.
- Never pipe `gander` into `head` or `tail`: its output is already capped. A directory lists
  subdirectories first, then files, each group largest first, so a cut drops the small files.
- When a listing ends in `+N more (--max-output)`, or an outline's first line ends in
  `(--max-output)`, rerun with `--max-output 0`. When a line is cut (`+N more`), raise
  `--width`.
- The `N hidden` footer counts hidden and ignored entries. It is not a cut listing. Name a hidden
  entry to see it: `gander <dir>/.env`.
<!-- gander:end -->
";

/// The new content of an instructions file, and how it relates to the old one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Edit {
    /// The file did not exist; it will hold only the block.
    Create(Vec<u8>),
    /// The file held no block; the block goes after its content.
    Append(Vec<u8>),
    /// The file held a block with different text, replaced in place.
    Replace(Vec<u8>),
    /// The file already holds the current block.
    Unchanged,
}

impl Edit {
    /// Returns the word reported for this edit after the path.
    #[must_use]
    pub fn action(&self) -> &'static str {
        match self {
            Self::Create(_) => "created",
            Self::Append(_) => "added",
            Self::Replace(_) => "updated",
            Self::Unchanged => "unchanged",
        }
    }
}

/// A failure to put the rules block into an instructions file, which is left unchanged.
#[derive(Debug, thiserror::Error)]
pub enum InitError {
    /// The file exists but could not be read.
    #[error("{}", .path.display())]
    Read {
        /// The instructions file.
        path: PathBuf,
        /// Why reading it failed.
        source: io::Error,
    },
    /// The file holds the gander markers in an arrangement `gander init` does not edit.
    #[error(
        "{}: malformed gander block, expected one <!-- gander:start --> followed by one \
         <!-- gander:end -->",
        .path.display()
    )]
    Malformed {
        /// The instructions file.
        path: PathBuf,
    },
    /// Writing the file failed.
    #[error("{}", .path.display())]
    Write {
        /// The instructions file.
        path: PathBuf,
        /// Why writing it failed.
        source: io::Error,
    },
}

/// The file holds the markers in an arrangement other than none or one start then one end.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Malformed;

/// Returns the edit that puts [`BLOCK`] into a file holding `existing`, `None` when absent.
pub(crate) fn edit(existing: Option<&[u8]>) -> Result<Edit, Malformed> {
    let Some(existing) = existing else {
        return Ok(Edit::Create(BLOCK.into()));
    };
    let starts = positions(existing, START);
    let ends = positions(existing, END);
    match (&starts[..], &ends[..]) {
        ([], []) => {
            let separator: &[u8] = match existing.last() {
                None => b"",
                Some(b'\n') => b"\n",
                Some(_) => b"\n\n",
            };
            Ok(Edit::Append(
                [existing, separator, BLOCK.as_bytes()].concat(),
            ))
        }
        (&[start], &[end]) if start < end => {
            // The line ending after the end marker is the user's, so the block's own is dropped.
            let block = BLOCK.strip_suffix('\n').unwrap_or(BLOCK).as_bytes();
            let (before, _) = existing.split_at(start);
            let (_, after) = existing.split_at(end + END.len());
            let new = [before, block, after].concat();
            Ok(if new == existing {
                Edit::Unchanged
            } else {
                Edit::Replace(new)
            })
        }
        _ => Err(Malformed),
    }
}

/// Returns the offset of every occurrence of `needle` in `haystack`.
///
/// The markers cannot overlap themselves or each other: each holds `<!--` only at its start.
fn positions(haystack: &[u8], needle: &[u8]) -> Vec<usize> {
    haystack
        .windows(needle.len())
        .enumerate()
        .filter_map(|(i, window)| (window == needle).then_some(i))
        .collect()
}

#[cfg(test)]
mod tests;
