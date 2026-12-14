//! File summaries: counts plus sample lines from the start and end of the input.
//!
//! Owns [`Summary`], built by [`scan`] from a reader or by a [`Sampler`] fed chunk by chunk.
//! It reads what it is handed and opens nothing, knows nothing of directories, and builds no
//! text. It sits on `gander-count`, `gander-detect` and `gander-code`; `gander-render` and
//! `gander-cli` sit above it.
#![forbid(unsafe_code)]

pub use gander_code::Definition;
use gander_code::{Kind, Language, Outline};
use gander_count::Count;
use gander_detect::Format;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;

/// Bytes kept from the start and the end of the input for samples. Samples come only from these
/// bytes, so a line that crosses either edge is cut to the part inside it.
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
    /// The 1-based number and text of the generated marker or module doc that says what the
    /// input is, when samples are on and that line is not line 1.
    pub doc: Option<(usize, Vec<u8>)>,
    /// The definitions of a source file in a language [`gander_code`] knows, in the order they
    /// start, when samples are on; empty otherwise.
    pub outline: Vec<Definition>,
}

/// Reads `r` to the end, counting lines and bytes, detecting the format when `detect` is set,
/// and keeping up to `n` sample lines from each end. First and last samples never overlap.
/// With samples on, a source file whose extension names a known language also gets its
/// outline.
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
    if n > 0 {
        sampler.outline = Language::from_extension(extension(&source)).map(Outline::new);
    }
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
    outline: Option<Outline>,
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
            outline: None,
        }
    }

    /// Adds the next chunk of input.
    pub fn feed(&mut self, chunk: &[u8]) {
        self.count.feed(chunk);
        if let Some(outline) = &mut self.outline {
            outline.feed(chunk);
        }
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

    /// Returns the summary of everything fed, named `source`. Binary input gets no samples and
    /// no outline, and a CSV or TSV header row is never a sample.
    #[must_use]
    pub fn finish(mut self, source: String) -> Summary {
        let format = if self.detect {
            let whole = self.count.bytes() <= gander_detect::WINDOW as u64;
            match gander_detect::detect(&self.head, whole) {
                Format::Xml if embeds_html(extension(&source)) => Format::Text,
                format => format,
            }
        } else {
            Format::Text
        };
        let n = if format == Format::Binary { 0 } else { self.n };
        let skip = usize::from(format.header().is_some());
        let first: Vec<Vec<u8>> = split_lines(&self.head)
            .skip(skip)
            .take(n)
            .map(<[u8]>::to_vec)
            .collect();
        let k = self
            .count
            .lines()
            .saturating_sub((skip + first.len()) as u64)
            .min(n as u64) as usize;
        let mut last: Vec<Vec<u8>> = split_lines(self.tail.make_contiguous())
            .rev()
            .take(k)
            .map(<[u8]>::to_vec)
            .collect();
        last.reverse();
        let doc = if n > 0 {
            doc_line(&source, &self.head)
        } else {
            None
        };
        let outline = match self.outline {
            Some(outline) if format != Format::Binary => outline.finish(),
            _ => Vec::new(),
        };
        Summary {
            source,
            count: self.count,
            format,
            first,
            last,
            doc,
            outline,
        }
    }
}

/// Returns the generated marker or module doc of `head`, chosen by the extension of `source`,
/// when it is not on line 1. Reads only the first [`gander_detect::WINDOW`] bytes, as a
/// directory row's hint does, so the two agree.
fn doc_line(source: &str, head: &[u8]) -> Option<(usize, Vec<u8>)> {
    let head = &head[..head.len().min(gander_detect::WINDOW)];
    if gander_detect::is_binary(head) {
        return None;
    }
    let line = gander_code::meaningful_line(extension(source), head)?;
    (matches!(line.kind, Kind::Generated | Kind::Doc) && line.number > 1)
        .then(|| (line.number, line.text.to_vec()))
}

/// Returns whether files with extension `ext` mix HTML tags into another syntax, so an
/// opening tag does not make them XML.
fn embeds_html(ext: &str) -> bool {
    matches!(
        ext,
        "md" | "markdown" | "mdx" | "html" | "htm" | "vue" | "svelte"
    )
}

