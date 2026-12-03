//! File-summary mode: file arguments and `-`.

use std::fs;

use crate::helpers::{gander, scratch, text};

#[test]
fn file_summary_goes_to_stdout() {
    let path = scratch("summary-ab.txt");
    fs::write(&path, b"a\nb\n").unwrap();
    let path = path.to_str().unwrap();
    let out = gander(&[path], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!("{path} · 2 lines · 4 B\nfirst: a\nlast:  b\n")
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn unreadable_file_exits_1_and_others_still_print() {
    let path = scratch("summary-ok.txt");
    fs::write(&path, b"x").unwrap();
    let path = path.to_str().unwrap();
    let missing = "/nonexistent/gander/missing.txt";
    let out = gander(&[missing, path], b"");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        text(&out.stdout),
        format!("{path} · 1 line · 1 B\nfirst: x\n")
    );
    assert!(text(&out.stderr).starts_with(&format!("gander: {missing}: ")));
}

#[test]
fn dash_with_piped_stdout_prints_summary() {
    let out = gander(&["-", "-L", "in"], b"a\nb\nc\n");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        "in · 3 lines · 6 B\nfirst: a\nlast:  c\n"
    );
}

const ASSERT_RS: &[u8] =
    b"// Vendored from https://example.com/x\n//! Recoverable assertions.\nuse std::fmt;\nfn check() {}\n";

fn source_file(name: &str, content: &[u8]) -> String {
    let path = scratch(name);
    fs::write(&path, content).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn doc_off_line_one_follows_first() {
    let path = source_file("summary-assert.rs", ASSERT_RS);
    let out = gander(&[&path], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            "{path} · 4 lines · 95 B\n\
             first: // Vendored from https://example.com/x\n\
             doc:   2: //! Recoverable assertions.\n\
             last:  fn check() {{}}\n"
        )
    );
}

#[test]
fn doc_on_line_one_gets_no_doc_line() {
    let path = source_file(
        "summary-walk.rs",
        b"//! Walking a directory.\nfn walk() {}\n",
    );
    assert!(!text(&gander(&[&path], b"").stdout).contains("doc:"));
}

#[test]
fn json_summary_carries_the_doc() {
    let path = source_file("summary-json-assert.rs", ASSERT_RS);
    let out = gander(&["--json", &path], b"");
    assert!(text(&out.stdout).contains(r#""doc":{"line":2,"text":"//! Recoverable assertions."}"#));
}

#[test]
fn totals_only_has_no_doc_line() {
    let path = source_file("summary-s-assert.rs", ASSERT_RS);
    let out = gander(&["-s", &path], b"");
    assert_eq!(text(&out.stdout), format!("{path} · 4 lines · 95 B\n"));
}
