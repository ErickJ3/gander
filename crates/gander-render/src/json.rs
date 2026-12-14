//! Every `--json` line: one compact object per summary, with no raw control characters.

use crate::outline::{self, View};
use crate::{Admitted, Budget, cut};
use gander_detect::{Delimited, Delimiter, Format};
use gander_summary::Summary;
use gander_tree::{Body, ChildKind, Listing, Package, Purpose};
use serde::Serialize;
use std::ffi::OsStr;
use std::fmt::Write;
use std::path::PathBuf;

/// The `schema` value of every object; it goes up only on a breaking change.
const SCHEMA: u32 = 1;

#[derive(Serialize)]
struct File<'a> {
    schema: u32,
    source: &'a str,
    kind: &'static str,
    partial: bool,
    lines: u64,
    bytes: u64,
    /// The detected format id; `null` for plain text and inputs not detected.
    format: Option<&'static str>,
    /// Present only for CSV and TSV.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    table: Option<Table>,
    first: Vec<String>,
    /// Present only when the text summary prints a `doc:` line.
    #[serde(skip_serializing_if = "Option::is_none")]
    doc: Option<Doc>,
    last: Vec<String>,
    /// Present only when the text summary prints an `outline:` block.
    #[serde(skip_serializing_if = "Option::is_none")]
    outline: Option<Outline>,
}

/// The rows the text `outline:` block shows, with the counts its first line gives.
#[derive(Serialize)]
struct Outline {
    definitions: usize,
    /// `all`, `top` (methods collapsed into counts) or `public` (private ones left out too).
    view: &'static str,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    private: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    more: Option<usize>,
}

#[derive(Serialize)]
struct Entry {
    line: usize,
    end: usize,
    depth: u8,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    methods: Option<usize>,
}

#[derive(Serialize)]
struct Doc {
    line: usize,
    text: String,
}

#[derive(Serialize)]
struct Table {
    delimiter: char,
    header: bool,
    columns: Vec<String>,
}

#[derive(Serialize)]
struct Directory<'a> {
    schema: u32,
    source: &'a str,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    glob: Option<&'a [String]>,
    partial: bool,
    files: u64,
    lines: u64,
    bytes: u64,
    unreadable: u64,
    hidden: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    uses: Vec<String>,
    /// `files` or `groups` when a query replaced the direct children.
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<&'static str>,
    children: Vec<Child>,
    #[serde(skip_serializing_if = "Option::is_none")]
    more: Option<usize>,
}

