//! Directory queries: `--glob` selection and `--top` ranking inside a directory summary.

use std::fs;
use std::path::{Path, PathBuf};

use crate::helpers::{arg, dir_with, g, gander, q, scratch, scratch_dir, text};

#[test]
fn invalid_pattern_exits_2_naming_glob() {
    let d = q("query-invalid");
    let out = gander(&["--glob", "a[", arg(&d)], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let err = text(&out.stderr);
    assert!(err.starts_with("gander: "), "{err}");
    assert!(err.contains("--glob"), "{err}");
}

#[test]
fn empty_pattern_exits_2() {
    let d = q("query-empty-pattern");
    let out = gander(&["--glob", "", arg(&d)], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr).contains("--glob"));
}

#[test]
fn zero_top_exits_2() {
    let d = q("query-zero-top");
    let out = gander(&["--top", "0", arg(&d)], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr).contains("--top"));
}

#[test]
fn file_arguments_ignore_the_options() {
    let notes = scratch("query-notes.md");
    fs::write(&notes, b"# n\nbody\n").unwrap();
    let with = gander(&["--glob", "*.ts", "--top", "1", arg(&notes)], b"");
    let without = gander(&[arg(&notes)], b"");
    assert!(with.status.success());
    assert_eq!(with.stdout, without.stdout);
}

