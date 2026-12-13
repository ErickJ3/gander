# Agent benchmark

Measures what `gander` changes for a coding agent: time, cost, tokens, tool calls and
answer accuracy, with and without the `gander init` rules. It does not measure CLI
speed.

## Run

Needs `claude` (Claude Code), a Rust toolchain, `git`, `python3` and network access.

```sh
bench/run.sh                          # 5 rounds
ROUNDS=1 bench/run.sh                 # smoke test
MODEL=claude-opus-5-5 bench/run.sh
BENCH_WORK=/var/tmp/gb bench/run.sh   # work dir, default /tmp/gander-bench
RULES=old.md,new.md bench/run.sh      # one more arm per rules file
HOOK=1 bench/run.sh                   # one more arm with the gander hooks
HOOK_LIGHT='-s .' bench/run.sh        # one more hook arm that starts from `gander -s .`
SYSTEM=bench/auto-mode.txt bench/run.sh  # append a file to every arm's system prompt
```

`cd bench && python3 -m unittest` checks how Bash commands are counted and when the hook
reminds.

Auth comes from `ANTHROPIC_API_KEY` or `CLAUDE_CODE_OAUTH_TOKEN` when set, else from
`~/.claude/.credentials.json`. On macOS the login lives in the keychain, so run
`claude setup-token` and export `CLAUDE_CODE_OAUTH_TOKEN`.

## What a run does

