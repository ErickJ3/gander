//! Running the binary and making fixtures.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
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

/// Returns a fresh path named `name` under the cargo test scratch directory.
pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("it");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    _ = fs::remove_file(&path);
    path
}

/// Returns every byte value plus CRLF endings and an unterminated last line.
pub(crate) fn binary_fixture() -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..=255).collect();
    bytes.extend_from_slice(b"\r\nline\r\n\0\xfflast");
    bytes
}

pub(crate) fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}
