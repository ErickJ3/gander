//! Passthrough mode: copy stdin to stdout unchanged, then summarize what passed.

use crate::config::{Config, Input};
use crate::count::Count;
use crate::error::Error;
use crate::report::{self, Budget};
use crate::{Status, render};
use std::io::{self, Read, Write};

/// Bytes read and written per step.
const BUF: usize = 64 * 1024;

/// How a copy ended when neither side failed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Copied {
    /// The reader hit end of input and everything was written and flushed.
    Complete(Count),
    /// The writer's reader went away; counts are a lower bound, covering the whole chunks
    /// written before that.
    DownstreamClosed(Count),
}

/// A copy failure, split by side so the error names stdin or stdout.
#[derive(Debug)]
pub(crate) enum CopyError {
    Read(io::Error),
    Write(io::Error),
}

/// Copies stdin to stdout, then writes the summary line to stderr or `-o FILE`.
///
/// The `-o` file is created before anything is copied, so a bad path copies nothing.
/// A closed stdout stops the copy and writes a partial summary instead. A closed summary
/// pipe drops the summary and ends the run as [`Status::DownstreamClosed`], since it is
/// often the same pipe as stdout (`2>&1`).
pub(crate) fn run(config: &Config) -> Result<Status, Error> {
    let mut out = report::destination(config.output.as_deref(), io::stderr().lock())?;
    let label = config.label.as_deref().unwrap_or("stdin");
    let (status, mut text) = match copy(io::stdin().lock(), io::stdout().lock()) {
        Ok(Copied::Complete(count)) => {
            log::debug!("copy complete: {} bytes", count.bytes());
            if config.if_empty && count.bytes() > 0 {
                return Ok(Status::Complete);
            }
            (Status::Complete, render::passthrough(label, count))
        }
        Ok(Copied::DownstreamClosed(count)) => {
            log::debug!(
                "stdout closed, copy stopped after at least {} bytes",
                count.bytes()
            );
            // `copy` writes only after reading bytes, so the input was not empty even when
            // `count` is zero.
            if config.if_empty {
                return Ok(Status::DownstreamClosed);
            }
            (Status::DownstreamClosed, render::partial(label, count))
        }
        Err(CopyError::Read(source)) => {
            return Err(Error::Read {
                input: Input::Stdin,
                source,
            });
        }
        Err(CopyError::Write(e)) => return Err(Error::WriteStdout(e)),
    };
    if !Budget::new(config.max_output).admit(text.len()) {
        log::debug!("{label}: summary refused by --max-output");
        text = render::skipped(1);
    }
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => Ok(status),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
            log::debug!("summary destination closed, summary dropped");
            Ok(Status::DownstreamClosed)
        }
        Err(e) => Err(Error::WriteSummary(e)),
    }
}

/// Copies `reader` to `writer` byte for byte, counting what was written.
///
/// Each chunk is written before it is counted, so counts never include bytes the writer
/// refused. A `BrokenPipe` from the writer ends the copy as [`Copied::DownstreamClosed`].
pub(crate) fn copy(mut reader: impl Read, mut writer: impl Write) -> Result<Copied, CopyError> {
    let mut buf = vec![0; BUF];
    let mut count = Count::default();
    loop {
        let k = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(CopyError::Read(e)),
        };
        let chunk = &buf[..k];
        if let Err(e) = writer.write_all(chunk) {
            return write_failed(e, count);
        }
        count.feed(chunk);
    }
    match writer.flush() {
        Ok(()) => Ok(Copied::Complete(count)),
        Err(e) => write_failed(e, count),
    }
}

fn write_failed(e: io::Error, count: Count) -> Result<Copied, CopyError> {
    if e.kind() == io::ErrorKind::BrokenPipe {
        Ok(Copied::DownstreamClosed(count))
    } else {
        Err(CopyError::Write(e))
    }
}

#[cfg(test)]
mod tests;
