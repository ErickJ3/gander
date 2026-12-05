//! Unit tests for manifest parsing: each ecosystem, inheritance, workspaces and bad input.

use super::*;

fn text(name: Option<&str>, description: &str) -> Manifest {
    Manifest {
        name: name.map(str::to_owned),
        description: Some(Description::Text(description.to_owned())),
    }
}

fn inherited(name: &str) -> Manifest {
    Manifest {
        name: Some(name.to_owned()),
        description: Some(Description::Inherited),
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
            description: Some("Shared".to_owned())
        })
    );
}

#[test]
fn workspace_without_description() {
    let toml = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nedition = \"2024\"\n";
    assert_eq!(workspace(toml), Some(Workspace { description: None }));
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
    assert_eq!(workspace(root), Some(Workspace { description: None }));
}

#[test]
fn other_file_name_yields_nothing() {
    assert_eq!(parse("setup.py", "description = \"A\""), None);
}
