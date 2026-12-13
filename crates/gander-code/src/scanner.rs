//! Which lines start inside a multi-line string or comment, read one line at a time.

use crate::Language;

/// Where a line starts, as [`Scanner::line`] reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// In code: the line's own text says what it is.
    Code,
    /// Inside a block comment opened on an earlier line.
    Comment,
    /// Inside a string opened on an earlier line.
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Code,
    Block,
    /// Inside a string closed by `quote`, three of them when `triple`; `escapes` honours `\`.
    Str {
        quote: u8,
        triple: bool,
        escapes: bool,
    },
    /// Inside a Rust raw string closed by `"` and this many `#`.
    Raw(usize),
}

/// Tracks strings and comments across the lines of one source file, fed in order.
///
/// # Examples
///
/// ```
/// use gander_code::{Language, Scanner, Start};
///
/// let mut scanner = Scanner::new(Language::Python);
/// let starts: Vec<Start> = ["x = '''", "def f():", "'''", "def g():"]
///     .iter()
///     .map(|line| scanner.line(line.as_bytes()))
///     .collect();
/// assert_eq!(starts, [Start::Code, Start::String, Start::String, Start::Code]);
/// ```
#[derive(Debug, Clone)]
pub struct Scanner {
    language: Language,
    state: State,
    /// For each open `${` of a JS/TS template, the `{` opened inside it and not yet closed.
    templates: Vec<u32>,
}

impl Scanner {
    /// Returns a scanner for a file of `language`, starting in code.
    #[must_use]
    pub fn new(language: Language) -> Self {
        Self {
            language,
            state: State::Code,
            templates: Vec::new(),
        }
    }

    /// Reads the next line, without its ending, and returns where it starts.
    pub fn line(&mut self, line: &[u8]) -> Start {
        let start = match self.state {
            State::Code => Start::Code,
            State::Block => Start::Comment,
            State::Str { .. } | State::Raw(_) => Start::String,
        };
        self.scan(line);
        start
    }

    fn scan(&mut self, b: &[u8]) {
        let mut i = 0;
        while i < b.len() {
            // Bytes that cannot open or close anything are skipped in one pass.
            let special = self.special();
            match b[i..].iter().position(|&c| special[usize::from(c)]) {
                Some(skip) => i += skip,
                None => return,
            }
            (self.state, i) = match self.state {
                State::Block => block(b, i),
                State::Raw(hashes) => raw(b, i, hashes),
                State::Str {
                    quote,
                    triple,
                    escapes,
                } => self.inside_string(b, i, quote, triple, escapes),
                State::Code if self.language == Language::Python => python(b, i),
                State::Code if b[i..].starts_with(b"//") => (State::Code, b.len()),
                State::Code if b[i..].starts_with(b"/*") => (State::Block, i + 2),
                State::Code => self.code(b, i),
            };
        }
    }

    /// The bytes that can change the current state: open or close a literal or comment.
    fn special(&self) -> [bool; 256] {
        let bytes: &[u8] = match self.state {
            State::Block => b"*",
            State::Raw(_) => b"\"",
            State::Str { quote: b'"', .. } => b"\"\\",
            State::Str { quote: b'\'', .. } => b"'\\",
            State::Str { .. } => b"`\\$",
            State::Code => match self.language {
                Language::Python => b"#\"'",
                Language::Rust => b"/\"'r",
                Language::Go => b"/\"'`",
                Language::Script if self.templates.is_empty() => b"/\"'`",
                Language::Script => b"/\"'`{}",
            },
        };
        let mut table = [false; 256];
        for &c in bytes {
            table[usize::from(c)] = true;
        }
        table
    }

    /// Steps over one byte of a string at `i`, closing it or opening a template's `${`.
    fn inside_string(
        &mut self,
        b: &[u8],
        i: usize,
        quote: u8,
        triple: bool,
        escapes: bool,
    ) -> (State, usize) {
        let state = string(quote, triple, escapes);
        if escapes && b[i] == b'\\' {
            (state, i + 2)
        } else if self.language == Language::Script && quote == b'`' && b[i..].starts_with(b"${") {
            self.templates.push(0);
            (State::Code, i + 2)
        } else if b[i] == quote && (!triple || b[i..].starts_with(&[quote; 3])) {
            (State::Code, i + if triple { 3 } else { 1 })
        } else {
            (state, i + 1)
        }
    }

    /// Steps over one byte of C-like code at `i`, or over the literal it opens; inside a
    /// template's `${`, a `}` that closes it returns to the template.
    fn code(&mut self, b: &[u8], i: usize) -> (State, usize) {
        if let Some(depth) = self.templates.last_mut() {
            match b[i] {
                b'{' => *depth += 1,
                b'}' if *depth == 0 => {
                    self.templates.pop();
                    return (string(b'`', false, true), i + 1);
                }
                b'}' => *depth -= 1,
                _ => {}
            }
        }
        literal(self.language, b, i)
    }
}

