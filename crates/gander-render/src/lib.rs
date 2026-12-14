//! Every user-facing summary string, built from counts and samples.
//!
//! Owns the text layouts, the [`json`] objects, [`escape`] and the `--max-output` [`Budget`].
//! Analysis crates return data and never build text; this crate turns that data into text
//! and does no IO. It sits on `gander-count`, `gander-detect`, `gander-summary` and
//! `gander-tree`; `gander-cli` sits above it.
#![forbid(unsafe_code)]

mod budget;
pub mod json;
mod outline;

pub use budget::Budget;

/// Rows a file's outline shows under a `--max-output` limit before it collapses methods, then
/// drops private definitions, then cuts the rest.
pub const OUTLINE_ROWS: usize = 30;
use gander_count::Count;
use gander_detect::{Delimited, Delimiter, Format};
use gander_summary::{Definition, Summary};
use gander_tree::{Body, ChildKind, Hidden, Listing, Package, Purpose, Totals};
use std::ffi::OsStr;
use std::path::PathBuf;

/// Renders a file summary: the [`header`] line, the `columns:` line of a table with a
/// header, then the first samples, the `doc:` line when the summary has one, the last
/// samples, and the outline when the summary has one, cut to `outline_rows` rows unless that
/// is `None`. Binary input is the header alone.
#[must_use]
pub fn summary(s: &Summary, width: usize, outline_rows: Option<usize>) -> String {
    let mut out = header(s);
    if s.format == Format::Binary {
        return out;
    }
    let pad = if let Some(names) = s.format.header() {
        out += &columns(names, width);
        "columns:".len()
    } else {
        "first:".len()
    };
    let samples = |out: &mut String, label: &str, lines: &[Vec<u8>]| {
        for (i, l) in lines.iter().enumerate() {
            let tag = if i == 0 { label } else { "" };
            *out += &format!("{tag:<pad$} {}\n", clean(l, width));
        }
    };
    samples(&mut out, "first:", &s.first);
    if let Some((no, text)) = &s.doc {
        out += &format!("{:<pad$} {no}: {}\n", "doc:", clean(text, width));
    }
    samples(&mut out, "last:", &s.last);
    out += &outline_block(&s.outline, width, outline_rows);
    out
}

/// Renders the `outline:` line and one row per shown definition: `START-END`, then its text
/// indented by depth and cut so a method count after it stays whole, then `… +N more` when
/// the cap left rows out. The first line of an outline the cap changed ends in
/// `(--max-output)`, the flag that lifts it. Returns nothing for an empty outline.
fn outline_block(definitions: &[Definition], width: usize, rows: Option<usize>) -> String {
    if definitions.is_empty() {
        return String::new();
    }
    let shown = outline::shown(definitions, rows);
    let noun = if shown.top == 1 {
        "definition"
    } else {
        "definitions"
    };
    let mut out = format!("outline: {} top-level {noun}", fmt_count(shown.top as u64));
    if shown.view != outline::View::All && shown.methods > 0 {
        out += ", methods counted";
    }
    if shown.view == outline::View::Public {
        out += &format!(
            ", public only, {} private not shown",
            fmt_count(shown.private as u64)
        );
    }
    if shown.view != outline::View::All || shown.more > 0 {
        out += " (--max-output)";
    }
    out.push('\n');
    let ranges: Vec<String> = shown
        .rows
        .iter()
        .map(|(d, _)| format!("{}-{}", d.line, d.end))
        .collect();
    let pad = ranges.iter().map(String::len).max().unwrap_or(0);
    for ((definition, methods), range) in shown.rows.iter().zip(&ranges) {
        let indent = "  ".repeat(usize::from(definition.depth));
        let prefix = format!("  {range:<pad$}  {indent}");
        let suffix = match methods {
            0 => String::new(),
            1 => " · 1 method".to_owned(),
            n => format!(" · {} methods", fmt_count(*n as u64)),
        };
        let room = width.saturating_sub(prefix.chars().count() + suffix.chars().count());
        out += &format!("{prefix}{}{suffix}\n", clean(&definition.text, room));
    }
    if shown.more > 0 {
        out += &format!("  … +{} more\n", fmt_count(shown.more as u64));
    }
    out
}

