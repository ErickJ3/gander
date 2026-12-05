//! Unit tests for manifest reads through a real walk: inheritance, caps and failures.

use crate::listing::{Body, ChildKind, Listing, Purpose};
use crate::query::Query;
use crate::walk::walk;
use gander_manifest::Package;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

/// Creates a fresh directory `name` in the system temp directory holding each
/// `(path, content)`.
fn fixture(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("gander-tree-{}", std::process::id()))
        .join(name);
    _ = fs::remove_dir_all(&root);
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    root
}

fn listing(root: &Path) -> Listing {
    walk(root, &Query::default()).unwrap().tree.into_listing()
}

fn purpose(listing: &Listing, name: &str) -> Option<Purpose> {
    let Body::Children(children) = &listing.body else {
        unreachable!("expected child lines, got {:?}", listing.body);
    };
    let child = children.iter().find(|c| c.name == name).unwrap();
    let ChildKind::Dir { purpose, .. } = &child.kind else {
        unreachable!("expected a directory named {name}");
    };
    purpose.clone()
}

fn described(name: &str, description: &str) -> Purpose {
    Purpose::Package(Package {
        name: Some(name.to_owned()),
        description: description.to_owned(),
    })
}

const INHERITS: &[u8] = b"[package]\nname = \"a\"\ndescription.workspace = true\n";

#[test]
fn inherits_from_a_workspace_above_the_argument() {
    let root = fixture(
        "inherit",
        &[
            (
                "Cargo.toml",
                b"[workspace]\n[workspace.package]\ndescription = \"Shared\"\n",
            ),
            ("crates/a/Cargo.toml", INHERITS),
            ("crates/b/Cargo.toml", INHERITS),
        ],
    );
    let listing = listing(&root.join("crates"));
    assert_eq!(purpose(&listing, "a"), Some(described("a", "Shared")));
    assert_eq!(purpose(&listing, "b"), Some(described("a", "Shared")));
    assert_eq!(listing.about, None);
    assert_eq!(listing.base_name.as_deref(), Some("crates"));
}

#[test]
fn missing_workspace_field_gives_no_description() {
    let root = fixture(
        "no-field",
        &[
            (
                "Cargo.toml",
                b"[workspace]\n[workspace.package]\nedition = \"2024\"\n",
            ),
            ("crates/a/Cargo.toml", INHERITS),
        ],
    );
    assert_eq!(purpose(&listing(&root.join("crates")), "a"), None);
}

#[test]
fn later_manifest_supplies_the_description() {
    let root = fixture(
        "later",
        &[
            ("web/pyproject.toml", b"[project]\nname = \"web\"\n"),
            (
                "web/package.json",
                br#"{"name": "front", "description": "Front end"}"#,
            ),
        ],
    );
    assert_eq!(
        purpose(&listing(&root), "web"),
        Some(described("front", "Front end"))
    );
}

#[test]
fn argument_description_is_about() {
    let root = fixture(
        "about",
        &[(
            "pyproject.toml",
            b"[project]\nname = \"p\"\ndescription = \"AI\"\n",
        )],
    );
    let listing = listing(&root);
    assert_eq!(
        listing.about,
        Some(Package {
            name: Some("p".to_owned()),
            description: "AI".to_owned(),
        })
    );
    assert_eq!(listing.base_name.as_deref(), Some("about"));
}

#[test]
fn manifest_over_one_mebibyte_is_skipped() {
    let mut big = b"[package]\nname = \"a\"\ndescription = \"Big\"\n".to_vec();
    big.extend(b"# padding\n".repeat(2 * 1024 * 1024 / 10));
    let root = fixture("big", &[("a/Cargo.toml", &big)]);
    assert_eq!(purpose(&listing(&root), "a"), None);
}

#[cfg(unix)]
#[test]
fn unreadable_manifest_adds_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture(
        "locked",
        &[(
            "a/package.json",
            br#"{"name": "a", "description": "Secret"}"#,
        )],
    );
    let manifest = root.join("a/package.json");
    fs::set_permissions(&manifest, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&manifest).is_ok() {
        return;
    }
    let listing = listing(&root);
    fs::set_permissions(&manifest, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(purpose(&listing, "a"), None);
}

#[test]
fn query_reads_no_manifests() {
    let root = fixture(
        "top",
        &[
            ("pyproject.toml", b"[project]\ndescription = \"Root\"\n"),
            ("a/package.json", br#"{"description": "A"}"#),
        ],
    );
    let query = Query {
        top: NonZeroUsize::new(5),
        ..Query::default()
    };
    let listing = walk(&root, &query).unwrap().tree.into_listing();
    assert_eq!(listing.about, None);
    assert_eq!(listing.base_name, None);
    assert!(matches!(listing.body, Body::Files(_)));
}
