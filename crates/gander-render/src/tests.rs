//! Unit tests for summary rendering: layouts, number formats, escaping, and bounds.

use super::*;
use gander_summary::scan;
use gander_tree::{Fold, Hidden, Tree};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

fn listing(name: &str, files: &[(&str, &[u8])]) -> Listing {
    let mut tree = Tree::new(name.into());
    for (path, content) in files {
        tree.record(Path::new(path), &gander_tree::scan(*content).unwrap());
    }
    tree.into_listing()
}

fn unlimited(listing: &Listing, width: usize) -> String {
    match directory(listing, None, width, &mut Budget::new(None)) {
        Admitted::Complete(text) => Some(text),
        Admitted::Skipped | Admitted::Cut(_) => None,
    }
    .expect("an unlimited budget admits every line")
}

#[test]
fn mixed_directory_layout() {
    let d = listing(
        "d",
        &[
            ("sub/a.rs", b"//! alpha\n"),
            ("sub/b.rs", b"b\nb\n"),
            ("x.txt", b"\n\n  hello\n"),
            ("y.bin", b"\0\x01"),
        ],
    );
    assert_eq!(
        unlimited(&d, 120),
        "d/ · 4 files · 6 lines · 26 B\n\
         \x20 sub/   2 files · 3 lines · 14 B\n\
         \x20 x.txt  3 lines · 10 B · hello\n\
         \x20 y.bin  2 B · binary\n"
    );
}

#[test]
fn empty_directory_header_only() {
    assert_eq!(
        unlimited(&listing("e/", &[]), 120),
        "e/ · 0 files · 0 lines · 0 B\n"
    );
}

#[test]
fn singular_counts_and_padding() {
    let s = listing("s", &[("one.txt", b"x"), ("z.txt", b"")]);
    assert_eq!(
        unlimited(&s, 120),
        "s/ · 2 files · 1 line · 1 B\n\
         \x20 one.txt  1 line · 1 B · x\n\
         \x20 z.txt    0 lines · 0 B\n"
    );
    let one = listing("o", &[("sub/a", b"a\n")]);
    assert_eq!(
        unlimited(&one, 120),
        "o/ · 1 file · 1 line · 2 B\n  sub/  1 file · 1 line · 2 B\n"
    );
}

#[test]
fn blank_only_file_has_no_hint() {
    let b = listing("b", &[("blank", b"\n  \n")]);
    assert_eq!(
        unlimited(&b, 120),
        "b/ · 1 file · 2 lines · 4 B\n  blank  2 lines · 4 B\n"
    );
}

#[test]
fn unreadable_child_and_header_suffix() {
    let mut tree = Tree::new("p".into());
    tree.record(
        Path::new("ok.txt"),
        &gander_tree::scan(&b"ok\n"[..]).unwrap(),
    );
    tree.record_dir(Path::new("locked"));
    tree.fail(Path::new("locked"));
    tree.fail(Path::new("secret.txt"));
    assert_eq!(
        unlimited(&tree.into_listing(), 120),
        "p/ · 1 file · 1 line · 3 B · 2 unreadable\n\
         \x20 locked/     0 files · 0 lines · 0 B · 1 unreadable\n\
         \x20 ok.txt      1 line · 3 B · ok\n\
         \x20 secret.txt  unreadable\n"
    );
}

#[test]
fn child_line_cut_to_width_including_indent() {
    let long = [b'h'; 300];
    let d = listing("d", &[("f", &long)]);
    let text = unlimited(&d, 40);
    let line = text.lines().nth(1).unwrap();
    assert_eq!(line.chars().count(), 40);
    assert!(line.starts_with("  f  1 line · 300 B · hhh"), "{line:?}");
    assert!(line.ends_with('…'), "{line:?}");
}

#[test]
fn header_is_not_cut() {
    let d = listing("a-long-directory-name", &[("f", b"x")]);
    let text = unlimited(&d, 10);
    assert_eq!(
        text.lines().next(),
        Some("a-long-directory-name/ · 1 file · 1 line · 1 B")
    );
}

#[test]
fn control_characters_in_hint_and_name_escaped() {
    let d = listing("d", &[("\x1bn", b"a\x1b[31mb\n")]);
    assert_eq!(
        unlimited(&d, 120),
        "d/ · 1 file · 1 line · 8 B\n  \\u{1b}n  1 line · 8 B · a\\u{1b}[31mb\n"
    );
}

#[test]
fn children_cut_with_more_notice() {
    let files: Vec<(String, &[u8])> = (0..10).map(|i| (format!("f{i}"), &b"x"[..])).collect();
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, c)| (n.as_str(), *c)).collect();
    let d = listing("d", &files);
    let header = "d/ · 10 files · 10 lines · 10 B\n";
    let child = "  f0  1 line · 1 B · x\n";
    let mut budget = Budget::new(NonZeroUsize::new(header.len() + 3 * child.len()));
    assert_eq!(
        directory(&d, None, 120, &mut budget),
        Admitted::Cut(format!(
            "{header}{child}  f1  1 line · 1 B · x\n  f2  1 line · 1 B · x\n  … +7 more (--max-output)\n"
        ))
    );
    assert!(!budget.admit(1));
}

