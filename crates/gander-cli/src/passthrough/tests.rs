//! Unit tests for the passthrough copy loop, with readers and writers that fail on cue.

use super::*;
use gander_count::Count;

/// Fails its first read with `Interrupted`, then reads from `inner`.
struct InterruptedOnce<R> {
    interrupted: bool,
    inner: R,
}

impl<R: Read> Read for InterruptedOnce<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.interrupted {
            self.interrupted = true;
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.inner.read(buf)
    }
}

struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("disk gone"))
    }
}

/// Accepts `room` bytes, then fails every write with `kind`.
struct FailingWriter {
    written: Vec<u8>,
    room: usize,
    kind: io::ErrorKind,
}

impl Write for FailingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = buf.len().min(self.room - self.written.len());
        if n == 0 {
            return Err(self.kind.into());
        }
        self.written.extend_from_slice(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn copies_binary_and_unterminated_input_exactly() {
    let input = b"\0\xff\r\na\r\nlast";
    let mut out = Vec::new();
    let copied = copy(&input[..], &mut out, Sampler::new(0, false)).unwrap();
    assert_eq!(out, input);
    assert!(matches!(copied, Copied::Complete(s) if s.count() == Count::of(input)));
    assert_eq!(Count::of(input).lines(), 3);
}

#[test]
fn copies_input_larger_than_the_buffer() {
    let input: Vec<u8> = (0..=255).cycle().take(5 * BUF + 7).collect();
    let mut out = Vec::new();
    let copied = copy(&input[..], &mut out, Sampler::new(0, false)).unwrap();
    assert!(out == input, "output differs from input");
    assert!(matches!(copied, Copied::Complete(s) if s.count() == Count::of(&input)));
}

#[test]
fn retries_an_interrupted_read() {
    let reader = InterruptedOnce {
        interrupted: false,
        inner: &b"a\n"[..],
    };
    let mut out = Vec::new();
    assert!(matches!(
        copy(reader, &mut out, Sampler::new(0, false)).unwrap(),
        Copied::Complete(s) if s.count() == Count::of(b"a\n")
    ));
    assert_eq!(out, b"a\n");
}

#[test]
fn broken_pipe_is_downstream_closed_with_written_counts() {
    let input = vec![b'y'; 3 * BUF];
    let writer = FailingWriter {
        written: Vec::new(),
        room: BUF + 10,
        kind: io::ErrorKind::BrokenPipe,
    };
    assert!(matches!(
        copy(&input[..], writer, Sampler::new(0, false)).unwrap(),
        Copied::DownstreamClosed(s) if s.count() == Count::of(&input[..BUF])
    ));
}

#[test]
fn other_write_errors_are_write_errors() {
    let writer = FailingWriter {
        written: Vec::new(),
        room: 0,
        kind: io::ErrorKind::StorageFull,
    };
    assert!(matches!(
        copy(&b"a\n"[..], writer, Sampler::new(0, false)),
        Err(CopyError::Write(e)) if e.kind() == io::ErrorKind::StorageFull
    ));
}

#[test]
fn read_errors_are_read_errors() {
    assert!(matches!(
        copy(FailingReader, Vec::new(), Sampler::new(0, false)),
        Err(CopyError::Read(e)) if e.to_string() == "disk gone"
    ));
}

#[test]
fn samples_cover_only_written_chunks() {
    let mut input = b"first\n".repeat(BUF / 6);
    input.extend_from_slice(&b"never\n".repeat(BUF));
    let writer = FailingWriter {
        written: Vec::new(),
        room: BUF,
        kind: io::ErrorKind::BrokenPipe,
    };
    let Ok(Copied::DownstreamClosed(sampler)) = copy(&input[..], writer, Sampler::new(1, false))
    else {
        unreachable!("the writer closes after one chunk");
    };
    let s = sampler.finish("t".into());
    assert_eq!(s.count, Count::of(&input[..BUF]));
    assert_eq!(s.first, [b"first"]);
    // The written chunk ends four bytes into the first `never` line.
    assert_eq!(s.last, [b"neve"]);
}
