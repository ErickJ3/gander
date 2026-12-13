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
             last:  fn check() {{}}\n\
             outline: 1 top-level definition\n  \
             4-4  fn check() {{}}\n"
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

const SERVER_TS: &[u8] = b"export class Server {\n  start() {\n  }\n}\n\nfunction helper() {}\n";

#[test]
fn source_file_ends_with_its_outline() {
    let path = source_file("summary-server.ts", SERVER_TS);
    let out = gander(&[&path], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            "{path} · 6 lines · 62 B\n\
             first: export class Server {{\n\
             last:  function helper() {{}}\n\
             outline: 2 top-level definitions\n  \
             1-4  export class Server\n  \
             2-3    start()\n  \
             6-6  function helper() {{}}\n"
        )
    );
}

#[test]
fn json_summary_carries_the_outline() {
    let path = source_file("summary-json-server.ts", SERVER_TS);
    let out = gander(&["--json", &path], b"");
    assert!(text(&out.stdout).ends_with(
        r#""outline":{"definitions":2,"view":"all","entries":[{"line":1,"end":4,"depth":0,"text":"export class Server"},{"line":2,"end":3,"depth":1,"text":"start()"},{"line":6,"end":6,"depth":0,"text":"function helper() {}"}]}}
"#
    ));
}

#[test]
fn outline_is_dropped_before_the_summary_under_max_output() {
    let path = source_file("summary-max-server.ts", SERVER_TS);
    let full = text(&gander(&[&path], b"").stdout).to_owned();
    let limit = (full.len() - 1).to_string();
    let out = gander(&["--max-output", &limit, &path], b"");
    assert_eq!(text(&out.stdout), &full[..full.find("outline:").unwrap()]);
}

#[test]
fn totals_only_and_plain_text_have_no_outline() {
    let path = source_file("summary-s-server.ts", SERVER_TS);
    assert!(!text(&gander(&["-s", &path], b"").stdout).contains("outline:"));
    let path = source_file("summary-server.txt", SERVER_TS);
    assert!(!text(&gander(&[&path], b"").stdout).contains("outline:"));
}

#[test]
fn max_output_zero_lists_every_method() {
    let mut src = String::from("class Big:\n");
    for m in 0..40 {
        src += &format!("    def m{m}(self):\n        pass\n");
    }
    let path = source_file("summary-big.py", src.as_bytes());
    let capped = text(&gander(&[&path], b"").stdout).to_owned();
    assert!(capped.contains("outline: 1 top-level definition, methods counted (--max-output)\n"));
    assert!(capped.contains("  1-81  class Big · 40 methods\n"));
    let whole = text(&gander(&["--max-output", "0", &path], b"").stdout).to_owned();
    assert!(whole.contains("outline: 1 top-level definition\n"));
    assert!(whole.contains("  80-81    def m39(self)\n"));
}
