//! Unit tests for tree totals, child order, hints, and binary detection.

use super::*;
use std::num::NonZeroUsize;

fn file(content: &[u8]) -> Scanned {
    scan(content).unwrap()
}

fn totals(files: u64, lines: u64, bytes: u64, unreadable: u64) -> Totals {
    Totals {
        files,
        lines,
        bytes,
        unreadable,
    }
}

fn dir(totals: Totals) -> ChildKind {
    ChildKind::Dir {
        totals,
        purpose: None,
        uses: Vec::new(),
    }
}

fn children(listing: &Listing) -> &[Child] {
    let Body::Children(children) = &listing.body else {
        unreachable!("expected child lines, got {:?}", listing.body);
    };
    children
}

fn child(listing: &Listing, name: &str) -> ChildKind {
    children(listing)
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.kind.clone())
        .unwrap()
}

fn names(listing: &Listing) -> Vec<&OsStr> {
    children(listing)
        .iter()
        .map(|c| c.name.as_os_str())
        .collect()
}

#[test]
fn direct_child_hint_is_its_meaningful_line() {
    let mut tree = Tree::new("d".into());
    tree.record(
        Path::new("lib.rs"),
        &file(b"// Copyright X\n\n//! Walks.\nuse a;\n"),
    );
    tree.record(Path::new("notes.txt"), &file(b"\r\n  import this \r\n"));
    tree.record(Path::new("blank.txt"), &file(b"\n  \n"));
    let listing = tree.into_listing();
    let hint = |name| match child(&listing, name) {
        ChildKind::Text { hint, .. } => hint,
        kind => unreachable!("expected a text file, got {kind:?}"),
    };
    assert_eq!(hint("lib.rs"), Some(b"//! Walks.".to_vec()));
    assert_eq!(hint("notes.txt"), Some(b"import this".to_vec()));
    assert_eq!(hint("blank.txt"), None);
}

#[test]
fn nul_marks_binary() {
    assert!(is_binary(b"\0\x01"));
    assert!(is_binary(b"text\0"));
    assert!(!is_binary(b"\xff\xfe text"));
    assert!(!is_binary(b""));
}

#[test]
fn scan_keeps_only_the_head() {
    let mut input = vec![b'a'; WINDOW + BUF];
    input.push(0);
    let s = file(&input);
    assert_eq!(s.count.bytes(), input.len() as u64);
    assert_eq!(s.head.len(), WINDOW);
    assert!(!is_binary(&s.head));
}

fn failing_after(head: &[u8]) -> impl Read + '_ {
    head.chain(Failing)
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("read past the head"))
    }
}

#[test]
fn sized_binary_scan_stops_after_the_head() {
    let head = [0; WINDOW];
    let s = scan_sized(failing_after(&head), || Some(1 << 30), None).unwrap();
    let mut tree = Tree::new("d".into());
    tree.record(Path::new("y.bin"), &s);
    assert_eq!(
        child(&tree.into_listing(), "y.bin"),
        ChildKind::Binary { bytes: 1 << 30 }
    );
}

#[test]
fn size_below_the_bytes_read_is_not_trusted() {
    let input = [0; WINDOW + 1];
    let s = scan_sized(&input[..], || Some(0), None).unwrap();
    assert_eq!(s.bytes, input.len() as u64);
    assert!(scan_sized(failing_after(&input), || Some(0), None).is_err());
}

#[test]
fn sized_text_scan_reads_to_the_end() {
    let head = [b'a'; WINDOW];
    assert!(scan_sized(failing_after(&head), || Some(1 << 30), None).is_err());
}

#[test]
fn record_adds_to_root_and_direct_child() {
    let mut tree = Tree::new("d".into());
    tree.record(Path::new("x.txt"), &file(b"\n\n  hello\n"));
    let listing = tree.into_listing();
    assert_eq!(listing.totals, totals(1, 3, 10, 0));
    assert_eq!(
        child(&listing, "x.txt"),
        ChildKind::Text {
            count: Count::of(b"\n\n  hello\n"),
            hint: Some(b"hello".to_vec()),
        }
    );
}

