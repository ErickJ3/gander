//! Command-line entry point for `gander`.
#![forbid(unsafe_code)]

mod cli;

use clap::Parser;
use cli::{By, Cli, Command, InitArgs};
use gander_cli::{Config, Error, InitTarget, Input, Live, Status, Style, Terminal, UsageError};
use gander_tree::{Order, Query, Selection};
use std::env;
use std::io::{self, IsTerminal, Write};
use std::num::NonZeroUsize;
use std::process::ExitCode;

fn main() -> ExitCode {
    if let Some(level) = env::var_os("GANDER_LOG")
        && let Err(error) = gander_cli::init_logger(&level)
    {
        _ = writeln!(io::stderr(), "gander: {error}");
    }
    let cli = Cli::parse();
    let result = match cli.command {
        Some(Command::Init(args)) => init_target(&args).and_then(|t| gander_cli::init(&t)),
        None => summarize(cli),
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
                | Error::WriteSummary(_)
                | Error::Init(_)
                | Error::NoHome => ExitCode::FAILURE,
            }
        }
    }
}

fn summarize(cli: Cli) -> Result<Status, Error> {
    let selection = if cli.glob.is_empty() {
        None
    } else {
        Some(Selection::new(cli.glob).map_err(UsageError::from)?)
    };
    gander_cli::run(&Config {
        inputs: cli.files.into_iter().map(Input::from).collect(),
        stdin: terminal(&io::stdin()),
        stdout: terminal(&io::stdout()),
        label: cli.label,
        samples: cli.n,
        width: cli.width,
        max_output: NonZeroUsize::new(cli.max_output),
        if_empty: cli.if_empty,
        detect: !cli.no_detect,
        output: cli.output,
        style: if cli.json {
            Style::Json
        } else if cli.totals {
            Style::Totals
        } else {
            Style::Text
        },
        query: Query {
            selection,
            top: cli.top,
            order: match cli.by {
                By::Lines => Order::Lines,
                By::FanIn => Order::FanIn,
            },
        },
        live: cli.live.then(|| match terminal(&io::stderr()) {
            Terminal::Yes => Live::InPlace,
            Terminal::No => Live::Lines,
        }),
    })
}

fn init_target(args: &InitArgs) -> Result<InitTarget, Error> {
    Ok(if args.print {
        InitTarget::Print
    } else if args.agents {
        InitTarget::File("AGENTS.md".into())
    } else if args.global {
        let home = env::home_dir().ok_or(Error::NoHome)?;
        InitTarget::File(home.join(".claude").join("CLAUDE.md"))
    } else {
        InitTarget::File("CLAUDE.md".into())
    })
}

fn terminal(stream: &impl IsTerminal) -> Terminal {
    if stream.is_terminal() {
        Terminal::Yes
    } else {
        Terminal::No
    }
}
