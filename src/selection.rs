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
mod tests {
    use super::*;

    fn selection(patterns: &[&str]) -> Selection {
        let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_owned()).collect();
        Selection::new(&patterns).unwrap()
    }

    fn error(pattern: &str) -> UsageError {
        Selection::new(&[pattern.to_owned()]).unwrap_err()
    }

    #[test]
    fn empty_pattern_refused() {
        for pattern in ["", "!", "  "] {
            assert!(matches!(error(pattern), UsageError::EmptyGlob));
        }
    }

    #[test]
    fn unclosed_class_refused() {
        assert!(matches!(
            error("a["),
            UsageError::InvalidGlob { pattern, .. } if pattern == "a["
        ));
    }

    #[test]
    fn hash_is_literal() {
        let s = selection(&["#x.ts"]);
        assert!(s.selects(Path::new("#x.ts")));
        assert!(!s.selects(Path::new("x.ts")));
        assert_eq!(s.patterns(), ["#x.ts"]);
    }

    #[test]
    fn name_matches_at_any_depth() {
        let s = selection(&["*.ts"]);
        assert!(s.selects(Path::new("a.ts")));
        assert!(s.selects(Path::new("lib/_tests_/c.ts")));
        assert!(!s.selects(Path::new("notes.md")));
    }

    #[test]
    fn last_matching_pattern_wins() {
        let s = selection(&["!*.test.ts", "*.ts"]);
        assert!(s.selects(Path::new("a.test.ts")));
        let s = selection(&["*.ts", "!*.test.ts"]);
        assert!(!s.selects(Path::new("a.test.ts")));
        assert!(s.selects(Path::new("a.ts")));
    }

    #[test]
    fn exclude_on_a_parent_rejects_the_file() {
        let s = selection(&["*.ts", "!_tests_"]);
        assert!(!s.selects(Path::new("lib/_tests_/c.ts")));
        assert!(s.selects(Path::new("lib/b.ts")));
    }

    #[test]
    fn include_on_a_parent_selects_an_unmatched_file() {
        let s = selection(&["lib/"]);
        assert!(s.selects(Path::new("lib/b.ts")));
        assert!(s.selects(Path::new("lib/_tests_/c.ts")));
        assert!(!s.selects(Path::new("a.ts")));
    }

    #[test]
    fn trailing_slash_matches_only_directories() {
        let s = selection(&["lib/"]);
        assert!(!s.selects(Path::new("x/lib")));
    }

    #[test]
    fn only_excludes_select_the_rest() {
        let s = selection(&["!*.ts"]);
        assert!(s.selects(Path::new("notes.md")));
        assert!(!s.selects(Path::new("lib/b.ts")));
    }

    #[test]
    fn relative_paths_anchor_at_the_argument() {
        let s = selection(&["lib/*.ts"]);
        assert!(s.selects(Path::new("lib/b.ts")));
        assert!(!s.selects(Path::new("x/lib/b.ts")));
        let s = selection(&["/a.ts"]);
        assert!(s.selects(Path::new("a.ts")));
        assert!(!s.selects(Path::new("lib/a.ts")));
    }

    #[test]
    fn double_star_crosses_directories() {
        let s = selection(&["src/**/*.rs"]);
        assert!(s.selects(Path::new("src/a/b/c.rs")));
        assert!(s.selects(Path::new("src/c.rs")));
    }

    #[test]
    fn equality_compares_patterns() {
        assert_eq!(selection(&["*.ts"]), selection(&["*.ts"]));
        assert_ne!(selection(&["*.ts"]), selection(&["*.rs"]));
    }
}
