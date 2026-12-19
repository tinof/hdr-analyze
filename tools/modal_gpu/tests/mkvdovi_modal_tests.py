"""Tests of tools/modal_gpu/mkvdovi_modal.py without Modal, network, GPU or media.

    python3 tools/modal_gpu/tests/mkvdovi_modal_tests.py

A stand-in replaces the `modal` package and runs the "remote" function's test double; a shell
script stands in for mkvdovi and writes down how it was called.
"""

import contextlib
import importlib.util
import io
import os
import stat
import subprocess
import sys
import tempfile
import types
import unittest
from pathlib import Path
from unittest import mock

REPO = Path(__file__).resolve().parents[3]
SCRIPT = REPO / "tools" / "modal_gpu" / "mkvdovi_modal.py"
MOVIE = "A Movie (2020).mkv"
BIN = "A Movie (2020)_measurements.bin"
SIDECAR = BIN + ".l1.json"

# Answers the local check with $CHECK_STATUS, and a conversion with success when both files exist.
MKVDOVI = """#!/bin/sh
case "$1" in
--help) echo "${HELP-"--measure-only --require-measurements"}"; exit 0;;
--version) echo "mkvdovi 9.8.7"; exit 0;;
esac
printf '%s|' "$@" >> "$CALLS"; echo >> "$CALLS"
stem="${1%.mkv}"
if [ -s "${stem}_measurements.bin" ] && [ -s "${stem}_measurements.bin.l1.json" ]; then exit 0; fi
echo "reason from mkvdovi"
exit "${CHECK_STATUS-66}"
"""


class FakeImage:
    """Every builder method records its call and returns the image itself."""

    def __init__(self):
        self.calls = []

    def __getattr__(self, name):
        def call(*args, **kwargs):
            self.calls.append((name, args, kwargs))
            return self

        return call


class FakeModal(types.ModuleType):
    """One account: `remote` is the test's GPU side, `events` what happened in order."""

    def __init__(self):
        super().__init__("modal")
        self.events = []
        self.uploads = {}
        self.options = {}
        self.Image = FakeImage()
        self.remote = lambda name, options: {}
        self.on_upload = lambda: None
        fake = self

        class Batch:
            def put_file(self, local, remote):
                fake.on_upload()
                fake.uploads[remote] = Path(local).read_bytes()
                fake.events.append("upload")

        class Volume:
            def with_mount_options(self, **options):
                fake.options["mount"] = options
                return self

            @contextlib.contextmanager
            def batch_upload(self):
                yield Batch()

            @staticmethod
            @contextlib.contextmanager
            def ephemeral(version=None):
                try:
                    yield Volume()
                finally:
                    fake.uploads.clear()
                    fake.events.append("volume deleted")

        class App:
            def __init__(self, name):
                pass

            def function(self, **options):
                fake.options.update(options)

                def wrap(function):
                    def remote(name, options):
                        fake.events.append("measure")
                        return fake.remote(name, options)

                    return types.SimpleNamespace(remote=remote)

                return wrap

            @contextlib.contextmanager
            def run(self):
                # As Modal's own: Ctrl-C ends the block without an exception.
                with contextlib.suppress(KeyboardInterrupt):
                    try:
                        yield
                    finally:
                        fake.events.append("app stopped")

        self.App = App
        self.Volume = Volume
        self.enable_output = contextlib.nullcontext


def measured(name, options):
    files = {BIN: b"bin", SIDECAR: b"sidecar"}
    return {"code": 0, "files": files, "gpu": "Tesla T4", "seconds": 1.0}


