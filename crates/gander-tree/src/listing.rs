//! The shape of a walked directory: totals, direct children, and query groups.

use gander_count::Count;
use gander_manifest::Package;
use std::ffi::OsString;
use std::ops::AddAssign;
use std::path::PathBuf;

/// Counts over a set of files, plus the entries that could not be read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    /// Files read.
    pub files: u64,
    /// Lines in text files; binary files add none.
    pub lines: u64,
    /// Bytes in all files read.
    pub bytes: u64,
    /// Entries that could not be read.
    pub unreadable: u64,
}

impl AddAssign for Totals {
    fn add_assign(&mut self, other: Self) {
        let Self {
            files,
            lines,
            bytes,
            unreadable,
        } = other;
        self.files += files;
        self.lines += lines;
        self.bytes += bytes;
        self.unreadable += unreadable;
    }
}

/// What an entry in a directory summary's body is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildKind {
    /// A directory.
    Dir {
        /// The totals of everything below it.
        totals: Totals,
        /// What it is, when its own manifests or those below it say.
        purpose: Option<Purpose>,
        /// The other packages of the repository its own manifests list as normal
        /// dependencies, as paths relative to the argument, sorted with those outside it last.
        uses: Vec<PathBuf>,
    },
    /// A text file.
    Text {
        /// Its lines and bytes.
        count: Count,
        /// Its first meaningful line, the one that best says what the file is, when it has a
        /// non-blank line. Absent for files a directory summary does not print.
        hint: Option<Vec<u8>>,
    },
    /// A binary file.
    Binary {
        /// Its size.
        bytes: u64,
    },
    /// A file that could not be read.
    Unreadable,
}

impl ChildKind {
    pub(crate) fn bytes(&self) -> u64 {
        match self {
            Self::Dir { totals, .. } => totals.bytes,
            Self::Text { count, .. } => count.bytes(),
            Self::Binary { bytes } => *bytes,
            Self::Unreadable => 0,
        }
    }

    pub(crate) fn lines(&self) -> u64 {
        match self {
            Self::Dir { totals, .. } => totals.lines,
            Self::Text { count, .. } => count.lines(),
            Self::Binary { .. } | Self::Unreadable => 0,
        }
    }
}

/// What a directory row says a directory is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// The package described by the directory's own manifest.
    Package(Package),
    /// How many directories strictly below it hold a manifest; never zero.
    Packages(u64),
}

/// An entry in a directory summary's body: a direct child, or a selected file in a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    /// The name, or the path relative to the argument in a query body.
    pub name: OsString,
    /// Its counts, or why it has none.
    pub kind: ChildKind,
    /// How many other files import it, in a body ranked by fan-in.
    pub importers: Option<u64>,
}

/// A direct child the walk skipped as hidden or ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hidden {
    /// The file name, never a path.
    pub name: OsString,
    /// Whether the entry is a directory.
    pub dir: bool,
}

/// The lines after a directory summary's header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// One line per direct child, without a query.
    Children(Vec<Child>),
    /// One line per file, named by its path relative to the argument.
    Files(Vec<Child>),
    /// One line per group of selected files.
    Groups(Vec<Group>),
}

/// A walked directory with its body in display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// The directory argument as displayed, lossy for a path that is not UTF-8.
    pub name: String,
    /// Totals for the whole tree.
    pub totals: Totals,
    /// The lines after the header.
    pub body: Body,
    /// Entries anywhere in the tree the walk skipped as hidden or ignored.
    pub hidden: u64,
    /// The skipped direct children, names without a leading `.` first, each group by bytes.
    pub hidden_names: Vec<Hidden>,
    /// The package described by the argument's own manifest.
    pub about: Option<Package>,
    /// The final component of the argument's resolved path, which `about`'s name is
    /// compared with.
    pub base_name: Option<String>,
    /// The other packages of the repository the argument's own manifests list as normal
    /// dependencies, as paths relative to the argument, sorted with those outside it last.
    pub uses: Vec<PathBuf>,
}

/// A group line: the selected files below a directory, or directly in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Path relative to the argument, `/` separated; empty for the argument itself.
    pub path: OsString,
    /// Whether the group holds only the files directly in `path`.
    pub direct: bool,
    /// Totals of the files in the group.
    pub totals: Totals,
}

impl Group {
    /// Returns the text label: `PATH/` for a directory, `PATH/*` or `*` for a direct group.
    #[must_use]
    pub fn label(&self) -> OsString {
        let mut label = self.path.clone();
        if !label.is_empty() {
            label.push("/");
        }
        if self.direct {
            label.push("*");
        }
        label
    }
}
