//! Log formats: Apache and Nginx access logs, syslog, and logfmt.

use super::{every_line, quote_end, shape, split_space};

const MONTHS: [&[u8]; 12] = [
    b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov", b"Dec",
];

/// Returns whether every non-blank line of `text` is in Common or Combined Log Format.
pub(super) fn is_access_log(text: &[u8]) -> bool {
    every_line(text, |l| access_line(l).is_some())
}

/// Returns whether every non-blank line of `text` is a BSD, RFC 3339 or RFC 5424 syslog line.
pub(super) fn is_syslog(text: &[u8]) -> bool {
    every_line(text, |l| rfc5424_line(l) || bsd_line(l).is_some())
}

/// Returns whether every non-blank line of `text` is two or more logfmt pairs.
pub(super) fn is_logfmt(text: &[u8]) -> bool {
    every_line(text, logfmt_line)
}

/// Matches `HOST IDENT USER [DD/Mon/YYYY:HH:MM:SS ±ZZZZ] "REQUEST" STATUS SIZE`, with anything
/// after SIZE and a space.
fn access_line(line: &[u8]) -> Option<()> {
    let mut rest = line;
    for _ in 0..3 {
        let (token, after) = split_space(rest);
        if token.is_empty() {
            return None;
        }
        rest = after;
    }
    let (time, rest) = rest.strip_prefix(b"[")?.split_at_checked(26)?;
    if !shape(time, b"##/@@@/####:##:##:## +####") || !MONTHS.contains(&&time[3..6]) {
        return None;
    }
    let request = rest.strip_prefix(b"] \"")?;
    let rest = request.get(quote_end(request)? + 1..)?.strip_prefix(b" ")?;
    let (status, rest) = split_space(rest);
    let (size, _) = split_space(rest);
    let digits = |s: &[u8]| !s.is_empty() && s.iter().all(u8::is_ascii_digit);
    (status.len() == 3 && digits(status) && (size == b"-" || digits(size))).then_some(())
}

/// Matches an optional `<PRI>`, a BSD or RFC 3339 timestamp, a host, then `TAG:` or
/// `TAG[PID]:`.
fn bsd_line(line: &[u8]) -> Option<()> {
    let line = strip_pri(line).unwrap_or(line);
    let rest = match line.split_at_checked(15) {
        Some((time, rest)) if shape(time, b"@@@ _# ##:##:##") && MONTHS.contains(&&time[..3]) => {
            rest
        }
        _ => strip_rfc3339(line)?,
    };
    let (host, rest) = split_space(rest.strip_prefix(b" ")?);
    let tag = rest
        .iter()
        .take_while(|&&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
        .count();
    if host.is_empty() || tag == 0 {
        return None;
    }
    let mut rest = &rest[tag..];
    if let Some(pid) = rest.strip_prefix(b"[") {
        let digits = pid.iter().take_while(|b| b.is_ascii_digit()).count();
        rest = pid[digits..].strip_prefix(b"]").filter(|_| digits > 0)?;
    }
    rest.starts_with(b":").then_some(())
}

/// Matches `<PRI>1 `, an RFC 3339 timestamp or `-`, then four or more tokens.
fn rfc5424_line(line: &[u8]) -> bool {
    let Some(rest) = strip_pri(line).and_then(|r| r.strip_prefix(b"1 ")) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(b"-").or_else(|| strip_rfc3339(rest)) else {
        return false;
    };
    rest.starts_with(b" ") && rest.split(|&b| b == b' ').filter(|t| !t.is_empty()).count() >= 4
}

/// Strips `<PRI>`, one to three digits in angle brackets.
fn strip_pri(s: &[u8]) -> Option<&[u8]> {
    let s = s.strip_prefix(b"<")?;
    let digits = s.iter().take(4).take_while(|b| b.is_ascii_digit()).count();
    if !(1..=3).contains(&digits) {
        return None;
    }
    s[digits..].strip_prefix(b">")
}

/// Strips an RFC 3339 timestamp: date, `T`, time, optional fraction, then `Z` or an offset.
fn strip_rfc3339(s: &[u8]) -> Option<&[u8]> {
    let (time, mut rest) = s.split_at_checked(19)?;
    if !shape(time, b"####-##-##T##:##:##") {
        return None;
    }
    if let Some(fraction) = rest.strip_prefix(b".") {
        let digits = fraction.iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        rest = &fraction[digits..];
    }
    if let Some(rest) = rest.strip_prefix(b"Z") {
        return Some(rest);
    }
    let (offset, rest) = rest.split_at_checked(6)?;
    shape(offset, b"+##:##").then_some(rest)
}

fn logfmt_line(line: &[u8]) -> bool {
    let mut rest = line.trim_ascii_end();
    let mut pairs = 0;
    while !rest.is_empty() {
        let Some(after) = pair(rest) else {
            return false;
        };
        let spaces = after.iter().take_while(|&&b| b == b' ').count();
        if spaces == 0 && !after.is_empty() {
            return false;
        }
        rest = &after[spaces..];
        pairs += 1;
    }
    pairs >= 2
}

/// Strips one `KEY=VALUE` pair, where VALUE is empty, bare, or double-quoted with escapes.
fn pair(s: &[u8]) -> Option<&[u8]> {
    if !s
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
    {
        return None;
    }
    let key = s
        .iter()
        .take_while(|&&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'/'))
        .count();
    let value = s[key..].strip_prefix(b"=")?;
    if let Some(quoted) = value.strip_prefix(b"\"") {
        return quoted.get(quote_end(quoted)? + 1..);
    }
    let bare = value
        .iter()
        .take_while(|&&b| !b.is_ascii_whitespace() && b != b'"' && b != b'=')
        .count();
    Some(&value[bare..])
}
