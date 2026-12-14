//! Fan-in ranking: the files, or Go packages, that the most other files of a walked directory
//! import.
//!
//! Imports are read by the walk, from the same read that counts each file, so ranking reads no
//! source file twice; only manifests are read again, for package names. Resolution probes
//! paths and never looks at symbols:
//!
//! - Rust: `crate::`, `self::`, `super::`, a child module and a workspace crate's name lead
//!   to the longest module prefix that is a file, else to the crate root; `mod x;` to `x`'s
//!   file.
//! - JS/TS: a relative specifier, with extension and `index` probing; a bare one under the
//!   nearest `package.json` directory or its `src/`, then by package name.
//! - Python: a dotted name to its `.py` or package `__init__.py`, the package chain read from
//!   `__init__.py` files; `from m import n` imports `m`, and `m.n` when that is a module.
//! - Go: an import path under a `go.mod` module to its directory, so Go ranks directories.
//!
//! Paths are compared relative to the repository root (the nearest ancestor holding `.git`,
//! else the argument), so manifests and Python packages above the argument still name what
//! lies inside it. Only targets inside the argument are ranked.

use crate::listing::{Body, Child, ChildKind, Totals};
use crate::manifest;
use crate::query::slash;
use crate::tree::set_hint;
use gander_code::{Import, Language};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::Path;

const SCRIPT_EXTENSIONS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// The manifests that name a package imports can refer to.
const MANIFESTS: [&str; 3] = ["Cargo.toml", "package.json", "go.mod"];

/// Every file of a walked directory with what it imports, ranked by fan-in once the walk ends.
#[derive(Debug)]
pub(crate) struct Hubs {
    top: usize,
    files: Vec<Source>,
    /// The rows, once [`Hubs::rank`] has run.
    ranked: Vec<Child>,
}

#[derive(Debug)]
struct Source {
    /// The path relative to the argument, `/` separated.
    name: OsString,
    kind: ChildKind,
    imports: Vec<Import>,
}

impl Hubs {
    /// Returns an empty ranking that keeps the `top` most imported files.
    pub(crate) fn new(top: usize) -> Self {
        Self {
            top,
            files: Vec::new(),
            ranked: Vec::new(),
        }
    }

    /// Adds the file at `path`, relative to the argument, whose first bytes are `head`.
    pub(crate) fn record(
        &mut self,
        path: &Path,
        mut kind: ChildKind,
        head: &[u8],
        imports: Vec<Import>,
    ) {
        set_hint(&mut kind, path, head);
        self.files.push(Source {
            name: slash(path),
            kind,
            imports,
        });
    }

    /// Resolves every import against the files of `root`, the walked argument, and keeps the
    /// `top` targets the most distinct files import. Nothing is ranked when `root` cannot be
    /// resolved.
    pub(crate) fn rank(&mut self, root: &Path) {
        let root = match fs::canonicalize(root) {
            Ok(root) => root,
            Err(e) => {
                log::debug!("cannot resolve {}: {e}", root.display());
                return;
            }
        };
        let anchor = root
            .ancestors()
            .find(|dir| dir.join(".git").exists())
            .unwrap_or(&root);
        let prefix = root
            .strip_prefix(anchor)
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .replace('\\', "/");
        let keys: Vec<String> = self
            .files
            .iter()
            .map(|file| join(&prefix, &file.name.to_string_lossy()))
            .collect();
        let resolver = Resolver::new(anchor, &prefix, &keys);

        let mut importers: HashMap<&str, u64> = HashMap::new();
        for (file, key) in self.files.iter().zip(&keys) {
            let mut targets = resolver.resolve(key, &file.imports);
            targets.sort_unstable();
            targets.dedup();
            let own_package = key.ends_with(".go").then(|| parent(key));
            let others = targets.into_iter().filter(|&target| {
                target != key && Some(target) != own_package && !in_own_module(key, target)
            });
            for target in others {
                *importers.entry(target).or_default() += 1;
            }
        }

        let by_key: HashMap<&str, &Source> =
            keys.iter().map(String::as_str).zip(&self.files).collect();
        let mut rows: Vec<Child> = importers
            .into_iter()
            .map(|(target, n)| {
                let (name, kind) = by_key.get(target).map_or_else(
                    || package(target, &prefix, &keys, &self.files),
                    |file| (file.name.clone(), file.kind.clone()),
                );
                Child {
                    name,
                    kind,
                    importers: Some(n),
                }
            })
            .collect();
        rows.sort_by(|a, b| {
            (b.importers, b.kind.lines())
                .cmp(&(a.importers, a.kind.lines()))
                .then_with(|| a.name.cmp(&b.name))
        });
        rows.truncate(self.top);
        self.ranked = rows;
    }