#[derive(Serialize)]
struct Child {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    importers: Option<u64>,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Kind {
    Directory {
        files: u64,
        lines: u64,
        bytes: u64,
        unreadable: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        package: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        packages: Option<u64>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        uses: Vec<String>,
    },
    File {
        lines: u64,
        bytes: u64,
        hint: Option<String>,
    },
    Binary {
        bytes: u64,
    },
    Unreadable,
    /// The selected files directly in one directory.
    Direct {
        files: u64,
        lines: u64,
        bytes: u64,
        unreadable: u64,
    },
}

#[derive(Serialize)]
struct Skipped {
    schema: u32,
    skipped: usize,
}

/// Renders the file object for a file, stdin, or passthrough summary; `partial` marks a
/// passthrough cut short by a closed stdout, and the outline is cut as [`crate::summary`]
/// cuts it.
#[must_use]
pub fn file(s: &Summary, width: usize, partial: bool, outline_rows: Option<usize>) -> String {
    let samples = |lines: &[Vec<u8>]| -> Vec<String> {
        lines
            .iter()
            .map(|l| cut(String::from_utf8_lossy(l).into_owned(), width))
            .collect()
    };
    let table = s.format.table().map(|t| Table {
        delimiter: char::from(u8::from(t.delimiter)),
        header: t.header.is_some(),
        columns: t.header.as_deref().map(samples).unwrap_or_default(),
    });
    to_line(&File {
        schema: SCHEMA,
        source: &s.source,
        kind: "file",
        partial,
        lines: s.count.lines(),
        bytes: s.count.bytes(),
        format: format_id(&s.format),
        table,
        first: samples(&s.first),
        doc: s.doc.as_ref().map(|(line, text)| Doc {
            line: *line,
            text: cut(String::from_utf8_lossy(text).into_owned(), width),
        }),
        last: samples(&s.last),
        outline: (!s.outline.is_empty()).then(|| outline_object(&s.outline, width, outline_rows)),
    })
}

fn outline_object(
    definitions: &[gander_summary::Definition],
    width: usize,
    rows: Option<usize>,
) -> Outline {
    let shown = outline::shown(definitions, rows);
    Outline {
        definitions: shown.top,
        view: match shown.view {
            View::All => "all",
            View::Top => "top",
            View::Public => "public",
        },
        entries: shown
            .rows
            .iter()
            .map(|(d, methods)| Entry {
                line: d.line,
                end: d.end,
                depth: d.depth,
                text: cut(String::from_utf8_lossy(&d.text).into_owned(), width),
                methods: (*methods > 0).then_some(*methods),
            })
            .collect(),
        private: (shown.view == View::Public).then_some(shown.private),
        more: (shown.more > 0).then_some(shown.more),
    }
}

fn format_id(format: &Format) -> Option<&'static str> {
    Some(match format {
        Format::Text => return None,
        Format::Binary => "binary",
        Format::Json => "json",
        Format::JsonLines => "jsonl",
        Format::Delimited(Delimited { delimiter, .. }) => match delimiter {
            Delimiter::Tab => "tsv",
            Delimiter::Comma | Delimiter::Semicolon | Delimiter::Pipe => "csv",
        },
        Format::Logfmt => "logfmt",
        Format::Yaml => "yaml",
        Format::Xml => "xml",
        Format::AccessLog => "access-log",
        Format::Syslog => "syslog",
        Format::Columnar => "columnar",
    })
}

/// Renders the line written in place of `inputs` objects that exceed `--max-output`.
#[must_use]
pub fn skipped(inputs: usize) -> String {
    to_line(&Skipped {
        schema: SCHEMA,
        skipped: inputs,
    })
}

/// Renders the directory object, admitting the object without children and then each child
/// against `budget`, so a cut object keeps the longest prefix of children that fits. `glob`
/// holds the `--glob` patterns, when given.
///
/// The `more` key of a cut object is written even though it is not admitted.
pub fn directory(
    listing: &Listing,
    glob: Option<&[String]>,
    width: usize,
    budget: &mut Budget,
) -> Admitted {
    let (view, children) = children(&listing.body, width);
    let (description, package) = described(listing.about.as_ref(), width);
    let mut object = Directory {
        schema: SCHEMA,
        source: &listing.name,
        kind: "directory",
        glob,
        partial: false,
        files: listing.totals.files,
        lines: listing.totals.lines,
        bytes: listing.totals.bytes,
        unreadable: listing.totals.unreadable,
        hidden: listing.hidden,
        description,
        package,
        uses: paths(&listing.uses),
        view,
        children,
        more: None,
    };
    if !budget.fits(to_line(&object).len()) {
        drop_uses(&mut object);
    }
    let children = std::mem::take(&mut object.children);
    if !budget.admit(to_line(&object).len()) {
        return Admitted::Skipped;
    }
    let total = children.len();
    for (i, child) in children.into_iter().enumerate() {
        let comma = usize::from(i > 0);
        if !budget.admit(compact(&child).len() + comma) {
            object.more = Some(total - i);
            return Admitted::Cut(to_line(&object));
        }
        object.children.push(child);
    }
    Admitted::Complete(to_line(&object))
}

