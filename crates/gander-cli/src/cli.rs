//! Command-line arguments, owned by the binary.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::num::NonZeroUsize;
use std::path::PathBuf;

/// Summarize a file or stream at a glance.
#[derive(Parser)]
#[command(version, about, args_conflicts_with_subcommands = true)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent command-line flags, not a state machine"
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,

    /// Files to summarize; `-` reads stdin
    pub(crate) files: Vec<PathBuf>,

    /// Label this instance's summary in a pipeline
    #[arg(short = 'L', long, value_name = "NAME")]
    pub(crate) label: Option<String>,

    /// Sample N lines from the start and end
    #[arg(short = 'n', value_name = "N", default_value_t = 1)]
    pub(crate) n: usize,

    /// Update the summary while input is still arriving
    #[arg(short = 'l', long, conflicts_with_all = ["files", "json", "if_empty"])]
    pub(crate) live: bool,

    /// Print only the header line of each summary
    #[arg(short = 's', long, conflicts_with_all = ["top", "by", "json"])]
    pub(crate) totals: bool,

    /// Print the summary as JSON
    #[arg(long)]
    pub(crate) json: bool,

    /// Cut sample and column lines to N characters
    #[arg(long, value_name = "N", default_value_t = 120)]
    pub(crate) width: usize,

    /// Stop after N bytes of summaries; 0 means no limit
    #[arg(long, value_name = "N", default_value_t = 16384)]
    pub(crate) max_output: usize,

    /// Skip format detection
    #[arg(long)]
    pub(crate) no_detect: bool,

    /// Print a summary only if the input is empty
    #[arg(long)]
    pub(crate) if_empty: bool,

    /// Write the summary to FILE
    #[arg(short = 'o', value_name = "FILE")]
    pub(crate) output: Option<PathBuf>,

    /// In directories, count only files matching PATTERN; `!` excludes, repeatable
    #[arg(long, value_name = "PATTERN")]
    pub(crate) glob: Vec<String>,

    /// In directories, list the K files with the most lines
    #[arg(long, value_name = "K")]
    pub(crate) top: Option<NonZeroUsize>,

    /// In directories, rank files by lines or by fan-in, the other files importing each
    #[arg(long, value_name = "ORDER", value_enum, default_value_t = By::Lines)]
    pub(crate) by: By,
}

/// What `--top` ranks by.
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum By {
    Lines,
    FanIn,
}

/// A subcommand, recognized only as the first argument.
#[derive(Subcommand)]
pub(crate) enum Command {
    /// Write rules that make coding agents use gander into ./CLAUDE.md
    Init(InitArgs),
}

/// Where `gander init` writes; at most one flag.
#[derive(Args)]
#[group(multiple = false)]
pub(crate) struct InitArgs {
    /// Write ./AGENTS.md instead
    #[arg(long)]
    pub(crate) agents: bool,

    /// Write ~/.claude/CLAUDE.md instead
    #[arg(short = 'g', long)]
    pub(crate) global: bool,

    /// Print the rules block to stdout and write no file
    #[arg(long)]
    pub(crate) print: bool,
}
