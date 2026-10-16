import tempfile
import unittest
from pathlib import Path

from hook import reminder


class Reminder(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.cwd = Path(tmp.name)
        (self.cwd / "x").mkdir()
        (self.cwd / "small.rs").write_text("line\n" * 10)
        (self.cwd / "x" / "big.rs").write_text("line\n" * 300)

    def remind(self, command):
        return reminder(command, str(self.cwd))

    def test_listing_tools_remind(self):
        for command in ["ls -la", "find . -name x", "tree src", "du -sh .", "wc -l a", "file a"]:
            self.assertIn("gander <dir>", self.remind(command), command)

    def test_cat_of_large_file_reminds(self):
        self.assertIn("`x/big.rs` has over 200 lines", self.remind("cat -n x/big.rs | grep fn"))
        self.assertIn("x/big.rs", self.remind(f"cat {self.cwd}/x/big.rs"))

    def test_no_reminder(self):
        for command in [
            "git diff | wc -l",
            "cat > a.txt <<EOF\nls\nEOF",
            "cat small.rs",
            "cat missing.rs",
            "cat x",
            "cd x && cat big.rs",
            "cat 'x/big.rs",
            "rg cat src",
        ]:
            self.assertIsNone(self.remind(command), command)


if __name__ == "__main__":
    unittest.main()
