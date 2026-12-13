//! The first meaningful line of a source file: the line that says what the file is, chosen by
//! its extension from its first [`WINDOW`] bytes.

use gander_detect::{BOM, WINDOW};

/// Where the chosen line came from, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A generated-file marker in a leading comment.
    Generated,
    /// A module doc: `//!`, a docstring, or a comment before the first import or code line.
    Doc,
    /// In Go, the comment attached to the first declaration after the imports.
    ItemDoc,
    /// The first line that is not a comment, import, attribute or directive.
    Code,
    /// The first import-like line, when the head holds nothing better.
    Import,
    /// The first non-blank line, for files no language rule covers or finds a line in.
    Raw,
}

/// The line [`meaningful_line`] chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line<'a> {
    /// Which rule chose the line.
    pub kind: Kind,
    /// The 1-based line number.
    pub number: usize,
    /// The line without its surrounding whitespace, or a comment or docstring body line without
    /// its leading marks when the opener stood alone.
    pub text: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Rust,
    Python,
    Other,
}

struct Lang {
    family: Family,
    line_comment: &'static [u8],
    block_comments: bool,
    imports: &'static [&'static [u8]],
    skips: &'static [&'static [u8]],
    /// How a comment that documents the item below it opens, where such comments name the item.
    item_docs: &'static [&'static [u8]],
    /// Whether the comment touching the first import-like line (Go's `package`) is the doc.
    package_doc: bool,
}

const RUST: Lang = Lang {
    family: Family::Rust,
    line_comment: b"//",
    block_comments: true,
    imports: &[b"use ", b"extern crate "],
    skips: &[b"#[", b"#!["],
    item_docs: &[],
    package_doc: false,
};
const JS: Lang = Lang {
    family: Family::Other,
    line_comment: b"//",
    block_comments: true,
    imports: &[
        b"import ",
        b"import{",
        b"import'",
        b"import\"",
        b"export *",
        b"export {",
        b"export type {",
        b"require(",
    ],
    skips: &[b"'use ", b"\"use "],
    item_docs: &[],
    package_doc: false,
};
const GO: Lang = Lang {
    family: Family::Other,
    line_comment: b"//",
    block_comments: true,
    imports: &[b"package ", b"import "],
    skips: &[],
    item_docs: &[b"//", b"/*"],
    package_doc: true,
};
const PYTHON: Lang = Lang {
    family: Family::Python,
    line_comment: b"#",
    block_comments: false,
    imports: &[b"import ", b"from "],
    skips: &[
        b"@",
        b"try:",
        b"except",
        b"else:",
        b"finally:",
        b"if TYPE_CHECKING",
        b"if typing.TYPE_CHECKING",
    ],
    item_docs: &[],
    package_doc: false,
};
const SHELL: Lang = Lang {
    family: Family::Other,
    line_comment: b"#",
    block_comments: false,
    imports: &[b"source ", b". "],
    skips: &[b"set "],
    item_docs: &[],
    package_doc: false,
};

/// Returns the line that best says what a file is, judged from the first [`WINDOW`] bytes of
/// `head` and the file's extension `ext` (without the dot, matched case-sensitively). Files no
/// language rule covers get their first non-blank line. Returns `None` for a blank head.
///
/// # Examples
///
/// ```
/// use gander_code::{Kind, meaningful_line};
///
/// let line = meaningful_line("rs", b"// Copyright X\n\n//! Walks the tree.\nuse std::fs;\n");
/// assert_eq!(line.map(|l| (l.kind, l.number, l.text)), Some((Kind::Doc, 3, &b"//! Walks the tree."[..])));
/// ```
#[must_use]
pub fn meaningful_line<'a>(ext: &str, head: &'a [u8]) -> Option<Line<'a>> {
    let head = &head[..head.len().min(WINDOW)];
    let head = head.strip_prefix(BOM).unwrap_or(head);
    let found = match ext {
        "rs" => scan(head, &RUST),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" => scan(head, &JS),
        "go" => scan(head, &GO),
        "py" | "pyi" => scan(head, &PYTHON),
        "sh" | "bash" | "zsh" => scan(head, &SHELL),
        "md" | "markdown" | "mdx" => markdown(head),
        "html" | "htm" => html_title(head),
        _ => None,
    };
    found.or_else(|| {
        numbered(head)
            .find(|(_, line)| !line.is_empty())
            .map(|(number, text)| Line {
                kind: Kind::Raw,
                number,
                text,
            })
    })
}

fn numbered(head: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    head.split(|&b| b == b'\n')
        .enumerate()
        .map(|(i, line)| (i + 1, line.trim_ascii()))
}

