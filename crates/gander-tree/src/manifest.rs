//! Reading the package manifests of a walked directory and of its direct children, and the
//! Cargo workspace roots they inherit a description from.

use crate::tree::Tree;
use gander_manifest::{Description, NAMES, Package};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// The largest manifest read; a longer one is skipped whole.
const MAX_BYTES: u64 = 1024 * 1024;

/// Sets the package of `root`, the walked argument, and of each direct-child directory in
/// `tree`. Nothing is set when `root` cannot be resolved.
pub(crate) fn describe(root: &Path, tree: &mut Tree) {
    let root = match fs::canonicalize(root) {
        Ok(root) => root,
        Err(e) => {
            log::debug!("cannot resolve {}: {e}", root.display());
            return;
        }
    };
    let mut reader = Reader::default();
    tree.describe_children(|name| reader.package(&root.join(name)));
    let base_name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    tree.describe_root(reader.package(&root), base_name);
}

/// Reads manifests, parsing each workspace root at most once.
#[derive(Default)]
struct Reader {
    /// Each workspace root directory found, with its `workspace.package.description`.
    workspaces: HashMap<PathBuf, Option<String>>,
}

impl Reader {
    /// Returns the package of the first manifest in `dir`, in [`NAMES`] order, whose
    /// description is present or resolves through its workspace.
    fn package(&mut self, dir: &Path) -> Option<Package> {
        NAMES.iter().find_map(|file| {
            let path = dir.join(file);
            let text = read(&path)?;
            let Some(manifest) = gander_manifest::parse(file, &text) else {
                log::debug!("ignoring {}: no package gander can read", path.display());
                return None;
            };
            let description = match manifest.description? {
                Description::Text(text) => text,
                Description::Inherited => self.inherited(dir)?,
            };
            Some(Package {
                name: manifest.name,
                description,
            })
        })
    }

    /// Returns `workspace.package.description` of the nearest workspace root at or above
    /// `dir`, as Cargo finds it: the first `Cargo.toml` with a `[workspace]` table.
    fn inherited(&mut self, dir: &Path) -> Option<String> {
        for ancestor in dir.ancestors() {
            if let Some(description) = self.workspaces.get(ancestor) {
                return description.clone();
            }
            let Some(workspace) = read(&ancestor.join("Cargo.toml"))
                .and_then(|text| gander_manifest::workspace(&text))
            else {
                continue;
            };
            self.workspaces
                .insert(ancestor.to_owned(), workspace.description.clone());
            return workspace.description;
        }
        None
    }
}

/// Returns the text of the manifest at `path`, or `None` when there is none, it cannot be
/// read, it is longer than [`MAX_BYTES`], or it is not UTF-8.
fn read(path: &Path) -> Option<String> {
    let bytes = File::open(path).and_then(|file| {
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    });
    match bytes {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            log::debug!("cannot read {}: {e}", path.display());
            None
        }
        Ok(bytes) if bytes.len() as u64 > MAX_BYTES => {
            log::debug!("skipping {}: longer than 1 MiB", path.display());
            None
        }
        Ok(bytes) => String::from_utf8(bytes)
            .inspect_err(|_| log::debug!("skipping {}: not UTF-8", path.display()))
            .ok(),
    }
}

#[cfg(test)]
mod tests;
