//! Unit tests for `--glob` pattern validation and gitignore-style matching.
use super::*;

fn selection(patterns: &[&str]) -> Selection {
    let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_owned()).collect();
    Selection::new(patterns).unwrap()
}

fn error(pattern: &str) -> GlobError {
    Selection::new(vec![pattern.to_owned()]).unwrap_err()
}

#[test]
fn empty_pattern_refused() {
    for pattern in ["", "!", "  "] {
        assert!(matches!(error(pattern), GlobError::Empty));
    }
}

#[test]
fn unclosed_class_refused() {
    assert!(matches!(
        error("a["),
        GlobError::Invalid { pattern, .. } if pattern == "a["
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

#[test]
fn errors_name_the_flag() {
    assert_eq!(error("").to_string(), "empty --glob pattern");
    let invalid = error("a[");
    assert_eq!(invalid.to_string(), "invalid --glob pattern");
    assert!(std::error::Error::source(&invalid).is_some());
}