/// Removes every `uses` list from `object`: edges go before any entry when the budget is short.
fn drop_uses(object: &mut Directory<'_>) {
    object.uses.clear();
    for child in &mut object.children {
        if let Kind::Directory { uses, .. } = &mut child.kind {
            uses.clear();
        }
    }
}

/// Returns `paths` as lossy UTF-8 strings.
fn paths(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

/// Returns the `view` key and the child objects for `body`, one per text line.
fn children(body: &Body, width: usize) -> (Option<&'static str>, Vec<Child>) {
    let entry = |name: &OsStr, kind: Kind| Child {
        name: String::from_utf8_lossy(name.as_encoded_bytes()).into_owned(),
        importers: None,
        kind,
    };
    match body {
        Body::Children(children) => (
            None,
            children
                .iter()
                .map(|c| entry(&c.name, self::kind(&c.kind, width)))
                .collect(),
        ),
        Body::Files(files) => (
            Some("files"),
            files
                .iter()
                .map(|c| Child {
                    importers: c.importers,
                    ..entry(&c.name, self::kind(&c.kind, width))
                })
                .collect(),
        ),
        Body::Groups(groups) => (
            Some("groups"),
            groups
                .iter()
                .map(|g| {
                    let t = g.totals;
                    if g.direct {
                        let kind = Kind::Direct {
                            files: t.files,
                            lines: t.lines,
                            bytes: t.bytes,
                            unreadable: t.unreadable,
                        };
                        entry(&g.label(), kind)
                    } else {
                        let kind = ChildKind::Dir {
                            totals: t,
                            purpose: None,
                            uses: Vec::new(),
                        };
                        entry(&g.path, self::kind(&kind, width))
                    }
                })
                .collect(),
        ),
    }
}

fn kind(kind: &ChildKind, width: usize) -> Kind {
    match kind {
        ChildKind::Dir {
            totals: t,
            purpose,
            uses,
        } => {
            let (package, packages) = match purpose {
                Some(Purpose::Package(package)) => (Some(package), None),
                Some(Purpose::Packages(n)) => (None, Some(*n)),
                None => (None, None),
            };
            let (description, package) = described(package, width);
            Kind::Directory {
                files: t.files,
                lines: t.lines,
                bytes: t.bytes,
                unreadable: t.unreadable,
                description,
                package,
                packages,
                uses: paths(uses),
            }
        }
        ChildKind::Text { count, hint } => Kind::File {
            lines: count.lines(),
            bytes: count.bytes(),
            hint: hint
                .as_deref()
                .map(|h| cut(String::from_utf8_lossy(h).into_owned(), width)),
        },
        ChildKind::Binary { bytes } => Kind::Binary { bytes: *bytes },
        ChildKind::Unreadable => Kind::Unreadable,
    }
}

/// Returns the `description` and `package` values of `package`, each cut to `width`.
fn described(package: Option<&Package>, width: usize) -> (Option<String>, Option<String>) {
    let Some(package) = package else {
        return (None, None);
    };
    (
        Some(cut(package.description.clone(), width)),
        package.name.clone().map(|name| cut(name, width)),
    )
}

/// Returns `value` as one line of compact JSON ending in `\n`.
fn to_line(value: &impl Serialize) -> String {
    let mut line = compact(value);
    line.push('\n');
    line
}

/// Returns `value` as compact JSON with every control character escaped.
///
/// `serde_json` leaves DEL and the C1 range raw, and C1 holds CSI (U+009B). Compact output
/// holds only ASCII punctuation, digits and literals outside strings, so any control character
/// left is inside a string, where `\uXXXX` is a valid escape.
fn compact(value: &impl Serialize) -> String {
    #[expect(
        clippy::expect_used,
        reason = "cannot fail: the view structs derive Serialize over strings, integers, Option and Vec"
    )]
    let json = serde_json::to_string(value)
        .expect("derived Serialize with string keys never fails to serialize");
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_control() {
            _ = write!(out, "\\u{:04x}", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests;