    /// Returns the ranked rows, most imported first.
    pub(crate) fn into_body(self) -> Body {
        Body::Files(self.ranked)
    }
}

/// What the files of one walk, and the manifests above it, say each import names.
struct Resolver<'a> {
    /// Every walked file, relative to the anchor.
    files: HashSet<&'a str>,
    /// Every directory holding a walked file.
    dirs: HashSet<&'a str>,
    /// Directories holding a Rust crate's `Cargo.toml`.
    crate_dirs: HashSet<String>,
    /// Rust crate directories by crate name, `-` read as `_`.
    crates: HashMap<String, String>,
    /// Directories holding a `package.json`.
    package_dirs: HashSet<String>,
    /// npm package directories by package name.
    packages: HashMap<String, String>,
    /// Go module paths with their directories.
    modules: Vec<(String, String)>,
    /// Python modules by dotted name, with every file that has that name.
    python: HashMap<String, Vec<&'a str>>,
}

impl<'a> Resolver<'a> {
    fn new(anchor: &Path, prefix: &str, keys: &'a [String]) -> Self {
        let mut resolver = Self {
            files: keys.iter().map(String::as_str).collect(),
            dirs: keys.iter().map(|key| parent(key)).collect(),
            crate_dirs: HashSet::new(),
            crates: HashMap::new(),
            package_dirs: HashSet::new(),
            packages: HashMap::new(),
            modules: Vec::new(),
            python: HashMap::new(),
        };
        let above: Vec<&str> = ancestors(prefix).skip(1).collect();

        let mut manifests: Vec<(&str, &str)> = keys
            .iter()
            .filter_map(|key| {
                let (dir, file) = key.rsplit_once('/').unwrap_or(("", key));
                MANIFESTS.contains(&file).then_some((dir, file))
            })
            .collect();
        // The nearest manifest above the argument names the package the argument lies in;
        // farther ones name packages outside it, which nothing ranked can be.
        for file in MANIFESTS {
            if let Some(dir) = above
                .iter()
                .find(|dir| anchor.join(dir).join(file).is_file())
            {
                manifests.push((dir, file));
            }
        }
        for (dir, file) in manifests {
            if file == "package.json" {
                resolver.package_dirs.insert(dir.to_owned());
            }
            let Some(name) = manifest::parsed(&anchor.join(dir), file).and_then(|m| m.name) else {
                continue;
            };
            match file {
                "Cargo.toml" => {
                    resolver.crate_dirs.insert(dir.to_owned());
                    resolver
                        .crates
                        .insert(name.replace('-', "_"), dir.to_owned());
                }
                "package.json" => {
                    resolver.packages.insert(name, dir.to_owned());
                }
                _ => resolver.modules.push((name, dir.to_owned())),
            }
        }

        let packages_above: HashSet<&str> = above
            .iter()
            .copied()
            .take_while(|dir| anchor.join(dir).join("__init__.py").is_file())
            .collect();
        for key in keys {
            let Some(stem) = key.strip_suffix(".py").or_else(|| key.strip_suffix(".pyi")) else {
                continue;
            };
            let is_package = |dir: &str| {
                packages_above.contains(dir) || resolver.file(&join(dir, "__init__.py")).is_some()
            };
            let name = python_name(stem, is_package);
            resolver.python.entry(name).or_default().push(key);
        }
        resolver
    }

