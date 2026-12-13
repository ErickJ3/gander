//! Unit tests for the JSON renderer: exact shapes, escaping, width cuts, and the budget.

use super::*;
use gander_summary::scan;
use gander_tree::{Fold, Tree};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

fn summary(input: &[u8], n: usize) -> Summary {
    scan("a.txt".into(), input, n, false).unwrap()
}

fn listing(name: &str, files: &[(&str, &[u8])]) -> Listing {
    let mut tree = Tree::new(name.into());
    for (path, content) in files {
        tree.record(Path::new(path), &gander_tree::scan(*content).unwrap());
    }
    tree.into_listing()
}

fn budget(limit: usize) -> Budget {
    Budget::new(NonZeroUsize::new(limit))
}

#[test]
fn control_characters_become_escapes_and_round_trip() {
    let s = "\x1b[31m\x7f\u{9b}\n";
    let line = to_line(&s);
    assert_eq!(line, "\"\\u001b[31m\\u007f\\u009b\\n\"\n");
    let back: String = serde_json::from_str(&line).unwrap();
    assert_eq!(back, s);
}

#[test]
fn two_line_file_object() {
    assert_eq!(
        file(&summary(b"a\nb\n", 1), 120, false, None),
        concat!(
            r#"{"schema":1,"source":"a.txt","kind":"file","partial":false,"lines":2,"bytes":4,"#,
            r#""format":null,"first":["a"],"last":["b"]}"#,
            "\n"
        )
    );
}

#[test]
fn empty_input_has_empty_samples() {
    assert_eq!(
        file(&summary(b"", 1), 120, false, None),
        concat!(
            r#"{"schema":1,"source":"a.txt","kind":"file","partial":false,"lines":0,"bytes":0,"#,
            r#""format":null,"first":[],"last":[]}"#,
            "\n"
        )
    );
}

