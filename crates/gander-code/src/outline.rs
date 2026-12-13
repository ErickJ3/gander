//! Definitions and their line ranges, read from a source file fed in chunks.
//!
//! The rules key on indentation, as formatters leave it: definitions start at column 0, and
//! methods one indent inside a class, `impl` or trait opened at column 0. Each definition stays
//! open until a line closes it (a `}` at its own indent, or for Python a line at or left of
//! it), so only the open ones are held, never the file.

use crate::Language;
use crate::scanner::{Scanner, Start};
use gander_detect::BOM;

/// Bytes of a line the rules read. A string or comment opened past this point is missed.
const LINE_CAP: usize = 64 * 1024;

/// Bytes of a definition's text kept, continuation lines included.
const TEXT_CAP: usize = 1024;

/// One definition: a top-level item or a method of a top-level container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// The 1-based line the definition starts on: its keyword's line, after any attribute,
    /// decorator or doc comment.
    pub line: usize,
    /// The 1-based last line of its body.
    pub end: usize,
    /// 0 for a top-level definition, 1 for a method inside a top-level container.
    pub depth: u8,
    /// Whether the definition is visible outside its module: `pub` in Rust, `export` in
    /// JS/TS, a capital in Go, no leading `_` in Python. A Rust `impl`, which has no
    /// visibility of its own, counts as public.
    pub public: bool,
    /// The definition's own line, trimmed, with the continuation lines of a signature whose
    /// brackets it leaves open joined to it, and without a trailing `{` or `:`. At most
    /// [`TEXT_CAP`] bytes.
    pub text: Vec<u8>,
}

/// Builds the outline of one source file fed in chunks.
///
/// # Examples
///
/// ```
/// use gander_code::{Language, Outline};
///
/// let mut outline = Outline::new(Language::Rust);
/// outline.feed(b"pub struct A;\n\nimpl A {\n    fn new() -> Self {\n        A\n    }\n}\n");
/// let rows: Vec<_> = outline
///     .finish()
///     .into_iter()
///     .map(|d| (d.line, d.end, d.depth, String::from_utf8(d.text).unwrap()))
///     .collect();
/// assert_eq!(rows, [
///     (1, 1, 0, "pub struct A;".to_owned()),
///     (3, 7, 0, "impl A".to_owned()),
///     (4, 6, 1, "fn new() -> Self".to_owned()),
/// ]);
/// ```
#[derive(Debug, Clone)]
pub struct Outline {
    language: Language,
    scanner: Scanner,
    number: usize,
    /// The line being assembled from chunks, cut at [`LINE_CAP`].
    partial: Vec<u8>,
    definitions: Vec<Definition>,
    /// Definitions waiting for their closing line, outermost first.
    open: Vec<Open>,
    /// The definition whose signature continues on the next lines.
    signature: Option<Signature>,
    /// The open top-level class, `impl` or trait, and the indent of its members.
    container: Option<Container>,
    /// Inside a Go `type (`, `const (` or `var (` group: its keyword and its specs' indent.
    group: Option<(&'static str, Option<usize>)>,
}

#[derive(Debug, Clone, Copy)]
struct Open {
    index: usize,
    indent: usize,
    /// The last line seen inside the definition.
    last: usize,
}

#[derive(Debug, Clone, Copy)]
struct Signature {
    index: usize,
    indent: usize,
    /// The `(` and `[` still open.
    brackets: i32,
}

#[derive(Debug, Clone, Copy)]
struct Container {
    index: usize,
    members: Option<usize>,
}

/// What a line means for the innermost open definition.
enum Verdict {
    Inside,
    /// The line is the definition's last.
    Closes,
    /// The definition ended on an earlier line.
    Ended,
}

/// A definition the rules recognized on one line.
struct Item {
    public: bool,
    container: bool,
}

impl Outline {
    /// Returns an empty outline of a file in `language`.
    #[must_use]
    pub fn new(language: Language) -> Self {
        Self {
            language,
            scanner: Scanner::new(language),
            number: 0,
            partial: Vec::new(),
            definitions: Vec::new(),
            open: Vec::new(),
            signature: None,
            container: None,
            group: None,
        }
    }