#[test]
fn nested_file_counts_in_its_top_level_child() {
    let mut tree = Tree::new("d".into());
    tree.record_dir(Path::new("sub"));
    tree.record_dir(Path::new("sub/deep"));
    tree.record(Path::new("sub/a.rs"), &file(b"//! alpha\n"));
    tree.record(Path::new("sub/deep/b.rs"), &file(b"b\nb\n"));
    tree.record_dir(Path::new("empty"));
    let listing = tree.into_listing();
    assert_eq!(listing.totals, totals(2, 3, 14, 0));
    assert_eq!(child(&listing, "sub"), dir(totals(2, 3, 14, 0)));
    assert_eq!(child(&listing, "empty"), dir(Totals::default()));
    assert_eq!(children(&listing).len(), 2);
}

#[test]
fn binary_adds_files_and_bytes_but_not_lines() {
    let mut tree = Tree::new("d".into());
    tree.record(Path::new("y.bin"), &file(b"\0\x01\n"));
    tree.record(Path::new("sub/z.bin"), &file(b"\0\n\n"));
    let listing = tree.into_listing();
    assert_eq!(listing.totals, totals(2, 0, 6, 0));
    assert_eq!(child(&listing, "y.bin"), ChildKind::Binary { bytes: 3 });
    assert_eq!(child(&listing, "sub"), dir(totals(1, 0, 3, 0)));
}

#[test]
fn fail_marks_root_and_child_unreadable() {
    let mut tree = Tree::new("p".into());
    tree.record(Path::new("ok.txt"), &file(b"ok\n"));
    tree.record_dir(Path::new("locked"));
    tree.fail(Path::new("locked"));
    tree.fail(Path::new("secret.txt"));
    tree.record_dir(Path::new("sub"));
    tree.fail(Path::new("sub/deep/x"));
    tree.fail(Path::new(""));
    let listing = tree.into_listing();
    assert_eq!(listing.totals, totals(1, 1, 3, 4));
    assert_eq!(child(&listing, "locked"), dir(totals(0, 0, 0, 1)));
    assert_eq!(child(&listing, "sub"), dir(totals(0, 0, 0, 1)));
    assert_eq!(child(&listing, "secret.txt"), ChildKind::Unreadable);
}

#[test]
fn dirs_first_then_size_descending_then_name() {
    let mut tree = Tree::new("o".into());
    tree.record(Path::new("c.txt"), &file(&[b'c'; 5]));
    tree.record(Path::new("small/f"), &file(&[b's'; 1]));
    tree.record(Path::new("a.txt"), &file(&[b'a'; 5]));
    tree.record(Path::new("large/f"), &file(&[b'l'; 100]));
    tree.record(Path::new("b.txt"), &file(&[b'b'; 50]));
    let listing = tree.into_listing();
    assert_eq!(
        names(&listing),
        ["large", "small", "b.txt", "a.txt", "c.txt"]
    );
}

fn hidden(name: &str, dir: bool) -> Hidden {
    Hidden {
        name: name.into(),
        dir,
    }
}

#[test]
fn hidden_count_reaches_the_listing() {
    let mut tree = Tree::new("h".into());
    tree.record(Path::new("a.txt"), &file(b"a\n"));
    let empty = Tree::new("n".into()).into_listing();
    assert_eq!((empty.hidden, empty.hidden_names), (0, vec![]));
    tree.hide(3, vec![hidden(".env", false)]);
    let listing = tree.into_listing();
    assert_eq!(listing.hidden, 3);
    assert_eq!(listing.hidden_names, [hidden(".env", false)]);
    assert_eq!(listing.totals, totals(1, 1, 2, 0));
}