/// Returns the first line of a file summary: the source, line count and size, ending in the
/// format label, or the source, size and `binary` for binary input.
#[must_use]
pub fn header(s: &Summary) -> String {
    let source = clean(s.source.as_bytes(), usize::MAX);
    let size = fmt_size(s.count.bytes());
    if s.format == Format::Binary {
        return format!("{source} · {size} · binary\n");
    }
    let lines = s.count.lines();
    let mut out = format!(
        "{source} · {} {} · {size}",
        fmt_count(lines),
        line_noun(lines)
    );
    if let Some(label) = label(&s.format) {
        out += " · ";
        out += &label;
    }
    out.push('\n');
    out
}

/// Returns the header label for `format`, or `None` for plain text.
fn label(format: &Format) -> Option<String> {
    let label = match format {
        Format::Text => return None,
        Format::Binary => "binary",
        Format::Json => "JSON",
        Format::JsonLines => "JSON Lines",
        Format::Delimited(Delimited { delimiter, header }) => {
            let header = if header.is_some() {
                "with header"
            } else {
                "no header"
            };
            let name = match delimiter {
                Delimiter::Tab => return Some(format!("TSV ({header})")),
                Delimiter::Comma => "comma",
                Delimiter::Semicolon => "semicolon",
                Delimiter::Pipe => "pipe",
            };
            return Some(format!("CSV ({name}-delimited, {header})"));
        }
        Format::Logfmt => "logfmt",
        Format::Yaml => "YAML",
        Format::Xml => "XML",
        Format::AccessLog => "access log",
        Format::Syslog => "syslog",
        Format::Columnar => "columnar",
    };
    Some(label.to_owned())
}

/// Returns the `columns:` line naming `names`.
///
/// Names are kept whole and added in order while the line, with the ` … +K more` it then
/// needs, fits `width`; the first that does not fit stops the list.
fn columns(names: &[Vec<u8>], width: usize) -> String {
    let mut line = "columns:".to_owned();
    let mut shown = 0;
    for (i, name) in names.iter().enumerate() {
        let name = escape(name);
        let sep = if i == 0 { " " } else { ", " };
        let suffix = more(names.len() - i - 1);
        let len = [line.as_str(), sep, &name, &suffix]
            .iter()
            .map(|s| s.chars().count())
            .sum::<usize>();
        if len > width {
            break;
        }
        line += sep;
        line += &name;
        shown += 1;
    }
    line += &more(names.len() - shown);
    let mut line = cut(line, width);
    line.push('\n');
    line
}

/// Returns ` … +K more` for `k` names left out, or nothing when none are.
fn more(k: usize) -> String {
    if k == 0 {
        String::new()
    } else {
        format!(" … +{} more", fmt_count(k as u64))
    }
}

/// Renders the passthrough summary line, `[label] N lines · SIZE`, or `[label] 0 lines`
/// for empty input.
#[must_use]
pub fn passthrough(label: &str, count: Count) -> String {
    let label = clean(label.as_bytes(), usize::MAX);
    if count.bytes() == 0 {
        return format!("[{label}] 0 lines\n");
    }
    let lines = count.lines();
    format!(
        "[{label}] {} {} · {}\n",
        fmt_count(lines),
        line_noun(lines),
        fmt_size(count.bytes())
    )
}

/// Renders the summary line for a passthrough cut short by a closed stdout,
/// `[label] ≥ N lines · partial: downstream closed early`, where N is a lower bound.
#[must_use]
pub fn partial(label: &str, count: Count) -> String {
    let lines = count.lines();
    format!(
        "[{}] ≥ {} {} · partial: downstream closed early\n",
        clean(label.as_bytes(), usize::MAX),
        fmt_count(lines),
        line_noun(lines)
    )
}

/// Renders the `-l` status line, `[label] N lines · R lines/s · last: LINE`, cut to `width`
/// characters and with no line ending. The `last:` part is left out when `last` is `None`.
///
/// Tabs are escaped too, unlike in samples: the line is redrawn in place on a terminal, where
/// a tab would widen it past `width`.
#[must_use]
pub fn live(label: &str, count: Count, rate: u64, last: Option<&[u8]>, width: usize) -> String {
    let lines = count.lines();
    let mut s = format!(
        "[{}] {} {} · {} lines/s",
        escape_tabs(label.as_bytes()),
        fmt_count(lines),
        line_noun(lines),
        fmt_count(rate)
    );
    if let Some(line) = last {
        s += " · last: ";
        s += &escape_tabs(line);
    }
    cut(s, width)
}

