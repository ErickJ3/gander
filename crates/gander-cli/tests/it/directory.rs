//! Directory summaries: a directory argument summarized as tree totals plus direct children.

use std::fs;
use std::path::{Path, PathBuf};

use crate::helpers::{
    BIN, VALIDATORS_PY, arg, command, dir_with, gander, mixed, scratch, scratch_dir, text,
};

/// Creates a fresh directory `name` holding `n` one-line files.
fn big(name: &str, n: usize) -> PathBuf {
    let root = scratch_dir(name);
    for i in 0..n {
        fs::write(root.join(format!("file-{i:04}.txt")), b"line\n").unwrap();
    }
    root
}

#[test]
fn mixed_directory() {
    let d = mixed("dir-mixed");
    let out = gander(&[arg(&d)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!(
            "{}/ · 4 files · 6 lines · 26 B\n  \
             sub/   2 files · 3 lines · 14 B\n  \
             x.txt  3 lines · 10 B · hello\n  \
             y.bin  2 B · binary\n",
            arg(&d)
        )
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn empty_directory() {
    let e = scratch_dir("dir-empty");
    let with_slash = format!("{}/", arg(&e));
    let out = gander(&[&with_slash], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!("{with_slash} · 0 files · 0 lines · 0 B\n")
    );
}

#[test]
fn singular_counts_and_empty_children() {
    let s = dir_with("dir-singular", &[("one.txt", b"x"), ("z.txt", b"")]);
    let out = gander(&[arg(&s)], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            "{}/ · 2 files · 1 line · 1 B\n  one.txt  1 line · 1 B · x\n  z.txt    0 lines · 0 B\n",
            arg(&s)
        )
    );
}

#[test]
fn blank_only_file_has_no_hint() {
    let b = dir_with("dir-blank", &[("blank", b"\n  \n")]);
    let out = gander(&[arg(&b)], b"");
    assert!(text(&out.stdout).ends_with("\n  blank  2 lines · 4 B\n"));
}

#[test]
fn larger_first_within_each_group() {
    let o = dir_with(
        "dir-order",
        &[
            ("small/f", &[b's'; 1]),
            ("large/f", &[b'l'; 100]),
            ("a.txt", &[b'a'; 5]),
            ("b.txt", &[b'b'; 50]),
            ("c.txt", &[b'c'; 5]),
        ],
    );
    let out = gander(&[arg(&o)], b"");
    let names: Vec<&str> = text(&out.stdout)
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(names, ["large/", "small/", "b.txt", "a.txt", "c.txt"]);
}

/// A git repository whose `.gitignore` skips `target` and `*.log`, with a hidden directory.
fn gitignored(name: &str) -> PathBuf {
    let r = dir_with(
        name,
        &[
            (".gitignore", b"target\n*.log\n"),
            ("src/a.rs", b"a\n"),
            ("src/z.log", b"log\n"),
            ("target/x", b"x\n"),
            (".hidden/h", b"h\n"),
        ],
    );
    fs::create_dir(r.join(".git")).unwrap();
    r
}

#[test]
fn gitignored_and_hidden_entries_are_skipped() {
    let r = gitignored("dir-gitignore");
    let out = gander(&[arg(&r)], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            "{}/ · 1 file · 1 line · 2 B\n  src/  1 file · 1 line · 2 B\n  … 5 hidden: target/  .git/  .gitignore  .hidden/  +1\n",
            arg(&r)
        )
    );
}

#[test]
fn names_that_do_not_fit_the_width_are_counted() {
    let r = gitignored("dir-gitignore-width");
    let out = gander(&["--width", "30", arg(&r)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout).lines().last(),
        Some("  … 5 hidden: target/  +4")
    );
}

#[test]
fn only_nested_entries_say_below() {
    let n = dir_with(
        "dir-nested-hidden",
        &[("a.txt", b"a\n"), ("sub/.env", b"e\n")],
    );
    let out = gander(&[arg(&n)], b"");
    assert!(out.status.success());
    assert_eq!(text(&out.stdout).lines().last(), Some("  … 1 hidden below"));
}

#[test]
fn globally_ignored_file_prints_the_footer() {
    let g = dir_with(
        "dir-global-excludes",
        &[("a.txt", b"a\n"), ("TASKS.md", b"t\n")],
    );
    fs::create_dir(g.join(".git")).unwrap();
    let excludes = scratch("dir-global-excludes.ignore");
    fs::write(&excludes, b"TASKS.md\n").unwrap();
    let config = scratch("dir-global-excludes.gitconfig");
    fs::write(
        &config,
        format!("[core]\n\texcludesFile = {}\n", arg(&excludes)),
    )
    .unwrap();
    let out = command(BIN)
        .env("GIT_CONFIG_GLOBAL", &config)
        .arg(arg(&g))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!(
            "{}/ · 1 file · 1 line · 2 B\n  a.txt  1 line · 2 B · a\n  … 2 hidden: TASKS.md  .git/\n",
            arg(&g)
        )
    );
}