fn package(name: Option<&str>, description: &str) -> Package {
    Package {
        name: name.map(str::to_owned),
        description: description.to_owned(),
    }
}

/// Returns a listing of `d` holding the directory `name` with one file, given `purpose`.
fn purposed(name: &str, purpose: Purpose) -> Listing {
    let mut d = listing("d", &[(&format!("{name}/f"), b"x")]);
    let Body::Children(children) = &mut d.body else {
        unreachable!("a listing without a query has child lines");
    };
    let ChildKind::Dir { purpose: slot, .. } = &mut children[0].kind else {
        unreachable!("the only child is a directory");
    };
    *slot = Some(purpose);
    d
}

fn dir_row(listing: &Listing, width: usize) -> String {
    unlimited(listing, width).lines().nth(1).unwrap().to_owned()
}

#[test]
fn directory_row_ends_with_its_description() {
    let d = purposed(
        "count",
        Purpose::Package(package(Some("count"), "Line counting")),
    );
    assert_eq!(
        dir_row(&d, 120),
        "  count/  1 file · 1 line · 1 B · Line counting"
    );
}

#[test]
fn directory_row_names_a_package_named_otherwise() {
    let d = purposed(
        "examples",
        Purpose::Package(package(Some("pydantic-ai-examples"), "Examples")),
    );
    assert_eq!(
        dir_row(&d, 120),
        "  examples/  1 file · 1 line · 1 B · pydantic-ai-examples: Examples"
    );
}

#[test]
fn package_name_matches_up_to_case_and_separators() {
    for (name, dir) in [
        ("pydantic-graph", "pydantic_graph"),
        ("My.Pkg", "my-pkg"),
        ("a_b", "A.B"),
    ] {
        let d = purposed(dir, Purpose::Package(package(Some(name), "Graphs")));
        assert!(
            dir_row(&d, 120).ends_with("1 B · Graphs"),
            "{name} in {dir}"
        );
    }
    let d = purposed("graph", Purpose::Package(package(Some("graphs"), "G")));
    assert!(dir_row(&d, 120).ends_with("1 B · graphs: G"));
}

#[test]
fn directory_row_counts_packages_below() {
    let d = purposed("crates", Purpose::Packages(7));
    assert_eq!(
        dir_row(&d, 120),
        "  crates/  1 file · 1 line · 1 B · 7 packages"
    );
    let d = purposed("web", Purpose::Packages(1));
    assert_eq!(
        dir_row(&d, 120),
        "  web/  1 file · 1 line · 1 B · 1 package"
    );
}

#[test]
fn control_characters_in_description_escaped() {
    let d = purposed("a", Purpose::Package(package(None, "Bell\u{7} here")));
    assert_eq!(
        dir_row(&d, 120),
        "  a/  1 file · 1 line · 1 B · Bell\\u{7} here"
    );
}

#[test]
fn long_description_cut_to_width() {
    let d = purposed("a", Purpose::Package(package(None, &"d".repeat(500))));
    let row = dir_row(&d, 80);
    assert_eq!(row.chars().count(), 80);
    assert!(row.ends_with('…'), "{row:?}");
}

fn about(name: &str, base_name: &str) -> Listing {
    let mut d = listing("d", &[("f", b"x")]);
    d.about = Some(package(Some(name), "AI Agent Framework"));
    d.base_name = Some(base_name.to_owned());
    d
}

#[test]
fn about_line_follows_the_header() {
    assert_eq!(
        unlimited(&about("pydantic-ai", "pydantic-ai"), 120),
        "d/ · 1 file · 1 line · 1 B\n  about: AI Agent Framework\n  f  1 line · 1 B · x\n"
    );
    let text = unlimited(&about("pydantic-ai", "checkout"), 30);
    assert_eq!(text.lines().nth(1), Some("  about: pydantic-ai: AI Agen…"));
}

#[test]
fn about_line_that_does_not_fit_cuts_every_row() {
    let d = about("p", "p");
    let header = "d/ · 1 file · 1 line · 1 B\n";
    let mut budget = Budget::new(NonZeroUsize::new(header.len() + 5));
    assert_eq!(
        directory(&d, None, 120, &mut budget),
        Admitted::Cut(format!("{header}  … +1 more (--max-output)\n"))
    );
}

#[test]
fn totals_only_has_no_about_line() {
    let Admitted::Complete(text) =
        directory_header(&about("p", "p"), None, 120, &mut Budget::new(None))
    else {
        unreachable!("an unlimited budget admits every line");
    };
    assert_eq!(text, "d/ · 1 file · 1 line · 1 B\n");
}

