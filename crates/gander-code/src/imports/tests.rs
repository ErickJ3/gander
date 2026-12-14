//! Unit tests for the import rules: one case per statement form of each language, and the
//! lines a string or comment hides.

use super::*;

fn paths(language: Language, src: &str) -> Vec<String> {
    imports(language, src.as_bytes())
        .into_iter()
        .map(|import| match import {
            Import::Path(path) => path,
            Import::Module(name) => format!("mod {name}"),
            Import::From { module, name } => format!("{module}:{name}"),
        })
        .collect()
}

#[test]
fn rust_use_trees_over_several_lines_give_one_path_per_leaf() {
    let src = "use crate::{\n    context::{CompletionContext, PathCompletionCtx},\n    \
               item::Builder as B, // grouped\n    tests,\n};\nuse std::fmt;\n";
    assert_eq!(
        paths(Language::Rust, src),
        [
            "crate::context::CompletionContext",
            "crate::context::PathCompletionCtx",
            "crate::item::Builder",
            "crate::tests",
            "std::fmt",
        ]
    );
}

#[test]
fn rust_visibility_self_and_modules() {
    let src =
        "pub(crate) use super::a::{self, B};\npub mod b;\nmod c {\n}\n#[cfg(test)]\nmod tests;";
    assert_eq!(
        paths(Language::Rust, src),
        ["super::a", "super::a::B", "mod b", "mod tests"]
    );
}

#[test]
fn rust_skips_strings_and_comments() {
    let src = "/*\nuse crate::a;\n*/\nconst S: &str = \"\nuse crate::b;\n\";\n// use crate::c;\nuse crate::d;";
    assert_eq!(paths(Language::Rust, src), ["crate::d"]);
}

#[test]
fn python_imports_and_from_lists() {
    let src = "import os, a.b as c\nfrom . import (\n    x,  # first\n    y as z,\n)\n\
               from ..m import *\nfrom p.q import r, \\\n    s\n    import t\n";
    assert_eq!(
        paths(Language::Python, src),
        ["os", "a.b", ".:x", ".:y", "..m:*", "p.q:r", "p.q:s", "t"]
    );
}

#[test]
fn python_skips_docstrings() {
    let src = "\"\"\"Use it like this:\nimport secret\n\"\"\"\nimport real\n";
    assert_eq!(paths(Language::Python, src), ["real"]);
}

#[test]
fn go_single_and_block_imports_stop_at_the_first_declaration() {
    let src = "package a\n\nimport \"fmt\"\nimport (\n\tx \"example.com/m/x\"\n\t// \"no\"\n\t\
               \"example.com/m/y\"\n)\n\nfunc f() {}\nimport \"late\"\n";
    assert_eq!(
        paths(Language::Go, src),
        ["fmt", "example.com/m/x", "example.com/m/y"]
    );
}

#[test]
fn script_imports_exports_and_calls() {
    let src = "import a from './a'\nimport {\n  b,\n  c,\n} from \"../b.js\";\nimport './side.css'\n\
               export * from './c'\nexport { d } from './d'\nexport const e = 1\n\
               const f = require('f')\nconst g = await import(`./g`)\nobj.require('no')\n";
    assert_eq!(
        paths(Language::Script, src),
        ["./a", "../b.js", "./side.css", "./c", "./d", "f", "./g"]
    );
}

#[test]
fn script_skips_block_comments_and_template_strings() {
    let src =
        "/*\nimport x from './x'\n*/\nconst t = `\nimport y from './y'\n`\nimport z from './z'\n";
    assert_eq!(paths(Language::Script, src), ["./z"]);
}

#[test]
fn a_leading_byte_order_mark_is_skipped() {
    assert_eq!(paths(Language::Python, "\u{feff}import a\n"), ["a"]);
}
