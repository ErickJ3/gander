//! Package manifests: what a `Cargo.toml`, `pyproject.toml`, `package.json` or `go.mod` says a
//! package is and which packages it uses.
//!
//! [`parse`] turns one manifest's text into a [`Manifest`], [`workspace`] reads what a Cargo
//! workspace root offers its members, [`workspace_patterns`] reads where a pnpm or npm
//! workspace keeps its members, and [`uv_lock`] reads the members a uv lock file records. This
//! crate opens no files and knows nothing of walking or rendering; `gander-tree` reads the
//! files and resolves inheritance and dependencies, and `gander-render` prints the resulting
//! [`Package`].
#![forbid(unsafe_code)]

use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The manifest file names, in the order their descriptions are preferred.
pub const NAMES: [&str; 3] = ["Cargo.toml", "pyproject.toml", "package.json"];

/// A package as shown: its name, when the manifest has one, and its resolved description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// The manifest's package name.
    pub name: Option<String>,
    /// The first non-blank line of the description, trimmed; never empty.
    pub description: String,
}

/// What one manifest says about its package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The package name.
    pub name: Option<String>,
    /// The description, when the manifest has one.
    pub description: Option<Description>,
    /// The normal dependencies that may be another package of the same repository. Dev and
    /// build dependencies are left out.
    pub dependencies: Vec<Dependency>,
}

/// A dependency that may be another package of the same repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dependency {
    /// A directory, relative to the manifest's own.
    Path(String),
    /// Cargo's `dep.workspace = true`: the key of the entry in the workspace root's
    /// `[workspace.dependencies]`.
    Inherited(String),
    /// A package name, internal only when a member of the workspace has it.
    Name(String),
}

/// A manifest's description field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Description {
    /// The first non-blank line of the text, trimmed; never empty.
    Text(String),
    /// Cargo's `description.workspace = true`: the text lives in the workspace root.
    Inherited,
}

/// What a Cargo workspace root offers its members.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workspace {
    /// `workspace.package.description`, reduced like a [`Description::Text`].
    pub description: Option<String>,
    /// The `path` of each `[workspace.dependencies]` entry that has one, relative to the
    /// workspace root, by key.
    pub dependencies: BTreeMap<String, String>,
}

/// A package a uv lock file records with a local source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locked {
    /// The normalized package name.
    pub name: String,
    /// Its directory, relative to the lock file's.
    pub path: String,
    /// The names of its normal and optional dependencies.
    pub dependencies: Vec<String>,
}

/// Parses the manifest named `file_name`, one of [`NAMES`] or `go.mod`, from `text`. A leading
/// byte order mark is ignored.
///
/// Returns `None` for any other name, for text that is not valid TOML or JSON, and for a read
/// field of the wrong type. Fields this crate does not read never fail a manifest.
///
/// Every manifest is read into one [`Value`] tree, whatever its format, because a derived
/// struct per format costs about 80 KiB more of binary.
#[must_use]
pub fn parse(file_name: &str, text: &str) -> Option<Manifest> {
    let text = strip_bom(text);
    if file_name == "go.mod" {
        return Some(go_mod(text));
    }
    let value = match file_name {
        "Cargo.toml" | "pyproject.toml" => toml::from_str::<Value>(text).ok()?,
        "package.json" => serde_json::from_str::<Value>(text).ok()?,
        _ => return None,
    };
    let package = match file_name {
        "Cargo.toml" => value.get("package")?,
        "pyproject.toml" => value.get("project")?,
        _ => &value,
    };
    let name = string(package, "name").ok()?.map(str::to_owned);
    let description = match package.get("description") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => first_line(text).map(Description::Text),
        Some(Value::Object(spec)) if file_name == "Cargo.toml" => match spec.get("workspace") {
            Some(Value::Bool(true)) => Some(Description::Inherited),
            Some(Value::Bool(false)) => None,
            _ => return None,
        },
        Some(_) => return None,
    };
    let dependencies = match file_name {
        "Cargo.toml" => cargo_dependencies(&value),
        "package.json" => npm_dependencies(&value),
        _ => Vec::new(),
    };
    Some(Manifest {
        name,
        description,
        dependencies,
    })
}

