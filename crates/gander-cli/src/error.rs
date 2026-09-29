//! Errors that end a run, each kind mapping to one exit status.

use crate::config::Input;
use gander_init::InitError;
use gander_tree::GlobError;
use std::error::Error as StdError;
use std::path::PathBuf;
use std::{fmt, io};

/// A failure that stops `gander`.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The invocation itself is wrong; exit status 2.
    #[error(transparent)]
    Usage(#[from] UsageError),
    /// The `-o` file could not be created.
    #[error("{}", .path.display())]
    CreateOutput {
        /// Path given to `-o`.
        path: PathBuf,
        /// Why creating it failed.
        source: io::Error,
    },
    /// An input could not be opened or read.
    #[error("{input}")]
    Read {
        /// The input that failed.
        input: Input,
        /// Why reading it failed.
        source: io::Error,
    },
    /// Entries inside a directory argument could not be read; the rest was summarized.
    #[error(
        "{input}: {failed} {} could not be read, first: {}",
        entry_noun(*.failed),
        .first.display()
    )]
    ReadTree {
        /// The directory argument.
        input: Input,
        /// How many entries could not be read.
        failed: u64,
        /// Path of the first entry that could not be read.
        first: PathBuf,
        /// Why reading `first` failed.
        source: io::Error,
    },
    /// Copying input to stdout failed for a reason other than a closed stdout.
    #[error("failed to write stdout")]
    WriteStdout(#[source] io::Error),
    /// Writing a summary failed.
    #[error("failed to write summary")]
    WriteSummary(#[source] io::Error),
    /// `gander init` could not put the rules block into the instructions file.
    #[error(transparent)]
    Init(#[from] InitError),
    /// `gander init -g` could not determine the home directory.
    #[error("cannot find a home directory for -g")]
    NoHome,
}

impl Error {
    /// Returns a display of this error followed by each of its sources, separated by `: `.
    #[must_use]
    pub fn chain(&self) -> impl fmt::Display {
        Chain(self)
    }
}

fn entry_noun(n: u64) -> &'static str {
    if n == 1 { "entry" } else { "entries" }
}

/// An invocation `gander` refuses before reading any input.
#[derive(Debug, Clone, thiserror::Error)]
pub enum UsageError {
    /// No file arguments and stdin is a terminal.
    #[error("no input (pass a FILE or pipe data in)")]
    NoInput,
    /// `-` was given while stdin is a terminal, and `gander` never prompts.
    #[error("stdin is a terminal; pipe data in instead")]
    StdinTerminal,
    /// The named feature is not implemented yet.
    #[error("{0} is not implemented yet")]
    NotImplemented(&'static str),
    /// A `--glob` pattern is empty or invalid.
    #[error(transparent)]
    Glob(#[from] GlobError),
}

#[derive(Debug)]
struct Chain<'a>(&'a Error);

impl fmt::Display for Chain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)?;
        let mut source = self.0.source();
        while let Some(e) = source {
            write!(f, ": {e}")?;
            source = e.source();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
