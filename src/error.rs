//! Errors that end a run, each kind mapping to one exit status.

use crate::config::Input;
use std::error::Error as StdError;
use std::path::PathBuf;
use std::{fmt, io};

/// A failure that stops `gander`.
#[derive(Debug)]
pub enum Error {
    /// The invocation itself is wrong; exit status 2.
    Usage(UsageError),
    /// The `-o` file could not be created.
    CreateOutput {
        /// Path given to `-o`.
        path: PathBuf,
        /// Why creating it failed.
        source: io::Error,
    },
    /// An input could not be opened or read.
    Read {
        /// The input that failed.
        input: Input,
        /// Why reading it failed.
        source: io::Error,
    },
    /// Entries inside a directory argument could not be read; the rest was summarized.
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
    WriteStdout(io::Error),
    /// Writing a summary failed.
    WriteSummary(io::Error),
}

impl Error {
    /// Returns a display of this error followed by each of its sources, separated by `: `.
    #[must_use]
    pub fn chain(&self) -> impl fmt::Display {
        Chain(self)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(e) => e.fmt(f),
            Self::CreateOutput { path, .. } => path.display().fmt(f),
            Self::Read { input, .. } => input.fmt(f),
            Self::ReadTree {
                input,
                failed,
                first,
                ..
            } => {
                let noun = if *failed == 1 { "entry" } else { "entries" };
                write!(
                    f,
                    "{input}: {failed} {noun} could not be read, first: {}",
                    first.display()
                )
            }
            Self::WriteStdout(_) => f.write_str("failed to write stdout"),
            Self::WriteSummary(_) => f.write_str("failed to write summary"),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Usage(_) => None,
            Self::CreateOutput { source, .. }
            | Self::Read { source, .. }
            | Self::ReadTree { source, .. }
            | Self::WriteStdout(source)
            | Self::WriteSummary(source) => Some(source),
        }
    }
}

impl From<UsageError> for Error {
    fn from(e: UsageError) -> Self {
        Self::Usage(e)
    }
}

/// An invocation `gander` refuses before reading any input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UsageError {
    /// No file arguments and stdin is a terminal.
    NoInput,
    /// `-` was given while stdin is a terminal, and `gander` never prompts.
    StdinTerminal,
    /// The named feature is not implemented yet.
    NotImplemented(&'static str),
}

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoInput => f.write_str("no input (pass a FILE or pipe data in)"),
            Self::StdinTerminal => f.write_str("stdin is a terminal; pipe data in instead"),
            Self::NotImplemented(what) => write!(f, "{what} is not implemented yet"),
        }
    }
}

impl StdError for UsageError {}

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
mod tests {
    use super::*;

    fn io_error() -> io::Error {
        io::Error::other("boom")
    }

    #[test]
    fn display_and_chain() {
        let cases = [
            (
                Error::from(UsageError::NoInput),
                "no input (pass a FILE or pipe data in)",
            ),
            (
                UsageError::StdinTerminal.into(),
                "stdin is a terminal; pipe data in instead",
            ),
            (
                UsageError::NotImplemented("--json").into(),
                "--json is not implemented yet",
            ),
            (
                Error::CreateOutput {
                    path: "out/sum.txt".into(),
                    source: io_error(),
                },
                "out/sum.txt: boom",
            ),
            (
                Error::Read {
                    input: Input::Path("a.txt".into()),
                    source: io_error(),
                },
                "a.txt: boom",
            ),
            (
                Error::Read {
                    input: Input::Stdin,
                    source: io_error(),
                },
                "stdin: boom",
            ),
            (
                Error::ReadTree {
                    input: Input::Path("p".into()),
                    failed: 2,
                    first: "p/locked".into(),
                    source: io_error(),
                },
                "p: 2 entries could not be read, first: p/locked: boom",
            ),
            (
                Error::ReadTree {
                    input: Input::Path("p".into()),
                    failed: 1,
                    first: "p/x".into(),
                    source: io_error(),
                },
                "p: 1 entry could not be read, first: p/x: boom",
            ),
            (
                Error::WriteStdout(io_error()),
                "failed to write stdout: boom",
            ),
            (
                Error::WriteSummary(io_error()),
                "failed to write summary: boom",
            ),
        ];
        for (error, chain) in cases {
            assert_eq!(error.chain().to_string(), chain);
        }
    }

    #[test]
    fn io_errors_are_sources() {
        let e = Error::WriteSummary(io_error());
        assert_eq!(e.to_string(), "failed to write summary");
        assert!(e.source().is_some());
        assert!(Error::from(UsageError::NoInput).source().is_none());
    }
}
