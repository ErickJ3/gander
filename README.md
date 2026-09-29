# gander

Summarize a file or stream at a glance: line count, size, detected format, and a
sample of its contents. Every summary fits in a few lines, and `gander` never
prompts for input.

Named after "take a gander," English slang for a quick look.

```console
$ gander sales.csv
sales.csv · 48,213 lines · 3.1 MiB · CSV (comma-delimited, with header)
columns: date, customer, product, amount, status
first:   2026-01-02,Acme Corp,Bolt,12.50,paid
last:    2026-09-27,Beta LLC,Nut,3.10,pending
```

**Status:** early development. The interface may change before 1.0.

## Compared to other tools

`wc`, `head`, `tail` and `file` each answer one question. `gander` answers all
four in one short summary, and it knows a bit about formats: it lists CSV columns
and recognizes common log types.

In a pipeline, `pv` shows how fast data is moving. `gander` shows that too, plus
what the data actually is, and passes it along unchanged.

## Installation

```sh
cargo install --git https://github.com/ErickJ3/gander
```

This installs the `gander` binary.

## Usage

### Files

Inspect one or more files. Summaries go to stdout.

```sh
gander access.log
gander data/*.json
```

### Directories

A directory argument prints totals for the whole tree, then one line per direct
child: subdirectories with their own totals, files with their line count, size
and first non-blank line.

```console
$ gander app
app/ · 8 files · 3,986 lines · 216 KiB
  src/        4 files · 3,470 lines · 174 KiB
  tests/      1 file · 430 lines · 21 KiB
  logo.png    18 KiB · binary
  README.md   64 lines · 3.0 KiB · # app
  Cargo.toml  22 lines · 1019 B · [package]
```

Subdirectories come first, then files, each group largest first. The walk skips
hidden entries and anything matched by `.ignore`, or by `.gitignore` inside a git
repository, so build output like `target/` stays out of the totals. Symlinks,
FIFOs and devices inside the tree are neither followed nor counted. A directory
you name is always walked, even when it is ignored, hidden or a symlink.

When the walk skipped any hidden or ignored entry anywhere in the tree, the
summary ends with a footer that counts them and names the skipped direct
children:

```console
$ gander app
app/ · 8 files · 3,986 lines · 216 KiB
  ...
  … 5 hidden: target/  .env  .git/  +1
```

N counts the whole tree. Names without a leading `.` come first, since those
are hidden only by an ignore rule, then dotfiles, each group in byte order, with
a `/` on directories. Names are kept whole: those that don't fit in `--width`
are left out, and `+K` counts every entry not named, nested ones included. When
no direct child was skipped, the footer is `… N hidden below`. Ignored means
matched by `.ignore`, `.gitignore`, `.git/info/exclude` or the global git
excludes file. A skipped directory counts as one entry, and nothing below it is
counted. Symlinks, FIFOs and devices are not counted.

A file with a NUL byte in its first 8 KiB is binary: its line shows only its size,
and it adds no lines to the totals. Entries that can't be read are left out of
the totals and marked `unreadable`. `-n` doesn't apply to directories, and
`--if-empty` prints a directory only when its total size is 0.

#### Finding files

`--glob PATTERN` counts only the files the patterns select, and lists where they
are. Patterns use `.gitignore` syntax, relative to the directory argument: a
pattern with no `/` (except a trailing one) matches a name at any depth, one with
a `/` is anchored to the argument, `**` crosses directories, and a trailing `/`
matches only directories. `--glob` repeats. A leading `!` excludes, and when
several patterns match, the last one decides. Quote patterns so the shell leaves
them alone:

```console
$ gander web --glob '*.ts' --glob '!*.test.ts' --glob '!__tests__'
web/ · *.ts !*.test.ts !__tests__ · 4 files · 815 lines · 6.8 KiB
  src/server.ts     340 lines · 2.9 KiB · import http from 'node:http';
  src/lib/db.ts     260 lines · 2.2 KiB · export class Db {
  src/app.ts        120 lines · 995 B · import { start } from './server';
  src/lib/cache.ts  95 lines · 774 B · export const cache = new Map();
```

A file is selected when no directory above it is excluded, and either a pattern
includes it or no pattern matches it and a directory above it is included (or
only `!` patterns were given). The header shows the patterns, and its totals
cover the selected files only. Selection comes after the walk rules: a hidden or
ignored file stays skipped whatever the patterns say. Files the patterns leave
out are never read, and they are not hidden entries, so the footer doesn't change.

