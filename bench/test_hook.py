import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from hook import reminder, session_start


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


class SessionStart(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.cwd = tmp.name
        self.gander = Path(tmp.name, "gander")
        self.gander.write_text('#!/bin/sh\necho "$PWD $*"\n')
        self.gander.chmod(0o755)

    def test_adds_gander_output_from_the_session_cwd(self):
        text = session_start(self.cwd, str(self.gander))
        self.assertIn(f"{Path(self.cwd).resolve()} .", text)
        self.assertIn("Output of `gander .`", text)
        self.assertIn("gander <dir>", text)

    def test_start_arguments_select_the_context(self):
        text = session_start(self.cwd, str(self.gander), "-s --max-output 500 .")
        self.assertIn(f"{Path(self.cwd).resolve()} -s --max-output 500 .", text)
        self.assertIn("Output of `gander -s --max-output 500 .`", text)

    def test_hook_reads_start_arguments_from_the_environment(self):
        event = json.dumps({"hook_event_name": "SessionStart", "cwd": self.cwd})
        env = {**os.environ, "PATH": self.cwd, "GANDER_HOOK_START": "-s ."}
        out = subprocess.run(
            [sys.executable, str(Path(__file__).with_name("hook.py"))],
            input=event, capture_output=True, text=True, env=env, check=True,
        ).stdout
        self.assertIn("gander -s .", json.loads(out)["hookSpecificOutput"]["additionalContext"])


if __name__ == "__main__":
    unittest.main()
