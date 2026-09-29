//! Running the binary and making fixtures.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

pub(crate) const BIN: &str = env!("CARGO_BIN_EXE_gander");

/// Runs `gander` with `args`, feeding `stdin` and capturing stdout and stderr, which
/// are pipes and so never terminals.
pub(crate) fn gander(args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(BIN)
        .args(args)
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

/// Returns every byte value plus CRLF endings and an unterminated last line.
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

pub(crate) fn binary_fixture() -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..=255).collect();
    bytes.extend_from_slice(b"\r\nline\r\n\0\xfflast");
    bytes
}

pub(crate) fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}
