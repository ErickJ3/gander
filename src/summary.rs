//! File summaries: counts plus sample lines from the start and end of the input.

use crate::count::Count;
use std::collections::VecDeque;
use std::io::{self, Read};

/// Bytes kept from the start and the end of the input for samples.
const WINDOW: usize = 64 * 1024;

#[derive(Debug)]
pub(crate) struct Summary {
    pub(crate) source: String,
    pub(crate) count: Count,
    pub(crate) first: Vec<Vec<u8>>,
    pub(crate) last: Vec<Vec<u8>>,
}

/// Reads `r` to the end, counting lines and bytes and keeping up to `n` sample
/// lines from each end. First and last samples never overlap.
pub(crate) fn scan(source: String, mut r: impl Read, n: usize) -> io::Result<Summary> {
    let mut buf = vec![0; WINDOW];
    let mut head = Vec::new();
    // Tail window instead of seeking: counting reads everything anyway.
    // Seek to the end for regular files once the estimate mode lands.
    let mut tail = VecDeque::with_capacity(WINDOW);
    let mut count = Count::default();
    loop {
        let k = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let chunk = &buf[..k];
        count.feed(chunk);
        if head.len() < WINDOW {
            head.extend_from_slice(&chunk[..k.min(WINDOW - head.len())]);
        }
        // k <= WINDOW, so this never drains more than tail holds.
        tail.drain(..(tail.len() + k).saturating_sub(WINDOW));
        tail.extend(chunk);
    }

    let first = split_lines(&head).take(n).map(<[u8]>::to_vec).collect();
    let k = count.lines().saturating_sub(n as u64).min(n as u64) as usize;
    let mut last: Vec<Vec<u8>> = split_lines(tail.make_contiguous())
        .rev()
        .take(k)
        .map(<[u8]>::to_vec)
        .collect();
    last.reverse();

    Ok(Summary {
        source,
        count,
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
        assert_eq!(s.count.lines(), 50_001);
        assert_eq!(strs(&s.first), ["first"]);
        assert_eq!(strs(&s.last), ["end"]);
    }
}
