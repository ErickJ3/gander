//! File-summary mode: one summary per input, written to stdout or `-o FILE`.

use crate::config::{Config, Input};
use crate::error::Error;
use crate::report::{self, Budget};
use crate::summary::{self, Summary};
use crate::{Status, render};
use std::fs::File;
use std::io::{self, Write};

/// Summarizes each of `inputs` in order.
///
/// An input that cannot be read is reported on stderr and skipped, and the run ends in
/// [`Status::InputsFailed`].
pub(crate) fn run(inputs: &[Input], config: &Config) -> Result<Status, Error> {
    let mut out = report::destination(config.output.as_deref(), io::stdout().lock())?;
    match write_summaries(inputs, config, &mut out) {
        Ok(status) => Ok(status),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(Status::DownstreamClosed),
        Err(e) => Err(Error::WriteSummary(e)),
    }
}

fn write_summaries(inputs: &[Input], config: &Config, out: &mut dyn Write) -> io::Result<Status> {
    let mut budget = Budget::new(config.max_output);
    let mut status = Status::Complete;
    for (i, input) in inputs.iter().enumerate() {
        let s = match scan(input, config) {
            Ok(s) => s,
            Err(source) => {
                let error = Error::Read {
                    input: input.clone(),
                    source,
                };
                _ = writeln!(io::stderr(), "gander: {}", error.chain());
                status = Status::InputsFailed;
                continue;
            }
        };
        if config.if_empty && s.count.bytes() > 0 {
            continue;
        }
        let text = render::summary(&s, config.width);
        if !budget.admit(text.len()) {
            out.write_all(render::skipped(inputs.len() - i).as_bytes())?;
            break;
        }
        out.write_all(text.as_bytes())?;
    }
    out.flush()?;
    Ok(status)
}

fn scan(input: &Input, config: &Config) -> io::Result<Summary> {
    match input {
        Input::Stdin => {
            let source = config.label.as_deref().unwrap_or("stdin");
            summary::scan(source.to_owned(), io::stdin().lock(), config.samples)
        }
        Input::Path(path) => File::open(path)
            .and_then(|f| summary::scan(path.display().to_string(), f, config.samples)),
    }
}
