//! Reading the package manifests of a walked directory and of its direct children: what each
//! package is, and which other packages of the repository it uses.

use crate::tree::Tree;
use gander_manifest::{Dependency, Description, Locked, Manifest, NAMES, Package, Workspace};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::{DirEntry, WalkState};
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// The largest manifest read; a longer one is skipped whole.
const MAX_BYTES: u64 = 1024 * 1024;

/// The largest `uv.lock` read. Locks of large workspaces pass 1 MiB.
const MAX_LOCK_BYTES: u64 = 16 * 1024 * 1024;

/// Sets the package of `root`, the walked argument, and of each direct-child directory in
/// `tree`, and the packages each of them uses. Nothing is set when `root` cannot be resolved.
pub(crate) fn describe(root: &Path, tree: &mut Tree) {
    let root = match fs::canonicalize(root) {
        Ok(root) => root,
        Err(e) => {
            log::debug!("cannot resolve {}: {e}", root.display());
            return;
        }
    };
    let mut reader = Reader::new(&root);
    tree.describe_children(|name| reader.package(&root.join(name)));
    tree.link_children(|name| reader.uses(&root.join(name), &root));
    let base_name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let uses = reader.uses(&root, &root);
    tree.describe_root(reader.package(&root), base_name, uses);
}

/// Reads manifests, reading each workspace root and lock file at most once.
struct Reader {
    /// The directory no pnpm, npm, uv or Go lookup goes above: the nearest one at or above
    /// the argument holding `.git`, else the argument itself.
    boundary: PathBuf,
    /// Each directory asked about as a Cargo workspace root, with its workspace if it is one.
    workspaces: HashMap<PathBuf, Option<Workspace>>,
    /// Each pnpm or npm workspace root found, with its members by package name.
    npm_members: HashMap<PathBuf, HashMap<String, PathBuf>>,
    /// Each directory holding a `uv.lock` found, with its local packages.
    uv_locks: HashMap<PathBuf, Vec<Locked>>,
}

impl Reader {
    fn new(root: &Path) -> Self {
        let repository = root.ancestors().find(|dir| dir.join(".git").exists());
        Self {
            boundary: repository.unwrap_or(root).to_owned(),
            workspaces: HashMap::new(),
            npm_members: HashMap::new(),
            uv_locks: HashMap::new(),
        }
    }

    /// Returns the package of the first manifest in `dir`, in [`NAMES`] order, whose
    /// description is present or resolves through its workspace.
    fn package(&mut self, dir: &Path) -> Option<Package> {
        NAMES.iter().find_map(|file| {
            let manifest = parsed(dir, file)?;
            let description = match manifest.description? {
                Description::Text(text) => text,
                Description::Inherited => self.workspace(dir)?.1.description.clone()?,
            };
            Some(Package {
                name: manifest.name,
                description,
            })
        })
    }

