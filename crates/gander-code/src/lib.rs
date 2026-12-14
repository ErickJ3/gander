//! Source code rules: what a file in a known language says it is and what it defines.
//!
//! [`meaningful_line`] picks the line that says what a source file is from its head. A
//! [`Scanner`] tells which lines start inside a multi-line string or comment, and an
//! [`Outline`] uses it to list a file's definitions with their line ranges, and [`imports`]
//! to read what a file imports from its head. Every rule reads lines it is handed; this crate
//! opens no files and builds no text. It sits on `gander-detect`; `gander-summary` and
//! `gander-tree` sit above it.
#![forbid(unsafe_code)]

mod imports;
mod lang;
mod outline;
mod scanner;

pub use imports::{Import, imports};
pub use lang::{Kind, Line, meaningful_line};
pub use outline::{Definition, Outline};
pub use scanner::{Scanner, Start};

/// A language whose strings, comments and definitions the rules know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    /// Rust.
    Rust,
    /// Python, stubs included.
    Python,
    /// Go.
    Go,
    /// JavaScript and TypeScript, JSX included.
    Script,
}

impl Language {
    /// Returns the language of a file with extension `ext` (without the dot, matched
    /// case-sensitively), or `None` when no rule covers it.
    ///
    /// # Examples
    ///
    /// ```
    /// use gander_code::Language;
    ///
    /// assert_eq!(Language::from_extension("tsx"), Some(Language::Script));
    /// assert_eq!(Language::from_extension("md"), None);
    /// ```
    #[must_use]
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext {
            "rs" => Some(Self::Rust),
            "py" | "pyi" => Some(Self::Python),
            "go" => Some(Self::Go),
            "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" => Some(Self::Script),
            _ => None,
        }
    }
}
