<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo.png">
    <img alt="gander" src="assets/logo-light.png" width="420">
  </picture>
</p>

<p align="center">Summarize a file, directory or stream at a glance.</p>

`gander` prints a file's line count, size, detected format and a sample of its
contents in a few lines, and it never prompts for input. The name comes from
"take a gander," English slang for a quick look.

<img alt="gander sales.csv: 48,213 lines, 1.8 MiB, CSV with a header, its columns, and the first and last rows" src="assets/summary.png" width="656">

One call gives you what `wc`, `head`, `tail` and `file` tell you separately. In
a pipeline it counts what flows through, like `pv`, and also says what the data
is.

`gander` is in early development, and the interface may change before 1.0.

## Installation

```sh
cargo install --git https://github.com/ErickJ3/gander
```

From a local checkout:

```sh
cargo install --path crates/gander-cli --locked
```

## Usage

### Files and directories

```sh
gander access.log data/*.json
```

A source file whose generated-file marker or module doc is not on line 1, such
as a doc below a license header, gets a `doc:` line after `first:` with that
line's number and text (`doc:   4: //! Walks the tree.`), and a `doc` field in
`--json`.

A Rust, Python, Go or JS/TS file ends with an outline: one row per top-level
definition, then methods indented under their class, `impl` or trait, each with
its `START-END` lines ready for `sed -n 'START,ENDp'`:

```
$ gander crates/gander-tree/src/walk.rs
crates/gander-tree/src/walk.rs · 217 lines · 7.6 KiB
first: //! Walking a directory argument and reading each file it counts.
last:  }
outline: 10 top-level definitions
  18-23    pub struct Walked
  40-97    pub fn walk(root: &Path, query: &Query) -> io::Result<Walked>
  …
  172-186  impl Walked
  175-185    fn fail(&mut self, root: &Path, path: &Path, source: io::Error)
```

A row shows the definition's own line, with a signature that spans lines joined
into one, cut to `--width`. Over 30 rows, methods collapse into a count on their
container (`class QuerySet · 117 methods`), then private definitions drop out (a
Rust `impl` stays), then the list ends in `… +N more`; the `outline:` line then
ends in `(--max-output)`, and `--max-output 0` lists every definition. The
outline comes from indentation as formatters leave it, so code that is not
formatted may miss definitions or end them early. It is the first thing dropped
when a summary would exceed `--max-output`.

A directory prints totals for the tree, then one line per direct child,
subdirectories first, each group largest first:

<img alt="gander on a directory: totals for the tree, one line per child, and a footer counting hidden entries" src="assets/directory.png" width="772">

A file's line ends with the line that best says what the file is. In Rust,
Python, JS/TS, Go and shell that is a generated-file marker, else the module
doc, else the first line of code past imports, license headers and directives;
in Markdown the first `# ` heading or line of prose, in HTML the `<title>`. Any
other file shows its first non-blank line.

A subdirectory's line ends with what its own package manifest says it is: the
`description` of its `Cargo.toml`, `pyproject.toml` or `package.json`, the first
of them that has one, with Cargo's `description.workspace = true` read from the
workspace root. The package name comes first (`NAME: description`) only when it
differs from the directory name. A subdirectory with no description counts the
directories below it that hold a manifest (`crates/ … · 8 packages`). The
directory argument's own description is an `about:` line under the header.
Only a description's first line is shown, cut to `--width` like any line; a
manifest that cannot be read or parsed adds nothing.

A package that lists other packages of the repository as normal dependencies
gets a `→` line under its row, naming them as paths relative to the listed
directory (`→ base-db hir-def ../xtask`); the argument's own goes under its
`about:` line. Cargo reads `path` dependencies and `workspace = true` entries
whose workspace entry has a `path`; pnpm and npm workspaces resolve
`dependencies`, `optionalDependencies` and `peerDependencies` by member name, or
by a `file:` or `link:` path; uv reads the package's dependencies from
`uv.lock`; Go modules resolve direct `require` lines to the module in the
repository whose directory matches the path (`replace` is never read). Dev and
build dependencies are left out. Names that do not fit `--width` are counted as
`+N`. When the listing does not fit `--max-output` with these lines, every `→`
line is dropped before any row.