With 20 or fewer files selected, each gets a line named by its path, largest
first. With more, lines group them by directory: grouping starts from the direct
subdirectories, and the largest group is split into its own subdirectories as
long as the result stays within 20 lines. A `D/*` line counts the selected files
directly in `D`, and `*` those directly in the argument:

```console
$ gander src --glob '*.rs'
src/ · *.rs · 30 files · 5,844 lines · 176 KiB
  *             18 files · 3,298 lines · 101 KiB
  render/*      2 files · 864 lines · 25 KiB
  detect/       5 files · 725 lines · 23 KiB
  render/json/  1 file · 275 lines · 8.3 KiB
  tree/         1 file · 224 lines · 6.6 KiB
  query/        1 file · 189 lines · 5.3 KiB
  passthrough/  1 file · 138 lines · 3.9 KiB
  init/         1 file · 131 lines · 3.2 KiB
```

`--top K` lists the K largest files anywhere in the tree instead, by size, with
or without `--glob`. The header stays the same, so its file count says how many
files the ranking was taken from:

```console
$ gander web --top 3
web/ · 7 files · 1,245 lines · 10 KiB
  src/server.ts       340 lines · 2.9 KiB · import http from 'node:http';
  src/lib/db.ts       260 lines · 2.2 KiB · export class Db {
  src/server.test.ts  210 lines · 1.8 KiB · import { test } from 'vitest';
```

Both options apply only to directory arguments; files, `-` and passthrough ignore
them. An empty or invalid pattern, or `--top 0`, exits 2. `--width`,
`--max-output`, the hidden footer and `--if-empty` (on the selected totals) work
as for any directory summary. A selected file that can't be read gets no file line; it
counts in the header's `unreadable` suffix, and in its group.

### End of a pipeline

When input is piped in and stdout is a terminal, `gander` prints only the summary,
so it's safe to use on large outputs:

```console
$ curl -s https://api.example.com/orders | gander
stdin · 1 line · 842 KiB · JSON
first: {"orders":[{"id":1,"customer":"Acme Corp","items":[{"product":"Bolt","qty":40,"price":12.50},{"prod…
```

### Between pipeline stages

Put `gander` between stages to see how much data makes it through each one.
Input passes through to stdout byte for byte, and the summary goes to stderr
when that stage's input ends. Since end-of-input flows down the pipeline,
summaries normally appear in pipeline order:

```console
$ cat access.log | gander -L input | grep " 500 " | gander -L grep | wc -l
[input] 1,204,332 lines · 187 MiB
[grep] 0 lines
0
```

Without `-L`, summaries are labeled `[stdin]`, so label each instance when a
pipeline has more than one.

Use `-l` to follow a long-running stream:

```console
$ tail -f app.log | gander -l | grep ERROR
[stdin] 18,402 lines · 2,310 lines/s · last: 2026-09-28T18:44:10 INFO request ok
```

When stderr is a terminal, the line updates in place. Otherwise `gander` prints a
new plain line every 5 seconds, with no control characters.

### Which mode runs

| Invocation                                      | stdout               | stderr  |
|-------------------------------------------------|----------------------|---------|
| `gander FILE...` (files or directories)         | summaries            |         |
| `cmd \| gander` (stdout is a terminal)          | summary              |         |
| `cmd \| gander \| ...` or `cmd \| gander > out` | input, byte for byte | summary |
| `cmd \| gander -`                               | summary              |         |

`-` treats stdin like a file argument, so `gander` prints the summary and doesn't
pass the input through. `-o FILE` writes the summary to FILE instead.

### When downstream stops early

If the next stage stops reading early (`head`, `grep -m`), `gander` stops reading
too, marks its summary as partial, and exits 0:

```console
$ yes | gander | head -1
y
[stdin] ≥ 32,768 lines · partial: downstream closed early
```

### Agent instructions

`gander init` writes a block of rules that make coding agents use `gander` into an
agent instructions file. It never prompts and never reads stdin.

```sh
gander init            # ./CLAUDE.md
gander init --agents   # ./AGENTS.md
gander init -g         # ~/.claude/CLAUDE.md
gander init --print    # stdout only, no file is read or written
```