/// Returns a listing of `d` holding the directories `a` and `b`, one file each, `a` using
/// each of `uses`.
fn using(uses: &[&str]) -> Listing {
    let mut d = listing("d", &[("a/f", b"xx"), ("b/f", b"x")]);
    let Body::Children(children) = &mut d.body else {
        unreachable!("a listing without a query has child lines");
    };
    let ChildKind::Dir { uses: slot, .. } = &mut children[0].kind else {
        unreachable!("the first child is a directory");
    };
    *slot = uses.iter().map(PathBuf::from).collect();
    d
}

#[test]
fn package_using_others_gets_a_line_below_its_row() {
    assert_eq!(
        unlimited(&using(&["b", "../xtask"]), 120),
        "d/ · 2 files · 2 lines · 3 B\n  a/  1 file · 1 line · 2 B\n      → b ../xtask\n  b/  1 file · 1 line · 1 B\n"
    );
}

#[test]
fn uses_line_keeps_whole_names_then_counts_the_rest() {
    let d = using(&["base-db", "hir-def", "hir-expand", "intern"]);
    let text = unlimited(&d, 30);
    assert_eq!(text.lines().nth(2), Some("      → base-db hir-def +2"));
    let text = unlimited(&d, 12);
    assert_eq!(text.lines().nth(2), Some("      → +4"));
}

#[test]
fn uses_line_escapes_control_characters() {
    let text = unlimited(&using(&["b\u{1b}[0m"]), 120);
    assert_eq!(text.lines().nth(2), Some("      → b\\u{1b}[0m"));
}

#[test]
fn short_budget_drops_every_uses_line_before_any_row() {
    let d = using(&["b"]);
    let full = unlimited(&d, 120);
    let without =
        "d/ · 2 files · 2 lines · 3 B\n  a/  1 file · 1 line · 2 B\n  b/  1 file · 1 line · 1 B\n";
    let mut budget = Budget::new(NonZeroUsize::new(full.len() - 1));
    assert_eq!(
        directory(&d, None, 120, &mut budget),
        Admitted::Complete(without.to_owned())
    );
    let mut budget = Budget::new(NonZeroUsize::new(full.len()));
    assert_eq!(
        directory(&d, None, 120, &mut budget),
        Admitted::Complete(full)
    );
}

#[test]
fn about_line_is_followed_by_the_argument_uses() {
    let mut d = about("p", "p");
    d.uses = vec![PathBuf::from("../core")];
    assert_eq!(
        unlimited(&d, 120),
        "d/ · 1 file · 1 line · 1 B\n  about: AI Agent Framework\n         → ../core\n  f  1 line · 1 B · x\n"
    );
}

fn hidden(name: &str, dir: bool) -> Hidden {
    Hidden {
        name: name.into(),
        dir,
    }
}

fn hiding(n: u64, names: &[Hidden]) -> Listing {
    let mut g = listing("g", &[("a.txt", b"a\n")]);
    g.hidden = n;
    g.hidden_names = names.to_vec();
    g
}

fn footer(n: u64, names: &[Hidden], width: usize) -> String {
    let text = unlimited(&hiding(n, names), width);
    text.lines().last().unwrap_or_default().to_owned()
}

/// The skipped direct children of the `r` fixture in `tests/it/directory.rs`.
fn r_names() -> [Hidden; 4] {
    [
        hidden("target", true),
        hidden(".git", true),
        hidden(".gitignore", false),
        hidden(".hidden", true),
    ]
}

#[test]
fn footer_after_children() {
    let names = [hidden("TASKS.md", false), hidden(".git", true)];
    assert_eq!(
        unlimited(&hiding(2, &names), 120),
        "g/ · 1 file · 1 line · 2 B\n\
         \x20 a.txt  1 line · 2 B · a\n\
         \x20 … 2 hidden: TASKS.md  .git/\n"
    );
}

#[test]
fn one_named_entry() {
    assert_eq!(
        footer(1, &[hidden(".env", false)], 120),
        "  … 1 hidden: .env"
    );
}

#[test]
fn grouped_footer_count() {
    assert_eq!(
        footer(1234, &[hidden(".env", false)], 120),
        "  … 1,234 hidden: .env  +1,233"
    );
}

#[test]
fn no_footer_when_nothing_hidden() {
    assert_eq!(
        unlimited(&hiding(0, &[]), 120),
        "g/ · 1 file · 1 line · 2 B\n  a.txt  1 line · 2 B · a\n"
    );
}

#[test]
fn unnamed_entries_end_with_plus_k() {
    assert_eq!(
        footer(5, &r_names(), 120),
        "  … 5 hidden: target/  .git/  .gitignore  .hidden/  +1"
    );
}

#[test]
fn no_plus_k_when_every_entry_named() {
    assert_eq!(
        footer(4, &r_names(), 120),
        "  … 4 hidden: target/  .git/  .gitignore  .hidden/"
    );
}

