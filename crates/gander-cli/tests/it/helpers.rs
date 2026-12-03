//! Running the binary and making fixtures.

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

pub(crate) const BIN: &str = env!("CARGO_BIN_EXE_gander");

/// Returns a command for `program` with `GANDER_LOG` removed, so a developer's environment
/// cannot add log lines to stderr, including in a `gander` that a `bash` script starts.
pub(crate) fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env_remove("GANDER_LOG");
    command
}

/// Runs `gander` with `args`, feeding `stdin` and capturing stdout and stderr, which
/// are pipes and so never terminals.
pub(crate) fn gander(args: &[&str], stdin: &[u8]) -> Output {
    feed(command(BIN).args(args), stdin)
}

/// Runs `gander` as [`gander`] does, with `GANDER_LOG` set to `level`.
pub(crate) fn gander_log(level: impl AsRef<OsStr>, args: &[&str], stdin: &[u8]) -> Output {
    feed(command(BIN).env("GANDER_LOG", level).args(args), stdin)
}

fn feed(command: &mut Command, stdin: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    thread::scope(|s| {
        // gander may exit before reading everything (usage errors), so a failed
        // write here is expected and the exit status is what the test checks.
        s.spawn(move || _ = pipe.write_all(stdin));
        child.wait_with_output().unwrap()
    })
}

/// Runs `command` with stdout and stderr captured, killing it after 10 seconds so a hang
/// fails the test instead of blocking the suite.
pub(crate) fn wait_with_timeout(mut command: Command) -> Output {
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

/// Returns a fresh path named `name` under the cargo test scratch directory.
pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("it");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    _ = fs::remove_file(&path);
    path
}

/// Returns a fresh, empty directory named `name` under the cargo test scratch directory.
pub(crate) fn scratch_dir(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("it")
        .join(name);
    if path.exists() {
        make_removable(&path);
        fs::remove_dir_all(&path).unwrap();
    }
    fs::create_dir_all(&path).unwrap();
    path
}

/// Creates a fresh directory `name` holding each `(path, content)`, with parent directories.
pub(crate) fn dir_with(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let root = scratch_dir(name);
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    root
}

/// Removes every permission from `path`.
#[cfg(unix)]
pub(crate) fn lock(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
}

/// Returns whether mode 000 actually denies access to directory `path`, which it does not
/// for root.
#[cfg(unix)]
pub(crate) fn denied(path: &Path) -> bool {
    fs::read_dir(path).is_err()
}

/// Restores owner access below `path`, so fixtures made unreadable by an earlier run can be
/// removed.
#[cfg(unix)]
fn make_removable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_symlink() {
        return;
    }
    let mode = if meta.is_dir() { 0o755 } else { 0o644 };
    _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    if meta.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            make_removable(&entry.unwrap().path());
        }
    }
}

#[cfg(not(unix))]
fn make_removable(_: &Path) {}

/// A Python module that opens with imports, one of them spread over three lines.
pub(crate) const VALIDATORS_PY: &[u8] = b"import ipaddress\nimport re\n\nfrom django.core.exceptions import (\n    ValidationError,\n)\n\nEMPTY_VALUES = (None, \"\", [], (), {})\n";

/// Returns every byte value plus CRLF endings and an unterminated last line.
pub(crate) fn binary_fixture() -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..=255).collect();
    bytes.extend_from_slice(b"\r\nline\r\n\0\xfflast");
    bytes
}

pub(crate) fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

pub(crate) fn arg(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// The `q` fixture from the directory-query spec.
pub(crate) fn q(name: &str) -> PathBuf {
    dir_with(
        name,
        &[
            ("a.ts", b"a\n"),
            ("a.test.ts", b"t\n"),
            ("lib/b.ts", b"b\nb\n"),
            ("lib/_tests_/c.ts", b"c\n"),
            ("notes.md", b"# n\n"),
        ],
    )
}

/// The `g` fixture from the directory-query spec.
pub(crate) fn g(name: &str) -> PathBuf {
    let mut files = vec![
        "src/main.ts".to_owned(),
        "src/features/f.ts".to_owned(),
        "src/features/ai/deep/d1.ts".to_owned(),
    ];
    files.extend((1..=8).map(|i| format!("src/features/pay/p{i}.ts")));
    files.extend((1..=6).map(|i| format!("src/features/ai/a{i}.ts")));
    files.extend((1..=4).map(|i| format!("src/lib/l{i}.ts")));
    let mut all: Vec<(&str, &[u8])> = files.iter().map(|p| (p.as_str(), &b"x\n"[..])).collect();
    all.push(("README.md", b"# g\n"));
    dir_with(name, &all)
}

/// The `d` fixture from the directory-summary spec.
pub(crate) fn mixed(name: &str) -> PathBuf {
    dir_with(
        name,
        &[
            ("sub/a.rs", b"//! alpha\n"),
            ("sub/b.rs", b"b\nb\n"),
            ("x.txt", b"\n\n  hello\n"),
            ("y.bin", b"\0\x01"),
        ],
    )
}
