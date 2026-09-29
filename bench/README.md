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
```

Auth comes from `ANTHROPIC_API_KEY` or `CLAUDE_CODE_OAUTH_TOKEN` when set, else from
`~/.claude/.credentials.json`. On macOS the login lives in the keychain, so run
`claude setup-token` and export `CLAUDE_CODE_OAUTH_TOKEN`.

## What a run does

- Target: [rust-analyzer](https://github.com/rust-lang/rust-analyzer) pinned to tag
  `2026-09-28`, about 700k lines. It is a public stand-in for a large real repo.
- Tasks: each `tasks/*.txt` prompt runs once per arm per round. Both arms of a task
  start together, so they see the same API load.
- Arms: `control` has no rules and no `gander` on `PATH`. `gander` gets a `gander`
  built from this checkout, and `gander init` adds the rules to the target's
  `CLAUDE.md`, the same way a user installs them.
- Agent: headless `claude -p`, tools limited to Bash, Read, Grep and Glob. The prompts
  ask it not to edit, build or run tests.

## Isolation

Each run gets a fresh copy of the target and a clean environment: `env -i`, with `HOME`
and `CLAUDE_CONFIG_DIR` inside the work dir. No user `CLAUDE.md`, settings, hooks,
plugins, MCP servers, shell profile or global git excludes reach the agent.

Claude Code also loads `CLAUDE.md` from every ancestor of its working directory, so the
work dir has to sit outside any directory that has one. `run.sh` refuses to start
otherwise.

## Reading the output

`stats.py` prints median values per task and arm, and the gander vs control delta, as a
Markdown table. To summarize an earlier run again, pass its directory:
`python3 bench/stats.py /tmp/gander-bench/runs/<stamp>`.

- `input`: input tokens, cache reads and writes included.
- `tool_kb`: tool output fed back to the model.
- `shell`: uses of `ls`, `find`, `wc`, `tree`, `du`, `cat`, `head` and `tail` in Bash
  commands.
- `facts`: how many regexes from `tasks/<task>.expect` the final answer matches. They
  hold for the pinned commit. This is a coarse accuracy check, so read the answers
  (the `result` event in each `.jsonl`) for the real one.

Results move with the Claude Code version and the model, both recorded in `meta.txt`.
Compare arms within one run, not across runs.