#[test]
fn only_nested_entries_say_below() {
    assert_eq!(footer(1, &[], 120), "  … 1 hidden below");
}

#[test]
fn below_cut_to_width() {
    assert_eq!(footer(1, &[], 12), "  … 1 hidde…");
}

#[test]
fn names_escaped_and_dirs_get_a_slash() {
    let names = [hidden("a\x1b", false), hidden("d\n", true)];
    assert_eq!(footer(2, &names, 120), "  … 2 hidden: a\\u{1b}  d\\n/");
}

#[test]
fn names_that_do_not_fit_are_counted_in_k() {
    assert_eq!(footer(5, &r_names(), 30), "  … 5 hidden: target/  +4");
}

#[test]
fn shorter_later_name_does_not_jump_ahead() {
    let names = [hidden("long-name-here", false), hidden(".e", false)];
    assert_eq!(footer(3, &names, 25), "  … 3 hidden: +3");
}

#[test]
fn footer_cut_when_no_name_fits() {
    let names = [hidden("TASKS.md", false), hidden(".git", true)];
    assert_eq!(footer(2, &names, 12), "  … 2 hidde…");
}

#[test]
fn footer_follows_the_more_line() {
    let mut d = listing("d", &[("f0", b"x"), ("f1", b"x"), ("f2", b"x")]);
    d.hidden = 1;
    d.hidden_names = vec![hidden(".env", false)];
    let header = "d/ · 3 files · 3 lines · 3 B\n";
    let child = "  f0  1 line · 1 B · x\n";
    let mut budget = Budget::new(NonZeroUsize::new(header.len() + child.len()));
    assert_eq!(
        directory(&d, None, 120, &mut budget),
        Admitted::Cut(format!(
            "{header}{child}  … +2 more (--max-output)\n  … 1 hidden: .env\n"
        ))
    );
}

#[test]
fn overflowing_footer_is_written_and_cuts() {
    let header = "g/ · 1 file · 1 line · 2 B\n";
    let child = "  a.txt  1 line · 2 B · a\n";
    let mut budget = Budget::new(NonZeroUsize::new(header.len() + child.len()));
    assert_eq!(
        directory(&hiding(1, &[hidden(".env", false)]), None, 120, &mut budget),
        Admitted::Cut(format!("{header}{child}  … 1 hidden: .env\n"))
    );
    assert!(!budget.admit(1));
}

#[test]
fn header_refused_is_skipped() {
    let d = listing("d", &[("f", b"x")]);
    let mut budget = Budget::new(NonZeroUsize::new(5));
    assert_eq!(directory(&d, None, 120, &mut budget), Admitted::Skipped);
    assert!(budget.admit(5));
}

#[test]
fn summary_format() {
    let s = scan("t".into(), &b"a,b\n1,2\n"[..], 1, false).unwrap();
    assert_eq!(
        summary(&s, 120, Some(OUTLINE_ROWS)),
        "t · 2 lines · 8 B\nfirst: a,b\nlast:  1,2\n"
    );
    let s = scan("t".into(), &b"x"[..], 1, false).unwrap();
    assert_eq!(
        summary(&s, 120, Some(OUTLINE_ROWS)),
        "t · 1 line · 1 B\nfirst: x\n"
    );
}

#[test]
fn passthrough_line() {
    assert_eq!(
        passthrough("stdin", Count::of(b"a\nb\n")),
        "[stdin] 2 lines · 4 B\n"
    );
    assert_eq!(
        passthrough("input", Count::of(b"a\n")),
        "[input] 1 line · 2 B\n"
    );
    assert_eq!(passthrough("grep", Count::of(b"")), "[grep] 0 lines\n");
    assert_eq!(
        passthrough("x", Count::of(&b"\n".repeat(1_204_332))),
        "[x] 1,204,332 lines · 1.1 MiB\n"
    );
    assert_eq!(
        passthrough("\u{1b}[31mx", Count::of(b"a")),
        "[\\u{1b}[31mx] 1 line · 1 B\n"
    );
}

#[test]
fn partial_line() {
    assert_eq!(
        partial("stdin", Count::of(b"a\nb\n")),
        "[stdin] ≥ 2 lines · partial: downstream closed early\n"
    );
    assert_eq!(
        partial("stdin", Count::of(b"y\n")),
        "[stdin] ≥ 1 line · partial: downstream closed early\n"
    );
    assert_eq!(
        partial("stdin", Count::of(b"")),
        "[stdin] ≥ 0 lines · partial: downstream closed early\n"
    );
    assert_eq!(
        partial("gen", Count::of(&b"y\n".repeat(32_768))),
        "[gen] ≥ 32,768 lines · partial: downstream closed early\n"
    );
    assert_eq!(
        partial("\u{1b}[31mx", Count::of(b"a")),
        "[\\u{1b}[31mx] ≥ 1 line · partial: downstream closed early\n"
    );
}

