"""Tests of tools/modal_gpu/parity.py and scripts/gpu-parity.sh without Modal, network or GPU.

    python3 tools/modal_gpu/tests/parity_tests.py

A stand-in replaces the `modal` package, so `run_gate.remote` is whatever a test sets.
"""

import contextlib
import importlib.util
import io
import os
import stat
import subprocess
import sys
import tarfile
import tempfile
import types
import unittest
from pathlib import Path
from unittest import mock

REPO = Path(__file__).resolve().parents[3]


class FakeImage:
    """Every builder method returns the image itself."""

    def __getattr__(self, name):
        return lambda *args, **kwargs: self


class FakeApp:
    def __init__(self, name):
        self.name = name

    def function(self, **options):
        def wrap(function):
            function.remote = mock.Mock(return_value=0)
            return function

        return wrap

    def run(self):
        return contextlib.nullcontext()


def load_parity():
    fake = types.ModuleType("modal")
    fake.App = FakeApp
    fake.Image = FakeImage()
    fake.enable_output = contextlib.nullcontext
    spec = importlib.util.spec_from_file_location(
        "parity", REPO / "tools" / "modal_gpu" / "parity.py"
    )
    module = importlib.util.module_from_spec(spec)
    with mock.patch.dict(sys.modules, {"modal": fake}):
        spec.loader.exec_module(module)
    return module


def quiet(function, *args):
    """The function's result and what it wrote to stderr."""
    err = io.StringIO()
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
        return function(*args), err.getvalue()


class Packing(unittest.TestCase):
    def setUp(self):
        self.parity = load_parity()
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.git("init", "-q")
        (self.root / "scripts").mkdir()
        (self.root / "scripts" / "run.sh").write_text("old\n")
        (self.root / "scripts" / "run.sh").chmod(0o755)
        (self.root / "gone.txt").write_text("x")
        (self.root / ".gitignore").write_text("*.mkv\n")
        self.git("add", ".")

    def git(self, *args):
        subprocess.run(["git", "-C", str(self.root), *args], check=True)

    def test_sends_the_working_tree_content_of_tracked_files_only(self):
        (self.root / "scripts" / "run.sh").write_text("edited\n")
        (self.root / "gone.txt").unlink()
        (self.root / "movie.mkv").write_text("media")
        (self.root / "notes.txt").write_text("untracked")
        data = self.parity.pack_tracked(self.root)
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            self.assertEqual(sorted(archive.getnames()), [".gitignore", "scripts/run.sh"])
            self.assertEqual(archive.extractfile("scripts/run.sh").read(), b"edited\n")
            self.assertTrue(archive.getmember("scripts/run.sh").mode & stat.S_IXUSR)

    def test_names_untracked_gate_inputs_but_not_ignored_or_unrelated_files(self):
        (self.root / "scripts" / "new.sh").write_text("x")
        (self.root / "scripts" / "clip.mkv").write_text("x")
        (self.root / "notes.txt").write_text("x")
        self.assertEqual(self.parity.untracked_inputs(self.root), ["scripts/new.sh"])


class Verdict(unittest.TestCase):
    def setUp(self):
        self.parity = load_parity()

    def test_returns_the_gate_scripts_exit_status(self):
        for status in (0, 1, 101):
            self.parity.run_gate.remote = mock.Mock(return_value=status)
            self.assertEqual(quiet(self.parity.main, [])[0], status)
            self.parity.run_gate.remote.assert_called_once()

    def test_a_modal_error_is_no_verdict_and_never_a_pass(self):
        self.parity.run_gate.remote = mock.Mock(side_effect=RuntimeError("no token"))
        status, err = quiet(self.parity.main, [])
        self.assertEqual(status, 2)
        self.assertIn("The gate did not run: RuntimeError: no token", err)

    def test_refuses_media_before_any_modal_call(self):
        status, err = quiet(self.parity.main, ["--pq", "movie.mkv"])
        self.assertEqual(status, 2)
        self.assertIn("never uploads media", err)
        self.parity.run_gate.remote.assert_not_called()


class Wrapper(unittest.TestCase):
    """scripts/gpu-parity.sh in a copy whose two targets only print their names."""

    def run_wrapper(self, gpu_status):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "scripts").mkdir()
            (root / "bin").mkdir()
            source = (REPO / "scripts" / "gpu-parity.sh").read_text()
            # The WSL path would find a real GPU on a WSL host.
            source = source.replace("/usr/lib/wsl/lib/nvidia-smi", "/nonexistent/nvidia-smi")
            for path, text in {
                "scripts/gpu-parity.sh": source,
                "scripts/cuda-parity.sh": '#!/bin/sh\necho "local $*"\n',
                "bin/nvidia-smi": f"#!/bin/sh\nexit {gpu_status}\n",
                "bin/uv": '#!/bin/sh\necho "uv $*"\n',
            }.items():
                (root / path).write_text(text)
                (root / path).chmod(0o755)
            env = {**os.environ, "PATH": f"{root / 'bin'}:/usr/bin:/bin"}
            run = subprocess.run(
                [root / "scripts" / "gpu-parity.sh", "--pq", "x.mkv"],
                capture_output=True, text=True, env=env, check=True,
            )
            return run.stdout.strip()

    def test_uses_a_working_local_gpu(self):
        self.assertEqual(self.run_wrapper(0), "local --pq x.mkv")

    def test_goes_to_modal_when_nvidia_smi_finds_no_gpu(self):
        self.assertEqual(
            self.run_wrapper(9), "uv run --no-project tools/modal_gpu/parity.py --pq x.mkv"
        )


if __name__ == "__main__":
    unittest.main()
