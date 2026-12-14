//! Totals only: `-s` prints the header line of each summary and nothing below it.

use std::fs;
use std::path::PathBuf;

use crate::helpers::{arg, dir_with, g, gander, mixed, q, scratch, text};

/// Runs `gander -s` with `args` and returns stdout, checking it exits 0 with empty stderr.
fn totals(args: &[&str]) -> String {
    let mut all = vec!["-s"];
    all.extend_from_slice(args);
    let out = gander(&all, b"");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
    text(&out.stdout).to_owned()
}

/// Returns a fresh file `name` holding `content`.
fn file(name: &str, content: &[u8]) -> PathBuf {
    let path = scratch(name);
    fs::write(&path, content).unwrap();
    path
}

const S_CSV: &[u8] = b"date,customer,amount\n2026-01-02,Acme,12.50\n2026-01-03,Beta,3.10\n";

#[test]
fn directory() {
    let d = mixed("totals-directory");
    assert_eq!(
        totals(&[arg(&d)]),
        format!("{}/ · 4 files · 6 lines · 26 B\n", arg(&d))
    );
}

#[test]
fn several_directories_in_one_call() {
    let d = mixed("totals-several-d");
    let q = q("totals-several-q");
    assert_eq!(
        totals(&[arg(&d), arg(&q)]),
        format!(
            "{}/ · 4 files · 6 lines · 26 B\n{}/ · 5 files · 6 lines · 14 B\n",
            arg(&d),
            arg(&q)
        )
    );
}

#[test]
fn count_of_matching_files() {
    let q = q("totals-glob");
    assert_eq!(
        totals(&[arg(&q), "--glob", "*.ts"]),
        format!("{}/ · *.ts · 4 files · 5 lines · 10 B\n", arg(&q))
    );
}

#[test]
fn text_file() {
    let a = file("totals-a.txt", b"a\nb\n");
    assert_eq!(totals(&[arg(&a)]), format!("{} · 2 lines · 4 B\n", arg(&a)));
}

#[test]
fn table_file_keeps_its_format_label_only() {
    let s = file("totals-s.csv", S_CSV);
    assert_eq!(
        totals(&[arg(&s)]),
        format!(
            "{} · 3 lines · 64 B · CSV (comma-delimited, with header)\n",
            arg(&s)
        )
    );
}

#[test]
fn binary_file() {
    let y = file("totals-y.bin", b"\0\x01");
    assert_eq!(totals(&[arg(&y)]), format!("{} · 2 B · binary\n", arg(&y)));
}

#[test]
fn stdin_named_with_a_dash() {
    let out = gander(&["-s", "-"], b"a\nb\n");
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "stdin · 2 lines · 4 B\n");
}

#[test]
fn files_and_directories_in_argument_order() {
    let a = file("totals-order-a.txt", b"a\nb\n");
    let d = mixed("totals-order-d");
    assert_eq!(
        totals(&[arg(&a), arg(&d)]),
        format!(
            "{} · 2 lines · 4 B\n{}/ · 4 files · 6 lines · 26 B\n",
            arg(&a),
            arg(&d)
        )
    );
}

#[test]
fn one_hidden_entry() {
    let h = dir_with("totals-hidden", &[("a.txt", b"a\n"), (".env", b"e\n")]);
    assert_eq!(
        totals(&[arg(&h)]),
        format!("{}/ · 1 file · 1 line · 2 B\n  … 1 hidden: .env\n", arg(&h))
    );
}

#[test]
fn totals_leave_out_the_child_lines() {
    let d = mixed("totals-no-children");
    assert_eq!(
        totals(&[arg(&d)]),
        format!("{}/ · 4 files · 6 lines · 26 B\n", arg(&d))
    );
}

#[test]
fn totals_leave_out_the_file_lines() {
    let q = q("totals-no-file-lines");
    assert_eq!(
        totals(&[arg(&q), "--glob", "*.ts"]),
        format!("{}/ · *.ts · 4 files · 5 lines · 10 B\n", arg(&q))
    );
}

#[test]
fn totals_leave_out_the_group_lines() {
    let g = g("totals-no-groups");
    assert_eq!(
        totals(&[arg(&g), "--glob", "*.ts"]),
        format!("{}/ · *.ts · 21 files · 21 lines · 42 B\n", arg(&g))
    );
}

/// Checks that `-s` with `other` is refused before reading any input.
fn refused(name: &str, other: &str, args: &[&str]) {
    let d = mixed(name);
    let mut all = vec!["-s"];
    all.extend_from_slice(args);
    all.push(arg(&d));
    let out = gander(&all, b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("--totals") && stderr.contains(other),
        "{stderr}"
    );
}

#[test]
fn top_refused() {
    refused("totals-top-refused", "--top", &["--top", "1"]);
}