The walk skips hidden entries and anything matched by `.ignore` or `.gitignore`,
and does not follow symlinks. The `… N hidden` footer counts what was skipped;
name an entry to see it. A file with a NUL byte in its first 8 KiB is binary and
adds no lines.

`--glob PATTERN` (`.gitignore` syntax, repeatable, `!` excludes) counts only
matching files and lists where they are. `--top K` lists the K files with the
most lines anywhere in the tree, binary files last:

<img alt="gander crates with --glob '*.rs' and --glob '!tests': 39 matching files grouped by directory" src="assets/glob.png" width="581">

Past 20 matches, lines group by directory (`D/*` counts files directly in `D`).

`--by fan-in` ranks files instead by how many other files in the tree import
them, `--top K` of them or 20 without it. `← N` counts each importing file once,
tests included, leaving out the module's own files: `x/` for a Rust `x.rs`, and
the directory of a `lib.rs`, `main.rs`, `mod.rs`, `__init__.py` or JS/TS `index`
file. Files nothing else imports are left out. Go imports name packages, so a Go
row is a directory with the totals of the files directly in it:

```text
$ gander crates/ide-completion/src --top 4 --by fan-in        (rust-analyzer)
crates/ide-completion/src/ · 65 files · 40,860 lines · 1.0 MiB
  context.rs  ← 42 · 1,028 lines · 34 KiB · //! See [`CompletionContext`] structure.
  item.rs     ← 18 · 898 lines · 32 KiB · //! See `CompletionItem` structure.
  tests.rs    ← 18 · 389 lines · 12 KiB · //! Tests and test utilities for completions.
  render.rs   ← 5 · 4,662 lines · 136 KiB · //! `render` module provides utilities for rendering co…
```

Imports are read by line from each file's first MiB, in the same read that
counts it, and resolved by path alone: Rust `use` and `mod` through `crate::`,
`self::`, `super::` and workspace crate names, to the longest module path that
is a file, else the crate root; JS/TS relative specifiers with extension and
`index` probing, bare ones under the nearest `package.json` directory or its
`src/`, and workspace package names; Python dotted names to modules and package
`__init__.py` files, `from m import n` counting `m` and also `m.n` when that is a
module; Go import paths under a `go.mod` module to its directory. Package names
come from the manifests in and above the directory, up to the repository root.
Aliases such as `tsconfig.json` `paths` are not read.

`-s` prints only the header line of each summary, so counting several
directories, or the files a pattern matches, takes one call:

<img alt="gander -s on two directories and on a glob, one totals line each" src="assets/totals.png" width="514">

It keeps the `… N hidden` footer and refuses `--top`, `--by` and `--json`.

### Pipelines

At the end of a pipeline, `gander` prints only the summary. Between stages, input
passes through to stdout byte for byte and the summary goes to stderr when input
ends:

<img alt="A pipeline with two labeled gander stages: [input] 400,000 lines, [grep] 0 lines" src="assets/pipeline.png" width="681">

`-l` follows a long-running stream on stdin. On a terminal stderr one status line
is redrawn in place every second and erased before the final summary; elsewhere
`gander` prints a plain line every 5 seconds, only when input arrived since the
last one, so an idle `tail -f` adds nothing to a log. Status lines are cut to
`--width` (lower it for a narrow terminal) and do not count toward
`--max-output`. `-l` refuses file arguments, `--json` and `--if-empty`.

<img alt="tail -f piped through gander -l: a status line with the line count, rate and last line" src="assets/live.png" width="731">

If downstream stops reading early (`head`, `grep -m`), `gander` stops too, marks
the summary partial and exits 0, so a pipeline's status never changes, even
under `set -o pipefail`.

| Invocation                                      | stdout               | stderr  |
|-------------------------------------------------|----------------------|---------|
| `gander FILE...` (files or directories)         | summaries            |         |
| `cmd \| gander` (stdout is a terminal)          | summary              |         |
| `cmd \| gander \| ...` or `cmd \| gander > out` | input, byte for byte | summary |
| `cmd \| gander -`                               | summary              |         |

`-o FILE` writes the summary to FILE instead.

## Options

