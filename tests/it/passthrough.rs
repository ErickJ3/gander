//! Passthrough mode: piped stdin to a non-terminal stdout.

use std::fs;

use crate::helpers::{binary_fixture, gander, scratch, text};

#[test]
fn copies_binary_input_byte_for_byte() {
    let input = binary_fixture();
    let out = gander(&[], &input);
    assert!(out.status.success());
    assert!(out.stdout == input, "stdout differs from stdin");
    assert_eq!(text(&out.stderr), "[stdin] 4 lines · 270 B\n");
}

#[test]
fn copies_multi_mib_input_and_counts_all_of_it() {
    let input = b"0123456789abcde\n".repeat(5 * 65_536);
    let out = gander(&[], &input);
    assert!(out.status.success());
    assert!(out.stdout == input, "stdout differs from stdin");
    assert_eq!(text(&out.stderr), "[stdin] 327,680 lines · 5.0 MiB\n");
}

#[test]
fn default_label_is_stdin() {
    let out = gander(&[], b"a\nb\n");
    assert_eq!(out.stdout, b"a\nb\n");
    assert_eq!(text(&out.stderr), "[stdin] 2 lines · 4 B\n");
}

#[test]
fn custom_label() {
    let out = gander(&["-L", "input"], b"a\n");
    assert_eq!(out.stdout, b"a\n");
    assert_eq!(text(&out.stderr), "[input] 1 line · 2 B\n");
}

#[test]
fn unterminated_last_line_counts() {
    let out = gander(&[], b"a\r\nb");
    assert_eq!(text(&out.stderr), "[stdin] 2 lines · 4 B\n");
}

#[test]
fn empty_input_has_no_size() {
    let out = gander(&["-L", "grep"], b"");
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(text(&out.stderr), "[grep] 0 lines\n");
}

#[test]
fn label_control_characters_are_escaped() {
    let out = gander(&["-L", "\u{1b}[31mx"], b"a\n");
    assert_eq!(text(&out.stderr), "[\\u{1b}[31mx] 1 line · 2 B\n");
}

#[test]
fn summary_goes_to_output_file() {
    let path = scratch("passthrough-summary.txt");
    let out = gander(&["-o", path.to_str().unwrap()], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert!(out.stderr.is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[stdin] 1 line · 2 B\n");
}

#[test]
fn uncreatable_output_file_copies_nothing() {
    let out = gander(&["-o", "/nonexistent/gander/sum.txt"], b"a\n");
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr).starts_with("gander: /nonexistent/gander/sum.txt: "));
}

