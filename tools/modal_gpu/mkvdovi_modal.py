# /// script
# requires-python = ">=3.11"
# dependencies = ["modal>=1.6,<2"]
# ///
"""Convert an MKV to Dolby Vision with the GPU work done on Modal (ROADMAP E19.3).

    uv run tools/modal_gpu/mkvdovi_modal.py movie.mkv [mkvdovi options]
    uv run tools/modal_gpu/mkvdovi_modal.py movie.mkv --measure-only

The measuring pass is the slow part of a conversion without an NVIDIA GPU. This script sends the
file to a Modal GPU for that pass only, fetches the two small measurement files beside the input,
and converts here with the local mkvdovi, which never encodes video. The options are mkvdovi's own.

Nothing is uploaded when the local mkvdovi refuses the file, or when usable measurements are there
already. The upload goes to a temporary Volume in the Modal account of the token in use
(`modal token info`). This script deletes it there after the measuring pass, an error or Ctrl-C;
when the script is killed, Modal drops the Volume by itself within minutes. The source file is only ever touched by the local mkvdovi, which deletes it after a successful
conversion unless --keep-source is given.

In a checkout the GPU side runs that checkout's code; elsewhere, the release of the local mkvdovi.

Exit status: the local mkvdovi's, or 1 when the Modal part failed, 2 for a usage error and 130
after Ctrl-C.
"""

import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import modal

REPOSITORY = "https://github.com/tinof/hdr-analyze"
# mkvdovi's exit status when only the measurements are missing.
MEASUREMENTS_REQUIRED = 66
# Cheapest first; Modal takes the first one it can get. The measurements do not depend on it.
GPUS = ["T4", "L4", "A10"]
CPUS = 4
MEMORY_MIB = 8192
TIMEOUT_SECONDS = 3 * 3600
# What the GPU side builds from in a checkout, so that a docs edit does not rebuild it.
BUILD_INPUTS = (
    ".cargo",
    "Cargo.lock",
    "Cargo.toml",
    "dovi84_composer",
    "dovi_rpu_builder",
    "hdr_analyzer_mvp",
    "mkvdovi",
    "verifier",
)
# This script sets these itself, or they have no meaning here.
OWN_OPTIONS = ("--hwaccel", "--require-gpu", "--require-measurements", "--legacy-madvr-l1")
# The pins of .github/actions/setup-test-tools: name, version and SHA-256 of the archive.
TOOLS = (
    ("dovi_tool", "2.3.4", "1844258e13c26607b32224bf1fa82b595d3b35949f5467405fda560daad32b3f"),
    ("hdr10plus_tool", "1.7.2", "06385f37a639d61ba21d4be3150c863846933bc3b58110e094d8fc8f1c2249f2"),
)


class Failure(Exception):
    """A reason to stop, for the user."""


def say(message: str) -> None:
    print(f"[modal] {message}", file=sys.stderr, flush=True)


def parse(argv: list[str]) -> tuple[Path, list[str], bool]:
    """The input, mkvdovi's options without --measure-only, and whether that was given."""
    if not argv or argv[0].startswith("-"):
        raise Failure("the input file comes first: mkvdovi_modal.py movie.mkv [mkvdovi options]")
    # Not resolved: the measurements are tied to the name the file has here.
    source = Path(os.path.abspath(argv[0]))
    if not source.is_file():
        raise Failure(f"no such file: {source}")
    options = [option for option in argv[1:] if option != "--measure-only"]
    for option in options:
        if option == "--":
            raise Failure("--: not available here; every argument after the file is an option")
        if option.split("=", 1)[0] in OWN_OPTIONS:
            raise Failure(f"{option}: not available here; this script decides where to measure")
        if option.lower().endswith(".mkv"):
            raise Failure(f"{option}: one input file per run")
    return source, options, "--measure-only" in argv[1:]


