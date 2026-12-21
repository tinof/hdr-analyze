#!/usr/bin/env python3
"""Convert one HDR10 title to Dolby Vision with the look Claude advises for it (ROADMAP WS4.10).

Runs three steps, each only when the one before it succeeded:

1. `mkvdovi INPUT --measure-only`: the analysis, or a check of the measurements already there.
2. look-advisor.py beside this script: the title's look file and its note.
3. `mkvdovi INPUT --look FILE`: the conversion.

    convert-with-look.py INPUT.mkv [--out LOOK.json] [--model opus] [--effort high] [--overwrite]
        [--mkvdovi PATH] [-- MKVDOVI FLAGS]

The flags after -- go to both mkvdovi runs, for example `-- --keep-source --verify`. As with
mkvdovi itself, a successful conversion deletes the source unless --keep-source is among them.
The look file defaults to <input stem>.advised.json beside the input.

When the advisor fails, the script never converts with another look on its own. On a terminal it
asks: try again, convert with --look auto, or stop. Without a terminal it stops.

Exit status: 0 converted; 1 stopped after the advisor failed or by several measurements of the
title; 2 refused before any work; 130 interrupted; otherwise the status of the mkvdovi run that failed.

Standard library only. Needs mkvdovi with its tools, and what look-advisor.py needs.
"""

import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

ADVISOR = Path(__file__).resolve().parent / "look-advisor.py"
# Set by this script, one per step.
OWN_FLAGS = ("--look", "--measure-only")
SIDECAR_VERSION = 9
# An HDR10+ title otherwise falls back to its own metadata with a warning, and gets no look then.
# Other titles ignore it.
HYBRID = ("--hdr10plus-l1", "hybrid")


def say(text):
    print(f"convert-with-look: {text}", file=sys.stderr, flush=True)


def parse_args(argv):
    split = argv.index("--") if "--" in argv else len(argv)
    parser = argparse.ArgumentParser(
        description="Analyze, advise a look and convert one HDR10 title (ROADMAP WS4.10).",
        epilog="Flags after -- go to mkvdovi, for example: -- --keep-source --verify",
    )
    parser.add_argument("input", type=Path, help="the HDR10 source (MKV)")
    parser.add_argument("--out", type=Path, help="the look file (<input stem>.advised.json)")
    parser.add_argument("--model", help="the advisor's Claude model")
    parser.add_argument("--effort", help="the advisor's Claude effort")
    parser.add_argument("--overwrite", action="store_true", help="replace the look file")
    parser.add_argument("--mkvdovi", default="mkvdovi", help="the mkvdovi to run")
    args = parser.parse_args(argv[:split])
    args.given = argv[split + 1 :]
    args.flags = joined(args.given)
    if args.out is None:
        args.out = args.input.with_name(f"{args.input.stem}.advised.json")
    return args


def joined(flags):
    """The flags with each value joined to its flag (`--hwaccel=none`), so that mkvdovi can never
    read a stray word after a flag as another input file, which it would convert."""
    result = []
    for flag in flags:
        if result and not flag.startswith("-") and result[-1].startswith("--") and (
            result[-1] != "--" and "=" not in result[-1]
        ):
            result[-1] += f"={flag}"
        else:
            result.append(flag)
    return result


def refusal(args):
    """Why nothing can start, before the analysis takes its time and the advisor costs money."""
    for flag in args.given:
        if flag.split("=", 1)[0] in OWN_FLAGS:
            return f"{flag} is set by this script; leave it out"
    for flag in args.flags:
        if flag in ("-", "--") or not flag.startswith("-"):
            return f"'{flag}' is no mkvdovi flag; this script converts one title"
    # mkvdovi would convert without a look, after the advisor was paid.
    if "--mdfix" in args.flags:
        return "--mdfix rebuilds a Dolby Vision file, which gets no look; run mkvdovi itself"
    if "--hdr10plus-l1 hdr10plus" in " ".join(args.flags).replace("=", " "):
        return "--hdr10plus-l1 hdr10plus measures nothing, so the title gets no look"
    if any(flag.split("=", 1)[0] == HYBRID[0] for flag in args.flags):
        return f"{HYBRID[0]} hybrid is set by this script; leave it out"
    if not args.input.is_file():
        return f"the input {args.input} is not a file"
    if shutil.which(args.mkvdovi) is None:
        return f"{args.mkvdovi} is not on PATH"
    if not args.out.parent.is_dir():
        return f"the folder of --out {args.out.parent} does not exist"
    # --out must not take the place of what the conversion reads or writes: mkvdovi would skip the
    # title as converted, or replace the look with its record.
    stem = args.input.stem
    taken = [args.input, args.input.with_name(f"{stem}.DV.mkv")]
    taken.append(args.input.with_name(f"{stem}.DV.look.json"))
    for measured in measurement_files(args):
        taken += [measured, l1_of(measured)]
    taken = {os.path.realpath(path) for path in taken}
    for path in (args.out, args.out.with_name(f"{args.out.stem}.advice.json")):
        if os.path.realpath(path) in taken:
            return f"--out would write {path}, a file of the conversion itself; name another"
    if args.out.is_dir():
        return f"{args.out} is a folder"
    if args.out.exists() and not args.overwrite:
        return (
            f"{args.out} exists; convert with it (mkvdovi --look), or pass --overwrite to ask for "
            "a new look"
        )
    # The advisor replaces its note only under --overwrite too.
    note = args.out.with_name(f"{args.out.stem}.advice.json")
    if note.exists() and not args.overwrite:
        return f"{note} exists; pass --overwrite to replace it"
    # mkvdovi would skip the file as converted, after the advisor was paid. A temp folder does not
    # help: it resumes only with the look it was made with, never with a new one.
    output = args.input.with_name(f"{args.input.stem}.DV.mkv")
    leftover = args.input.with_name(f"mkvdovi_temp_{args.input.stem}")
    if output.exists() and leftover.exists():
        return (
            f"{output} may be the unfinished output of an interrupted run ({leftover} is still "
            "there); run that mkvdovi command again to finish it, or remove both"
        )
    if output.exists():
        return f"{output} exists; the title is already converted"
    return None


