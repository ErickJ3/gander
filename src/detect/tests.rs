//! Unit tests for format detection: one fixture per format, near misses, and the window.

use super::*;

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/detect/",
            $name
        ))
    };
}

fn whole(input: &[u8]) -> Format {
    detect(input, true)
}

fn csv(delimiter: Delimiter, header: Option<&[&str]>) -> Format {
    Format::Delimited(Delimited {
        delimiter,
        header: header.map(|names| names.iter().map(|n| n.as_bytes().to_vec()).collect()),
    })
}

#[test]
fn every_fixture_gets_its_format() {
    let cases: [(&str, &[u8], Format); 15] = [
        ("object.json", fixture!("object.json"), Format::Json),
        ("events.jsonl", fixture!("events.jsonl"), Format::JsonLines),
        ("feed.xml", fixture!("feed.xml"), Format::Xml),
        ("access.log", fixture!("access.log"), Format::AccessLog),
        ("syslog", fixture!("syslog"), Format::Syslog),
        ("rfc5424.log", fixture!("rfc5424.log"), Format::Syslog),
        ("app.logfmt", fixture!("app.logfmt"), Format::Logfmt),
        ("config.yaml", fixture!("config.yaml"), Format::Yaml),
        (
            "quoted.csv",
            fixture!("quoted.csv"),
            csv(Delimiter::Comma, Some(&["id", "name", "address", "note"])),
        ),
        (
            "points.csv",
            fixture!("points.csv"),
            csv(Delimiter::Comma, None),
        ),
        (
            "table.tsv",
            fixture!("table.tsv"),
            csv(Delimiter::Tab, Some(&["city", "country", "population"])),
        ),
        ("ps-aux.txt", fixture!("ps-aux.txt"), Format::Columnar),
        ("df-h.txt", fixture!("df-h.txt"), Format::Columnar),
        ("ls-l.txt", fixture!("ls-l.txt"), Format::Columnar),
        ("image.png", fixture!("image.png"), Format::Binary),
    ];
    for (name, input, format) in cases {
        assert_eq!(whole(input), format, "{name}");
    }
}

#[test]
fn json() {
    assert_eq!(whole(b"{\"a\":1}\n"), Format::Json);
    assert_eq!(whole(b"  [1, 2]  "), Format::Json);
}

#[test]
fn json_cut_by_the_window_is_json() {
    let mut big = b"[".to_vec();
    while big.len() < 100 * 1024 {
        big.extend_from_slice(b"{\"id\":12345,\"name\":\"a \\\"quoted\\\" \xc3\xa9\"},");
    }
    big.extend_from_slice(b"1]");
    assert_eq!(detect(&big, false), Format::Json);
}

#[test]
fn cut_json_that_fits_the_window_is_text() {
    assert_eq!(whole(b"{\"a\":[1,"), Format::Text);
}

#[test]
fn broken_json_is_text() {
    assert_eq!(whole(b"{\"a\":1,}\n"), Format::Text);
}

#[test]
fn json_lines() {
    assert_eq!(whole(b"{\"a\":1}\n\n[2]\r\n"), Format::JsonLines);
    assert_eq!(whole(b"{\"a\":1}\n{\"a\":\n"), Format::Text);
}

#[test]
fn byte_order_mark_is_skipped() {
    assert_eq!(whole(b"\xef\xbb\xbf{\"a\":1}\n"), Format::Json);
}

#[test]
fn xml_but_not_html() {
    assert_eq!(whole(b"<?xml version=\"1.0\"?>\n<a/>\n"), Format::Xml);
    assert_eq!(whole(b"<!DOCTYPE note>\n<note/>\n"), Format::Xml);
    assert_eq!(whole(b"  <svg width=\"1\"></svg>\n"), Format::Xml);
    assert_eq!(whole(b"<!DOCTYPE html>\n<html></html>\n"), Format::Text);
    assert_eq!(whole(b"<!doctype html>\n"), Format::Text);
    assert_eq!(whole(b"<HTML lang=\"en\">\n"), Format::Text);
    assert_eq!(whole(b"<me@example.com> wrote:\n"), Format::Text);
}

#[test]
fn logfmt_needs_two_pairs() {
    assert_eq!(whole(b"a=1 b=\"x \\\" y\" c=\n"), Format::Logfmt);
    assert_eq!(whole(b"a=1\nb=2\n"), Format::Text);
    assert_eq!(whole(b"a=1 b=\"open\n"), Format::Text);
}