/// Reads `[dependencies]` and every `[target.*.dependencies]`: entries with a `path`, and
/// entries inherited from the workspace, which may have one there.
fn cargo_dependencies(value: &Value) -> Vec<Dependency> {
    let targets = value.get("target").and_then(Value::as_object);
    let tables = std::iter::once(value).chain(targets.into_iter().flat_map(Map::values));
    let entries = tables.filter_map(|table| table.get("dependencies")?.as_object());
    entries
        .flatten()
        .filter_map(|(key, spec)| {
            if spec.get("workspace") == Some(&Value::Bool(true)) {
                return Some(Dependency::Inherited(key.clone()));
            }
            let path = spec.get("path")?.as_str()?;
            Some(Dependency::Path(path.to_owned()))
        })
        .collect()
}

/// Reads `dependencies`, `optionalDependencies` and `peerDependencies`: a `file:` or `link:`
/// spec is a path, any other names a package.
fn npm_dependencies(value: &Value) -> Vec<Dependency> {
    let sections = ["dependencies", "optionalDependencies", "peerDependencies"];
    let entries = sections
        .iter()
        .filter_map(|section| value.get(section)?.as_object());
    entries
        .flatten()
        .filter_map(|(name, spec)| {
            let spec = spec.as_str()?;
            let path = spec
                .strip_prefix("file:")
                .or_else(|| spec.strip_prefix("link:"));
            Some(match path {
                Some(path) => Dependency::Path(path.to_owned()),
                None => Dependency::Name(name.clone()),
            })
        })
        .collect()
}

/// Reads a `go.mod`: the `module` path as the name, and each direct `require` as a dependency.
/// `replace` is never an edge: it also covers indirect requirements, and members name
/// themselves in `module`.
fn go_mod(text: &str) -> Manifest {
    let name = go_directives(text, "module")
        .first()
        .and_then(|args| args.first())
        .map(|&path| path.to_owned());
    let dependencies = go_directives(text, "require")
        .iter()
        .filter_map(|args| args.first())
        .map(|&path| Dependency::Name(path.to_owned()))
        .collect();
    Manifest {
        name,
        description: None,
        dependencies,
    }
}

/// Returns the arguments of every `directive` line of a `go.mod`, single-line or in a block,
/// without comments. `// indirect` requirements are left out.
fn go_directives<'a>(text: &'a str, directive: &str) -> Vec<Vec<&'a str>> {
    let mut found = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        if line.contains("// indirect") {
            continue;
        }
        let line = line.split("//").next().unwrap_or_default().trim();
        let mut words = line.split_whitespace();
        if in_block {
            if line == ")" {
                in_block = false;
            } else if !line.is_empty() {
                found.push(words.collect());
            }
        } else if words.next() == Some(directive) {
            let args: Vec<&str> = words.collect();
            if args == ["("] {
                in_block = true;
            } else if !args.is_empty() {
                found.push(args);
            }
        }
    }
    found
}

/// Reads a `Cargo.toml` as a workspace root. Returns `None` when `text` has no `[workspace]`
/// table, is not valid TOML, or holds the description with the wrong type.
#[must_use]
pub fn workspace(text: &str) -> Option<Workspace> {
    let value = toml::from_str::<Value>(strip_bom(text)).ok()?;
    let workspace = value.get("workspace")?;
    let description = match workspace.get("package") {
        Some(package) => string(package, "description").ok()?.and_then(first_line),
        None => None,
    };
    let entries = workspace.get("dependencies").and_then(Value::as_object);
    let dependencies = entries
        .into_iter()
        .flatten()
        .filter_map(|(key, spec)| Some((key.clone(), spec.get("path")?.as_str()?.to_owned())))
        .collect();
    Some(Workspace {
        description,
        dependencies,
    })
}

