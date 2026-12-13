#!/usr/bin/env bash
# Runs every task of every target in tasks/ with and without the gander rules, plus one arm
# per RULES file, a hook arm with HOOK=1 and a hook-light arm with HOOK_LIGHT='<gander arguments>'
# (its session-start context is that gander call instead of `gander .`), ROUNDS times, then prints the summary. README.md
# explains what is isolated and why.
set -eo pipefail

bench=$(cd "$(dirname "$0")" && pwd)
repo=$(dirname "$bench")
rounds=${ROUNDS:-5}
model=${MODEL:-claude-sonnet-5-5}
work=${BENCH_WORK:-/tmp/gander-bench}
hook=${HOOK:-0}
hook_light=${HOOK_LIGHT:-}

if [[ -n $SYSTEM && ! -f $SYSTEM ]]; then
  echo "SYSTEM: $SYSTEM is not a file" >&2
  exit 1
fi

mkdir -p "$work"
work=$(cd "$work" && pwd -P)

rules=()
arms=" control gander "
if [[ $hook == 1 ]]; then arms+="hook "; fi
if [[ -n $hook_light ]]; then arms+="hook-light "; fi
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

targets=()
target_lines=
for f in "$bench"/tasks/*/target; do
  target=$(basename "$(dirname "$f")")
  read -r url rev _ < "$f"
  if [[ ! $rev =~ ^[0-9a-f]{40}$ ]]; then
    echo "$f: expected '<url> <full commit hash>'" >&2
    exit 1
  fi
  src=$work/checkouts/$target
  if [[ $(git -C "$src" rev-parse HEAD 2> /dev/null) != "$rev" ]]; then
    rm -rf "$src"
    git init -q "$src"
    git -C "$src" fetch -q --depth 1 "$url" "$rev"
    git -C "$src" checkout -q FETCH_HEAD
  fi
  targets+=("$target")
  target_lines+="target: $target $url @ $rev"$'\n'
done

out=$work/runs/$(date +%Y%m%d-%H%M%S)
for target in "${targets[@]}"; do mkdir -p "$out/$target"; done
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
${target_lines}rounds: $rounds
rules: ${rules[*]##*/}
hook: $hook
hook-light: $hook_light
system: ${SYSTEM##*/}
EOF

system=()
if [[ -n $SYSTEM ]]; then
  cp "$SYSTEM" "$out/system.txt"
  system=(--append-system-prompt-file "$out/system.txt")
fi
# Passed with --settings, not as .claude/ in the target, so every arm sees the same tree.
if [[ $hook == 1 || -n $hook_light ]]; then
  cp "$bench/hook.py" "$bench/stats.py" "$out/"
  hook_settings() {
    "$python" -c 'import json, shlex, sys
command = shlex.join(["env", "GANDER_HOOK_START=" + sys.argv[1], *sys.argv[2:]])
hooks = [{"type": "command", "command": command}]
start = {"matcher": "startup", "hooks": hooks}
bash = {"matcher": "Bash", "hooks": hooks}
print(json.dumps({"hooks": {"SessionStart": [start], "PreToolUse": [bash]}}))' "$@"
  }
  hook_settings . "$python" "$out/hook.py" > "$out/hook-settings.json"
  if [[ -n $hook_light ]]; then
    hook_settings "$hook_light" "$python" "$out/hook.py" > "$out/hook-light-settings.json"
  fi
fi

run() {
  local target=$1 task=$2 arm=$3 round=$4 rules=$5
  local log=$out/$target/$task-$arm-$round
  local dir=$work/sandbox/$target-$task-$arm-$round path=$clean_path settings=()
  rm -rf "$dir"
  cp -a "$work/checkouts/$target" "$dir"
  if [[ $arm != control ]]; then path=$work/bin:$path; fi
  if [[ -n $rules ]]; then
    cat "$rules" >> "$dir/CLAUDE.md"
  elif [[ $arm == gander || $arm == hook* ]]; then
    (cd "$dir" && "$work/bin/gander" init > /dev/null)
  fi
  if [[ $arm == hook* ]]; then settings=(--settings "$out/$arm-settings.json"); fi
  (cd "$dir" && env -i "${env_keep[@]}" HOME="$home" CLAUDE_CONFIG_DIR="$home/.claude" \
    PATH="$path" SHELL="$shell" LANG=C.UTF-8 TERM=dumb CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 \
    "${timeout[@]}" "$claude" -p "$(cat "$bench/tasks/$target/$task.txt")" --model "$model" \
    "${system[@]}" "${settings[@]}" --include-hook-events \
    --output-format stream-json --verbose --no-session-persistence --strict-mcp-config \
    --tools Bash,Read,Grep,Glob --allowedTools Bash,Read,Grep,Glob \
    < /dev/null > "$log.jsonl" 2> "$log.err") ||
    echo "$target/$task-$arm-$round failed, see $log.err" >&2
  rm -rf "$dir"
}

# All arms of a task start together so they see the same API load.
for round in $(seq "$rounds"); do
  for target in "${targets[@]}"; do
    for f in "$bench/tasks/$target"/*.txt; do
      task=$(basename "$f" .txt)
      run "$target" "$task" control "$round" &
      run "$target" "$task" gander "$round" &
      if [[ $hook == 1 ]]; then run "$target" "$task" hook "$round" & fi
      if [[ -n $hook_light ]]; then run "$target" "$task" hook-light "$round" & fi
      for r in "${rules[@]}"; do
        run "$target" "$task" "$(basename "$r" .md)" "$round" "$r" &
      done
    done
  done
  wait
  echo "round $round/$rounds done" >&2
done

python3 "$bench/stats.py" "$out"
