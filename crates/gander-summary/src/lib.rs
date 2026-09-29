//! File summaries: counts plus sample lines from the start and end of the input.
//!
//! Owns [`Summary`], built by [`scan`] from a reader or by a [`Sampler`] fed chunk by chunk.
//! It reads what it is handed and opens nothing, knows nothing of directories, and builds no
//! text. It sits on `gander-count` and `gander-detect`; `gander-render` and `gander-cli` sit
//! above it.
#![forbid(unsafe_code)]

use gander_count::Count;
use gander_detect::Format;
use std::collections::VecDeque;
use std::io::{self, Read};

/// Bytes kept from the start and the end of the input for samples.
const WINDOW: usize = 64 * 1024;

/// What one input holds: its counts, its format, and sample lines from each end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The name the input is shown under.
    pub source: String,
    /// Lines and bytes read.
    pub count: Count,
    /// The detected format, or [`Format::Text`] when detection is off.
    pub format: Format,
    /// Sample lines from the start, without line endings.
    pub first: Vec<Vec<u8>>,
    /// Sample lines from the end, without line endings; never overlapping `first`.
    pub last: Vec<Vec<u8>>,
}

/// Reads `r` to the end, counting lines and bytes, detecting the format when `detect` is set,
/// and keeping up to `n` sample lines from each end. First and last samples never overlap.
///
/// # Errors
///
/// Returns the first read error other than [`io::ErrorKind::Interrupted`].
///
/// # Examples
///
/// ```
/// use gander_summary::scan;
///
/// let s = scan("notes.txt".to_owned(), &b"a\nb\nc\n"[..], 1, false)?;
/// assert_eq!(s.count.lines(), 3);
/// assert_eq!(s.first, [b"a"]);
/// assert_eq!(s.last, [b"c"]);
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn scan(source: String, mut r: impl Read, n: usize, detect: bool) -> io::Result<Summary> {
    let mut buf = vec![0; WINDOW];
    let mut sampler = Sampler::new(n, detect);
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
#[derive(Debug, Clone)]
pub struct Sampler {
    n: usize,
    detect: bool,
    count: Count,
    head: Vec<u8>,
    // Tail window instead of seeking: counting reads everything anyway.
    // Seek to the end for regular files once the estimate mode lands.
    tail: VecDeque<u8>,
}

impl Sampler {
    /// Returns a sampler for `n` lines from each end that detects the format when `detect` is
    /// set; with `n == 0` and no `detect` it only counts.
    #[must_use]
    pub fn new(n: usize, detect: bool) -> Self {
        Self {
            n,
            detect,
            count: Count::default(),
            head: Vec::new(),
            tail: VecDeque::new(),
        }
    }

    /// Adds the next chunk of input.
    pub fn feed(&mut self, chunk: &[u8]) {
        self.count.feed(chunk);
        let room = self.head_size().saturating_sub(self.head.len());
        self.head.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if self.n == 0 {
            return;
        }
        let keep = &chunk[chunk.len().saturating_sub(WINDOW)..];
        let excess = (self.tail.len() + keep.len()).saturating_sub(WINDOW);
        self.tail.drain(..excess);
        self.tail.extend(keep);
    }

    fn head_size(&self) -> usize {
        match (self.n, self.detect) {
            (0, false) => 0,
            (0, true) => gander_detect::WINDOW,
            _ => WINDOW,
        }
    }

    /// Returns the counts of everything fed so far.
    #[must_use]
    pub fn count(&self) -> Count {
        self.count
    }

    /// Returns the summary of everything fed, named `source`. Binary input gets no samples,
    /// and a CSV or TSV header row is never one.
    #[must_use]
    pub fn finish(mut self, source: String) -> Summary {
        let format = if self.detect {
            let whole = self.count.bytes() <= gander_detect::WINDOW as u64;
            gander_detect::detect(&self.head, whole)
        } else {
            Format::Text
        };
        let n = if format == Format::Binary { 0 } else { self.n };
        let skip = usize::from(format.header().is_some());
        let first = split_lines(&self.head)
            .skip(skip)
            .take(n)
            .map(<[u8]>::to_vec)
            .collect();
        let k = self
            .count
            .lines()
            .saturating_sub((skip + n) as u64)
            .min(n as u64) as usize;
        let mut last: Vec<Vec<u8>> = split_lines(self.tail.make_contiguous())
            .rev()
            .take(k)
            .map(<[u8]>::to_vec)
            .collect();
        last.reverse();
        Summary {
            source,
            count: self.count,
            format,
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
        scan("t".into(), input, n, false).unwrap()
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
            let mut sampler = Sampler::new(2, false);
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
        let mut sampler = Sampler::new(1, false);
        sampler.feed(b"start\n");
        sampler.feed(&input);
        let s = sampler.finish("t".into());
        assert_eq!(strs(&s.first), ["start"]);
        assert_eq!(strs(&s.last), ["end"]);
    }

    #[test]
    fn zero_samples_only_counts() {
        let mut sampler = Sampler::new(0, false);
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

    #[test]
    fn header_row_is_never_a_sample() {
        let input = b"a,b\n1,2\n3,4\n";
        let s = scan("t".into(), &input[..], 1, true).unwrap();
        assert_eq!(strs(&s.first), ["1,2"]);
        assert_eq!(strs(&s.last), ["3,4"]);
        let s = scan("t".into(), &input[..], 2, true).unwrap();
        assert_eq!(strs(&s.first), ["1,2", "3,4"]);
        assert!(s.last.is_empty());
    }

    #[test]
    fn binary_has_no_samples() {
        let s = scan("t".into(), &b"\0\x01\n"[..], 3, true).unwrap();
        assert_eq!(s.format, Format::Binary);
        assert_eq!(s.count.lines(), 1);
        assert!(s.first.is_empty() && s.last.is_empty());
    }

    #[test]
    fn zero_samples_with_detect_keeps_only_the_window() {
        let mut sampler = Sampler::new(0, true);
        sampler.feed(&vec![b'a'; 2 * gander_detect::WINDOW]);
        assert_eq!(sampler.head.len(), gander_detect::WINDOW);
        assert!(sampler.tail.is_empty());
        let s = sampler.finish("t".into());
        assert!(s.first.is_empty() && s.last.is_empty());
    }
}