    /// Adds the next chunk of the file.
    pub fn feed(&mut self, mut chunk: &[u8]) {
        while let Some(at) = chunk.iter().position(|&b| b == b'\n') {
            self.push(&chunk[..at]);
            let line = std::mem::take(&mut self.partial);
            self.line(line.strip_suffix(b"\r").unwrap_or(&line));
            self.partial = line;
            self.partial.clear();
            chunk = &chunk[at + 1..];
        }
        self.push(chunk);
    }

    /// Returns every definition in the order they start. Definitions still open end on the
    /// last line seen inside them.
    #[must_use]
    pub fn finish(mut self) -> Vec<Definition> {
        if !self.partial.is_empty() {
            let line = std::mem::take(&mut self.partial);
            self.line(&line);
        }
        self.end_signature();
        for open in std::mem::take(&mut self.open) {
            self.definitions[open.index].end = open.last;
        }
        self.definitions
    }

    fn push(&mut self, bytes: &[u8]) {
        let room = LINE_CAP.saturating_sub(self.partial.len());
        self.partial
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
    }

    fn line(&mut self, raw: &[u8]) {
        self.number += 1;
        let raw = if self.number == 1 {
            raw.strip_prefix(BOM).unwrap_or(raw)
        } else {
            raw
        };
        let start = self.scanner.line(raw);
        let trimmed = raw.trim_ascii();
        if trimmed.is_empty() || start == Start::Comment || self.is_comment(trimmed) {
            return;
        }
        if start == Start::String {
            self.extend();
            return;
        }

        let indent = indent(raw);
        if let Some(signature) = self.signature {
            if indent > signature.indent || trimmed.starts_with(b")") || trimmed.starts_with(b"]") {
                self.continue_signature(trimmed);
                self.extend();
                return;
            }
            self.end_signature();
        }
        self.close(indent, trimmed);
        self.extend();
        if indent == 0 {
            self.group = None;
            self.top_level(utf8_prefix(trimmed));
        } else {
            self.nested(indent, trimmed);
        }
    }

    fn is_comment(&self, trimmed: &[u8]) -> bool {
        match self.language {
            Language::Python => trimmed.starts_with(b"#"),
            _ => trimmed.starts_with(b"//") || trimmed.starts_with(b"/*"),
        }
    }

    /// Marks the current line as seen inside every open definition.
    fn extend(&mut self) {
        for open in &mut self.open {
            open.last = self.number;
        }
    }

    /// Ends the open definitions this line closes, innermost first.
    fn close(&mut self, indent: usize, trimmed: &[u8]) {
        while let Some(&top) = self.open.last() {
            let verdict = self.verdict(top.indent, indent, trimmed);
            self.definitions[top.index].end = match verdict {
                Verdict::Inside => break,
                Verdict::Closes => self.number,
                Verdict::Ended => top.last,
            };
            self.open.pop();
            if self.container.is_some_and(|c| c.index == top.index) {
                self.container = None;
            }
            if matches!(verdict, Verdict::Closes) {
                break;
            }
        }
    }

    fn verdict(&self, open: usize, indent: usize, t: &[u8]) -> Verdict {
        if self.language == Language::Python {
            return if indent <= open && !t.starts_with(b")") && !t.starts_with(b"]") {
                Verdict::Ended
            } else {
                Verdict::Inside
            };
        }
        let label = t.strip_suffix(b":").is_some_and(|name| {
            !name.is_empty() && name.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_')
        });
        if indent > open || label {
            return Verdict::Inside;
        }
        if indent < open {
            return Verdict::Ended;
        }
        // A closer that opens the body, as in `} {` or `>(`, ends only the signature.
        match t[0] {
            b'}' | b')' | b']' | b'>' if t.ends_with(b"{") || t.ends_with(b"(") => Verdict::Inside,
            b'}' => Verdict::Closes,
            b')' | b']' | b'>' if t.ends_with(b";") => Verdict::Closes,
            b')' | b']' | b'>' | b'{' | b'.' | b'|' | b'&' | b'?' | b':' => Verdict::Inside,
            _ if t.starts_with(b"where") => Verdict::Inside,
            _ => Verdict::Ended,
        }
    }