fn escape_tabs(raw: &[u8]) -> String {
    escape(raw).replace('\t', "\\t")
}

/// Renders the notice written in place of summaries that exceed `--max-output`.
#[must_use]
pub fn skipped(inputs: usize) -> String {
    let noun = if inputs == 1 { "input" } else { "inputs" };
    format!("… skipped {inputs} {noun} (--max-output)\n")
}

/// A summary as admitted by the `--max-output` budget.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[must_use = "an admitted summary was charged to the budget and must be written"]
pub enum Admitted {
    /// The summary did not fit, so none of it may be written.
    Skipped,
    /// Every line fit.
    Complete(String),
    /// The budget ran out inside this summary, so no later summary may be written.
    Cut(String),
}

/// Renders a directory summary: a header with tree totals, preceded by the `--glob` patterns
/// in `glob` when given, the `about:` line when the argument has a package, one line per body
/// entry, each cut to `width`, then the hidden entries footer, admitting each line against
/// `budget`. A package that uses other packages of the repository gets a `→` line below its
/// own, when every line of the listing fits `budget` with them; otherwise none gets one.
///
/// The footer is written even when it does not fit, so a cut listing still says what it hid.
pub fn directory(
    listing: &Listing,
    glob: Option<&[String]>,
    width: usize,
    budget: &mut Budget,
) -> Admitted {
    let mut out = directory_title(listing, glob);
    if !budget.admit(out.len()) {
        return Admitted::Skipped;
    }
    let rows = rows(&listing.body);
    let pad = rows
        .iter()
        .map(|(n, ..)| n.chars().count())
        .max()
        .unwrap_or(0);
    let footer = hidden_footer(listing.hidden, &listing.hidden_names, width);
    let about = listing.about.as_ref().map(|about| {
        let base_name = listing.base_name.as_deref().unwrap_or_default();
        let line = cut(format!("  about: {}", described(about, base_name)), width) + "\n";
        (line, uses_line(&listing.uses, "  about: ".len(), width))
    });
    let lines: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|(name, fields, uses)| {
            let line = cut(format!("  {name:<pad$}  {fields}"), width) + "\n";
            (line, uses_line(uses, pad + 4, width))
        })
        .collect();
    let with_uses: usize = about
        .iter()
        .chain(&lines)
        .map(|(line, uses)| line.len() + uses.as_ref().map_or(0, String::len))
        .sum::<usize>()
        + footer.as_ref().map_or(0, String::len);
    let show_uses = budget.fits(with_uses);
    let with_uses = |(line, uses): &(String, Option<String>)| match uses {
        Some(uses) if show_uses => format!("{line}{uses}"),
        _ => line.clone(),
    };
    if let Some(about) = &about {
        let lines = with_uses(about);
        if !budget.admit(lines.len()) {
            return more_cut(out, rows.len(), footer);
        }
        out += &lines;
    }
    for (i, row) in lines.iter().enumerate() {
        let lines = with_uses(row);
        if !budget.admit(lines.len()) {
            return more_cut(out, rows.len() - i, footer);
        }
        out += &lines;
    }
    end_with_footer(out, footer, budget)
}

/// Returns the `→` line naming `uses`, indented by `indent` spaces, or `None` when there are
/// none.
///
/// Names are kept whole and added in order while the line, with the ` +K` it then needs, fits
/// `width`; the first that does not fit stops the list.
fn uses_line(uses: &[PathBuf], indent: usize, width: usize) -> Option<String> {
    if uses.is_empty() {
        return None;
    }
    let mut line = format!("{:indent$}→", "");
    let mut shown = 0;
    for (i, path) in uses.iter().enumerate() {
        let name = escape(path.as_os_str().as_encoded_bytes());
        let rest = uses.len() - i - 1;
        let suffix = if rest == 0 {
            String::new()
        } else {
            format!(" +{}", fmt_count(rest as u64))
        };
        if line.chars().count() + 1 + name.chars().count() + suffix.chars().count() > width {
            break;
        }
        line.push(' ');
        line += &name;
        shown += 1;
    }
    if shown < uses.len() {
        line += &format!(" +{}", fmt_count((uses.len() - shown) as u64));
    }
    let mut line = cut(line, width);
    line.push('\n');
    Some(line)
}

