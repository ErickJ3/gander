//! Integration tests that drive the real `gander` binary.
#![expect(
    clippy::unwrap_used,
    reason = "test setup helpers panic on failure, which fails the calling test"
)]

mod debug_logging;
mod detect;
mod directory;
mod helpers;
mod init;
mod json;
mod live;
mod passthrough;
mod query;
mod summarize;
mod totals;
