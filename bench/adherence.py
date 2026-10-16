"""Counts how agents explored in real Claude Code sessions: gander calls, gander piped into
head or tail, and the shell tools gander replaces. Reads only local transcripts and prints
counts, never their content."""

import argparse
import time
from pathlib import Path

from stats import bash_command, command_counts, content, events


def bash_commands(path):
    for event in events(path):
        if event.get("type") == "assistant":
            for c in content(event):
                if (command := bash_command(c)) is not None:
                    yield command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--days", type=int, default=30)
    parser.add_argument("--root", type=Path, default=Path.home() / ".claude" / "projects")
    args = parser.parse_args()
    since = time.time() - args.days * 86400
    transcripts = with_bash = with_gander = bash = 0
    totals = command_counts([])
    for path in args.root.rglob("*.jsonl"):
        if path.stat().st_mtime < since:
            continue
        transcripts += 1
        commands = list(bash_commands(path))
        counts = command_counts(commands)
        with_bash += bool(commands)
        with_gander += bool(counts["gander"])
        bash += len(commands)
        totals = {k: totals[k] + counts[k] for k in totals}

    print(f"transcripts (sessions and subagents) in the last {args.days} days: {transcripts}, "
          f"with Bash: {with_bash}, with gander: {with_gander}")
    print(f"Bash commands: {bash}")
    for name, n in totals.items():
        per_100 = f"{100 * n / bash:.1f}" if bash else "-"
        print(f"{name}: {n} ({per_100} per 100 Bash commands)")


if __name__ == "__main__":
    main()