- Targets: each directory in `tasks/` is one target, a public stand-in for a large real
  repo. Its `target` file holds the repository URL and the full commit it is pinned to,
  then an optional `# tag` comment. Next to it sit the target's prompts, `<task>.txt`, and
  their facts, `<task>.expect`.
  - `rust-analyzer`: [rust-analyzer](https://github.com/rust-lang/rust-analyzer) at tag
    `2026-09-28`, about 700k lines of Rust.
  - `django`: [Django](https://github.com/django/django) at tag `6.1.4`, about 560k lines
    of Python in `django/`.
- Checkouts: each target is fetched once into `$BENCH_WORK/checkouts/<target>`, and again
  when that checkout is at another commit. If the pinned commit cannot be fetched, the run
  stops before any session starts. `$BENCH_WORK/checkout`, left by runs from before
  targets were directories, is no longer read and can be deleted.
- Tasks: every prompt of every target runs once per arm per round, in a fresh copy of
  that target's checkout. All sessions of a round start together, so the arms of a task
  see the same API load.
- Arms: `control` has no rules and no `gander` on `PATH`. `gander` gets a `gander`
  built from this checkout, and `gander init` adds the rules to the target's
  `CLAUDE.md`, the same way a user installs them. Each file in `RULES` adds an arm
  named after the file, without `.md`: it gets the same `gander`, and the file's text
  appended to the target's `CLAUDE.md`. The run directory keeps a copy of each file.
  Use it to compare rule wordings in one run. `HOOK=1` adds a `hook` arm: the `gander`
  arm plus `hook.py` as a Claude Code `SessionStart` hook and a `PreToolUse` hook on Bash,
  passed with `--settings` so the target tree stays the same as in the other arms. At
  session start the hook adds `gander .`'s output to the agent's context, so the agent can
  start from it instead of a round of `ls`, `du` and `find`. For a command `explore` would
  count, it adds a short reminder to use `gander` and lets the command run. A `cat` of a
  file up to 200 lines gets no reminder. The run in `results/2026-12-03-634197b.md` had
  the reminder only. `HOOK_LIGHT='<gander arguments>'` adds a `hook-light` arm that differs
  from `hook` only in the session-start context: the output of that `gander` call, for
  example `-s .` or `--max-output 2000 .`, instead of `gander .`. The hook reads the arguments
  from `GANDER_HOOK_START`, so the same file serves a real session.
- System prompt: `SYSTEM` appends a file to every arm's system prompt. Headless
  `claude -p` leaves out the paragraph interactive auto mode adds, which tells the agent
  to read files with `cat` and search with `find`. `auto-mode.txt` holds that paragraph,
  so `SYSTEM=bench/auto-mode.txt` recreates the conflict the rules face in real sessions.
- Agent: headless `claude -p`, tools limited to Bash, Read, Grep and Glob. The prompts
  ask it not to edit, build or run tests.

## Structure facts

Three tasks ask what a structure feature of `gander` would show, each in several parts so
that one `grep` or one script does not answer it:

- `deps` (rust-analyzer): follow normal dependencies across the workspace's manifests.
- `outline` (both targets): which definitions a file holds and their line ranges, in three
  files.
- `hubs` (both targets): which module of a crate or package the most other files import,
  then a question about that module's own outline.

Django has no `deps` task: it has one manifest and no workspace. Facts come from tools
independent of `gander`, at the pinned commit, so recompute them the same way for a new pin.
Each prompt defines what it counts, and asks only for ranks with a clear gap to the next.

- `rust-analyzer/deps`: from `cargo metadata --no-deps --format-version 1`, keep the
  dependencies with `"kind": null` whose name is a workspace member (optional and
  `target`-specific ones included), and walk that graph. Members of the `members` globs
  that `rust-analyzer` never reaches: `proc-macro-srv-cli`, `ungrammar`, `ungrammar2json`,
  `xtask`. Members that `ide-assists` reaches and that reach `test-utils`: `ide-db` and
  `test-fixture`. Members `rust-analyzer` reaches: 38 (37 without optional dependencies,
  which is why the prompt counts them).
- `rust-analyzer/outline` and the last part of `rust-analyzer/hubs`: `syn` with `full` and
  `proc-macro2`'s `span-locations`; an item starts at its `fn` or `impl` token and ends at
  the end of its span. Spans are compared over the top-level `Item`s of the file, or over
  the `ImplItem::Fn`s of one `impl`.
- `rust-analyzer/hubs`: with `syn`, the `mod` items of `src/lib.rs` are the top-level
  modules; for every `.rs` file under `src/`, visit each `ItemUse`, take the identifier
  right after `crate::` in every branch of its tree, and count the file once per module,
  skipping the module's own `<name>.rs` and `<name>/`. `ide-completion`: `context` 42,
  `item` 18, `tests` 17. `hir-def`: `nameres` 17, `hir` 14. Counting every `crate::` path
  instead of only `use` items keeps both leaders. A line `grep` does not: rustfmt splits
  grouped imports over several lines, and `grep` then ranks `tests` first in `ide-completion`.
  In `context.rs` the largest item is the `impl` at 530-743 (214 lines), just ahead of the
  one at 746-948 (203 lines). The fact for 530 matches only when 530 comes before 746, so
  an answer that names the runner-up first fails it.
- `django/outline` and the last parts of `django/hubs`: CPython `ast` (3.11 or later, for
  `except*`); a definition spans its `FunctionDef` or `ClassDef`'s `lineno` to `end_lineno`,
  over the module's top-level body or one class body.
- `django/hubs`: with CPython `ast`, every `Import` and `ImportFrom` anywhere in each file
  of `django/db/models/`, relative imports resolved against the file's package,
  `from pkg import name` counted for `pkg` and also for `pkg.name` when that is a module,
  each file once, self-imports dropped, parent packages of a dotted name not counted.
  `expressions` 25, `fields` 22, then a tie at 15. Counting parent packages too puts the
  `django.db.models` package first, so the prompt rules them out.
  A `grep` for the module names in import lines gives 25 and 17, so the prompt asks for
  the first count only.

## Isolation

Each run gets a fresh copy of the target and a clean environment: `env -i`, with `HOME`
and `CLAUDE_CONFIG_DIR` inside the work dir. No user `CLAUDE.md`, settings, hooks,
plugins, MCP servers, shell profile or global git excludes reach the agent. The only hook
is the `hook` arm's own. Every arm runs with `--include-hook-events`, so its `.jsonl`
shows what the hook returned.

Claude Code also loads `CLAUDE.md` from every ancestor of its working directory, so the
work dir has to sit outside any directory that has one. `run.sh` refuses to start
otherwise.

## Reading the output

`stats.py` prints median values per task and arm, and each arm's delta against
`control`, as a Markdown table, one group of rows per `<target>/<task>`. To summarize
an earlier run again, pass its directory:
`python3 bench/stats.py /tmp/gander-bench/runs/<stamp>`.
A run directory holds `meta.txt`, with one `target:` line per target, and one directory
per target with a `<task>-<arm>-<round>.jsonl` and `.err` per session, for example
`rust-analyzer/overview-gander-1.jsonl`. Run directories from before targets were
directories hold their logs at the top level; summarize them with `stats.py` from a commit
before that change.

- `input`: input tokens, cache reads and writes included.
- `tool_kb`: tool output fed back to the model.
- `shell`: uses of `ls`, `find`, `wc`, `tree`, `du`, `cat`, `head` and `tail` in Bash
  commands.
- `gander`: Bash commands that run `gander`.
- `misuse`: `gander` piped into `head` or `tail`, which cuts its already capped output.
- `explore`: `ls`, `find`, `tree`, `du`, `wc`, `file` and `cat` run as commands, the
  tools the rules replace. A pipe sink such as `| wc -l` and a heredoc do not count.
- `facts`: how many regexes from `tasks/<target>/<task>.expect` the final answer
  matches. They hold for the pinned commit. This is a coarse accuracy check, so read the
  answers (the `result` event in each `.jsonl`) for the real one.

Results move with the Claude Code version and the model, both recorded in `meta.txt`.
Compare arms within one run first.

## Recorded baselines

`results/` holds recorded runs as `<YYYY-MM-DD>-<gander rev>.md`: the command, the run's
`meta.txt` and the `stats.py` table. A later run compares with a baseline only when the
Claude Code version, model, targets, tasks and arm settings (`RULES`, `HOOK`, `HOOK_LIGHT`, `SYSTEM`)
all match its `meta.txt`. Even then rounds are noisy, so a run's own `gander vs control`
delta stays the main signal; the baseline shows whether the `gander` arm's numbers moved.

## Real sessions

`python3 bench/adherence.py` counts the same `shell`, `gander`, `misuse` and `explore`
over your own Claude Code transcripts in `~/.claude/projects`, subagents included, from
30 days ago (`--since YYYY-MM-DD` to start on another day, for example the day the rules
were installed). It also counts `cat` reading a file, the part of `explore` that is not
listing. It shows whether agents follow the rules outside the bench. It reads local files
only and prints counts, never transcript content.
