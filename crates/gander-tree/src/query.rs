//! Query bodies: the selected files with the most lines, and selected files grouped by directory.
//!
//! Both folds take files as the walk reads them. Memory is bounded by the number of lines
//! kept plus the number of directories holding selected files, never by the number of files.

use crate::listing::{Body, Child, ChildKind, Group, Totals};
use crate::selection::Selection;
use crate::tree::set_hint;
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap};
use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::ops::Bound;
use std::path::{Path, PathBuf};

/// The most file lines shown without `--top`, and the most groups a split may lead to. One
/// bound for both keeps a query body at most `ROWS` lines whichever form it takes.
pub(crate) const ROWS: usize = 20;

/// What a directory summary selects and ranks; both parts apply only to directory arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Files counted; every file the walk counts when absent.
    pub selection: Option<Selection>,
    /// How many of the first files in `order` to list instead of the usual body.
    pub top: Option<NonZeroUsize>,
    /// What ranks files first.
    pub order: Order,
}

/// What ranks the files of a query body first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    /// The most lines.
    #[default]
    Lines,
    /// The most other files importing them; Go packages rank as directories.
    FanIn,
}

impl Query {
    /// Returns whether the query changes a directory summary's body.
    pub(crate) fn is_active(&self) -> bool {
        self.selection.is_some() || self.top.is_some() || self.order == Order::FanIn
    }
}

/// Selected files folded into the body of a query.
#[derive(Debug)]
pub struct Fold {
    ranking: Ranking,
    /// Absent with `--top`, which always prints file lines.
    dirs: Option<Dirs>,
}

impl Fold {
    /// Returns a fold that lists the `top` files with the most lines, or without `top` the
    /// selected files while they fit the usual rows, and groups of them beyond.
    #[must_use]
    pub fn new(top: Option<NonZeroUsize>) -> Self {
        Self {
            ranking: Ranking::new(top.map_or(ROWS, NonZeroUsize::get)),
            dirs: top.is_none().then(Dirs::default),
        }
    }

    /// Adds the file read at `path`, relative to the argument, whose first bytes are `head`.
    pub(crate) fn record(&mut self, path: &Path, kind: ChildKind, delta: Totals, head: &[u8]) {
        if let Some(dirs) = &mut self.dirs {
            dirs.add(path, delta);
        }
        self.ranking.push(
            Child {
                name: slash(path),
                kind,
                importers: None,
            },
            head,
        );
    }

    /// Adds the entry at `path`, relative to the argument, that could not be read.
    pub(crate) fn fail(&mut self, path: &Path) {
        if let Some(dirs) = &mut self.dirs {
            let delta = Totals {
                unreadable: 1,
                ..Totals::default()
            };
            dirs.add(path, delta);
        }
    }

    /// Returns file lines with `--top` or for at most [`ROWS`] of `files` read, group lines
    /// otherwise.
    pub(crate) fn into_body(self, files: u64) -> Body {
        match self.dirs {
            Some(dirs) if files > ROWS as u64 => Body::Groups(dirs.groups()),
            Some(_) | None => Body::Files(self.ranking.into_sorted()),
        }
    }
}

/// The files ranked first so far, at most `cap` of them.
#[derive(Debug)]
struct Ranking {
    cap: usize,
    /// A min-heap, so the file to drop is on top.
    heap: BinaryHeap<Reverse<Ranked>>,
}

impl Ranking {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            heap: BinaryHeap::new(),
        }
    }

    /// Adds `child` if it ranks among the first, setting its hint from `head` only then.
    fn push(&mut self, child: Child, head: &[u8]) {
        let ranked = Ranked(child);
        if self.heap.len() < self.cap {
            self.heap.push(Reverse(ranked.hinted(head)));
        } else if let Some(mut smallest) = self.heap.peek_mut()
            && ranked > smallest.0
        {
            *smallest = Reverse(ranked.hinted(head));
        }
    }

    /// Returns the files in [`Ranked`] order, first listed first.
    fn into_sorted(self) -> Vec<Child> {
        self.heap
            .into_sorted_vec()
            .into_iter()
            .map(|Reverse(Ranked(child))| child)
            .collect()
    }
}

/// A file ordered so that greater means listed first: more lines, then text before binary,
/// then more bytes, then a smaller path. Binary and unreadable files count 0 lines.
#[derive(Debug)]
struct Ranked(Child);

impl Ranked {
    fn hinted(mut self, head: &[u8]) -> Self {
        let Child { name, kind, .. } = &mut self.0;
        set_hint(kind, Path::new(name), head);
        self
    }
}

impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b) = (&self.0, &other.0);
        let key = |c: &Child| {
            (
                c.kind.lines(),
                !matches!(c.kind, ChildKind::Binary { .. }),
                c.kind.bytes(),
            )
        };
        key(a)
            .cmp(&key(b))
            .then_with(|| b.name.as_encoded_bytes().cmp(a.name.as_encoded_bytes()))
    }
}

impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Ranked {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Ranked {}

/// Totals for every directory holding a selected or unreadable entry.
#[derive(Debug, Default)]
struct Dirs {
    nodes: BTreeMap<PathBuf, Node>,
    /// Entries directly in the argument.
    root: Totals,
}

#[derive(Debug, Default)]
struct Node {
    /// Everything below the directory.
    tree: Totals,
    /// Only what sits directly in it.
    direct: Totals,
    /// Whether a subdirectory holds a selected or unreadable entry.
    has_subdirs: bool,
}

/// A group while splitting, borrowing its directory's node.
#[derive(Debug, Clone, Copy)]
struct Part<'a> {
    path: &'a Path,
    kind: PartKind<'a>,
}

#[derive(Debug, Clone, Copy)]
enum PartKind<'a> {
    Dir(&'a Node),
    Direct(Totals),
}

impl Part<'_> {
    fn into_group(self) -> Group {
        let (direct, totals) = match self.kind {
            PartKind::Dir(node) => (false, node.tree),
            PartKind::Direct(totals) => (true, totals),
        };
        Group {
            path: slash(self.path),
            direct,
            totals,
        }
    }
}

impl Dirs {
    /// Adds `delta` for the entry at `path` to its directory and every one above it.
    fn add(&mut self, path: &Path, delta: Totals) {
        let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
            if !path.as_os_str().is_empty() {
                self.root += delta;
            }
            return;
        };
        let mut below = false;
        for dir in parent.ancestors().take_while(|d| !d.as_os_str().is_empty()) {
            let node = match self.nodes.get_mut(dir) {
                Some(node) => node,
                None => self.nodes.entry(dir.to_path_buf()).or_default(),
            };
            node.tree += delta;
            if below {
                node.has_subdirs = true;
            } else {
                node.direct += delta;
            }
            below = true;
        }
    }

    /// Returns the groups: the argument's subdirectories and direct files, with the largest
    /// directory split into its own while the result stays within [`ROWS`] groups.
    fn groups(&self) -> Vec<Group> {
        let mut parts = self.split(Path::new(""), self.root);
        loop {
            let largest = parts
                .iter()
                .enumerate()
                .filter_map(|(i, part)| match part.kind {
                    PartKind::Dir(node) if node.has_subdirs => Some((i, part.path, node)),
                    PartKind::Dir(_) | PartKind::Direct(_) => None,
                })
                .max_by(|(_, a, x), (_, b, y)| {
                    x.tree
                        .bytes
                        .cmp(&y.tree.bytes)
                        .then_with(|| b.as_os_str().cmp(a.as_os_str()))
                });
            let Some((i, path, node)) = largest else {
                break;
            };
            let replacement = self.split(path, node.direct);
            if parts.len() - 1 + replacement.len() > ROWS {
                break;
            }
            parts.swap_remove(i);
            parts.extend(replacement);
        }
        let mut groups: Vec<Group> = parts.into_iter().map(Part::into_group).collect();
        groups.sort_by_cached_key(|g| (Reverse(g.totals.bytes), g.label()));
        groups
    }

    /// Returns the parts replacing `dir`: one per subdirectory, plus its direct entries.
    fn split<'a>(&'a self, dir: &'a Path, direct: Totals) -> Vec<Part<'a>> {
        let mut parts: Vec<Part<'a>> = self
            .nodes
            .range::<Path, _>((Bound::Excluded(dir), Bound::Unbounded))
            .take_while(|(path, _)| path.starts_with(dir))
            .filter(|(path, _)| path.parent() == Some(dir))
            .map(|(path, node)| Part {
                path,
                kind: PartKind::Dir(node),
            })
            .collect();
        if direct != Totals::default() {
            parts.push(Part {
                path: dir,
                kind: PartKind::Direct(direct),
            });
        }
        parts
    }
}

/// Returns `path` with its components joined by `/`.
pub(crate) fn slash(path: &Path) -> OsString {
    let mut out = OsString::new();
    for (i, part) in path.iter().enumerate() {
        if i > 0 {
            out.push("/");
        }
        out.push(part);
    }
    out
}

#[cfg(test)]
mod tests;