#[test]
fn live_line() {
    let count = Count::of(&b"x\n".repeat(18_402));
    assert_eq!(
        live(
            "stdin",
            count,
            2_310,
            Some(b"2026-09-28T18:44:10 INFO request ok"),
            120
        ),
        "[stdin] 18,402 lines · 2,310 lines/s · last: 2026-09-28T18:44:10 INFO request ok"
    );
    assert_eq!(
        live("stdin", Count::of(b"abc"), 0, None, 120),
        "[stdin] 1 line · 0 lines/s"
    );
    let count = Count::of(&b"\n".repeat(1_204_332));
    assert_eq!(
        live("x", count, 1_204_332, None, 120),
        "[x] 1,204,332 lines · 1,204,332 lines/s"
    );
}

#[test]
fn live_line_escapes_tabs_and_control_characters() {
    assert_eq!(
        live(
            "g\te\x1bn",
            Count::of(b"a\n"),
            1,
            Some(b"x\ty\x1b[0m\xff"),
            120
        ),
        "[g\\te\\u{1b}n] 1 line · 1 lines/s · last: x\\ty\\u{1b}[0m\u{fffd}"
    );
}

#[test]
fn live_line_cut_to_width() {
    let line = b"y".repeat(100);
    let s = live("stdin", Count::of(b"a\n"), 0, Some(&line), 40);
    assert_eq!(s.chars().count(), 40);
    assert!(s.ends_with('…'));
}

#[test]
fn skipped_notice_singular_and_plural() {
    assert_eq!(skipped(1), "… skipped 1 input (--max-output)\n");
    assert_eq!(skipped(3), "… skipped 3 inputs (--max-output)\n");
}

#[test]
fn clean_escapes_and_cuts() {
    assert_eq!(clean(b"a\x1b[31mb", 120), "a\\u{1b}[31mb");
    assert_eq!(clean("héllo wörld".as_bytes(), 5), "héll…");
    assert_eq!(clean(b"abc", 3), "abc");
}

#[test]
fn formats_numbers() {
    assert_eq!(fmt_count(0), "0");
    assert_eq!(fmt_count(48_213), "48,213");
    assert_eq!(fmt_count(1_204_332), "1,204,332");
    assert_eq!(fmt_size(1023), "1023 B");
    assert_eq!(fmt_size(1024), "1.0 KiB");
    assert_eq!(fmt_size(3_251_034), "3.1 MiB");
    assert_eq!(fmt_size(187 * 1024 * 1024), "187 MiB");
}

fn detected(input: &[u8], n: usize) -> Summary {
    scan("t".into(), input, n, true).unwrap()
}

#[test]
fn every_format_label() {
    let table = |delimiter, header: bool| {
        Format::Delimited(Delimited {
            delimiter,
            header: header.then(|| vec![b"a".to_vec()]),
        })
    };
    let cases = [
        (Format::Text, None),
        (Format::Binary, Some("binary")),
        (Format::Json, Some("JSON")),
        (Format::JsonLines, Some("JSON Lines")),
        (
            table(Delimiter::Comma, true),
            Some("CSV (comma-delimited, with header)"),
        ),
        (
            table(Delimiter::Semicolon, false),
            Some("CSV (semicolon-delimited, no header)"),
        ),
        (
            table(Delimiter::Pipe, true),
            Some("CSV (pipe-delimited, with header)"),
        ),
        (table(Delimiter::Tab, true), Some("TSV (with header)")),
        (table(Delimiter::Tab, false), Some("TSV (no header)")),
        (Format::Logfmt, Some("logfmt")),
        (Format::Yaml, Some("YAML")),
        (Format::Xml, Some("XML")),
        (Format::AccessLog, Some("access log")),
        (Format::Syslog, Some("syslog")),
        (Format::Columnar, Some("columnar")),
    ];
    for (format, expected) in cases {
        assert_eq!(label(&format).as_deref(), expected, "{format:?}");
    }
}

#[test]
fn csv_summary_layout() {
    assert_eq!(
        summary(&detected(b"a,b\n1,2\n3,4\n", 1), 120, Some(OUTLINE_ROWS)),
        "t · 3 lines · 12 B · CSV (comma-delimited, with header)\n\
         columns: a, b\n\
         first:   1,2\n\
         last:    3,4\n"
    );
}

#[test]
fn binary_summary_is_the_header_alone() {
    assert_eq!(
        summary(&detected(b"\0\x01\n", 3), 120, Some(OUTLINE_ROWS)),
        "t · 3 B · binary\n"
    );
}

#[test]
fn columns_keep_whole_names_while_they_fit() {
    let names: Vec<Vec<u8>> = (1..=50).map(|i| format!("c{i}").into_bytes()).collect();
    assert_eq!(columns(&names, 30), "columns: c1, c2, c3 … +47 more\n");
    assert_eq!(columns(&names[..3], 30), "columns: c1, c2, c3\n");
}