    fn top_level(&mut self, text: &str) {
        if self.language == Language::Go {
            self.go_top_level(text);
            return;
        }
        let item = match self.language {
            Language::Rust => rust_item(text).map(|(kind, public)| Item {
                public: public || kind == "impl",
                container: matches!(kind, "impl" | "trait"),
            }),
            Language::Script => script_item(text).map(|(kind, public)| Item {
                public,
                container: kind == "class",
            }),
            Language::Python => python_def(text).map(|(kind, name)| Item {
                public: !name.starts_with('_'),
                container: kind == "class",
            }),
            Language::Go => None,
        };
        let Some(item) = item else {
            return;
        };
        let index = self.add(0, 0, item.public, text);
        self.container = (item.container && self.open.last().is_some_and(|o| o.index == index))
            .then_some(Container {
                index,
                members: None,
            });
    }

    fn nested(&mut self, indent: usize, trimmed: &[u8]) {
        if let Some((kind, specs)) = &mut self.group {
            if indent == *specs.get_or_insert(indent) {
                let kind = *kind;
                let text = utf8_prefix(trimmed);
                self.go_specs(indent, text, text, kind);
            }
            return;
        }
        let Some(container) = &mut self.container else {
            return;
        };
        if indent != *container.members.get_or_insert(indent) {
            return;
        }
        let text = utf8_prefix(trimmed);
        let public = match self.language {
            Language::Rust => rust_item(text)
                .filter(|(kind, _)| *kind == "fn")
                .map(|(_, public)| public),
            Language::Script => script_method(text)
                .map(|name| !(name.starts_with('#') || text.starts_with("private "))),
            Language::Python => python_def(text)
                .and_then(|(kind, name)| (kind == "fn").then(|| !name.starts_with('_'))),
            Language::Go => None,
        };
        if let Some(public) = public {
            self.add(1, indent, public, text);
        }
    }

    fn go_top_level(&mut self, text: &str) {
        if let Some(rest) = keyword(text, "func ") {
            let rest = match rest.strip_prefix('(') {
                Some(receiver) => receiver.split_once(") ").map_or("", |x| x.1),
                None => rest,
            };
            let name = ident(rest);
            if !name.is_empty() {
                self.add(0, 0, exported(name), text);
            }
            return;
        }
        for kind in ["type ", "const ", "var "] {
            let Some(rest) = keyword(text, kind) else {
                continue;
            };
            if rest.starts_with('(') {
                self.group = (!rest.contains(')')).then_some((kind, None));
            } else {
                self.go_specs(0, rest, text, kind);
            }
            return;
        }
    }

    /// Adds the names one Go `type`, `const` or `var` spec on a line reading `text` declares:
    /// `a, b = 1, 2` declares two.
    fn go_specs(&mut self, indent: usize, spec: &str, text: &str, kind: &str) {
        let mut rest = spec;
        let mut names = Vec::new();
        loop {
            let name = ident(rest);
            if name.is_empty() {
                return;
            }
            if name != "_" {
                names.push(name);
            }
            rest = &rest[name.len()..];
            match rest.strip_prefix(", ") {
                Some(next) if kind != "type " => rest = next,
                _ => break,
            }
        }
        for name in names {
            self.add(0, indent, exported(name), text);
        }
    }

    /// Records a definition starting on the current line; returns its index.
    fn add(&mut self, depth: u8, indent: usize, public: bool, text: &str) -> usize {
        let index = self.definitions.len();
        let one_line = self.language != Language::Python
            && (text.ends_with(';') || (text.ends_with('}') && text.contains('{')));
        let mut text = text.as_bytes()[..text.len().min(TEXT_CAP)].to_vec();
        let (open, code) = brackets(self.language, &text);
        let body_opened = text.ends_with(b"{") || text.ends_with(b":");
        if open > 0 && !body_opened && self.signature.is_none() {
            text.truncate(code);
            let kept = text.trim_ascii_end().len();
            text.truncate(kept);
            self.signature = Some(Signature {
                index,
                indent,
                brackets: open,
            });
        } else {
            strip_opener(&mut text);
        }
        self.definitions.push(Definition {
            line: self.number,
            end: self.number,
            depth,
            public,
            text,
        });
        if !one_line {
            self.open.push(Open {
                index,
                indent,
                last: self.number,
            });
        }
        index
    }