#[test]
fn json_refused() {
    refused("totals-json-refused", "--json", &["--json"]);
}

#[test]
fn unreadable_file_argument_among_others() {
    let a = file("totals-unreadable-arg.txt", b"a\nb\n");
    let missing = "/nonexistent/x";
    let out = gander(&["-s", missing, arg(&a)], b"");
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).starts_with(&format!("gander: {missing}: ")));
    assert_eq!(text(&out.stdout), format!("{} · 2 lines · 4 B\n", arg(&a)));
}

#[test]
fn later_header_over_the_budget() {
    let d = mixed("totals-budget-d");
    let q = q("totals-budget-q");
    let header = format!("{}/ · 4 files · 6 lines · 26 B\n", arg(&d));
    let m = header.len().to_string();
    assert_eq!(
        totals(&["--max-output", &m, arg(&d), arg(&q)]),
        format!("{header}… skipped 1 input (--max-output)\n")
    );
}

#[test]
fn if_empty() {
    let e = dir_with("totals-if-empty-e", &[("empty", b"")]);
    let d = mixed("totals-if-empty-d");
    assert_eq!(
        totals(&["--if-empty", arg(&e), arg(&d)]),
        format!("{}/ · 1 file · 0 lines · 0 B\n", arg(&e))
    );
}

#[test]
fn totals_written_to_a_file() {
    let d = mixed("totals-output");
    let path = scratch("totals-output.txt");
    assert_eq!(totals(&["-o", arg(&path), arg(&d)]), "");
    assert_eq!(
        text(&fs::read(&path).unwrap()),
        format!("{}/ · 4 files · 6 lines · 26 B\n", arg(&d))
    );
}

#[test]
fn passthrough() {
    let out = gander(&["-s"], b"a\nb\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\nb\n");
    assert_eq!(text(&out.stderr), "[stdin] 2 lines · 4 B\n");
}

#[test]
fn live_passthrough() {
    let out = gander(&["-s", "-l"], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert!(
        text(&out.stderr).ends_with("[stdin] 1 line · 2 B\n"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn samples_option_ignored() {
    let s = file("totals-samples.csv", S_CSV);
    assert_eq!(totals(&["-n", "5", arg(&s)]), totals(&[arg(&s)]));
}

#[cfg(unix)]
mod unix {
    use std::fs;

    use crate::helpers::{
        BIN, arg, command, denied, dir_with, gander, lock, scratch_dir, text, wait_with_timeout,
    };

    #[test]
    fn unreadable_entries_inside_a_directory() {
        let p = dir_with(
            "totals-unreadable",
            &[("ok.txt", b"ok\n"), ("secret.txt", b"s\n")],
        );
        let locked = p.join("locked");
        fs::create_dir(&locked).unwrap();
        lock(&locked);
        lock(&p.join("secret.txt"));
        let out = gander(&["-s", arg(&p)], b"");
        if !denied(&locked) {
            // FIXME(root): mode 000 does not deny root; see directory.rs
            // unreadable_subdirectory_and_file.
            assert!(out.status.success());
            return;
        }
        assert_eq!(out.status.code(), Some(1));
        let stdout = text(&out.stdout);
        assert_eq!(stdout.lines().count(), 1, "{stdout}");
        assert!(stdout.ends_with("· 2 unreadable\n"), "{stdout}");
        let stderr = text(&out.stderr);
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        assert!(
            stderr.starts_with(&format!(
                "gander: {}: 2 entries could not be read, first: ",
                arg(&p)
            )),
            "{stderr}"
        );
    }

    #[test]
    fn closed_stdout() {
        let big = scratch_dir("totals-closed");
        for i in 0..1000 {
            fs::write(big.join(format!("file-{i:04}.txt")), b"line\n").unwrap();
        }
        let mut command = command("bash");
        command.args([
            "-c",
            r#"set -o pipefail; "$0" -s "$1" "$1" | head -1; echo "gander=${PIPESTATUS[0]}""#,
            BIN,
            arg(&big),
        ]);
        let out = wait_with_timeout(command);
        assert_eq!(
            text(&out.stdout),
            format!(
                "{}/ · 1,000 files · 1,000 lines · 4.9 KiB\ngander=0\n",
                arg(&big)
            )
        );
    }
}

#[test]
fn directory_with_a_package_prints_no_about_line() {
    let p = dir_with(
        "totals-about",
        &[(
            "pyproject.toml",
            b"[project]\nname = \"p\"\ndescription = \"AI\"\n",
        )],
    );
    assert_eq!(
        totals(&[arg(&p)]),
        format!("{}/ · 1 file · 3 lines · 40 B\n", arg(&p))
    );
}

#[test]
fn fan_in_refused() {
    refused("totals-by-refused", "--by", &["--by", "fan-in"]);
}