/// Ends a listing the budget cut with the notice counting the `more` rows left out, then
/// `footer`.
fn more_cut(mut out: String, more: usize, footer: Option<String>) -> Admitted {
    out += &format!("  … +{} more (--max-output)\n", fmt_count(more as u64));
    out += footer.as_deref().unwrap_or_default();
    Admitted::Cut(out)
}

/// Renders the totals of a directory summary: its header, with the `--glob` patterns in
/// `glob` when given, then the hidden entries footer, admitting each line against `budget`
/// under the rules of [`directory`].
pub fn directory_header(
    listing: &Listing,
    glob: Option<&[String]>,
    width: usize,
    budget: &mut Budget,
) -> Admitted {
    let out = directory_title(listing, glob);
    if !budget.admit(out.len()) {
        return Admitted::Skipped;
    }
    let footer = hidden_footer(listing.hidden, &listing.hidden_names, width);
    end_with_footer(out, footer, budget)
}

/// Returns the header line of a directory summary.
fn directory_title(listing: &Listing, glob: Option<&[String]>) -> String {
    let name = clean(listing.name.as_bytes(), usize::MAX);
    let slash = if name.ends_with('/') { "" } else { "/" };
    let mut out = format!("{name}{slash} · ");
    if let Some(patterns) = glob {
        let patterns: Vec<String> = patterns.iter().map(|p| escape(p.as_bytes())).collect();
        out += &patterns.join(" ");
        out += " · ";
    }
    out += &totals(listing.totals);
    out.push('\n');
    out
}

/// Appends `footer` to the admitted `out`, writing it even when it does not fit.
fn end_with_footer(mut out: String, footer: Option<String>, budget: &mut Budget) -> Admitted {
    let Some(footer) = footer else {
        return Admitted::Complete(out);
    };
    let fits = budget.admit(footer.len());
    out += &footer;
    if fits {
        Admitted::Complete(out)
    } else {
        Admitted::Cut(out)
    }
}

/// Returns the name, the fields and the packages used of each line of `body`.
fn rows(body: &Body) -> Vec<(String, String, &[PathBuf])> {
    match body {
        Body::Children(children) => children
            .iter()
            .map(|c| {
                let (dir, uses) = match &c.kind {
                    ChildKind::Dir { uses, .. } => (true, uses.as_slice()),
                    _ => (false, [].as_slice()),
                };
                (entry_name(&c.name, dir), fields(&c.name, &c.kind), uses)
            })
            .collect(),
        Body::Files(files) => files
            .iter()
            .map(|c| {
                let mut fields = fields(&c.name, &c.kind);
                if let Some(n) = c.importers {
                    fields = format!("← {} · {fields}", fmt_count(n));
                }
                let dir = matches!(c.kind, ChildKind::Dir { .. });
                (entry_name(&c.name, dir), fields, [].as_slice())
            })
            .collect(),
        Body::Groups(groups) => groups
            .iter()
            .map(|g| {
                (
                    entry_name(&g.label(), false),
                    totals(g.totals),
                    [].as_slice(),
                )
            })
            .collect(),
    }
}

/// Returns the footer line counting `n` hidden entries and naming the direct ones in `names`,
/// or `None` when there are none.
///
/// Names are kept whole and added in order while the line, with the `+K` it then needs, fits
/// `width`; the first that does not fit stops the list, so a shorter later name never jumps it.
fn hidden_footer(n: u64, names: &[Hidden], width: usize) -> Option<String> {
    if n == 0 {
        return None;
    }
    let mut line = format!("  … {} hidden", fmt_count(n));
    if names.is_empty() {
        line += " below";
    } else {
        line.push(':');
        let mut shown = 0;
        for hidden in names {
            let name = entry_name(&hidden.name, hidden.dir);
            let sep = if shown == 0 { " " } else { "  " };
            let rest = n.saturating_sub(shown + 1);
            let suffix = if rest == 0 {
                String::new()
            } else {
                format!("  +{}", fmt_count(rest))
            };
            let len = [line.as_str(), sep, &name, &suffix]
                .iter()
                .map(|s| s.chars().count())
                .sum::<usize>();
            if len > width {
                break;
            }
            line += sep;
            line += &name;
            shown += 1;
        }
        let rest = n.saturating_sub(shown);
        if rest > 0 {
            line += if shown == 0 { " +" } else { "  +" };
            line += &fmt_count(rest);
        }
    }
    let mut line = cut(line, width);
    line.push('\n');
    Some(line)
}