def remote_options(options: list[str]) -> list[str]:
    """The options for the GPU side: a look file stays here, and needs what `auto` needs."""
    remote = []
    after_look = False
    for option in options:
        if after_look and option not in ("auto", "l3", "off"):
            option = "auto"
        elif option.startswith("--look=") and option[7:] not in ("auto", "l3", "off"):
            option = "--look=auto"
        after_look = option == "--look"
        remote.append(option)
    return remote


def local_mkvdovi() -> tuple[str, str]:
    """The path and version of the local mkvdovi, which must know the flags used here."""
    path = shutil.which("mkvdovi")
    if path is None:
        raise Failure("mkvdovi is not on PATH; install it first (docs/INSTALLATION.md)")
    help_text = subprocess.run([path, "--help"], capture_output=True, text=True, check=False).stdout
    if "--require-measurements" not in help_text or "--measure-only" not in help_text:
        raise Failure(f"{path} has no --measure-only and --require-measurements; update it")
    out = subprocess.run([path, "--version"], capture_output=True, text=True, check=False).stdout
    version = re.search(r"\d+\.\d+\.\d+\S*", out)
    if version is None:
        raise Failure(f"{path} --version names no version: {out.strip()!r}")
    return path, version.group(0)


def link(target: Path, at: Path) -> None:
    """A symbolic link, or a hard link where Windows does not allow one."""
    try:
        at.symlink_to(target)
    except OSError:
        try:
            os.link(target, at)
        except OSError as error:
            raise Failure(f"{target.parent} allows neither symbolic nor hard links: {error}") from error


def check(mkvdovi: str, source: Path, options: list[str], measure_only: bool):
    """Ask mkvdovi whether a conversion could start now. It converts and analyzes nothing.

    The two flags come first: after an option of the user they could be read as something else,
    and the check would be a conversion.
    """

    def ask(path: Path) -> subprocess.CompletedProcess:
        return subprocess.run(
            [mkvdovi, "--measure-only", "--require-measurements", str(path), *options],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            check=False,
        )

    if not measure_only:
        return ask(source)
    # A converted file beside the input ends this check, as it ends a conversion. A run that only
    # measures goes on, so it asks in a folder that has links to the input and its measurements.
    with tempfile.TemporaryDirectory(dir=source.parent, prefix=".mkvdovi-modal-") as folder:
        for path in (source, *result_paths(source)):
            if path.is_file():
                link(path, Path(folder) / path.name)
        return ask(Path(folder) / source.name)


def needs_measuring(mkvdovi: str, source: Path, options: list[str], measure_only: bool) -> bool:
    """Ask the local mkvdovi, before anything is uploaded or paid for."""
    run = check(mkvdovi, source, options, measure_only)
    if run.returncode not in (0, MEASUREMENTS_REQUIRED):
        print(run.stdout, file=sys.stderr)
        raise Failure("the local mkvdovi refuses this file (see above); nothing was uploaded")
    return run.returncode == MEASUREMENTS_REQUIRED


def result_paths(source: Path) -> tuple[Path, Path]:
    """Where mkvdovi looks for the measurements of `source`, and their sidecar."""
    binary = source.parent / f"{source.stem}_measurements.bin"
    return binary, binary.with_name(binary.name + ".l1.json")


def tool_output(*command: str) -> str:
    try:
        return subprocess.run(command, capture_output=True, text=True, check=False).stdout
    except OSError:
        return ""


def video_frame_count(source: Path) -> int | None:
    """The frame count the GPU side will read for the first video track: MediaInfo's, or where it
    is not installed the statistics tag it takes the count from."""
    try:
        tracks = json.loads(tool_output("mediainfo", "--Output=JSON", str(source)))["media"]["track"]
        return int(next(track for track in tracks if track["@type"] == "Video")["FrameCount"])
    except (ValueError, KeyError, TypeError, StopIteration):
        pass
    entries = "stream_tags=NUMBER_OF_FRAMES,NUMBER_OF_FRAMES-eng"
    probe = ("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", entries)
    tag = re.search(r"NUMBER_OF_FRAMES\S*=(\d+)", tool_output(*probe, str(source)))
    return int(tag[1]) if tag else None


