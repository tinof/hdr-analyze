# /// script
# requires-python = ">=3.11"
# dependencies = ["modal>=1.6,<2"]
# ///
"""Run scripts/cuda-parity.sh on a Modal GPU, for hosts without an NVIDIA GPU (ROADMAP E19.6).

    scripts/gpu-parity.sh                  # a local GPU when there is one, else this script
    uv run tools/modal_gpu/parity.py       # always Modal

It sends the git-tracked files as they are in the working tree (uncommitted edits included) and
nothing else: no media, no untracked file. The container builds them, makes the synthetic clips
and runs the gate script unchanged. The app is ephemeral, so nothing stays deployed. It runs on the
Modal account of the token in use (`modal token info`) and costs GPU time.

Exit status: the gate script's own, or 2 when the gate could not run (no token, no GPU, a Modal
error), as the gate script uses 2 for a host that cannot run it.
"""

import io
import os
import subprocess
import sys
import tarfile
from pathlib import Path

CANNOT_RUN = 2

try:
    import modal
except Exception as error:  # a broken Modal config fails at import
    print(f"The gate did not run: {type(error).__name__}: {error}", file=sys.stderr)
    sys.exit(CANNOT_RUN)

GATE = "scripts/cuda-parity.sh"
# Cheapest first; Modal takes the first one it can get. Any NVIDIA GPU runs the PTX kernel.
GPUS = ["T4", "L4", "A10"]
CPUS = 8
MEMORY_MIB = 16384
TIMEOUT_SECONDS = 3600
SOURCE_ROOT = "/src"
# Where an untracked file would change what the gate builds or runs.
GATE_INPUTS = ("hdr_analyzer_mvp", "dovi84_composer", "scripts", "tools/l1_diff", ".cargo")


def host_toolchain() -> str:
    """This host's rustc version, so the container builds with the compiler used here."""
    try:
        out = subprocess.run(["rustc", "--version"], capture_output=True, text=True, check=True)
        return out.stdout.split()[1]
    except (OSError, subprocess.CalledProcessError, IndexError):
        return "stable"


def parity_image(toolchain: str) -> modal.Image:
    """Ubuntu 24.04 with FFmpeg 6.1 (CLI with libx265, development libraries) and Rust."""
    return (
        modal.Image.from_registry("ubuntu:24.04", add_python="3.13")
        .apt_install(
            "build-essential",
            "ca-certificates",
            "clang",
            "curl",
            "ffmpeg",
            "libavcodec-dev",
            "libavformat-dev",
            "libavutil-dev",
            "libclang-dev",
            "libswscale-dev",
            "pkg-config",
        )
        .run_commands(
            "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs"
            f" | sh -s -- -y --profile minimal --default-toolchain {toolchain}",
        )
        .env(
            {
                "PATH": "/root/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                # Over rust-toolchain.toml, which would download every cross target on each run.
                "RUSTUP_TOOLCHAIN": toolchain,
                # Over the repo's `-C target-cpu=native`: test what the release archives ship.
                "RUSTFLAGS": "",
                "CARGO_TERM_COLOR": "never",
            }
        )
    )


app = modal.App("hdr-analyze-gpu-parity")


@app.function(image=parity_image(host_toolchain()), gpu=GPUS, cpu=CPUS, memory=MEMORY_MIB, timeout=TIMEOUT_SECONDS)
def run_gate(source: bytes) -> int:
    """Unpack the source tree and run the gate script on this container's GPU."""
    root = Path(SOURCE_ROOT)
    root.mkdir(exist_ok=True)
    with tarfile.open(fileobj=io.BytesIO(source), mode="r:gz") as archive:
        archive.extractall(root, filter="tar")
    subprocess.run(["rustc", "--version"], check=True)
    query = ["nvidia-smi", "--query-gpu=name,driver_version", "--format=csv,noheader"]
    gpu = subprocess.run(query, capture_output=True, text=True, check=True).stdout.strip()
    print(f"GPU: {gpu}", flush=True)
    # Apart from the gate, whose own exit status would call a failed download a parity failure.
    subprocess.run(["cargo", "fetch", "--locked"], cwd=root, check=True)
    code = subprocess.run([f"./{GATE}"], cwd=root, check=False).returncode
    print(f"{GATE} on {gpu}: exit {code}", flush=True)
    return code


def git_files(root: Path, *options: str) -> list[str]:
    out = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z", *options], capture_output=True, check=True
    )
    return [os.fsdecode(name) for name in out.stdout.split(b"\0") if name]


def pack_tracked(root: Path) -> bytes:
    """The tracked files with their working-tree content; a file deleted there is left out."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for name in git_files(root):
            path = root / name
            if path.is_symlink() or path.is_file():
                archive.add(path, arcname=name, recursive=False)
    return buffer.getvalue()


def untracked_inputs(root: Path) -> list[str]:
    """Untracked, not ignored files that the gate would build or run if they were tracked."""
    return git_files(root, "--others", "--exclude-standard", "--", *GATE_INPUTS)


def main(argv: list[str]) -> int:
    if argv in (["-h"], ["--help"]):
        print(__doc__)
        return 0
    if argv:
        print(
            f"{' '.join(argv)}: the Modal run takes no arguments (it never uploads media);"
            f" --pq and --hlg need {GATE} on a GPU host",
            file=sys.stderr,
        )
        return CANNOT_RUN
    root = Path(__file__).resolve().parents[2]
    status = None
    try:
        untracked = untracked_inputs(root)
        if untracked:
            print("WARNING: untracked, so not part of this run (git add them first):", file=sys.stderr)
            for name in untracked:
                print(f"  {name}", file=sys.stderr)
        source = pack_tracked(root)
        print(f"Sending {len(source) / 1e6:.1f} MB of tracked source to Modal ({', '.join(GPUS)}).")
        with modal.enable_output(), app.run():
            status = run_gate.remote(source)
    except KeyboardInterrupt:
        pass
    except Exception as error:  # every git, Modal, network or container error means: no verdict
        print(f"The gate did not run: {type(error).__name__}: {error}", file=sys.stderr)
        return CANNOT_RUN
    if status is None:  # app.run() swallows Ctrl-C, so the block above can end without a verdict
        print("The gate did not run: interrupted", file=sys.stderr)
        return CANNOT_RUN
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
