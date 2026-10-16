#!/usr/bin/env bash
# Runs every task in tasks/ with and without the gander rules, plus one arm per RULES file and
# a hook arm with HOOK=1, ROUNDS times, then prints the summary. README.md explains what is
# isolated and why.
set -eo pipefail

bench=$(cd "$(dirname "$0")" && pwd)
repo=$(dirname "$bench")
rounds=${ROUNDS:-5}
model=${MODEL:-claude-sonnet-5-5}
target_url=https://github.com/rust-lang/rust-analyzer
target_rev=03fcb77246f2568adb0e9b2fa60d19c6cc1686f4 # tag 2026-09-28, tasks/*.expect match it
work=${BENCH_WORK:-/tmp/gander-bench}
hook=${HOOK:-0}

if [[ -n $SYSTEM && ! -f $SYSTEM ]]; then
  echo "SYSTEM: $SYSTEM is not a file" >&2
  exit 1
fi

mkdir -p "$work"
work=$(cd "$work" && pwd -P)

rules=()
arms=" control gander "
if [[ $hook == 1 ]]; then arms+="hook "; fi
IFS=, read -ra rule_files <<< "${RULES:-}"
for f in "${rule_files[@]}"; do
  if [[ ! -f $f ]]; then
    echo "RULES: $f is not a file" >&2
    exit 1
  fi
  arm=$(basename "$f" .md)
  if [[ $arms == *" $arm "* ]]; then
    echo "RULES: $f would share the $arm arm's name, rename it" >&2
    exit 1
  fi
  arms+="$arm "
  rules+=("$(cd "$(dirname "$f")" && pwd)/$(basename "$f")")
done

# Claude Code loads CLAUDE.md from every ancestor of its cwd, whatever HOME says.
d=$work
while :; do
  for f in CLAUDE.md CLAUDE.local.md .claude/CLAUDE.md; do
    if [[ -e $d/$f ]]; then
      echo "$d/$f would leak into every run, set BENCH_WORK outside $d" >&2
      exit 1
    fi
  done
  [[ $d == / ]] && break
  d=$(dirname "$d")
done

home=$work/home
mkdir -p "$home/.claude" "$work/sandbox"
env_keep=()
for v in ANTHROPIC_API_KEY CLAUDE_CODE_OAUTH_TOKEN ANTHROPIC_BASE_URL HTTPS_PROXY HTTP_PROXY NO_PROXY; do
  if [[ -n ${!v} ]]; then env_keep+=("$v=${!v}"); fi
done
if [[ -z $ANTHROPIC_API_KEY$CLAUDE_CODE_OAUTH_TOKEN ]]; then
  cred=${CLAUDE_CONFIG_DIR:-$HOME/.claude}/.credentials.json
  if [[ ! -f $cred ]]; then
    echo "no credentials: set ANTHROPIC_API_KEY, or CLAUDE_CODE_OAUTH_TOKEN from 'claude setup-token'" >&2
    exit 1
  fi
  ln -sfn "$cred" "$home/.claude/.credentials.json"
fi

claude=$(command -v claude)
python=$(command -v python3)
shell=$(command -v bash)
timeout=()
if command -v timeout > /dev/null; then timeout=(timeout 1800); fi

cargo install --quiet --locked --force --path "$repo/crates/gander-cli" --root "$work"

# The control arm must not find a gander the user installed.
clean_path=
IFS=: read -ra dirs <<< "$PATH"
for d in "${dirs[@]}"; do
  if [[ ! -x $d/gander ]]; then clean_path=${clean_path:+$clean_path:}$d; fi
done

src=$work/checkout
if [[ $(git -C "$src" rev-parse HEAD 2> /dev/null) != "$target_rev" ]]; then
  rm -rf "$src"
  git init -q "$src"
  git -C "$src" fetch -q --depth 1 "$target_url" "$target_rev"
  git -C "$src" checkout -q FETCH_HEAD
fi

out=$work/runs/$(date +%Y%m%d-%H%M%S)
mkdir -p "$out"
# Each arm reads the copy, so editing a rules file mid-run changes nothing and the run keeps
# the wording it measured.
for i in "${!rules[@]}"; do
  cp "${rules[$i]}" "$out/"
  rules[$i]=$out/$(basename "${rules[$i]}")
done
cat > "$out/meta.txt" << EOF
date: $(date -u +%FT%TZ)
claude: $("$claude" --version)
model: $model
gander: $(git -C "$repo" describe --always --dirty)
target: $target_url @ $target_rev
rounds: $rounds
rules: ${rules[*]##*/}
hook: $hook
system: ${SYSTEM##*/}
EOF

system=()
if [[ -n $SYSTEM ]]; then
  cp "$SYSTEM" "$out/system.txt"
  system=(--append-system-prompt-file "$out/system.txt")
fi
# Passed with --settings, not as .claude/ in the target, so every arm sees the same tree.
if [[ $hook == 1 ]]; then
  cp "$bench/hook.py" "$bench/stats.py" "$out/"
  "$python" -c 'import json, shlex, sys
command = shlex.join(sys.argv[1:])
hook = {"matcher": "Bash", "hooks": [{"type": "command", "command": command}]}
print(json.dumps({"hooks": {"PreToolUse": [hook]}}))' "$python" "$out/hook.py" > "$out/hook-settings.json"
fi

run() {
  local task=$1 arm=$2 round=$3 rules=$4
  local name=$task-$arm-$round
  local dir=$work/sandbox/$name path=$clean_path settings=()
  rm -rf "$dir"
  cp -a "$src" "$dir"
  if [[ $arm != control ]]; then path=$work/bin:$path; fi
  if [[ -n $rules ]]; then
    cat "$rules" >> "$dir/CLAUDE.md"
  elif [[ $arm == gander || $arm == hook ]]; then
    (cd "$dir" && "$work/bin/gander" init > /dev/null)
  fi
  if [[ $arm == hook ]]; then settings=(--settings "$out/hook-settings.json"); fi
  (cd "$dir" && env -i "${env_keep[@]}" HOME="$home" CLAUDE_CONFIG_DIR="$home/.claude" \
    PATH="$path" SHELL="$shell" LANG=C.UTF-8 TERM=dumb CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 \
    "${timeout[@]}" "$claude" -p "$(cat "$bench/tasks/$task.txt")" --model "$model" \
    "${system[@]}" "${settings[@]}" --include-hook-events \
    --output-format stream-json --verbose --no-session-persistence --strict-mcp-config \
    --tools Bash,Read,Grep,Glob --allowedTools Bash,Read,Grep,Glob \
    < /dev/null > "$out/$name.jsonl" 2> "$out/$name.err") ||
    echo "$name failed, see $out/$name.err" >&2
  rm -rf "$dir"
}

# All arms of a task start together so they see the same API load.
for round in $(seq "$rounds"); do
  for f in "$bench"/tasks/*.txt; do
    task=$(basename "$f" .txt)
    run "$task" control "$round" &
    run "$task" gander "$round" &
    if [[ $hook == 1 ]]; then run "$task" hook "$round" & fi
    for r in "${rules[@]}"; do
      run "$task" "$(basename "$r" .md)" "$round" "$r" &
    done
  done
  wait
  echo "round $round/$rounds done" >&2
done

python3 "$bench/stats.py" "$out"
