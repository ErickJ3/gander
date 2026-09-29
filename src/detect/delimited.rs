//! CSV and TSV: an RFC 4180 record splitter, the delimiter choice, and the header rule.

use super::{Delimited, Delimiter};
use std::collections::HashSet;

type Record = Vec<Vec<u8>>;

/// Returns the table `text` holds: the delimiter giving two or more non-blank records of one
/// field count, at least two, with the most fields winning and ties going to
/// [`Delimiter::ALL`] order.
pub(super) fn detect(text: &[u8]) -> Option<Delimited> {
    let mut best: Option<(Delimiter, Record, usize)> = None;
    for delimiter in Delimiter::ALL {
        let mut records = records(text, u8::from(delimiter)).into_iter();
        let Some(first) = records.next() else {
            continue;
        };
        let fields = first.len();
        let mut rest = records.peekable();
        if fields < 2 || rest.peek().is_none() || !rest.all(|r| r.len() == fields) {
            continue;
        }
        if best.as_ref().is_none_or(|&(_, _, most)| fields > most) {
            best = Some((delimiter, first, fields));
        }
    }
    let (delimiter, first, _) = best?;
    Some(Delimited {
        delimiter,
        header: header(&first),
    })
}

/// Returns the non-blank records of `text` split on `delimiter`, fields unquoted. A record
/// left open by an unterminated quote is dropped.
pub(super) fn records(text: &[u8], delimiter: u8) -> Vec<Record> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = Vec::new();
    let mut quoted = false;
    let mut at_start = true;
    let mut bytes = text.iter().copied().peekable();
    while let Some(b) = bytes.next() {
        if quoted {
            if b != b'"' {
                field.push(b);
            } else if bytes.next_if_eq(&b'"').is_some() {
                field.push(b'"');
            } else {
                quoted = false;
            }
            continue;
        }
        match b {
            b'"' if at_start => quoted = true,
            b'\n' => {
                if field.last() == Some(&b'\r') {
                    field.pop();
                }
                record.push(std::mem::take(&mut field));
                push(&mut records, std::mem::take(&mut record));
                at_start = true;
                continue;
            }
            _ if b == delimiter => {
                record.push(std::mem::take(&mut field));
                at_start = true;
                continue;
            }
            _ => field.push(b),
        }
        at_start = false;
    }
    if !quoted && !(record.is_empty() && field.is_empty()) {
        record.push(field);
        push(&mut records, record);
    }
    records
}

fn push(records: &mut Vec<Record>, record: Record) {
    let blank = matches!(record.as_slice(), [only] if only.trim_ascii().is_empty());
    if !blank {
        records.push(record);
    }
}

/// Returns the trimmed names in `row` when it is a header: none empty, numeric, or repeated.
fn header(row: &[Vec<u8>]) -> Option<Vec<Vec<u8>>> {
    let names: Vec<&[u8]> = row.iter().map(|f| f.trim_ascii()).collect();
    let mut seen = HashSet::new();
    names
        .iter()
        .all(|n| !n.is_empty() && !is_numeric(n) && seen.insert(*n))
        .then(|| names.into_iter().map(<[u8]>::to_vec).collect())
}

/// Returns whether `s` is an optional sign, digits with at most one `.`, and an optional
/// exponent.
fn is_numeric(s: &[u8]) -> bool {
    let (mantissa, exponent) = match s.iter().position(|&b| matches!(b, b'e' | b'E')) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let mantissa = strip_sign(mantissa);
    let digits = mantissa.iter().filter(|b| b.is_ascii_digit()).count();
    let dots = mantissa.iter().filter(|&&b| b == b'.').count();
    digits > 0
        && dots <= 1
        && digits + dots == mantissa.len()
        && exponent.is_none_or(|e| {
            let e = strip_sign(e);
            !e.is_empty() && e.iter().all(u8::is_ascii_digit)
        })
}

fn strip_sign(s: &[u8]) -> &[u8] {
    s.strip_prefix(b"-")
        .or_else(|| s.strip_prefix(b"+"))
        .unwrap_or(s)
}