def check_frame_count_tag(source: Path) -> None:
    """Refuse a frame count that cannot be true: mkvdovi would refuse the paid measurements.

    A cut can keep the statistics tags of the longer file it came from. Only a count the file is too
    short for is refused, because an audio track can be longer than the video.
    """
    tagged = video_frame_count(source)
    entries = "stream=avg_frame_rate:format=duration"
    probe = ("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", entries)
    out = tool_output(*probe, "-of", "default=noprint_wrappers=1", str(source))
    rate = re.search(r"avg_frame_rate=(\d+)/([1-9]\d*)", out)
    duration = re.search(r"duration=(\d+\.?\d*)", out)
    if tagged is None or rate is None or duration is None:
        return
    most = float(duration[1]) * int(rate[1]) / int(rate[2])
    if most > 0 and tagged > 1.1 * most + 10:
        raise Failure(
            f"the file's tags claim {tagged} video frames, but it holds at most about {most:.0f};"
            " remove them, then convert the new file: mkvmerge --no-track-tags"
            f" -o fixed.mkv {shlex.quote(source.name)}"
        )


def checkout_root(script: Path = Path(__file__)) -> Path | None:
    """The git checkout this script lies in, if it lies in one. A source archive is none."""
    parents = script.resolve().parents
    root = parents[2] if len(parents) > 2 else None
    if root is None or not (root / "mkvdovi" / "Cargo.toml").is_file():
        return None
    return root if tool_output("git", "-C", str(root), "ls-files", "mkvdovi/Cargo.toml") else None


def stage_build_inputs(root: Path, stage: Path) -> None:
    """Copy the git-tracked build inputs as they are in the working tree."""
    out = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z", "--", *BUILD_INPUTS],
        capture_output=True,
        check=True,
    )
    for name in filter(None, out.stdout.split(b"\0")):
        path = root / os.fsdecode(name)
        if path.is_file():
            target = stage / os.fsdecode(name)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)


def base_image() -> modal.Image:
    """Ubuntu 24.04 with the tools mkvdovi runs, and this host's Python for the function."""
    image = modal.Image.from_registry(
        "ubuntu:24.04", add_python=f"{sys.version_info.major}.{sys.version_info.minor}"
    ).apt_install("ca-certificates", "curl", "ffmpeg", "mediainfo", "mkvtoolnix")
    for tool, version, sha256 in TOOLS:
        archive = f"{tool}-{version}-x86_64-unknown-linux-musl.tar.gz"
        url = f"https://github.com/quietvoid/{tool}/releases/download/{version}/{archive}"
        image = image.run_commands(
            f"curl -fsSL -o /tmp/tool.tar.gz {url}"
            f" && echo '{sha256}  /tmp/tool.tar.gz' | sha256sum -c -"
            " && tar -xzf /tmp/tool.tar.gz -C /usr/local/bin && rm /tmp/tool.tar.gz"
            f" && {tool} --version"
        )
    return image


def checkout_image(stage: Path) -> modal.Image:
    """The staged source, built with the cuda feature as the Linux x64 release archive is."""
    return (
        base_image()
        .apt_install(
            "build-essential",
            "clang",
            "libavcodec-dev",
            "libavformat-dev",
            "libavutil-dev",
            "libclang-dev",
            "libswscale-dev",
            "pkg-config",
        )
        .run_commands(
            "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs"
            " | sh -s -- -y --profile minimal --default-toolchain stable"
        )
        .add_local_dir(str(stage), "/src", copy=True)
        .run_commands(
            # RUSTFLAGS over the repo's `-C target-cpu=native`: the image builder's CPU is not the
            # GPU host's. The analyzer with CUDA is built last, over the one without.
            "cd /src && export RUSTFLAGS='' && . /root/.cargo/env"
            " && cargo build --release --locked -p mkvdovi"
            " && cargo build --release --locked -p hdr_analyzer_mvp --features cuda"
            " && cp target/release/mkvdovi target/release/hdr_analyzer_mvp /usr/local/bin/"
            " && rm -rf /src/target",
            "mkvdovi --version && hdr_analyzer_mvp --version | grep -F +cuda",
        )
    )