#[test]
fn name_wider_than_the_width_is_left_out() {
    let names = [b"a_very_long_column_name".to_vec(), b"b".to_vec()];
    assert_eq!(columns(&names, 24), "columns: … +2 more\n");
    assert_eq!(columns(&names, 10), "columns: …\n");
}

#[test]
fn column_names_are_escaped() {
    assert_eq!(
        columns(&[b"a\x1b[31m".to_vec(), b"b".to_vec()], 120),
        "columns: a\\u{1b}[31m, b\n"
    );
}

/// Returns the listing of `files` under a query, as the walk builds it from selected files.
fn queried(name: &str, top: Option<usize>, files: &[(&str, &[u8])]) -> Listing {
    let fold = Fold::new(top.and_then(NonZeroUsize::new));
    let mut tree = Tree::with_fold(name.into(), fold);
    for (path, content) in files {
        tree.record(Path::new(path), &gander_tree::scan(*content).unwrap());
    }
    tree.into_listing()
}

fn with_glob(listing: &Listing, glob: &[&str], width: usize, budget: &mut Budget) -> Admitted {
    let glob: Vec<String> = glob.iter().map(|p| (*p).to_owned()).collect();
    directory(listing, Some(&glob), width, budget)
}

fn g_files() -> Vec<(String, &'static [u8])> {
    let mut files = vec![
        ("src/main.ts".to_owned(), &b"x\n"[..]),
        ("src/features/f.ts".to_owned(), b"x\n"),
        ("src/features/ai/deep/d1.ts".to_owned(), b"x\n"),
    ];
    files.extend((1..=8).map(|i| (format!("src/features/pay/p{i}.ts"), &b"x\n"[..])));
    files.extend((1..=6).map(|i| (format!("src/features/ai/a{i}.ts"), &b"x\n"[..])));
    files.extend((1..=4).map(|i| (format!("src/lib/l{i}.ts"), &b"x\n"[..])));
    files
}

fn g_listing() -> Listing {
    let files = g_files();
    let files: Vec<(&str, &[u8])> = files.iter().map(|(p, c)| (p.as_str(), *c)).collect();
    queried("g", None, &files)
}

#[test]
fn selection_file_lines() {
    let q = queried(
        "q",
        None,
        &[
            ("a.ts", b"a\n"),
            ("a.test.ts", b"t\n"),
            ("lib/b.ts", b"b\nb\n"),
            ("lib/_tests_/c.ts", b"c\n"),
        ],
    );
    assert_eq!(
        with_glob(&q, &["*.ts"], 120, &mut Budget::new(None)),
        Admitted::Complete(
            "q/ · *.ts · 4 files · 5 lines · 10 B\n  \
             lib/b.ts          2 lines · 4 B · b\n  \
             a.test.ts         1 line · 2 B · t\n  \
             a.ts              1 line · 2 B · a\n  \
             lib/_tests_/c.ts  1 line · 2 B · c\n"
                .to_owned()
        )
    );
}

#[test]
fn selection_group_lines() {
    assert_eq!(
        with_glob(&g_listing(), &["*.ts"], 120, &mut Budget::new(None)),
        Admitted::Complete(
            "g/ · *.ts · 21 files · 21 lines · 42 B\n  \
             src/features/pay/      8 files · 8 lines · 16 B\n  \
             src/features/ai/*      6 files · 6 lines · 12 B\n  \
             src/lib/               4 files · 4 lines · 8 B\n  \
             src/*                  1 file · 1 line · 2 B\n  \
             src/features/*         1 file · 1 line · 2 B\n  \
             src/features/ai/deep/  1 file · 1 line · 2 B\n"
                .to_owned()
        )
    );
}

#[test]
fn patterns_escaped_in_header() {
    let q = queried("q", None, &[]);
    assert_eq!(
        with_glob(&q, &["*.ts", "!a\x1b"], 120, &mut Budget::new(None)),
        Admitted::Complete("q/ · *.ts !a\\u{1b} · 0 files · 0 lines · 0 B\n".to_owned())
    );
}

#[test]
fn top_without_selection_keeps_the_header() {
    let q = queried("q", Some(1), &[("a.ts", b"a\n"), ("lib/b.ts", b"b\nb\n")]);
    assert_eq!(
        unlimited(&q, 120),
        "q/ · 2 files · 3 lines · 6 B\n  lib/b.ts  2 lines · 4 B · b\n"
    );
}

#[test]
fn long_path_cut_to_width() {
    let path = format!("{}/x.ts", "d".repeat(200));
    let d = queried("d", None, &[(&path, b"x\n")]);
    let text = unlimited(&d, 40);
    let line = text.lines().nth(1).unwrap();
    assert_eq!(line.chars().count(), 40);
    assert!(line.ends_with('…'));
}

