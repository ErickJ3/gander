//! Live mode: reads stdin on a thread and shows a status line on stderr while input arrives.

mod ticker;

use crate::config::Live;
use gander_count::Count;
use gander_summary::LastLine;
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Instant;
use ticker::Ticker;

/// Bytes read from stdin per chunk.
const BUF: usize = 64 * 1024;

/// Chunks the reader thread may get ahead of the consumer, bounding memory on a slow stdout.
const QUEUE: usize = 2;

/// Starts reading stdin on its own thread and returns the reader that receives it, writing
/// status lines for `label` cut to `width` on stderr as `live` says.
///
/// The thread is never joined: when stdout closes early it may still be blocked on stdin, and
/// the process exit ends it.
///
/// # Errors
///
/// Returns the error from the OS when the thread cannot be started.
pub(crate) fn spawn(
    live: Live,
    label: &str,
    width: usize,
) -> io::Result<LiveReader<'_, io::Stderr>> {
    let (tx, rx) = mpsc::sync_channel(QUEUE);
    // Read buffers come back once consumed, so a fast stream does not allocate per chunk.
    let (spent, reuse) = mpsc::channel::<Vec<u8>>();
    thread::Builder::new().name("stdin".into()).spawn(move || {
        let mut stdin = io::stdin().lock();
        loop {
            let mut buf = reuse.try_recv().unwrap_or_default();
            buf.resize(BUF, 0);
            match stdin.read(&mut buf) {
                Ok(0) => return,
                Ok(k) => buf.truncate(k),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    _ = tx.send(Err(e));
                    return;
                }
            }
            if tx.send(Ok(buf)).is_err() {
                return;
            }
        }
    })?;
    let chunks = Chunks { rx, spent };
    Ok(LiveReader::new(
        chunks,
        live,
        label,
        width,
        Instant::now(),
        io::stderr(),
    ))
}

/// The two ends of the reader thread's channels the consumer holds.
#[derive(Debug)]
struct Chunks {
    rx: Receiver<io::Result<Vec<u8>>>,
    /// Returns consumed buffers; sending fails harmlessly once the thread has ended.
    spent: Sender<Vec<u8>>,
}

/// Stdin as the copy and scan loops read it under `-l`, writing status lines on the side.
#[derive(Debug)]
pub(crate) struct LiveReader<'a, W> {
    chunks: Chunks,
    pending: Vec<u8>,
    pos: usize,
    live: Live,
    ticker: Ticker,
    label: &'a str,
    width: usize,
    count: Count,
    last: LastLine,
    stderr: W,
    screen: Screen,
}

/// What the status lines have left on stderr.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// Nothing to erase.
    Clean,
    /// An in-place status is on the terminal row.
    Drawn,
    /// A status write failed, so nothing more is written.
    Failed,
}

impl<'a, W: Write> LiveReader<'a, W> {
    fn new(
        chunks: Chunks,
        live: Live,
        label: &'a str,
        width: usize,
        start: Instant,
        stderr: W,
    ) -> Self {
        Self {
            chunks,
            pending: Vec::new(),
            pos: 0,
            live,
            ticker: Ticker::new(live, start),
            label,
            width,
            count: Count::default(),
            last: LastLine::new(width.saturating_add(1).saturating_mul(4)),
            stderr,
            screen: Screen::Clean,
        }
    }

    /// Erases the status line when one was drawn in place, so the summary or error that
    /// follows starts on a clean row.
    pub(crate) fn finish(&mut self) {
        if self.screen == Screen::Drawn {
            self.emit(b"\r\x1b[K", Screen::Clean);
        }
    }

    /// Takes `chunk` as the bytes to hand out next, writing a status first when one is due,
    /// so a stream that never pauses still gets its statuses.
    fn receive(&mut self, chunk: Vec<u8>) {
        self.count.feed(&chunk);
        self.last.feed(&chunk);
        let spent = std::mem::replace(&mut self.pending, chunk);
        _ = self.chunks.spent.send(spent);
        self.pos = 0;
        let now = Instant::now();
        if now >= self.ticker.deadline() {
            self.status(now);
        }
    }

    fn status(&mut self, now: Instant) {
        let Some(rate) = self.ticker.tick(now, self.count) else {
            return;
        };
        if self.screen == Screen::Failed {
            return;
        }
        let line = gander_render::live(self.label, self.count, rate, self.last.get(), self.width);
        let (framed, after) = match self.live {
            Live::InPlace => (format!("\r{line}\x1b[K"), Screen::Drawn),
            Live::Lines => (format!("{line}\n"), Screen::Clean),
        };
        self.emit(framed.as_bytes(), after);
    }

    /// Writes `bytes` to stderr, leaving the screen `after`. A failure is remembered and never
    /// returned: status lines must not change the exit status.
    fn emit(&mut self, bytes: &[u8], after: Screen) {
        self.screen = match self
            .stderr
            .write_all(bytes)
            .and_then(|()| self.stderr.flush())
        {
            Ok(()) => after,
            Err(e) => {
                log::debug!("status line not written, no more will be: {e}");
                Screen::Failed
            }
        };
    }
}

impl<W: Write> Read for LiveReader<'_, W> {
    /// Waits for input until the next status is due, writing the status when it is.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some(rest) = self.pending.get(self.pos..).filter(|r| !r.is_empty()) {
                let k = rest.len().min(buf.len());
                buf[..k].copy_from_slice(&rest[..k]);
                self.pos += k;
                return Ok(k);
            }
            let wait = self
                .ticker
                .deadline()
                .saturating_duration_since(Instant::now());
            match self.chunks.rx.recv_timeout(wait) {
                Ok(Ok(chunk)) => self.receive(chunk),
                Ok(Err(e)) => return Err(e),
                Err(RecvTimeoutError::Timeout) => self.status(Instant::now()),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
    }
}

#[cfg(test)]
mod tests;
