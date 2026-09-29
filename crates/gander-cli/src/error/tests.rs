//! Unit tests for error messages and their source chains.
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
        (Error::NoHome, "cannot find a home directory for -g"),
        (
            UsageError::from(GlobError::Empty).into(),
            "empty --glob pattern",
        ),
        (
            UsageError::from(GlobError::Invalid {
                pattern: "a[".into(),
                source: ignore::Error::Glob {
                    glob: Some("a[".into()),
                    err: "unclosed character class; missing ']'".into(),
                },
            })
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
fn init_errors_display_and_chain() {
    let cases: [(Error, &str); 3] = [
        (
            InitError::Read {
                path: "CLAUDE.md".into(),
                source: io_error(),
            }
            .into(),
            "CLAUDE.md: boom",
        ),
        (
            InitError::Malformed {
                path: "CLAUDE.md".into(),
            }
            .into(),
            "CLAUDE.md: malformed gander block, expected one <!-- gander:start --> \
             followed by one <!-- gander:end -->",
        ),
        (
            InitError::Write {
                path: "AGENTS.md".into(),
                source: io_error(),
            }
            .into(),
            "AGENTS.md: boom",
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