    /// Returns the walked file named `candidate`.
    fn file(&self, candidate: &str) -> Option<&'a str> {
        self.files.get(candidate).copied()
    }

    /// Returns the files, or Go package directories, that `imports`, read from the file
    /// `source`, name, as keys of the walk.
    fn resolve(&self, source: &str, imports: &[Import]) -> Vec<&'a str> {
        let ext = source.rsplit_once('.').map_or("", |x| x.1);
        let language = Language::from_extension(ext);
        let (src, here) = match language {
            Some(Language::Rust) => self.rust_module(source),
            _ => (String::new(), Vec::new()),
        };
        let mut found = Vec::new();
        for import in imports {
            match (language, import) {
                (Some(Language::Rust), Import::Path(path)) => {
                    found.extend(self.rust_path(&src, here.clone(), path));
                }
                (Some(Language::Rust), Import::Module(name)) => {
                    let mut module = here.clone();
                    module.push(name);
                    found.extend(self.rust_file(&src, &module));
                }
                (Some(Language::Python), Import::Path(name)) => {
                    found.extend(self.python_module(source, name));
                }
                (Some(Language::Python), Import::From { module, name }) => {
                    found.extend(self.python_from(source, module, name));
                }
                (Some(Language::Go), Import::Path(path)) => found.extend(self.go(path)),
                (Some(Language::Script), Import::Path(spec)) => {
                    found.extend(self.script(source, spec));
                }
                _ => {}
            }
        }
        found
    }

    /// Returns the source directory of the crate holding `file` and `file`'s module path in
    /// it; a file outside a crate's `src/` is its own directory's root module.
    fn rust_module<'k>(&self, file: &'k str) -> (String, Vec<&'k str>) {
        let src = ancestors(parent(file))
            .find(|dir| self.crate_dirs.contains(*dir))
            .map(|dir| join(dir, "src"));
        let Some(module) = src
            .as_deref()
            .and_then(|src| file.strip_prefix(src)?.strip_prefix('/'))
        else {
            return (parent(file).to_owned(), Vec::new());
        };
        let mut module: Vec<&str> = module.trim_end_matches(".rs").split('/').collect();
        if matches!(module.last(), Some(&("lib" | "main" | "mod"))) {
            module.pop();
        }
        (src.unwrap_or_default(), module)
    }

    /// Returns the file of module `module` under `src`, exactly.
    fn rust_file(&self, src: &str, module: &[&str]) -> Option<&'a str> {
        let mut base = String::from(src);
        for part in module {
            if !base.is_empty() {
                base.push('/');
            }
            base.push_str(part);
        }
        self.module_file(&mut base)
    }

    /// Returns the file of the module whose path under the source directory is `base`:
    /// `base.rs` or `base/mod.rs`. `base` comes back unchanged.
    fn module_file(&self, base: &mut String) -> Option<&'a str> {
        let len = base.len();
        let found = [".rs", "/mod.rs"].into_iter().find_map(|end| {
            base.truncate(len);
            base.push_str(end);
            self.file(base)
        });
        base.truncate(len);
        found
    }

    /// Returns the file of the longest prefix of `module` that is a file under `src`, else
    /// the crate root.
    fn rust_probe(&self, src: &str, module: &[&str]) -> Option<&'a str> {
        let mut base = String::from(src);
        let mut ends = Vec::with_capacity(module.len());
        for part in module {
            if !base.is_empty() {
                base.push('/');
            }
            base.push_str(part);
            ends.push(base.len());
        }
        ends.iter()
            .rev()
            .find_map(|&end| {
                base.truncate(end);
                self.module_file(&mut base)
            })
            .or_else(|| self.file(&join(src, "lib.rs")))
            .or_else(|| self.file(&join(src, "main.rs")))
    }

    /// Returns the file the `use` path `path` names, read in module `module` of the crate
    /// whose source directory is `src`.
    fn rust_path<'p>(&self, src: &str, mut module: Vec<&'p str>, path: &'p str) -> Option<&'a str> {
        let segments: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
        let (&head, rest) = segments.split_first()?;
        match head {
            "crate" => self.rust_probe(src, rest),
            "self" | "super" => {
                let steps = segments
                    .iter()
                    .take_while(|step| matches!(**step, "self" | "super"))
                    .count();
                let ups = segments[..steps].iter().filter(|step| **step == "super");
                module.truncate(module.len().saturating_sub(ups.count()));
                module.extend(&segments[steps..]);
                self.rust_probe(src, &module)
            }
            _ if self.crates.contains_key(head) => {
                self.rust_probe(&join(&self.crates[head], "src"), rest)
            }
            _ => {
                module.push(head);
                self.rust_file(src, &module)?;
                module.extend(rest);
                self.rust_probe(src, &module)
            }
        }
    }

    fn python_module(&self, source: &str, name: &str) -> Option<&'a str> {
        // Two files can claim a name, as in two top-level trees; the nearest one wins.
        let common = |file: &str| {
            file.bytes()
                .zip(source.bytes())
                .take_while(|(a, b)| a == b)
                .count()
        };
        self.python
            .get(name)?
            .iter()
            .copied()
            .max_by_key(|file| common(file))
    }

    fn python_from(&self, source: &str, module: &str, name: &str) -> Vec<&'a str> {
        let names = (name != "*").then_some(name);
        let dots = module.len() - module.trim_start_matches('.').len();
        if dots == 0 {
            let submodule =
                names.and_then(|name| self.python_module(source, &format!("{module}.{name}")));
            return self
                .python_module(source, module)
                .into_iter()
                .chain(submodule)
                .collect();
        }
        let mut base = parent(source);
        for _ in 1..dots {
            base = parent(base);
        }
        let package = join(base, &module[dots..].replace('.', "/"));
        let submodule = names.and_then(|name| self.python_file(&join(&package, name), false));
        self.python_file(&package, dots == module.len())
            .into_iter()
            .chain(submodule)
            .collect()
    }

    /// Returns the module file at `path`: `path.py`, unless `package_only`, or its
    /// `__init__.py`.
    fn python_file(&self, path: &str, package_only: bool) -> Option<&'a str> {
        let module = || {
            self.file(&format!("{path}.py"))
                .or_else(|| self.file(&format!("{path}.pyi")))
        };
        (!package_only)
            .then(module)
            .flatten()
            .or_else(|| self.file(&join(path, "__init__.py")))
    }

    fn go(&self, path: &str) -> Option<&'a str> {
        let (name, dir) = self
            .modules
            .iter()
            .filter(|(name, _)| {
                path.strip_prefix(name.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .max_by_key(|(name, _)| name.len())?;
        let target = join(dir, path[name.len()..].trim_start_matches('/'));
        self.dirs.get(target.as_str()).copied()
    }

    fn script(&self, source: &str, spec: &str) -> Option<&'a str> {
        let spec = spec.split('?').next().unwrap_or_default();
        if spec.starts_with('.') {
            return self.script_file(&normalize(&join(parent(source), spec)));
        }
        let nearest = ancestors(parent(source))
            .find(|dir| self.package_dirs.contains(*dir))
            .unwrap_or("");
        let bare = spec
            .strip_prefix("@/")
            .or_else(|| spec.strip_prefix("~/"))
            .unwrap_or(spec);
        let under_package = self
            .script_file(&join(nearest, bare))
            .or_else(|| self.script_file(&join(nearest, &join("src", bare))));
        let alias =
            spec.starts_with("@/") || spec.starts_with("~/") || spec.starts_with(['#', '/']);
        if under_package.is_some() || alias {
            return under_package;
        }

        let scoped = spec.starts_with('@');
        let name_end = spec
            .match_indices('/')
            .nth(usize::from(scoped))
            .map_or(spec.len(), |(i, _)| i);
        let dir = self.packages.get(&spec[..name_end])?;
        let sub = spec[name_end..].trim_start_matches('/');
        self.script_file(&join(dir, sub))
            .or_else(|| self.script_file(&join(dir, &join("src", sub))))
            .or_else(|| self.script_file(&join(dir, "src/index")))
    }

    /// Returns the file a JS/TS specifier resolved to `base` names: `base` itself, a
    /// TypeScript source for a `.js` name, `base` with an extension, or its `index`.
    fn script_file(&self, base: &str) -> Option<&'a str> {
        let (stem, ext) = base.rsplit_once('.').unwrap_or((base, ""));
        let swaps: &[&str] = match ext {
            "js" => &["ts", "tsx"],
            "mjs" => &["mts"],
            "cjs" => &["cts"],
            "jsx" => &["tsx"],
            _ => &[],
        };
        self.file(base)
            .or_else(|| {
                swaps
                    .iter()
                    .find_map(|ext| self.file(&format!("{stem}.{ext}")))
            })
            .or_else(|| {
                SCRIPT_EXTENSIONS
                    .iter()
                    .find_map(|ext| self.file(&format!("{base}.{ext}")))
            })
            .or_else(|| self.file(&format!("{base}.d.ts")))
            .or_else(|| {
                SCRIPT_EXTENSIONS
                    .iter()
                    .find_map(|ext| self.file(&join(base, &format!("index.{ext}"))))
            })
    }
}