    /// Returns the nearest Cargo workspace root at or above `dir`, as Cargo finds it: the first
    /// `Cargo.toml` with a `[workspace]` table.
    fn workspace<'a>(&mut self, dir: &'a Path) -> Option<(&'a Path, &Workspace)> {
        let root = dir.ancestors().find(|ancestor| {
            self.workspaces
                .entry(ancestor.to_path_buf())
                .or_insert_with(|| {
                    read(&ancestor.join("Cargo.toml"), MAX_BYTES)
                        .and_then(|text| gander_manifest::workspace(&text))
                })
                .is_some()
        })?;
        Some((root, self.workspaces.get(root)?.as_ref()?))
    }

    /// Returns the other packages of the repository that the manifests in `dir` list as normal
    /// dependencies, as paths relative to `root`, sorted with those outside `root` last.
    fn uses(&mut self, dir: &Path, root: &Path) -> Vec<PathBuf> {
        let mut found = BTreeSet::new();
        if let Some(manifest) = parsed(dir, "Cargo.toml") {
            self.cargo_uses(dir, &manifest, &mut found);
        }
        if let Some(manifest) = parsed(dir, "package.json") {
            self.npm_uses(dir, &manifest, &mut found);
        }
        if let Some(manifest) = parsed(dir, "go.mod") {
            self.go_uses(dir, &manifest, &mut found);
        }
        if dir.join("pyproject.toml").is_file() {
            self.uv_uses(dir, &mut found);
        }
        found.remove(dir);
        let mut uses: Vec<PathBuf> = found.iter().map(|target| relative(root, target)).collect();
        uses.sort_by(|a, b| (a.starts_with(".."), a).cmp(&(b.starts_with(".."), b)));
        uses
    }

    fn cargo_uses(&mut self, dir: &Path, manifest: &Manifest, found: &mut BTreeSet<PathBuf>) {
        let inherits = manifest
            .dependencies
            .iter()
            .any(|dependency| matches!(dependency, Dependency::Inherited(_)));
        let workspace = if inherits { self.workspace(dir) } else { None };
        for dependency in &manifest.dependencies {
            let target = match dependency {
                Dependency::Path(path) => Some(dir.join(path)),
                Dependency::Inherited(key) => workspace.and_then(|(root, workspace)| {
                    Some(root.join(workspace.dependencies.get(key)?))
                }),
                Dependency::Name(_) => None,
            };
            found.extend(target.map(|target| normalize(&target)));
        }
    }

    fn npm_uses(&mut self, dir: &Path, manifest: &Manifest, found: &mut BTreeSet<PathBuf>) {
        let by_name = manifest
            .dependencies
            .iter()
            .any(|dependency| matches!(dependency, Dependency::Name(_)));
        let root = if by_name {
            self.npm_workspace(dir)
        } else {
            None
        };
        let members = root.and_then(|root| self.npm_members.get(&root));
        for dependency in &manifest.dependencies {
            let target = match dependency {
                Dependency::Path(path) => Some(normalize(&dir.join(path)))
                    .filter(|target| target.join("package.json").is_file()),
                Dependency::Name(name) => members.and_then(|members| members.get(name)).cloned(),
                Dependency::Inherited(_) => None,
            };
            found.extend(target);
        }
    }

    /// Returns the root of the pnpm or npm workspace `dir` belongs to, the nearest directory at
    /// or above it holding a `pnpm-workspace.yaml` or a `package.json` that declares
    /// `workspaces`, and records its members by package name.
    fn npm_workspace(&mut self, dir: &Path) -> Option<PathBuf> {
        for ancestor in dir
            .ancestors()
            .take_while(|a| a.starts_with(&self.boundary))
        {
            if self.npm_members.contains_key(ancestor) {
                return Some(ancestor.to_owned());
            }
            let patterns = ["pnpm-workspace.yaml", "package.json"]
                .iter()
                .find_map(|file| {
                    let text = read(&ancestor.join(file), MAX_BYTES)?;
                    gander_manifest::workspace_patterns(file, &text)
                });
            let Some(patterns) = patterns else {
                continue;
            };
            let members: HashMap<String, PathBuf> = expand(ancestor, &patterns)
                .into_iter()
                .filter_map(|member| Some((parsed(&member, "package.json")?.name?, member)))
                .collect();
            self.npm_members.insert(ancestor.to_owned(), members);
            return Some(ancestor.to_owned());
        }
        None
    }

    /// Resolves each required module that lives in the repository where its path says: below
    /// the directory that the requiring module's path shares with it.
    // shortcut: a module whose directory does not mirror its path (beyond a trailing major
    // version) is not found; read `go.work` or walk for `go.mod` if real repositories need it.
    fn go_uses(&self, dir: &Path, manifest: &Manifest, found: &mut BTreeSet<PathBuf>) {
        let Some(module) = &manifest.name else {
            return;
        };
        let own: Vec<&str> = module.split('/').collect();
        for dependency in &manifest.dependencies {
            let Dependency::Name(required) = dependency else {
                continue;
            };
            let parts: Vec<&str> = required.split('/').collect();
            let shared = own.iter().zip(&parts).take_while(|(a, b)| a == b).count();
            let Some(base) = dir.ancestors().nth(own.len() - shared) else {
                continue;
            };
            if shared == 0 || !base.starts_with(&self.boundary) {
                continue;
            }
            let rest = &parts[shared..];
            let without_major = match rest.split_last() {
                Some((last, init)) if is_major_version(last) => Some(init),
                _ => None,
            };
            let target = [Some(rest), without_major]
                .into_iter()
                .flatten()
                .map(|rest| base.join(rest.join("/")))
                .find(|candidate| {
                    parsed(candidate, "go.mod").and_then(|m| m.name).as_ref() == Some(required)
                });
            if let Some(target) = target {
                found.insert(target);
            }
        }
    }

    /// Adds the local packages that the nearest `uv.lock` at or above `dir` records for the
    /// package in `dir`.
    fn uv_uses(&mut self, dir: &Path, found: &mut BTreeSet<PathBuf>) {
        let Some(lock_dir) = dir
            .ancestors()
            .take_while(|a| a.starts_with(&self.boundary))
            .find(|a| self.uv_locks.contains_key(*a) || a.join("uv.lock").is_file())
        else {
            return;
        };
        let locked = self.uv_locks.entry(lock_dir.to_owned()).or_insert_with(|| {
            read(&lock_dir.join("uv.lock"), MAX_LOCK_BYTES)
                .and_then(|text| gander_manifest::uv_lock(&text))
                .unwrap_or_default()
        });
        let dir_of = |package: &Locked| normalize(&lock_dir.join(&package.path));
        let Some(own) = locked.iter().find(|package| dir_of(package) == dir) else {
            return;
        };
        for name in &own.dependencies {
            if let Some(package) = locked.iter().find(|package| &package.name == name) {
                found.insert(dir_of(package));
            }
        }
    }
}

