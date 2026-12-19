"""Tests of tools/modal_gpu/mkvdovi_modal.py without Modal, network, GPU or media.

    python3 tools/modal_gpu/tests/mkvdovi_modal_tests.py

A stand-in replaces the `modal` package and runs the "remote" function's test double; a shell
script stands in for mkvdovi and writes down how it was called.
"""

import contextlib
import importlib.util
import io
import os
import signal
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
movie= measure= require=
for a in "$@"; do case "$a" in --) break;; --measure-only) measure=1;; --require-measurements) require=1;; *.mkv) movie=$a;; esac; done
[ -n "$require" ] || { echo "a conversion without measurements"; rm -f "$movie"; exit 0; }
stem="${movie%.mkv}"
if [ -e "$stem.DV.mkv" ]; then echo "Output file '$stem.DV.mkv' already exists. Skipping."; exit 0; fi
if [ -n "$NOTHING_TO_MEASURE" ]; then exit 0; fi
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
        self.offline = False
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

            def remove_file(self, path):
                if fake.offline:
                    raise ConnectionError("offline")
                del fake.uploads[path]
                fake.events.append("upload deleted")

            @contextlib.contextmanager
            def batch_upload(self):
                yield Batch()

            @staticmethod
            @contextlib.contextmanager
            def ephemeral(version=None):
                try:
                    yield Volume()
                finally:
                    # Modal drops it minutes later, so nothing is cleared here.
                    fake.events.append("volume released")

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
        self.assertEqual(self.modal.events[-1], "volume released")
        self.assertIn("app stopped", self.modal.events)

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
                ["--measure-only", "--require-measurements", str(self.movie), *options],
                ["--require-measurements", str(self.movie), *options],
            ],
        )
        self.assertEqual(self.names(), [MOVIE, BIN, SIDECAR])
        self.assertEqual((self.media / BIN).read_bytes(), b"bin")
        self.assertEqual((self.media / SIDECAR).read_bytes(), b"sidecar")
        self.assert_nothing_left()

    def test_measure_only_stops_after_checking_the_files(self):
        self.assertEqual(self.run_script("--measure-only"), 0)
        self.assertEqual(self.names(), [MOVIE, BIN, SIDECAR])
        for call in self.local_calls():
            self.assertEqual(call[:2], ["--measure-only", "--require-measurements"])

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
                self.assertNotIn(["--require-measurements", str(self.movie)], self.local_calls())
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
        info = '{"media": {"track": [{"@type": "General"}, {"@type": "Video", "FrameCount": "%s"}, %s]}}'
        second = '{"@type": "Video", "FrameCount": "1550"}'
        for name, mediainfo, ffprobe, refused in (
            ("a cut with the tags of the film", info % (101588, second), probe, True),
            ("a true count, two video tracks", info % (1550, second), probe, False),
            ("audio longer than the video", info % (700, second), probe, False),
            ("only ffprobe", "", probe + "TAG:NUMBER_OF_FRAMES-eng=101588\n", True),
            ("no count at all", "", probe, False),
            ("no frame rate", info % (1550, second), "avg_frame_rate=0/0\n", False),
        ):
            with self.subTest(name):
                self.modal.events.clear()
                for result in (BIN, SIDECAR):
                    (self.media / result).unlink(missing_ok=True)
                with mock.patch.dict(os.environ, {"MEDIAINFO": mediainfo, "FFPROBE": ffprobe}):
                    self.assertEqual(self.run_script(), int(refused), self.err.getvalue())
                self.assertEqual("upload" in self.modal.events, not refused)

    def test_a_converted_file_ends_a_conversion_but_not_a_measuring_run(self):
        converted = self.media / (self.movie.stem + ".DV.mkv")
        converted.write_bytes(b"converted")
        everything = sorted([MOVIE, converted.name, BIN, SIDECAR])
        self.assertEqual(self.run_script(), 0)
        self.assertEqual(self.modal.events, [])
        self.assertEqual(self.run_script("--measure-only"), 0)
        self.assertEqual(self.names(), everything)
        # Measured already, so nothing is uploaded a second time.
        self.modal.events.clear()
        self.assertEqual(self.run_script("--measure-only"), 0)
        self.assertEqual(self.modal.events, [])
        self.assertEqual(self.names(), everything)

    def test_measure_only_works_where_symbolic_links_are_not_allowed(self):
        # Windows, for a user without Developer Mode.
        denied = OSError(1314, "A required privilege is not held by the client")
        with mock.patch.object(Path, "symlink_to", side_effect=denied):
            self.assertEqual(self.run_script("--measure-only"), 0, self.err.getvalue())
            self.assertEqual(self.names(), [MOVIE, BIN, SIDECAR])
            with mock.patch.object(os, "link", side_effect=denied):
                self.assertEqual(self.run_script("--measure-only"), 1)
        self.assertIn("neither symbolic nor hard links", self.err.getvalue())
        self.assertEqual(self.movie.read_bytes(), b"movie")

    def test_an_input_without_anything_to_measure_is_not_uploaded(self):
        (self.media / (self.movie.stem + ".DV.mkv")).write_bytes(b"converted")
        with mock.patch.dict(os.environ, {"NOTHING_TO_MEASURE": "1"}):
            self.assertEqual(self.run_script("--measure-only"), 0)
        self.assertEqual(self.modal.events, [])

    def test_a_separator_cannot_turn_the_check_into_a_conversion(self):
        self.assertEqual(self.run_script("--measure-only", "--"), 2)
        self.assertEqual(self.local_calls(), [])
        # The order holds it too: no option of the user comes before the flags.
        for measure_only in (False, True):
            self.script.check(str(self.root / "bin" / "mkvdovi"), self.movie, ["--"], measure_only)
        self.assertTrue(self.movie.exists())

    def test_a_stop_signal_cleans_up_as_ctrl_c_does(self):
        number = signal.SIGTERM
        self.addCleanup(signal.signal, number, signal.getsignal(number))
        self.addCleanup(signal.signal, signal.SIGHUP, signal.getsignal(signal.SIGHUP))
        signal.signal(signal.SIGHUP, signal.SIG_IGN)  # as under nohup

        def stopped(name, options):
            os.kill(os.getpid(), signal.SIGHUP)
            os.kill(os.getpid(), number)
            self.fail("the signal did not stop the run")

        self.modal.remote = stopped
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(self.script.main([str(self.movie)]), 130)
        self.assertEqual(signal.getsignal(signal.SIGHUP), signal.SIG_IGN)
        self.assert_nothing_left()

    def test_a_failed_deletion_is_not_reported_as_done(self):
        self.modal.offline = True
        self.assertEqual(self.run_script(), 0)
        self.assertIn("Modal deletes what was uploaded within minutes", self.err.getvalue())
        self.assertNotIn("The upload is deleted", self.err.getvalue())

    def test_a_source_archive_is_no_checkout(self):
        root = self.root / "hdr-analyze-0.10.0"
        script = root / "tools" / "modal_gpu" / "mkvdovi_modal.py"
        for path in (script, root / "mkvdovi" / "Cargo.toml"):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("")
        self.assertIsNone(self.script.checkout_root(script))
        git = ["git", "-C", str(root)]
        subprocess.run([*git, "init", "-q"], check=True)
        subprocess.run([*git, "add", "."], check=True)
        self.assertEqual(self.script.checkout_root(script), root.resolve())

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

    def test_the_gpu_side_measures_the_upload_under_its_name_and_returns_both_files(self):
        # mkvdovi refuses a flag that is given twice.
        commands = []

        def run(command, **kwargs):
            commands.append(command)
            if command[0] == "mkvdovi":
                source = Path(next(part for part in command if part.endswith(".mkv")))
                self.assertEqual(source.read_bytes(), b"the upload")
                (source.parent / BIN).write_bytes(b"bin")
                (source.parent / SIDECAR).write_bytes(b"sidecar")
            return subprocess.CompletedProcess(command, 0, stdout="Tesla T4\n")

        upload = self.root / "input"
        upload.write_bytes(b"the upload")
        work = self.root / "job"
        options = ["--keep-source", "--verify", "--mdfix"]
        with mock.patch("subprocess.run", run):
            result = self.script.measure(MOVIE, options, str(upload), str(work))
        command = commands[-1]
        self.assertIn(str(work / MOVIE), command)
        self.assertEqual(len(command), len(set(command)), command)
        for flag in ("--measure-only", "--require-gpu", *options):
            self.assertIn(flag, command)
        self.assertEqual(command[command.index("--hwaccel") + 1], "cuda")
        self.assertEqual((result["gpu"], result["code"]), ("Tesla T4", 0))
        self.script.save_results(self.movie, result)
        self.assertEqual(self.names(), [MOVIE, BIN, SIDECAR])

    def test_the_gpu_side_looks_where_the_upload_goes(self):
        defaults = self.script.measure.__defaults__
        self.run_script()
        mount = next(iter(self.modal.options["volumes"]))
        self.assertEqual(defaults[0], f"{mount}/input")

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

    def test_the_release_image_installs_the_analyzers_libraries_when_the_archive_has_them(self):
        self.script.release_image("1.2.3")
        command = next(c[1][0] for c in self.modal.Image.calls if "SHA256SUMS" in str(c[1]))
        install = command.split(" && tar -xzf ", 1)[1].split(" && ", 1)[1].split(" && cd /", 1)[0]
        for libraries in (True, False):
            with self.subTest(libraries=libraries), tempfile.TemporaryDirectory() as temp:
                top, local = Path(temp, "x"), Path(temp, "local")
                archive = top / "hdr-analyze-v1.2.3-x86_64-unknown-linux-gnu"
                for folder in (archive / "bin", local / "bin", local / "lib"):
                    folder.mkdir(parents=True)
                for tool in ("mkvdovi", "hdr_analyzer_mvp", "verifier"):
                    (archive / "bin" / tool).write_text(tool)
                if libraries:
                    (archive / "lib/hdr-analyze").mkdir(parents=True)
                    (archive / "lib/hdr-analyze/libavutil.so.61").write_text("library")
                subprocess.run(
                    ["bash", "-ec", install.replace("/usr/local", str(local))], cwd=top, check=True
                )
                found = sorted(str(p.relative_to(local)) for p in local.rglob("*") if p.is_file())
                expected = ["bin/hdr_analyzer_mvp", "bin/mkvdovi"]
                self.assertEqual(
                    found, expected + ["lib/hdr-analyze/libavutil.so.61"] * libraries
                )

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
