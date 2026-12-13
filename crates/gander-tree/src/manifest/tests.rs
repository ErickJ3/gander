//! Unit tests for manifest reads through a real walk: inheritance, dependencies of each
//! ecosystem, caps and failures.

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

fn uses(listing: &Listing, name: &str) -> Vec<PathBuf> {
    let Body::Children(children) = &listing.body else {
        unreachable!("expected child lines, got {:?}", listing.body);
    };
    let child = children.iter().find(|c| c.name == name).unwrap();
    let ChildKind::Dir { uses, .. } = &child.kind else {
        unreachable!("expected a directory named {name}");
    };
    uses.clone()
}

fn paths(paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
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

#[test]
fn cargo_uses_paths_and_workspace_entries() {
    let root = fixture(
        "cargo-uses",
        &[
            (".git/HEAD", b""),
            (
                "Cargo.toml",
                b"[workspace]\nmembers = [\"crates/*\", \"xtask\"]\n\
                  [workspace.dependencies]\nb = { path = \"crates/b\" }\nserde = \"1\"\n",
            ),
            (
                "crates/a/Cargo.toml",
                b"[package]\nname = \"a\"\n[dependencies]\nb.workspace = true\n\
                  serde.workspace = true\nx = { path = \"../../xtask\" }\n\
                  [dev-dependencies]\nc = { path = \"../c\" }\n",
            ),
            ("crates/b/Cargo.toml", b"[package]\nname = \"b\"\n"),
            ("crates/c/Cargo.toml", b"[package]\nname = \"c\"\n"),
            (
                "xtask/Cargo.toml",
                b"[package]\nname = \"xtask\"\n[dependencies]\nb = { path = \"../crates/b\" }\n",
            ),
        ],
    );
    let crates = listing(&root.join("crates"));
    assert_eq!(uses(&crates, "a"), paths(&["b", "../xtask"]));
    assert_eq!(uses(&crates, "b"), paths(&[]));
    assert_eq!(uses(&listing(&root), "xtask"), paths(&["crates/b"]));
    let a = listing(&root.join("crates/a"));
    assert_eq!(a.uses, paths(&["../../xtask", "../b"]));
}

#[test]
fn npm_uses_workspace_members_by_name_and_local_paths() {
    let root = fixture(
        "npm-uses",
        &[
            (".git/HEAD", b""),
            (
                "package.json",
                br#"{"workspaces": ["apps/*", "packages/*", "!packages/old"]}"#,
            ),
            (
                "apps/web/package.json",
                br#"{"name": "web", "dependencies": {"@acme/ui": "*", "react": "^19",
                    "old": "*", "local": "file:../../tools/local"},
                    "devDependencies": {"@acme/test": "*"}}"#,
            ),
            ("packages/ui/package.json", br#"{"name": "@acme/ui"}"#),
            ("packages/test/package.json", br#"{"name": "@acme/test"}"#),
            ("packages/old/package.json", br#"{"name": "old"}"#),
            ("tools/local/package.json", br#"{"name": "local"}"#),
        ],
    );
    assert_eq!(
        uses(&listing(&root.join("apps")), "web"),
        paths(&["../packages/ui", "../tools/local"])
    );
}

#[test]
fn pnpm_workspace_lists_members_and_a_trailing_double_star_matches_itself() {
    let root = fixture(
        "pnpm-uses",
        &[
            (".git/HEAD", b""),
            ("pnpm-workspace.yaml", b"packages:\n  - 'packages/**'\n"),
            (
                "packages/plugin/package.json",
                br#"{"name": "plugin", "peerDependencies": {"core": "workspace:*"}}"#,
            ),
            ("packages/core/package.json", br#"{"name": "core"}"#),
        ],
    );
    assert_eq!(
        uses(&listing(&root.join("packages")), "plugin"),
        paths(&["core"])
    );
}

#[test]
fn uv_uses_what_the_lock_records() {
    let root = fixture(
        "uv-uses",
        &[
            (".git/HEAD", b""),
            ("pyproject.toml", b"[project]\nname = \"root\"\n"),
            (
                "uv.lock",
                b"version = 1\n\n[[package]]\nname = \"root\"\nsource = { virtual = \".\" }\n\
                  dependencies = [{ name = \"slim\" }]\n\n\
                  [[package]]\nname = \"clai\"\nsource = { editable = \"clai\" }\n\
                  dependencies = [{ name = \"root\" }, { name = \"httpx\" }]\n\n\
                  [[package]]\nname = \"slim\"\nsource = { editable = \"libs/slim\" }\n\n\
                  [[package]]\nname = \"httpx\"\nsource = { registry = \"https://pypi.org/simple\" }\n",
            ),
            ("clai/pyproject.toml", b"[project]\nname = \"clai\"\n"),
            ("libs/slim/pyproject.toml", b"[project]\nname = \"slim\"\n"),
        ],
    );
    let listing = listing(&root);
    assert_eq!(uses(&listing, "clai"), paths(&["."]));
    assert_eq!(listing.uses, paths(&["libs/slim"]));
}

#[test]
fn go_uses_required_modules_where_their_path_points() {
    let root = fixture(
        "go-uses",
        &[
            (".git/HEAD", b""),
            ("go.mod", b"module example.com/otel\n"),
            (
                "sdk/go.mod",
                b"module example.com/otel/sdk\n\nrequire (\n\texample.com/otel v1.0.0\n\
                  \texample.com/otel/metric/v2 v2.0.0\n\texample.com/otel/trace v1.0.0 // indirect\n\
                  \tgithub.com/other/lib v1.0.0\n)\n\nreplace example.com/otel/log => ../log\n",
            ),
            ("metric/go.mod", b"module example.com/otel/metric/v2\n"),
            ("trace/go.mod", b"module example.com/otel/trace\n"),
            ("log/go.mod", b"module example.com/otel/log\n"),
        ],
    );
    assert_eq!(uses(&listing(&root), "sdk"), paths(&[".", "metric"]));
}

#[test]
fn go_lookup_stays_inside_the_repository() {
    let root = fixture(
        "go-outside",
        &[
            ("lib/go.mod", b"module example.com/lib\n"),
            ("repo/.git/HEAD", b""),
            (
                "repo/app/go.mod",
                b"module example.com/app\n\nrequire example.com/lib v1.0.0\n",
            ),
        ],
    );
    assert_eq!(uses(&listing(&root.join("repo")), "app"), paths(&[]));
}
