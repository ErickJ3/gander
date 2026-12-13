//! Passthrough mode: copy stdin to stdout unchanged, then summarize what passed.

use crate::Status;
use crate::config::{Config, Input, Style};
use crate::error::Error;
use crate::live;
use crate::report;
use gander_render::Budget;
use gander_summary::Sampler;
use std::io::{self, Read, Write};

/// Bytes read and written per step.
const BUF: usize = 64 * 1024;

/// How a copy ended when neither side failed, with the sampler fed every byte written.
#[derive(Debug)]
pub(crate) enum Copied {
    /// The reader hit end of input and everything was written and flushed.
    Complete(Sampler),
    /// The writer's reader went away; counts are a lower bound, covering the whole chunks
    /// written before that.
    DownstreamClosed(Sampler),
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
    // Text output shows no samples, so it pays only for counting.
    let samples = match config.style {
        Style::Text | Style::Totals => 0,
        Style::Json => config.samples,
    };
    let sampler = Sampler::new(samples, false);
    let copied = match config.live {
        None => copy(io::stdin().lock(), io::stdout().lock(), sampler),
        Some(live) => {
            let mut reader =
                live::spawn(live, label, config.width).map_err(|source| Error::Read {
                    input: Input::Stdin,
                    source,
                })?;
            let copied = copy(&mut reader, io::stdout().lock(), sampler);
            reader.finish();
            copied
        }
    };
    let (status, mut text) = match copied {
        Ok(Copied::Complete(sampler)) => {
            let count = sampler.count();
            log::debug!("copy complete: {} bytes", count.bytes());
            if config.if_empty && count.bytes() > 0 {
                return Ok(Status::Complete);
            }
            let text = match config.style {
                Style::Text | Style::Totals => gander_render::passthrough(label, count),
                Style::Json => gander_render::json::file(
                    &sampler.finish(label.to_owned()),
                    config.width,
                    false,
                    None,
                ),
            };
            (Status::Complete, text)
        }
        Ok(Copied::DownstreamClosed(sampler)) => {
            log::debug!(
                "stdout closed, copy stopped after at least {} bytes",
                sampler.count().bytes()
            );
            // `copy` writes only after reading bytes, so the input was not empty even when
            // the count is zero.
            if config.if_empty {
                return Ok(Status::DownstreamClosed);
            }
            let text = match config.style {
                Style::Text | Style::Totals => gander_render::partial(label, sampler.count()),
                Style::Json => gander_render::json::file(
                    &sampler.finish(label.to_owned()),
                    config.width,
                    true,
                    None,
                ),
            };
            (Status::DownstreamClosed, text)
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
        text = match config.style {
            Style::Text | Style::Totals => gander_render::skipped(1),
            Style::Json => gander_render::json::skipped(1),
        };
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

/// Copies `reader` to `writer` byte for byte, feeding `sampler` what was written.
///
/// Each chunk is written before it is fed, so counts never include bytes the writer
/// refused. A `BrokenPipe` from the writer ends the copy as [`Copied::DownstreamClosed`].
pub(crate) fn copy(
    mut reader: impl Read,
    mut writer: impl Write,
    mut sampler: Sampler,
) -> Result<Copied, CopyError> {
    let mut buf = vec![0; BUF];
    loop {
        let k = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(CopyError::Read(e)),
        };
        let chunk = &buf[..k];
        if let Err(e) = writer.write_all(chunk) {
            return write_failed(e, sampler);
        }
        sampler.feed(chunk);
    }
    match writer.flush() {
        Ok(()) => Ok(Copied::Complete(sampler)),
        Err(e) => write_failed(e, sampler),
    }
}

fn write_failed(e: io::Error, sampler: Sampler) -> Result<Copied, CopyError> {
    if e.kind() == io::ErrorKind::BrokenPipe {
        Ok(Copied::DownstreamClosed(sampler))
    } else {
        Err(CopyError::Write(e))
    }
}

#[cfg(test)]
mod tests;
