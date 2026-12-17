"""Contract tests for the Codex Rust / CUDA hook adapter."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
ADAPTER = ROOT / ".codex/hooks/rust-feedback.py"


class RustFeedbackTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        hook = self.root / ".claude/hooks/rust-check.sh"
        hook.parent.mkdir(parents=True)
        shutil.copyfile(ROOT / ".claude/hooks/rust-check.sh", hook)
        (self.root / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
        self.rust = self.root / "example.rs"
        self.rust.write_text("fn example() {}\n", encoding="utf-8")
        tools = self.root / "bin"
        tools.mkdir()
        (tools / "cargo").write_text(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$CALLS\"\n"
            "echo 'example.rs:1:1: warning: test warning'\n",
            encoding="utf-8",
        )
        (tools / "rustfmt").write_text(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$CALLS\"\n"
            "test \"$3\" = --check || exit 3\n",
            encoding="utf-8",
        )
        for path in tools.iterdir():
            path.chmod(0o755)
        self.calls = self.root / "calls"
        self.env = dict(os.environ, PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
                        CALLS=str(self.calls))

    def event(self, name):
        return subprocess.check_output(
            [sys.executable, str(ADAPTER)],
            input=json.dumps({"cwd": str(self.root), "session_id": "test", "hook_event_name": name}),
            text=True,
            env=self.env,
        )

    def test_existing_change_and_markdown_only_do_not_trigger(self):
        self.event("UserPromptSubmit")
        (self.root / "README.md").write_text("Notes\n", encoding="utf-8")
        self.assertEqual(self.event("Stop"), "")
        self.assertFalse(self.calls.exists())

    def test_runs_check_only_once_for_rust_edit(self):
        self.event("UserPromptSubmit")
        source = "fn changed() {}\n"
        self.rust.write_text(source, encoding="utf-8")
        self.assertIn("test warning", json.loads(self.event("Stop"))["systemMessage"])
        commands = self.calls.read_text(encoding="utf-8")
        self.assertIn("--check", commands)
        self.assertIn("--locked --offline", commands)
        self.assertEqual(self.rust.read_text(encoding="utf-8"), source)
        self.assertEqual(self.event("Stop"), "")
        self.assertEqual(self.calls.read_text(encoding="utf-8"), commands)

    def test_fresh_builder_hold_defers_check(self):
        self.event("UserPromptSubmit")
        self.rust.write_text("fn changed() {}\n", encoding="utf-8")
        hold = self.root / ".git/claude-builder.test.hold"
        hold.touch()
        self.assertIn("deferred", json.loads(self.event("Stop"))["systemMessage"])
        self.assertFalse(self.calls.exists())
        hold.unlink()
        self.event("UserPromptSubmit")
        self.assertIn("test warning", json.loads(self.event("Stop"))["systemMessage"])
        self.assertTrue(self.calls.exists())

    def test_removed_module_directory_still_triggers_clippy(self):
        module = self.root / "module"
        module.mkdir()
        (module / "mod.rs").write_text("fn example() {}\n", encoding="utf-8")
        self.event("UserPromptSubmit")
        shutil.rmtree(module)
        self.event("Stop")
        self.assertIn("clippy", self.calls.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
