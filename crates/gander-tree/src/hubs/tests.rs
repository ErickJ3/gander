//! Unit tests for fan-in ranking through a real walk: the resolution rules of each language,
//! manifests above the argument, and the order and cut of the rows.

use crate::listing::{Body, ChildKind};
use crate::query::{Order, Query};
use crate::walk::walk;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

/// Creates a fresh repository `name`, marked by a `.git` directory, in the system temp
/// directory, holding each `(path, content)`.
fn fixture(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("gander-hubs-{}", std::process::id()))
        .join(name);
    _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join(".git")).unwrap();
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    root
}

/// Returns each ranked row of a walk of `root` as `(name, importers)`.
fn ranked(root: &Path, top: usize) -> Vec<(String, u64)> {
    let query = Query {
        top: NonZeroUsize::new(top),
        order: Order::FanIn,
        ..Query::default()
    };
    let Body::Files(rows) = walk(root, &query).unwrap().tree.into_listing().body else {
        unreachable!("a fan-in body lists files");
    };
    rows.into_iter()
        .map(|row| (row.name.into_string().unwrap(), row.importers.unwrap()))
        .collect()
}

fn rows(rows: &[(&str, u64)]) -> Vec<(String, u64)> {
    rows.iter().map(|&(name, n)| (name.to_owned(), n)).collect()
}

#[test]
fn rust_grouped_uses_split_over_lines_count_once_per_file_outside_the_module() {
    let root = fixture(
        "rust",
        &[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", "mod context;\nmod item;\nmod render;\n"),
            ("src/context.rs", "mod inner;\npub struct Ctx;\n"),
            (
                "src/context/inner.rs",
                "use super::Ctx;\nuse crate::context::Ctx;\n",
            ),
            (
                "src/item.rs",
                "use crate::{\n    context::Ctx,\n    render,\n};\n",
            ),
            (
                "src/render.rs",
                "use crate::{\n    context::{\n        Ctx,\n    },\n};\nuse super::item;\n",
            ),
            (
                "src/render/html.rs",
                "use super::super::context::Ctx;\nuse crate::Ctx2;\n",
            ),
        ],
    );
    assert_eq!(
        ranked(&root, 3),
        rows(&[
            ("src/context.rs", 4),
            ("src/render.rs", 2),
            ("src/item.rs", 2)
        ])
    );
}

#[test]
fn rust_resolves_crate_names_and_a_crate_above_the_argument() {
    let root = fixture(
        "rust-crates",
        &[
            ("crates/syntax/Cargo.toml", "[package]\nname = \"syntax\"\n"),
            ("crates/syntax/src/lib.rs", "pub mod ast;\n"),
            ("crates/syntax/src/ast.rs", ""),
            ("crates/ide-db/Cargo.toml", "[package]\nname = \"ide-db\"\n"),
            (
                "crates/ide-db/src/lib.rs",
                "use syntax::ast::Node;\nmod search;\n",
            ),
            (
                "crates/ide-db/src/search.rs",
                "use crate::Thing;\nuse syntax::SyntaxNode;\n",
            ),
            ("crates/ide/src/lib.rs", "use ide_db::search;\n"),
        ],
    );
    assert_eq!(
        ranked(&root.join("crates"), 3),
        rows(&[
            ("ide-db/src/search.rs", 2),
            ("syntax/src/ast.rs", 2),
            ("syntax/src/lib.rs", 1),
        ])
    );
    assert_eq!(
        ranked(&root.join("crates/ide-db/src"), 5),
        rows(&[("search.rs", 1)])
    );
}

#[test]
fn python_counts_the_package_and_the_module_and_reads_past_the_head() {
    // The package's own `__init__.py` heads `app/db/`, so nothing inside counts toward it.
    let late = format!(
        "{}\ndef f():\n    from app.db import expressions\n",
        "#\n".repeat(5000)
    );
    let root = fixture(
        "python",
        &[
            ("app/__init__.py", ""),
            ("app/db/__init__.py", ""),
            ("app/db/expressions.py", ""),
            ("app/db/fields/__init__.py", "from ..expressions import F\n"),
            ("app/db/query.py", "from . import expressions, fields\n"),
            ("app/db/late.py", &late),
            ("app/db/plain.py", "import app.db.fields\nimport os\n"),
        ],
    );
    assert_eq!(
        ranked(&root.join("app/db"), 3),
        rows(&[("expressions.py", 3), ("fields/__init__.py", 2)])
    );
}

#[test]
fn script_probes_extensions_indexes_and_package_names() {
    let root = fixture(
        "script",
        &[
            (
                "packages/shared/package.json",
                "{\"name\": \"@acme/shared\"}",
            ),
            ("packages/shared/src/index.ts", ""),
            ("packages/web/package.json", "{\"name\": \"web\"}"),
            ("packages/web/src/utils.ts", ""),
            (
                "packages/web/src/a.ts",
                "import { u } from './utils.js'\nimport '@acme/shared'\n",
            ),
            (
                "packages/web/src/b.tsx",
                "import { u } from \"src/utils\"\nimport x from 'react'\n",
            ),
            ("packages/web/src/ui/index.ts", "export * from '../utils'\n"),
            ("packages/web/src/c.ts", "const ui = require('./ui')\n"),
        ],
    );
    assert_eq!(
        ranked(&root.join("packages"), 3),
        rows(&[
            ("web/src/utils.ts", 3),
            ("web/src/ui/index.ts", 1),
            ("shared/src/index.ts", 1),
        ])
    );
}

#[test]
fn go_ranks_package_directories_by_importing_files() {
    let root = fixture(
        "go",
        &[
            ("go.mod", "module example.com/cli\n\ngo 1.22\n"),
            (
                "pkg/cmdutil/a.go",
                "package cmdutil\n\nimport \"example.com/cli/pkg/iostreams\"\n",
            ),
            (
                "pkg/cmdutil/b.go",
                "package cmdutil\n\nimport \"example.com/cli/pkg/cmdutil\"\n",
            ),
            ("pkg/iostreams/io.go", "package iostreams\n"),
            (
                "cmd/main.go",
                "package main\n\nimport (\n\t\"fmt\"\n\t\"example.com/cli/pkg/cmdutil\"\n)\n",
            ),
            (
                "cmd/other.go",
                "package main\n\nimport \"example.com/cli/pkg/cmdutil\"\n",
            ),
        ],
    );
    let query = Query {
        order: Order::FanIn,
        ..Query::default()
    };
    let Body::Files(rows) = walk(&root, &query).unwrap().tree.into_listing().body else {
        unreachable!("a fan-in body lists files");
    };
    let names: Vec<(&str, Option<u64>)> = rows
        .iter()
        .map(|row| (row.name.to_str().unwrap(), row.importers))
        .collect();
    assert_eq!(
        names,
        [("pkg/cmdutil", Some(2)), ("pkg/iostreams", Some(1))]
    );
    let ChildKind::Dir { totals, .. } = &rows[0].kind else {
        unreachable!("a Go package row is a directory");
    };
    assert_eq!(totals.files, 2);
}

#[test]
fn ties_rank_more_lines_first_and_files_nothing_imports_are_left_out() {
    let root = fixture(
        "ties",
        &[
            ("short.py", "x = 1\n"),
            ("long.py", "x = 1\ny = 2\n"),
            ("user.py", "import short\nimport long\n"),
        ],
    );
    assert_eq!(ranked(&root, 5), rows(&[("long.py", 1), ("short.py", 1)]));
    assert_eq!(ranked(&root, 1), rows(&[("long.py", 1)]));
}
