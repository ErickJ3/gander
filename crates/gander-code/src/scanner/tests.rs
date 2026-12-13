//! Unit tests for the scanner: one case per kind of string or comment that spans lines.

use super::*;

fn starts(language: Language, src: &str) -> Vec<Start> {
    let mut scanner = Scanner::new(language);
    src.lines()
        .map(|line| scanner.line(line.as_bytes()))
        .collect()
}

use Start::{Code as C, Comment as K, String as S};

#[test]
fn rust_raw_and_byte_raw_strings() {
    assert_eq!(
        starts(Language::Rust, "let a = r##\"\n\"#\n\"##;\nx"),
        [C, S, S, C]
    );
    assert_eq!(starts(Language::Rust, "let a = br\"\nb\";\nx"), [C, S, C]);
    assert_eq!(
        starts(Language::Rust, "let r = 1; let s = \"\nx\";"),
        [C, S]
    );
}

#[test]
fn rust_lifetimes_and_chars_are_not_strings() {
    assert_eq!(
        starts(Language::Rust, "fn f<'a>(c: char) { '\"' }\nx"),
        [C, C]
    );
}

#[test]
fn block_comments_and_line_comments() {
    assert_eq!(starts(Language::Go, "/* a\nb */ x\n// \"\nx"), [C, K, C, C]);
}

#[test]
fn go_raw_strings_ignore_backslashes() {
    assert_eq!(starts(Language::Go, "s := `a\\`\nx"), [C, C]);
    assert_eq!(starts(Language::Go, "s := `\nx`"), [C, S]);
    assert_eq!(starts(Language::Go, "s := `${{ x }}\n`\ny"), [C, S, C]);
}

#[test]
fn python_triple_quotes_and_comments() {
    assert_eq!(
        starts(Language::Python, "x = 1  # '''\ns = '''\n'''\nx"),
        [C, C, S, C]
    );
}

#[test]
fn script_templates_nest_through_their_placeholders() {
    let src = "a = `x ${f({\n  b: `y`,\n})} z\n`\nx";
    assert_eq!(starts(Language::Script, src), [C, C, C, S, C]);
}

#[test]
fn script_regex_holding_a_comment_opener_is_skipped() {
    assert_eq!(starts(Language::Script, "re = /\\/\\*/g\nx"), [C, C]);
    assert_eq!(starts(Language::Script, "n = a / b /* c\n*/"), [C, K]);
}
