//! Document formats: JSON, JSON Lines, XML and YAML.

use super::{every_line, lines};
use serde::de::IgnoredAny;

/// Returns whether `text` holds two or more non-blank lines, each one JSON object or array.
pub(super) fn is_json_lines(text: &[u8]) -> bool {
    lines(text).nth(1).is_some()
        && every_line(text, |l| {
            starts_json(l) && serde_json::from_slice::<IgnoredAny>(l).is_ok()
        })
}

/// Returns whether `raw` is one JSON object or array, or, when the window cut the input, the
/// valid start of one.
pub(super) fn is_json(raw: &[u8], whole: bool) -> bool {
    if !starts_json(raw) {
        return false;
    }
    let mut values = serde_json::Deserializer::from_slice(raw).into_iter::<IgnoredAny>();
    match values.next() {
        Some(Ok(_)) => values.next().is_none(),
        Some(Err(e)) => !whole && e.is_eof(),
        None => false,
    }
}

fn starts_json(s: &[u8]) -> bool {
    matches!(s.trim_ascii_start().first(), Some(b'{' | b'['))
}

/// Returns whether `raw` opens with an XML declaration, a doctype, or an element, other than
/// HTML.
pub(super) fn is_xml(raw: &[u8]) -> bool {
    let s = raw.trim_ascii_start();
    if s.starts_with(b"<?xml") {
        return true;
    }
    let named = if let Some(rest) = s.strip_prefix(b"<!DOCTYPE") {
        let name = rest.trim_ascii_start();
        if name.len() == rest.len() {
            return false;
        }
        name
    } else if let Some(rest) = s.strip_prefix(b"<") {
        rest
    } else {
        return false;
    };
    let (name, after) = named.split_at(xml_name_len(named));
    !name.is_empty()
        && !name.eq_ignore_ascii_case(b"html")
        && after
            .first()
            .is_none_or(|&b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
}

fn xml_name_len(s: &[u8]) -> usize {
    let starts = |b: &u8| b.is_ascii_alphabetic() || matches!(b, b'_' | b':');
    if !s.first().is_some_and(starts) {
        return 0;
    }
    s.iter()
        .take_while(|&&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'-' | b'.'))
        .count()
}

/// Returns whether every non-blank line of `text` fits the YAML line grammar, with two or more
/// lines that are not comments and at least one mapping line.
pub(super) fn is_yaml(text: &[u8]) -> bool {
    let mut content = 0;
    let mut mapping = false;
    for line in lines(text) {
        let indent = line
            .iter()
            .take_while(|&&b| b == b' ' || b == b'\t')
            .count();
        let (indent, body) = line.split_at(indent);
        if indent.contains(&b'\t') {
            return false;
        }
        if body.starts_with(b"#") {
            continue;
        }
        content += 1;
        if is_mapping(body) {
            mapping = true;
        } else if !(matches!(body.trim_ascii_end(), b"---" | b"..." | b"-")
            || body.starts_with(b"- ")
            || !indent.is_empty())
        {
            return false;
        }
    }
    content >= 2 && mapping
}

/// Returns whether `body` is `KEY:` or `KEY: VALUE`.
fn is_mapping(body: &[u8]) -> bool {
    let rest = match body.first() {
        Some(&q @ (b'"' | b'\'')) => {
            let Some(end) = body.iter().skip(1).position(|&b| b == q) else {
                return false;
            };
            &body[end + 2..]
        }
        Some(b) if b.is_ascii_alphanumeric() || *b == b'_' => {
            let key = body
                .iter()
                .take_while(|&&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
                .count();
            &body[key..]
        }
        _ => return false,
    };
    matches!(rest, [b':'] | [b':', b' ', ..])
}
