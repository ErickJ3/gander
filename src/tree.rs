//! Directory summaries: tree totals folded into one entry per direct child.

use crate::count::Count;
use crate::detect::{WINDOW, is_binary};
use crate::query::{Fold, Group};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::ops::AddAssign;
use std::path::Path;

/// Bytes read per step.
const BUF: usize = 64 * 1024;

/// Counts over a set of files, plus the entries that could not be read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Totals {
    pub(crate) files: u64,
    /// Lines in text files; binary files add none.
    pub(crate) lines: u64,
    pub(crate) bytes: u64,
    pub(crate) unreadable: u64,
}

impl AddAssign for Totals {
    fn add_assign(&mut self, other: Self) {
        self.files += other.files;
        self.lines += other.lines;
        self.bytes += other.bytes;
        self.unreadable += other.unreadable;
    }
}

/// One file as read: its counts and its first [`WINDOW`] bytes.
#[derive(Debug)]
pub(crate) struct Scanned {
    count: Count,
    head: Vec<u8>,
}

/// Reads `r` to the end, counting lines and bytes and keeping the first [`WINDOW`] bytes.
pub(crate) fn scan(mut r: impl Read) -> io::Result<Scanned> {
    let mut buf = vec![0; BUF];
    let mut head = Vec::new();
    let mut count = Count::default();
    loop {
        let k = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let chunk = &buf[..k];
        count.feed(chunk);
        if head.len() < WINDOW {
            head.extend_from_slice(&chunk[..k.min(WINDOW - head.len())]);
        }
    }
    Ok(Scanned { count, head })
}

/// What a direct child of the summarized directory is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChildKind {
    Dir(Totals),
    Text {
        count: Count,
        hint: Option<Vec<u8>>,
    },
    Binary {
        bytes: u64,
    },
    /// A file that could not be read.
    Unreadable,
}

impl ChildKind {
    pub(crate) fn bytes(&self) -> u64 {
        match self {
            Self::Dir(totals) => totals.bytes,
            Self::Text { count, .. } => count.bytes(),
            Self::Binary { bytes } => *bytes,
            Self::Unreadable => 0,
        }
    }
}

/// A direct child of the summarized directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Child {
    pub(crate) name: OsString,
    pub(crate) kind: ChildKind,
}

/// A direct child the walk skipped as hidden or ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hidden {
    pub(crate) name: OsString,
    pub(crate) dir: bool,
}

/// A directory being walked: totals for the whole tree, folded into its direct children as
/// entries arrive, so memory grows with the number of children, not of files.
#[derive(Debug)]
pub(crate) struct Tree {
    name: String,
    totals: Totals,
    children: BTreeMap<OsString, ChildKind>,
    /// Takes every file and failure instead of `children` when a query is active.
    fold: Option<Fold>,
    hidden: u64,
    hidden_names: Vec<Hidden>,
}

/// The lines after a directory summary's header.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Body {
    /// One line per direct child, without a query.
    Children(Vec<Child>),
    /// One line per file, named by its path relative to the argument.
    Files(Vec<Child>),
    /// One line per group of selected files.
    Groups(Vec<Group>),
}

/// A walked directory with its body in display order.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Listing {
    pub(crate) name: String,
    pub(crate) totals: Totals,
    pub(crate) body: Body,
    /// Entries anywhere in the tree the walk skipped as hidden or ignored.
    pub(crate) hidden: u64,
    /// The skipped direct children, names without a leading `.` first, each group by bytes.
    pub(crate) hidden_names: Vec<Hidden>,
}

impl Tree {
    pub(crate) fn new(name: String) -> Self {
        Self {
            name,
            totals: Totals::default(),
            children: BTreeMap::new(),
            fold: None,
            hidden: 0,
            hidden_names: Vec::new(),
        }
    }

    /// Returns a tree whose body is the query body `fold` builds.
    pub(crate) fn with_fold(name: String, fold: Fold) -> Self {
        Self {
            fold: Some(fold),
            ..Self::new(name)
        }
    }

    /// Records `n` entries the walk skipped as hidden or ignored anywhere in the tree, of
    /// which `direct` are direct children.
    pub(crate) fn hide(&mut self, n: u64, direct: impl IntoIterator<Item = Hidden>) {
        self.hidden += n;
        self.hidden_names.extend(direct);
    }