/// Returns `name` escaped for display, with a trailing `/` when it is a directory.
fn entry_name(name: &OsStr, dir: bool) -> String {
    let mut s = escape(name.as_encoded_bytes());
    if dir {
        s.push('/');
    }
    s
}

fn totals(t: Totals) -> String {
    let files = if t.files == 1 { "file" } else { "files" };
    let mut s = format!(
        "{} {files} · {} {} · {}",
        fmt_count(t.files),
        fmt_count(t.lines),
        line_noun(t.lines),
        fmt_size(t.bytes)
    );
    if t.unreadable > 0 {
        s += &format!(" · {} unreadable", fmt_count(t.unreadable));
    }
    s
}

/// Returns the fields after the name of the entry `name`.
fn fields(name: &OsStr, kind: &ChildKind) -> String {
    match kind {
        ChildKind::Dir {
            totals: t, purpose, ..
        } => {
            let mut s = totals(*t);
            match purpose {
                Some(Purpose::Package(package)) => {
                    s += " · ";
                    s += &described(package, &name.to_string_lossy());
                }
                Some(Purpose::Packages(n)) => {
                    let noun = if *n == 1 { "package" } else { "packages" };
                    s += &format!(" · {} {noun}", fmt_count(*n));
                }
                None => {}
            }
            s
        }
        ChildKind::Text { count, hint } => {
            let lines = count.lines();
            let mut s = format!(
                "{} {} · {}",
                fmt_count(lines),
                line_noun(lines),
                fmt_size(count.bytes())
            );
            if let Some(hint) = hint {
                s += " · ";
                s += &escape(hint);
            }
            s
        }
        ChildKind::Binary { bytes } => format!("{} · binary", fmt_size(*bytes)),
        ChildKind::Unreadable => "unreadable".to_owned(),
    }
}

/// Returns `package`'s description escaped, prefixed with `NAME: ` when its name is not
/// `dir_name`.
fn described(package: &Package, dir_name: &str) -> String {
    let text = match &package.name {
        Some(name) if !same_name(name, dir_name) => format!("{name}: {}", package.description),
        _ => package.description.clone(),
    };
    escape(text.as_bytes())
}

/// Returns whether a package name and a directory name match, ignoring ASCII case and treating
/// `-`, `_` and `.` as equal.
fn same_name(a: &str, b: &str) -> bool {
    let fold = |c: char| match c {
        '_' | '.' => '-',
        c => c.to_ascii_lowercase(),
    };
    a.chars().map(fold).eq(b.chars().map(fold))
}

fn line_noun(n: u64) -> &'static str {
    if n == 1 { "line" } else { "lines" }
}

/// Escapes control characters so raw bytes never reach the terminal, then cuts
/// to `width` characters.
fn clean(raw: &[u8], width: usize) -> String {
    cut(escape(raw), width)
}

/// Returns `raw` as lossy UTF-8 with every control character but tab escaped, so raw bytes
/// never reach the terminal.
///
/// # Examples
///
/// ```
/// use gander_render::escape;
///
/// assert_eq!(escape(b"a\x1b[0m\tb"), "a\\u{1b}[0m\tb");
/// ```
#[must_use]
pub fn escape(raw: &[u8]) -> String {
    let mut s = String::new();
    for c in String::from_utf8_lossy(raw).chars() {
        if c.is_control() && c != '\t' {
            s.extend(c.escape_default());
        } else {
            s.push(c);
        }
    }
    s
}

/// Cuts `s` to `width` characters, the last kept one replaced by `…`.
fn cut(mut s: String, width: usize) -> String {
    if s.chars().count() > width {
        let cut = s
            .char_indices()
            .nth(width.saturating_sub(1))
            .map_or(s.len(), |(i, _)| i);
        s.truncate(cut);
        s.push('…');
    }
    s
}

fn fmt_count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn fmt_size(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if b < 1024 {
        return format!("{b} B");
    }
    let (mut v, mut u) = (b as f64, 0);
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if v < 10.0 {
        format!("{v:.1} {}", UNITS[u])
    } else {
        format!("{v:.0} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests;
