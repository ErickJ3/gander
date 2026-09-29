//! Format detection: header labels, the CSV `columns:` line, binary summaries, `--no-detect`.

use std::fs;
use std::path::PathBuf;

use crate::helpers::{arg, dir_with, gander, scratch, text};

const S_CSV: &[u8] = b"date,customer,amount\n2026-01-02,Acme,12.50\n2026-01-03,Beta,3.10\n";

fn file_with(name: &str, content: &[u8]) -> PathBuf {
    let path = scratch(name);
    fs::write(&path, content).unwrap();
    path
}

fn fixture(name: &str) -> String {
    format!(
        "{}{name}",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../gander-detect/tests/fixtures/detect/"
        )
    )
}

/// Returns the first line of what `gander args` prints on stdout.
fn header(args: &[&str]) -> String {
    let out = gander(args, b"");
    assert!(out.status.success(), "{}", text(&out.stderr));
    text(&out.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn stdin_json_gets_a_label() {
    let out = gander(&["-"], b"{\"a\":1}\n");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        "stdin · 1 line · 8 B · JSON\nfirst: {\"a\":1}\n"
    );
}

#[test]
fn passthrough_summary_has_no_label() {
    let out = gander(&[], b"{\"a\":1}\n");
    assert!(out.status.success());
    assert_eq!(text(&out.stderr), "[stdin] 1 line · 8 B\n");
}

#[test]
fn empty_file_has_no_label() {
    let e = file_with("detect-empty.txt", b"");
    let out = gander(&[arg(&e)], b"");
    assert_eq!(text(&out.stdout), format!("{} · 0 lines · 0 B\n", arg(&e)));
}

#[test]
fn plain_text_has_no_label() {
    let a = file_with("detect-plain.txt", b"a\nb\n");
    let out = gander(&[arg(&a)], b"");
    assert_eq!(
        text(&out.stdout),
        format!("{} · 2 lines · 4 B\nfirst: a\nlast:  b\n", arg(&a))
    );
}

#[test]
fn csv_with_header_shows_columns_and_skips_row_1() {
    let s = file_with("detect-s.csv", S_CSV);
    let out = gander(&[arg(&s)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!(
            "{} · 3 lines · 64 B · CSV (comma-delimited, with header)\n\
             columns: date, customer, amount\n\
             first:   2026-01-02,Acme,12.50\n\
             last:    2026-01-03,Beta,3.10\n",
            arg(&s)
        )
    );
}

#[test]
fn zero_samples_still_detects() {
    let s = file_with("detect-n0.csv", S_CSV);
    let out = gander(&["-n", "0", arg(&s)], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            "{} · 3 lines · 64 B · CSV (comma-delimited, with header)\n\
             columns: date, customer, amount\n",
            arg(&s)
        )
    );
}

#[test]
fn many_columns_are_cut_to_width() {
    let names: Vec<String> = (1..=50).map(|i| format!("c{i}")).collect();
    let values: Vec<String> = (1..=50).map(|i| i.to_string()).collect();
    let content = format!("{}\n{}\n", names.join(","), values.join(","));
    let wide = file_with("detect-wide.csv", content.as_bytes());
    let out = gander(&["--width", "30", arg(&wide)], b"");
    assert_eq!(
        text(&out.stdout).lines().nth(1),
        Some("columns: c1, c2, c3 … +47 more")
    );
}

#[test]
fn binary_file_is_one_line() {
    let b = file_with("detect-b.bin", b"\0\x01\n");
    let out = gander(&["-n", "3", arg(&b)], b"");
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), format!("{} · 3 B · binary\n", arg(&b)));
}

#[test]
fn binary_fixture_is_one_line() {
    let out = gander(&[&fixture("image.png")], b"");
    let stdout = text(&out.stdout);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.ends_with(" · binary\n"), "{stdout}");
}

#[test]
fn no_detect_csv_is_plain_text() {
    let s = file_with("detect-nd.csv", S_CSV);
    let out = gander(&["--no-detect", arg(&s)], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            "{} · 3 lines · 64 B\nfirst: date,customer,amount\nlast:  2026-01-03,Beta,3.10\n",
            arg(&s)
        )
    );
}

#[test]
fn no_detect_binary_is_escaped_text() {
    let b = file_with("detect-nd.bin", b"\0\x01\n");
    let out = gander(&["--no-detect", arg(&b)], b"");
    let stdout = text(&out.stdout);
    assert!(stdout.starts_with(&format!("{} · 1 line · 3 B\nfirst: ", arg(&b))));
    assert!(
        stdout.bytes().all(|b| b >= 0x20 || b == b'\n'),
        "{stdout:?}"
    );
}

#[test]
fn directory_summary_ignores_no_detect() {
    let d = dir_with(
        "detect-dir",
        &[
            ("s.csv", S_CSV),
            ("b.bin", b"\0\x01\n"),
            ("x.json", b"{}\n"),
        ],
    );
    let plain = gander(&[arg(&d)], b"");
    let skipped = gander(&["--no-detect", arg(&d)], b"");
    assert!(plain.status.success());
    assert_eq!(plain.stdout, skipped.stdout);
}

#[test]
fn each_fixture_gets_its_label() {
    let cases = [
        ("object.json", " · JSON"),
        ("events.jsonl", " · JSON Lines"),
        ("feed.xml", " · XML"),
        ("access.log", " · access log"),
        ("syslog", " · syslog"),
        ("rfc5424.log", " · syslog"),
        ("app.logfmt", " · logfmt"),
        ("config.yaml", " · YAML"),
        ("quoted.csv", " · CSV (comma-delimited, with header)"),
        ("points.csv", " · CSV (comma-delimited, no header)"),
        ("table.tsv", " · TSV (with header)"),
        ("ps-aux.txt", " · columnar"),
        ("df-h.txt", " · columnar"),
        ("ls-l.txt", " · columnar"),
        ("image.png", " · binary"),
    ];
    for (name, suffix) in cases {
        let line = header(&[&fixture(name)]);
        assert!(line.ends_with(suffix), "{name}: {line}");
    }
}

#[test]
fn csv_without_header_samples_row_1() {
    let out = gander(&[&fixture("points.csv")], b"");
    let stdout = text(&out.stdout);
    assert!(!stdout.contains("columns:"), "{stdout}");
    assert_eq!(stdout.lines().nth(1), Some("first: 1.5,2.25,-3"));
}