fn extension(source: &str) -> &str {
    Path::new(source)
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or("")
}

/// Tracks the last complete line of an input fed in chunks, keeping at most `cap` bytes of it.
///
/// A line is complete once its `\n` arrives; the ending, `\r\n` included, is not part of it.
/// A line longer than `cap` keeps its first `cap` bytes, and a `\r` among them stays.
///
/// # Examples
///
/// ```
/// use gander_summary::LastLine;
///
/// let mut last = LastLine::new(80);
/// last.feed(b"one\r\ntw");
/// last.feed(b"o\nthr");
/// assert_eq!(last.get(), Some(&b"two"[..]));
/// ```
#[derive(Debug, Clone)]
pub struct LastLine {
    cap: usize,
    last: Option<Vec<u8>>,
    // One byte past `cap`, so a `\r` right after `cap` bytes can still be told from content.
    open: Vec<u8>,
    open_long: bool,
}

impl LastLine {
    /// Returns a tracker that keeps at most `cap` bytes of the last complete line.
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            last: None,
            open: Vec::new(),
            open_long: false,
        }
    }

    /// Adds the next chunk of input.
    pub fn feed(&mut self, chunk: &[u8]) {
        let Some(end) = chunk.iter().rposition(|&b| b == b'\n') else {
            self.push(chunk);
            return;
        };
        let body = &chunk[..end];
        match body.iter().rposition(|&b| b == b'\n') {
            Some(start) => {
                self.open.clear();
                self.open_long = false;
                self.push(&body[start + 1..]);
            }
            None => self.push(body),
        }
        let mut line = std::mem::take(&mut self.open);
        if !self.open_long && line.last() == Some(&b'\r') {
            line.pop();
        }
        line.truncate(self.cap);
        if let Some(mut old) = self.last.replace(line) {
            old.clear();
            self.open = old;
        }
        self.open_long = false;
        self.push(&chunk[end + 1..]);
    }

    /// Returns the last complete line without its ending, or `None` while no line is complete.
    #[must_use]
    pub fn get(&self) -> Option<&[u8]> {
        self.last.as_deref()
    }

    fn push(&mut self, bytes: &[u8]) {
        let room = self.cap.saturating_add(1).saturating_sub(self.open.len());
        self.open.extend_from_slice(&bytes[..bytes.len().min(room)]);
        self.open_long |= bytes.len() > room;
    }
}

