# gander

Summarize a file, directory or stream at a glance: line count, size, detected
format, and a sample of its contents. Every summary fits in a few lines, and
`gander` never prompts for input.

Named after "take a gander," English slang for a quick look.

```console
$ gander sales.csv
sales.csv · 48,213 lines · 3.1 MiB · CSV (comma-delimited, with header)
columns: date, customer, product, amount, status
first:   2026-01-02,Acme Corp,Bolt,12.50,paid
last:    2026-09-27,Beta LLC,Nut,3.10,pending
```

One call gives you what `wc`, `head`, `tail` and `file` tell you separately. In
a pipeline it counts what flows through, like `pv`, and also says what the data
is.

**Status:** early development. The interface may change before 1.0.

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

A directory prints totals for the tree, then one line per direct child,
subdirectories first, each group largest first:

```console
$ gander app
app/ · 8 files · 3,986 lines · 216 KiB
  src/        4 files · 3,470 lines · 174 KiB
  tests/      1 file · 430 lines · 21 KiB
  logo.png    18 KiB · binary
  README.md   64 lines · 3.0 KiB · # app
  Cargo.toml  22 lines · 1019 B · [package]
  … 5 hidden: target/  .env  .git/  +1
```

The walk skips hidden entries and anything matched by `.ignore` or `.gitignore`,
and does not follow symlinks. The `… N hidden` footer counts what was skipped;
name an entry to see it. A file with a NUL byte in its first 8 KiB is binary and
adds no lines.

`--glob PATTERN` (`.gitignore` syntax, repeatable, `!` excludes) counts only
matching files and lists where they are. `--top K` lists the K files with the
most lines anywhere in the tree, binary files last:

```console
$ gander web --glob '*.ts' --glob '!*.test.ts' --glob '!__tests__'
web/ · *.ts !*.test.ts !__tests__ · 4 files · 815 lines · 6.8 KiB
  src/server.ts     340 lines · 2.9 KiB · import http from 'node:http';
  src/lib/db.ts     260 lines · 2.2 KiB · export class Db {
  src/app.ts        120 lines · 995 B · import { start } from './server';
  src/lib/cache.ts  95 lines · 774 B · export const cache = new Map();
```

Past 20 matches, lines group by directory (`D/*` counts files directly in `D`).

`-s` prints only the header line of each summary, so counting several
directories, or the files a pattern matches, takes one call:

```console
$ gander -s crates/gander-tree crates/gander-render
crates/gander-tree/ · 10 files · 1,489 lines · 45 KiB
crates/gander-render/ · 6 files · 1,844 lines · 54 KiB
$ gander -s crates --glob '*.rs'
crates/ · *.rs · 51 files · 10,364 lines · 314 KiB
```

It keeps the `… N hidden` footer and refuses `--top` and `--json`.

### Pipelines

At the end of a pipeline, `gander` prints only the summary. Between stages, input
passes through to stdout byte for byte and the summary goes to stderr when input
ends:

```console
$ cat access.log | gander -L input | grep " 500 " | gander -L grep | wc -l
[input] 1,204,332 lines · 187 MiB
[grep] 0 lines
0
```

`-l` follows a long-running stream on stdin. On a terminal stderr one status line
is redrawn in place every second and erased before the final summary; elsewhere
`gander` prints a plain line every 5 seconds, only when input arrived since the
last one, so an idle `tail -f` adds nothing to a log. Status lines are cut to
`--width` (lower it for a narrow terminal) and do not count toward
`--max-output`. `-l` refuses file arguments, `--json` and `--if-empty`.

```console
$ tail -f app.log | gander -l | grep ERROR
[stdin] 18,402 lines · 2,310 lines/s · last: 2026-09-28T18:44:10 INFO request ok
```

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
- Colors and in-place updates appear only on a terminal. `NO_COLOR` turns colors
  off.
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

```console
$ gander --json notes.txt
{"schema":1,"source":"notes.txt","kind":"file","partial":false,"lines":2,"bytes":13,"format":null,"first":["buy milk"],"last":["call"]}
```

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

[`bench/`](bench/README.md) measures what the rules change for an agent (time, cost,
tokens, accuracy) on a pinned public repo, so you can reproduce the numbers, and how
often agents use `gander` in your own sessions.

## Roadmap

- Structural summaries: JSON keys and types, CSV column types, log time range.
- Transparent gzip and zstd decompression.
- Optional masking of obvious secrets in samples.
- A fast estimate mode for very large files.

## License

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at
your option.
