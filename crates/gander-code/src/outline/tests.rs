//! Unit tests for the outline: one case per language, the scanner's strings and comments,
//! signatures over several lines, chunking, and unformatted and minified code.

use super::*;

fn rows(language: Language, src: &str) -> Vec<(usize, usize, u8, bool, String)> {
    let mut outline = Outline::new(language);
    outline.feed(src.as_bytes());
    outline
        .finish()
        .into_iter()
        .map(|d| {
            let text = String::from_utf8(d.text).unwrap();
            (d.line, d.end, d.depth, d.public, text)
        })
        .collect()
}

fn ranges(language: Language, src: &str) -> Vec<(usize, usize, u8)> {
    rows(language, src)
        .into_iter()
        .map(|(line, end, depth, ..)| (line, end, depth))
        .collect()
}

fn texts(language: Language, src: &str) -> Vec<String> {
    rows(language, src).into_iter().map(|row| row.4).collect()
}

#[test]
fn rust_items_methods_and_visibility() {
    let src = "\
//! Doc.
use std::fmt;

/// A thing.
#[derive(Debug)]
pub struct Thing {
    a: u32,
}

impl Thing {
    /// Makes one.
    pub fn new() -> Self {
        Self { a: 0 }
    }

    fn helper(&self) {}
}

pub(crate) const MAX: usize = 3;
mod inner;
";
    assert_eq!(
        rows(Language::Rust, src),
        [
            (6, 8, 0, true, "pub struct Thing".into()),
            (10, 17, 0, true, "impl Thing".into()),
            (12, 14, 1, true, "pub fn new() -> Self".into()),
            (16, 16, 1, false, "fn helper(&self) {}".into()),
            (19, 19, 0, true, "pub(crate) const MAX: usize = 3;".into()),
            (20, 20, 0, false, "mod inner;".into()),
        ]
    );
}

#[test]
fn rust_raw_string_hides_the_code_inside_it() {
    let src = "const FIXTURE: &str = r#\"\nfn not_real() {\n}\n\"#;\n\nfn real() {\n}\n";
    assert_eq!(ranges(Language::Rust, src), [(1, 4, 0), (6, 7, 0)]);
}

#[test]
fn rust_where_clause_and_generic_closer_stay_inside() {
    let src = "\
fn f<T>(x: T)
where
    T: Clone,
{
    x;
}
type Map<T> = HashMap<
    T,
    u32,
>;
";
    assert_eq!(ranges(Language::Rust, src), [(1, 6, 0), (7, 10, 0)]);
}

#[test]
fn python_classes_methods_and_docstrings() {
    let src = "\
\"\"\"Module.

def not_a_function():
\"\"\"
import os


class Model(Base):
    \"\"\"A model.\"\"\"

    def save(self):
        pass
# a comment at column 0 inside the class

    async def _load(self):
        return 1


@decorator
def run():
    x = '''
def inside():
'''
";
    assert_eq!(
        rows(Language::Python, src),
        [
            (8, 16, 0, true, "class Model(Base)".into()),
            (11, 12, 1, true, "def save(self)".into()),
            (15, 16, 1, false, "async def _load(self)".into()),
            (20, 23, 0, true, "def run()".into()),
        ]
    );
}

#[test]
fn go_functions_methods_and_groups() {
    let src = "\
package a

type (
\tA struct {
\t\tx int
\t}
\tb int
)

const X, y = 1, 2

func (a *A) Get() int {
\treturn a.x
}

func run() {
loop:
\tfor {
\t\tbreak loop
\t}
}

func (m *Mock) Calls() []struct {
\tName string
} {
\treturn nil
}
";
    assert_eq!(
        rows(Language::Go, src),
        [
            (4, 6, 0, true, "A struct".into()),
            (7, 7, 0, false, "b int".into()),
            (10, 10, 0, true, "const X, y = 1, 2".into()),
            (10, 10, 0, false, "const X, y = 1, 2".into()),
            (12, 14, 0, true, "func (a *A) Get() int".into()),
            (16, 21, 0, false, "func run()".into()),
            (23, 27, 0, true, "func (m *Mock) Calls() []struct".into()),
        ]
    );
}

#[test]
fn script_declarations_classes_and_exports() {
    let src = "\
import x from 'x'

export interface Options {
  a: string
}

export default class Server {
  #port = 0
  constructor() {
    this.#port = 1
  }
  private stop(): void {}
}

const handler = async () => {
  return 1
}

export function create(
  a: string,
  b: number,
): Server {
  return new Server()
}
";
    assert_eq!(
        rows(Language::Script, src),
        [
            (3, 5, 0, true, "export interface Options".into()),
            (7, 13, 0, true, "export default class Server".into()),
            (9, 11, 1, true, "constructor()".into()),
            (12, 12, 1, false, "private stop(): void {}".into()),
            (15, 17, 0, false, "const handler = async () =>".into()),
            (
                19,
                24,
                0,
                true,
                "export function create(a: string, b: number): Server".into()
            ),
        ]
    );
}

