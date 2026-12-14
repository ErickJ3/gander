//! Walking a directory argument and reading each file it counts.

use crate::listing::Hidden;
use crate::manifest;
use crate::query::{Fold, Order, Query, ROWS};
use crate::tree::{self, Scanned, Tree};
use gander_code::Language;
use ignore::{DirEntry, WalkBuilder, WalkState};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender};
use std::thread;

/// A walked directory plus the first entry inside it, by path, that could not be read.
#[derive(Debug)]
pub struct Walked {
    /// Everything read, with failures below the root recorded.
    pub tree: Tree,
    /// The entry with the smallest path among those that could not be read, and why.
    pub first_failure: Option<(PathBuf, io::Error)>,
}

/// Walks `root`, skipping ignored and hidden entries and anything that is neither a regular
/// file nor a directory, and reads each file `query` selects once.
///
/// Entries are listed and read on the walker's threads and folded here as they arrive. Every
/// fold is independent of arrival order, and the walker reports a directory and the failure
/// to list it from the same thread, in that order.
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
        tree: if query.order == Order::FanIn {
            Tree::with_hubs(name, query.top.map_or(ROWS, NonZeroUsize::get))
        } else if query.is_active() {
            Tree::with_fold(name, Fold::new(query.top))
        } else {
            Tree::new(name)
        },
        first_failure: None,
    };
    // Bounded, so a slow fold holds at most this many file heads in memory.
    let (tx, rx) = mpsc::sync_channel(1024);
    thread::scope(|scope| {
        scope.spawn(move || produce(root, query, &tx));
        for event in rx {
            let (path, depth, found) = match event {
                Event::Error(error) => {
                    let path = error_path(&error).unwrap_or(root).to_path_buf();
                    walked.fail(root, &path, into_io_error(error));
                    continue;
                }
                Event::Entry { path, depth, found } => (path, depth, found),
            };
            yielded += 1;
            if depth == 1
                && let Some(name) = path.file_name()
            {
                unyielded.remove(name);
            }
            match found {
                Found::Dir { listed: n } => {
                    walked.tree.record_dir(relative(root, &path));
                    listed += n;
                }
                Found::File(Ok(file)) => walked.tree.record(relative(root, &path), &file),
                Found::File(Err(source)) => walked.fail(root, &path, source),
                Found::Skipped => {}
            }
        }
    });
    walked.tree.hide(
        listed.saturating_sub(yielded) as u64,
        unyielded
            .into_iter()
            .map(|(name, dir)| Hidden { name, dir }),
    );
    if !query.is_active() {
        manifest::describe(root, &mut walked.tree);
    }
    walked.tree.rank(root);
    Ok(walked)
}

/// Runs the walker's threads, sending an event for each entry they list or read.
fn produce(root: &Path, query: &Query, tx: &SyncSender<Event>) {
    WalkBuilder::new(root).build_parallel().run(|| {
        let tx = tx.clone();
        Box::new(
            move |entry| match visit(root, query, entry).map(|event| tx.send(event)) {
                Some(Err(_)) => WalkState::Quit,
                Some(Ok(())) | None => WalkState::Continue,
            },
        )
    });
}

/// What a walker thread reports to the fold.
enum Event {
    Entry {
        path: PathBuf,
        depth: usize,
        found: Found,
    },
    Error(ignore::Error),
}

/// What reading one yielded entry found.
enum Found {
    /// A directory holding `listed` entries, ignored and hidden ones included.
    Dir {
        listed: usize,
    },
    File(io::Result<Scanned>),
    /// A file the query leaves out, or neither a regular file nor a directory.
    Skipped,
}

/// Lists or reads one entry the walker yields; the root itself yields nothing.
fn visit(root: &Path, query: &Query, entry: Result<DirEntry, ignore::Error>) -> Option<Event> {
    let entry = match entry {
        Ok(entry) => entry,
        Err(error) => return Some(Event::Error(error)),
    };
    let depth = entry.depth();
    if depth == 0 {
        return None;
    }
    let kind = entry.file_type();
    let found = if kind.is_some_and(|k| k.is_dir()) {
        // A listing that fails here is reported by the walker as its own error.
        let listed = fs::read_dir(entry.path()).map_or(0, |dir| dir.flatten().count());
        Found::Dir { listed }
    } else if kind.is_some_and(|k| k.is_file()) {
        let path = relative(root, entry.path());
        if query.selection.as_ref().is_some_and(|s| !s.selects(path)) {
            Found::Skipped
        } else {
            let language = (query.order == Order::FanIn)
                .then(|| path.extension().and_then(OsStr::to_str))
                .flatten()
                .and_then(Language::from_extension);
            Found::File(File::open(entry.path()).and_then(|f| {
                tree::scan_sized(&f, || f.metadata().ok().map(|m| m.len()), language)
            }))
        }
    } else {
        log::trace!(
            "skipping {}: neither a regular file nor a directory",
            entry.path().display()
        );
        Found::Skipped
    };
    Some(Event::Entry {
        path: entry.into_path(),
        depth,
        found,
    })
}

impl Walked {
    /// Records a failure, keeping the smallest failed path as the first so the report does
    /// not depend on thread timing.
    fn fail(&mut self, root: &Path, path: &Path, source: io::Error) {
        log::debug!("cannot read {}: {source}", path.display());
        self.tree.fail(relative(root, path));
        if self
            .first_failure
            .as_ref()
            .is_none_or(|(first, _)| path < first)
        {
            self.first_failure = Some((path.to_path_buf(), source));
        }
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
        .unwrap_or_else(|| unreachable!("io_error() was Some"))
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
