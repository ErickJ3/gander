//! What a source file imports, read from its head by line prefix.
//!
//! A statement must start a line in code: lines that start inside a multi-line string or
//! comment are skipped, which is what keeps a docstring's `import x` out.

use crate::Language;
use crate::scanner::{Scanner, Start};

/// One name a source file imports, as written; resolving it to a file is the caller's work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Import {
    /// A path: one leaf of a Rust `use` tree with its full prefix (`crate::a::b`), a JS/TS
    /// specifier, a Go import path, or a Python `import a.b`.
    Path(String),
    /// A Rust `mod name;`, a module in its own file.
    Module(String),
    /// A Python `from module import name`; `module` keeps its leading dots and `name` may be
    /// `*`.
    From {
        /// The module, relative when it starts with `.`.
        module: String,
        /// The imported name.
        name: String,
    },
}

/// Returns the imports of a `language` file whose first bytes are `head`, in the order they
/// appear. A statement cut by the end of `head` is read as far as it goes.
///
/// # Examples
///
/// ```
/// use gander_code::{Import, Language, imports};
///
/// let head = b"use crate::{\n    a::B,\n    c,\n};\nmod d;\n";
/// let paths = [
///     Import::Path("crate::a::B".to_owned()),
///     Import::Path("crate::c".to_owned()),
///     Import::Module("d".to_owned()),
/// ];
/// assert_eq!(imports(Language::Rust, head), paths);
/// ```
#[must_use]
pub fn imports(language: Language, head: &[u8]) -> Vec<Import> {
    let text = String::from_utf8_lossy(head);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut scanner = Scanner::new(language);
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| scanner.line(line.as_bytes()) == Start::Code)
        .collect();
    match language {
        Language::Rust => rust(&lines),
        Language::Python => python(&lines),
        Language::Go => go(&lines),
        Language::Script => script(&lines),
    }
}

fn rust(lines: &[&str]) -> Vec<Import> {
    let mut found = Vec::new();
    let mut rest = lines.iter();
    while let Some(line) = rest.next() {
        let statement = without_visibility(line.trim_start());
        if let Some(name) = statement.strip_prefix("mod ") {
            if let Some(name) = name.trim_end().strip_suffix(';') {
                found.push(Import::Module(name.trim().to_owned()));
            }
            continue;
        }
        let Some(mut piece) = statement.strip_prefix("use ") else {
            continue;
        };
        let mut tree = String::new();
        loop {
            let code = piece.split("//").next().unwrap_or_default();
            tree.push_str(code.trim());
            if code.contains(';') {
                break;
            }
            match rest.next() {
                Some(next) => piece = next,
                None => break,
            }
        }
        let tree = tree.split(';').next().unwrap_or_default();
        expand_use("", tree, &mut found);
    }
    found
}

fn without_visibility(statement: &str) -> &str {
    if let Some(rest) = statement.strip_prefix("pub(") {
        return rest.split_once(')').map_or(rest, |x| x.1).trim_start();
    }
    statement.strip_prefix("pub ").unwrap_or(statement)
}

/// Adds one path per leaf of the `use` tree `tree`, each behind `prefix`.
fn expand_use(prefix: &str, tree: &str, found: &mut Vec<Import>) {
    let tree = tree.trim();
    let Some(open) = tree.find('{') else {
        let path = tree
            .split(" as ")
            .next()
            .unwrap_or_default()
            .replace(' ', "");
        if !path.is_empty() {
            let full = format!("{prefix}{path}");
            let full = full.strip_suffix("::self").unwrap_or(&full);
            found.push(Import::Path(full.to_owned()));
        }
        return;
    };
    let close = tree.rfind('}').unwrap_or(tree.len());
    let prefix = format!("{prefix}{}", tree[..open].replace(' ', ""));
    let inner = &tree[(open + 1).min(close)..close];
    let (mut depth, mut from) = (0_usize, 0);
    for (k, c) in inner.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                expand_use(&prefix, &inner[from..k], found);
                from = k + 1;
            }
            _ => {}
        }
    }
    expand_use(&prefix, &inner[from..], found);
}

