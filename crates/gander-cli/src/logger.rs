//! Opt-in log lines on stderr, enabled by `GANDER_LOG`.

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::ffi::OsStr;
use std::io::{self, Write};

/// A `GANDER_LOG` value that names no level; logging stays off.
#[derive(Debug, thiserror::Error)]
#[error("invalid GANDER_LOG value \"{value}\", expected off, error, warn, info, debug or trace")]
pub struct InvalidLogLevel {
    /// The value, decoded lossily and with control characters escaped.
    value: String,
}

/// Turns on log lines at the level `value` names, `off` through `trace` in any case; empty
/// means off.
///
/// Call it once, before running. Lines go to stderr as `gander: LEVEL: TARGET: MESSAGE`.
///
/// # Errors
///
/// Returns [`InvalidLogLevel`] when `value` names no level; logging then stays off.
pub fn init_logger(value: &OsStr) -> Result<(), InvalidLogLevel> {
    let level = parse(value)?;
    if level != LevelFilter::Off {
        // Fails only when a logger is already installed, and `main` calls this once.
        _ = log::set_logger(&Logger);
        log::set_max_level(level);
    }
    Ok(())
}

fn parse(value: &OsStr) -> Result<LevelFilter, InvalidLogLevel> {
    if value.is_empty() {
        return Ok(LevelFilter::Off);
    }
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| InvalidLogLevel {
            value: gander_render::escape(value.as_encoded_bytes()),
        })
}

/// Returns one log line, `gander: LEVEL: TARGET: MESSAGE\n`, with control characters in
/// `target` and `message` escaped.
fn line(level: Level, target: &str, message: &str) -> String {
    format!(
        "gander: {}: {}: {}\n",
        level.as_str().to_lowercase(),
        gander_render::escape(target.as_bytes()),
        gander_render::escape(message.as_bytes())
    )
}

struct Logger;

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let text = line(record.level(), record.target(), &record.args().to_string());
        // A log line that cannot be written must not change the run.
        _ = io::stderr().lock().write_all(text.as_bytes());
    }

    fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_off_parse_as_off() {
        for value in ["", "off", "OFF"] {
            assert_eq!(
                parse(OsStr::new(value)).unwrap(),
                LevelFilter::Off,
                "{value:?}"
            );
        }
    }

    #[test]
    fn levels_parse_in_any_case() {
        for (value, level) in [
            ("debug", LevelFilter::Debug),
            ("DeBuG", LevelFilter::Debug),
            ("trace", LevelFilter::Trace),
            ("warn", LevelFilter::Warn),
        ] {
            assert_eq!(parse(OsStr::new(value)).unwrap(), level, "{value:?}");
        }
    }

    #[test]
    fn unknown_level_is_invalid() {
        let error = parse(OsStr::new("loud")).unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid GANDER_LOG value \"loud\", expected off, error, warn, info, debug or trace"
        );
    }

    #[test]
    fn invalid_value_is_escaped() {
        let error = parse(OsStr::new("a\u{1b}b")).unwrap_err();
        assert_eq!(error.value, "a\\u{1b}b");
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_is_invalid_and_decoded_lossily() {
        use std::os::unix::ffi::OsStrExt;
        let error = parse(OsStr::from_bytes(b"de\xffbug")).unwrap_err();
        assert_eq!(error.value, "de\u{fffd}bug");
    }

    #[test]
    fn line_shape() {
        assert_eq!(
            line(Level::Debug, "gander_cli::walk", "read p/a"),
            "gander: debug: gander_cli::walk: read p/a\n"
        );
    }

    #[test]
    fn line_escapes_target_and_message() {
        assert_eq!(
            line(Level::Trace, "t\u{1b}", "m\u{1b}[31m\tx"),
            "gander: trace: t\\u{1b}: m\\u{1b}[31m\tx\n"
        );
    }
}
