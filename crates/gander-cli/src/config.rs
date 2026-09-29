//! Run configuration and the choice of mode it implies.

use crate::error::UsageError;
use gander_tree::Query;
use std::fmt;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::Duration;

/// Settings for one run, parsed and validated by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Inputs named on the command line, in order.
    pub inputs: Vec<Input>,
    /// Whether stdin is a terminal.
    pub stdin: Terminal,
    /// Whether stdout is a terminal.
    pub stdout: Terminal,
    /// Name for stdin in summaries; `stdin` when absent.
    pub label: Option<String>,
    /// Sample lines to show from each end of an input.
    pub samples: usize,
    /// Characters a sample line is cut to.
    pub width: usize,
    /// Bytes of summaries to write before skipping the rest; unlimited when absent.
    pub max_output: Option<NonZeroUsize>,
    /// Whether to print summaries only for empty inputs.
    pub if_empty: bool,
    /// Whether file and stdin summaries detect the input's format.
    pub detect: bool,
    /// File that receives summaries instead of the default stream.
    pub output: Option<PathBuf>,
    /// How summaries are written.
    pub style: Style,
    /// What directory summaries select and rank.
    pub query: Query,
    /// How `-l` shows progress while stdin is read; off when absent.
    pub live: Option<Live>,
}

/// How `-l` shows progress, chosen by whether stderr is a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Live {
    /// Stderr is a terminal: one status line redrawn in place every second.
    InPlace,
    /// Stderr is not a terminal: a plain status line every 5 seconds when input arrived.
    Lines,
}

impl Live {
    /// Returns the time between two status times.
    #[must_use]
    pub fn interval(self) -> Duration {
        match self {
            Self::InPlace => Duration::from_secs(1),
            Self::Lines => Duration::from_secs(5),
        }
    }
}

/// How summaries are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    /// Plain text for people.
    Text,
    /// Plain text, the header line of each summary only.
    Totals,
    /// One JSON object per input per line, for scripts.
    Json,
}

/// One input to summarize.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Input {
    /// Standard input, named `-` on the command line.
    Stdin,
    /// A file path.
    Path(PathBuf),
}

impl From<PathBuf> for Input {
    fn from(path: PathBuf) -> Self {
        if path.as_os_str() == "-" {
            Self::Stdin
        } else {
            Self::Path(path)
        }
    }
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdin => f.write_str("stdin"),
            Self::Path(path) => path.display().fmt(f),
        }
    }
}

/// Whether a standard stream is attached to a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Terminal {
    /// The stream is a terminal.
    Yes,
    /// The stream is a pipe, file, or other non-terminal.
    No,
}

/// What a run does, per the README mode table.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Mode<'a> {
    /// Print a summary of each input.
    Summarize(&'a [Input]),
    /// Copy stdin to stdout and summarize it on the side.
    Passthrough,
}

const STDIN: &[Input] = &[Input::Stdin];

impl<'a> Mode<'a> {
    /// Returns the mode for `inputs` given where stdin and stdout point.
    pub(crate) fn select(
        inputs: &'a [Input],
        stdin: Terminal,
        stdout: Terminal,
    ) -> Result<Self, UsageError> {
        if inputs.is_empty() {
            return match (stdin, stdout) {
                (Terminal::Yes, _) => Err(UsageError::NoInput),
                (Terminal::No, Terminal::Yes) => Ok(Self::Summarize(STDIN)),
                (Terminal::No, Terminal::No) => Ok(Self::Passthrough),
            };
        }
        if stdin == Terminal::Yes && inputs.contains(&Input::Stdin) {
            return Err(UsageError::StdinTerminal);
        }
        Ok(Self::Summarize(inputs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Terminal::{No, Yes};

    fn file() -> Vec<Input> {
        vec![Input::from(PathBuf::from("a.txt"))]
    }

    #[test]
    fn dash_is_stdin() {
        assert_eq!(Input::from(PathBuf::from("-")), Input::Stdin);
        assert_eq!(
            Input::from(PathBuf::from("./-")),
            Input::Path(PathBuf::from("./-"))
        );
    }

    #[test]
    fn files_are_summarized_whatever_the_terminals() {
        let files = file();
        for stdin in [Yes, No] {
            for stdout in [Yes, No] {
                assert!(matches!(
                    Mode::select(&files, stdin, stdout),
                    Ok(Mode::Summarize(s)) if s == files
                ));
            }
        }
    }

    #[test]
    fn piped_stdin_to_terminal_is_summarized() {
        assert!(matches!(
            Mode::select(&[], No, Yes),
            Ok(Mode::Summarize(STDIN))
        ));
    }

    #[test]
    fn piped_stdin_to_non_terminal_passes_through() {
        assert!(matches!(Mode::select(&[], No, No), Ok(Mode::Passthrough)));
    }

    #[test]
    fn dash_summarizes_piped_stdin() {
        let dash = [Input::Stdin];
        for stdout in [Yes, No] {
            assert!(matches!(
                Mode::select(&dash, No, stdout),
                Ok(Mode::Summarize(s)) if s == dash
            ));
        }
    }

    #[test]
    fn no_input_from_a_terminal_is_a_usage_error() {
        for stdout in [Yes, No] {
            assert!(matches!(
                Mode::select(&[], Yes, stdout),
                Err(UsageError::NoInput)
            ));
        }
    }

    #[test]
    fn dash_with_terminal_stdin_is_a_usage_error() {
        let inputs = [Input::Path(PathBuf::from("a.txt")), Input::Stdin];
        assert!(matches!(
            Mode::select(&inputs, Yes, No),
            Err(UsageError::StdinTerminal)
        ));
    }
}