#[test]
fn hidden_names_sort_dotless_first_then_by_bytes() {
    let mut tree = Tree::new("h".into());
    tree.hide(
        5,
        vec![
            hidden(".git", true),
            hidden("target", true),
            hidden(".env", false),
            hidden("TASKS.md", false),
            hidden("CLAUDE.local.md", false),
        ],
    );
    assert_eq!(
        tree.into_listing().hidden_names,
        [
            hidden("CLAUDE.local.md", false),
            hidden("TASKS.md", false),
            hidden("target", true),
            hidden(".env", false),
            hidden(".git", true),
        ]
    );
}

#[test]
fn query_without_top_switches_at_twenty_files() {
    let fill = |n: usize| {
        let mut tree = Tree::with_fold("d".to_owned(), Fold::new(None));
        for i in 0..n {
            tree.record(Path::new(&format!("s{i:02}/x.ts")), &file(b"x\n"));
        }
        tree.into_listing().body
    };
    assert!(matches!(fill(20), Body::Files(files) if files.len() == 20));
    assert!(matches!(fill(21), Body::Groups(groups) if groups.len() == 21));
}

#[test]
fn query_keeps_totals_and_ignores_empty_directories() {
    let mut tree = Tree::with_fold("d".to_owned(), Fold::new(NonZeroUsize::new(1)));
    tree.record_dir(Path::new("empty"));
    tree.record(Path::new("a/b.ts"), &file(b"b\nb\n"));
    tree.record(Path::new("c.ts"), &file(b"c\n"));
    tree.fail(Path::new("locked.ts"));
    let listing = tree.into_listing();
    assert_eq!(listing.totals, totals(2, 3, 6, 1));
    let Body::Files(files) = listing.body else {
        unreachable!("expected file lines");
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "a/b.ts");
}

fn purpose(listing: &Listing, name: &str) -> Option<Purpose> {
    let ChildKind::Dir { purpose, .. } = child(listing, name) else {
        unreachable!("expected a directory named {name}");
    };
    purpose
}

#[test]
fn directory_of_crates_counts_each_crate() {
    let mut tree = Tree::new("r".into());
    for i in 1..=7 {
        tree.record(
            Path::new(&format!("crates/c{i}/Cargo.toml")),
            &file(b"[package]\n"),
        );
        tree.record(
            Path::new(&format!("crates/c{i}/src/lib.rs")),
            &file(b"//! c\n"),
        );
    }
    assert_eq!(
        purpose(&tree.into_listing(), "crates"),
        Some(Purpose::Packages(7))
    );
}

#[test]
fn directory_holding_two_manifests_counts_once() {
    let mut tree = Tree::new("r".into());
    tree.record(Path::new("web/app/package.json"), &file(b"{}\n"));
    tree.record(Path::new("web/app/pyproject.toml"), &file(b"[project]\n"));
    assert_eq!(
        purpose(&tree.into_listing(), "web"),
        Some(Purpose::Packages(1))
    );
}

#[test]
fn own_manifest_is_not_counted() {
    let mut tree = Tree::new("r".into());
    tree.record(Path::new("a/Cargo.toml"), &file(b"[package]\n"));
    tree.record(Path::new("a/src/lib.rs"), &file(b"//! a\n"));
    tree.record(Path::new("Cargo.toml"), &file(b"[workspace]\n"));
    assert_eq!(purpose(&tree.into_listing(), "a"), None);
}

#[test]
fn package_outranks_the_count() {
    let mut tree = Tree::new("r".into());
    tree.record(Path::new("vite/package.json"), &file(b"{}\n"));
    tree.record(Path::new("vite/fixtures/a/package.json"), &file(b"{}\n"));
    let package = Package {
        name: Some("vite".to_owned()),
        description: "Build tool".to_owned(),
    };
    tree.describe_children(|name| (name == "vite").then(|| package.clone()));
    assert_eq!(
        purpose(&tree.into_listing(), "vite"),
        Some(Purpose::Package(package))
    );
}
