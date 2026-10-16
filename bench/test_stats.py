import unittest

from stats import command_counts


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


if __name__ == "__main__":
    unittest.main()