def release_image(version: str) -> modal.Image:
    """The Linux x64 archive of the release, checked against its SHA256SUMS.

    From v0.10.1 the archive brings the analyzer's FFmpeg libraries, which the analyzer looks for in
    ../lib/hdr-analyze. Earlier archives have no such folder and use the image's FFmpeg.
    """
    archive = f"hdr-analyze-v{version}-x86_64-unknown-linux-gnu.tar.gz"
    url = f"{REPOSITORY}/releases/download/v{version}"
    return base_image().run_commands(
        f"mkdir /tmp/release && cd /tmp/release && curl -fsSL -O {url}/{archive} -O {url}/SHA256SUMS"
        f" && grep -F ' {archive}' SHA256SUMS | sha256sum -c -"
        f" && tar -xzf {archive}"
        " && find . -type f \\( -name mkvdovi -o -name hdr_analyzer_mvp \\)"
        " -exec install -m 755 -t /usr/local/bin {} +"
        " && find . -type d -path '*/lib/hdr-analyze' -exec cp -R {} /usr/local/lib/ ';'"
        " && cd / && rm -rf /tmp/release",
        "mkvdovi --version && hdr_analyzer_mvp --version | grep -F +cuda",
    )


def measure(name: str, options: list[str], upload: str = "/job/input", at: str = "/tmp/job") -> dict:
    """In the container: measure the uploaded file under its own name, on the GPU or not at all."""
    import os
    import subprocess
    import time
    from pathlib import Path

    query = ["nvidia-smi", "--query-gpu=name", "--format=csv,noheader"]
    gpu = subprocess.run(query, capture_output=True, text=True, check=True).stdout.strip()
    # A link, so that temporary files and results go to the fast local disk.
    work = Path(at)
    work.mkdir(exist_ok=True)
    source = work / name
    if not source.is_symlink():
        source.symlink_to(upload)
    started = time.monotonic()
    # --measure-only keeps the source, and the upload is mounted read-only.
    command = ["mkvdovi", "--measure-only", "--hwaccel", "cuda", "--require-gpu"]
    command += [str(source), *options]
    code = subprocess.run(command, check=False).returncode
    stem = os.path.splitext(name)[0]
    files = {}
    for result in (f"{stem}_measurements.bin", f"{stem}_measurements.bin.l1.json"):
        if (work / result).is_file():
            files[result] = (work / result).read_bytes()
    return {"code": code, "files": files, "gpu": gpu, "seconds": time.monotonic() - started}


def delete_upload(volume: modal.Volume) -> None:
    """Delete the file now; the Volume itself goes when Modal sees that this script has ended."""
    try:
        volume.remove_file("/input")
    except Exception:  # not uploaded yet, or no network
        say("Modal deletes what was uploaded within minutes.")
    else:
        say("The upload is deleted.")


