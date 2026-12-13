//! Summary mode: one file or directory summary per input, written to stdout or `-o FILE`.

use crate::Status;
use crate::config::{Config, Input, Style};
use crate::error::Error;
use crate::live;
use crate::report;
use gander_render::Admitted;
use gander_render::Budget;
use gander_summary::Summary;
use gander_tree::Selection;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

/// Summarizes each of `inputs` in order.
///
/// An input that cannot be read is reported on stderr and skipped, and the run ends in
/// [`Status::InputsFailed`].
pub(crate) fn run(inputs: &[Input], config: &Config) -> Result<Status, Error> {
    let mut out = report::destination(config.output.as_deref(), io::stdout().lock())?;
    match write_summaries(inputs, config, &mut out) {
        Ok(status) => Ok(status),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
            log::debug!("summary destination closed, stopping early");
            Ok(Status::DownstreamClosed)
        }
        Err(e) => Err(Error::WriteSummary(e)),
    }
}

fn write_summaries(inputs: &[Input], config: &Config, out: &mut dyn Write) -> io::Result<Status> {
    let mut budget = Budget::new(config.max_output);
    let mut status = Status::Complete;
    for (i, input) in inputs.iter().enumerate() {
        let text = match input {
            Input::Path(path) if fs::metadata(path).is_ok_and(|m| m.is_dir()) => {
                log::debug!("{input}: reading as a directory");
                directory(input, path, config, &mut budget, &mut status)
            }
            Input::Path(_) | Input::Stdin => {
                log::debug!("{input}: reading as a file");
                file(input, config, &mut budget, &mut status)
            }
        };
        match text {
            None => {}
            Some(Admitted::Complete(text)) => out.write_all(text.as_bytes())?,
            Some(Admitted::Skipped) => {
                log::debug!("{input}: summary refused by --max-output");
                out.write_all(skipped(config.style, inputs.len() - i).as_bytes())?;
                break;
            }
            Some(Admitted::Cut(text)) => {
                log::debug!("{input}: summary cut by --max-output");
                out.write_all(text.as_bytes())?;
                let rest = inputs.len() - i - 1;
                if rest > 0 {
                    out.write_all(skipped(config.style, rest).as_bytes())?;
                }
                break;
            }
        }
    }
    out.flush()?;
    Ok(status)
}

/// Returns the file summary of `input`, or `None` when it fails or `--if-empty` drops it. A
/// summary over `--max-output` is tried again without its outline before it is skipped.
fn file(
    input: &Input,
    config: &Config,
    budget: &mut Budget,
    status: &mut Status,
) -> Option<Admitted> {
    let mut s = match scan(input, config) {
        Ok(s) => s,
        Err(source) => {
            fail(
                &Error::Read {
                    input: input.clone(),
                    source,
                },
                status,
            );
            return None;
        }
    };
    if config.if_empty && s.count.bytes() > 0 {
        return None;
    }
    // `--max-output 0` asks for everything, the whole outline included.
    let outline_rows = config.max_output.map(|_| gander_render::OUTLINE_ROWS);
    let render = |s: &Summary| match config.style {
        Style::Text => gander_render::summary(s, config.width, outline_rows),
        Style::Totals => gander_render::header(s),
        Style::Json => gander_render::json::file(s, config.width, false, outline_rows),
    };
    let text = render(&s);
    if budget.admit(text.len()) {
        return Some(Admitted::Complete(text));
    }
    if s.outline.is_empty() {
        return Some(Admitted::Skipped);
    }
    log::debug!("{input}: outline dropped by --max-output");
    s.outline.clear();
    let text = render(&s);
    Some(if budget.admit(text.len()) {
        Admitted::Complete(text)
    } else {
        Admitted::Skipped
    })
}

/// Returns the directory summary of `path`, or `None` when it cannot be listed or
/// `--if-empty` drops it. Entries inside it that cannot be read are reported, and the
/// summary still returned.
fn directory(
    input: &Input,
    path: &Path,
    config: &Config,
    budget: &mut Budget,
    status: &mut Status,
) -> Option<Admitted> {
    let walked = match gander_tree::walk(path, &config.query) {
        Ok(walked) => walked,
        Err(source) => {
            fail(
                &Error::Read {
                    input: input.clone(),
                    source,
                },
                status,
            );
            return None;
        }
    };
    let listing = walked.tree.into_listing();
    if let Some((first, source)) = walked.first_failure {
        let error = Error::ReadTree {
            input: input.clone(),
            failed: listing.totals.unreadable,
            first,
            source,
        };
        fail(&error, status);
    }
    if config.if_empty && listing.totals.bytes > 0 {
        return None;
    }
    let glob = config.query.selection.as_ref().map(Selection::patterns);
    Some(match config.style {
        Style::Text => gander_render::directory(&listing, glob, config.width, budget),
        Style::Totals => gander_render::directory_header(&listing, glob, config.width, budget),
        Style::Json => gander_render::json::directory(&listing, glob, config.width, budget),
    })
}

fn skipped(style: Style, inputs: usize) -> String {
    match style {
        Style::Text | Style::Totals => gander_render::skipped(inputs),
        Style::Json => gander_render::json::skipped(inputs),
    }
}

/// Reports `error` on stderr; the run goes on and ends in [`Status::InputsFailed`].
fn fail(error: &Error, status: &mut Status) {
    _ = writeln!(io::stderr(), "gander: {}", error.chain());
    *status = Status::InputsFailed;
}

fn scan(input: &Input, config: &Config) -> io::Result<Summary> {
    // The header alone shows no samples.
    let samples = match config.style {
        Style::Totals => 0,
        Style::Text | Style::Json => config.samples,
    };
    match input {
        Input::Stdin => {
            let source = config.label.as_deref().unwrap_or("stdin");
            let Some(live) = config.live else {
                return gander_summary::scan(
                    source.to_owned(),
                    io::stdin().lock(),
                    samples,
                    config.detect,
                );
            };
            let mut reader = live::spawn(live, source, config.width)?;
            let scanned =
                gander_summary::scan(source.to_owned(), &mut reader, samples, config.detect);
            reader.finish();
            scanned
        }
        Input::Path(path) => File::open(path).and_then(|f| {
            gander_summary::scan(path.display().to_string(), f, samples, config.detect)
        }),
    }
}