#[test]
fn syslog_variants() {
    assert_eq!(
        whole(b"Sep  9 10:00:01 box sshd[812]: ok\n"),
        Format::Syslog
    );
    assert_eq!(
        whole(b"2026-09-29T10:00:01.5+02:00 box kernel: ok\n"),
        Format::Syslog
    );
    assert_eq!(
        whole(b"Sep 29 10:00:01 box sshd[]: missing pid\n"),
        Format::Text
    );
}

#[test]
fn access_log_needs_every_field() {
    let line = b"1.2.3.4 - - [29/Sep/2026:10:00:01 +0000] \"GET / HTTP/1.1\" 200 612\n";
    assert_eq!(whole(line), Format::AccessLog);
    let bad = b"1.2.3.4 - - [29/Foo/2026:10:00:01 +0000] \"GET / HTTP/1.1\" 200 612\n";
    assert_ne!(whole(bad), Format::AccessLog);
}

#[test]
fn yaml_near_misses_are_text() {
    assert_eq!(whole(b"all: build\nbuild:\n\tcargo build\n"), Format::Text);
    assert_eq!(
        whole(b"---\ntitle: x\n---\n# Notes\nSome prose here.\n"),
        Format::Text
    );
    assert_eq!(whole(b"key: value\n"), Format::Text);
    assert_eq!(whole(b"- a\n- b\n"), Format::Text);
}

#[test]
fn yaml_quoted_keys_and_sequences() {
    assert_eq!(whole(b"\"a b\": 1\n'c': 2\nlist:\n- x\n-\n"), Format::Yaml);
}

#[test]
fn semicolon_csv() {
    assert_eq!(
        whole(b"name;price\nbolt;1,50\nnut;0,20\n"),
        csv(Delimiter::Semicolon, Some(&["name", "price"]))
    );
}

#[test]
fn prose_with_commas_is_text() {
    assert_eq!(
        whole(b"Hello, world.\nThis line, has, three commas.\n"),
        Format::Text
    );
}

#[test]
fn repeated_or_numeric_names_are_not_a_header() {
    assert_eq!(whole(b"a,a\n1,2\n"), csv(Delimiter::Comma, None));
    assert_eq!(whole(b"a,-1.5e3\n1,2\n"), csv(Delimiter::Comma, None));
    assert_eq!(whole(b"a,\n1,2\n"), csv(Delimiter::Comma, None));
}

#[test]
fn most_fields_win() {
    assert_eq!(
        whole(b"a,b;c;d\ne,f;g;h\n"),
        csv(Delimiter::Semicolon, Some(&["a,b", "c", "d"]))
    );
}

#[test]
fn table_cut_mid_line_is_still_csv() {
    let mut big = b"date,customer,amount\n".to_vec();
    while big.len() < 3 * WINDOW {
        big.extend_from_slice(b"2026-01-02,Acme,12.50\n");
    }
    big.extend_from_slice(b"A line of prose.\n");
    assert_eq!(
        detect(&big, false),
        csv(Delimiter::Comma, Some(&["date", "customer", "amount"]))
    );
}

#[test]
fn aligned_prose_is_not_columnar() {
    assert_eq!(
        whole(b"Buy milk  and eggs\nCall mom  today\nFix bike  on sunday\n"),
        Format::Text
    );
}

#[test]
fn total_line_alone_is_not_a_listing() {
    assert_eq!(whole(b"total 48\n"), Format::Text);
}

#[test]
fn empty_and_blank_input_is_text() {
    assert_eq!(whole(b""), Format::Text);
    assert_eq!(whole(b"\n  \r\n\t\n"), Format::Text);
}

#[test]
fn nul_past_the_window_is_not_binary() {
    let mut input = vec![b'a'; WINDOW];
    input.push(0);
    assert_ne!(detect(&input, false), Format::Binary);
    assert!(is_binary(b"text\0"));
    assert!(!is_binary(b"\xff\xfe text"));
}

#[test]
fn window_keeps_complete_lines() {
    assert_eq!(complete(b"a\nb\nhalf", false), b"a\nb\n");
    assert_eq!(complete(b"half", false), b"");
    assert_eq!(complete(b"a\nlast", true), b"a\nlast");
    let lines: Vec<&[u8]> = lines(b"a\r\n \r\n\nb").collect();
    assert_eq!(lines, [&b"a"[..], b"b"]);
}

#[test]
fn records_follow_rfc_4180() {
    assert_eq!(
        delimited::records(b"a,\"b,\"\"c\"\"\"\r\n\"x\ny\",z\n", b','),
        [
            vec![b"a".to_vec(), b"b,\"c\"".to_vec()],
            vec![b"x\ny".to_vec(), b"z".to_vec()],
        ]
    );
    assert_eq!(
        delimited::records(b"a,b\n\"open,c\n", b','),
        [vec![b"a".to_vec(), b"b".to_vec()]]
    );
}