The block sits between a `<!-- gander:start -->` line and a `<!-- gander:end -->`
line. A missing file is created holding just the block. A file without the
markers keeps every byte and gets the block appended after one blank line. A file
with one start marker followed by one end marker gets the text between them
replaced, and everything outside them kept, so running `gander init` again after
an upgrade refreshes the rules. A file whose content would not change is not
written. Parent directories are not created: `-g` needs `~/.claude/` to exist.

Any other arrangement of the markers (one without the other, the end before the
start, either one twice) leaves the file untouched and exits 1:

```text
gander: CLAUDE.md: malformed gander block, expected one <!-- gander:start --> followed by one <!-- gander:end -->
```

Writes go through a temporary file and a rename, so the file holds either its old
or its new content. A symbolic link is followed and kept, and permission bits are
kept.

Each run prints one line, `PATH: ACTION`, where ACTION is `created`, `added`
(block appended), `updated` (block replaced), or `unchanged`:

```console
$ gander init
CLAUDE.md: created
$ gander init
CLAUDE.md: unchanged
```

`init` is a subcommand only as the first argument. To summarize a file named
`init`, write `gander ./init`.

## Options

```text
-L, --label <NAME>    Label this instance's summary in a pipeline
-n <N>                Sample N lines from the start and end [default: 1]
-l, --live            Update the summary while input is still arriving
    --json            Print the summary as JSON
    --width <N>       Cut sample and column lines to N characters [default: 120]
    --max-output <N>  Stop after N bytes of summaries; 0 means no limit [default: 16384]
    --no-detect       Skip format detection
    --if-empty        Print a summary only if the input is empty
-o <FILE>             Write the summary to FILE
    --glob <PATTERN>  In directories, count only files matching PATTERN; `!` excludes, repeatable
    --top <K>         In directories, list the K largest files
-h, --help            Print help
-V, --version         Print version
```

`gander init` takes at most one of:

```text
    --agents  Write ./AGENTS.md instead
-g, --global  Write ~/.claude/CLAUDE.md instead
    --print   Print the rules block to stdout and write no file
```

## Output

Sizes use binary units (KiB, MiB, GiB). A line ends at `\n`, and a `\r` right
before it counts as part of the line ending. A final line without a trailing
newline still counts, so `gander` can report one more line than `wc -l`.

Output stays bounded whatever the input. Sample lines, column lists and directory
child lines are cut to `--width` (`… +380 more`), binary input never prints raw
bytes, and once summaries reach `--max-output` bytes `gander` stops and reports
how many inputs it skipped. A directory summary cut short by the limit ends with
`… +N more (--max-output)`. The `… N hidden` footer follows it and
is always written, even when it goes over the limit, which then stops the run.
`gander` uses colors and in-place updates only on a terminal. Set `NO_COLOR` to
turn colors off.

Counting lines means reading the whole input, so on very large files `gander`
runs at roughly disk speed, like `wc -l`. Format detection and the first sample
read only the first few KiB, and for regular files the last sample is read by
seeking to the end. A directory summary reads every file it counts, which costs
the same as `wc -l` over the tree; ignored build output is skipped.

### JSON

`--json` prints one object per input, one per line, wherever the text summary would go:

```console
$ gander --json notes.txt
{"schema":1,"source":"notes.txt","kind":"file","partial":false,"lines":2,"bytes":13,"format":null,"first":["buy milk"],"last":["call"]}
$ gander --json sales.csv
{"schema":1,"source":"sales.csv","kind":"file","partial":false,"lines":48213,"bytes":3251034,"format":"csv","delimiter":",","header":true,"columns":["date","customer","product","amount","status"],"first":["2026-01-02,Acme Corp,Bolt,12.50,paid"],"last":["2026-09-27,Beta LLC,Nut,3.10,pending"]}
```