def measure_on_modal(source: Path, options: list[str], image: modal.Image) -> dict:
    """Upload, measure and fetch. The Volume and the app exist only inside this call."""
    before = source.stat()
    result = None
    # Modal drops an ephemeral Volume when this process stops renewing it, however it ends.
    with modal.enable_output(), modal.Volume.ephemeral(version=2) as volume:
        app = modal.App("mkvdovi-measure")
        run = app.function(
            image=image,
            gpu=GPUS,
            cpu=CPUS,
            memory=MEMORY_MIB,
            timeout=TIMEOUT_SECONDS,
            volumes={"/job": volume.with_mount_options(read_only=True)},
            serialized=True,
        )(measure)
        try:
            with app.run():
                say(f"Uploading {before.st_size / 1e9:.2f} GB to a temporary Volume...")
                started = time.monotonic()
                with volume.batch_upload() as batch:
                    batch.put_file(str(source), "/input")
                seconds = max(time.monotonic() - started, 0.001)
                say(f"Uploaded in {seconds:.0f} s ({before.st_size / 1e6 / seconds:.0f} MB/s).")
                after = source.stat()
                if (after.st_size, after.st_mtime_ns) != (before.st_size, before.st_mtime_ns):
                    raise Failure("the input changed during the upload")
                result = run.remote(source.name, options)
        finally:
            delete_upload(volume)
    if result is None:  # app.run() swallows Ctrl-C and only ends its block
        raise KeyboardInterrupt
    say(f"Measured on {result['gpu']} in {result['seconds']:.0f} s.")
    return result


def save_results(source: Path, result: dict) -> None:
    """Write the two files beside the input, each in one step."""
    names = [path.name for path in result_paths(source)]
    if result["code"] != 0:
        raise Failure(f"mkvdovi failed on the GPU with exit status {result['code']} (see above)")
    missing = [name for name in names if not result["files"].get(name)]
    if missing:
        raise Failure(f"the GPU side returned no {' and no '.join(missing)}")
    # An old sidecar must never stand beside new measurements.
    (source.parent / names[1]).unlink(missing_ok=True)
    for name in names:
        handle, temporary = tempfile.mkstemp(dir=source.parent, prefix=".mkvdovi-modal-")
        try:
            with os.fdopen(handle, "wb") as file:
                file.write(result["files"][name])
            os.chmod(temporary, 0o644)
            os.replace(temporary, source.parent / name)
        except BaseException:
            Path(temporary).unlink(missing_ok=True)
            raise


def convert(argv: list[str]) -> int:
    source, options, measure_only = parse(argv)
    mkvdovi, version = local_mkvdovi()
    say("Checking the file and any measurements beside it...")
    if needs_measuring(mkvdovi, source, options, measure_only):
        check_frame_count_tag(source)
        with tempfile.TemporaryDirectory(prefix="mkvdovi-modal-") as stage:
            root = checkout_root()
            if root:
                stage_build_inputs(root, Path(stage))
                image = checkout_image(Path(stage))
            else:
                image = release_image(version)
            try:
                result = measure_on_modal(source, remote_options(options), image)
            except (Failure, KeyboardInterrupt):
                raise
            except Exception as error:  # any Modal, network or container error
                raise Failure(f"Modal: {type(error).__name__}: {error}") from error
        save_results(source, result)
    else:
        say("Nothing to measure; Modal is not used.")
    if measure_only:
        run = check(mkvdovi, source, options, measure_only)
        if run.returncode != 0:
            print(run.stdout, file=sys.stderr)
            raise Failure("a conversion cannot use the measurements (see above)")
        say("Done. A conversion of this file needs no measuring now.")
        return 0
    command = [mkvdovi, "--require-measurements", str(source), *options]
    return subprocess.run(command, check=False).returncode


def main(argv: list[str]) -> int:
    if argv in (["-h"], ["--help"]):
        print(__doc__)
        return 0
    # A stopped terminal or service ends the run as Ctrl-C does, so the app stops too.
    # Under nohup SIGHUP is ignored, and stays so.
    for name in ("SIGTERM", "SIGHUP"):
        number = getattr(signal, name, None)
        if number is not None and signal.getsignal(number) is not signal.SIG_IGN:
            signal.signal(number, signal.default_int_handler)
    try:
        parse(argv)
    except Failure as failure:
        say(f"Error: {failure}.")
        return 2
    try:
        return convert(argv)
    except Failure as failure:
        say(f"Error: {failure}. The source file is untouched.")
        return 1
    except KeyboardInterrupt:
        say("Interrupted.")
        return 130


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
