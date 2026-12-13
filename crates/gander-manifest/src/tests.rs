//! Unit tests for manifest parsing: each ecosystem, inheritance, workspaces and bad input.

use super::*;

fn text(name: Option<&str>, description: &str) -> Manifest {
    Manifest {
        name: name.map(str::to_owned),
        description: Some(Description::Text(description.to_owned())),
        dependencies: Vec::new(),
    }
}

fn inherited(name: &str) -> Manifest {
    Manifest {
        name: Some(name.to_owned()),
        description: Some(Description::Inherited),
        dependencies: Vec::new(),
    }
}

#[test]
fn cargo_description() {
    let toml = "[package]\nname = \"count\"\ndescription = \"Line counting\"\n";
    assert_eq!(
        parse("Cargo.toml", toml),
        Some(text(Some("count"), "Line counting"))
    );
}

#[test]
fn pyproject_description() {
    let toml = "[project]\nname = \"clai\"\ndescription = \"Chat to LLMs\"\n";
    assert_eq!(
        parse("pyproject.toml", toml),
        Some(text(Some("clai"), "Chat to LLMs"))
    );
}

#[test]
fn package_json_description() {
    let json = r#"{"name": "web", "description": "Front end"}"#;
    assert_eq!(
        parse("package.json", json),
        Some(text(Some("web"), "Front end"))
    );
}

#[test]
fn inline_inheritance() {
    let toml = "[package]\nname = \"a\"\ndescription = { workspace = true }\n";
    assert_eq!(parse("Cargo.toml", toml), Some(inherited("a")));
}

#[test]
fn dotted_inheritance() {
    let toml = "[package]\nname = \"a\"\ndescription.workspace = true\n";
    assert_eq!(parse("Cargo.toml", toml), Some(inherited("a")));
}

#[test]
fn workspace_with_description() {
    let toml =
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\ndescription = \"Shared\"\n";
    assert_eq!(
        workspace(toml),
        Some(Workspace {
            description: Some("Shared".to_owned()),
            dependencies: BTreeMap::new(),
        })
    );
}

#[test]
fn workspace_without_description() {
    let toml = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nedition = \"2024\"\n";
    assert_eq!(workspace(toml), Some(Workspace::default()));
}

#[test]
fn virtual_workspace_is_no_package() {
    let toml = "[workspace]\nmembers = [\"crates/*\"]\n";
    assert_eq!(parse("Cargo.toml", toml), None);
}

#[test]
fn package_without_workspace_is_no_workspace_root() {
    let toml = "[package]\nname = \"a\"\n";
    assert_eq!(workspace(toml), None);
}

#[test]
fn name_without_description() {
    let json = r#"{"name": "@vitejs/plugin-legacy"}"#;
    assert_eq!(
        parse("package.json", json),
        Some(Manifest {
            name: Some("@vitejs/plugin-legacy".to_owned()),
            description: None,
            dependencies: Vec::new(),
        })
    );
}

#[test]
fn multi_line_description_keeps_first_non_blank_line() {
    let toml =
        "[project]\nname = \"logs\"\ndescription = \"\"\"\n\n  Parses logs.\nFast.\n\"\"\"\n";
    assert_eq!(
        parse("pyproject.toml", toml),
        Some(text(Some("logs"), "Parses logs."))
    );
}

#[test]
fn blank_description_is_absent() {
    let json = r#"{"name": "a", "description": " \n\t"}"#;
    assert_eq!(
        parse("package.json", json),
        Some(Manifest {
            name: Some("a".to_owned()),
            description: None,
            dependencies: Vec::new(),
        })
    );
}

#[test]
fn invalid_toml_yields_nothing() {
    assert_eq!(parse("Cargo.toml", "[package"), None);
    assert_eq!(workspace("[workspace"), None);
}

#[test]
fn invalid_json_yields_nothing() {
    assert_eq!(parse("package.json", "{\"description\": "), None);
}

