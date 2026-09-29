//! Unit tests for the live reader, fed through a hand-held channel and writing into a `Vec`.

use super::*;
use std::sync::mpsc::{self, SyncSender};
use std::time::Duration;

type Feed = SyncSender<io::Result<Vec<u8>>>;

fn reader<W: Write>(live: Live, start: Instant, stderr: W) -> (Feed, LiveReader<'static, W>) {
    let (tx, rx) = mpsc::sync_channel(8);
    let chunks = Chunks {
        rx,
        spent: mpsc::channel().0,
    };
    (
        tx,
        LiveReader::new(chunks, live, "stdin", 120, start, stderr),
    )
}

fn past() -> Instant {
    Instant::now()
        .checked_sub(Duration::from_secs(100))
        .unwrap()
}

fn read_all(r: &mut impl Read, size: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = vec![0; size];
    loop {
        match r.read(&mut buf)? {
            0 => return Ok(out),
            k => out.extend_from_slice(&buf[..k]),
        }
    }
}

#[test]
fn chunks_are_read_in_order_into_a_smaller_buffer() {
    let (tx, mut r) = reader(Live::InPlace, Instant::now(), Vec::new());
    tx.send(Ok(b"hello".to_vec())).unwrap();
    tx.send(Ok(b"\0\xff\r\n".to_vec())).unwrap();
    drop(tx);
    assert_eq!(read_all(&mut r, 3).unwrap(), b"hello\0\xff\r\n");
    assert_eq!(r.read(&mut [0; 4]).unwrap(), 0);
    r.finish();
    assert!(r.stderr.is_empty());
}

#[test]
fn sent_error_is_returned() {
    let (tx, mut r) = reader(Live::InPlace, Instant::now(), Vec::new());
    tx.send(Err(io::Error::other("disk gone"))).unwrap();
    let e = r.read(&mut [0; 4]).unwrap_err();
    assert_eq!(e.to_string(), "disk gone");
}

#[test]
fn in_place_status_is_redrawn_then_erased() {
    let (tx, mut r) = reader(Live::InPlace, past(), Vec::new());
    tx.send(Ok(b"a\n".to_vec())).unwrap();
    drop(tx);
    assert_eq!(read_all(&mut r, 64).unwrap(), b"a\n");
    assert_eq!(
        r.stderr,
        b"\r[stdin] 1 line \xc2\xb7 0 lines/s \xc2\xb7 last: a\x1b[K"
    );
    r.finish();
    assert!(r.stderr.ends_with(b"\x1b[K\r\x1b[K"));
}

#[test]
fn plain_status_is_a_line_and_not_erased() {
    let (tx, mut r) = reader(Live::Lines, past(), Vec::new());
    tx.send(Ok(b"a\n".to_vec())).unwrap();
    drop(tx);
    read_all(&mut r, 64).unwrap();
    r.finish();
    assert_eq!(
        r.stderr,
        "[stdin] 1 line · 0 lines/s · last: a\n".as_bytes()
    );
}

/// Fails its first write, then counts the bytes of every later one.
#[derive(Debug, Default)]
struct FailsOnce {
    failed: bool,
    later: usize,
}

impl Write for FailsOnce {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.failed {
            self.failed = true;
            return Err(io::Error::other("stderr gone"));
        }
        self.later += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn failed_status_write_stops_statuses_but_not_the_data() {
    let (tx, mut r) = reader(Live::InPlace, past(), FailsOnce::default());
    tx.send(Ok(b"a\n".to_vec())).unwrap();
    assert_eq!(r.read(&mut [0; 64]).unwrap(), 2);
    assert_eq!(r.screen, Screen::Failed);
    r.ticker = Ticker::new(Live::InPlace, past());
    tx.send(Ok(b"b\n".to_vec())).unwrap();
    drop(tx);
    assert_eq!(read_all(&mut r, 64).unwrap(), b"b\n");
    r.finish();
    assert_eq!(r.stderr.later, 0);
}