    /// Joins a continuation line to the open signature, ending it once its brackets close.
    fn continue_signature(&mut self, piece: &[u8]) {
        let Some(signature) = &mut self.signature else {
            return;
        };
        let (open, code) = brackets(self.language, piece);
        let piece = piece[..code].trim_ascii_end();
        signature.brackets += open;
        let open = signature.brackets;
        let text = &mut self.definitions[signature.index].text;
        let closer = piece.starts_with(b")") || piece.starts_with(b"]");
        if closer && text.ends_with(b",") {
            text.pop();
        }
        if !(closer || text.ends_with(b"(") || text.ends_with(b"[")) {
            text.push(b' ');
        }
        let room = TEXT_CAP.saturating_sub(text.len());
        text.extend_from_slice(&piece[..piece.len().min(room)]);
        if open <= 0 || text.len() >= TEXT_CAP {
            self.end_signature();
        }
    }

    fn end_signature(&mut self) {
        if let Some(signature) = self.signature.take() {
            strip_opener(&mut self.definitions[signature.index].text);
        }
    }
}

/// Drops the `{` or `:` that opens a body at the end of a definition's text.
fn strip_opener(text: &mut Vec<u8>) {
    if text.len() > 1 && (text.ends_with(b"{") || text.ends_with(b":")) {
        text.pop();
        let kept = text.trim_ascii_end().len();
        text.truncate(kept);
    }
}

/// Counts the `(` and `[` a line leaves open, outside strings and line comments, and returns
/// it with the index where a line comment starts, or the line's length.
fn brackets(language: Language, line: &[u8]) -> (i32, usize) {
    let mut open = 0;
    let mut i = 0;
    while i < line.len() {
        match line[i] {
            b'(' | b'[' => open += 1,
            b')' | b']' => open -= 1,
            b'#' if language == Language::Python => return (open, i),
            b'/' if line.get(i + 1) == Some(&b'/') => return (open, i),
            quote @ (b'"' | b'`') => i = skip_quoted(line, i + 1, quote),
            b'\'' if language != Language::Rust => i = skip_quoted(line, i + 1, b'\''),
            _ => {}
        }
        i += 1;
    }
    (open, line.len())
}

/// Returns the index of the closing `quote` from `i`, or the end of the line.
fn skip_quoted(line: &[u8], mut i: usize, quote: u8) -> usize {
    while i < line.len() && line[i] != quote {
        i += if line[i] == b'\\' { 2 } else { 1 };
    }
    i
}

/// The longest prefix of `bytes` that is UTF-8: rules match only text.
fn utf8_prefix(bytes: &[u8]) -> &str {
    match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default(),
    }
}

fn indent(line: &[u8]) -> usize {
    line.iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .map(|&b| if b == b'\t' { 4 } else { 1 })
        .sum()
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn ident(s: &str) -> &str {
    &s[..s.find(|c| !is_ident_char(c)).unwrap_or(s.len())]
}

/// Strips the keyword `kw` from `t` when a word boundary follows it: `class` matches
/// `class A` and `class{`, never `classicWorker`.
fn keyword<'a>(t: &'a str, kw: &str) -> Option<&'a str> {
    let rest = t.strip_prefix(kw)?;
    let bounded = kw.ends_with(' ') || !rest.starts_with(is_ident_char);
    bounded.then_some(rest)
}

