//! Columnar command output: `ls -l` listings and aligned tables like `ps` and `df`.

use super::lines;

/// Returns whether `text` is an `ls -l` listing or an aligned table with a numeric column.
pub(super) fn is_columnar(text: &[u8]) -> bool {
    is_listing(text) || is_table(text)
}

/// Matches an optional `total N` line, then one or more lines starting with a mode string.
fn is_listing(text: &[u8]) -> bool {
    let mut lines = lines(text).peekable();
    lines.next_if(|l| l.starts_with(b"total "));
    lines.peek().is_some() && lines.all(is_entry)
}

/// Matches a file type, nine permission characters, an optional `.`, `+` or `@`, and a space.
fn is_entry(line: &[u8]) -> bool {
    let Some(([kind, perms @ ..], rest)) = line.split_at_checked(10) else {
        return false;
    };
    let rest = match rest {
        [b'.' | b'+' | b'@', rest @ ..] => rest,
        _ => rest,
    };
    b"-dlcbpsD".contains(kind)
        && perms.iter().all(|b| b"rwxsStT-".contains(b))
        && rest.starts_with(b" ")
}

/// Matches three or more lines with two-space runs, a header of words starting with an
/// uppercase one, rows holding no fewer tokens than the header minus one, and a column where
/// every row is number-like and the header is not.
fn is_table(text: &[u8]) -> bool {
    let lines: Vec<&[u8]> = lines(text).collect();
    if lines.len() < 3 || !lines.iter().all(|l| l.windows(2).any(|w| w == b"  ")) {
        return false;
    }
    let mut rows = lines.iter().map(|l| {
        l.split(u8::is_ascii_whitespace)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
    });
    let Some(header) = rows.next() else {
        return false;
    };
    let rows: Vec<Vec<&[u8]>> = rows.collect();
    header.len() >= 2
        && header
            .first()
            .is_some_and(|t| t.first().is_some_and(u8::is_ascii_uppercase))
        && header.iter().all(|t| t.iter().any(u8::is_ascii_alphabetic))
        && rows.iter().all(|r| r.len() + 1 >= header.len())
        && header.iter().enumerate().any(|(i, name)| {
            !is_number_like(name)
                && rows
                    .iter()
                    .all(|r| r.get(i).is_some_and(|t| is_number_like(t)))
        })
}

/// Returns whether `token` starts with a digit, holds only digits, `.`, `,` and `:`, and may
/// end in `%` or a unit like `K`, `G` or `MiB`.
fn is_number_like(token: &[u8]) -> bool {
    let Some(body) = token.strip_suffix(b"%").or_else(|| strip_unit(token)) else {
        return false;
    };
    body.first().is_some_and(u8::is_ascii_digit)
        && body
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b':'))
}

fn strip_unit(token: &[u8]) -> Option<&[u8]> {
    let (body, binary) = match token.strip_suffix(b"iB") {
        Some(body) => (body, true),
        None => (token, false),
    };
    match body.split_last() {
        Some((unit, rest)) if b"KMGTPE".contains(unit) => Some(rest),
        _ if binary => None,
        _ => Some(body),
    }
}
