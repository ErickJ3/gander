//! Directory summaries: tree totals folded into one entry per direct child.

use crate::hubs::Hubs;
use crate::listing::{Body, Child, ChildKind, Hidden, Listing, Purpose, Totals};
use crate::query::Fold;
use gander_code::{Import, Language, imports, meaningful_line};
use gander_count::Count;
use gander_detect::{WINDOW, is_binary};
use gander_manifest::{NAMES, Package};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Bytes read per step.
const BUF: usize = 64 * 1024;

/// The most bytes of a source file whose imports are read; a longer file's later imports are
/// left out.
const IMPORT_BYTES: usize = 1024 * 1024;

/// One file as read: its counts, its first [`WINDOW`] bytes, and what it imports when asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanned {
    count: Count,
    head: Vec<u8>,
    /// The whole file's size, above `count.bytes()` when a binary head ended the read early.
    bytes: u64,
    imports: Vec<Import>,
}

/// Reads `r` to the end, counting lines and bytes and keeping the first [`WINDOW`] bytes.
///
/// # Errors
///
/// Returns the first read error other than [`io::ErrorKind::Interrupted`].
#[cfg(any(test, feature = "test-util"))]
pub fn scan(r: impl Read) -> io::Result<Scanned> {
    scan_sized(r, || None, None)
}

