"""Claude Code PreToolUse hook for Bash: reminds the agent to use gander, never blocks.

Matches the same commands `stats.py` counts as `explore`, except a `cat` of a small file.
"""

import json
import re
import shlex
import sys
from pathlib import Path

from stats import CAT, HEREDOC, LIST

MAX_LINES = 200
CAT_ARGS = re.compile(r"[^|;&>\n]*")


def longer_than(path, limit):
    if not path.is_file():
        return False
    with path.open(errors="replace") as f:
        return any(n > limit for n, _ in enumerate(f, 1))


def large_cats(command, cwd):
    for match in CAT.finditer(command):
        try:
            words = shlex.split(CAT_ARGS.match(command, match.end()).group())
        except ValueError:
            continue
        # shortcut: paths resolve against the hook's cwd, so `cd x && cat big` and glob or $var
        # arguments stay silent; track the shell's cwd if real sessions show these misses.
        for word in words:
            if not word.startswith("-") and longer_than(Path(cwd, word), MAX_LINES):
                yield word


def reminder(command, cwd):
    command = HEREDOC.sub("<<", command)
    lines = []
    if LIST.search(command):
        lines.append(
            "Explore with `gander <dir>` and count with `gander -s` instead of ls, find, tree,"
            " du, wc or file."
        )
    for path in large_cats(command, cwd):
        lines.append(
            f"`{path}` has over {MAX_LINES} lines: run `gander {path}`, then read only the part"
            " you need with `grep -n` or `sed -n`."
        )
    return "\n".join(lines) or None


def main():
    try:
        event = json.load(sys.stdin)
        if event.get("tool_name") != "Bash":
            return
        text = reminder(event["tool_input"]["command"], event["cwd"])
    except Exception:
        return
    if text:
        output = {"hookEventName": "PreToolUse", "additionalContext": text}
        print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
