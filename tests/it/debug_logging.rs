//! Debug logging: `GANDER_LOG` turns on log lines on stderr without changing results.

use std::fs;

use crate::helpers::{binary_fixture, dir_with, gander, gander_log, scratch, text};

const WARNING: &str =
    "gander: invalid GANDER_LOG value \"loud\", expected off, error, warn, info, debug or trace\n";

fn debug_lines(stderr: &[u8]) -> Vec<&str> {
    text(stderr)
        .lines()
        .filter(|l| l.starts_with("gander: debug: "))
        .collect()
}

#[test]
fn unset_empty_and_off_change_nothing() {
    let unset = gander(&[], b"a\n");
    assert_eq!(unset.stdout, b"a\n");
    assert_eq!(text(&unset.stderr), "[stdin] 1 line · 2 B\n");
    for level in ["", "off", "OFF"] {
        let out = gander_log(level, &[], b"a\n");
        assert_eq!(out.stdout, b"a\n", "{level:?}");
        assert_eq!(text(&out.stderr), "[stdin] 1 line · 2 B\n", "{level:?}");
    }
}

#[test]
fn level_is_case_insensitive() {
    let out = gander_log("DEBUG", &["-"], b"a\n");
    assert!(
        !debug_lines(&out.stderr).is_empty(),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn less_severe_lines_are_filtered_out() {
    let out = gander_log("warn", &["-"], b"a\n");
    let stderr = text(&out.stderr);
    assert!(
        !stderr
            .lines()
            .any(|l| l.starts_with("gander: debug: ") || l.starts_with("gander: trace: ")),
        "{stderr:?}"
    );
}

#[test]
fn line_shape() {
    let out = gander_log("debug", &["-"], b"a\n");
    let stderr = text(&out.stderr);
    assert!(!stderr.is_empty());
    for line in stderr.lines() {
        assert!(line.starts_with("gander: debug: "), "{line:?}");
        let rest = line.strip_prefix("gander: debug: ").unwrap();
        let (target, _message) = rest.split_once(": ").unwrap();
        assert!(!target.is_empty(), "{line:?}");
    }
}

#[test]
fn logs_stay_on_stderr_with_output_file() {
    let path = scratch("log-summary.txt");
    let out = gander_log("debug", &["-o", path.to_str().unwrap()], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "[stdin] 1 line · 2 B\n");
    assert!(!debug_lines(&out.stderr).is_empty());
    assert_eq!(
        debug_lines(&out.stderr).len(),
        text(&out.stderr).lines().count()
    );
}

#[test]
fn invalid_value_warns_and_leaves_logging_off() {
    let out = gander_log("loud", &[], b"a\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\n");
    assert_eq!(
        text(&out.stderr),
        format!("{WARNING}[stdin] 1 line · 2 B\n")
    );
}

#[test]
fn invalid_value_keeps_a_failing_exit_status() {
    let out = gander_log("loud", &["missing.txt"], b"");
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    let rest = stderr.strip_prefix(WARNING).unwrap();
    assert!(rest.starts_with("gander: missing.txt: "), "{stderr:?}");
    assert_eq!(rest.lines().count(), 1, "{stderr:?}");
}

#[test]
fn passthrough_stays_byte_for_byte() {
    let input = binary_fixture();
    let out = gander_log("trace", &[], &input);
    assert!(out.status.success());
    assert!(out.stdout == input, "stdout differs from stdin");
    assert_eq!(
        text(&out.stderr).lines().last(),
        Some("[stdin] 4 lines · 270 B")
    );
}

#[test]
fn mode_choice_is_explained() {
    let out = gander_log("debug", &[], b"a\n");
    let lines = debug_lines(&out.stderr);
    assert!(
        lines.iter().any(|l| l.contains("passthrough")
            && l.contains("stdin is not a terminal")
            && l.contains("stdout is not a terminal")),
        "{lines:?}"
    );
}

#[test]
fn ignored_entry_is_explained() {
    let d = dir_with(
        "log-ignore",
        &[
            ("keep.txt", b"k\n"),
            ("skip.txt", b"s\n"),
            (".ignore", b"skip.txt\n"),
        ],
    );
    let arg = d.to_str().unwrap();
    let out = gander_log("debug", &[arg], b"");
    assert!(out.status.success());
    assert!(
        text(&out.stdout).starts_with(&format!("{arg}/ · 1 file · ")),
        "{}",
        text(&out.stdout)
    );
    let lines = debug_lines(&out.stderr);
    assert!(lines.iter().any(|l| l.contains("skip.txt")), "{lines:?}");
}

#[test]
fn max_output_refusal_is_logged() {
    let a = scratch("log-max-a.txt");
    let b = scratch("log-max-b.txt");
    fs::write(&a, b"a\n").unwrap();
    fs::write(&b, b"b\n").unwrap();
    let args = [
        "--max-output",
        "5",
        a.to_str().unwrap(),
        b.to_str().unwrap(),
    ];
    let out = gander_log("debug", &args, b"");
    assert_eq!(out.stdout, gander(&args, b"").stdout);
    let lines = debug_lines(&out.stderr);
    assert!(
        lines.iter().any(|l| l.contains("--max-output")),
        "{lines:?}"
    );
}

#[cfg(unix)]
mod unix {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    use super::debug_lines;
    use crate::helpers::{BIN, command, dir_with, gander_log, lock, text, wait_with_timeout};

    #[test]
    fn non_utf8_value_is_shown_lossily() {
        let out = gander_log(OsStr::from_bytes(b"lo\xffud"), &[], b"a\n");
        assert!(out.status.success());
        assert_eq!(
            text(&out.stderr),
            "gander: invalid GANDER_LOG value \"lo\u{fffd}ud\", expected off, error, warn, \
             info, debug or trace\n[stdin] 1 line · 2 B\n"
        );
    }

    /// Runs `yes | GANDER_LOG=debug gander REDIRECT | head -1` in bash under
    /// `set -o pipefail`. Returns stdout, stderr, and gander's exit status.
    fn yes_to_head(redirect: &str) -> (String, String, String) {
        let script = format!(
            r#"set -o pipefail; yes | GANDER_LOG=debug "$0" {redirect} | head -1; echo "gander=${{PIPESTATUS[1]}}""#
        );
        let mut command = command("bash");
        command.args(["-c", &script, BIN]);
        let out = wait_with_timeout(command);
        let (stdout, status) = text(&out.stdout).rsplit_once("gander=").unwrap();
        (
            stdout.to_owned(),
            text(&out.stderr).to_owned(),
            status.trim_end().to_owned(),
        )
    }

    #[test]
    fn closed_downstream_still_exits_0() {
        let (stdout, stderr, gander) = yes_to_head("");
        assert_eq!(stdout, "y\n");
        assert_eq!(gander, "0");
        let last = stderr.lines().last().unwrap();
        assert!(last.starts_with("[stdin] ≥ "), "{stderr:?}");
        assert!(
            last.ends_with(" · partial: downstream closed early"),
            "{stderr:?}"
        );
    }

    #[test]
    fn closed_stderr_does_not_fail_the_run() {
        let (_, _, gander) = yes_to_head("2>&1");
        assert_eq!(gander, "0");
    }

    #[test]
    fn every_unreadable_entry_is_named() {
        let p = dir_with("log-unreadable", &[("a", b"a\n"), ("b", b"b\n")]);
        let arg = p.to_str().unwrap();
        lock(&p.join("a"));
        lock(&p.join("b"));
        let out = gander_log("debug", &[arg], b"");
        if std::fs::File::open(p.join("a")).is_ok() {
            // FIXME(root): mode 000 does not deny root, so both files are readable; this
            // asserts that outcome until the suite runs unprivileged everywhere.
            assert!(out.status.success());
            return;
        }
        assert_eq!(out.status.code(), Some(1));
        let lines = debug_lines(&out.stderr);
        for name in ["a", "b"] {
            let path = format!("{arg}/{name}");
            assert_eq!(
                lines.iter().filter(|l| l.contains(&path)).count(),
                1,
                "{path}: {lines:?}"
            );
        }
        let error = format!("gander: {arg}: 2 entries could not be read, first: ");
        assert!(
            text(&out.stderr).lines().any(|l| l.starts_with(&error)),
            "{}",
            text(&out.stderr)
        );
    }

    #[test]
    fn control_characters_in_a_logged_path_are_escaped() {
        let d = dir_with("log-escape", &[("f", b"f\n")]);
        symlink(d.join("f"), d.join("e\u{1b}x")).unwrap();
        let out = gander_log("trace", &[d.to_str().unwrap()], b"");
        assert!(out.status.success());
        assert!(!out.stderr.contains(&0x1b), "{}", text(&out.stderr));
        assert!(
            text(&out.stderr)
                .lines()
                .any(|l| l.starts_with("gander: ") && l.contains("e\\u{1b}x")),
            "{}",
            text(&out.stderr)
        );
    }
}