type Found<'a> = Option<(usize, &'a [u8])>;

/// A run of comment lines not broken by a blank line, a statement or a change of comment kind.
#[derive(Default)]
struct Segment<'a> {
    /// The line that would be the doc if the segment ends before the first import.
    candidate: Found<'a>,
    len: usize,
    license: bool,
    inner: bool,
    item: bool,
}

#[derive(Default)]
struct Scan<'a> {
    generated: Found<'a>,
    doc: Found<'a>,
    item_doc: Found<'a>,
    code: Found<'a>,
    import: Found<'a>,
    segment: Segment<'a>,
    doc_inner: bool,
    comment_lines: usize,
}

impl<'a> Scan<'a> {
    /// Ends a comment segment: before the first import its candidate is the module doc.
    fn close(&mut self, before_imports: bool) {
        if before_imports && self.doc.is_none() {
            self.doc = self.segment.candidate.take();
        }
    }

    /// Closes the segment and starts the next one, keeping a candidate the doc did not take.
    fn split(&mut self) {
        self.close(self.import.is_none());
        (self.segment.len, self.segment.license) = (0, false);
    }

    /// Closes the segment and drops its candidate.
    fn reset(&mut self) {
        self.split();
        self.segment.candidate = None;
    }

    fn comment(&mut self, lang: &Lang, no: usize, line: &'a [u8], inner: bool, text: &'a [u8]) {
        let opens_block = lang.family != Family::Python && line.starts_with(b"/*");
        if self.segment.len > 0 && (inner != self.segment.inner || opens_block) {
            self.split();
        }
        self.segment.inner = inner;
        if self.segment.len == 0 {
            self.segment.item = lang.item_docs.iter().any(|m| line.starts_with(m));
        }
        if self.segment.len < 6 && is_license(text) {
            self.segment.license = true;
            // An inner doc that opens with a sentence and then names its license keeps the sentence.
            if !inner {
                self.segment.candidate = None;
            }
        }
        if inner && !self.doc_inner {
            (self.doc, self.doc_inner) = (None, true);
        }
        if self.generated.is_none() && self.comment_lines < 5 && is_generated(text) {
            self.generated = Some((no, line));
        }
        if !self.segment.license
            && self.segment.candidate.is_none()
            && is_prose(text)
            && !is_directive(text)
            && (inner || !text.starts_with(b"http"))
        {
            // A body line under a lone opener shows without its `*`.
            let shown = if line.starts_with(b"*") { text } else { line };
            self.segment.candidate = Some((no, shown));
        }
        self.segment.len += 1;
        self.comment_lines += 1;
    }

    fn best(self) -> Option<Line<'a>> {
        [
            (Kind::Generated, self.generated),
            (Kind::Doc, self.doc),
            (Kind::ItemDoc, self.item_doc),
            (Kind::Code, self.code),
            (Kind::Import, self.import),
        ]
        .into_iter()
        .find_map(|(kind, found)| found.map(|(number, text)| Line { kind, number, text }))
    }
}

/// Returns whether `line` is a comment line, with whether it is a Rust inner doc and its text
/// without the comment marks. `in_block` carries an open block comment across lines.
fn comment<'a>(lang: &Lang, line: &'a [u8], in_block: &mut bool) -> Option<(bool, &'a [u8])> {
    if *in_block {
        *in_block = !contains(line, b"*/");
        Some((false, strip_block(line)))
    } else if lang.block_comments && line.starts_with(b"/*") {
        *in_block = !contains(line, b"*/");
        Some((line.starts_with(b"/*!"), strip_block(&line[2..])))
    } else if line.starts_with(lang.line_comment) && !lang.skips.iter().any(|s| line.starts_with(s))
    {
        let rest = &line[lang.line_comment.len()..];
        let inner = lang.family == Family::Rust && rest.starts_with(b"!");
        Some((inner, trim_marks(rest, b"/!#")))
    } else {
        None
    }
}

