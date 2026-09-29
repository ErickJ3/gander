"""Summarizes one bench run directory: medians per task and arm, and gander vs control."""

import json
import re
import statistics
import sys
from pathlib import Path

BENCH = Path(__file__).parent
SHELL_TOOLS = re.compile(r"(?:^|[|;&(]\s*|\s)(ls|find|wc|tree|du|cat|head|tail)\b")
METRICS = ["secs", "cost", "input", "output", "calls", "tool_kb", "shell", "facts"]
FORMAT = {"secs": ".1f", "cost": ".3f", "tool_kb": ".1f", "facts": "g"}


def expected(task):
    path = BENCH / "tasks" / f"{task}.expect"
    return [line for line in path.read_text().splitlines() if line] if path.exists() else []


def summarize(path, facts):
    calls, commands, tool_bytes, result = 0, [], 0, None
    for line in path.open():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        content = (event.get("message") or {}).get("content")
        content = content if isinstance(content, list) else []
        if event.get("type") == "assistant":
            for c in content:
                if c.get("type") == "tool_use":
                    calls += 1
                    if c["name"] == "Bash":
                        commands.append(c["input"].get("command", ""))
        elif event.get("type") == "user":
            for c in content:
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
        "shell": sum(len(SHELL_TOOLS.findall(cmd)) for cmd in commands),
        "facts": sum(bool(re.search(f, answer, re.I)) for f in facts),
    }


def main():
    run_dir = Path(sys.argv[1])
    print((run_dir / "meta.txt").read_text())
    runs = {}
    for path in sorted(run_dir.glob("*.jsonl")):
        task, arm, _ = path.stem.split("-")
        row = summarize(path, expected(task))
        if row is None:
            print(f"skipped {path.name}: no result, see {path.with_suffix('.err').name}")
            continue
        runs.setdefault((task, arm), []).append(row)

    print("| task | arm | n | " + " | ".join(METRICS) + " |")
    print("|---" * (len(METRICS) + 3) + "|")
    tasks = sorted({task for task, _ in runs})
    for task in tasks:
        medians = {}
        for arm in ("control", "gander"):
            rows = runs.get((task, arm), [])
            if not rows:
                continue
            medians[arm] = {m: statistics.median(r[m] for r in rows) for m in METRICS}
            cells = " | ".join(format(medians[arm][m], FORMAT.get(m, ",.0f")) for m in METRICS)
            print(f"| {task} | {arm} | {len(rows)} | {cells} |")
        if len(medians) == 2:
            deltas = []
            for m in METRICS:
                base = medians["control"][m]
                deltas.append(f"{100 * (medians['gander'][m] / base - 1):+.0f}%" if base else "-")
            print(f"| {task} | delta | | " + " | ".join(deltas) + " |")
    print("\nfacts matched out of: " + ", ".join(f"{task} {len(expected(task))}" for task in tasks))


if __name__ == "__main__":
    main()