#[test]
fn keyword_needs_a_word_boundary() {
    let src = "classicWorker.postMessage(1)\nfunctional()\nclass{}\n";
    assert_eq!(ranges(Language::Script, src), []);
    assert_eq!(
        texts(Language::Python, "classify = 1\ndefault = 2\n"),
        Vec::<String>::new()
    );
}

#[test]
fn byte_order_mark_does_not_hide_the_first_line() {
    assert_eq!(
        texts(Language::Rust, "\u{feff}pub fn first() {}\n"),
        ["pub fn first() {}"]
    );
    assert_eq!(
        texts(Language::Python, "\u{feff}def first():\n    pass\n"),
        ["def first()"]
    );
}

#[test]
fn script_regex_and_template_literals_keep_the_scanner_in_step() {
    let src = "\
const commentRE = /\\/\\*[^*]*\\*+\\//g
const msg = `a ${f(
  `nested`,
)} b`
function after() {
}
";
    assert_eq!(
        ranges(Language::Script, src),
        [(1, 1, 0), (2, 4, 0), (5, 6, 0)]
    );
}

#[test]
fn signature_joins_until_its_brackets_close() {
    let src = "\
def build(
    name,
    size=(1, 2),
):
    pass
";
    assert_eq!(
        texts(Language::Python, src),
        ["def build(name, size=(1, 2))"]
    );
    let src = "pub fn f(\n    a: u8, // why\n) -> u8 {\n    a\n}\n";
    assert_eq!(texts(Language::Rust, src), ["pub fn f(a: u8) -> u8"]);
}

#[test]
fn unbalanced_bracket_before_the_body_opener_joins_nothing() {
    let src = "class A(Base[:\n    def m(self):\n        pass\n";
    assert_eq!(ranges(Language::Python, src), [(1, 3, 0), (2, 3, 1)]);
}

#[test]
fn unclosed_signature_stops_at_the_next_line_at_its_indent() {
    let src = "fn broken(\nfn next() {\n}\n";
    assert_eq!(ranges(Language::Rust, src), [(1, 1, 0), (2, 3, 0)]);
}

#[test]
fn chunking_and_crlf_do_not_change_the_outline() {
    let src = "impl A {\r\n    fn a() {\r\n    }\r\n}\r\nfn b(\r\n    x: u8,\r\n) {}";
    let whole = rows(Language::Rust, src);
    assert_eq!(whole.len(), 3);
    assert_eq!(whole[2].4, "fn b(x: u8) {}");
    for at in 0..=src.len() {
        let mut outline = Outline::new(Language::Rust);
        outline.feed(&src.as_bytes()[..at]);
        outline.feed(&src.as_bytes()[at..]);
        let split: Vec<_> = outline
            .finish()
            .into_iter()
            .map(|d| {
                (
                    d.line,
                    d.end,
                    d.depth,
                    d.public,
                    String::from_utf8(d.text).unwrap(),
                )
            })
            .collect();
        assert_eq!(split, whole, "split at {at}");
    }
}

#[test]
fn unformatted_indentation_finds_members_at_their_own_indent() {
    let rust = "impl A {\n  fn two() {\n  }\n}\n";
    assert_eq!(ranges(Language::Rust, rust), [(1, 4, 0), (2, 3, 1)]);
    let python = "class A:\n\tdef tab(self):\n\t\tpass\n";
    assert_eq!(ranges(Language::Python, python), [(1, 3, 0), (2, 3, 1)]);
}

#[test]
fn unindented_body_ends_a_definition_early_but_keeps_its_start() {
    let src = "fn f() {\nlet x = 1;\nx\n}\nfn g() {}\n";
    assert_eq!(ranges(Language::Rust, src), [(1, 1, 0), (5, 5, 0)]);
}

#[test]
fn minified_code_is_one_row_per_declaring_line() {
    let src = "var a=1,b=2;function c(){return a}function d(){}\n!function(){}();\n";
    assert_eq!(ranges(Language::Script, src), [(1, 1, 0)]);
}

#[test]
fn long_lines_are_read_up_to_their_caps() {
    let mut src = format!("export const x = [{}]\n", "1,".repeat(LINE_CAP));
    src += "export function next() {\n}\n";
    let found = rows(Language::Script, &src);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].4.len(), TEXT_CAP);
    assert_eq!((found[1].0, found[1].1), (2, 3));
}

#[test]
fn invalid_utf8_keeps_the_valid_prefix() {
    let mut outline = Outline::new(Language::Rust);
    outline.feed(b"fn ok() {} // \xff\n");
    let found = outline.finish();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, b"fn ok() {} // ");
}
