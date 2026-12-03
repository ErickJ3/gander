//! Unit tests for the file ranking and the grouping of selected files.

use super::*;
use gander_count::Count;

fn text(bytes: u64) -> ChildKind {
    let content = vec![b'x'; usize::try_from(bytes).unwrap()];
    ChildKind::Text {
        count: Count::of(&content),
        hint: None,
    }
}

/// Returns a text file of `lines` lines, each `width` bytes with its `\n`.
fn lines(lines: usize, width: usize) -> ChildKind {
    let line = [vec![b'x'; width - 1], vec![b'\n']].concat();
    ChildKind::Text {
        count: Count::of(&line.repeat(lines)),
        hint: None,
    }
}

fn delta(bytes: u64) -> Totals {
    Totals {
        files: 1,
        lines: 1,
        bytes,
        unreadable: 0,
    }
}

fn totals(files: u64, bytes: u64, unreadable: u64) -> Totals {
    Totals {
        files,
        lines: files,
        bytes,
        unreadable,
    }
}

/// Folds `files`, each one line of the given bytes, and returns the body.
fn body(top: Option<usize>, files: &[(&str, u64)]) -> Body {
    let mut fold = Fold::new(top.and_then(NonZeroUsize::new));
    for &(path, bytes) in files {
        fold.record(Path::new(path), text(bytes), delta(bytes), b"");
    }
    fold.into_body(files.len() as u64)
}

fn file_names(body: &Body) -> Vec<&str> {
    let Body::Files(files) = body else {
        unreachable!("expected file lines, got {body:?}");
    };
    files.iter().map(|c| c.name.to_str().unwrap()).collect()
}

fn groups(body: Body) -> Vec<(String, Totals)> {
    let Body::Groups(groups) = body else {
        unreachable!("expected group lines, got {body:?}");
    };
    groups
        .iter()
        .map(|g| (g.label().to_str().unwrap().to_owned(), g.totals))
        .collect()
}

fn group(label: &str, files: u64) -> (String, Totals) {
    (label.to_owned(), totals(files, files * 2, 0))
}

#[test]
fn keeps_the_k_largest() {
    let b = body(Some(2), &[("a", 1), ("b", 5), ("c", 3), ("d", 4)]);
    assert_eq!(file_names(&b), ["b", "d"]);
}

#[test]
fn ties_by_path() {
    let b = body(Some(2), &[("c", 1), ("a/b", 1), ("a.b", 1)]);
    assert_eq!(file_names(&b), ["a.b", "a/b"]);
}

#[test]
fn fewer_than_k_keeps_all() {
    let b = body(Some(10), &[("a", 1), ("b", 2)]);
    assert_eq!(file_names(&b), ["b", "a"]);
}

#[test]
fn lines_outrank_bytes() {
    let mut fold = Fold::new(NonZeroUsize::new(1));
    fold.record(Path::new("long"), lines(100, 2), delta(200), b"");
    fold.record(Path::new("wide"), lines(2, 501), delta(1002), b"");
    assert_eq!(file_names(&fold.into_body(2)), ["long"]);
}

#[test]
fn binary_files_rank_after_text_then_by_bytes() {
    let mut fold = Fold::new(NonZeroUsize::new(3));
    fold.record(Path::new("t"), text(3), delta(3), b"");
    fold.record(
        Path::new("x.png"),
        ChildKind::Binary { bytes: 9 },
        delta(9),
        b"",
    );
    fold.record(
        Path::new("y.png"),
        ChildKind::Binary { bytes: 20 },
        delta(20),
        b"",
    );
    fold.record(Path::new("s"), text(1), delta(1), b"");
    assert_eq!(file_names(&fold.into_body(4)), ["t", "s", "y.png"]);
}

#[test]
fn empty_text_file_ranks_before_binary_files() {
    let mut fold = Fold::new(NonZeroUsize::new(2));
    fold.record(
        Path::new("x.bin"),
        ChildKind::Binary { bytes: 38 },
        delta(38),
        b"",
    );
    fold.record(Path::new("empty"), text(0), delta(0), b"");
    assert_eq!(file_names(&fold.into_body(2)), ["empty", "x.bin"]);
}

#[test]
fn paths_are_slash_separated() {
    let b = body(None, &[("lib/_tests_/c.ts", 2)]);
    assert_eq!(file_names(&b), ["lib/_tests_/c.ts"]);
}

