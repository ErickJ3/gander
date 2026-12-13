//! Source code rules: what a file in a known language says it is.
//!
//! [`meaningful_line`] picks the line that says what a source file is from its head. Every
//! rule reads lines it is handed; this crate opens no files and builds no text. It sits on
//! `gander-detect`; `gander-summary` and `gander-tree` sit above it.
#![forbid(unsafe_code)]

mod lang;

pub use lang::{Kind, Line, meaningful_line};