class ModalConversion(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.media = self.root / "media"
        self.media.mkdir()
        self.movie = self.media / MOVIE
        self.movie.write_bytes(b"movie")
        tools = self.root / "bin"
        tools.mkdir()
        mkvdovi = tools / "mkvdovi"
        mkvdovi.write_text(MKVDOVI)
        mkvdovi.chmod(mkvdovi.stat().st_mode | stat.S_IXUSR)
        for name, variable in (("mediainfo", "MEDIAINFO"), ("ffprobe", "FFPROBE")):
            (tools / name).write_text(f'#!/bin/sh\nprintf "%s" "${variable}"\n')
            (tools / name).chmod(0o755)
        self.calls = self.root / "calls"
        environment = {"PATH": f"{tools}:{os.environ['PATH']}", "CALLS": str(self.calls)}
        patch = mock.patch.dict(os.environ, environment)
        patch.start()
        self.addCleanup(patch.stop)
        self.modal = FakeModal()
        self.modal.remote = measured
        spec = importlib.util.spec_from_file_location("mkvdovi_modal", SCRIPT)
        self.script = importlib.util.module_from_spec(spec)
        with mock.patch.dict(sys.modules, {"modal": self.modal}):
            spec.loader.exec_module(self.script)

    def run_script(self, *options, source=None):
        self.err = io.StringIO()
        with contextlib.redirect_stderr(self.err), mock.patch.object(self.script.signal, "signal"):
            return self.script.main([str(source or self.movie), *options])

    def local_calls(self):
        if not self.calls.exists():
            return []
        return [line.split("|")[:-1] for line in self.calls.read_text().splitlines()]

    def names(self):
        return sorted(path.name for path in self.media.iterdir())

    def assert_nothing_left(self):
        self.assertEqual(self.modal.uploads, {})
        self.assertEqual(self.modal.events[-2:], ["app stopped", "volume deleted"])

    def test_measures_remotely_then_converts_here_with_the_same_options(self):
        seen = []

        def remote(name, options):
            seen.append((name, options, dict(self.modal.uploads)))
            return measured(name, options)

        self.modal.remote = remote
        self.assertEqual(self.run_script("--keep-source", "--trim-targets", "100,600"), 0)
        options = ["--keep-source", "--trim-targets", "100,600"]
        self.assertEqual(seen, [(MOVIE, options, {"/input": b"movie"})])
        self.assertEqual(
            self.local_calls(),
            [
                [str(self.movie), *options, "--measure-only", "--require-measurements"],
                [str(self.movie), *options, "--require-measurements"],
            ],
        )
        self.assertEqual(self.names(), [MOVIE, BIN, SIDECAR])
        self.assertEqual((self.media / BIN).read_bytes(), b"bin")
        self.assertEqual((self.media / SIDECAR).read_bytes(), b"sidecar")
        self.assert_nothing_left()

    def test_measure_only_stops_after_checking_the_files(self):
        self.assertEqual(self.run_script("--measure-only"), 0)
        last = [str(self.movie), "--measure-only", "--require-measurements"]
        self.assertEqual(self.local_calls()[-1], last)
        self.assertNotIn([str(self.movie), "--require-measurements"], self.local_calls())

    def test_usable_measurements_or_a_refused_file_never_reach_modal(self):
        (self.media / BIN).write_bytes(b"old")
        (self.media / SIDECAR).write_bytes(b"old")
        self.assertEqual(self.run_script(), 0)
        self.assertEqual(self.modal.events, [])
        (self.media / BIN).unlink()
        with mock.patch.dict(os.environ, {"CHECK_STATUS": "1"}):
            self.assertEqual(self.run_script(), 1)
        self.assertIn("reason from mkvdovi", self.err.getvalue())
        self.assertEqual(self.modal.events, [])

    def test_a_failed_remote_run_leaves_the_source_alone_and_nothing_uploaded(self):
        def lost(name, options):
            raise ConnectionError("network gone")

        incomplete = {"code": 0, "files": {BIN: b"bin"}, "gpu": "T4", "seconds": 1.0}
        failed = {"code": 1, "files": {}, "gpu": "T4", "seconds": 1.0}
        cases = [
            (lost, "ConnectionError: network gone"),
            (lambda name, options: failed, "exit status 1"),
            (lambda name, options: incomplete, "returned no " + SIDECAR),
        ]
        for remote, reason in cases:
            with self.subTest(reason=reason):
                self.modal.remote = remote
                self.assertEqual(self.run_script(), 1)
                self.assertIn(reason, self.err.getvalue())
                self.assertEqual(self.names(), [MOVIE])
                self.assertNotIn([str(self.movie), "--require-measurements"], self.local_calls())
                self.assert_nothing_left()

    def test_ctrl_c_deletes_the_upload(self):
        def interrupted(name, options):
            raise KeyboardInterrupt

        self.modal.remote = interrupted
        self.assertEqual(self.run_script(), 130)
        self.assertEqual(self.names(), [MOVIE])
        self.assert_nothing_left()

    def test_ctrl_c_during_the_upload_never_measures(self):
        self.modal.on_upload = mock.Mock(side_effect=KeyboardInterrupt)
        self.assertEqual(self.run_script(), 130)
        self.assertNotIn("measure", self.modal.events)
        self.assert_nothing_left()

    def test_a_file_that_changes_during_the_upload_is_not_measured(self):
        self.modal.on_upload = lambda: self.movie.write_bytes(b"a longer movie")
        self.assertEqual(self.run_script(), 1)
        self.assertNotIn("measure", self.modal.events)
        self.assert_nothing_left()

    def test_a_stale_frame_count_is_refused_before_the_upload(self):
        probe = "avg_frame_rate=25/1\nduration=62.120000\n"
        for tagged, refused in (("101588", True), ("700", True), ("1550", False), ("", False)):
            with self.subTest(tagged=tagged):
                self.modal.events.clear()
                for name in (BIN, SIDECAR):
                    (self.media / name).unlink(missing_ok=True)
                with mock.patch.dict(os.environ, {"MEDIAINFO": tagged, "FFPROBE": probe}):
                    self.assertEqual(self.run_script(), int(refused))
                self.assertEqual("upload" in self.modal.events, not refused)
        with mock.patch.dict(os.environ, {"MEDIAINFO": "1550", "FFPROBE": "avg_frame_rate=0/0\n"}):
            (self.media / BIN).unlink()
            self.assertEqual(self.run_script(), 0)

    def test_usage_errors_stop_before_mkvdovi_runs(self):
        for options in (["--hwaccel", "none"], ["--require-gpu"], ["other.mkv"], ["--hwaccel=none"]):
            with self.subTest(options=options):
                self.assertEqual(self.run_script(*options), 2)
        self.assertEqual(self.run_script(source=self.media / "missing.mkv"), 2)
        self.assertEqual(self.local_calls(), [])

    def test_an_old_mkvdovi_is_refused(self):
        with mock.patch.dict(os.environ, {"HELP": "--hwaccel"}):
            self.assertEqual(self.run_script(), 1)
        self.assertEqual(self.local_calls(), [])
        self.assertEqual(self.modal.events, [])

    def test_a_look_file_becomes_auto_on_the_gpu_side_only(self):
        remote = self.script.remote_options
        self.assertEqual(remote(["--look", "my.json", "-v"]), ["--look", "auto", "-v"])
        self.assertEqual(remote(["--look=my.json"]), ["--look=auto"])
        self.assertEqual(remote(["--look", "off"]), ["--look", "off"])
        self.assertEqual(remote(["--look=l3", "x.json"]), ["--look=l3", "x.json"])

    def test_the_gpu_command_repeats_no_option_of_the_user(self):
        # mkvdovi refuses a flag that is given twice.
        commands = []

        def run(command, **kwargs):
            commands.append(command)
            return subprocess.CompletedProcess(command, 0, stdout="Tesla T4\n")

        options = ["--keep-source", "--verify", "--mdfix"]
        with mock.patch("subprocess.run", run), mock.patch.object(Path, "symlink_to"):
            result = self.script.measure("never-there.mkv", options)
        command = commands[-1]
        self.assertEqual(command[:2], ["mkvdovi", "/tmp/job/never-there.mkv"])
        self.assertEqual(len(command), len(set(command)), command)
        for flag in ("--measure-only", "--require-gpu", *options):
            self.assertIn(flag, command)
        self.assertEqual((result["gpu"], result["code"], result["files"]), ("Tesla T4", 0, {}))

    def test_the_gpu_function_mounts_the_upload_read_only(self):
        self.run_script()
        self.assertEqual(self.modal.options["mount"], {"read_only": True})
        self.assertEqual(self.modal.options["gpu"][0], "T4")

    def test_outside_a_checkout_the_release_of_the_local_mkvdovi_is_checked_and_used(self):
        with mock.patch.object(self.script, "checkout_root", return_value=None):
            self.assertEqual(self.run_script(), 0)
        commands = " ".join(
            str(arg) for name, args, _ in self.modal.Image.calls if name == "run_commands" for arg in args
        )
        self.assertIn("/releases/download/v9.8.7", commands)
        self.assertIn("SHA256SUMS | sha256sum -c -", commands)
        self.assertNotIn("cargo build", commands)

    def test_a_checkout_sends_tracked_build_inputs_and_nothing_else(self):
        root = self.root / "repo"
        for name in ("mkvdovi/Cargo.toml", "mkvdovi/secret.env", "docs/a.md", "Cargo.toml"):
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(name)
        git = ["git", "-C", str(root)]
        subprocess.run([*git, "init", "-q"], check=True)
        subprocess.run([*git, "add", "mkvdovi/Cargo.toml", "docs/a.md", "Cargo.toml"], check=True)
        stage = self.root / "stage"
        self.script.stage_build_inputs(root, stage)
        staged = sorted(str(p.relative_to(stage)) for p in stage.rglob("*") if p.is_file())
        self.assertEqual(staged, ["Cargo.toml", "mkvdovi/Cargo.toml"])

    def test_the_tool_pins_are_those_of_ci(self):
        action = (REPO / ".github/actions/setup-test-tools/action.yml").read_text()
        for tool, version, sha256 in self.script.TOOLS:
            self.assertIn(f"{tool.upper()}_VERSION: {version}\n", action)
            self.assertIn(f"{tool.upper()}_SHA256: {sha256}\n", action)


if __name__ == "__main__":
    unittest.main()