fn block(b: &[u8], i: usize) -> (State, usize) {
    if b[i..].starts_with(b"*/") {
        (State::Code, i + 2)
    } else {
        (State::Block, i + 1)
    }
}

fn raw(b: &[u8], i: usize, hashes: usize) -> (State, usize) {
    if b[i] == b'"' && b[i + 1..].iter().take_while(|&&c| c == b'#').count() >= hashes {
        (State::Code, i + 1 + hashes)
    } else {
        (State::Raw(hashes), i + 1)
    }
}

fn python(b: &[u8], i: usize) -> (State, usize) {
    match b[i] {
        b'#' => (State::Code, b.len()),
        quote @ (b'"' | b'\'') if b[i..].starts_with(&[quote; 3]) => {
            (string(quote, true, true), i + 3)
        }
        quote @ (b'"' | b'\'') => (State::Code, skip_inline(b, i + 1, quote)),
        _ => (State::Code, i + 1),
    }
}

/// Steps over one byte of code at `i` in a C-like language, or over the literal it opens.
fn literal(language: Language, b: &[u8], i: usize) -> (State, usize) {
    let c = b[i];
    match (language, c) {
        (Language::Rust, b'r') if raw_string_may_start(b, i) => {
            let hashes = b[i + 1..].iter().take_while(|&&c| c == b'#').count();
            if b.get(i + 1 + hashes) == Some(&b'"') {
                (State::Raw(hashes), i + 2 + hashes)
            } else {
                (State::Code, i + 1)
            }
        }
        (Language::Rust, b'"') => (string(b'"', false, true), i + 1),
        (Language::Rust | Language::Go, b'\'') => (State::Code, skip_char(b, i)),
        (Language::Go, b'`') => (string(b'`', false, false), i + 1),
        (Language::Script, b'`') => (string(b'`', false, true), i + 1),
        (Language::Go | Language::Script, b'"' | b'\'') => (State::Code, skip_inline(b, i + 1, c)),
        (Language::Script, b'/') if regex_may_start(&b[..i]) => (State::Code, skip_regex(b, i + 1)),
        _ => (State::Code, i + 1),
    }
}

fn string(quote: u8, triple: bool, escapes: bool) -> State {
    State::Str {
        quote,
        triple,
        escapes,
    }
}

/// Whether an `r` at `i` can open a raw string: it starts a token, or follows a `b` that does.
fn raw_string_may_start(b: &[u8], i: usize) -> bool {
    let ident = |at: usize| b[at].is_ascii_alphanumeric() || b[at] == b'_';
    match i {
        0 => true,
        1 => !ident(0) || b[0] == b'b',
        _ => !ident(i - 1) || (b[i - 1] == b'b' && !ident(i - 2)),
    }
}

/// Whether a `/` after `before` starts a regular expression rather than a division: it
/// follows an operator, an opening bracket or nothing.
fn regex_may_start(before: &[u8]) -> bool {
    before
        .iter()
        .rev()
        .find(|b| !b.is_ascii_whitespace())
        .is_none_or(|b| b"=(,:[!&|?{};+-*%<>~^".contains(b))
}

/// Skips a regular expression literal from `i`, past its pattern; returns the index after its
/// closing `/`, or the end of the line.
fn skip_regex(b: &[u8], mut i: usize) -> usize {
    let mut class = false;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => return i + 1,
            _ => {}
        }
        i += 1;
    }
    i
}

/// Skips a string that cannot span lines; returns the index after its closing quote.
fn skip_inline(b: &[u8], mut i: usize, quote: u8) -> usize {
    while i < b.len() {
        if b[i] == b'\\' {
            i += 2;
        } else if b[i] == quote {
            return i + 1;
        } else {
            i += 1;
        }
    }
    i
}

/// Skips a char literal at `i`, or only the quote when it starts a lifetime or label.
fn skip_char(b: &[u8], i: usize) -> usize {
    let rest = &b[i + 1..];
    if rest.first() == Some(&b'\\') {
        return rest
            .get(2..)
            .and_then(|r| r.iter().position(|&c| c == b'\''))
            .map_or(b.len(), |k| i + 1 + 2 + k + 1);
    }
    let width = match rest.first() {
        None => return i + 1,
        Some(&c) if c < 0x80 => 1,
        Some(&c) if c >= 0xf0 => 4,
        Some(&c) if c >= 0xe0 => 3,
        Some(_) => 2,
    };
    if rest.get(width) == Some(&b'\'') {
        i + 1 + width + 1
    } else {
        i + 1
    }
}

#[cfg(test)]
mod tests;
