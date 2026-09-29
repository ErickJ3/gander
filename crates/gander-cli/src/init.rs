//! `gander init`: writes the rules block to its target and reports the result on stdout.

use crate::Status;
use crate::error::Error;
use gander_init::BLOCK;
use std::io::{self, Write};
use std::path::PathBuf;

/// Where `gander init` puts the rules block.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InitTarget {
    /// Stdout; no file is read or written.
    Print,
    /// An instructions file, created if missing. Its path is echoed as given.
    File(PathBuf),
}

/// Puts the rules block into `target` and reports the result on stdout.
///
/// A file target gets one `PATH: ACTION` line. A closed stdout ends the run in
/// [`Status::DownstreamClosed`].
///
/// # Errors
///
/// Returns [`Error::Init`] when the file cannot be read, holds malformed markers, or cannot
/// be written, which leaves the file unchanged, and [`Error::WriteSummary`] when stdout fails
/// after the file was written.
pub fn init(target: &InitTarget) -> Result<Status, Error> {
    let mut out = io::stdout().lock();
    let written = match target {
        InitTarget::Print => out.write_all(BLOCK.as_bytes()),
        InitTarget::File(path) => {
            let action = gander_init::update(path)?.action();
            let path = gander_render::escape(path.as_os_str().as_encoded_bytes());
            writeln!(out, "{path}: {action}")
        }
    };
    match written.and_then(|()| out.flush()) {
        Ok(()) => Ok(Status::Complete),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
            log::debug!("stdout closed, stopping early");
            Ok(Status::DownstreamClosed)
        }
        Err(e) => Err(Error::WriteSummary(e)),
    }
}