`format` is the id from the [format table](#format-detection), `null` for plain text, and
always `null` with `--no-detect` and between pipeline stages. For CSV and TSV only,
`delimiter` (one character, `"\t"` for TSV), `header` and `columns` follow it; `columns` holds
the header's names, each cut to `--width`, or is `[]` without a header. A binary object keeps
`lines` and has empty `first` and `last`.

A directory gets one object with the tree totals, `hidden` counting the hidden or ignored
entries, and one child per direct child, whose `kind` is `directory`, `file`, `binary` or
`unreadable`. `hint` is `null` for a file with no non-blank line:

```console
$ gander --json src
{"schema":1,"source":"src","kind":"directory","partial":false,"files":3,"lines":120,"bytes":3900,"unreadable":0,"hidden":1,"children":[{"name":"render","kind":"directory","files":1,"lines":60,"bytes":2000,"unreadable":0},{"name":"main.rs","kind":"file","lines":60,"bytes":1800,"hint":"//! Command-line entry point."},{"name":"logo.png","kind":"binary","bytes":100}]}
```

With `--glob`, a `glob` key holding the patterns follows `kind`, and the totals cover the
selected files. With `--glob` or `--top`, a `view` key follows `hidden`: `files` or `groups`,
matching the text body, and `children` holds one object per text line instead of one per
direct child. A file line has the `file` or `binary` shape, named by its relative path; a group
line has the `directory` shape, named by its path, or `"kind":"direct"` for a `D/*` or `*` line:

```console
$ gander --json web --glob '*.ts' --glob '!*.test.ts' --glob '!__tests__' --top 1
{"schema":1,"source":"web","kind":"directory","glob":["*.ts","!*.test.ts","!__tests__"],"partial":false,"files":4,"lines":815,"bytes":6979,"unreadable":0,"hidden":0,"view":"files","children":[{"name":"src/server.ts","kind":"file","lines":340,"bytes":2971,"hint":"import http from 'node:http';"}]}
```

Between pipeline stages the object goes to stderr, or to `-o FILE`, when input ends. It has
the file shape, and `-n` and `--width` shape its samples. When the downstream reader closed
early, `partial` is `true` and `lines` and `bytes` are lower bounds:

```console
$ yes | gander --json | head -1
y
{"schema":1,"source":"stdin","kind":"file","partial":true,"lines":32768,"bytes":65536,"format":null,"first":["y"],"last":["y"]}
```

Samples and hints are cut to `--width`, bytes that are not UTF-8 become `�`, and every control
character is written as a `\uXXXX` escape, so the only raw control byte is the `\n` ending each
line. Each object is admitted against `--max-output` whole. A directory that does not fit keeps
the children that do, followed by `"more":N`. Objects that do not fit are replaced by one line
counting them:

```console
{"schema":1,"skipped":2}
```

Errors stay plain text on stderr, and exit statuses are the same as without `--json`.

The `schema` number goes up only on breaking changes. Minor releases may add fields but never
remove or rename them, or change the type a field holds.

## Exit status

With file or directory arguments, `gander` exits 1 if any of them, or any entry
inside a directory, can't be read (everything else is still summarized). Reading stdin, it exits 0 unless reading the input, passing it
through to stdout, or writing the summary fails. A closed stdout isn't an error, so `gander` never changes a
pipeline's exit status, including under `set -o pipefail`.

`gander init` exits 0 on success, 1 when the target can't be read or written, its
markers are malformed, or `-g` finds no home directory, and 2 for a usage error,
such as two target flags or an extra argument. The target is unchanged whenever
it exits non-zero.

## Debugging

Set `GANDER_LOG` to see why `gander` did what it did: which mode it picked, each
input it read, every entry inside a directory it could not read, entries skipped
or ignored, and summaries cut by `--max-output`. The value is a level, `off`,
`error`, `warn`, `info`, `debug` or `trace`, in any case; unset or empty means
`off`. Log lines go to stderr, even with `-o`, one per event:

```console
$ printf 'a\n' | GANDER_LOG=debug gander -
gander: debug: gander_cli: mode summarize: stdin is not a terminal, stdout is not a terminal
gander: debug: gander_cli::summarize: stdin: reading as a file
stdin · 1 line · 2 B
first: a
```

The form is `gander: LEVEL: TARGET: MESSAGE`, where TARGET is the part of
`gander`, or of a library it uses, that wrote the line. Control characters are
escaped. Any other value prints one warning, `gander: invalid GANDER_LOG value
"VALUE", expected off, error, warn, info, debug or trace`, and leaves logging
off; nothing else changes, exit status included.

Logging never changes stdout, the summary, or the exit status, but log lines are
not bounded by `--max-output` (`trace` on a large tree is long), and their text
is not a stable interface. Scripts that parse stderr should leave `GANDER_LOG`
unset.

## Format detection

File and stdin summaries name the input's format at the end of the header line.
`gander` recognizes these, trying them in this order and taking the first that
matches:

| Format                           | Label                                | JSON `format` |
|----------------------------------|--------------------------------------|---------------|
| binary                           | `binary`                             | `binary`      |
| JSON Lines                       | `JSON Lines`                         | `jsonl`       |
| JSON                             | `JSON`                               | `json`        |
| XML (not HTML)                   | `XML`                                | `xml`         |
| Apache/Nginx access log          | `access log`                         | `access-log`  |
| syslog (BSD, RFC 3339, RFC 5424) | `syslog`                             | `syslog`      |
| logfmt                           | `logfmt`                             | `logfmt`      |
| YAML                             | `YAML`                               | `yaml`        |
| CSV                              | `CSV (comma-delimited, with header)` | `csv`         |
| TSV                              | `TSV (with header)`                  | `tsv`         |
| columnar (`ps`, `df`, `ls -l`)   | `columnar`                           | `columnar`    |

Anything else is plain text, which gets no label, so source code and prose look
as they would without detection:

```console
$ gander events.jsonl notes.txt
events.jsonl · 5 lines · 451 B · JSON Lines
first: {"ts":"2026-09-29T10:00:01Z","level":"info","event":"start","pid":812}
last:  {"ts":"2026-09-29T10:00:05Z","level":"info","event":"stop","pid":812}
notes.txt · 2 lines · 13 B
first: buy milk
last:  call
```

Detection reads only the first 8 KiB of the input, after a UTF-8 byte order mark,
and ignores the line the 8 KiB cut, so it stays cheap on large inputs and runs
even with `-n 0`. Line rules, such as those for logs, need every non-blank line in
those 8 KiB to match, so a log with a stack trace near its start gets no label.

CSV candidates are comma, semicolon and pipe (`CSV (semicolon-delimited, no
header)`), and tab makes TSV. Quoted fields may hold the delimiter, `""` and
newlines. Row 1 is a header when its fields are non-empty, distinct and not
numbers. With a header, a `columns:` line lists the column names and the samples
start at row 2; the line count still includes row 1. Names are kept whole while
they fit `--width`, and the rest are counted:

```console
$ gander --width 30 wide.csv
wide.csv · 2 lines · 332 B · CSV (comma-delimited, with header)
columns: c1, c2, c3 … +47 more
first:   1,2,3,4,5,6,7,8,9,10,11,12,13…
```

A file or stream with a NUL byte in its first 8 KiB is binary. Its summary is
one line with no line count and no samples, whatever `-n` is:

```console
$ gander logo.png
logo.png · 18 KiB · binary
```

`--no-detect` skips detection: no label, no `columns:` line, and samples chosen as
for plain text, with binary bytes escaped. Summaries between pipeline stages and
directory summaries never detect a format, with or without it.

## Using with AI agents

`gander` suits coding agents. Its output is short plain text with a size cap, so
an agent can check a file without `cat`-ing the whole thing into its context or
making separate calls to `head`, `wc` and `tail`. It doesn't need a terminal
either.

Agents won't know `gander` exists unless you tell them. Run `gander init` in a
project (or `gander init --agents`, or `gander init -g` for every project) to add
the rules to the agent's instructions file, and run it again to refresh them. For
any other instructions file, paste the output of `gander init --print`.

The rules are worded as requirements (use `gander` to explore, not `ls`, `find`,
`tree`, `wc`, `du` or `file`; run `gander` on a file before reading it, then read
only the part you need), because a soft hint did not change what agents did.
They also teach the agent to read the output whole: never pipe `gander` into
`head` or `tail`, since its output is already capped and the small files come
last; rerun with `--max-output 0` when a listing ends in `+N more (--max-output)`,
and raise `--width` when a line is cut; the `N hidden` footer counts hidden and
ignored entries, not a cut listing, and naming a hidden entry shows it. To count
and locate files by pattern, or find the largest ones, they point the agent to
`--glob` and `--top` instead of `find` and `wc`.

For agents, prefer the plain text output over `--json`: it's shorter, and models
read it fine. Keep `--json` for scripts.

Samples are real lines from your data. If a file may contain secrets, remember
that whatever `gander` prints is sent to the model provider along with the rest
of the conversation.

## Roadmap

- Structural summaries: keys and types for JSON and JSON Lines, column types for
  CSV/TSV, time range for logs.
- Transparent decompression of gzip and zstd.
- Optional masking of obvious secrets (API keys, tokens) in samples.
- A fast estimate mode for very large files.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
