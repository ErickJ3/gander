//! Library behind the `gander` binary, which summarizes a file or stream at a glance.
//!
//! The public items exist for `src/main.rs` only. They are not a stable API and may change
//! in any release.
#![forbid(unsafe_code)]

mod config;
mod count;
mod detect;
mod error;
mod init;
mod logger;
mod passthrough;
mod query;
mod render;
mod report;
mod selection;
mod summarize;
mod summary;
mod tree;
mod walk;
use config::Mode;
pub use config::{Config, Input, Query, Style, Terminal};
pub use error::{Error, UsageError};
pub use init::{InitTarget, init};
pub use logger::{InvalidLogLevel, init_logger};
pub use selection::Selection;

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