#[test]
fn group_lines_cut_by_the_budget_end_with_more_and_the_footer() {
    let mut g = g_listing();
    g.hidden = 1;
    g.hidden_names = vec![hidden(".env", false)];
    let header = "g/ · *.ts · 21 files · 21 lines · 42 B\n";
    let first = "  src/features/pay/      8 files · 8 lines · 16 B\n";
    let mut budget = Budget::new(NonZeroUsize::new(header.len() + first.len()));
    assert_eq!(
        with_glob(&g, &["*.ts"], 120, &mut budget),
        Admitted::Cut(format!(
            "{header}{first}  … +5 more (--max-output)\n  … 1 hidden: .env\n"
        ))
    );
}

#[test]
fn header_of_a_text_file() {
    let s = scan("a.txt".into(), &b"a\nb\n"[..], 1, true).unwrap();
    assert_eq!(header(&s), "a.txt · 2 lines · 4 B\n");
}

const S_CSV: &[u8] = b"date,customer,amount\n2026-01-02,Acme,12.50\n2026-01-03,Beta,3.10\n";

#[test]
fn header_of_a_table_keeps_its_format_label_only() {
    let s = scan("s.csv".into(), S_CSV, 1, true).unwrap();
    assert_eq!(
        header(&s),
        "s.csv · 3 lines · 64 B · CSV (comma-delimited, with header)\n"
    );
    assert!(summary(&s, 120, Some(OUTLINE_ROWS)).starts_with(&header(&s)));
    assert_ne!(summary(&s, 120, Some(OUTLINE_ROWS)), header(&s));
}

#[test]
fn header_of_a_binary_file() {
    let s = scan("y.bin".into(), &b"\0\x01"[..], 1, true).unwrap();
    assert_eq!(header(&s), "y.bin · 2 B · binary\n");
}

fn totals_only(listing: &Listing, glob: Option<&[&str]>, budget: &mut Budget) -> Admitted {
    let glob: Option<Vec<String>> = glob.map(|g| g.iter().map(|p| (*p).to_owned()).collect());
    directory_header(listing, glob.as_deref(), 120, budget)
}

#[test]
fn directory_header_leaves_out_the_child_lines() {
    let d = listing(
        "d",
        &[
            ("sub/a.rs", b"//! alpha\n"),
            ("sub/b.rs", b"b\nb\n"),
            ("x.txt", b"\n\n  hello\n"),
            ("y.bin", b"\0\x01"),
        ],
    );
    assert_eq!(
        totals_only(&d, None, &mut Budget::new(None)),
        Admitted::Complete("d/ · 4 files · 6 lines · 26 B\n".to_owned())
    );
}

#[test]
fn directory_header_names_the_patterns() {
    let q = queried(
        "q",
        None,
        &[
            ("a.ts", b"a\n"),
            ("a.test.ts", b"t\n"),
            ("lib/b.ts", b"b\nb\n"),
            ("lib/_tests_/c.ts", b"c\n"),
        ],
    );
    assert_eq!(
        totals_only(&q, Some(&["*.ts"]), &mut Budget::new(None)),
        Admitted::Complete("q/ · *.ts · 4 files · 5 lines · 10 B\n".to_owned())
    );
}

#[test]
fn directory_header_keeps_the_hidden_footer() {
    let h = hiding(1, &[hidden(".env", false)]);
    assert_eq!(
        totals_only(&h, None, &mut Budget::new(None)),
        Admitted::Complete("g/ · 1 file · 1 line · 2 B\n  … 1 hidden: .env\n".to_owned())
    );
}

#[test]
fn directory_header_refused_is_skipped() {
    let d = listing("d", &[("f", b"x")]);
    let mut budget = Budget::new(NonZeroUsize::new(5));
    assert_eq!(totals_only(&d, None, &mut budget), Admitted::Skipped);
    assert!(budget.admit(5));
}

#[test]
fn directory_header_with_an_overflowing_footer_cuts() {
    let header = "g/ · 1 file · 1 line · 2 B\n";
    let mut budget = Budget::new(NonZeroUsize::new(header.len()));
    assert_eq!(
        totals_only(&hiding(1, &[hidden(".env", false)]), None, &mut budget),
        Admitted::Cut(format!("{header}  … 1 hidden: .env\n"))
    );
    assert!(!budget.admit(1));
}

fn source(name: &str, input: &[u8]) -> Summary {
    scan(name.into(), input, 1, false).unwrap()
}

#[test]
fn doc_line_follows_the_first_samples() {
    let s = source(
        "assert.rs",
        b"// Vendored from x\n//! Recoverable assertions.\nuse a;\nfn f() {}\n",
    );
    let out = summary(&s, 80, Some(OUTLINE_ROWS));
    assert_eq!(
        out.lines().skip(1).take(3).collect::<Vec<_>>(),
        [
            "first: // Vendored from x",
            "doc:   2: //! Recoverable assertions.",
            "last:  fn f() {}",
        ]
    );
}