#[test]
fn nothing_skipped_prints_no_footer() {
    let d = mixed("dir-no-footer");
    let out = gander(&[arg(&d)], b"");
    assert!(out.status.success());
    assert!(
        !text(&out.stdout).contains("hidden"),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn one_hidden_entry() {
    let h = dir_with("dir-one-hidden", &[("a.txt", b"a\n"), (".env", b"e\n")]);
    let out = gander(&[arg(&h)], b"");
    assert!(out.status.success());
    assert!(
        text(&out.stdout).ends_with("\n  … 1 hidden: .env\n"),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn ignored_directory_named_explicitly() {
    let r = dir_with(
        "dir-ignored-root",
        &[(".gitignore", b"target\n"), ("target/x", b"x\n")],
    );
    fs::create_dir(r.join(".git")).unwrap();
    let target = r.join("target");
    let out = gander(&[arg(&target)], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            "{}/ · 1 file · 1 line · 2 B\n  x  1 line · 2 B · x\n",
            arg(&target)
        )
    );
}

#[test]
fn long_hint_is_cut() {
    let d = dir_with("dir-width", &[("f.txt", &[b'h'; 300])]);
    let out = gander(&["--width", "40", arg(&d)], b"");
    let line = text(&out.stdout).lines().nth(1).unwrap().to_owned();
    assert_eq!(line.chars().count(), 40, "{line:?}");
    assert!(
        line.starts_with("  f.txt  1 line · 300 B · hhh"),
        "{line:?}"
    );
    assert!(line.ends_with('…'), "{line:?}");
}

#[test]
fn control_characters_are_escaped() {
    let d = dir_with("dir-escape", &[("f", b"a\x1b[31mb\n")]);
    let out = gander(&[arg(&d)], b"");
    assert!(
        text(&out.stdout).ends_with("  f  1 line · 8 B · a\\u{1b}[31mb\n"),
        "{}",
        text(&out.stdout)
    );
}

/// Returns the number of child lines and the `N` of the `… +N more` line, asserting the
/// summary starts with the header of `dir` and ends with that line.
fn cut_counts(stdout: &str, dir: &Path) -> (usize, usize) {
    assert!(
        stdout.starts_with(&format!("{}/ · 1,000 files · ", arg(dir))),
        "{stdout:?}"
    );
    let lines: Vec<&str> = stdout.lines().collect();
    let more = lines.iter().position(|l| l.starts_with("  … +")).unwrap();
    let n = lines[more]
        .strip_prefix("  … +")
        .and_then(|l| l.strip_suffix(" more (--max-output)"))
        .unwrap()
        .replace(',', "")
        .parse()
        .unwrap();
    (more - 1, n)
}

#[test]
fn children_cut_by_the_budget() {
    let d = big("dir-budget", 1000);
    let out = gander(&["--max-output", "2000", arg(&d)], b"");
    assert!(out.status.success());
    let stdout = text(&out.stdout);
    assert!(stdout.ends_with(" more (--max-output)\n"), "{stdout:?}");
    let (children, more) = cut_counts(stdout, &d);
    assert!(children > 0 && children < 1000);
    assert_eq!(children + more, 1000);
}

#[test]
fn later_inputs_are_skipped_after_a_cut() {
    let d = big("dir-budget-later", 1000);
    let a = scratch("dir-budget-later.txt");
    fs::write(&a, b"a\n").unwrap();
    let out = gander(&["--max-output", "2000", arg(&d), arg(&a)], b"");
    assert!(out.status.success());
    let stdout = text(&out.stdout);
    let (children, more) = cut_counts(stdout, &d);
    assert_eq!(children + more, 1000);
    assert!(
        stdout.ends_with(" more (--max-output)\n… skipped 1 input (--max-output)\n"),
        "{stdout:?}"
    );
}

#[test]
fn footer_follows_the_more_line() {
    let d = big("dir-budget-footer", 1000);
    fs::write(d.join(".env"), b"e\n").unwrap();
    let out = gander(&["--max-output", "2000", arg(&d)], b"");
    assert!(out.status.success());
    let stdout = text(&out.stdout);
    let (children, more) = cut_counts(stdout, &d);
    assert_eq!(children + more, 1000);
    assert!(
        stdout.ends_with(" more (--max-output)\n  … 1 hidden: .env\n"),
        "{stdout:?}"
    );
}

#[test]
fn footer_that_overflows_the_budget_is_still_written() {
    let h = dir_with(
        "dir-footer-overflow",
        &[("a.txt", b"a\n"), (".env", b"e\n")],
    );
    let b = scratch("dir-footer-overflow.txt");
    fs::write(&b, b"b\n").unwrap();
    let header = format!("{}/ · 1 file · 1 line · 2 B\n", arg(&h));
    let child = "  a.txt  1 line · 2 B · a\n";
    let max = (header.len() + child.len()).to_string();
    let out = gander(&["--max-output", &max, arg(&h), arg(&b)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!("{header}{child}  … 1 hidden: .env\n… skipped 1 input (--max-output)\n")
    );
}

#[test]
fn n_is_ignored() {
    let d = mixed("dir-n");
    let with_n = gander(&["-n", "5", arg(&d)], b"");
    let without = gander(&[arg(&d)], b"");
    assert!(with_n.status.success());
    assert_eq!(with_n.stdout, without.stdout);
}

#[test]
fn if_empty_on_directories() {
    let e = dir_with("dir-if-empty-e", &[("empty", b"")]);
    let d = dir_with("dir-if-empty-d", &[("full", b"x\n")]);
    let out = gander(&["--if-empty", arg(&e), arg(&d)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!(
            "{}/ · 1 file · 0 lines · 0 B\n  empty  0 lines · 0 B\n",
            arg(&e)
        )
    );
}

#[test]
fn summary_written_to_a_file() {
    let d = mixed("dir-output");
    let path = scratch("dir-output.txt");
    let out = gander(&["-o", arg(&path), arg(&d)], b"");
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(fs::read(&path).unwrap(), gander(&[arg(&d)], b"").stdout);
}

#[test]
fn files_and_directories_in_argument_order() {
    let d = dir_with("dir-order-args", &[("f", b"x\n")]);
    let a = scratch("dir-order-args.txt");
    fs::write(&a, b"a\n").unwrap();
    let out = gander(&[arg(&a), arg(&d)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!(
            "{} · 1 line · 2 B\nfirst: a\n{}/ · 1 file · 1 line · 2 B\n  f  1 line · 2 B · x\n",
            arg(&a),
            arg(&d)
        )
    );
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::process::Command;

    use super::{arg, big};
    use crate::helpers::{
        BIN, command, denied, dir_with, gander, lock, scratch, scratch_dir, text, wait_with_timeout,
    };

    #[test]
    fn symlinks_and_fifos_inside_the_tree_are_not_followed() {
        let other = dir_with("dir-link-target", &[("o1", b"o\n"), ("o2", b"o\n")]);
        let l = dir_with("dir-links", &[("a.txt", b"a\n")]);
        symlink(&other, l.join("link")).unwrap();
        symlink(l.join("a.txt"), l.join("file-link")).unwrap();
        let fifo = Command::new("mkfifo").arg(l.join("pipe")).status().unwrap();
        assert!(fifo.success());
        let mut command = command(BIN);
        command.arg(arg(&l));
        let out = wait_with_timeout(command);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(
            text(&out.stdout),
            format!(
                "{}/ · 1 file · 1 line · 2 B\n  a.txt  1 line · 2 B · a\n",
                arg(&l)
            )
        );
    }

    #[test]
    fn hidden_symlink_to_a_directory_is_named_without_a_slash() {
        let other = dir_with("dir-hidden-link-target", &[("o", b"o\n")]);
        let l = dir_with("dir-hidden-link", &[("a.txt", b"a\n")]);
        symlink(&other, l.join(".link")).unwrap();
        let out = gander(&[arg(&l)], b"");
        assert!(out.status.success());
        assert_eq!(
            text(&out.stdout).lines().last(),
            Some("  … 1 hidden: .link")
        );
    }

    #[test]
    fn symlink_to_a_directory_named_explicitly() {
        let target = dir_with("dir-rlink-target", &[("r.txt", b"r\n")]);
        let parent = scratch_dir("dir-rlink");
        let rlink = parent.join("rlink");
        symlink(&target, &rlink).unwrap();
        let out = gander(&[arg(&rlink)], b"");
        assert_eq!(
            text(&out.stdout),
            format!(
                "{}/ · 1 file · 1 line · 2 B\n  r.txt  1 line · 2 B · r\n",
                arg(&rlink)
            )
        );
    }

    #[test]
    fn unreadable_subdirectory_and_file() {
        let p = dir_with(
            "dir-unreadable",
            &[("ok.txt", b"ok\n"), ("secret.txt", b"s\n")],
        );
        let locked = p.join("locked");
        fs::create_dir(&locked).unwrap();
        lock(&locked);
        lock(&p.join("secret.txt"));
        let out = gander(&[arg(&p)], b"");
        let stdout = text(&out.stdout);
        if !denied(&locked) {
            // FIXME(root): mode 000 does not deny root, so everything is readable; this
            // asserts that outcome until the suite runs unprivileged everywhere.
            assert!(out.status.success());
            assert!(stdout.starts_with(&format!("{}/ · 2 files · ", arg(&p))));
            return;
        }
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(
            stdout,
            format!(
                "{}/ · 1 file · 1 line · 3 B · 2 unreadable\n  \
                 locked/     0 files · 0 lines · 0 B · 1 unreadable\n  \
                 ok.txt      1 line · 3 B · ok\n  \
                 secret.txt  unreadable\n",
                arg(&p)
            )
        );
        let stderr = text(&out.stderr);
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(
            stderr.starts_with(&format!(
                "gander: {}: 2 entries could not be read, first: {}/",
                arg(&p),
                arg(&p)
            )),
            "{stderr:?}"
        );
        assert!(
            stderr.ends_with(": Permission denied (os error 13)\n"),
            "{stderr:?}"
        );
    }

    #[test]
    fn directory_without_read_permission() {
        let parent = scratch_dir("dir-locked-arg");
        let locked = parent.join("locked");
        fs::create_dir(&locked).unwrap();
        lock(&locked);
        let a = scratch("dir-locked-arg.txt");
        fs::write(&a, b"a\n").unwrap();
        let out = gander(&[arg(&locked), arg(&a)], b"");
        let a_summary = format!("{} · 1 line · 2 B\nfirst: a\n", arg(&a));
        if !denied(&locked) {
            // FIXME(root): mode 000 does not deny root; see unreadable_subdirectory_and_file.
            assert!(out.status.success());
            assert!(text(&out.stdout).ends_with(&a_summary));
            return;
        }
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(
            text(&out.stderr),
            format!(
                "gander: {}: Permission denied (os error 13)\n",
                arg(&locked)
            )
        );
        assert_eq!(text(&out.stdout), a_summary);
    }

    #[test]
    fn closed_stdout() {
        let d = big("dir-closed", 1000);
        let mut command = command("bash");
        command.args([
            "-c",
            r#"set -o pipefail; "$0" "$1" | head -1; echo "gander=${PIPESTATUS[0]}""#,
            BIN,
            arg(&d),
        ]);
        let out = wait_with_timeout(command);
        assert_eq!(
            text(&out.stdout),
            format!(
                "{}/ · 1,000 files · 1,000 lines · 4.9 KiB\ngander=0\n",
                arg(&d)
            )
        );
    }
}

#[test]
fn file_hint_is_its_meaningful_line() {
    let d = dir_with(
        "dir-meaningful",
        &[
            ("validators.py", VALIDATORS_PY),
            (
                "lib.rs",
                b"// Copyright 2024 Acme\n// Licensed under MIT\n\n//! Walks the tree.\nuse std::fs;\n",
            ),
            ("notes.txt", b"\n  import this\n"),
        ],
    );
    let out = gander(&[arg(&d)], b"");
    let row = |name: &str| {
        text(&out.stdout)
            .lines()
            .find(|l| l.trim_start().starts_with(name))
            .unwrap()
            .to_owned()
    };
    assert!(row("validators.py").ends_with(r#" · EMPTY_VALUES = (None, "", [], (), {})"#));
    assert!(row("lib.rs").ends_with(" · //! Walks the tree."));
    assert!(row("notes.txt").ends_with(" · import this"));
}

/// Runs `gander` with `args` in `cwd`, checking it exits 0 with empty stderr, and returns
/// stdout.
fn listed_in(cwd: Option<&Path>, args: &[&str]) -> String {
    let mut command = command(BIN);
    command.args(args);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let out = command.output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
    text(&out.stdout).to_owned()
}

/// Returns the row of `listing` for the directory `name`.
fn dir_row<'a>(listing: &'a str, name: &str) -> &'a str {
    let prefix = format!("  {name}/ ");
    listing
        .lines()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| unreachable!("no row for {name}/ in {listing}"))
}

#[test]
fn crate_row_ends_with_its_description() {
    let r = dir_with(
        "dir-purpose-crate",
        &[(
            "crates/count/Cargo.toml",
            b"[package]\nname = \"count\"\ndescription = \"Line counting\"\n",
        )],
    );
    let out = listed_in(None, &[arg(&r.join("crates"))]);
    assert!(
        dir_row(&out, "count").ends_with(" B · Line counting"),
        "{out}"
    );
}

#[test]
fn package_named_otherwise_shows_its_name() {
    let r = dir_with(
        "dir-purpose-name",
        &[(
            "examples/pyproject.toml",
            b"[project]\nname = \"pydantic-ai-examples\"\ndescription = \"Examples\"\n",
        )],
    );
    let out = listed_in(None, &[arg(&r)]);
    assert!(
        dir_row(&out, "examples").ends_with(" B · pydantic-ai-examples: Examples"),
        "{out}"
    );
}

#[test]
fn directory_of_crates_counts_them() {
    let files: Vec<String> = (1..=7).map(|i| format!("crates/c{i}/Cargo.toml")).collect();
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|p| (p.as_str(), &b"[package]\nname = \"c\"\n"[..]))
        .collect();
    let r = dir_with("dir-purpose-count", &files);
    let out = listed_in(None, &[arg(&r)]);
    assert!(
        dir_row(&out, "crates").ends_with(" B · 7 packages"),
        "{out}"
    );
}

#[test]
fn ignored_manifests_do_not_count() {
    let r = dir_with(
        "dir-purpose-ignored",
        &[
            (".gitignore", b"node_modules\n"),
            ("web/app/package.json", b"{}\n"),
            ("web/node_modules/x/package.json", b"{}\n"),
        ],
    );
    fs::create_dir(r.join(".git")).unwrap();
    let out = listed_in(None, &[arg(&r)]);
    assert!(dir_row(&out, "web").ends_with(" B · 1 package"), "{out}");
}

#[test]
fn invalid_manifest_adds_nothing() {
    let r = dir_with("dir-purpose-invalid", &[("a/Cargo.toml", b"[package")]);
    let out = listed_in(None, &[arg(&r)]);
    assert!(dir_row(&out, "a").ends_with(" · 8 B"), "{out}");
}

#[test]
fn argument_description_is_the_about_line() {
    let r = dir_with(
        "dir-purpose-about/pydantic-ai",
        &[(
            "pyproject.toml",
            b"[project]\nname = \"pydantic-ai\"\ndescription = \"AI Agent Framework\"\n",
        )],
    );
    let out = listed_in(Some(&r), &["."]);
    assert_eq!(
        out.lines().nth(1),
        Some("  about: AI Agent Framework"),
        "{out}"
    );
}

#[test]
fn virtual_workspace_root_has_no_about_line() {
    let r = dir_with(
        "dir-purpose-virtual",
        &[
            ("Cargo.toml", b"[workspace]\nmembers = [\"a\"]\n"),
            ("a/Cargo.toml", b"[package]\nname = \"a\"\n"),
        ],
    );
    let out = listed_in(None, &[arg(&r)]);
    assert!(!out.contains("about:"), "{out}");
}

#[test]
fn inherited_description_listed_from_a_subdirectory() {
    let r = dir_with(
        "dir-purpose-inherit",
        &[
            (
                "Cargo.toml",
                b"[workspace]\n[workspace.package]\ndescription = \"Shared\"\n",
            ),
            (
                "crates/a/Cargo.toml",
                b"[package]\nname = \"a\"\ndescription.workspace = true\n",
            ),
        ],
    );
    let out = listed_in(Some(&r.join("crates")), &["."]);
    assert!(dir_row(&out, "a").ends_with(" B · Shared"), "{out}");
}

#[test]
fn crate_using_another_gets_a_uses_line() {
    let r = dir_with(
        "dir-uses",
        &[
            ("Cargo.toml", b"[workspace]\nmembers = [\"crates/*\"]\n"),
            (
                "crates/hir/Cargo.toml",
                b"[package]\nname = \"hir\"\n[dependencies]\nsyntax = { path = \"../syntax\" }\n",
            ),
            (
                "crates/syntax/Cargo.toml",
                b"[package]\nname = \"syntax\"\n",
            ),
        ],
    );
    let out = listed_in(Some(&r.join("crates")), &["."]);
    let lines: Vec<&str> = out.lines().collect();
    let row = lines
        .iter()
        .position(|line| line.starts_with("  hir/ "))
        .unwrap();
    assert_eq!(lines[row + 1].trim(), "→ syntax", "{out}");
}
