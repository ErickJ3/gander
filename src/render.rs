//! Every user-facing summary string, built from counts and samples.

use crate::count::Count;
use crate::summary::Summary;

/// Renders a file summary: a header line, then the first and last samples.
pub(crate) fn summary(s: &Summary, width: usize) -> String {
    let lines = s.count.lines();
    let mut out = format!(
        "{} · {} {} · {}\n",
        clean(s.source.as_bytes(), usize::MAX),
        fmt_count(lines),
        line_noun(lines),
        fmt_size(s.count.bytes())
    );
    for (label, lines) in [("first:", &s.first), ("last:", &s.last)] {
        for (i, l) in lines.iter().enumerate() {
            let tag = if i == 0 { label } else { "" };
            out += &format!("{tag:<6} {}\n", clean(l, width));
        }
    }
    out
}

/// Renders the passthrough summary line, `[label] N lines · SIZE`, or `[label] 0 lines`
/// for empty input.
pub(crate) fn passthrough(label: &str, count: Count) -> String {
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
pub(crate) fn partial(label: &str, count: Count) -> String {
    let lines = count.lines();
    format!(
        "[{}] ≥ {} {} · partial: downstream closed early\n",
        clean(label.as_bytes(), usize::MAX),
        fmt_count(lines),
        line_noun(lines)
    )
}

/// Renders the notice written in place of summaries that exceed `--max-output`.
pub(crate) fn skipped(inputs: usize) -> String {
    let noun = if inputs == 1 { "input" } else { "inputs" };
    format!("… skipped {inputs} {noun} (--max-output)\n")
}

fn line_noun(n: u64) -> &'static str {
    if n == 1 { "line" } else { "lines" }
}

/// Escapes control characters so raw bytes never reach the terminal, then cuts
/// to `width` characters.
fn clean(raw: &[u8], width: usize) -> String {
    let mut s = String::new();
    for c in String::from_utf8_lossy(raw).chars() {
        if c.is_control() && c != '\t' {
            s.extend(c.escape_default());
        } else {
            s.push(c);
        }
    }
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
mod tests {
    use super::*;
    use crate::summary::scan;

    #[test]
    fn summary_format() {
        let s = scan("t".into(), &b"a,b\n1,2\n"[..], 1).unwrap();
        assert_eq!(
            summary(&s, 120),
            "t · 2 lines · 8 B\nfirst: a,b\nlast:  1,2\n"
        );
        let s = scan("t".into(), &b"x"[..], 1).unwrap();
        assert_eq!(summary(&s, 120), "t · 1 line · 1 B\nfirst: x\n");
    }

    #[test]
    fn passthrough_line() {
        assert_eq!(
            passthrough("stdin", Count::of(b"a\nb\n")),
            "[stdin] 2 lines · 4 B\n"
        );
        assert_eq!(
            passthrough("input", Count::of(b"a\n")),
            "[input] 1 line · 2 B\n"
        );
        assert_eq!(passthrough("grep", Count::of(b"")), "[grep] 0 lines\n");
        assert_eq!(
            passthrough("x", Count::of(&b"\n".repeat(1_204_332))),
            "[x] 1,204,332 lines · 1.1 MiB\n"
        );
        assert_eq!(
            passthrough("\u{1b}[31mx", Count::of(b"a")),
            "[\\u{1b}[31mx] 1 line · 1 B\n"
        );
    }

    #[test]
    fn partial_line() {
        assert_eq!(
            partial("stdin", Count::of(b"a\nb\n")),
            "[stdin] ≥ 2 lines · partial: downstream closed early\n"
        );
        assert_eq!(
            partial("stdin", Count::of(b"y\n")),
            "[stdin] ≥ 1 line · partial: downstream closed early\n"
        );
        assert_eq!(
            partial("stdin", Count::of(b"")),
            "[stdin] ≥ 0 lines · partial: downstream closed early\n"
        );
        assert_eq!(
            partial("gen", Count::of(&b"y\n".repeat(32_768))),
            "[gen] ≥ 32,768 lines · partial: downstream closed early\n"
        );
        assert_eq!(
            partial("\u{1b}[31mx", Count::of(b"a")),
            "[\\u{1b}[31mx] ≥ 1 line · partial: downstream closed early\n"
        );
    }

    #[test]
    fn skipped_notice_singular_and_plural() {
        assert_eq!(skipped(1), "… skipped 1 input (--max-output)\n");
        assert_eq!(skipped(3), "… skipped 3 inputs (--max-output)\n");
    }

    #[test]
    fn clean_escapes_and_cuts() {
        assert_eq!(clean(b"a\x1b[31mb", 120), "a\\u{1b}[31mb");
        assert_eq!(clean("héllo wörld".as_bytes(), 5), "héll…");
        assert_eq!(clean(b"abc", 3), "abc");
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(fmt_count(0), "0");
        assert_eq!(fmt_count(48_213), "48,213");
        assert_eq!(fmt_count(1_204_332), "1,204,332");
        assert_eq!(fmt_size(1023), "1023 B");
        assert_eq!(fmt_size(1024), "1.0 KiB");
        assert_eq!(fmt_size(3_251_034), "3.1 MiB");
        assert_eq!(fmt_size(187 * 1024 * 1024), "187 MiB");
    }
}