#[test]
fn passthrough_ignores_the_options() {
    let out = gander(&["--glob", "*.ts", "--top", "3"], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
}

/// Runs `gander` on `dir` with `args` after it and returns stdout, checking it exits 0.
fn stdout(dir: &Path, args: &[&str]) -> String {
    let mut all = vec![arg(dir)];
    all.extend_from_slice(args);
    let out = gander(&all, b"");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
    text(&out.stdout).to_owned()
}

/// Returns the lines after the header.
fn body(stdout: &str) -> Vec<&str> {
    stdout.lines().skip(1).collect()
}

#[test]
fn include_by_name_at_any_depth() {
    let d = q("query-include");
    assert_eq!(
        stdout(&d, &["--glob", "*.ts"]),
        format!(
            "{}/ · *.ts · 4 files · 5 lines · 10 B\n  \
             lib/b.ts          2 lines · 4 B · b\n  \
             a.test.ts         1 line · 2 B · t\n  \
             a.ts              1 line · 2 B · a\n  \
             lib/_tests_/c.ts  1 line · 2 B · c\n",
            arg(&d)
        )
    );
}

#[test]
fn exclude_a_name_and_a_directory() {
    let d = q("query-exclude");
    assert_eq!(
        stdout(
            &d,
            &[
                "--glob",
                "*.ts",
                "--glob",
                "!*.test.ts",
                "--glob",
                "!_tests_"
            ]
        ),
        format!(
            "{}/ · *.ts !*.test.ts !_tests_ · 2 files · 3 lines · 6 B\n  \
             lib/b.ts  2 lines · 4 B · b\n  \
             a.ts      1 line · 2 B · a\n",
            arg(&d)
        )
    );
}

#[test]
fn including_a_directory_selects_the_files_below_it() {
    let d = q("query-include-dir");
    let out = stdout(&d, &["--glob", "lib/"]);
    assert!(
        out.starts_with(&format!("{}/ · lib/ · 2 files · 3 lines · 6 B\n", arg(&d))),
        "{out}"
    );
    let names: Vec<&str> = body(&out)
        .iter()
        .map(|l| l.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(names, ["lib/b.ts", "lib/_tests_/c.ts"]);
}

#[test]
fn only_exclude_patterns() {
    let d = q("query-only-exclude");
    let out = stdout(&d, &["--glob", "!*.ts"]);
    assert_eq!(
        out,
        format!(
            "{}/ · !*.ts · 1 file · 1 line · 4 B\n  notes.md  1 line · 4 B · # n\n",
            arg(&d)
        )
    );
}

#[test]
fn last_matching_pattern_wins() {
    let d = q("query-last-wins");
    let out = stdout(&d, &["--glob", "!*.test.ts", "--glob", "*.ts"]);
    assert!(out.contains("\n  a.test.ts "), "{out}");
}

#[test]
fn a_pattern_never_brings_back_an_ignored_file() {
    let r = dir_with(
        "query-gitignored",
        &[
            (".gitignore", b"gen.ts\n"),
            ("gen.ts", b"g\n"),
            ("m.ts", b"m\n"),
        ],
    );
    fs::create_dir(r.join(".git")).unwrap();
    let out = stdout(&r, &["--glob", "*.ts"]);
    assert_eq!(
        out,
        format!(
            "{}/ · *.ts · 1 file · 1 line · 2 B\n  m.ts  1 line · 2 B · m\n  \
             … 3 hidden: gen.ts  .git/  .gitignore\n",
            arg(&r)
        )
    );
}

#[test]
fn unselected_files_are_not_hidden() {
    let d = q("query-not-hidden");
    let out = stdout(&d, &["--glob", "*.md"]);
    assert!(!out.contains("\n  … "), "{out}");
}

#[test]
fn nothing_selected() {
    let d = q("query-nothing");
    assert_eq!(
        stdout(&d, &["--glob", "*.rs"]),
        format!("{}/ · *.rs · 0 files · 0 lines · 0 B\n", arg(&d))
    );
}

#[test]
fn if_empty_uses_the_selected_totals() {
    let d = dir_with("query-if-empty", &[("a.ts", b""), ("b.md", b"b\n")]);
    let out = stdout(&d, &["--if-empty", "--glob", "*.ts"]);
    assert!(
        out.starts_with(&format!("{}/ · *.ts · 1 file", arg(&d))),
        "{out}"
    );
    assert_eq!(stdout(&d, &["--if-empty", "--glob", "*.md"]), "");
}

#[test]
fn twenty_files_are_listed() {
    let t = scratch_dir("query-twenty");
    for i in 1..=20 {
        fs::write(t.join(format!("f{i:02}.ts")), b"x\n").unwrap();
    }
    let out = stdout(&t, &["--glob", "*.ts"]);
    assert_eq!(body(&out).len(), 20);
    assert!(body(&out).iter().all(|l| l.contains(".ts ")), "{out}");
}

#[test]
fn binary_file_line() {
    let b = dir_with("query-binary", &[("img/x.png", b"\0\x01")]);
    assert_eq!(
        body(&stdout(&b, &["--glob", "*.png"])),
        ["  img/x.png  2 B · binary"]
    );
}

#[test]
fn largest_groups_are_split() {
    let d = g("query-groups");
    assert_eq!(
        stdout(&d, &["--glob", "*.ts"]),
        format!(
            "{}/ · *.ts · 21 files · 21 lines · 42 B\n  \
             src/features/pay/      8 files · 8 lines · 16 B\n  \
             src/features/ai/*      6 files · 6 lines · 12 B\n  \
             src/lib/               4 files · 4 lines · 8 B\n  \
             src/*                  1 file · 1 line · 2 B\n  \
             src/features/*         1 file · 1 line · 2 B\n  \
             src/features/ai/deep/  1 file · 1 line · 2 B\n",
            arg(&d)
        )
    );
}

#[test]
fn a_split_that_does_not_fit_is_not_made() {
    let mut files: Vec<String> = (1..=25).map(|i| format!("big/d{i:02}/x.ts")).collect();
    files.push("small/s.ts".to_owned());
    let all: Vec<(&str, &[u8])> = files.iter().map(|p| (p.as_str(), &b"x\n"[..])).collect();
    let w = dir_with("query-no-split", &all);
    assert_eq!(
        stdout(&w, &["--glob", "*.ts"]),
        format!(
            "{}/ · *.ts · 26 files · 26 lines · 52 B\n  \
             big/    25 files · 25 lines · 50 B\n  \
             small/  1 file · 1 line · 2 B\n",
            arg(&w)
        )
    );
}

#[test]
fn more_starting_groups_than_the_limit() {
    let files: Vec<String> = (1..=25).map(|i| format!("d{i:02}/x.ts")).collect();
    let all: Vec<(&str, &[u8])> = files.iter().map(|p| (p.as_str(), &b"x\n"[..])).collect();
    let m = dir_with("query-many-groups", &all);
    let out = stdout(&m, &["--glob", "*.ts"]);
    assert_eq!(body(&out).len(), 25);
    assert!(
        body(&out).iter().all(|l| l.contains("/  1 file · ")),
        "{out}"
    );
}

#[test]
fn largest_files_in_the_tree() {
    let d = q("query-top");
    assert_eq!(
        stdout(&d, &["--top", "2"]),
        format!(
            "{}/ · 5 files · 6 lines · 14 B\n  \
             lib/b.ts  2 lines · 4 B · b\n  \
             notes.md  1 line · 4 B · # n\n",
            arg(&d)
        )
    );
}

/// The `k` fixture from the directory-query spec: more lines in fewer bytes.
fn k(name: &str) -> PathBuf {
    let wide = [[b'w'; 500].as_slice(), b"\n"].concat().repeat(2);
    dir_with(
        name,
        &[("long.rs", &b"x\n".repeat(100)), ("wide.rs", &wide)],
    )
}

#[test]
fn lines_outrank_bytes() {
    let d = k("query-lines-outrank-bytes");
    assert_eq!(
        stdout(&d, &["--top", "1"]),
        format!(
            "{}/ · 2 files · 102 lines · 1.2 KiB\n  long.rs  100 lines · 200 B · x\n",
            arg(&d)
        )
    );
}

#[test]
fn binary_files_rank_after_text_files_by_size() {
    let mut img = vec![b'a'; 10_240];
    img[0] = 0;
    let n = dir_with(
        "query-binary-rank",
        &[
            ("a.txt", b"a\n"),
            ("img.png", &img),
            ("small.png", &[0; 3_000]),
        ],
    );
    assert_eq!(
        stdout(&n, &["--top", "3"]),
        format!(
            "{}/ · 3 files · 1 line · 13 KiB\n  \
             a.txt      1 line · 2 B · a\n  \
             img.png    10 KiB · binary\n  \
             small.png  2.9 KiB · binary\n",
            arg(&n)
        )
    );
}

#[test]
fn more_lines_listed_first() {
    let d = k("query-more-lines-first");
    let out = stdout(&d, &["--glob", "*.rs"]);
    let names: Vec<&str> = body(&out)
        .iter()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    assert_eq!(
        out.lines().next(),
        Some(format!("{}/ · *.rs · 2 files · 102 lines · 1.2 KiB", arg(&d)).as_str())
    );
    assert_eq!(names, ["long.rs", "wide.rs"]);
}

#[test]
fn top_with_a_selection() {
    let d = q("query-top-glob");
    assert_eq!(
        stdout(
            &d,
            &["--top", "5", "--glob", "*.ts", "--glob", "!*.test.ts"]
        ),
        format!(
            "{}/ · *.ts !*.test.ts · 3 files · 4 lines · 8 B\n  \
             lib/b.ts          2 lines · 4 B · b\n  \
             a.ts              1 line · 2 B · a\n  \
             lib/_tests_/c.ts  1 line · 2 B · c\n",
            arg(&d)
        )
    );
}

#[test]
fn top_prints_files_even_for_many_matches() {
    let d = g("query-top-many");
    let out = stdout(&d, &["--top", "3", "--glob", "*.ts"]);
    let lines = body(&out);
    assert_eq!(lines.len(), 3, "{out}");
    assert!(
        lines
            .iter()
            .all(|l| l.split_whitespace().next().unwrap().ends_with(".ts")),
        "{out}"
    );
}

#[test]
fn query_replaces_the_child_lines() {
    let d = dir_with(
        "query-replaces",
        &[
            ("sub/a.rs", b"//! alpha\n"),
            ("sub/b.rs", b"b\nb\n"),
            ("x.txt", b"\n\n  hello\n"),
            ("y.bin", b"\0\x01"),
        ],
    );
    let out = stdout(&d, &["--top", "1"]);
    assert!(out.starts_with(&format!("{}/ · 4 files · 6 lines · 26 B\n", arg(&d))));
    assert!(!out.contains("  sub/   2 files · 3 lines · 14 B"), "{out}");
}

#[test]
fn lines_cut_by_the_budget() {
    let big = scratch_dir("query-budget");
    for i in 0..1000 {
        fs::write(big.join(format!("f{i:04}.ts")), b"x\n").unwrap();
    }
    let out = stdout(&big, &["--max-output", "2000", "--top", "1000"]);
    let lines = body(&out);
    let last = lines.last().unwrap();
    let more: usize = last
        .strip_prefix("  … +")
        .and_then(|l| l.strip_suffix(" more (--max-output)"))
        .unwrap()
        .replace(',', "")
        .parse()
        .unwrap();
    assert_eq!(more + lines.len() - 1, 1000, "{out}");
}

#[test]
fn long_path_cut_to_width() {
    let path = format!("{}/x.ts", "d".repeat(194));
    let d = dir_with("query-width", &[(&path, b"x\n")]);
    let out = stdout(&d, &["--width", "40", "--glob", "*.ts"]);
    let line = body(&out)[0];
    assert_eq!(line.chars().count(), 40, "{line}");
    assert!(line.ends_with('…'));
}

#[test]
fn patterns_in_the_header() {
    let d = q("query-header");
    let out = stdout(&d, &["--glob", "*.ts", "--glob", "!*.test.ts"]);
    assert!(
        out.starts_with(&format!("{}/ · *.ts !*.test.ts · ", arg(&d))),
        "{out}"
    );
}

#[cfg(unix)]
mod unix {
    use std::fs;

    use super::{arg, body};
    use crate::helpers::{dir_with, gander, lock, text};

    #[test]
    fn files_that_are_not_selected_are_not_read() {
        let p = dir_with(
            "query-not-read",
            &[("ok.ts", b"ok\n"), ("secret.txt", b"s\n")],
        );
        lock(&p.join("secret.txt"));
        let out = gander(&[arg(&p), "--glob", "*.ts"], b"");
        assert!(out.status.success());
        assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
        assert!(!text(&out.stdout).contains("unreadable"));
    }

    #[test]
    fn unreadable_selected_file() {
        let p = dir_with(
            "query-unreadable",
            &[("ok.ts", b"ok\n"), ("locked.ts", b"l\n")],
        );
        let locked = p.join("locked.ts");
        lock(&locked);
        let out = gander(&[arg(&p), "--glob", "*.ts"], b"");
        let stdout = text(&out.stdout);
        if fs::read(&locked).is_ok() {
            // FIXME(root): mode 000 does not deny root, so every file is readable; this
            // asserts that outcome until the suite runs unprivileged everywhere.
            assert!(out.status.success());
            return;
        }
        assert_eq!(out.status.code(), Some(1));
        assert!(
            stdout.starts_with(&format!(
                "{}/ · *.ts · 1 file · 1 line · 3 B · 1 unreadable\n",
                arg(&p)
            )),
            "{stdout}"
        );
        assert_eq!(body(stdout), ["  ok.ts  1 line · 3 B · ok"]);
        let stderr = text(&out.stderr);
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(
            stderr.starts_with(&format!(
                "gander: {}: 1 entry could not be read, first: ",
                arg(&p)
            )),
            "{stderr}"
        );
    }
}

/// A directory whose argument and child both have a package description.
fn described(name: &str) -> PathBuf {
    dir_with(
        name,
        &[
            ("pyproject.toml", b"[project]\ndescription = \"Root\"\n"),
            (
                "count/Cargo.toml",
                b"[package]\ndescription = \"Line counting\"\n",
            ),
            ("count/lib.rs", b"x\n"),
        ],
    )
}

#[test]
fn query_rows_carry_no_description() {
    let d = described("query-described");
    for args in [
        &["--top", "5"][..],
        &["--glob", "*.rs"],
        &["--glob", "count"],
    ] {
        let out = stdout(&d, args);
        assert!(!out.contains("Line counting"), "{args:?}: {out}");
        assert!(!out.contains("about:"), "{args:?}: {out}");
    }
}

/// A Python tree where `models.py` has two importers, `util.py` one, and `app.py` none.
fn imports(name: &str) -> PathBuf {
    dir_with(
        name,
        &[
            ("models.py", b"class Model:\n    pass\n"),
            ("util.py", b"import models\n"),
            ("views.py", b"from models import Model\nimport util\n"),
            ("app.py", b"x = 1\n"),
        ],
    )
}

#[test]
fn fan_in_ranks_the_most_imported_files_first() {
    let d = imports("query-fan-in");
    assert_eq!(
        stdout(&d, &["--by", "fan-in"]),
        format!(
            "{}/ · 4 files · 6 lines · 79 B\n  \
             models.py  ← 2 · 2 lines · 22 B · class Model:\n  \
             util.py    ← 1 · 1 line · 14 B · import models\n",
            arg(&d)
        )
    );
    assert_eq!(
        stdout(&d, &["--by", "fan-in", "--top", "1"])
            .lines()
            .count(),
        2
    );
}

#[test]
fn ordering_by_lines_alone_keeps_the_usual_listing() {
    let d = imports("query-by-lines");
    assert_eq!(stdout(&d, &["--by", "lines"]), stdout(&d, &[]));
}