fn g_fixture() -> Vec<(String, u64)> {
    let mut files = vec![
        ("src/main.ts".to_owned(), 2),
        ("src/features/f.ts".to_owned(), 2),
        ("src/features/ai/deep/d1.ts".to_owned(), 2),
    ];
    files.extend((1..=8).map(|i| (format!("src/features/pay/p{i}.ts"), 2)));
    files.extend((1..=6).map(|i| (format!("src/features/ai/a{i}.ts"), 2)));
    files.extend((1..=4).map(|i| (format!("src/lib/l{i}.ts"), 2)));
    files
}

fn borrowed(files: &[(String, u64)]) -> Vec<(&str, u64)> {
    files.iter().map(|(p, b)| (p.as_str(), *b)).collect()
}

#[test]
fn g_fixture_gives_six_groups_in_order() {
    let files = g_fixture();
    assert_eq!(
        groups(body(None, &borrowed(&files))),
        [
            group("src/features/pay/", 8),
            group("src/features/ai/*", 6),
            group("src/lib/", 4),
            group("src/*", 1),
            group("src/features/*", 1),
            group("src/features/ai/deep/", 1),
        ]
    );
}

#[test]
fn twenty_files_stay_file_lines() {
    let files: Vec<String> = (1..=20).map(|i| format!("d{i}/x.ts")).collect();
    let files: Vec<(&str, u64)> = files.iter().map(|p| (p.as_str(), 2)).collect();
    assert_eq!(file_names(&body(None, &files)).len(), 20);
}

#[test]
fn a_split_that_does_not_fit_is_not_made() {
    let mut files: Vec<(String, u64)> =
        (1..=25).map(|i| (format!("big/d{i:02}/x.ts"), 2)).collect();
    files.push(("small/s.ts".to_owned(), 2));
    assert_eq!(
        groups(body(None, &borrowed(&files))),
        [group("big/", 25), group("small/", 1)]
    );
}

#[test]
fn more_starting_groups_than_the_limit_are_all_kept() {
    let files: Vec<(String, u64)> = (1..=25).map(|i| (format!("m{i:02}/x.ts"), 2)).collect();
    let g = groups(body(None, &borrowed(&files)));
    assert_eq!(g.len(), 25);
    assert_eq!(g[0], group("m01/", 1));
}

#[test]
fn root_direct_files_form_the_star_group() {
    let mut files: Vec<(String, u64)> = (1..=20).map(|i| (format!("a/f{i:02}.ts"), 2)).collect();
    files.push(("top.ts".to_owned(), 2));
    assert_eq!(
        groups(body(None, &borrowed(&files))),
        [group("a/", 20), group("*", 1)]
    );
}

#[test]
fn unreadable_entries_count_in_their_group() {
    let files: Vec<String> = (1..=21).map(|i| format!("a/f{i:02}.ts")).collect();
    let mut fold = Fold::new(None);
    for path in &files {
        fold.record(Path::new(path), text(2), delta(2), b"");
    }
    fold.fail(Path::new("a/b/locked.ts"));
    fold.fail(Path::new("root.ts"));
    let g = groups(fold.into_body(21));
    assert_eq!(
        g,
        [
            ("a/*".to_owned(), totals(21, 42, 0)),
            ("*".to_owned(), totals(0, 0, 1)),
            ("a/b/".to_owned(), totals(0, 0, 1)),
        ]
    );
}

#[test]
fn unreadable_file_gets_no_file_line() {
    let mut fold = Fold::new(None);
    fold.record(Path::new("ok.ts"), text(2), delta(2), b"");
    fold.fail(Path::new("locked.ts"));
    assert_eq!(file_names(&fold.into_body(1)), ["ok.ts"]);
}

#[test]
fn top_file_gets_its_meaningful_line() {
    let validators = b"import ipaddress\nimport re\n\nfrom django.core.exceptions import (\n    ValidationError,\n)\n\nEMPTY_VALUES = (None, \"\", [], (), {})\n";
    let mut fold = Fold::new(NonZeroUsize::new(1));
    for (path, head) in [
        ("a.py", &b"import os\nx = 1\n"[..]),
        ("src/validators.py", &validators[..]),
        ("b.rs", &b"//! B.\n"[..]),
    ] {
        let kind = ChildKind::Text {
            count: Count::of(head),
            hint: None,
        };
        fold.record(Path::new(path), kind, delta(head.len() as u64), head);
    }
    let Body::Files(files) = fold.into_body(3) else {
        unreachable!("expected file lines");
    };
    let hints: Vec<_> = files
        .iter()
        .map(|c| (c.name.to_str().unwrap(), &c.kind))
        .collect();
    assert_eq!(
        hints,
        [(
            "src/validators.py",
            &ChildKind::Text {
                count: Count::of(validators),
                hint: Some(b"EMPTY_VALUES = (None, \"\", [], (), {})".to_vec()),
            }
        )]
    );
}
