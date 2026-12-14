//! `gander init`: targets, block content, create, append, replace, refusal, and safe writes.

use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use crate::helpers::{BIN, command, scratch_dir, text, wait_with_timeout};

const MALFORMED: &str = "malformed gander block, expected one <!-- gander:start --> followed by \
                         one <!-- gander:end -->\n";

/// Returns `gander` with `args` in `cwd`, with `HOME` set to `home` and stdin closed.
fn gander_at(cwd: &Path, home: &Path, args: &[&str]) -> Command {
    let mut command = command(BIN);
    command
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .stdin(Stdio::null());
    command
}

/// Runs `gander` with `args` in `cwd`, with a `HOME` that does not exist.
fn init_in(cwd: &Path, args: &[&str]) -> Output {
    gander_at(cwd, Path::new("/nonexistent/gander-home"), args)
        .output()
        .unwrap()
}

fn block() -> Vec<u8> {
    let out = init_in(Path::new(env!("CARGO_TARGET_TMPDIR")), &["init", "--print"]);
    assert!(out.status.success());
    out.stdout
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Sets the modification time of `path` an hour back, so any write shows up as a change.
fn age(path: &Path) -> SystemTime {
    let old = SystemTime::now() - Duration::from_secs(3600);
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    fs::metadata(path).unwrap().modified().unwrap()
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn default_target_is_claude_md() {
    let dir = scratch_dir("init-default");
    let out = init_in(&dir, &["init"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "CLAUDE.md: created\n");
    assert_eq!(fs::read(dir.join("CLAUDE.md")).unwrap(), block());
    assert_eq!(entries(&dir), ["CLAUDE.md"]);
}

#[test]
fn agents_target_is_agents_md() {
    let dir = scratch_dir("init-agents");
    let out = init_in(&dir, &["init", "--agents"]);
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "AGENTS.md: created\n");
    assert_eq!(fs::read(dir.join("AGENTS.md")).unwrap(), block());
    assert_eq!(entries(&dir), ["AGENTS.md"]);
}

#[test]
fn global_target_is_under_home() {
    let cwd = scratch_dir("init-global-cwd");
    let home = scratch_dir("init-global-home");
    fs::create_dir(home.join(".claude")).unwrap();
    let out = gander_at(&cwd, &home, &["init", "-g"]).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let target = home.join(".claude").join("CLAUDE.md");
    assert_eq!(
        text(&out.stdout),
        format!("{}: created\n", target.display())
    );
    assert_eq!(fs::read(&target).unwrap(), block());
    assert!(entries(&cwd).is_empty());

    let long = gander_at(&cwd, &home, &["init", "--global"])
        .output()
        .unwrap();
    assert_eq!(
        text(&long.stdout),
        format!("{}: unchanged\n", target.display())
    );
}

#[test]
fn conflicting_targets_exit_2() {
    let dir = scratch_dir("init-conflict");
    for args in [
        ["init", "--agents", "-g"],
        ["init", "--print", "--agents"],
        ["init", "--print", "-g"],
    ] {
        let out = init_in(&dir, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            text(&out.stderr).contains("cannot be used with"),
            "{args:?}"
        );
        assert!(entries(&dir).is_empty(), "{args:?}");
    }
}

#[test]
fn extra_argument_exits_2() {
    let dir = scratch_dir("init-extra");
    let out = init_in(&dir, &["init", "notes.md"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(entries(&dir).is_empty());
}

#[test]
fn file_named_init_is_still_summarized() {
    let dir = scratch_dir("init-file-named-init");
    fs::write(dir.join("init"), b"a\n").unwrap();
    fs::write(dir.join("other.txt"), b"b\n").unwrap();

    let out = init_in(&dir, &["./init"]);
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "./init · 1 line · 2 B\nfirst: a\n");

    let out = init_in(&dir, &["other.txt", "init"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "other.txt · 1 line · 2 B\nfirst: b\ninit · 1 line · 2 B\nfirst: a\n"
    );
    assert_eq!(entries(&dir), ["init", "other.txt"]);
}

#[test]
fn open_stdin_does_not_block() {
    let dir = scratch_dir("init-open-stdin");
    let mut command = gander_at(&dir, Path::new("/nonexistent/gander-home"), &["init"]);
    command.stdin(Stdio::piped());
    let out = wait_with_timeout(command);
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "CLAUDE.md: created\n");
}

#[test]
fn print_holds_the_required_wording() {
    let block = block();
    let block = text(&block);
    assert!(block.starts_with("<!-- gander:start -->\n"));
    assert!(block.ends_with("<!-- gander:end -->\n"));
    for word in [
        "ls", "find", "tree", "wc", "du", "file", "grep", "sed -n", "head", "tail",
    ] {
        assert!(block.contains(&format!("`{word}")), "{word}");
    }
    for word in [
        "--max-output 0",
        "--width",
        "hidden",
        "--glob",
        "--top",
        "--by fan-in",
        "gander -s",
        "most lines",
    ] {
        assert!(block.contains(word), "{word}");
    }
}

#[test]
fn every_target_gets_the_printed_block() {
    let cwd = scratch_dir("init-same-block-cwd");
    let home = scratch_dir("init-same-block-home");
    fs::create_dir(home.join(".claude")).unwrap();
    for args in [&["init"][..], &["init", "--agents"], &["init", "-g"]] {
        let out = gander_at(&cwd, &home, args).output().unwrap();
        assert!(out.status.success(), "{args:?}");
    }
    for file in [
        cwd.join("CLAUDE.md"),
        cwd.join("AGENTS.md"),
        home.join(".claude/CLAUDE.md"),
    ] {
        assert_eq!(fs::read(&file).unwrap(), block(), "{}", file.display());
    }
}

#[test]
fn print_touches_no_file() {
    let dir = scratch_dir("init-print-no-file");
    let target = dir.join("CLAUDE.md");
    fs::write(&target, b"mine\n").unwrap();
    let before = age(&target);
    let out = init_in(&dir, &["init", "--print"]);
    assert!(out.status.success());
    assert_eq!(out.stdout, block());
    assert_eq!(fs::read(&target).unwrap(), b"mine\n");
    assert_eq!(modified(&target), before);
    assert_eq!(entries(&dir), ["CLAUDE.md"]);
}

#[cfg(unix)]
#[test]
fn print_to_closed_stdout_exits_0() {
    let mut command = command("bash");
    command.args(["-c", r#"set -o pipefail; "$0" init --print | head -1"#, BIN]);
    let out = wait_with_timeout(command);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "<!-- gander:start -->\n");
    assert!(out.stderr.is_empty());
}

/// Writes `old` to `CLAUDE.md` in a fresh directory, runs `gander init`, and returns the
/// run and the new content.
fn init_over(name: &str, old: &[u8]) -> (Output, Vec<u8>) {
    let dir = scratch_dir(name);
    fs::write(dir.join("CLAUDE.md"), old).unwrap();
    let out = init_in(&dir, &["init"]);
    let new = fs::read(dir.join("CLAUDE.md")).unwrap();
    (out, new)
}

#[test]
fn append_keeps_crlf_content() {
    let old = b"# Rules\r\nbe nice\r\n";
    let (out, new) = init_over("init-append-crlf", old);
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "CLAUDE.md: added\n");
    assert_eq!(new, [&old[..], b"\n", &block()].concat());
}

#[test]
fn append_after_unterminated_line() {
    let (out, new) = init_over("init-append-unterminated", b"x");
    assert!(out.status.success());
    assert_eq!(new, [&b"x\n\n"[..], &block()].concat());
}

#[test]
fn append_to_empty_file() {
    let (out, new) = init_over("init-append-empty", b"");
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "CLAUDE.md: added\n");
    assert_eq!(new, block());
}

#[test]
fn replace_keeps_surrounding_bytes() {
    let old = b"A\n<!-- gander:start -->\nold\n<!-- gander:end -->\nB\xff\n";
    let (out, new) = init_over("init-replace", old);
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "CLAUDE.md: updated\n");
    assert_eq!(new, [&b"A\n"[..], &block(), b"B\xff\n"].concat());
}

#[test]
fn running_twice_leaves_one_block() {
    let dir = scratch_dir("init-twice");
    let target = dir.join("CLAUDE.md");
    fs::write(&target, b"keep me\n").unwrap();
    assert!(init_in(&dir, &["init"]).status.success());
    let before = age(&target);
    let out = init_in(&dir, &["init"]);
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), "CLAUDE.md: unchanged\n");
    let new = fs::read(&target).unwrap();
    assert_eq!(new, [&b"keep me\n\n"[..], &block()].concat());
    assert_eq!(text(&new).matches("<!-- gander:start -->").count(), 1);
    assert_eq!(modified(&target), before);
    assert_eq!(entries(&dir), ["CLAUDE.md"]);
}