/// Returns the member globs of a pnpm or npm workspace root, `!` marking an exclusion, from
/// `text` of `file_name`: the `packages` list of a `pnpm-workspace.yaml`, or the `workspaces`
/// field of a `package.json`, a list or an object holding one in `packages`. Returns `None`
/// for a `package.json` that declares no workspace, and for any other name.
#[must_use]
pub fn workspace_patterns(file_name: &str, text: &str) -> Option<Vec<String>> {
    let text = strip_bom(text);
    match file_name {
        "pnpm-workspace.yaml" => Some(pnpm_packages(text)),
        "package.json" => {
            let value = serde_json::from_str::<Value>(text).ok()?;
            let field = value.get("workspaces")?;
            let list = field.get("packages").unwrap_or(field).as_array()?;
            Some(
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Reads the `packages:` list of a `pnpm-workspace.yaml` line by line.
// shortcut: block and flow sequences of plain or quoted scalars only, so anchors and
// multi-line scalars are misread without an error; use a YAML parser if a real file needs them.
fn pnpm_packages(text: &str) -> Vec<String> {
    let unquote = |item: &str| {
        let item = item.trim();
        let item = match item.chars().next() {
            Some(quote @ ('\'' | '"')) => item[1..].split(quote).next().unwrap_or_default(),
            _ => item.split(" #").next().unwrap_or_default().trim(),
        };
        item.to_owned()
    };
    let mut lines = text.lines();
    let Some(inline) = lines.find_map(|line| line.strip_prefix("packages:")) else {
        return Vec::new();
    };
    if let Some(flow) = inline.trim().strip_prefix('[') {
        return flow
            .trim_end_matches(']')
            .split(',')
            .map(unquote)
            .filter(|item| !item.is_empty())
            .collect();
    }
    lines
        .take_while(|line| line.starts_with([' ', '\t', '-', '#']) || line.trim().is_empty())
        .filter_map(|line| line.trim().strip_prefix("- ").map(unquote))
        .collect()
}

/// Reads the packages of a `uv.lock` whose source is a local directory: the workspace members
/// and their path dependencies. Returns `None` when `text` is not valid TOML.
///
/// The lock records the dependencies a build backend computes, which `pyproject.toml` leaves
/// out under `dynamic = ["dependencies"]`.
#[must_use]
pub fn uv_lock(text: &str) -> Option<Vec<Locked>> {
    let value = toml::from_str::<Value>(strip_bom(text)).ok()?;
    let packages = value.get("package").and_then(Value::as_array);
    let locked = packages
        .into_iter()
        .flatten()
        .filter_map(|package| {
            let source = package.get("source")?;
            let path = ["editable", "virtual", "directory"]
                .iter()
                .find_map(|kind| source.get(kind)?.as_str())?;
            let optional = package
                .get("optional-dependencies")
                .and_then(Value::as_object);
            let lists = std::iter::once(package.get("dependencies"))
                .chain(optional.into_iter().flat_map(Map::values).map(Some));
            let dependencies = lists
                .flatten()
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(|dependency| dependency.get("name")?.as_str())
                .map(str::to_owned)
                .collect();
            Some(Locked {
                name: package.get("name")?.as_str()?.to_owned(),
                path: path.to_owned(),
                dependencies,
            })
        })
        .collect();
    Some(locked)
}

/// A read field holding something other than the type it must have.
struct WrongType;

/// Returns the string at `key` of `table`, `None` when it is absent or null.
fn string<'a>(table: &'a Value, key: &str) -> Result<Option<&'a str>, WrongType> {
    match table.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(WrongType),
    }
}

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Returns the first non-blank line of `text`, trimmed, or `None` when every line is blank.
fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