fn scan<'a>(head: &'a [u8], lang: &Lang) -> Option<Line<'a>> {
    let python = lang.family == Family::Python;
    let mut scan = Scan::default();
    let mut in_block = false;
    let mut depth = 0i32;
    let mut lines = head
        .split(|&b| b == b'\n')
        .enumerate()
        .map(|(i, l)| (i + 1, l));
    while let Some((no, raw)) = lines.next() {
        let line = raw.trim_ascii();
        if no == 1 && line.starts_with(b"#!") && !line.starts_with(b"#![") {
            continue;
        }
        if depth > 0 {
            depth += brackets(line);
            continue;
        }
        if let Some((inner, text)) = comment(lang, line, &mut in_block) {
            if python && raw.first().is_some_and(u8::is_ascii_whitespace) {
                continue;
            }
            scan.comment(lang, no, line, inner, text);
            // A block comment is its own segment, so a license block never swallows what follows.
            if lang.block_comments && !in_block && contains(line, b"*/") {
                scan.split();
            }
            continue;
        }
        if line.is_empty() {
            scan.reset();
            continue;
        }
        if python && raw[0].is_ascii_whitespace() {
            continue;
        }
        if python
            && scan.import.is_none()
            && let Some(found) = docstring(no, line, &mut lines)
        {
            scan.doc = found;
            scan.segment.candidate = None;
            if found.is_some() {
                break;
            }
            continue;
        }
        let stmt = if lang.family == Family::Rust {
            strip_visibility(line)
        } else {
            line
        };
        let is_import = lang.imports.iter().any(|p| stmt.starts_with(p))
            || (lang.family == Family::Rust && stmt.starts_with(b"mod ") && stmt.ends_with(b";"))
            || contains(line, b"= require(");
        if is_import {
            if lang.package_doc && scan.import.is_none() && scan.segment.candidate.is_some() {
                scan.doc = scan.segment.candidate;
            }
            scan.reset();
            scan.import.get_or_insert((no, line));
            depth = brackets(line).max(0);
        } else if lang.skips.iter().any(|s| line.starts_with(s)) {
            depth = brackets(line).max(0);
        } else {
            scan.close(scan.import.is_none());
            scan.item_doc = scan.segment.candidate.filter(|_| scan.segment.item);
            scan.code = Some((no, line));
            break;
        }
    }
    scan.close(scan.import.is_none() && scan.code.is_none());
    scan.best()
}

/// Reads a string literal standing as the first statement. Returns `None` when `line` is not
/// one, and `Some(None)` for an empty docstring.
fn docstring<'a>(
    no: usize,
    line: &'a [u8],
    rest: &mut impl Iterator<Item = (usize, &'a [u8])>,
) -> Option<Found<'a>> {
    let body = line
        .strip_prefix(b"r")
        .or_else(|| line.strip_prefix(b"R"))
        .or_else(|| line.strip_prefix(b"u"))
        .unwrap_or(line);
    let quote = [&b"\"\"\""[..], b"'''", b"\"", b"'"]
        .into_iter()
        .find(|q| body.starts_with(q))?;
    let text = body[quote.len()..].trim_ascii();
    if text.starts_with(quote) {
        return Some(None);
    }
    if !text.is_empty() && text != b"\\" {
        return Some(Some((no, line)));
    }
    Some(
        rest.map(|(no, l)| (no, l.trim_ascii()))
            .find(|(_, l)| !l.is_empty())
            .filter(|(_, l)| !l.starts_with(quote)),
    )
}

fn markdown(head: &[u8]) -> Option<Line<'_>> {
    let mut lines = numbered(head).peekable();
    if lines.peek().is_some_and(|(_, l)| *l == b"---") {
        lines.next();
        lines.by_ref().find(|(_, l)| *l == b"---");
    }
    let (mut first, mut in_script, mut in_fence, mut in_tag) = (None, false, false, false);
    for (number, line) in lines {
        if line.starts_with(b"<script") || line.starts_with(b"<style") {
            in_script = true;
        }
        if line.starts_with(b"```") {
            in_fence = !in_fence;
        }
        let skipped = in_script || in_fence || in_tag;
        // A tag left open carries on over the next lines.
        let opens = line.iter().filter(|&&b| b == b'<').count();
        let closes = line.iter().filter(|&&b| b == b'>').count();
        in_tag = if in_tag {
            closes <= opens
        } else {
            opens > closes
        };
        in_script &= !contains(line, b"</script>") && !contains(line, b"</style>");
        let text = strip_tags(line);
        if skipped || !is_prose(text) || text.starts_with(b"[![") || text.starts_with(b"![") {
            continue;
        }
        let found = Line {
            kind: Kind::Doc,
            number,
            text,
        };
        if text.starts_with(b"# ") {
            return Some(found);
        }
        first.get_or_insert(found);
    }
    first
}

/// Returns `line` without the HTML tags and comments at its ends.
fn strip_tags(mut line: &[u8]) -> &[u8] {
    while line.starts_with(b"<") {
        let Some(end) = line.iter().position(|&b| b == b'>') else {
            return b"";
        };
        line = line[end + 1..].trim_ascii_start();
    }
    while line.ends_with(b">") {
        let Some(start) = line.iter().rposition(|&b| b == b'<') else {
            break;
        };
        line = line[..start].trim_ascii_end();
    }
    line
}

