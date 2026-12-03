"""Claude Code hook that steers the agent to gander, never blocks.

On SessionStart it adds `gander .`'s output to the context, so the agent starts from it instead
of an opening round of ls, du and find. On PreToolUse for Bash it reminds the agent to use
gander for the same commands `stats.py` counts as `explore`, except a `cat` of a small file.
"""

import json
import re
import shlex
import shutil
import subprocess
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


def session_start(cwd, gander):
    listing = subprocess.run(
        [gander, "."], cwd=cwd, capture_output=True, text=True, timeout=10, check=True
    ).stdout
    return (
        "Output of `gander .` in the project root, run at session start:\n\n"
        f"{listing}\nStart from it. Explore deeper with `gander <dir>` and count with `gander -s`"
        " instead of ls, find, tree, du, wc or file."
    )


def main():
    try:
        event = json.load(sys.stdin)
        name = event.get("hook_event_name")
        if name == "SessionStart":
            gander = shutil.which("gander")
            text = session_start(event["cwd"], gander) if gander else None
        elif name == "PreToolUse" and event.get("tool_name") == "Bash":
            text = reminder(event["tool_input"]["command"], event["cwd"])
        else:
            return
    except Exception:
        return
    if text:
        output = {"hookEventName": name, "additionalContext": text}
        print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
