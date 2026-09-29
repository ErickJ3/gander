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