fn html_title(head: &[u8]) -> Option<Line<'_>> {
    numbered(head).find_map(|(number, line)| {
        let start = find(line, b"<title>")? + b"<title>".len();
        let len = find(&line[start..], b"</title>")?;
        let text = line[start..start + len].trim_ascii();
        is_prose(text).then_some(Line {
            kind: Kind::Doc,
            number,
            text,
        })
    })
}

fn brackets(line: &[u8]) -> i32 {
    line.iter()
        .map(|b| match b {
            b'(' | b'[' | b'{' => 1,
            b')' | b']' | b'}' => -1,
            _ => 0,
        })
        .sum()
}

fn strip_block(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"*/").unwrap_or(line);
    trim_marks(line, b"*!")
}

fn trim_marks<'a>(mut text: &'a [u8], marks: &[u8]) -> &'a [u8] {
    while let [first, rest @ ..] = text
        && marks.contains(first)
    {
        text = rest;
    }
    text.trim_ascii()
}

fn strip_visibility(line: &[u8]) -> &[u8] {
    let Some(rest) = line.strip_prefix(b"pub") else {
        return line;
    };
    let rest = match rest.first() {
        Some(b'(') => rest
            .iter()
            .position(|&b| b == b')')
            .map_or(rest, |i| &rest[i + 1..]),
        _ => rest,
    };
    rest.trim_ascii_start()
}

/// Returns where `needle` first starts in `hay`, ignoring ASCII case.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    find(hay, needle).is_some()
}

fn starts_with_ci(text: &[u8], prefix: &[u8]) -> bool {
    text.len() >= prefix.len() && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn is_prose(text: &[u8]) -> bool {
    text.iter()
        .filter(|b| b.is_ascii_alphabetic() || **b >= 0x80)
        .count()
        >= 3
}

fn is_license(text: &[u8]) -> bool {
    [
        &b"copyright"[..],
        b"spdx-license",
        b"licensed under",
        b"all rights reserved",
        b"permission is hereby granted",
        b"@license",
        b"license, version",
        b"under the terms of",
        b"released under",
        b"license as",
        b"license that can be found",
        b"license. see",
        b"mit license",
        b"apache license",
        b"bsd-style license",
        b"warrant",
        b"obtain a copy of the license",
        b"governing permissions",
        b"free software",
        b"redistribution and use",
        b"gnu general",
        b"gnu lesser",
    ]
    .iter()
    .any(|w| contains(text, w))
}

fn is_generated(text: &[u8]) -> bool {
    [
        &b"do not edit"[..],
        b"@generated",
        b"code generated",
        b"autogenerated",
        b"auto-generated",
        b"automatically generated",
        b"this file is generated",
        b"this file was generated",
    ]
    .iter()
    .any(|w| contains(text, w))
        || starts_with_ci(text, b"generated by")
        || starts_with_ci(text, b"generated from")
}

/// Returns whether a comment's text speaks to a tool, not to a reader.
fn is_directive(text: &[u8]) -> bool {
    const OVERVIEW: [&[u8]; 6] = [
        b"@fileoverview ",
        b"@file ",
        b"@overview ",
        b"@description ",
        b"@module ",
        b"@summary ",
    ];
    if text.starts_with(b"@") {
        return !OVERVIEW.iter().any(|tag| starts_with_ci(text, tag));
    }
    [
        &b"eslint"[..],
        b"oxlint",
        b"prettier-",
        b"biome-",
        b"istanbul",
        b"c8 ",
        b"v8 ",
        b"global ",
        b"globals ",
        b"jshint",
        b"jslint",
        b"tslint:",
        b"deno-",
        b"#region",
        b"<reference",
        b"cspell:",
        b"spell-checker:",
        b"webpack",
        b"#__",
        b"go:",
        b"+build",
        b"nolint",
        b"lint:",
        b"#nosec",
        b"-*-",
        b"coding",
        b"type:",
        b"noqa",
        b"ruff:",
        b"pylint:",
        b"mypy:",
        b"flake8:",
        b"pyright:",
        b"isort:",
        b"fmt:",
        b"vim:",
        b"shellcheck",
        b"todo",
        b"fixme",
        b"TODO",
        b"FIXME",
        b"XXX",
        b"rustfmt",
        b"clippy",
    ]
    .iter()
    .any(|p| text.starts_with(p))
}

#[cfg(test)]
mod tests;