```text
-L, --label <NAME>    Label this instance's summary in a pipeline
-n <N>                Sample N lines from the start and end [default: 1]
-l, --live            Update the summary while input is still arriving
-s, --totals          Print only the header line of each summary
    --json            Print the summary as JSON
    --width <N>       Cut sample and column lines to N characters [default: 120]
    --max-output <N>  Stop after N bytes of summaries; 0 means no limit [default: 16384]
    --no-detect       Skip format detection
    --if-empty        Print a summary only if the input is empty
-o <FILE>             Write the summary to FILE
    --glob <PATTERN>  In directories, count only files matching PATTERN; `!` excludes, repeatable
    --top <K>         In directories, list the K files with the most lines
    --by <ORDER>      In directories, rank files by lines or by fan-in, the other files importing each [default: lines] [possible values: lines, fan-in]
-h, --help            Print help
-V, --version         Print version
```

## Output

- Output stays bounded: lines are cut to `--width` (`… +380 more`), binary is
  never printed raw, and past `--max-output` bytes `gander` stops and says what
  it skipped (`… +N more (--max-output)`).
- A line ends at `\n`, `\r\n` counts as one ending, and an unterminated last
  line still counts, so `gander` can report one more line than `wc -l`.
- Sizes use binary units (KiB, MiB, GiB).
- In-place updates appear only on a terminal.
- Counting reads the whole input (disk speed, like `wc -l`); detection and the
  first sample read only the first few KiB.

### Formats

File and stdin summaries name the format, detected from the first 8 KiB:
binary, JSON Lines, JSON, XML, access log, syslog, logfmt, YAML, CSV, TSV,
columnar (`ps`, `df`). Plain text gets no label. CSV and TSV with a header add a
`columns:` line. `--no-detect` turns detection off.

### JSON

`--json` prints one object per input per line, with the same fields as the text
summary:

<img alt="gander --json notes.txt printing one JSON object" src="assets/json.png" width="731">

In a directory object, a file's `hint` is the line its text row ends with,
chosen as above, so it is not always line 1. With `--by fan-in` every child adds
`importers`, its `← N`, and a Go package is a `directory` child.
A directory child adds `description` and `package` (the manifest's name, when
it has one) when its row shows a description, or `packages` when it shows a
count; the directory object adds `description` and `package` for its `about:`
line. Both add `uses`, every path of their `→` line, uncut; when the object does
not fit `--max-output` with them, every `uses` is dropped before any child.
Absent values are left out.
A file object adds `outline` when the text shows one: `definitions` (top-level
count), `view` (`all`, `top` with methods collapsed, or `public`), `entries`
with `line`, `end`, `depth`, `text` and `methods` for a collapsed container,
`private` for the definitions `public` left out, and `more` for rows cut.

`schema` goes up only on breaking changes. Minor releases may add fields, never
remove, rename or retype them.

## Exit status

- `0` on success, and when downstream closed stdout early.
- `1` when a file, a directory entry or stdin can't be read, or the summary
  can't be written. Everything readable is still summarized.
- `2` for a usage error.

Set `GANDER_LOG=debug` (or `trace`, `info`, ...) to log to stderr why `gander`
did what it did. Log text is not a stable interface.

## Using with AI agents

`gander` output is short plain text with a size cap, so an agent can check a file
without `cat`-ing it into context. Agents won't use it unless told to:

```sh
gander init            # add rules to ./CLAUDE.md
gander init --agents   # ./AGENTS.md
gander init -g         # ~/.claude/CLAUDE.md
gander init --print    # print the rules only
```

The rules sit between `<!-- gander:start -->` and `<!-- gander:end -->`, and
rerunning `gander init` refreshes them in place. Prefer plain text over `--json`
for agents. Samples are real lines from your data, so whatever `gander` prints
goes to the model provider.

[`bench/`](bench/README.md) measures what the rules change for an agent (time,
cost, tokens and accuracy) on a pinned public repo, so you can reproduce the
numbers. It also counts how often agents use `gander` in your own sessions.

## Roadmap

- Structural summaries: JSON keys and types, CSV column types, log time range.
- Transparent gzip and zstd decompression.
- Optional masking of obvious secrets in samples.
- A fast estimate mode for very large files.

## License

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at
your option.
