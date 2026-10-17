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
fn live_runs_in_passthrough_mode() {
    let out = gander(&["-l"], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert_eq!(text(&out.stderr), "[stdin] 1 line · 2 B\n");
}

#[test]
fn json_object_goes_to_stderr() {
    let out = gander(&["--json"], b"a\nb\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\nb\n");
    assert_eq!(
        text(&out.stderr),
        concat!(
            r#"{"schema":1,"source":"stdin","kind":"file","partial":false,"lines":2,"bytes":4,"#,
            r#""format":null,"first":["a"],"last":["b"]}"#,
            "\n"
        )
    );
}

#[test]
fn json_passthrough_does_not_detect() {
    let out = gander(&["--json"], b"a,b\n1,2\n");
    assert_eq!(out.stdout, b"a,b\n1,2\n");
    let o: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(o["format"], serde_json::Value::Null);
    assert!(o.get("columns").is_none());
}

#[test]
fn json_empty_input() {
    let out = gander(&["--json", "-L", "e"], b"");
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(
        text(&out.stderr),
        concat!(
            r#"{"schema":1,"source":"e","kind":"file","partial":false,"lines":0,"bytes":0,"#,
            r#""format":null,"first":[],"last":[]}"#,
            "\n"
        )
    );
}

#[test]
fn json_object_goes_to_output_file() {
    let path = scratch("passthrough-sum.json");
    let out = gander(&["--json", "-o", path.to_str().unwrap()], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert!(out.stderr.is_empty());
    let sum = fs::read_to_string(&path).unwrap();
    assert!(sum.starts_with(r#"{"schema":1,"source":"stdin","#), "{sum}");
    assert!(sum.ends_with("}\n"), "{sum}");
}

#[test]
fn json_samples_follow_n() {
    let out = gander(&["--json", "-n", "2"], b"a\nb\nc\nd\n");
    assert_eq!(out.stdout, b"a\nb\nc\nd\n");
    assert!(
        text(&out.stderr).ends_with(concat!(r#""first":["a","b"],"last":["c","d"]}"#, "\n")),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn json_max_output_writes_skipped_line() {
    let out = gander(&["--json", "--max-output", "5"], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert_eq!(text(&out.stderr), "{\"schema\":1,\"skipped\":1}\n");
}

#[test]
fn text_output_ignores_samples_and_width() {
    let out = gander(&["-n", "5", "--width", "3"], b"a\nb\n");
    assert_eq!(out.stdout, b"a\nb\n");
    assert_eq!(text(&out.stderr), "[stdin] 2 lines · 4 B\n");
}

#[cfg(unix)]
mod unix {
    use crate::helpers::{BIN, binary_fixture, command, scratch, text, wait_with_timeout};
    use std::fs::{self, File};

    #[test]
    fn unreadable_stdin_exits_1() {
        let out = command(BIN)
            .stdin(File::open("/").unwrap())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(text(&out.stderr).starts_with("gander: stdin: "));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn stdout_write_failure_exits_1() {
        let full = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let out = command(BIN)
            .stdin(File::open(file_with(b"a\n")).unwrap())
            .stdout(full)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).starts_with("gander: failed to write stdout: "));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn summary_write_failure_exits_1() {
        let out = crate::helpers::gander(&["-o", "/dev/full"], b"a\n");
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
        let mut command = command("bash");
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
    fn closed_downstream_writes_partial_json_and_exits_0() {
        let (stdout, stderr, gander) = yes_to_head("--json", "");
        assert_eq!(stdout, "y\n");
        assert_eq!(gander, "0");
        let (line, rest) = stderr.split_once('\n').unwrap();
        assert!(rest.is_empty(), "{stderr:?}");
        let object: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(object["partial"], true);
        assert_eq!(object["first"], serde_json::json!(["y"]));
        assert_eq!(object["last"], serde_json::json!(["y"]));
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
        let mut command = command("bash");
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
