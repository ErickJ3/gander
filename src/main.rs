mod summary;

use std::fs::File;
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

/// Summarize a file or stream at a glance.
#[derive(Parser)]
#[command(version, about)]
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
    let cli = Cli::parse();
    // No detection yet, so --no-detect has nothing to skip.
    _ = cli.no_detect;
    if cli.json {
        return usage("--json is not implemented yet");
    }
    if cli.live {
        return usage("--live is not implemented yet");
    }

    let stdin_is_tty = io::stdin().is_terminal();
    let inputs = if !cli.files.is_empty() {
        cli.files.clone()
    } else if stdin_is_tty {
        return usage("no input (pass a FILE or pipe data in)");
    } else if !io::stdout().is_terminal() {
        return usage("passthrough mode is not implemented yet");
    } else {
        vec![PathBuf::from("-")]
    };
    if stdin_is_tty && inputs.iter().any(|p| p.as_os_str() == "-") {
        return usage("stdin is a terminal; pipe data in instead");
    }

    let mut out: Box<dyn Write> = match &cli.output {
        Some(path) => match File::create(path) {
            Ok(f) => Box::new(BufWriter::new(f)),
            Err(e) => {
                eprintln!("gander: {}: {e}", path.display());
                return ExitCode::FAILURE;
            }
        },
        None => Box::new(io::stdout().lock()),
    };

    let mut failed = false;
    let mut written = 0;
    for (i, path) in inputs.iter().enumerate() {
        let scanned = if path.as_os_str() == "-" {
            let source = cli.label.clone().unwrap_or_else(|| "stdin".into());
            summary::scan(source, io::stdin().lock(), cli.n)
        } else {
            File::open(path).and_then(|f| summary::scan(path.display().to_string(), f, cli.n))
        };
        let s = match scanned {
            Ok(s) => s,
            Err(e) => {
                eprintln!("gander: {}: {e}", path.display());
                failed = true;
                continue;
            }
        };
        if cli.if_empty && s.bytes > 0 {
            continue;
        }
        let text = summary::render(&s, cli.width);
        if cli.max_output > 0 && written + text.len() > cli.max_output {
            let skipped = inputs.len() - i;
            let noun = if skipped == 1 { "input" } else { "inputs" };
            let notice = format!("… skipped {skipped} {noun} (--max-output)\n");
            if let Err(e) = out.write_all(notice.as_bytes()) {
                return write_failed(e);
            }
            break;
        }
        written += text.len();
        if let Err(e) = out.write_all(text.as_bytes()) {
            return write_failed(e);
        }
    }
    if let Err(e) = out.flush() {
        return write_failed(e);
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn usage(msg: &str) -> ExitCode {
    eprintln!("gander: {msg}");
    ExitCode::from(2)
}

/// A closed stdout means downstream stopped reading, which is not an error.
fn write_failed(e: io::Error) -> ExitCode {
    if e.kind() == io::ErrorKind::BrokenPipe {
        return ExitCode::SUCCESS;
    }
    eprintln!("gander: {e}");
    ExitCode::FAILURE
}
