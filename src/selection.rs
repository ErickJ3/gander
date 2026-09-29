//! `--glob` selection: which files inside a directory argument a query counts.

use crate::error::UsageError;
use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::Path;

/// Compiled `--glob` patterns, kept alongside the patterns as given.
///
/// The matcher is a [`Gitignore`] rather than an `ignore::overrides::Override`: an override
/// reports "no include pattern matched" as an ignore match indistinguishable from an explicit
/// `!` match, and selection needs the two apart. In the matcher's terms an include pattern is
/// an ignore glob and a `!` pattern a whitelist glob.
#[derive(Debug, Clone)]
pub struct Selection {
    patterns: Vec<String>,
    matcher: Gitignore,
    has_includes: bool,
}

impl Selection {
    /// Returns the selection `patterns` describe.
    ///
    /// # Errors
    ///
    /// Returns [`UsageError::EmptyGlob`] for an empty pattern and [`UsageError::InvalidGlob`]
    /// for one that is not a valid glob.
    pub fn new(patterns: &[String]) -> Result<Self, UsageError> {
        // An empty root strips nothing, so paths relative to the argument anchor there.
        let mut builder = GitignoreBuilder::new("");
        builder.allow_unclosed_class(false);
        for pattern in patterns {
            let body = pattern.strip_prefix('!').unwrap_or(pattern);
            // `add_line` silently drops a line that is blank once trailing spaces are trimmed.
            if body.trim_end().is_empty() {
                return Err(UsageError::EmptyGlob);
            }
            let escaped;
            let line = if pattern.starts_with('#') {
                escaped = format!("\\{pattern}");
                &escaped
            } else {
                pattern
            };
            builder
                .add_line(None, line)
                .map_err(|source| invalid(pattern, source))?;
        }
        // Each pattern compiled alone above, so a failure here belongs to the set as a whole.
        let matcher = builder
            .build()
            .map_err(|source| invalid(&patterns.join(" "), source))?;
        Ok(Self {
            patterns: patterns.to_vec(),
            has_includes: matcher.num_ignores() > 0,
            matcher,
        })
    }

    /// Returns the patterns in the order given.
    pub(crate) fn patterns(&self) -> &[String] {
        &self.patterns
    }

    /// Returns whether the file at `path`, relative to the directory argument, is selected.
    pub(crate) fn selects(&self, path: &Path) -> bool {
        let mut included_dir = false;
        for dir in path.ancestors().skip(1) {
            if dir.as_os_str().is_empty() {
                break;
            }
            match self.matcher.matched(dir, true) {
                Match::Whitelist(_) => return false,
                Match::Ignore(_) => included_dir = true,
                Match::None => {}
            }
        }
        match self.matcher.matched(path, false) {
            Match::Ignore(_) => true,
            Match::Whitelist(_) => false,
            Match::None => !self.has_includes || included_dir,
        }
    }
}

fn invalid(pattern: &str, source: ignore::Error) -> UsageError {
    UsageError::InvalidGlob {
        pattern: pattern.to_owned(),
        source,
    }
}

impl PartialEq for Selection {
    fn eq(&self, other: &Self) -> bool {
        self.patterns == other.patterns
    }
}

impl Eq for Selection {}

#[cfg(test)]
mod tests;
