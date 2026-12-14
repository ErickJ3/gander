//! Unit tests for the block text and the marker edit.

use super::*;

fn block() -> Vec<u8> {
    BLOCK.as_bytes().to_vec()
}

/// Returns `BLOCK` without its final `\n`, as a replace writes it.
fn inner() -> &'static [u8] {
    BLOCK.strip_suffix('\n').unwrap_or(BLOCK).as_bytes()
}

fn concat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

#[test]
fn block_starts_and_ends_with_the_markers() {
    assert!(BLOCK.starts_with("<!-- gander:start -->\n"));
    assert!(BLOCK.ends_with("\n<!-- gander:end -->\n"));
}

#[test]
fn block_is_ascii_and_names_the_rules() {
    assert!(BLOCK.is_ascii());
    for word in [
        "`ls`",
        "`find`",
        "`tree`",
        "`wc`",
        "`du`",
        "`file`",
        "grep",
        "sed -n",
        "required",
        "`head`",
        "`tail`",
        "--max-output 0",
        "--width",
        "hidden",
        "--glob",
        "--top",
        "--by fan-in",
        "gander -s",
        "most lines",
    ] {
        assert!(BLOCK.contains(word), "{word} missing from BLOCK");
    }
}

#[test]
fn missing_file_is_created() {
    assert_eq!(edit(None), Ok(Edit::Create(block())));
}

#[test]
fn empty_file_gets_the_block_alone() {
    assert_eq!(edit(Some(b"")), Ok(Edit::Append(block())));
}

#[test]
fn terminated_content_gets_one_blank_line() {
    assert_eq!(
        edit(Some(b"x\n")),
        Ok(Edit::Append(concat(&[b"x\n\n", BLOCK.as_bytes()])))
    );
}

#[test]
fn unterminated_content_gets_a_line_end_and_a_blank_line() {
    assert_eq!(
        edit(Some(b"x")),
        Ok(Edit::Append(concat(&[b"x\n\n", BLOCK.as_bytes()])))
    );
}

#[test]
fn crlf_content_is_kept_when_appending() {
    let old = b"# Rules\r\nbe nice\r\n";
    assert_eq!(
        edit(Some(old)),
        Ok(Edit::Append(concat(&[old, b"\n", BLOCK.as_bytes()])))
    );
}

#[test]
fn replace_keeps_bytes_around_the_block() {
    let old = b"A\n<!-- gander:start -->\nold\n<!-- gander:end -->\nB\xff\n";
    assert_eq!(
        edit(Some(old)),
        Ok(Edit::Replace(concat(&[
            b"A\n",
            BLOCK.as_bytes(),
            b"B\xff\n"
        ])))
    );
}

#[test]
fn replace_keeps_the_line_ending_after_the_end_marker() {
    let old = b"<!-- gander:start -->\r\nold\r\n<!-- gander:end -->\r\ntail";
    assert_eq!(
        edit(Some(old)),
        Ok(Edit::Replace(concat(&[inner(), b"\r\ntail"])))
    );
}

#[test]
fn current_block_is_unchanged() {
    let current = concat(&[b"intro\n\n", BLOCK.as_bytes(), b"outro\n"]);
    assert_eq!(edit(Some(&current)), Ok(Edit::Unchanged));
    assert_eq!(edit(Some(BLOCK.as_bytes())), Ok(Edit::Unchanged));
}

#[test]
fn malformed_arrangements_are_refused() {
    let cases: [&[u8]; 6] = [
        b"<!-- gander:start -->\nold\n",
        b"old\n<!-- gander:end -->\n",
        b"<!-- gander:end -->\n<!-- gander:start -->\n",
        b"<!-- gander:start -->\n<!-- gander:start -->\n<!-- gander:end -->\n",
        b"<!-- gander:start -->\n<!-- gander:end -->\n<!-- gander:end -->\n",
        b"<!-- gander:start -->\na\n<!-- gander:end -->\n<!-- gander:start -->\nb\n<!-- gander:end -->\n",
    ];
    for case in cases {
        assert_eq!(
            edit(Some(case)),
            Err(Malformed),
            "{:?}",
            case.escape_ascii()
        );
    }
}

#[test]
fn errors_name_the_file() {
    let io = || io::Error::other("boom");
    let cases = [
        (
            InitError::Read {
                path: "CLAUDE.md".into(),
                source: io(),
            },
            "CLAUDE.md",
        ),
        (
            InitError::Malformed {
                path: "CLAUDE.md".into(),
            },
            "CLAUDE.md: malformed gander block, expected one <!-- gander:start --> followed by \
             one <!-- gander:end -->",
        ),
        (
            InitError::Write {
                path: "AGENTS.md".into(),
                source: io(),
            },
            "AGENTS.md",
        ),
    ];
    for (error, message) in cases {
        assert_eq!(error.to_string(), message);
    }
}