fn exported(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

fn strip_visibility(t: &str) -> (&str, bool) {
    if let Some(rest) = t.strip_prefix("pub(") {
        return (
            rest.split_once(')').map_or(rest, |x| x.1).trim_start(),
            true,
        );
    }
    match t.strip_prefix("pub ") {
        Some(rest) => (rest, true),
        None => (t, false),
    }
}

/// The kind of the Rust item `t` starts, and whether it is `pub`.
fn rust_item(t: &str) -> Option<(&'static str, bool)> {
    let (mut t, public) = strip_visibility(t);
    loop {
        let before = t;
        for modifier in ["async ", "unsafe ", "default ", "safe "] {
            t = t.strip_prefix(modifier).unwrap_or(t);
        }
        if let Some(rest) = t.strip_prefix("const ")
            && ["fn ", "unsafe ", "async ", "extern "]
                .iter()
                .any(|k| rest.starts_with(k))
        {
            t = rest;
        }
        if let Some(rest) = t.strip_prefix("extern \"") {
            t = rest.split_once("\" ").map_or("", |x| x.1);
        }
        if t == before {
            break;
        }
    }
    if t.starts_with("impl") && t[4..].starts_with([' ', '<']) {
        return Some(("impl", public));
    }
    [
        ("fn ", "fn"),
        ("struct ", "struct"),
        ("enum ", "enum"),
        ("union ", "union"),
        ("trait ", "trait"),
        ("type ", "type"),
        ("const ", "const"),
        ("static mut ", "static"),
        ("static ", "static"),
        ("mod ", "mod"),
        ("macro_rules! ", "macro"),
    ]
    .into_iter()
    .find_map(|(kw, kind)| {
        let rest = t.strip_prefix(kw)?;
        (!ident(rest.trim_start()).is_empty()).then_some((kind, public))
    })
}

/// The kind of the JS/TS declaration `t` starts, and whether it is exported.
fn script_item(t: &str) -> Option<(&'static str, bool)> {
    let (mut t, public) = match keyword(t, "export") {
        Some(rest) => (rest.trim_start(), true),
        None => (t, false),
    };
    let default = keyword(t, "default").is_some();
    for modifier in ["default ", "declare ", "abstract ", "async "] {
        t = t.strip_prefix(modifier).unwrap_or(t);
    }
    let found = [
        ("function", "fn"),
        ("class", "class"),
        ("interface ", "interface"),
        ("type ", "type"),
        ("const enum ", "enum"),
        ("enum ", "enum"),
        ("const ", "const"),
        ("let ", "var"),
        ("var ", "var"),
        ("namespace ", "namespace"),
        ("module ", "namespace"),
    ]
    .into_iter()
    .find_map(|(kw, kind)| keyword(t, kw).map(|rest| (kind, rest)));
    let Some((kind, rest)) = found else {
        return default.then_some(("default", true));
    };
    let rest = rest.trim_start_matches(['*', ' ']);
    let name = ident(rest);
    let after = rest[name.len()..].trim_start();
    match kind {
        "fn" | "class" if name.is_empty() || name == "extends" => default.then_some((kind, true)),
        "fn" if !after.starts_with(['(', '<']) => None,
        "type" if !after.starts_with(['=', '<']) => None,
        _ if name.is_empty() => None,
        _ => Some((kind, public)),
    }
}

/// The name of the class member method `t` declares.
fn script_method(t: &str) -> Option<&str> {
    let mut t = t;
    loop {
        let before = t;
        for modifier in [
            "public ",
            "private ",
            "protected ",
            "static ",
            "readonly ",
            "async ",
            "override ",
            "abstract ",
            "declare ",
            "get ",
            "set ",
            "accessor ",
        ] {
            if let Some(rest) = t.strip_prefix(modifier)
                && !rest.starts_with(['(', '=', ':', '?', ';'])
            {
                t = rest;
            }
        }
        if t == before {
            break;
        }
    }
    let t = t.trim_start_matches(['*', ' ']);
    let name_len = match t.strip_prefix('#') {
        Some(private) => 1 + ident(private).len(),
        None => ident(t).len(),
    };
    let name = &t[..name_len];
    let after = t[name_len..].trim_start_matches('?');
    let statement = [
        "if", "for", "while", "switch", "return", "catch", "function", "await", "super", "new",
        "throw", "typeof", "do", "else", "yield",
    ]
    .contains(&name);
    (!name.is_empty() && !statement && after.starts_with(['(', '<'])).then_some(name)
}

/// `fn` or `class`, and the name, of the Python `def` or `class` statement `t` starts.
fn python_def(t: &str) -> Option<(&'static str, &str)> {
    let t = keyword(t, "async").map_or(t, str::trim_start);
    let (kind, rest) = keyword(t, "def")
        .map(|r| ("fn", r))
        .or_else(|| keyword(t, "class").map(|r| ("class", r)))?;
    let name = ident(rest.trim_start());
    (!name.is_empty()).then_some((kind, name))
}

#[cfg(test)]
mod tests;