    /// Adds the file at `path`, relative to the root, to the root and its direct child.
    pub(crate) fn record(&mut self, path: &Path, file: &Scanned) {
        let binary = is_binary(&file.head);
        let delta = Totals {
            files: 1,
            lines: if binary { 0 } else { file.count.lines() },
            bytes: file.count.bytes(),
            unreadable: 0,
        };
        self.totals += delta;
        let kind = if binary {
            ChildKind::Binary {
                bytes: file.count.bytes(),
            }
        } else {
            ChildKind::Text {
                count: file.count,
                hint: hint(&file.head).map(<[u8]>::to_vec),
            }
        };
        if let Some(fold) = &mut self.fold {
            fold.record(path, kind, delta);
            return;
        }
        let Some((name, nested)) = split(path) else {
            return;
        };
        if nested {
            self.add_to_dir(name, delta);
        } else {
            self.children.insert(name.to_owned(), kind);
        }
    }

    /// Adds the directory at `path`, relative to the root, so an empty one still gets a line.
    pub(crate) fn record_dir(&mut self, path: &Path) {
        if self.fold.is_some() {
            return;
        }
        if let Some((name, _)) = split(path) {
            self.add_to_dir(name, Totals::default());
        }
    }

    /// Marks the entry at `path`, relative to the root, as unreadable.
    pub(crate) fn fail(&mut self, path: &Path) {
        let delta = Totals {
            unreadable: 1,
            ..Totals::default()
        };
        self.totals += delta;
        if let Some(fold) = &mut self.fold {
            fold.fail(path);
            return;
        }
        let Some((name, nested)) = split(path) else {
            return;
        };
        match self.children.get_mut(name) {
            Some(ChildKind::Dir(totals)) => *totals += delta,
            _ if nested => self.add_to_dir(name, delta),
            _ => {
                self.children.insert(name.to_owned(), ChildKind::Unreadable);
            }
        }
    }

    fn add_to_dir(&mut self, name: &OsStr, delta: Totals) {
        match self.children.get_mut(name) {
            Some(ChildKind::Dir(totals)) => *totals += delta,
            _ => {
                self.children.insert(name.to_owned(), ChildKind::Dir(delta));
            }
        }
    }

    /// Returns the listing: the query body when a query is active, otherwise directories
    /// first, then files, each by size descending, ties by name.
    pub(crate) fn into_sorted(self) -> Listing {
        let body = match self.fold {
            Some(fold) => fold.into_body(self.totals.files),
            None => Body::Children(sorted(self.children)),
        };
        let mut hidden_names = self.hidden_names;
        hidden_names.sort_by(|a, b| {
            let (a, b) = (a.name.as_encoded_bytes(), b.name.as_encoded_bytes());
            (a.starts_with(b"."), a).cmp(&(b.starts_with(b"."), b))
        });
        Listing {
            name: self.name,
            totals: self.totals,
            body,
            hidden: self.hidden,
            hidden_names,
        }
    }
}

fn sorted(children: BTreeMap<OsString, ChildKind>) -> Vec<Child> {
    let mut children: Vec<Child> = children
        .into_iter()
        .map(|(name, kind)| Child { name, kind })
        .collect();
    // BTreeMap order is by name, and the sort is stable, so ties stay by name.
    children.sort_by_key(|c| {
        (
            !matches!(c.kind, ChildKind::Dir(_)),
            Reverse(c.kind.bytes()),
        )
    });
    children
}

/// Returns the direct child `path` belongs to and whether `path` lies below it, or `None`
/// for the root itself.
fn split(path: &Path) -> Option<(&OsStr, bool)> {
    let mut parts = path.iter();
    let name = parts.next()?;
    Some((name, parts.next().is_some()))
}

/// Returns the first line of `head` holding a non-whitespace byte, without its leading
/// whitespace and trailing `\r`.
pub(crate) fn hint(head: &[u8]) -> Option<&[u8]> {
    head.split(|&b| b == b'\n')
        .map(|line| line.trim_ascii_start())
        .find(|line| !line.is_empty())
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
}

#[cfg(test)]
mod tests;