/// Splits on `\n`, dropping a `\r` before it and the empty piece after a final `\n`.
fn split_lines(b: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    let has_lines = !b.is_empty();
    let b = b.strip_suffix(b"\n").unwrap_or(b);
    b.split(|&c| c == b'\n')
        .filter(move |_| has_lines)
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
        assert_eq!(strs(&run(b"\n", 1).first), [""]);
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
    fn unbounded_samples_skip_the_header_and_do_not_overlap() {
        let s = scan("t".into(), &b"a,b\n1,2\n3,4\n"[..], usize::MAX, true).unwrap();
        assert_eq!(strs(&s.first), ["1,2", "3,4"]);
        assert!(s.last.is_empty());
    }

    #[test]
    fn line_longer_than_the_window_does_not_hide_the_next() {
        let mut input = vec![b'a'; WINDOW + 1];
        input.extend_from_slice(b"\nb\n");
        let s = run(&input, 2);
        assert_eq!(s.first.len(), 1);
        assert_eq!(strs(&s.last), ["b"]);
    }

    #[test]
    fn binary_has_no_samples() {
        let s = scan("t".into(), &b"\0\x01\n"[..], 3, true).unwrap();
        assert_eq!(s.format, Format::Binary);
        assert_eq!(s.count.lines(), 1);
        assert!(s.first.is_empty() && s.last.is_empty());
    }

    #[test]
    fn markup_that_embeds_html_is_not_xml() {
        let readme = b"<p align=\"center\">\n  <img src=\"logo.png\">\n</p>\n\n# Title\n";
        let format = |source: &str| scan(source.into(), &readme[..], 1, true).unwrap().format;
        assert_eq!(format("README.md"), Format::Text);
        assert_eq!(format("App.vue"), Format::Text);
        assert_eq!(format("feed.xml"), Format::Xml);
        assert_eq!(format("stdin"), Format::Xml);
    }

    fn doc(source: &str, input: &[u8], n: usize) -> Option<(usize, String)> {
        let s = scan(source.into(), input, n, true).unwrap();
        s.doc
            .map(|(no, text)| (no, String::from_utf8(text).unwrap()))
    }

    #[test]
    fn doc_off_line_one_is_kept() {
        let src = b"// Vendored from https://example.com/x\n//! Recoverable assertions.\nuse a;\n";
        assert_eq!(
            doc("assert.rs", src, 1),
            Some((2, "//! Recoverable assertions.".into()))
        );
    }

    #[test]
    fn doc_on_line_one_is_not_repeated() {
        assert_eq!(
            doc("walk.rs", b"//! Walking a directory.\nuse a;\n", 1),
            None
        );
    }

    #[test]
    fn code_line_is_never_a_doc() {
        assert_eq!(doc("v.py", b"import re\n\nEMPTY = ()\n", 1), None);
    }

    #[test]
    fn no_doc_without_samples() {
        let src = b"// Vendored\n//! Doc line.\n";
        assert_eq!(doc("assert.rs", src, 0), None);
    }

    #[test]
    fn binary_has_no_doc() {
        let src = b"// Vendored\n//! Doc line.\n\0";
        assert_eq!(doc("assert.rs", src, 1), None);
        let s = scan("assert.rs".into(), &src[..], 1, false).unwrap();
        assert_eq!(s.doc, None);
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

    #[test]
    fn source_file_with_samples_gets_its_outline() {
        let src = b"fn a() {\n}\nfn b() {}\n";
        let s = scan("lib.rs".into(), &src[..], 1, true).unwrap();
        let ranges: Vec<_> = s.outline.iter().map(|d| (d.line, d.end)).collect();
        assert_eq!(ranges, [(1, 2), (3, 3)]);
        assert!(
            scan("lib.rs".into(), &src[..], 0, true)
                .unwrap()
                .outline
                .is_empty()
        );
        assert!(
            scan("lib.txt".into(), &src[..], 1, true)
                .unwrap()
                .outline
                .is_empty()
        );
        let binary = b"fn a() {}\n\0";
        assert!(
            scan("lib.rs".into(), &binary[..], 1, true)
                .unwrap()
                .outline
                .is_empty()
        );
    }

    fn last(input: &[u8], cap: usize) -> Option<Vec<u8>> {
        let mut l = LastLine::new(cap);
        l.feed(input);
        l.get().map(<[u8]>::to_vec)
    }

    #[test]
    fn last_line_strips_crlf() {
        assert_eq!(last(b"a\r\nb\r\n", 8).as_deref(), Some(&b"b"[..]));
    }

    #[test]
    fn unterminated_line_is_not_the_last_line() {
        assert_eq!(last(b"a\nbc", 8).as_deref(), Some(&b"a"[..]));
        assert_eq!(last(b"abc", 8), None);
    }

    #[test]
    fn last_line_is_the_final_of_several_in_a_chunk() {
        assert_eq!(last(b"a\nbb\nccc\nd", 8).as_deref(), Some(&b"ccc"[..]));
    }

    #[test]
    fn chunking_does_not_change_the_last_line() {
        for input in [
            &b"a\r\nbb\r\nc"[..],
            b"one\ntwo\n",
            b"\r\n\r\n",
            b"abcdef\r\n",
        ] {
            let whole = last(input, 4);
            for at in 0..=input.len() {
                let (a, b) = input.split_at(at);
                let mut l = LastLine::new(4);
                l.feed(a);
                l.feed(b);
                assert_eq!(
                    l.get().map(<[u8]>::to_vec),
                    whole,
                    "{input:?} split at {at}"
                );
            }
        }
    }

    #[test]
    fn long_line_keeps_its_first_cap_bytes() {
        assert_eq!(last(b"abcdef\n", 3).as_deref(), Some(&b"abc"[..]));
        assert_eq!(last(b"ab\rc\r\n", 3).as_deref(), Some(&b"ab\r"[..]));
    }

    #[test]
    fn line_of_exactly_cap_bytes_strips_crlf() {
        assert_eq!(last(b"abc\r\n", 3).as_deref(), Some(&b"abc"[..]));
    }
}
