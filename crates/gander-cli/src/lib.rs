//! Library behind the `gander` binary, which summarizes a file or stream at a glance.
//!
//! The driver: it owns the run configuration, mode selection, the errors that set the exit
//! status, summarize and passthrough modes, the logger, the `-o` destination and `init`
//! reporting. It opens inputs and writes output, and leaves counting, detection, walking,
//! rendering and the rules edit to the `gander-*` crates below it. Only the binary, which owns
//! argument parsing with `clap`, sits above it; the library never imports `clap`.
//!
//! The public items exist for `src/main.rs` only. They are not a stable API and may change
//! in any release.
#![forbid(unsafe_code)]

mod config;
mod error;
mod init;
mod live;
mod logger;
mod passthrough;
mod report;
mod summarize;
use config::Mode;
pub use config::{Config, Input, Live, Style, Terminal};
pub use error::{Error, UsageError};
pub use init::{InitTarget, init};
pub use logger::{InvalidLogLevel, init_logger};

/// How a run ended when no [`Error`] stopped it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Every input was read and every summary written.
    Complete,
    /// At least one input could not be read; the others were summarized.
    InputsFailed,
    /// Stdout was closed by the reader, so output stopped early.
    DownstreamClosed,
}

/// Runs `gander` in the mode `config` selects.
///
/// # Errors
///
/// Returns an [`Error`] for a usage error or a failure that stops the run. Unreadable
/// file arguments do not stop it; they end it in [`Status::InputsFailed`].
pub fn run(config: &Config) -> Result<Status, Error> {
    let mode = Mode::select(&config.inputs, config.stdin, config.stdout)?;
    log::debug!(
        "mode {}: stdin {} a terminal, stdout {} a terminal",
        match mode {
            Mode::Summarize(_) => "summarize",
            Mode::Passthrough => "passthrough",
        },
        is(config.stdin),
        is(config.stdout)
    );
    match mode {
        Mode::Summarize(inputs) => summarize::run(inputs, config),
        Mode::Passthrough => passthrough::run(config),
    }
}

fn is(terminal: Terminal) -> &'static str {
    match terminal {
        Terminal::Yes => "is",
        Terminal::No => "is not",
    }
}
