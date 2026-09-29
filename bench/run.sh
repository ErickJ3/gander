#!/usr/bin/env bash
# Runs every task in tasks/ with and without the gander rules, ROUNDS times, then
# prints the summary. README.md explains what is isolated and why.
set -eo pipefail

bench=$(cd "$(dirname "$0")" && pwd)
repo=$(dirname "$bench")
rounds=${ROUNDS:-5}
model=${MODEL:-claude-sonnet-5-5}
target_url=https://github.com/rust-lang/rust-analyzer
target_rev=03fcb77246f2568adb0e9b2fa60d19c6cc1686f4 # tag 2026-09-28, tasks/*.expect match it
work=${BENCH_WORK:-/tmp/gander-bench}

mkdir -p "$work"
work=$(cd "$work" && pwd -P)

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
cat > "$out/meta.txt" << EOF
date: $(date -u +%FT%TZ)
claude: $("$claude" --version)
model: $model
gander: $(git -C "$repo" describe --always --dirty)
target: $target_url @ $target_rev
rounds: $rounds
EOF

run() {
  local task=$1 arm=$2 round=$3
  local name=$task-$arm-$round
  local dir=$work/sandbox/$name path=$clean_path
  rm -rf "$dir"
  cp -a "$src" "$dir"
  if [[ $arm == gander ]]; then
    path=$work/bin:$path
    (cd "$dir" && "$work/bin/gander" init > /dev/null)
  fi
  (cd "$dir" && env -i "${env_keep[@]}" HOME="$home" CLAUDE_CONFIG_DIR="$home/.claude" \
    PATH="$path" SHELL="$shell" LANG=C.UTF-8 TERM=dumb CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 \
    "${timeout[@]}" "$claude" -p "$(cat "$bench/tasks/$task.txt")" --model "$model" \
    --output-format stream-json --verbose --no-session-persistence --strict-mcp-config \
    --tools Bash,Read,Grep,Glob --allowedTools Bash,Read,Grep,Glob \
    < /dev/null > "$out/$name.jsonl" 2> "$out/$name.err") ||
    echo "$name failed, see $out/$name.err" >&2
  rm -rf "$dir"
}

# Both arms of a task start together so they see the same API load.
for round in $(seq "$rounds"); do
  for f in "$bench"/tasks/*.txt; do
    task=$(basename "$f" .txt)
    run "$task" control "$round" &
    run "$task" gander "$round" &
  done
  wait
  echo "round $round/$rounds done" >&2
done

python3 "$bench/stats.py" "$out"
