//! `gander init`: puts the rules that make coding agents use `gander` into an instructions file.

use crate::config::Input;
use crate::error::Error;
use crate::{Status, render};
use std::ffi::OsString;
use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;

const START: &[u8] = b"<!-- gander:start -->";
const END: &[u8] = b"<!-- gander:end -->";

/// Where `gander init` puts the rules block.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InitTarget {
    /// Stdout; no file is read or written.
    Print,
    /// An instructions file, created if missing. Its path is echoed as given.
    File(PathBuf),
}

/// Puts the rules block into `target` and reports the result on stdout.
///
/// A file target gets one `PATH: ACTION` line. A closed stdout ends the run in
/// [`Status::DownstreamClosed`].
///
/// # Errors
///
/// Returns [`Error::Read`] when the file exists but cannot be read,
/// [`Error::MalformedBlock`] when its markers are malformed, [`Error::WriteInstructions`]
/// when it cannot be written, and [`Error::WriteSummary`] when stdout fails. The file is
/// unchanged in each case.
pub fn init(target: &InitTarget) -> Result<Status, Error> {
    let mut out = io::stdout().lock();
    let written = match target {
        InitTarget::Print => out.write_all(BLOCK.as_bytes()),
        InitTarget::File(path) => {
            let action = action(&update(path)?);
            let path = render::escape(path.as_os_str().as_encoded_bytes());
            writeln!(out, "{path}: {action}")
        }
    };
    match written.and_then(|()| out.flush()) {
        Ok(()) => Ok(Status::Complete),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
            log::debug!("stdout closed, stopping early");
            Ok(Status::DownstreamClosed)
        }
        Err(e) => Err(Error::WriteSummary(e)),
    }
}

/// Puts the block into the file at `path` and returns the edit made.
fn update(path: &Path) -> Result<Edit, Error> {
    let existing = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(Error::Read {
                input: Input::Path(path.to_owned()),
                source,
            });
        }
    };
    let edit = edit(existing.as_deref()).map_err(|Malformed| Error::MalformedBlock {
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
    let real = write().map_err(|source| Error::WriteInstructions {
        path: path.to_owned(),
        source,
    })?;
    log::debug!(
        "{}: {}, wrote {}",
        path.display(),
        action(&edit),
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

fn action(edit: &Edit) -> &'static str {
    match edit {
        Edit::Create(_) => "created",
        Edit::Append(_) => "added",
        Edit::Replace(_) => "updated",
        Edit::Unchanged => "unchanged",
    }
}

/// The rules block, markers included, identical for every target.
pub(crate) const BLOCK: &str = "\
<!-- gander:start -->
## Exploring files with gander

These rules are required, not suggestions. `gander` is installed and prints a short,
size-capped summary of any directory or file.

- Explore with `gander`: `gander <dir>` shows a directory's totals and one line per entry,
  `gander <file>` shows a file's line count, size, and first and last lines.
- Do not use `ls`, `find`, `tree`, `wc`, `du` or `file` to explore. `gander` answers the same
  questions in one short call.
- To count and locate files by pattern, use `gander <dir> --glob 'PATTERN'` instead of `find`
  and `wc`. `--glob` repeats and a leading `!` excludes: `--glob '*.rs' --glob '!tests'`. For
  the largest files anywhere in the tree, use `gander <dir> --top K`.
- Run `gander <file>` before reading a file. Then read only the part you need with
  `grep -n PATTERN <file>` or `sed -n 'START,ENDp' <file>` instead of the whole file.
- Use `gander -n 5 <file>` for more sample lines from each end.
- Never pipe `gander` into `head` or `tail`: its output is already capped. A directory lists
  subdirectories first, then files, each group largest first, so a cut drops the small files.
- When a listing ends in `+N more (--max-output)`, rerun with `--max-output 0`. When a line is
  cut (`+N more`), raise `--width`.
- The `N hidden` footer counts hidden and ignored entries. It is not a cut listing. Name a hidden
  entry to see it: `gander <dir>/.env`.
<!-- gander:end -->
";

/// The new content of an instructions file, and how it relates to the old one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    /// The file did not exist; it will hold only the block.
    Create(Vec<u8>),
    /// The file held no block; the block goes after its content.
    Append(Vec<u8>),
    /// The file held a block with different text, replaced in place.
    Replace(Vec<u8>),
    /// The file already holds the current block.
    Unchanged,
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
