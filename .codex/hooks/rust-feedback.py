"""Check Rust and CUDA changes made between Codex prompt submission and Stop."""
import hashlib
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile


def git(cwd, *args):
    return subprocess.check_output(["git", "-C", str(cwd), *args])


def snapshot(root):
    paths = git(root, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
    result = {}
    for raw in set(paths.split(b"\0")) - {b""}:
        name = os.fsdecode(raw)
        path = root / name
        if path.suffix not in {".rs", ".cu", ".ptx"} and (
            path.name not in {"Cargo.toml", "Cargo.lock", "rustfmt.toml", "clippy.toml"}
            and not name.endswith(".cargo/config.toml")
        ):
            continue
        if path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(root):
            result[name] = hashlib.sha256(path.read_bytes()).hexdigest()
    return result


def warn(message):
    print(json.dumps({"systemMessage": f"HDR Rust/CUDA feedback: {message}"}))


def main(event):
    kind = event.get("hook_event_name")
    if kind not in {"UserPromptSubmit", "Stop"}:
        return
    root = Path(os.fsdecode(git(event["cwd"], "rev-parse", "--show-toplevel").rstrip(b"\n"))).resolve()
    hook = root / ".claude/hooks/rust-check.sh"
    if not hook.is_file():
        return
    gitdir = Path(os.fsdecode(git(root, "rev-parse", "--absolute-git-dir").rstrip(b"\n")))
    session = hashlib.sha256(event["session_id"].encode()).hexdigest()
    baseline = gitdir / f"codex-rust-feedback-{session}.json"
    saved = json.loads(baseline.read_text(encoding="utf-8")) if baseline.exists() else {}
    deferred = set(saved.get("deferred", []))
    if kind == "UserPromptSubmit":
        baseline.write_text(
            json.dumps({"snapshot": snapshot(root), "deferred": sorted(deferred)}),
            encoding="utf-8",
        )
        return
    if "snapshot" not in saved:
        return
    baseline.unlink()
    before = saved["snapshot"]
    after = snapshot(root)
    touched = deferred | {p for p in before.keys() | after.keys() if before.get(p) != after.get(p)}
    if not touched:
        return
    if shutil.which("jq") is None:
        warn("jq is unavailable. Run the relevant gate explicitly.")
        return
    if any("\n" in name for name in touched):
        warn("A changed path contains a newline. Run the relevant gate explicitly.")
        return
    with tempfile.TemporaryDirectory(prefix="hdr-rust-feedback-") as directory:
        # Seed the shared check's scoped state without renewing Claude builder holds.
        state = Path(directory) / "claude-rust-check" / session
        state.mkdir(parents=True)
        (state / "files").write_text(
            "".join(f"{root / name}\n" for name in sorted(touched)), encoding="utf-8"
        )
        subprocess.run(["bash", str(hook), "stop-check"], cwd=root,
                       env=dict(os.environ, TMPDIR=directory),
                       input=json.dumps({"session_id": session}), text=True,
                       timeout=580, check=True)
        pending = state / "files"
        if pending.is_file():
            deferred = [Path(name).relative_to(root).as_posix()
                        for name in pending.read_text(encoding="utf-8").splitlines()]
            baseline.write_text(json.dumps({"deferred": deferred}), encoding="utf-8")
            warn("A builder holds this checkout. Feedback is deferred until a later turn.")



if __name__ == "__main__":
    try:
        main(json.load(sys.stdin))
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        warn(f"Check unavailable ({type(error).__name__}). Run the relevant gate explicitly.")