#[test]
fn doc_line_is_escaped_and_cut_to_width() {
    let s = source(
        "assert.rs",
        b"// Vendored\n//! Bell \x07 then a long tail of words\nfn f() {}\n",
    );
    let doc = summary(&s, 12, Some(OUTLINE_ROWS))
        .lines()
        .find(|l| l.starts_with("doc:"))
        .map(str::to_owned);
    assert_eq!(
        doc,
        Some(format!(
            "doc:   2: {}",
            clean(b"//! Bell \x07 then a long tail of words", 12)
        ))
    );
}

#[test]
fn no_doc_line_without_a_doc() {
    let s = source("walk.rs", b"//! Walking.\nfn f() {}\n");
    assert!(!summary(&s, 80, Some(OUTLINE_ROWS)).contains("doc:"));
}

fn outline_rows(s: &Summary, width: usize) -> Vec<String> {
    let out = summary(s, width, Some(OUTLINE_ROWS));
    out.lines()
        .skip_while(|l| !l.starts_with("outline:"))
        .map(str::to_owned)
        .collect()
}

/// A Python file with `classes` classes of `methods` methods each, then `private` private
/// functions.
fn python_classes(classes: usize, methods: usize, private: usize) -> Summary {
    let mut src = String::new();
    for c in 0..classes {
        src += &format!("class C{c}:\n");
        for m in 0..methods {
            src += &format!("    def m{m}(self):\n        pass\n");
        }
    }
    for p in 0..private {
        src += &format!("def _p{p}():\n    pass\n");
    }
    source("m.py", src.as_bytes())
}

#[test]
fn outline_lists_methods_under_their_container_when_it_fits() {
    let s = source("a.rs", b"pub struct A;\nimpl A {\n    pub fn new() {}\n}\n");
    assert_eq!(
        outline_rows(&s, 80),
        [
            "outline: 2 top-level definitions",
            "  1-1  pub struct A;",
            "  2-4  impl A",
            "  3-3    pub fn new() {}",
        ]
    );
}

#[test]
fn outline_over_the_cap_collapses_methods_into_counts() {
    let rows = outline_rows(&python_classes(3, 12, 0), 80);
    assert_eq!(
        rows,
        [
            "outline: 3 top-level definitions, methods counted (--max-output)",
            "  1-25   class C0 · 12 methods",
            "  26-50  class C1 · 12 methods",
            "  51-75  class C2 · 12 methods",
        ]
    );
}

#[test]
fn outline_then_drops_private_definitions() {
    let rows = outline_rows(&python_classes(2, 1, 40), 80);
    assert_eq!(
        rows[0],
        "outline: 42 top-level definitions, methods counted, public only, 40 private not shown \
         (--max-output)"
    );
    assert_eq!(
        &rows[1..],
        ["  1-3  class C0 · 1 method", "  4-6  class C1 · 1 method"]
    );
}

#[test]
fn outline_then_cuts_with_a_count_of_the_rest() {
    let rows = outline_rows(&python_classes(0, 0, 45), 80);
    assert_eq!(rows[0], "outline: 45 top-level definitions (--max-output)");
    assert_eq!(rows.len(), 1 + 30 + 1);
    assert_eq!(rows[30], "  59-60  def _p29()");
    assert_eq!(rows[31], "  … +15 more");
}

#[test]
fn outline_without_a_row_cap_lists_everything() {
    let out = summary(&python_classes(3, 12, 0), 80, None);
    assert!(out.contains("outline: 3 top-level definitions\n"));
    assert_eq!(out.lines().filter(|l| l.contains("def m")).count(), 36);
}

#[test]
fn outline_text_is_escaped_and_cut_before_its_method_count() {
    let mut src = String::from("class Long\x1b[0mName(Base, Other, Third):\n");
    for m in 0..30 {
        src += &format!("    def m{m}(self): pass\n");
    }
    let rows = outline_rows(&source("l.py", src.as_bytes()), 40);
    assert_eq!(rows[1], "  1-31  class Long\\u{1b}[0… · 30 methods");
    assert_eq!(rows[1].chars().count(), 40);
}

#[test]
fn json_outline_carries_the_shown_rows_and_counts() {
    let json = json::file(&python_classes(2, 1, 40), 80, false, Some(OUTLINE_ROWS));
    assert!(json.contains(
        r#""outline":{"definitions":42,"view":"public","entries":[{"line":1,"end":3,"depth":0,"text":"class C0","methods":1},{"line":4,"end":6,"depth":0,"text":"class C1","methods":1}],"private":40}"#
    ));
    let json = json::file(&python_classes(0, 0, 45), 80, false, Some(OUTLINE_ROWS));
    assert!(json.contains(r#""view":"top""#) && json.contains(r#""more":15}"#));
}