#[test]
fn samples_cut_to_width_and_lossy() {
    let line = file(&summary(b"abcdef\na\xffb\n", 1), 4, true, None);
    assert!(line.contains(r#""partial":true"#), "{line}");
    assert!(
        line.contains(r#""first":["abc…"],"last":["a�b"]"#),
        "{line}"
    );
}

#[test]
fn skipped_line() {
    assert_eq!(skipped(3), "{\"schema\":1,\"skipped\":3}\n");
}

fn mixed() -> Listing {
    listing(
        "d",
        &[
            ("sub/a.rs", b"//! alpha\n"),
            ("sub/b.rs", b"b\nb\n"),
            ("x.txt", b"\n\n  hello\n"),
            ("y.bin", b"\0\x01"),
            ("z.txt", b"\n \n"),
        ],
    )
}

const MIXED: &str = concat!(
    r#"{"schema":1,"source":"d","kind":"directory","partial":false,"files":5,"lines":8,"#,
    r#""bytes":29,"unreadable":0,"hidden":0,"children":["#,
    r#"{"name":"sub","kind":"directory","files":2,"lines":3,"bytes":14,"unreadable":0},"#,
    r#"{"name":"x.txt","kind":"file","lines":3,"bytes":10,"hint":"hello"},"#,
    r#"{"name":"z.txt","kind":"file","lines":2,"bytes":3,"hint":null},"#,
    r#"{"name":"y.bin","kind":"binary","bytes":2}]}"#,
    "\n"
);

#[test]
fn mixed_directory_object() {
    assert_eq!(
        directory(&mixed(), None, 120, &mut Budget::new(None)),
        Admitted::Complete(MIXED.to_owned())
    );
}

#[test]
fn unreadable_child_and_hint_cut() {
    let mut tree = Tree::new("u".into());
    tree.record(
        Path::new("h.txt"),
        &gander_tree::scan(&b"hello world\n"[..]).unwrap(),
    );
    tree.fail(Path::new("locked"));
    let Admitted::Complete(line) = directory(&tree.into_listing(), None, 5, &mut Budget::new(None))
    else {
        unreachable!("an unlimited budget admits everything");
    };
    assert!(line.contains(r#""unreadable":1,"hidden":0,"#), "{line}");
    assert!(
        line.contains(r#"{"name":"h.txt","kind":"file","lines":1,"bytes":12,"hint":"hell…"}"#),
        "{line}"
    );
    assert!(
        line.contains(r#"{"name":"locked","kind":"unreadable"}"#),
        "{line}"
    );
}

#[test]
fn exact_fit_is_complete() {
    assert_eq!(
        directory(&mixed(), None, 120, &mut budget(MIXED.len())),
        Admitted::Complete(MIXED.to_owned())
    );
}

#[test]
fn object_without_children_that_does_not_fit_is_skipped() {
    let empty = to_line(&Directory {
        schema: SCHEMA,
        source: "d",
        kind: "directory",
        glob: None,
        partial: false,
        files: 5,
        lines: 8,
        bytes: 29,
        unreadable: 0,
        hidden: 0,
        description: None,
        package: None,
        uses: Vec::new(),
        view: None,
        children: Vec::new(),
        more: None,
    });
    assert_eq!(
        directory(&mixed(), None, 120, &mut budget(empty.len() - 1)),
        Admitted::Skipped
    );
}

#[test]
fn cut_admits_the_line_without_the_more_key() {
    let mut budget = budget(MIXED.len() - 1);
    let Admitted::Cut(line) = directory(&mixed(), None, 120, &mut budget) else {
        unreachable!("one byte short of the whole object cuts it");
    };
    assert!(line.ends_with("],\"more\":1}\n"), "{line}");
    let admitted = line.len() - r#","more":1"#.len();
    assert!(budget.admit(MIXED.len() - 1 - admitted));
    assert!(!budget.admit(1));
    let object: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(object["children"].as_array().unwrap().len(), 3);
    assert_eq!(object["more"], 1);
}

fn detected(input: &[u8]) -> Summary {
    scan("a.txt".into(), input, 1, true).unwrap()
}

#[test]
fn csv_object_key_order() {
    assert_eq!(
        file(&detected(b"x,y\n1,2\n3,4\n"), 120, false, None),
        concat!(
            r#"{"schema":1,"source":"a.txt","kind":"file","partial":false,"lines":3,"bytes":12,"#,
            r#""format":"csv","delimiter":",","header":true,"columns":["x","y"],"#,
            r#""first":["1,2"],"last":["3,4"]}"#,
            "\n"
        )
    );
}

#[test]
fn tsv_delimiter_is_an_escaped_tab() {
    let line = file(&detected(b"1\t2\n3\t4\n"), 120, false, None);
    assert!(
        line.contains(r#""format":"tsv","delimiter":"\t","header":false,"columns":[],"#),
        "{line}"
    );
}

#[test]
fn other_formats_have_no_table_keys() {
    assert_eq!(
        file(&detected(b"{\"a\":1}\n"), 120, false, None),
        concat!(
            r#"{"schema":1,"source":"a.txt","kind":"file","partial":false,"lines":1,"bytes":8,"#,
            r#""format":"json","first":["{\"a\":1}"],"last":[]}"#,
            "\n"
        )
    );
}

#[test]
fn column_names_are_cut_to_width() {
    let line = file(&detected(b"abcdef,b\n1,2\n"), 4, false, None);
    assert!(line.contains(r#""columns":["abc…","b"]"#), "{line}");
}

fn queried(name: &str, top: Option<usize>, files: &[(&str, &[u8])]) -> Listing {
    let mut tree = Tree::with_fold(name.into(), Fold::new(top.and_then(NonZeroUsize::new)));
    for (path, content) in files {
        tree.record(Path::new(path), &gander_tree::scan(*content).unwrap());
    }
    tree.into_listing()
}

fn unlimited(listing: &Listing, glob: Option<&[String]>) -> String {
    let Admitted::Complete(line) = directory(listing, glob, 120, &mut Budget::new(None)) else {
        unreachable!("an unlimited budget admits everything");
    };
    line
}

#[test]
fn selection_with_file_lines() {
    let q = queried("q", None, &[("a.ts", b"a\n"), ("lib/b.ts", b"b\nb\n")]);
    let glob = [
        "*.ts".to_owned(),
        "!*.test.ts".to_owned(),
        "!_tests_".to_owned(),
    ];
    assert_eq!(
        unlimited(&q, Some(&glob)),
        concat!(
            r#"{"schema":1,"source":"q","kind":"directory","glob":["*.ts","!*.test.ts","!_tests_"],"#,
            r#""partial":false,"files":2,"lines":3,"bytes":6,"unreadable":0,"hidden":0,"#,
            r#""view":"files","children":["#,
            r#"{"name":"lib/b.ts","kind":"file","lines":2,"bytes":4,"hint":"b"},"#,
            r#"{"name":"a.ts","kind":"file","lines":1,"bytes":2,"hint":"a"}]}"#,
            "\n"
        )
    );
}

#[test]
fn top_without_selection_has_view_but_no_glob() {
    let q = queried("q", Some(1), &[("a.ts", b"a\n"), ("lib/b.ts", b"b\nb\n")]);
    let line = unlimited(&q, None);
    assert!(!line.contains(r#""glob""#), "{line}");
    assert!(line.contains(r#""hidden":0,"view":"files","children":[{"name":"lib/b.ts""#));
}

#[test]
fn group_lines_have_directory_and_direct_objects() {
    let mut files: Vec<String> = (1..=20).map(|i| format!("src/lib/l{i:02}.ts")).collect();
    files.push("src/main.ts".to_owned());
    let files: Vec<(&str, &[u8])> = files.iter().map(|p| (p.as_str(), &b"x\n"[..])).collect();
    let line = unlimited(&queried("g", None, &files), None);
    assert!(line.contains(r#""view":"groups""#), "{line}");
    assert!(
        line.contains(
            r#"{"name":"src/lib","kind":"directory","files":20,"lines":20,"bytes":40,"unreadable":0}"#
        ),
        "{line}"
    );
    assert!(
        line.contains(
            r#"{"name":"src/*","kind":"direct","files":1,"lines":1,"bytes":2,"unreadable":0}"#
        ),
        "{line}"
    );
}

#[test]
fn doc_object_only_when_the_text_has_a_doc_line() {
    let s = scan(
        "assert.rs".into(),
        &b"// Vendored\n//! Recoverable assertions.\nfn f() {}\n"[..],
        1,
        false,
    )
    .unwrap();
    assert!(
        file(&s, 80, false, None)
            .contains(r#""doc":{"line":2,"text":"//! Recoverable assertions."}"#)
    );
    let s = scan(
        "walk.rs".into(),
        &b"//! Walking.\nfn f() {}\n"[..],
        1,
        false,
    )
    .unwrap();
    assert!(!file(&s, 80, false, None).contains("\"doc\""));
}

fn with_child_purpose(mut listing: Listing, purpose: Purpose) -> Listing {
    let Body::Children(children) = &mut listing.body else {
        unreachable!("a listing without a query has child lines");
    };
    let ChildKind::Dir { purpose: slot, .. } = &mut children[0].kind else {
        unreachable!("the first child is a directory");
    };
    *slot = Some(purpose);
    listing
}

fn count_package() -> Package {
    Package {
        name: Some("count".to_owned()),
        description: "Line counting".to_owned(),
    }
}

#[test]
fn described_child_has_description_and_package() {
    let d = listing("crates", &[("count/lib.rs", b"x\n")]);
    let d = with_child_purpose(d, Purpose::Package(count_package()));
    assert!(unlimited(&d, None).contains(
        r#"{"name":"count","kind":"directory","files":1,"lines":1,"bytes":2,"unreadable":0,"description":"Line counting","package":"count"}"#
    ));
}

#[test]
fn counted_child_has_packages_and_no_description() {
    let d = listing("r", &[("crates/a/lib.rs", b"x\n")]);
    let d = with_child_purpose(d, Purpose::Packages(7));
    assert!(unlimited(&d, None).contains(
        r#"{"name":"crates","kind":"directory","files":1,"lines":1,"bytes":2,"unreadable":0,"packages":7}"#
    ));
}

#[test]
fn argument_fields_follow_hidden() {
    let mut d = listing("p", &[("f", b"x\n")]);
    d.about = Some(Package {
        name: Some("pydantic-ai".to_owned()),
        description: "AI Agent Framework".to_owned(),
    });
    assert!(unlimited(&d, None).contains(
        r#""hidden":0,"description":"AI Agent Framework","package":"pydantic-ai","children""#
    ));
}

#[test]
fn description_without_name_has_no_package_and_is_cut() {
    let d = listing("r", &[("a/f", b"x\n")]);
    let package = Package {
        name: None,
        description: "d".repeat(20),
    };
    let d = with_child_purpose(d, Purpose::Package(package));
    let Admitted::Complete(line) = directory(&d, None, 5, &mut Budget::new(None)) else {
        unreachable!("an unlimited budget admits every child");
    };
    assert!(
        line.contains(r#""unreadable":0,"description":"dddd…"}"#),
        "{line}"
    );
}

fn with_child_uses(mut listing: Listing, uses: &[&str]) -> Listing {
    let Body::Children(children) = &mut listing.body else {
        unreachable!("a listing without a query has child lines");
    };
    let ChildKind::Dir { uses: slot, .. } = &mut children[0].kind else {
        unreachable!("the first child is a directory");
    };
    *slot = uses.iter().map(PathBuf::from).collect();
    listing
}

#[test]
fn uses_lists_every_package_used() {
    let mut d = with_child_uses(listing("r", &[("a/f", b"x\n")]), &["b", "../xtask"]);
    d.uses = vec![PathBuf::from("../core")];
    let line = unlimited(&d, None);
    assert!(
        line.contains(r#""unreadable":0,"uses":["b","../xtask"]}"#),
        "{line}"
    );
    assert!(
        line.contains(r#""hidden":0,"uses":["../core"],"children""#),
        "{line}"
    );
}

#[test]
fn short_budget_drops_uses_before_any_child() {
    let mut d = with_child_uses(listing("r", &[("a/f", b"x\n")]), &["b"]);
    d.uses = vec![PathBuf::from("../core")];
    let full = unlimited(&d, None);
    let Admitted::Complete(line) = directory(&d, None, 120, &mut budget(full.len() - 1)) else {
        unreachable!("the object without uses fits");
    };
    assert!(!line.contains("uses"), "{line}");
    assert!(line.contains(r#""name":"a""#), "{line}");
}