#[test]
fn if_empty_suppresses_summary_of_data() {
    let out = gander(&["--if-empty"], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert!(out.stderr.is_empty());
}

#[test]
fn if_empty_keeps_summary_of_empty_input() {
    let out = gander(&["--if-empty"], b"");
    assert_eq!(text(&out.stderr), "[stdin] 0 lines\n");
}

#[test]
fn max_output_replaces_summary_with_notice() {
    let out = gander(&["--max-output", "5"], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert_eq!(text(&out.stderr), "… skipped 1 input (--max-output)\n");
}

#[test]
fn width_and_samples_do_not_change_output() {
    let out = gander(&["-n", "3", "--width", "1"], b"abc\ndef\n");
    assert_eq!(out.stdout, b"abc\ndef\n");
    assert_eq!(text(&out.stderr), "[stdin] 2 lines · 8 B\n");
}

#[test]
fn dash_summarizes_instead_of_passing_through() {
    let out = gander(&["-"], b"a\n");
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "stdin · 1 line · 2 B\nfirst: a\n");
    assert!(out.stderr.is_empty());
}

#[test]
fn unimplemented_flags_exit_2_and_copy_nothing() {
    for (flag, message) in [
        ("--json", "gander: --json is not implemented yet\n"),
        ("-l", "gander: --live is not implemented yet\n"),
    ] {
        let out = gander(&[flag], b"a\n");
        assert_eq!(out.status.code(), Some(2), "{flag}");
        assert!(out.stdout.is_empty(), "{flag}");
        assert_eq!(text(&out.stderr), message);
    }
}

#[cfg(unix)]
mod unix {
    use std::fs::{self, File, OpenOptions};
    use std::process::{Command, Output, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::helpers::{BIN, binary_fixture, gander, scratch, text};

    fn wait_with_timeout(mut command: Command) -> Output {
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                child.kill().unwrap();
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        child.wait_with_output().unwrap()
    }

    #[test]
    fn unreadable_stdin_exits_1() {
        let out = Command::new(BIN)
            .stdin(File::open("/").unwrap())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(text(&out.stderr).starts_with("gander: stdin: "));
    }

    #[test]
    fn stdout_write_failure_exits_1() {
        let full = OpenOptions::new().write(true).open("/dev/full").unwrap();
        let out = Command::new(BIN)
            .stdin(File::open(file_with(b"a\n")).unwrap())
            .stdout(full)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).starts_with("gander: failed to write stdout: "));
    }

    #[test]
    fn summary_write_failure_exits_1() {
        let out = gander(&["-o", "/dev/full"], b"a\n");
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stdout, b"a\n");
        assert!(text(&out.stderr).starts_with("gander: failed to write summary: "));
    }

    /// Runs `yes | gander ARGS | head -1` in bash under `set -o pipefail`. `ARGS` is shell
    /// text and may name `arg` as `$1`. Returns stdout, stderr, and gander's exit status.
    ///
    /// `yes` itself dies of SIGPIPE, so gander's status comes from `PIPESTATUS[1]`, not the
    /// pipeline's.
    fn yes_to_head(args: &str, arg: &str) -> (String, String, String) {
        let script = format!(
            r#"set -o pipefail; yes | "$0" {args} | head -1; echo "gander=${{PIPESTATUS[1]}}""#
        );
        let mut command = Command::new("bash");
        command.args(["-c", &script, BIN, arg]);
        let out = wait_with_timeout(command);
        let (stdout, status) = text(&out.stdout).rsplit_once("gander=").unwrap();
        (
            stdout.to_owned(),
            text(&out.stderr).to_owned(),
            status.trim_end().to_owned(),
        )
    }

    /// Asserts `summary` is one partial line for `label` with a grouped count. The count is
    /// not checked exactly: how many chunks reach the pipe before `head` exits varies.
    fn assert_partial(summary: &str, label: &str) {
        let prefix = format!("[{label}] ≥ ");
        assert!(summary.starts_with(&prefix), "{summary:?}");
        let rest = summary.strip_prefix(&prefix).unwrap();
        let (n, rest) = rest.split_once(' ').unwrap();
        assert!(
            matches!(
                rest,
                "lines · partial: downstream closed early\n"
                    | "line · partial: downstream closed early\n"
            ),
            "{summary:?}"
        );
        let groups: Vec<&str> = n.split(',').collect();
        assert!(
            groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
                && (1..=3).contains(&groups[0].len())
                && groups[1..].iter().all(|g| g.len() == 3),
            "{summary:?}"
        );
    }

    #[test]
    fn closed_downstream_writes_partial_summary_and_exits_0() {
        let (stdout, stderr, gander) = yes_to_head("", "");
        assert_eq!(stdout, "y\n");
        assert_eq!(gander, "0");
        assert_partial(&stderr, "stdin");
    }

    #[test]
    fn partial_summary_uses_custom_label() {
        let (_, stderr, gander) = yes_to_head("-L gen", "");
        assert_eq!(gander, "0");
        assert_partial(&stderr, "gen");
    }

    #[test]
    fn partial_summary_goes_to_output_file() {
        let path = scratch("partial-summary.txt");
        let (_, stderr, gander) = yes_to_head(r#"-o "$1""#, path.to_str().unwrap());
        assert_eq!(gander, "0");
        assert!(stderr.is_empty(), "{stderr:?}");
        assert_partial(&fs::read_to_string(&path).unwrap(), "stdin");
    }

    #[test]
    fn if_empty_suppresses_partial_summary() {
        let (stdout, stderr, gander) = yes_to_head("--if-empty", "");
        assert_eq!(stdout, "y\n");
        assert_eq!(gander, "0");
        assert!(stderr.is_empty(), "{stderr:?}");
    }

    #[test]
    fn max_output_replaces_partial_summary_with_notice() {
        let (_, stderr, gander) = yes_to_head("--max-output 5", "");
        assert_eq!(gander, "0");
        assert_eq!(stderr, "… skipped 1 input (--max-output)\n");
    }

    #[test]
    fn closed_summary_pipe_is_not_an_error() {
        let (stdout, stderr, gander) = yes_to_head("2>&1", "");
        assert_eq!(stdout, "y\n");
        assert_eq!(gander, "0");
        assert!(stderr.is_empty(), "{stderr:?}");
    }

    #[test]
    fn round_trip_through_cmp() {
        let fixture = file_with(&binary_fixture());
        let mut command = Command::new("bash");
        command.args([
            "-c",
            r#"cat "$1" | "$0" | cmp - "$1""#,
            BIN,
            fixture.to_str().unwrap(),
        ]);
        let out = wait_with_timeout(command);
        assert!(out.status.success(), "{}", text(&out.stdout));
        assert_eq!(text(&out.stderr), "[stdin] 4 lines · 270 B\n");
    }

    fn file_with(bytes: &[u8]) -> std::path::PathBuf {
        let path = scratch(&format!("fixture-{}", bytes.len()));
        fs::write(&path, bytes).unwrap();
        path
    }
}
