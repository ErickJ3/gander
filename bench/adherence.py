"""Counts how agents explored in real Claude Code sessions: gander calls, gander piped into
head or tail, and the shell tools gander replaces. Reads only local transcripts and prints
counts, never their content."""

import argparse
from datetime import date, datetime, timedelta, timezone
from pathlib import Path

from stats import bash_command, command_counts, content, events


def bash_commands(path, since):
    for event in events(path):
        if event.get("type") == "assistant" and event.get("timestamp", "") >= since:
            for c in content(event):
                if (command := bash_command(c)) is not None:
                    yield command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--since", type=date.fromisoformat,
                        default=date.today() - timedelta(days=30),
                        help="first day to count, YYYY-MM-DD (default: 30 days ago)")
    parser.add_argument("--root", type=Path, default=Path.home() / ".claude" / "projects")
    args = parser.parse_args()
    start = datetime.combine(args.since, datetime.min.time()).astimezone()
    since = start.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S")
    transcripts = with_bash = with_gander = bash = 0
    totals = command_counts([])
    for path in args.root.rglob("*.jsonl"):
        if path.stat().st_mtime < start.timestamp():
            continue
        transcripts += 1
        commands = list(bash_commands(path, since))
        counts = command_counts(commands)
        with_bash += bool(commands)
        with_gander += bool(counts["gander"])
        bash += len(commands)
        totals = {k: totals[k] + counts[k] for k in totals}

    print(f"transcripts (sessions and subagents) since {args.since}: {transcripts}, "
          f"with Bash: {with_bash}, with gander: {with_gander}")
    print(f"Bash commands: {bash}")
    for name, n in totals.items():
        per_100 = f"{100 * n / bash:.1f}" if bash else "-"
        print(f"{name}: {n} ({per_100} per 100 Bash commands)")


if __name__ == "__main__":
    main()