/// Returns whether `source` lies in the module `target` heads, whose own files never count
/// toward it: a Rust `x.rs` heads `x/`, and a `lib.rs`, `main.rs`, `mod.rs`, Python
/// `__init__.py` or JS/TS `index` file heads its own directory.
fn in_own_module(source: &str, target: &str) -> bool {
    let (dir, file) = target.rsplit_once('/').unwrap_or(("", target));
    let below = match file.rsplit_once('.') {
        Some(("lib" | "main" | "mod", "rs") | ("__init__", "py" | "pyi")) => "",
        Some(("index", ext)) if SCRIPT_EXTENSIONS.contains(&ext) => "",
        Some((stem, "rs")) => stem,
        _ => return false,
    };
    let in_dir = if dir.is_empty() {
        Some(source)
    } else {
        source
            .strip_prefix(dir)
            .and_then(|rest| rest.strip_prefix('/'))
    };
    in_dir.is_some_and(|rest| {
        below.is_empty() || rest.strip_prefix(below).is_some_and(|r| r.starts_with('/'))
    })
}

/// Returns the dotted module name of the Python file `stem`, without its extension: its own
/// name behind every enclosing directory `is_package` accepts, `__init__` left out.
fn python_name(stem: &str, is_package: impl Fn(&str) -> bool) -> String {
    let parts: Vec<&str> = stem.split('/').collect();
    let mut top = parts.len() - 1;
    while top > 0 && is_package(&parts[..top].join("/")) {
        top -= 1;
    }
    let mut module = &parts[top..];
    if module.last() == Some(&"__init__") {
        module = &module[..module.len() - 1];
    }
    module.join(".")
}

