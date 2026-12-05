//! Package manifests: what a `Cargo.toml`, `pyproject.toml` or `package.json` says a package
//! is.
//!
//! [`parse`] turns one manifest's text into a [`Manifest`], and [`workspace`] reads what a
//! Cargo workspace root offers its members. This crate opens no files and knows nothing of
//! walking or rendering; `gander-tree` reads the files and resolves inheritance, and
//! `gander-render` prints the resulting [`Package`].
#![forbid(unsafe_code)]

use serde_json::Value;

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    /// `workspace.package.description`, reduced like a [`Description::Text`].
    pub description: Option<String>,
}

/// Parses the manifest named `file_name`, one of [`NAMES`], from `text`. A leading byte order
/// mark is ignored.
///
/// Returns `None` for any other name, for text that is not valid TOML or JSON, and for a read
/// field of the wrong type. Fields this crate does not read never fail a manifest.
///
/// Every manifest is read into one [`Value`] tree, whatever its format, because a derived
/// struct per format costs about 80 KiB more of binary.
#[must_use]
pub fn parse(file_name: &str, text: &str) -> Option<Manifest> {
    let text = strip_bom(text);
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
    Some(Manifest { name, description })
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
    Some(Workspace { description })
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