def measurement_files(args):
    """The names mkvdovi looks for (mkvdovi/src/metadata/sidecar.rs `measurements_candidates`),
    its own output first."""
    stem, name = args.input.stem, args.input.name
    names = (
        f"{stem}_measurements.bin", f"{stem}.measurements", f"{name}.measurements",
        f"{stem}.mkv.measurements", "measurements.bin",
    )
    return [args.input.with_name(measured) for measured in dict.fromkeys(names)]


def l1_of(measured):
    return measured.with_name(f"{measured.name}.l1.json")


def stamp(args):
    """What tells whether a run wrote new measurements."""
    try:
        stat = l1_of(measurement_files(args)[0]).stat()
    except OSError:
        return None
    return stat.st_ino, stat.st_mtime_ns, stat.st_size


def sidecars(args, before):
    """The L1 sidecars mkvdovi can have accepted: the one its run just wrote, else those of this
    input that have their measurements file beside them. mkvdovi knows more reasons to pass one
    over (its quality, its estimator), so with several the choice is not guessed here."""
    if stamp(args) not in (None, before):
        return [l1_of(measurement_files(args)[0])]
    found = []
    for measured in measurement_files(args):
        path = l1_of(measured)
        if not measured.is_file():
            continue
        try:
            document = json.loads(path.read_bytes())
            source = document["source"]
            mine = (source["file_name"], source["size_bytes"]) == (
                args.input.name, args.input.stat().st_size
            )
            if mine and document["version"] == SIDECAR_VERSION:
                found.append(path)
        except (OSError, ValueError, KeyError, TypeError):
            continue
    return found


def call(command):
    """A step's exit status. Its stdin is empty: the terminal's input is for `ask` alone, and an
    ffmpeg below mkvdovi would read it."""
    return subprocess.call(command, stdin=subprocess.DEVNULL)


def look_argument(out):
    """The look file as --look takes it: `auto`, `l3` and `off` alone name built-in modes."""
    text = str(out)
    return f"./{text}" if text in ("auto", "l3", "off") else text


def mkvdovi(args, *own):
    return [args.mkvdovi, str(args.input), *args.flags, *own]


def advisor(args, measured):
    command = [sys.executable, str(ADVISOR), str(args.input), "--out", str(args.out)]
    for name in ("model", "effort"):
        if getattr(args, name) is not None:
            command += [f"--{name}", getattr(args, name)]
    if measured is not None:
        command += ["--sidecar", str(measured)]
    return command + (["--overwrite"] if args.overwrite else [])


def ask():
    """What to do after a failed advisor: "again", "auto" or "stop"."""
    if not sys.stdin.isatty():
        return "stop"
    # Whole answers only: "again" or "abort" must not start a conversion with auto.
    choices = {
        "t": "again", "try": "again", "try again": "again", "again": "again",
        "a": "auto", "auto": "auto", "s": "stop", "stop": "stop",
    }
    while True:
        print(
            "No look was advised. [t]ry again, convert with --look [a]uto, or [s]top? ",
            end="", file=sys.stderr, flush=True,
        )
        line = sys.stdin.readline()
        if not line:
            return "stop"
        choice = choices.get(line.strip().lower())
        if choice is not None:
            return choice


def run(args):
    reason = refusal(args)
    if reason is not None:
        say(f"{reason}. Nothing was done.")
        return 2
    say("measuring the title.")
    before = stamp(args)
    # --look auto here makes mkvdovi refuse flags no look can go with before the advisor is paid.
    status = call(mkvdovi(args, "--measure-only", "--look", "auto", *HYBRID))
    if status != 0:
        say(f"the analysis failed (status {status}); nothing was converted.")
        return status
    accepted = sidecars(args, before)
    if len(accepted) > 1:
        names = ", ".join(str(path) for path in accepted)
        say(
            f"several measurements of this title lie beside it ({names}), and the look must come "
            "from the ones the conversion uses. Keep one of them and run again; nothing was "
            "converted."
        )
        return 1
    look, measured = look_argument(args.out), accepted[0] if accepted else None
    while True:
        say("asking for the title's look.")
        status = call(advisor(args, measured))
        if status == 0:
            break
        choice = ask()
        if choice == "auto":
            look = "auto"
            break
        if choice == "stop":
            say(
                "stopped: the look advisor failed (see above); nothing was converted. The "
                "measurements stay, so a new run starts at the look."
            )
            return 1
    say(f"converting with --look {look}.")
    command = mkvdovi(args, "--look", look, *HYBRID)
    status = call(command)
    if status != 0:
        say(f"the conversion failed (status {status}). To run it again: {shlex.join(command)}")
    return status


def main(argv=None):
    try:
        status = run(parse_args(sys.argv[1:] if argv is None else argv))
    except KeyboardInterrupt:
        say("interrupted.")
        return 130
    # A child killed by a signal has a negative status.
    return status if status >= 0 else 128 - status


if __name__ == "__main__":
    sys.exit(main())
