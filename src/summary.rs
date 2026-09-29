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
    let mut sampler = Sampler::new(n);
    loop {
        match r.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => sampler.feed(&buf[..k]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(sampler.finish(source))
}

/// Counts an input fed in chunks and keeps what its first and last `n` sample lines need.
#[derive(Debug)]
pub(crate) struct Sampler {
    n: usize,
    count: Count,
    head: Vec<u8>,
    // Tail window instead of seeking: counting reads everything anyway.
    // Seek to the end for regular files once the estimate mode lands.
    tail: VecDeque<u8>,
}

impl Sampler {
    /// Returns a sampler for `n` lines from each end; with `n == 0` it only counts.
    pub(crate) fn new(n: usize) -> Self {
        Self {
            n,
            count: Count::default(),
            head: Vec::new(),
            tail: VecDeque::new(),
        }
    }

    /// Adds the next chunk of input.
    pub(crate) fn feed(&mut self, chunk: &[u8]) {
        self.count.feed(chunk);
        if self.n == 0 {
            return;
        }
        if self.head.len() < WINDOW {
            let room = WINDOW - self.head.len();
            self.head.extend_from_slice(&chunk[..chunk.len().min(room)]);
        }
        let keep = &chunk[chunk.len().saturating_sub(WINDOW)..];
        let excess = (self.tail.len() + keep.len()).saturating_sub(WINDOW);
        self.tail.drain(..excess);
        self.tail.extend(keep);
    }

    pub(crate) fn count(&self) -> Count {
        self.count
    }

    /// Returns the summary of everything fed, named `source`.
    pub(crate) fn finish(mut self, source: String) -> Summary {
        let n = self.n;
        let first = split_lines(&self.head)
            .take(n)
            .map(<[u8]>::to_vec)
            .collect();
        let k = self.count.lines().saturating_sub(n as u64).min(n as u64) as usize;
        let mut last: Vec<Vec<u8>> = split_lines(self.tail.make_contiguous())
            .rev()
            .take(k)
            .map(<[u8]>::to_vec)
            .collect();
        last.reverse();
        Summary {
            source,
            count: self.count,
            first,
            last,
        }
    }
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
    fn chunking_does_not_change_the_summary() {
        let input = b"a\r\nb\nc\r\nd";
        let whole = run(input, 2);
        for at in 0..=input.len() {
            let (a, b) = input.split_at(at);
            let mut sampler = Sampler::new(2);
            sampler.feed(a);
            sampler.feed(b);
            let s = sampler.finish("t".into());
            assert_eq!(s.count, whole.count, "split at {at}");
            assert_eq!(s.first, whole.first, "split at {at}");
            assert_eq!(s.last, whole.last, "split at {at}");
        }
    }

    #[test]
    fn chunk_larger_than_the_window_keeps_its_tail() {
        let mut input = vec![b'x'; 2 * WINDOW];
        input.extend_from_slice(b"\nend\n");
        let mut sampler = Sampler::new(1);
        sampler.feed(b"start\n");
        sampler.feed(&input);
        let s = sampler.finish("t".into());
        assert_eq!(strs(&s.first), ["start"]);
        assert_eq!(strs(&s.last), ["end"]);
    }

    #[test]
    fn zero_samples_only_counts() {
        let mut sampler = Sampler::new(0);
        sampler.feed(b"a\nb\n");
        assert!(sampler.head.is_empty() && sampler.tail.is_empty());
        let s = sampler.finish("t".into());
        assert_eq!(s.count, Count::of(b"a\nb\n"));
        assert!(s.first.is_empty() && s.last.is_empty());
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