/// Returns the manifest named `file` in `dir`, when there is one gander can read.
pub(crate) fn parsed(dir: &Path, file: &str) -> Option<Manifest> {
    let path = dir.join(file);
    let text = read(&path, MAX_BYTES)?;
    let manifest = gander_manifest::parse(file, &text);
    if manifest.is_none() {
        log::debug!("ignoring {}: no package gander can read", path.display());
    }
    manifest
}

/// Returns the directories below `root` that `patterns` match, `!` marking an exclusion, and
/// that hold a `package.json`. Each pattern is walked only below its literal prefix and only
/// as deep as it can match, so `packages/*` costs one directory listing.
fn expand(root: &Path, patterns: &[String]) -> BTreeSet<PathBuf> {
    let clean = |pattern: &str| {
        let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
        pattern.to_owned()
    };
    let (excluded, included): (Vec<String>, Vec<String>) = patterns
        .iter()
        .map(|pattern| clean(pattern))
        .partition(|pattern| pattern.starts_with('!'));
    let exclude = glob_set(excluded.iter().map(|pattern| &pattern[1..]));
    let mut found = BTreeSet::new();
    for pattern in &included {
        let parts: Vec<&str> = pattern.split('/').collect();
        let literal = parts
            .iter()
            .take_while(|part| !part.contains(['*', '?', '[', '{']))
            .count();
        let base = root.join(parts[..literal].join("/"));
        let depth = (!pattern.contains("**")).then_some(parts.len() - literal);
        // pnpm lets a trailing `/**` match the directory itself; globset does not.
        let include = glob_set([pattern.as_str(), pattern.trim_end_matches("/**")]);
        found.extend(walk_members(root, &base, depth, &include, &exclude));
    }
    found
}

/// Returns the directories from `base` down, at most `depth` levels when given, whose path
/// relative to `root` `include` matches and `exclude` does not, and that hold a
/// `package.json`, skipping `node_modules`.
fn walk_members(
    root: &Path,
    base: &Path,
    depth: Option<usize>,
    include: &GlobSet,
    exclude: &GlobSet,
) -> Vec<PathBuf> {
    let found = Mutex::new(Vec::new());
    let is_member = |entry: &DirEntry| {
        entry.path().strip_prefix(root).is_ok_and(|path| {
            entry.file_type().is_some_and(|kind| kind.is_dir())
                && include.is_match(path)
                && !exclude.is_match(path)
                && !path.iter().any(|part| part == "node_modules")
                && entry.path().join("package.json").is_file()
        })
    };
    // The parallel walker is the one the directory walk already links; a sequential walk
    // would add its own copy of the walking code to the binary.
    let walk = ignore::WalkBuilder::new(base)
        .max_depth(depth)
        .build_parallel();
    walk.run(|| {
        Box::new(|entry| {
            if let Ok(entry) = entry
                && is_member(&entry)
                && let Ok(mut found) = found.lock()
            {
                found.push(normalize(entry.path()));
            }
            WalkState::Continue
        })
    });
    found.into_inner().unwrap_or_default()
}

/// Returns the set of `patterns`, `/` never matched by a wildcard, invalid ones left out.
fn glob_set<'a>(patterns: impl IntoIterator<Item = &'a str>) -> GlobSet {
    let mut set = GlobSetBuilder::new();
    for pattern in patterns {
        match GlobBuilder::new(pattern).literal_separator(true).build() {
            Ok(glob) => {
                set.add(glob);
            }
            Err(e) => log::debug!("ignoring workspace pattern {pattern}: {e}"),
        }
    }
    set.build().unwrap_or_else(|_| GlobSet::empty())
}

/// Returns whether a module path component is a major version suffix such as `v2`.
fn is_major_version(part: &str) -> bool {
    part.strip_prefix('v')
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Resolves `.` and `..` components without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Returns `target` as a path relative to `root`, climbing with `..` where it lies outside, or
/// `.` for `root` itself.
fn relative(root: &Path, target: &Path) -> PathBuf {
    let shared = root
        .components()
        .zip(target.components())
        .take_while(|(a, b)| a == b)
        .count();
    let up = root.components().count() - shared;
    let mut path: PathBuf = std::iter::repeat_n(Component::ParentDir, up).collect();
    path.extend(target.components().skip(shared));
    if path.as_os_str().is_empty() {
        path.push(".");
    }
    path
}

/// Returns the text of the file at `path`, or `None` when there is none, it cannot be read,
/// it is longer than `max_bytes`, or it is not UTF-8.
fn read(path: &Path, max_bytes: u64) -> Option<String> {
    let bytes = File::open(path).and_then(|file| {
        let mut bytes = Vec::new();
        file.take(max_bytes + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    });
    match bytes {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            log::debug!("cannot read {}: {e}", path.display());
            None
        }
        Ok(bytes) if bytes.len() as u64 > max_bytes => {
            log::debug!("skipping {}: longer than {max_bytes} bytes", path.display());
            None
        }
        Ok(bytes) => String::from_utf8(bytes)
            .inspect_err(|_| log::debug!("skipping {}: not UTF-8", path.display()))
            .ok(),
    }
}

#[cfg(test)]
mod tests;