fn python(lines: &[&str]) -> Vec<Import> {
    let mut found = Vec::new();
    let mut rest = lines.iter();
    while let Some(line) = rest.next() {
        let statement = line.trim_start();
        let (module, mut piece) = if let Some(names) = statement.strip_prefix("import ") {
            (None, names)
        } else if let Some(rest) = statement.strip_prefix("from ")
            && let Some((module, names)) = rest.split_once(" import")
        {
            (Some(module.trim()), names)
        } else {
            continue;
        };
        let mut list = String::new();
        loop {
            let code = piece.split('#').next().unwrap_or_default().trim();
            list.push_str(code.trim_end_matches('\\'));
            list.push(' ');
            let continues = code.ends_with('\\') || list.contains('(') && !list.contains(')');
            if !continues {
                break;
            }
            match rest.next() {
                Some(next) => piece = next,
                None => break,
            }
        }
        // shortcut: `import a; import b` reads only the first statement of the line; split on
        // `;` if code that packs statements ever matters.
        let list = list.split(';').next().unwrap_or_default();
        for name in list.split(',') {
            let name = name
                .trim_matches(['(', ')', ' '])
                .split(" as ")
                .next()
                .unwrap_or_default()
                .trim();
            let dotted_name = !name.is_empty()
                && name.split('.').all(|part| {
                    !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_')
                });
            if name != "*" && !dotted_name {
                continue;
            }
            found.push(match module {
                Some(module) => Import::From {
                    module: module.to_owned(),
                    name: name.to_owned(),
                },
                None => Import::Path(name.to_owned()),
            });
        }
    }
    found
}

fn go(lines: &[&str]) -> Vec<Import> {
    let mut found = Vec::new();
    let mut block = false;
    for line in lines {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("import ") {
            block = rest.trim_start().starts_with('(') && !rest.contains(')');
            if block {
                continue;
            }
        } else if block && line.starts_with(')') {
            block = false;
            continue;
        } else if !block {
            let declaration = ["func ", "type ", "var ", "const "]
                .iter()
                .any(|keyword| line.starts_with(keyword));
            if declaration {
                break;
            }
            continue;
        }
        let code = line.split("//").next().unwrap_or_default();
        if let Some(open) = code.find('"')
            && let Some(spec) = quoted(&code[open..])
        {
            found.push(Import::Path(spec.to_owned()));
        }
    }
    found
}

fn script(lines: &[&str]) -> Vec<Import> {
    let mut found = Vec::new();
    // Inside an `import {` or `export {` list that has not reached its `from` yet.
    let mut open = false;
    for line in lines {
        let line = line.trim_start();
        if line.starts_with("//") || line.starts_with('*') {
            continue;
        }
        let starts = line.starts_with("import ")
            || line.starts_with("import{")
            || line.starts_with("export ");
        let side_effect = line
            .strip_prefix("import ")
            .and_then(|rest| quoted(rest.trim_start()));
        if let Some(spec) = side_effect {
            found.push(Import::Path(spec.to_owned()));
        } else if starts || open {
            let from = line
                .rfind(" from ")
                .map(|k| &line[k + 6..])
                .or_else(|| line.strip_prefix("from "));
            match from.and_then(|rest| quoted(rest.trim_start())) {
                Some(spec) => {
                    found.push(Import::Path(spec.to_owned()));
                    open = false;
                }
                None if starts => {
                    let list = line.starts_with("import")
                        || ["export {", "export type {", "export *"]
                            .iter()
                            .any(|list| line.starts_with(list));
                    let ends_here = line.contains(';')
                        || line.contains("import(")
                        || line.contains('}') && line.starts_with("export");
                    open = list && !ends_here;
                }
                None => {
                    open = !(line.contains(';') || line.starts_with('}') && !line.contains("from"));
                }
            }
        }
        for call in ["require(", "import("] {
            calls(line, call, &mut found);
        }
    }
    found
}

/// Adds the specifier of each `call` on `line` that is not part of a longer name, such as
/// `obj.require(`, and takes a string literal.
fn calls(line: &str, call: &str, found: &mut Vec<Import>) {
    let mut rest = line;
    while let Some(k) = rest.find(call) {
        let before = k.checked_sub(1).map(|i| rest.as_bytes()[i]);
        let boundary =
            before.is_none_or(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$')));
        rest = &rest[k + call.len()..];
        if boundary && let Some(spec) = quoted(rest.trim_start()) {
            found.push(Import::Path(spec.to_owned()));
        }
    }
}

/// Returns the string literal at the start of `s`, when `s` starts with a quote and closes it.
fn quoted(s: &str) -> Option<&str> {
    let quote = s.chars().next().filter(|c| matches!(c, '\'' | '"' | '`'))?;
    s[1..].split_once(quote).map(|x| x.0)
}

#[cfg(test)]
mod tests;