#[test]
fn description_of_wrong_type_yields_nothing() {
    assert_eq!(
        parse("Cargo.toml", "[package]\nname = \"a\"\ndescription = 5\n"),
        None
    );
    assert_eq!(
        parse("pyproject.toml", "[project]\ndescription = [\"a\"]\n"),
        None
    );
    assert_eq!(
        parse("package.json", r#"{"name": "a", "description": {}}"#),
        None
    );
    assert_eq!(
        workspace("[workspace]\n[workspace.package]\ndescription = true\n"),
        None
    );
}

#[test]
fn unrelated_field_of_odd_shape_is_ignored() {
    let toml = "[package]\nname = \"a\"\ndescription = \"A\"\nversion = { workspace = true }\n\
                [dependencies]\nserde = 1\n";
    assert_eq!(parse("Cargo.toml", toml), Some(text(Some("a"), "A")));
    let json = r#"{"description": "A", "version": [1, {"x": null}], "bin": 3}"#;
    assert_eq!(parse("package.json", json), Some(text(None, "A")));
}

#[test]
fn byte_order_mark_is_ignored() {
    let json = "\u{feff}{\"description\": \"Kept\"}";
    assert_eq!(parse("package.json", json), Some(text(None, "Kept")));
    let toml = "\u{feff}[package]\nname = \"a\"\ndescription = \"Kept\"\n";
    assert_eq!(parse("Cargo.toml", toml), Some(text(Some("a"), "Kept")));
    let root = "\u{feff}[workspace]\n";
    assert_eq!(workspace(root), Some(Workspace::default()));
}

#[test]
fn other_file_name_yields_nothing() {
    assert_eq!(parse("setup.py", "description = \"A\""), None);
}

fn path(path: &str) -> Dependency {
    Dependency::Path(path.to_owned())
}

fn name(name: &str) -> Dependency {
    Dependency::Name(name.to_owned())
}

fn dependencies(file_name: &str, text: &str) -> Vec<Dependency> {
    parse(file_name, text).unwrap().dependencies
}

#[test]
fn cargo_dependencies_keep_paths_and_inherited_entries() {
    let toml = "[package]\nname = \"a\"\n\
                [dependencies]\nserde = \"1\"\nb = { path = \"../b\" }\nc.workspace = true\n\
                log = { version = \"0.4\" }\n\
                [target.'cfg(unix)'.dependencies]\nd = { path = \"../d\", optional = true }\n\
                [dev-dependencies]\ne = { path = \"../e\" }\n\
                [build-dependencies]\nf = { path = \"../f\" }\n";
    assert_eq!(
        dependencies("Cargo.toml", toml),
        [
            path("../b"),
            Dependency::Inherited("c".to_owned()),
            path("../d")
        ]
    );
}

#[test]
fn workspace_dependencies_keep_paths() {
    let toml = "[workspace]\n[workspace.dependencies]\nhir = { path = \"crates/hir\" }\n\
                serde = \"1\"\nlog = { version = \"0.4\" }\n";
    let dependencies = workspace(toml).unwrap().dependencies;
    assert_eq!(
        dependencies,
        BTreeMap::from([("hir".to_owned(), "crates/hir".to_owned())])
    );
}

#[test]
fn npm_dependencies_keep_local_paths_and_names() {
    let json = r#"{"name": "web",
        "dependencies": {"ui": "workspace:*", "react": "^19"},
        "optionalDependencies": {"local": "file:../local"},
        "peerDependencies": {"vite": "*"},
        "devDependencies": {"test-utils": "workspace:*"},
        "bundledDependencies": ["x"]}"#;
    assert_eq!(
        dependencies("package.json", json),
        [name("react"), name("ui"), path("../local"), name("vite")]
    );
}

#[test]
fn pyproject_has_no_dependencies_of_its_own() {
    let toml = "[project]\nname = \"a\"\ndependencies = [\"b\"]\n";
    assert_eq!(dependencies("pyproject.toml", toml), []);
}

#[test]
fn go_mod_reads_module_and_direct_requires() {
    let text = "module example.com/a // c\n\nrequire (\n\texample.com/b v1.0.0\n\
                \texample.com/c v1.0.0 // indirect\n)\n\nrequire example.com/d v2.0.0\n\n\
                replace example.com/b => ../b\nreplace (\n\texample.com/e => ../e\n)\n";
    assert_eq!(
        parse("go.mod", text),
        Some(Manifest {
            name: Some("example.com/a".to_owned()),
            description: None,
            dependencies: vec![name("example.com/b"), name("example.com/d")],
        })
    );
}

#[test]
fn pnpm_workspace_reads_block_and_flow_lists() {
    let block = "packages:\n  - 'packages/*'\n  # note\n  - \"docs\" # site\n\
                 \x20 - '!**/fixtures/**'\n  - plain # c\nother:\n  - no\n";
    assert_eq!(
        workspace_patterns("pnpm-workspace.yaml", block).unwrap(),
        ["packages/*", "docs", "!**/fixtures/**", "plain"]
    );
    let flow = "packages: ['a/*', b]\n";
    assert_eq!(
        workspace_patterns("pnpm-workspace.yaml", flow).unwrap(),
        ["a/*", "b"]
    );
    let none = "overrides:\n  a: b\n";
    assert_eq!(
        workspace_patterns("pnpm-workspace.yaml", none).unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn npm_workspaces_read_list_and_object() {
    let list = r#"{"workspaces": ["packages/*", "!packages/old"]}"#;
    assert_eq!(
        workspace_patterns("package.json", list).unwrap(),
        ["packages/*", "!packages/old"]
    );
    let object = r#"{"workspaces": {"packages": ["apps/*"], "nohoist": ["x"]}}"#;
    assert_eq!(
        workspace_patterns("package.json", object).unwrap(),
        ["apps/*"]
    );
    assert_eq!(workspace_patterns("package.json", r#"{"name": "a"}"#), None);
    assert_eq!(workspace_patterns("Cargo.toml", "[workspace]"), None);
}

#[test]
fn uv_lock_reads_local_packages_and_their_dependencies() {
    let toml = r#"version = 1

[[package]]
name = "root"
source = { virtual = "." }
dependencies = [{ name = "slim" }]

[package.dev-dependencies]
dev = [{ name = "pytest" }]

[[package]]
name = "slim"
source = { editable = "libs/slim" }
dependencies = [{ name = "httpx" }, { name = "graph", marker = "python_version >= '3.10'" }]

[package.optional-dependencies]
evals = [{ name = "evals" }]

[[package]]
name = "httpx"
version = "0.28.1"
source = { registry = "https://pypi.org/simple" }
"#;
    let locked = |name: &str, path: &str, dependencies: &[&str]| Locked {
        name: name.to_owned(),
        path: path.to_owned(),
        dependencies: dependencies.iter().map(|d| (*d).to_owned()).collect(),
    };
    assert_eq!(
        uv_lock(toml).unwrap(),
        [
            locked("root", ".", &["slim"]),
            locked("slim", "libs/slim", &["httpx", "graph", "evals"]),
        ]
    );
    assert_eq!(uv_lock("[[package"), None);
}
