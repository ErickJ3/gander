"""Summarizes one bench run directory: medians per target, task and arm, and each arm vs control."""

import json
import re
import statistics
import sys
from pathlib import Path

BENCH = Path(__file__).parent
SHELL_TOOLS = re.compile(r"(?:^|[|;&(]\s*|\s)(ls|find|wc|tree|du|cat|head|tail)\b")
PREFIX = r"(?:(?:do|then|else|time|env|xargs|\w+=\S*)\s+)*"
GANDER = re.compile(r"(?:^|[|;&(\n])\s*" + PREFIX + r"(?:\S*/)?gander(?![\w./-])")
PIPED_TO_HEAD = r"(?:[^;&|\n]|[<>]&|&>|\|(?!\|))*?\|\s*(?:head|tail)\b"
MISUSE = re.compile(GANDER.pattern + PIPED_TO_HEAD)
# A pipe sink like `| wc -l` or `| cat` reads command output, it does not explore.
COMMAND_POSITION = r"(?:^|[;&(\n])\s*" + PREFIX
CAT_READ = r"cat(?!\s*(?:<<|>))"
WORD_END = r"(?![\w.-])"
LIST_TOOLS = "ls|find|tree|du|wc|file"
EXPLORE = re.compile(COMMAND_POSITION + "(?:" + LIST_TOOLS + "|" + CAT_READ + ")" + WORD_END)
LIST = re.compile(COMMAND_POSITION + "(?:" + LIST_TOOLS + ")" + WORD_END)
CAT = re.compile(COMMAND_POSITION + CAT_READ + WORD_END)
HEREDOC = re.compile(r"<<-?\s*(['\"]?)(\w+)\1.*?\n.*?^\s*\2$", re.S | re.M)
METRICS = [
    "secs", "cost", "input", "output", "calls", "tool_kb", "shell", "gander", "misuse", "explore",
    "facts",
]
FORMAT = {"secs": ".1f", "cost": ".3f", "tool_kb": ".1f", "facts": "g"}


def expected(path):
    return [line for line in path.read_text().splitlines() if line] if path.exists() else []


def events(path):
    for line in path.open(errors="replace"):
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(event, dict):
            yield event


def content(event):
    message = event.get("message")
    blocks = message.get("content") if isinstance(message, dict) else None
    return [b for b in blocks if isinstance(b, dict)] if isinstance(blocks, list) else []


def bash_command(block):
    tool_input = block.get("input")
    command = tool_input.get("command") if isinstance(tool_input, dict) else None
    is_bash = block.get("type") == "tool_use" and block.get("name") == "Bash"
    return command if is_bash and isinstance(command, str) else None


def command_counts(commands):
    commands = [HEREDOC.sub("<<", cmd) for cmd in commands]
    return {
        "shell": sum(len(SHELL_TOOLS.findall(cmd)) for cmd in commands),
        "gander": sum(len(GANDER.findall(cmd)) for cmd in commands),
        "misuse": sum(len(MISUSE.findall(cmd)) for cmd in commands),
        "explore": sum(len(EXPLORE.findall(cmd)) for cmd in commands),
        "cat": sum(len(CAT.findall(cmd)) for cmd in commands),
    }


def summarize(path, facts):
    calls, commands, tool_bytes, result = 0, [], 0, None
    for event in events(path):
        if event.get("type") == "assistant":
            for c in content(event):
                if c.get("type") == "tool_use":
                    calls += 1
                    if (command := bash_command(c)) is not None:
                        commands.append(command)
        elif event.get("type") == "user":
            for c in content(event):
                if c.get("type") == "tool_result":
                    x = c.get("content")
                    tool_bytes += len(x if isinstance(x, str) else json.dumps(x))
        elif event.get("type") == "result":
            result = event
    if result is None or result.get("is_error"):
        return None
    usage = result["usage"]
    answer = result.get("result", "")
    return {
        "secs": result["duration_ms"] / 1000,
        "cost": result["total_cost_usd"],
        "input": usage["input_tokens"]
        + usage.get("cache_creation_input_tokens", 0)
        + usage.get("cache_read_input_tokens", 0),
        "output": usage["output_tokens"],
        "calls": calls,
        "tool_kb": tool_bytes / 1024,
        **command_counts(commands),
        "facts": sum(bool(re.search(f, answer, re.I)) for f in facts),
    }


def collect(run_dir, tasks_dir=BENCH / "tasks"):
    runs, facts = {}, {}
    for path in sorted(run_dir.glob("*/*.jsonl")):
        target = path.parent.name
        task, *arm, _ = path.stem.split("-")
        label = f"{target}/{task}"
        if label not in facts:
            facts[label] = expected(tasks_dir / target / f"{task}.expect")
        row = summarize(path, facts[label])
        if row is None:
            print(f"skipped {target}/{path.name}: no result, see {path.with_suffix('.err').name}")
            continue
        runs.setdefault((label, "-".join(arm)), []).append(row)
    return runs, facts


def main():
    run_dir = Path(sys.argv[1])
    print((run_dir / "meta.txt").read_text())
    runs, facts = collect(run_dir)

    print("| task | arm | n | " + " | ".join(METRICS) + " |")
    print("|---" * (len(METRICS) + 3) + "|")
    tasks = sorted({task for task, _ in runs})
    arms = sorted({arm for _, arm in runs}, key=lambda arm: (arm != "control", arm != "gander", arm))
    for task in tasks:
        medians = {}
        for arm in arms:
            rows = runs.get((task, arm), [])
            if not rows:
                continue
            medians[arm] = {m: statistics.median(r[m] for r in rows) for m in METRICS}
            cells = " | ".join(format(medians[arm][m], FORMAT.get(m, ",.0f")) for m in METRICS)
            print(f"| {task} | {arm} | {len(rows)} | {cells} |")
        for arm in medians:
            if arm == "control" or "control" not in medians:
                continue
            deltas = []
            for m in METRICS:
                base = medians["control"][m]
                deltas.append(f"{100 * (medians[arm][m] / base - 1):+.0f}%" if base else "-")
            print(f"| {task} | {arm} vs control | | " + " | ".join(deltas) + " |")
    print("\nfacts matched out of: " + ", ".join(f"{task} {len(facts[task])}" for task in tasks))


if __name__ == "__main__":
    main()
