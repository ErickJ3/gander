//! Live mode: `-l` status lines on stderr while piped stdin arrives, off a terminal.

use crate::helpers::{BIN, binary_fixture, command, gander, scratch, text};
use std::fs;
use std::io::Write;
use std::process::{Output, Stdio};
use std::thread;
use std::time::Duration;

#[test]
fn short_input_prints_only_the_summary() {
    let out = gander(&["-l"], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert_eq!(text(&out.stderr), "[stdin] 1 line · 2 B\n");
}

#[test]
fn conflicting_arguments_are_refused() {
    for (args, other) in [
        (&["-l", "a.txt"][..], "[FILES]"),
        (&["-l", "-"], "[FILES]"),
        (&["-l", "--json"], "--json"),
        (&["-l", "--if-empty"], "--if-empty"),
    ] {
        let out = gander(args, b"a\n");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let err = text(&out.stderr);
        assert!(
            err.contains("--live") && err.contains(other),
            "{args:?}: {err}"
        );
    }
}

#[test]
fn copies_binary_input_byte_for_byte() {
    let input = binary_fixture();
    let out = gander(&["-l"], &input);
    assert!(out.status.success());
    assert!(out.stdout == input, "stdout differs from stdin");
}

#[test]
fn summary_goes_to_the_output_file() {
    let path = scratch("live-sum.txt");
    let out = gander(&["-l", "-o", path.to_str().unwrap()], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert!(out.stderr.is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[stdin] 1 line · 2 B\n");
}

/// Runs `gander -l ARGS` and feeds it `a\n`, then `b\n` after 6 seconds, so exactly one
/// plain status line is due in between.
fn fed_slowly(args: &[&str]) -> Output {
    let mut child = command(BIN)
        .arg("-l")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"a\n").unwrap();
    thread::sleep(Duration::from_secs(6));
    stdin.write_all(b"b\n").unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}

#[test]
fn status_line_every_5_seconds_off_a_terminal() {
    let out = fed_slowly(&[]);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\nb\n");
    assert_eq!(
        text(&out.stderr),
        "[stdin] 1 line · 0 lines/s · last: a\n[stdin] 2 lines · 4 B\n"
    );
}

#[test]
fn status_lines_are_not_budgeted() {
    let out = fed_slowly(&["--max-output", "5"]);
    assert!(out.status.success());
    assert_eq!(
        text(&out.stderr),
        "[stdin] 1 line · 0 lines/s · last: a\n… skipped 1 input (--max-output)\n"
    );
}

#[cfg(unix)]
mod unix {
    use crate::helpers::{BIN, command, text, wait_with_timeout};
    use std::fs::File;

    #[test]
    fn closed_downstream_writes_partial_summary_and_exits_0() {
        let mut command = command("bash");
        command.args([
            "-c",
            r#"set -o pipefail; yes | "$0" -l | head -1; echo "gander=${PIPESTATUS[1]}""#,
            BIN,
        ]);
        let out = wait_with_timeout(command);
        assert_eq!(text(&out.stdout), "y\ngander=0\n");
        let err = text(&out.stderr);
        assert!(
            err.starts_with("[stdin] ≥ ") && err.ends_with(" · partial: downstream closed early\n"),
            "{err:?}"
        );
    }

    #[test]
    fn unreadable_stdin_exits_1() {
        let out = command(BIN)
            .arg("-l")
            .stdin(File::open("/").unwrap())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(text(&out.stderr).starts_with("gander: stdin: "));
    }
}
