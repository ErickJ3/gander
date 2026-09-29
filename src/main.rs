//! Command-line entry point for `gander`.

use clap::Parser;
use gander_cli::{Config, Error, Input, Status, Terminal, UsageError};
use std::env;
use std::io::{self, IsTerminal, Write};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::ExitCode;

/// Summarize a file or stream at a glance.
#[derive(Parser)]
#[command(version, about)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent command-line flags, not a state machine"
)]
struct Cli {
    /// Files to summarize; `-` reads stdin
    files: Vec<PathBuf>,

    /// Label this instance's summary in a pipeline
    #[arg(short = 'L', long, value_name = "NAME")]
    label: Option<String>,

    /// Sample N lines from the start and end
    #[arg(short = 'n', value_name = "N", default_value_t = 1)]
    n: usize,

    /// Update the summary while input is still arriving
    #[arg(short = 'l', long)]
    live: bool,

    /// Print the summary as JSON
    #[arg(long)]
    json: bool,

    /// Cut sample and column lines to N characters
    #[arg(long, value_name = "N", default_value_t = 120)]
    width: usize,

    /// Stop after N bytes of summaries; 0 means no limit
    #[arg(long, value_name = "N", default_value_t = 16384)]
    max_output: usize,

    /// Skip format detection
    #[arg(long)]
    no_detect: bool,

    /// Print a summary only if the input is empty
    #[arg(long)]
    if_empty: bool,

    /// Write the summary to FILE
    #[arg(short = 'o', value_name = "FILE")]
    output: Option<PathBuf>,
}

fn main() -> ExitCode {
    if let Some(level) = env::var_os("GANDER_LOG")
        && let Err(error) = gander_cli::init_logger(&level)
    {
        _ = writeln!(io::stderr(), "gander: {error}");
    }
    let cli = Cli::parse();
    // No detection yet, so --no-detect has nothing to skip.
    _ = cli.no_detect;
    let result = if cli.json {
        Err(UsageError::NotImplemented("--json").into())
    } else if cli.live {
        Err(UsageError::NotImplemented("--live").into())
    } else {
        gander_cli::run(&Config {
            inputs: cli.files.into_iter().map(Input::from).collect(),
            stdin: terminal(&io::stdin()),
            stdout: terminal(&io::stdout()),
            label: cli.label,
            samples: cli.n,
            width: cli.width,
            max_output: NonZeroUsize::new(cli.max_output),
            if_empty: cli.if_empty,
            output: cli.output,
        })
    };
    match result {
        Ok(Status::Complete | Status::DownstreamClosed) => ExitCode::SUCCESS,
        Ok(Status::InputsFailed) => ExitCode::FAILURE,
        Err(error) => {
            _ = writeln!(io::stderr(), "gander: {}", error.chain());
            match error {
                Error::Usage(_) => ExitCode::from(2),
                Error::CreateOutput { .. }
                | Error::Read { .. }
                | Error::ReadTree { .. }
                | Error::WriteStdout(_)
                | Error::WriteSummary(_) => ExitCode::FAILURE,
            }
        }
    }
}

fn terminal(stream: &impl IsTerminal) -> Terminal {
    if stream.is_terminal() {
        Terminal::Yes
    } else {
        Terminal::No
    }
}
