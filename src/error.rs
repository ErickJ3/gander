//! Errors that end a run, each kind mapping to one exit status.

use crate::config::Input;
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
    /// The instructions file holds the gander markers in an arrangement `gander init` does not
    /// edit; the file is unchanged.
    #[error(
        "{}: malformed gander block, expected one <!-- gander:start --> followed by one \
         <!-- gander:end -->",
        .path.display()
    )]
    MalformedBlock {
        /// The instructions file.
        path: PathBuf,
    },
    /// Writing the instructions file failed; the file is unchanged.
    #[error("{}", .path.display())]
    WriteInstructions {
        /// The instructions file.
        path: PathBuf,
        /// Why writing it failed.
        source: io::Error,
    },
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
    /// A `--glob` pattern is empty.
    #[error("empty --glob pattern")]
    EmptyGlob,
    /// A `--glob` pattern is not a valid glob.
    #[error("invalid --glob pattern")]
    InvalidGlob {
        /// The pattern as given.
        pattern: String,
        /// Why it does not compile.
        source: ignore::Error,
    },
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
                UsageError::NotImplemented("--live").into(),
                "--live is not implemented yet",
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
            (
                Error::MalformedBlock {
                    path: "CLAUDE.md".into(),
                },
                "CLAUDE.md: malformed gander block, expected one <!-- gander:start --> \
                 followed by one <!-- gander:end -->",
            ),
            (
                Error::WriteInstructions {
                    path: "AGENTS.md".into(),
                    source: io_error(),
                },
                "AGENTS.md: boom",
            ),
            (Error::NoHome, "cannot find a home directory for -g"),
            (UsageError::EmptyGlob.into(), "empty --glob pattern"),
            (
                UsageError::InvalidGlob {
                    pattern: "a[".into(),
                    source: ignore::Error::Glob {
                        glob: Some("a[".into()),
                        err: "unclosed character class; missing ']'".into(),
                    },
                }
                .into(),
                "invalid --glob pattern: error parsing glob 'a[': unclosed character class; \
                 missing ']'",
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