/// Reads like [`scan`], but stops once the head is binary when `size`, the length the file
/// system reports, covers what was read: a binary file's lines never count, so reading the
/// rest only costs time. A smaller `size`, such as the 0 of a `/proc` file, is not trusted.
/// `size` runs only for a binary head, so text files cost no `stat`.
///
/// With a `language`, the imports of a text file's first [`IMPORT_BYTES`] are read from the
/// same read, since a module imported only inside functions is imported past the head.
pub(crate) fn scan_sized(
    mut r: impl Read,
    size: impl FnOnce() -> Option<u64>,
    language: Option<Language>,
) -> io::Result<Scanned> {
    let keep = if language.is_some() {
        IMPORT_BYTES
    } else {
        WINDOW
    };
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
        if head.len() < keep {
            let short = head.len() < WINDOW;
            head.extend_from_slice(&chunk[..k.min(keep - head.len())]);
            if short
                && head.len() >= WINDOW
                && is_binary(&head[..WINDOW])
                && let Some(size) = size.take().and_then(|size| size())
                && size >= count.bytes()
            {
                head.truncate(WINDOW);
                return Ok(Scanned {
                    count,
                    head,
                    bytes: size,
                    imports: Vec::new(),
                });
            }
        }
    }
    let imports = match language {
        Some(language) if !is_binary(&head[..head.len().min(WINDOW)]) => {
            // A line cut by `keep` would yield a truncated path.
            let end = if head.len() as u64 == count.bytes() {
                head.len()
            } else {
                head.iter().rposition(|&b| b == b'\n').unwrap_or(0)
            };
            imports(language, &head[..end])
        }
        _ => Vec::new(),
    };
    head.truncate(WINDOW);
    Ok(Scanned {
        bytes: count.bytes(),
        count,
        head,
        imports,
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
    /// Per direct child, the directories strictly below it that hold a manifest.
    manifest_dirs: BTreeMap<OsString, BTreeSet<PathBuf>>,
    about: Option<Package>,
    base_name: Option<String>,
    uses: Vec<PathBuf>,
}

#[derive(Debug)]
enum Entries {
    Children(BTreeMap<OsString, ChildKind>),
    /// Takes every file and failure when a query is active.
    Fold(Fold),
    /// Takes every file when a query ranks by fan-in.
    Hubs(Hubs),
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

    /// Returns a tree whose body is the `top` files, or Go packages, the most other files
    /// import.
    #[must_use]
    pub fn with_hubs(name: String, top: usize) -> Self {
        Self::with_entries(name, Entries::Hubs(Hubs::new(top)))
    }

    fn with_entries(name: String, entries: Entries) -> Self {
        Self {
            name,
            totals: Totals::default(),
            entries,
            hidden: 0,
            hidden_names: Vec::new(),
            manifest_dirs: BTreeMap::new(),
            about: None,
            base_name: None,
            uses: Vec::new(),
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
            Entries::Hubs(hubs) => {
                hubs.record(path, kind, &file.head, file.imports.clone());
                return;
            }
            Entries::Children(children) => children,
        };
        let Some((name, nested)) = split(path) else {
            return;
        };
        if nested {
            add_to_dir(children, name, delta);
            if let Some(dir) = nested_manifest_dir(path) {
                self.manifest_dirs
                    .entry(name.to_owned())
                    .or_default()
                    .insert(dir.to_owned());
            }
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
            Entries::Hubs(_) => return,
            Entries::Children(children) => children,
        };
        let Some((name, nested)) = split(path) else {
            return;
        };
        match children.get_mut(name) {
            Some(ChildKind::Dir { totals, .. }) => *totals += delta,
            _ if nested => add_to_dir(children, name, delta),
            _ => {
                children.insert(name.to_owned(), ChildKind::Unreadable);
            }
        }
    }

    /// Ranks the files of a fan-in body by resolving their imports against `root`, the
    /// walked argument. Does nothing for any other body.
    pub(crate) fn rank(&mut self, root: &Path) {
        if let Entries::Hubs(hubs) = &mut self.entries {
            hubs.rank(root);
        }
    }

    /// Sets the package of each direct-child directory that `package_of` finds one for.
    /// Does nothing when the tree has a fold.
    pub(crate) fn describe_children(
        &mut self,
        mut package_of: impl FnMut(&OsStr) -> Option<Package>,
    ) {
        let Entries::Children(children) = &mut self.entries else {
            return;
        };
        for (name, kind) in children {
            if let ChildKind::Dir { purpose, .. } = kind
                && let Some(package) = package_of(name)
            {
                *purpose = Some(Purpose::Package(package));
            }
        }
    }

    /// Sets the packages each direct-child directory uses to what `uses_of` returns for it.
    /// Does nothing when the tree has a fold.
    pub(crate) fn link_children(&mut self, mut uses_of: impl FnMut(&OsStr) -> Vec<PathBuf>) {
        let Entries::Children(children) = &mut self.entries else {
            return;
        };
        for (name, kind) in children {
            if let ChildKind::Dir { uses, .. } = kind {
                *uses = uses_of(name);
            }
        }
    }

    /// Sets the argument's own package, the final component of its resolved path, and the
    /// packages it uses.
    pub(crate) fn describe_root(
        &mut self,
        about: Option<Package>,
        base_name: Option<String>,
        uses: Vec<PathBuf>,
    ) {
        self.about = about;
        self.base_name = base_name;
        self.uses = uses;
    }

    /// Returns the listing: the query body when a query is active, otherwise directories
    /// first, then files, each by size descending, ties by name. A directory without a
    /// package of its own counts the directories below it that hold a manifest.
    #[must_use]
    pub fn into_listing(self) -> Listing {
        let body = match self.entries {
            Entries::Fold(fold) => fold.into_body(self.totals.files),
            Entries::Hubs(hubs) => hubs.into_body(),
            Entries::Children(mut children) => {
                count_packages(&mut children, self.manifest_dirs);
                Body::Children(sorted(children))
            }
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
            about: self.about,
            base_name: self.base_name,
            uses: self.uses,
        }
    }
}

fn add_to_dir(children: &mut BTreeMap<OsString, ChildKind>, name: &OsStr, delta: Totals) {
    if let Some(ChildKind::Dir { totals, .. }) = children.get_mut(name) {
        *totals += delta;
    } else {
        let kind = ChildKind::Dir {
            totals: delta,
            purpose: None,
            uses: Vec::new(),
        };
        children.insert(name.to_owned(), kind);
    }
}

/// Gives each directory without a package the number of directories below it that hold a
/// manifest.
fn count_packages(
    children: &mut BTreeMap<OsString, ChildKind>,
    manifest_dirs: BTreeMap<OsString, BTreeSet<PathBuf>>,
) {
    for (name, dirs) in manifest_dirs {
        if let Some(ChildKind::Dir { purpose, .. }) = children.get_mut(&name) {
            purpose.get_or_insert(Purpose::Packages(dirs.len() as u64));
        }
    }
}

fn sorted(children: BTreeMap<OsString, ChildKind>) -> Vec<Child> {
    let mut children: Vec<Child> = children
        .into_iter()
        .map(|(name, kind)| Child {
            name,
            kind,
            importers: None,
        })
        .collect();
    // BTreeMap order is by name, and the sort is stable, so ties stay by name.
    children.sort_by_key(|c| {
        (
            !matches!(c.kind, ChildKind::Dir { .. }),
            Reverse(c.kind.bytes()),
        )
    });
    children
}

/// Returns the directory holding `path` when `path`, already known to lie below a direct
/// child, is named like a manifest and is not in that child itself.
// shortcut: counts directories holding a manifest file, so a virtual workspace `Cargo.toml` or
// a tooling `package.json` counts as a package; parse them if the hint ever needs to be exact.
fn nested_manifest_dir(path: &Path) -> Option<&Path> {
    let manifest = path
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| NAMES.contains(&name));
    if manifest && path.components().count() > 2 {
        path.parent()
    } else {
        None
    }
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
