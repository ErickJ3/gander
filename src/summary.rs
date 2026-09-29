use std::collections::VecDeque;
use std::io::{self, Read};

/// Bytes kept from the start and the end of the input for samples.
const WINDOW: usize = 64 * 1024;

pub struct Summary {
    pub source: String,
    pub lines: u64,
    pub bytes: u64,
    pub first: Vec<Vec<u8>>,
    pub last: Vec<Vec<u8>>,
}

/// Reads `r` to the end, counting lines and bytes and keeping up to `n` sample
/// lines from each end. First and last samples never overlap.
pub fn scan(source: String, mut r: impl Read, n: usize) -> io::Result<Summary> {
    let mut buf = vec![0; WINDOW];
    let mut head = Vec::new();
    // Tail window instead of seeking: counting reads everything anyway.
    // Seek to the end for regular files once the estimate mode lands.
    let mut tail = VecDeque::with_capacity(WINDOW);
    let (mut newlines, mut bytes, mut last_byte) = (0u64, 0u64, b'\n');
    loop {
        let k = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let chunk = &buf[..k];
        newlines += chunk.iter().filter(|&&b| b == b'\n').count() as u64;
        bytes += k as u64;
        last_byte = chunk[k - 1];
        if head.len() < WINDOW {
            head.extend_from_slice(&chunk[..k.min(WINDOW - head.len())]);
        }
        // k <= WINDOW, so this never drains more than tail holds.
        tail.drain(..(tail.len() + k).saturating_sub(WINDOW));
        tail.extend(chunk);
    }
    let lines = newlines + u64::from(bytes > 0 && last_byte != b'\n');

    let first = split_lines(&head).take(n).map(<[u8]>::to_vec).collect();
    let k = lines.saturating_sub(n as u64).min(n as u64) as usize;
    let mut last: Vec<Vec<u8>> = split_lines(tail.make_contiguous())
        .rev()
        .take(k)
        .map(<[u8]>::to_vec)
        .collect();
    last.reverse();

    Ok(Summary {
        source,
        lines,
        bytes,
        first,
        last,
    })
}

/// Splits on `\n`, dropping a `\r` before it and the empty piece after a final `\n`.
fn split_lines(b: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    let b = b.strip_suffix(b"\n").unwrap_or(b);
    b.split(|&c| c == b'\n')
        .filter(move |_| !b.is_empty())
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
}

pub fn render(s: &Summary, width: usize) -> String {
    let unit = if s.lines == 1 { "line" } else { "lines" };
    let mut out = format!(
        "{} · {} {unit} · {}\n",
        clean(s.source.as_bytes(), usize::MAX),
        fmt_count(s.lines),
        fmt_size(s.bytes)
    );
    for (label, lines) in [("first:", &s.first), ("last:", &s.last)] {
        for (i, l) in lines.iter().enumerate() {
            let tag = if i == 0 { label } else { "" };
            out += &format!("{tag:<6} {}\n", clean(l, width));
        }
    }
    out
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

    fn run(input: &[u8], n: usize) -> Summary {
        scan("t".into(), input, n).unwrap()
    }

    fn strs(v: &[Vec<u8>]) -> Vec<&str> {
        v.iter().map(|l| std::str::from_utf8(l).unwrap()).collect()
    }

    #[test]
    fn counts_lines() {
        assert_eq!(run(b"", 1).lines, 0);
        assert_eq!(run(b"a", 1).lines, 1);
        assert_eq!(run(b"a\n", 1).lines, 1);
        assert_eq!(run(b"a\nb", 1).lines, 2);
        assert_eq!(run(b"\n\n", 1).lines, 2);
    }

    #[test]
    fn samples_strip_crlf_and_do_not_overlap() {
        let s = run(b"a\r\nb\r\nc\r\nd\r\n", 3);
        assert_eq!(strs(&s.first), ["a", "b", "c"]);
        assert_eq!(strs(&s.last), ["d"]);
        let s = run(b"only", 1);
        assert_eq!(strs(&s.first), ["only"]);
        assert!(s.last.is_empty());
        assert!(run(b"", 1).first.is_empty());
    }

    #[test]
    fn tail_survives_large_input() {
        let mut input = b"first\n".repeat(50_000);
        input.extend_from_slice(b"end");
        let s = run(&input, 1);
        assert_eq!(s.lines, 50_001);
        assert_eq!(strs(&s.first), ["first"]);
        assert_eq!(strs(&s.last), ["end"]);
    }

    #[test]
    fn render_format() {
        let s = run(b"a,b\n1,2\n", 1);
        assert_eq!(
            render(&s, 120),
            "t · 2 lines · 8 B\nfirst: a,b\nlast:  1,2\n"
        );
        assert_eq!(render(&run(b"x", 1), 120), "t · 1 line · 1 B\nfirst: x\n");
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