/// Returns the name and the kind of the row of the Go package directory `dir`, a key under
/// the argument's `prefix`.
fn package(dir: &str, prefix: &str, keys: &[String], files: &[Source]) -> (OsString, ChildKind) {
    let kind = ChildKind::Dir {
        totals: direct_totals(dir, keys, files),
        purpose: None,
        uses: Vec::new(),
    };
    let name = dir[prefix.len()..].trim_start_matches('/');
    let name = if name.is_empty() { "." } else { name };
    (name.into(), kind)
}

/// Returns the totals of the walked files directly in `dir`.
fn direct_totals(dir: &str, keys: &[String], files: &[Source]) -> Totals {
    let mut totals = Totals::default();
    for (key, file) in keys.iter().zip(files) {
        if parent(key) == dir {
            totals += Totals {
                files: 1,
                lines: file.kind.lines(),
                bytes: file.kind.bytes(),
                unreadable: 0,
            };
        }
    }
    totals
}

/// Returns `dir` and every directory above it, the empty top last.
fn ancestors(dir: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(dir), |dir| (!dir.is_empty()).then(|| parent(dir)))
}

/// Returns the directory part of a `/` separated path, empty at the top.
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |x| x.0)
}

/// Joins two `/` separated paths, either of which may be empty.
fn join(dir: &str, rest: &str) -> String {
    match (dir.is_empty(), rest.is_empty()) {
        (true, _) => rest.to_owned(),
        (_, true) => dir.to_owned(),
        _ => format!("{dir}/{rest}"),
    }
}

/// Removes `.` parts and the part before each `..`; a `..` above the top is kept.
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests;