#[test]
fn missing_parent_directory_exits_1() {
    let cwd = scratch_dir("init-no-parent-cwd");
    let home = scratch_dir("init-no-parent-home");
    let out = gander_at(&cwd, &home, &["init", "-g"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let target = home.join(".claude").join("CLAUDE.md");
    assert!(
        text(&out.stderr).starts_with(&format!("gander: {}: ", target.display())),
        "{}",
        text(&out.stderr)
    );
    assert!(entries(&home).is_empty());
}

#[test]
fn malformed_markers_are_refused() {
    for (name, old) in [
        ("init-malformed-start", &b"<!-- gander:start -->\nold\n"[..]),
        (
            "init-malformed-two",
            b"<!-- gander:start -->\na\n<!-- gander:end -->\n<!-- gander:start -->\nb\n<!-- gander:end -->\n",
        ),
        (
            "init-malformed-reversed",
            b"<!-- gander:end -->\n<!-- gander:start -->\n",
        ),
    ] {
        let (out, new) = init_over(name, old);
        assert_eq!(out.status.code(), Some(1), "{name}");
        assert!(out.stdout.is_empty(), "{name}");
        assert_eq!(
            text(&out.stderr),
            format!("gander: CLAUDE.md: {MALFORMED}"),
            "{name}"
        );
        assert_eq!(new, old, "{name}");
    }
}

#[cfg(unix)]
#[test]
fn symlink_is_kept() {
    let dir = scratch_dir("init-symlink");
    fs::create_dir(dir.join("dotfiles")).unwrap();
    fs::write(dir.join("dotfiles/CLAUDE.md"), b"linked\n").unwrap();
    std::os::unix::fs::symlink("dotfiles/CLAUDE.md", dir.join("CLAUDE.md")).unwrap();
    let out = init_in(&dir, &["init"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "CLAUDE.md: added\n");
    assert!(
        fs::symlink_metadata(dir.join("CLAUDE.md"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(
        fs::read(dir.join("dotfiles/CLAUDE.md")).unwrap(),
        [&b"linked\n\n"[..], &block()].concat()
    );
    assert_eq!(entries(&dir.join("dotfiles")), ["CLAUDE.md"]);
}

#[cfg(unix)]
#[test]
fn permissions_are_kept() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch_dir("init-mode");
    let target = dir.join("CLAUDE.md");
    fs::write(&target, b"secret\n").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    let out = init_in(&dir, &["init"]);
    assert!(out.status.success());
    let mode = fs::metadata(&target).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn unreadable_target_exits_1() {
    let dir = scratch_dir("init-target-is-dir");
    fs::create_dir(dir.join("CLAUDE.md")).unwrap();
    let out = init_in(&dir, &["init"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr).starts_with("gander: CLAUDE.md: "));
    assert_eq!(entries(&dir), ["CLAUDE.md"]);
}

#[test]
fn each_action_is_confirmed() {
    let dir = scratch_dir("init-actions");
    let target = dir.join("CLAUDE.md");
    let run = || text(&init_in(&dir, &["init"]).stdout).to_owned();
    assert_eq!(run(), "CLAUDE.md: created\n");
    assert_eq!(run(), "CLAUDE.md: unchanged\n");
    let edited = text(&fs::read(&target).unwrap()).replace("gander", "gander EDITED");
    let edited = edited
        .replace("<!-- gander EDITED:start -->", "<!-- gander:start -->")
        .replace("<!-- gander EDITED:end -->", "<!-- gander:end -->");
    fs::write(&target, edited).unwrap();
    assert_eq!(run(), "CLAUDE.md: updated\n");
    assert_eq!(fs::read(&target).unwrap(), block());

    let (out, _) = init_over("init-actions-added", b"x\n");
    assert_eq!(text(&out.stdout), "CLAUDE.md: added\n");
}
