//! Directory summaries: tree totals folded into one entry per direct child.

use crate::listing::{Body, Child, ChildKind, Hidden, Listing, Totals};
use crate::query::Fold;
use gander_count::Count;
use gander_detect::{WINDOW, is_binary, meaningful_line};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::Path;

/// Bytes read per step.
const BUF: usize = 64 * 1024;

/// One file as read: its counts and its first [`WINDOW`] bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanned {
    count: Count,
    head: Vec<u8>,
    /// The whole file's size, above `count.bytes()` when a binary head ended the read early.
    bytes: u64,
}

/// Reads `r` to the end, counting lines and bytes and keeping the first [`WINDOW`] bytes.
///
/// # Errors
///
/// Returns the first read error other than [`io::ErrorKind::Interrupted`].
#[cfg(any(test, feature = "test-util"))]
pub fn scan(r: impl Read) -> io::Result<Scanned> {
    scan_sized(r, || None)
}

/// Reads like [`scan`], but stops once the head is binary when `size`, the length the file
/// system reports, covers what was read: a binary file's lines never count, so reading the
/// rest only costs time. A smaller `size`, such as the 0 of a `/proc` file, is not trusted.
/// `size` runs only for a binary head, so text files cost no `stat`.
pub(crate) fn scan_sized(
    mut r: impl Read,
    size: impl FnOnce() -> Option<u64>,
) -> io::Result<Scanned> {
    let mut size = Some(size);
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
            if head.len() == WINDOW
                && is_binary(&head)
                && let Some(size) = size.take().and_then(|size| size())
                && size >= count.bytes()
            {
                return Ok(Scanned {
                    count,
                    head,
                    bytes: size,
                });
            }
        }
    }
    Ok(Scanned {
        bytes: count.bytes(),
        count,
        head,
    })
}

/// A directory being walked: totals for the whole tree, folded into its direct children as
/// entries arrive, so memory grows with the number of children, not of files.
#[derive(Debug)]
pub struct Tree {
    name: String,
    totals: Totals,
    entries: Entries,
    hidden: u64,
    hidden_names: Vec<Hidden>,
}

#[derive(Debug)]
enum Entries {
    Children(BTreeMap<OsString, ChildKind>),
    /// Takes every file and failure when a query is active.
    Fold(Fold),
}

impl Tree {
    /// Returns an empty tree for the directory shown as `name`, with one entry per direct
    /// child.
    #[must_use]
    pub fn new(name: String) -> Self {
        Self::with_entries(name, Entries::Children(BTreeMap::new()))
    }

    /// Returns a tree whose body is the query body `fold` builds.
    #[must_use]
    pub fn with_fold(name: String, fold: Fold) -> Self {
        Self::with_entries(name, Entries::Fold(fold))
    }

    fn with_entries(name: String, entries: Entries) -> Self {
        Self {
            name,
            totals: Totals::default(),
            entries,
            hidden: 0,
            hidden_names: Vec::new(),
        }
    }

    /// Records `n` entries the walk skipped as hidden or ignored anywhere in the tree, of
    /// which `direct` are direct children.
    pub(crate) fn hide(&mut self, n: u64, direct: impl IntoIterator<Item = Hidden>) {
        self.hidden += n;
        self.hidden_names.extend(direct);
    }

    /// Adds the file at `path`, relative to the root, to the root and its direct child. With a
    /// fold, the file goes to the fold instead.
    pub fn record(&mut self, path: &Path, file: &Scanned) {
        let binary = is_binary(&file.head);
        let delta = Totals {
            files: 1,
            lines: if binary { 0 } else { file.count.lines() },
            bytes: file.bytes,
            unreadable: 0,
        };
        self.totals += delta;
        let mut kind = if binary {
            ChildKind::Binary { bytes: file.bytes }
        } else {
            ChildKind::Text {
                count: file.count,
                hint: None,
            }
        };
        let children = match &mut self.entries {
            Entries::Fold(fold) => {
                fold.record(path, kind, delta, &file.head);
                return;
            }
            Entries::Children(children) => children,
        };
        let Some((name, nested)) = split(path) else {
            return;
        };
        if nested {
            add_to_dir(children, name, delta);
        } else {
            set_hint(&mut kind, path, &file.head);
            children.insert(name.to_owned(), kind);
        }
    }

    /// Adds the directory at `path`, relative to the root, so an empty one still gets a line.
    /// Does nothing when the tree has a fold.
    pub fn record_dir(&mut self, path: &Path) {
        if let Entries::Children(children) = &mut self.entries
            && let Some((name, _)) = split(path)
        {
            add_to_dir(children, name, Totals::default());
        }
    }

    /// Marks the entry at `path`, relative to the root, as unreadable.
    pub fn fail(&mut self, path: &Path) {
        let delta = Totals {
            unreadable: 1,
            ..Totals::default()
        };
        self.totals += delta;
        let children = match &mut self.entries {
            Entries::Fold(fold) => {
                fold.fail(path);
                return;
            }
            Entries::Children(children) => children,
        };
        let Some((name, nested)) = split(path) else {
            return;
        };
        match children.get_mut(name) {
            Some(ChildKind::Dir(totals)) => *totals += delta,
            _ if nested => add_to_dir(children, name, delta),
            _ => {
                children.insert(name.to_owned(), ChildKind::Unreadable);
            }
        }
    }

    /// Returns the listing: the query body when a query is active, otherwise directories
    /// first, then files, each by size descending, ties by name.
    #[must_use]
    pub fn into_listing(self) -> Listing {
        let body = match self.entries {
            Entries::Fold(fold) => fold.into_body(self.totals.files),
            Entries::Children(children) => Body::Children(sorted(children)),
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

fn add_to_dir(children: &mut BTreeMap<OsString, ChildKind>, name: &OsStr, delta: Totals) {
    match children.get_mut(name) {
        Some(ChildKind::Dir(totals)) => *totals += delta,
        _ => {
            children.insert(name.to_owned(), ChildKind::Dir(delta));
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

/// Sets a text file's hint to the meaningful line of `head`, the file's first [`WINDOW`]
/// bytes, chosen by the extension of `path`. Other kinds have no hint.
pub(crate) fn set_hint(kind: &mut ChildKind, path: &Path, head: &[u8]) {
    if let ChildKind::Text { hint, .. } = kind {
        let ext = path.extension().and_then(OsStr::to_str).unwrap_or("");
        *hint = meaningful_line(ext, head).map(|line| line.text.to_vec());
    }
}

#[cfg(test)]
mod tests;
