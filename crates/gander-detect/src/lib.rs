//! Format detection: what an input holds, judged from its first [`WINDOW`] bytes only.
//!
//! The entry point is [`detect`]; [`is_binary`] serves callers that need only the binary
//! check, and [`meaningful_line`] picks the line that says what a source file is. Detection returns data and never text; the renderers choose labels and ids. This crate
//! does no IO, knows nothing of counting, walking or rendering, and depends only on `serde`
//! and `serde_json` to validate JSON. `gander-summary`, `gander-tree` and `gander-render` sit
//! above it.
#![forbid(unsafe_code)]

mod delimited;
mod document;
mod lang;
mod log;
mod table;

pub use lang::{Kind, Line, meaningful_line};

/// Bytes at the start of an input that detection and the binary check look at.
pub const WINDOW: usize = 8 * 1024;

const BOM: &[u8] = b"\xef\xbb\xbf";

/// What an input holds. `Text` is also the format of an input that was not detected.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Format {
    /// Plain text, or an input no rule matched.
    Text,
    /// Bytes holding a NUL within the first [`WINDOW`].
    Binary,
    /// One JSON document.
    Json,
    /// One JSON value per line.
    JsonLines,
    /// CSV, or TSV when the delimiter is a tab.
    Delimited(Delimited),
    /// `key=value` pairs per line.
    Logfmt,
    /// A YAML document.
    Yaml,
    /// An XML document.
    Xml,
    /// Access log lines in Common or Combined Log Format.
    AccessLog,
    /// BSD, RFC 3339 or RFC 5424 syslog lines.
    Syslog,
    /// Space-aligned columns, as `ls -l`, `ps` or `df` print them.
    Columnar,
}

impl Format {
    /// Returns the table this format holds, for CSV and TSV only.
    #[must_use]
    pub fn table(&self) -> Option<&Delimited> {
        match self {
            Self::Delimited(table) => Some(table),
            Self::Text
            | Self::Binary
            | Self::Json
            | Self::JsonLines
            | Self::Logfmt
            | Self::Yaml
            | Self::Xml
            | Self::AccessLog
            | Self::Syslog
            | Self::Columnar => None,
        }
    }

    /// Returns the column names of a table whose row 1 is a header.
    #[must_use]
    pub fn header(&self) -> Option<&[Vec<u8>]> {
        self.table()?.header.as_deref()
    }
}

/// A CSV or TSV table.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Delimited {
    /// The byte between fields.
    pub delimiter: Delimiter,
    /// The column names, unquoted and trimmed, when row 1 is a header.
    pub header: Option<Vec<Vec<u8>>>,
}

/// The byte between the fields of a [`Delimited`] table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Delimiter {
    /// `,`
    Comma,
    /// A tab, which makes the table TSV.
    Tab,
    /// `;`
    Semicolon,
    /// `|`
    Pipe,
}

impl Delimiter {
    /// Every candidate, in the order that breaks ties.
    const ALL: [Self; 4] = [Self::Comma, Self::Tab, Self::Semicolon, Self::Pipe];
}

impl From<Delimiter> for u8 {
    fn from(delimiter: Delimiter) -> Self {
        match delimiter {
            Delimiter::Comma => b',',
            Delimiter::Tab => b'\t',
            Delimiter::Semicolon => b';',
            Delimiter::Pipe => b'|',
        }
    }
}

/// Returns whether `head` holds a NUL byte, the binary signal `git` and `grep` use.
#[must_use]
pub fn is_binary(head: &[u8]) -> bool {
    head.contains(&0)
}

/// Returns the format of an input that starts with `head`, trying the rules from the most
/// specific to the most general. `whole` says `head` holds the entire input.
///
/// # Examples
///
/// ```
/// use gander_detect::{Format, detect};
///
/// assert_eq!(detect(b"{\"a\":1}\n", true), Format::Json);
/// assert_eq!(detect(b"a\0b", true), Format::Binary);
/// ```
#[must_use]
pub fn detect(head: &[u8], whole: bool) -> Format {
    let head = &head[..head.len().min(WINDOW)];
    if is_binary(head) {
        return Format::Binary;
    }
    let raw = head.strip_prefix(BOM).unwrap_or(head);
    if raw.trim_ascii().is_empty() {
        return Format::Text;
    }
    let text = complete(raw, whole);
    if document::is_json_lines(text) {
        Format::JsonLines
    } else if document::is_json(raw, whole) {
        Format::Json
    } else if document::is_xml(raw) {
        Format::Xml
    } else if log::is_access_log(text) {
        Format::AccessLog
    } else if log::is_syslog(text) {
        Format::Syslog
    } else if log::is_logfmt(text) {
        Format::Logfmt
    } else if document::is_yaml(text) {
        Format::Yaml
    } else if let Some(table) = delimited::detect(text) {
        Format::Delimited(table)
    } else if table::is_columnar(text) {
        Format::Columnar
    } else {
        Format::Text
    }
}

/// Returns `raw` without the line the window cut, unless it holds the whole input.
fn complete(raw: &[u8], whole: bool) -> &[u8] {
    if whole {
        return raw;
    }
    raw.iter()
        .rposition(|&b| b == b'\n')
        .map_or(&[], |end| &raw[..=end])
}

/// Returns the non-blank lines of `text`, without their `\r`.
fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|&b| b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
        .filter(|l| !l.trim_ascii().is_empty())
}

/// Returns whether `text` holds a non-blank line and every one matches `rule`.
fn every_line(text: &[u8], rule: impl FnMut(&[u8]) -> bool) -> bool {
    let mut lines = lines(text).peekable();
    lines.peek().is_some() && lines.all(rule)
}

/// Splits `s` at its first space into the token before it and the rest after it; without a
/// space the rest is empty.
fn split_space(s: &[u8]) -> (&[u8], &[u8]) {
    match s.iter().position(|&b| b == b' ') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, &[]),
    }
}

/// Returns whether `s` has the shape of `pattern`, where `#` is an ASCII digit, `_` a digit or
/// a space, `@` an ASCII letter, `+` a `+` or `-`, and any other byte stands for itself.
fn shape(s: &[u8], pattern: &[u8]) -> bool {
    s.len() == pattern.len()
        && s.iter().zip(pattern).all(|(&b, &p)| match p {
            b'#' => b.is_ascii_digit(),
            b'_' => b == b' ' || b.is_ascii_digit(),
            b'@' => b.is_ascii_alphabetic(),
            b'+' => matches!(b, b'+' | b'-'),
            _ => b == p,
        })
}

/// Returns the index of the first `"` in `s` that no backslash escapes.
fn quote_end(s: &[u8]) -> Option<usize> {
    let mut escaped = false;
    s.iter().position(|&b| {
        let end = !escaped && b == b'"';
        escaped = !escaped && b == b'\\';
        end
    })
}

#[cfg(test)]
mod tests;
