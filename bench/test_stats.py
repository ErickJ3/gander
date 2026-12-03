import json
import tempfile
import unittest
from pathlib import Path

from stats import collect, command_counts


class CommandCounts(unittest.TestCase):
    def counts(self, *commands):
        return command_counts(list(commands))

    def test_gander_counts_in_command_position_only(self):
        self.assertEqual(self.counts("gander src", "cd x && gander -s a b")["gander"], 2)
        self.assertEqual(self.counts("/tmp/gander-bench/bin/gander .")["gander"], 1)
        self.assertEqual(self.counts("for d in a b; do gander -s $d; done", "FOO=1 gander x")["gander"], 2)
        self.assertEqual(self.counts("ls /tmp/gander-bench | head", "cat gander.md")["gander"], 0)

    def test_misuse_is_gander_piped_into_head_or_tail(self):
        self.assertEqual(self.counts("gander src | head -20", "gander x | grep a | tail")["misuse"], 2)
        self.assertEqual(self.counts("gander x 2>&1 | head", "do gander $d | tail -3")["misuse"], 2)
        self.assertEqual(self.counts("gander src; ls | head", "git log | head")["misuse"], 0)
        self.assertEqual(self.counts("gander x || ls | head", "gander x && git log | head")["misuse"], 0)

    def test_explore_counts_replaced_tools_in_command_position(self):
        counts = self.counts("ls -la", "find . -name x | wc -l", "cat a.rs", "grep -rn file src")
        self.assertEqual(counts["explore"], 3)
        self.assertEqual(self.counts("git diff --stat", "rg cat src")["explore"], 0)
        self.assertEqual(self.counts("grep -rn x src | wc -l", "git diff | cat")["explore"], 0)
        heredoc = "git commit -m \"$(cat <<'EOF'\nfind the bug\nEOF\n)\""
        self.assertEqual(self.counts(heredoc, "cat > a.txt <<EOF\nls\nEOF")["explore"], 0)

    def test_cat_counts_file_reads_in_command_position(self):
        self.assertEqual(self.counts("cat a.rs", "cd x && cat -n b.py", "ls | head")["cat"], 2)
        self.assertEqual(self.counts("git diff | cat", "cat > a.txt <<EOF\nx\nEOF", "catalog x")["cat"], 0)


class Collect(unittest.TestCase):
    def test_targets_sharing_a_task_get_their_own_rows_and_facts(self):
        root = Path(tempfile.mkdtemp())
        result = {"type": "result", "duration_ms": 1000, "total_cost_usd": 0.01,
                  "usage": {"input_tokens": 1, "output_tokens": 1}, "result": "hir-ty, db/models"}
        for target, facts in [("rust-analyzer", "hir-ty\nxtask\n"), ("django", "db[./]models\n")]:
            (root / "tasks" / target).mkdir(parents=True)
            (root / "tasks" / target / "overview.expect").write_text(facts)
            (root / "run" / target).mkdir(parents=True)
            (root / "run" / target / "overview-gander-1.jsonl").write_text(json.dumps(result))
        runs, facts = collect(root / "run", root / "tasks")
        self.assertEqual(sorted(runs), [("django/overview", "gander"), ("rust-analyzer/overview", "gander")])
        self.assertEqual({label: len(f) for label, f in facts.items()},
                         {"django/overview": 1, "rust-analyzer/overview": 2})
        self.assertEqual(runs["rust-analyzer/overview", "gander"][0]["facts"], 1)
        self.assertEqual(runs["django/overview", "gander"][0]["facts"], 1)


if __name__ == "__main__":
    unittest.main()
