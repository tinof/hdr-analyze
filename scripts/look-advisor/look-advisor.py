#!/usr/bin/env python3
"""Advise a look file for one HDR10 title from contact sheets of its shots (ROADMAP WS4.4,
WS4.15).

Reads the source and the L1 sidecar (version 9) that hdr_analyzer_mvp wrote for it, renders the
middle frame of each shot into labelled contact sheets grouped by dark weight, plus a copy of each
dark sheet with the shadows lifted, and asks headless Claude Code, as the title's colourist, for
the controls of a version 1 look file (docs/LOOK.md). It asks three times; each `claude -p` call
may only read the sheets and answers numbers and a reason per control. This script checks each
answer against bounds.json and writes the median of the three per control as the look file, plus
a note beside it with every answer and the spread. `mkvdovi --look FILE` reads the file; no model
runs inside mkvdovi. convert-with-look.py beside this script runs the analysis, this advisor and
the conversion in one command.

A run asks again after a timeout or a claude error (at most twice, after --retry-wait seconds) and
once after an answer the check refuses, with the refusal in the prompt. A call that ran out of its
budget is not repeated. When it gives up it keeps the sheets and the raw answers in a folder it
names: --sheets-dir, or a new <out stem>.failed-* beside --out.

    look-advisor.py INPUT.mkv --out LOOK.json [--sidecar FILE] [--sheets-dir DIR]
        [--max-sheets 4] [--model opus] [--effort low] [--timeout 600]
        [--max-budget-usd 2] [--retry-wait 10] [--overwrite]
    look-advisor.py INPUT.mkv --sheets-only --sheets-dir DIR

The sidecar defaults to <input stem>_measurements.bin.l1.json beside the input, where mkvdovi
leaves it. --timeout and --max-budget-usd hold for each call. The note
<out stem>.advice.json holds the model, the sheet count, the reasons of the answer closest to the
medians, every answer, the failed calls, each control's spread and the look's name in the
conversion record (file:<12 hex digits of the file's SHA-256>). Neither file, the prompt nor the sheets hold a file
name, title or path.

Exit status: 0 written (or, with --sheets-only, sheets rendered); 1 no look file written (a sheet,
a Claude call or an answer failed, or claude is not on PATH); 2 refused before any work
(arguments, input, sidecar, ffmpeg or ffprobe).

Standard library only. Needs ffmpeg (with zscale, tonemap, drawtext and tile), ffprobe and, unless
--sheets-only, claude on PATH.
"""

import argparse
import concurrent.futures
import hashlib
import json
import math
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BOUNDS_FILE = HERE / "bounds.json"
PROMPT_FILE = HERE / "prompt.txt"

SIDECAR_VERSION = 9
LOOK_VERSION = 1
HASH_DIGITS = 12
# The dark weight as mkvdovi computes it (mkvdovi/src/look/mod.rs `dark_weights`).
APL_FLOOR_NITS = 0.01
WEIGHT_NEIGHBOURS = 3
MAX_NITS = 10000.0

CLASSES = ("dark", "mid", "bright")
TILE_W, TILE_H, LABEL_H = 256, 144, 18
COLUMNS, ROWS = 6, 4
PER_SHEET = COLUMNS * ROWS
PARALLEL = 4
TILE_TIMEOUT = 300
REQUIRED_FILTERS = ("zscale", "tonemap", "drawtext", "tile")
FONT_FILES = (
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial.ttf",
)

# How a tile shows a frame: PQ to linear light with 1.0 at `white_nits`, BT.709 primaries, a
# Mobius curve that is linear to 0.6 x `white_nits` and reaches white at 10000 nits, sRGB. It
# shows what a shot holds, not how a display renders it. The input tags are explicit, whatever the
# file says. The plain view puts 1.0 at 250 nits (linear to 150 nits); the lifted view of the dark
# sheets puts it at 50 nits, so every light level below 30 nits shows five times (about 2.3 stops)
# brighter and a face in shadow can be told from no face.
PLAIN_WHITE_NITS = 250
LIFT = 5


def view(white_nits):
    return (
        f"scale={TILE_W}:{TILE_H}:force_original_aspect_ratio=decrease:force_divisible_by=2",
        f"zscale=tin=smpte2084:min=bt2020nc:pin=bt2020:rin=limited:t=linear:npl={white_nits:g}",
        "format=gbrpf32le",
        "zscale=p=bt709",
        f"tonemap=mobius:param=0.6:peak={MAX_NITS / white_nits:g}:desat=0",
        "zscale=t=iec61966-2-1:p=bt709",
        "format=rgb24",
        f"pad={TILE_W}:{TILE_H}:(ow-iw)/2:(oh-ih)/2:black",
        f"pad={TILE_W}:{TILE_H + LABEL_H}:0:0:0x202020",
    )


VIEWS = {"plain": view(PLAIN_WHITE_NITS), "lifted": view(PLAIN_WHITE_NITS / LIFT)}
# The script asks claude this many times and writes each control's median.
ANSWERS = 3
# How often one run asks again: after a timeout or a claude error, and after a refused answer.
CALL_RETRIES = 2
REFUSAL_RETRIES = 1

# One headless Claude call; the script makes ANSWERS of them, one after the other, alike. The
# values in braces are filled in per run; the prompt goes to stdin and the working directory is the
# sheet folder. Keep every flag here.
CLAUDE_ARGS = (
    "-p",
    "--model", "{model}",
    "--effort", "{effort}",
    "--tools", "Read",
    "--allowedTools", "Read",
    "--permission-mode", "dontAsk",
    "--permission-prompts", "none",
    "--restricted",
    "--strict-mcp-config",
    "--no-session-persistence",
    "--output-format", "json",
    "--json-schema", "{schema}",
    "--max-budget-usd", "{budget}",
)
REASONS = (
    "dark_weight",
    "target_100.gamma",
    "target_100.saturation",
    "target_600.gamma",
    "target_600.saturation",
)
MAX_REASON = 200


class Refused(Exception):
    """Refused before any work: exit 2."""


class Failed(Exception):
    """No look file written: exit 1."""

    # Set on the error that ends a run whose sheets and raw answers were kept: where they are.
    kept = None


class CallFailed(Failed):
    """A timeout or a claude error: asking again can help."""


class AnswerRefused(Failed):
    """An answer that is not a usable look: asking again, with the reason, can help."""


def is_int(value):
    return isinstance(value, int) and not isinstance(value, bool)


def is_number(value):
    # An int of any size is exact; only a float can be NaN or infinite (and math.isfinite would
    # overflow on an int too large for a float).
    if isinstance(value, bool):
        return False
    return isinstance(value, int) or (isinstance(value, float) and math.isfinite(value))


def no_constant(name):
    raise ValueError(f"{name} is not a number")


def strict_json(data):
    """JSON without NaN or Infinity."""
    return json.loads(data, parse_constant=no_constant)


def parse_args(argv):
    parser = argparse.ArgumentParser(
        description="Advise a version 1 look file for one HDR10 title (ROADMAP WS4.4, WS4.15)."
    )
    parser.add_argument("input", type=Path, help="the HDR10 source (MKV)")
    parser.add_argument("--out", type=Path, help="the look file to write")
    parser.add_argument("--sidecar", type=Path, help="the L1 sidecar (version 9) of the input")
    parser.add_argument("--sheets-dir", type=Path, help="keep the sheets in this empty folder")
    parser.add_argument("--sheets-only", action="store_true", help="render the sheets, ask no one")
    parser.add_argument("--max-sheets", type=int, default=4, help="sheets per class (default 4)")
    parser.add_argument("--model", default="opus", help="Claude model (default opus)")
    parser.add_argument("--effort", default="low", help="Claude effort (default low)")
    parser.add_argument(
        "--timeout", type=float, default=600, help="seconds for each Claude call (600)"
    )
    parser.add_argument(
        "--max-budget-usd", type=float, default=2.0, help="budget of each Claude call (2)"
    )
    parser.add_argument(
        "--retry-wait", type=float, default=10, help="seconds before a failed call is repeated (10)"
    )
    parser.add_argument("--overwrite", action="store_true", help="replace --out and its note")
    return parser.parse_args(argv)


def check_arguments(args):
    if args.sheets_only:
        if args.sheets_dir is None:
            raise Refused("--sheets-only needs --sheets-dir")
        if args.out is not None:
            raise Refused("--sheets-only writes no look file; leave out --out")
    elif args.out is None:
        raise Refused("--out is required (or --sheets-only with --sheets-dir)")
    if args.max_sheets < 1:
        raise Refused("--max-sheets must be at least 1")
    if not (args.timeout > 0 and math.isfinite(args.timeout)):
        raise Refused("--timeout must be a positive number of seconds")
    if not (args.max_budget_usd > 0 and math.isfinite(args.max_budget_usd)):
        raise Refused("--max-budget-usd must be positive")
    if not (args.retry_wait >= 0 and math.isfinite(args.retry_wait)):
        raise Refused("--retry-wait must be a number of seconds, 0 or more")
    if not args.input.is_file():
        raise Refused(f"the input {args.input} is not a file")
    if args.sidecar is None:
        args.sidecar = args.input.with_name(f"{args.input.stem}_measurements.bin.l1.json")


def note_path(out):
    return out.with_name(f"{out.stem}.advice.json")


def check_outputs(args):
    """Where the look file and its note go; nothing is written or removed here."""
    out = args.out
    if out.is_dir() or not out.name:
        raise Refused(f"{out} is a folder")
    note = note_path(out)
    if not out.parent.is_dir():
        raise Refused(f"the folder of --out {out.parent} does not exist")
    protected = {os.path.realpath(args.input), os.path.realpath(args.sidecar)}
    for path in (out, note):
        if path.is_dir():
            raise Refused(f"{path} is a folder")
        if os.path.realpath(path) in protected:
            raise Refused(f"{path} is the input or its sidecar")
        if path.exists() and not args.overwrite:
            raise Refused(f"{path} exists; pass --overwrite to replace it")


def check_sheets_dir(path):
    if path.exists() and not path.is_dir():
        raise Refused(f"--sheets-dir {path} is not a folder")
    if path.is_dir() and any(path.iterdir()):
        raise Refused(f"--sheets-dir {path} is not empty")


def check_outside_sheets(out, sheets_dir):
    """The look file and its note may not replace the index or a sheet of a kept folder."""
    folder = os.path.realpath(sheets_dir)
    for path in (out, note_path(out)):
        if os.path.commonpath([os.path.realpath(path), folder]) == folder:
            raise Refused(f"{path} lies in --sheets-dir {sheets_dir}")


def load_data_file(path):
    try:
        return path.read_text(encoding="utf-8")
    except OSError as error:
        raise Refused(f"{path} cannot be read ({error.strerror})")


def read_sidecar(path, input_path):
    """The shots of a PQ sidecar v9 with every frame's light level, checked as mkvdovi checks it
    (mkvdovi/src/metadata/sidecar.rs, luminance.rs)."""
    try:
        data = strict_json(path.read_bytes())
    except OSError as error:
        raise Refused(f"the sidecar {path} cannot be read ({error.strerror})")
    except ValueError as error:
        raise Refused(f"the sidecar {path} is not JSON ({error})")

    def refuse(reason):
        raise Refused(f"the sidecar {path} {reason}")

    if not isinstance(data, dict):
        refuse("is not a JSON object")
    version = data.get("version")
    if version != SIDECAR_VERSION or not is_int(version):
        refuse(f"is version {version}; the advisor reads version {SIDECAR_VERSION}")
    source, analysis, frames = (data.get(key) for key in ("source", "analysis", "frames"))
    if not all(isinstance(part, dict) for part in (source, analysis, frames)):
        refuse("lacks its source, analysis or frames")
    size = input_path.stat().st_size
    if source.get("file_name") != input_path.name or source.get("size_bytes") != size:
        refuse(
            f"was written for '{source.get('file_name')}' ({source.get('size_bytes')} bytes), "
            "not this input"
        )
    if analysis.get("sample_rate") != 1:
        refuse(f"skips frames (sample rate {analysis.get('sample_rate')})")
    mapping = analysis.get("luminance_mapping")
    if isinstance(mapping, str) and mapping.startswith("dovi84-"):
        refuse("is an HLG measurement; the look applies to PQ sources")
    scenes = data.get("scenes")
    if not isinstance(scenes, list) or not scenes:
        refuse("has no scenes")
    expected_start = 0
    for index, scene in enumerate(scenes):
        if not isinstance(scene, dict):
            refuse(f"has scene {index} without a frame range")
        start, end = scene.get("start"), scene.get("end")
        if not (is_int(start) and is_int(end)) or start != expected_start or end < start:
            refuse(f"has scene {index} out of order")
        mean = scene.get("mean_luminance_nits")
        if not (is_number(mean) and 0 <= mean <= MAX_NITS):
            refuse(f"has no valid light level for scene {index}")
        expected_start = end + 1
    covered = expected_start
    light = frames.get("luminance_nits")
    if not isinstance(light, list) or not light:
        refuse("records no light levels (re-analyze with a current hdr_analyzer_mvp)")
    if len(light) != covered:
        refuse(f"covers {covered} frames but has {len(light)} light levels")
    for index, nits in enumerate(light):
        if not (is_number(nits) and 0 <= nits <= MAX_NITS):
            refuse(f"has an invalid light level at frame {index}")
    leading, stream = source.get("leading_skipped_frames"), source.get("stream_frames")
    if not (is_int(leading) and is_int(stream)) or leading < 0 or covered + leading != stream:
        refuse(f"covers {covered} frames after {leading} leading pictures of {stream}")
    shots = []
    for index, scene in enumerate(scenes):
        middle = (scene["start"] + scene["end"]) // 2
        shots.append({"shot": index, "frame": middle, "middle_nits": float(light[middle])})
    return shots, leading


def dark_weights(light, full_at, none_at):
    """(median light level, dark weight) per shot, as mkvdovi's look::dark_weights."""
    logs = [math.log(max(nits, APL_FLOOR_NITS)) for nits in light]
    result = []
    for index in range(len(logs)):
        window = sorted(logs[max(0, index - WEIGHT_NEIGHBOURS) : index + WEIGHT_NEIGHBOURS + 1])
        half = len(window) // 2
        median = window[half] if len(window) % 2 else (window[half - 1] + window[half]) / 2
        apl = math.exp(median)
        result.append((apl, min(max((none_at - apl) / (none_at - full_at), 0.0), 1.0)))
    return result


def tool_output(argv, what):
    try:
        done = subprocess.run(argv, capture_output=True, text=True, check=False)
    except OSError as error:
        raise Refused(f"{what} cannot be run ({error.strerror})")
    if done.returncode != 0:
        raise Refused(f"{what} failed: {last_line(done.stderr)}")
    return done.stdout


def last_line(text):
    """The last non-empty line of a tool's message (ffmpeg's reason comes last)."""
    lines = [line.strip() for line in (text or "").splitlines() if line.strip()]
    return lines[-1][:300] if lines else "no message"


def check_ffmpeg():
    """The filters the sheets need, and a font drawtext can use (fontconfig's default first)."""
    for tool in ("ffmpeg", "ffprobe"):
        if shutil.which(tool) is None:
            raise Refused(f"{tool} is not on PATH")
    names = set()
    for line in tool_output(["ffmpeg", "-hide_banner", "-filters"], "ffmpeg -filters").splitlines():
        parts = line.split()
        if len(parts) >= 3 and "->" in parts[2]:
            names.add(parts[1])
    missing = [name for name in REQUIRED_FILTERS if name not in names]
    if missing:
        raise Refused(f"ffmpeg has no {', '.join(missing)} filter")

    def draws(font):
        probe = [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-f", "lavfi",
            "-i", "color=c=black:s=64x32:d=1", "-vf", f"drawtext=text=x{font}",
            "-frames:v", "1", "-f", "null", "-",
        ]
        return subprocess.run(probe, capture_output=True, check=False).returncode == 0

    if draws(""):
        return ""
    candidates = list(FONT_FILES)
    if shutil.which("fc-match"):
        found = subprocess.run(
            ["fc-match", "-f", "%{file}", "sans"], capture_output=True, text=True, check=False
        ).stdout.strip()
        candidates.insert(0, found)
    for candidate in candidates:
        if candidate and "'" not in candidate and Path(candidate).is_file():
            font = f":fontfile='{candidate}'"
            if draws(font):
                return font
    raise Refused("ffmpeg's drawtext finds no font for the tile labels")


def rational(text):
    try:
        numerator, _, denominator = str(text).partition("/")
        value = float(numerator) / float(denominator or 1)
    except (ValueError, ZeroDivisionError):
        return None
    return value if value > 0 and math.isfinite(value) else None


def probe_timing(input_path):
    """Frame rate and how far the video starts after the file (input -ss counts from the file)."""
    text = tool_output(
        [
            "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
            "stream=avg_frame_rate,r_frame_rate,start_time:format=start_time", "-of", "json",
            str(input_path),
        ],
        "ffprobe",
    )
    try:
        info = strict_json(text)
        stream = info["streams"][0]
    except (ValueError, KeyError, IndexError, TypeError):
        raise Refused("ffprobe finds no video stream in the input")
    fps = rational(stream.get("avg_frame_rate")) or rational(stream.get("r_frame_rate"))
    if fps is None:
        raise Refused("the input's video has no frame rate")

    def seconds(value):
        try:
            number = float(value)
        except (TypeError, ValueError):
            return 0.0
        return number if math.isfinite(number) else 0.0

    offset = seconds(stream.get("start_time")) - seconds(info.get("format", {}).get("start_time"))
    return fps, max(0.0, offset)


def nits_text(nits):
    if nits < 1:
        return f"{nits:.2f}"
    if nits < 10:
        return f"{nits:.1f}"
    return f"{nits:.0f}"


def plan_sheets(shots, max_sheets):
    """Per class, the shown shots (all, or evenly spread in time order) split into sheets. A dark
    sheet also names its lifted twin: the same tiles in the same places, in the lifted view."""
    sheets = []
    cap = max_sheets * PER_SHEET
    for name in CLASSES:
        members = [shot for shot in shots if shot["class"] == name]
        if len(members) > cap:
            members = [members[k * len(members) // cap] for k in range(cap)]
        for first in range(0, len(members), PER_SHEET):
            stem = f"{name}-{first // PER_SHEET + 1}"
            sheets.append(
                {
                    "name": f"{stem}.png",
                    "lifted": f"{stem}-lifted.png" if name == "dark" else None,
                    "class": name,
                    "shots": members[first : first + PER_SHEET],
                }
            )
    return sheets


def sheet_views(sheet):
    """(view, sheet file name) of each picture of a sheet: the plain one, then any lifted twin."""
    return [("plain", sheet["name"])] + ([("lifted", sheet["lifted"])] if sheet["lifted"] else [])


def render_tile(input_path, shot, path, font, view_name):
    label = f"#{shot['shot']}  {nits_text(shot['median_nits'])} nits  w {shot['dark_weight']:.2f}"
    if view_name == "lifted":
        label += "  lifted"
    draw = (
        f"drawtext=text='{label}':x=4:y={TILE_H + 3}:fontsize=12:fontcolor=white"
        f":expansion=none{font}"
    )
    filters = ",".join((*VIEWS[view_name], draw))
    argv = [
        "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error",
        "-ss", f"{shot['seconds']:.6f}", "-i", str(input_path), "-map", "0:v:0",
        "-frames:v", "1", "-vf", filters, "-update", "1", "-y", str(path),
    ]
    try:
        done = subprocess.run(
            argv, capture_output=True, text=True, timeout=TILE_TIMEOUT, check=False
        )
    except subprocess.TimeoutExpired:
        return f"ffmpeg took over {TILE_TIMEOUT} s for shot {shot['shot']}"
    if done.returncode != 0 or not path.is_file() or path.stat().st_size == 0:
        return f"ffmpeg rendered no picture of shot {shot['shot']}: {last_line(done.stderr)}"
    return None


def render_sheets(input_path, sheets, sheets_dir, work, font):
    jobs = []
    for sheet in sheets:
        for view_name, name in sheet_views(sheet):
            folder = work / Path(name).stem
            folder.mkdir()
            jobs += [
                (shot, folder / f"{n:02d}.png", view_name)
                for n, shot in enumerate(sheet["shots"])
            ]
    with concurrent.futures.ThreadPoolExecutor(PARALLEL) as pool:
        errors = list(
            pool.map(lambda job: render_tile(input_path, job[0], job[1], font, job[2]), jobs)
        )
    for error in errors:
        if error:
            raise Failed(error)
    for sheet in sheets:
        for _, name in sheet_views(sheet):
            argv = [
                "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-framerate", "1",
                "-start_number", "0", "-i", str(work / Path(name).stem / "%02d.png"),
                "-vf", f"tile={COLUMNS}x{ROWS}:color=black", "-frames:v", "1", "-update", "1",
                "-y", str(sheets_dir / name),
            ]
            done = subprocess.run(argv, capture_output=True, text=True, check=False)
            if done.returncode != 0 or not (sheets_dir / name).is_file():
                raise Failed(f"ffmpeg could not tile {name}: {last_line(done.stderr)}")


def write_index(sheets, path):
    columns = (
        "sheet", "tile", "shot", "class", "frame", "stream_frame", "seconds",
        "middle_nits", "median_nits", "dark_weight", "lifted_sheet",
    )
    lines = ["\t".join(columns)]
    for sheet in sheets:
        for tile, shot in enumerate(sheet["shots"], start=1):
            lines.append(
                "\t".join(
                    (
                        sheet["name"], str(tile), str(shot["shot"]), sheet["class"],
                        str(shot["frame"]), str(shot["stream_frame"]), f"{shot['seconds']:.6f}",
                        repr(shot["middle_nits"]), repr(shot["median_nits"]),
                        repr(shot["dark_weight"]), sheet["lifted"] or "",
                    )
                )
            )
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def controls_of(look):
    return {key: value for key, value in look.items() if key != "version"}


def at(value, path):
    for key in path.split("."):
        value = value[key]
    return value


def sheets_text(shots, sheets, max_sheets):
    counts = {name: sum(shot["class"] == name for shot in shots) for name in CLASSES}
    lines = [
        f"The title has {len(shots)} shots: {counts['dark']} dark (w = 1), {counts['mid']} "
        f"between (0 < w < 1), {counts['bright']} bright (w = 0)."
    ]
    for sheet in sheets:
        apl = [shot["median_nits"] for shot in sheet["shots"]]
        lines.append(
            f"- {sheet['name']}: {len(apl)} {sheet['class']} shots, APL {nits_text(min(apl))} "
            f"to {nits_text(max(apl))} nits."
        )
        if sheet["lifted"]:
            lines.append(
                f"- {sheet['lifted']}: the same tiles as {sheet['name']}, shadows lifted "
                f"{LIFT} times."
            )
    for name in CLASSES:
        if counts[name] == 0:
            lines.append(f"- No {name} shots, so no {name} sheet.")
        elif counts[name] > max_sheets * PER_SHEET:
            lines.append(
                f"- The {name} sheets show {max_sheets * PER_SHEET} of {counts[name]} {name} "
                "shots, spread evenly in time order."
            )
    return "\n".join(lines)


def build_prompt(template, bounds, shots, sheets, max_sheets):
    auto = bounds["auto"]
    bounds_lines = [
        f"- {path}: {limit['min']} to {limit['max']} (auto {at(auto, path)})"
        for path, limit in limits_of(bounds["bounds"])
    ]
    prompt = (
        template.replace("{{AUTO}}", json.dumps(controls_of(auto), indent=2))
        .replace("{{BOUNDS}}", "\n".join(bounds_lines))
        .replace("{{SHEETS}}", sheets_text(shots, sheets, max_sheets))
    )
    if "{{" in prompt:
        raise Refused(f"{PROMPT_FILE} has a placeholder this script does not fill")
    return prompt


def limits_of(bounds, prefix=""):
    """(path, {min, max}) of every control."""
    for key, child in bounds.items():
        path = f"{prefix}.{key}" if prefix else key
        if set(child) == {"min", "max"}:
            yield path, child
        else:
            yield from limits_of(child, path)


def answer_schema(bounds):
    """The answer's structure only. The bounds and the reason length are check_answer's: the
    structured-output API may refuse range and length keywords, and the prompt states them."""
    def node(template):
        if isinstance(template, dict):
            return {
                "type": "object",
                "additionalProperties": False,
                "required": list(template),
                "properties": {key: node(template[key]) for key in template},
            }
        return {"type": "number"}

    schema = node(controls_of(bounds["auto"]))
    schema["required"].append("reasons")
    schema["properties"]["reasons"] = {
        "type": "object",
        "additionalProperties": False,
        "required": list(REASONS),
        "properties": {
            name: {"type": "string"} for name in REASONS
        },
    }
    return schema


def failed_call(message, out):
    """The error of a call that ended badly, with what it printed: a run that ends as an error
    (its budget, its turns) still prints a billed result. Without budget it is not repeated."""
    failed = (Failed if out_of_budget(out) else CallFailed)(message)
    failed.out = out
    return failed


def ask_claude(args, prompt, schema, cwd):
    values = {
        "{model}": args.model,
        "{effort}": args.effort,
        "{schema}": json.dumps(schema),
        "{budget}": f"{args.max_budget_usd:g}",
    }
    # Resolved here: the child runs in the sheet folder, where a relative PATH entry points
    # elsewhere.
    found = shutil.which("claude")
    if found is None:
        raise Failed("claude is not on PATH")
    argv = [os.path.abspath(found), *(values.get(arg, arg) for arg in CLAUDE_ARGS)]
    env = {key: value for key, value in os.environ.items() if key != "CLAUDECODE"}
    try:
        child = subprocess.Popen(
            argv, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, start_new_session=True,
        )
    except OSError as error:
        raise Failed(f"claude cannot be started ({error.strerror})")
    try:
        out, err = child.communicate(prompt.encode("utf-8"), timeout=args.timeout)
    except BaseException as error:
        # claude runs in a session of its own, so Ctrl-C does not reach it: it would bill on.
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        out, _ = child.communicate()
        if not isinstance(error, subprocess.TimeoutExpired):
            raise
        raise failed_call(f"claude did not answer within {args.timeout:g} s", out)
    if child.returncode != 0:
        detail = last_line(err.decode("utf-8", "replace") or out.decode("utf-8", "replace"))
        raise failed_call(f"claude exited with status {child.returncode}: {detail}", out)
    return out


# The token counts of one call, per model, as `claude -p` reports them in `modelUsage`.
USAGE_FIELDS = (
    ("input_tokens", "inputTokens"),
    ("output_tokens", "outputTokens"),
    ("cache_read_input_tokens", "cacheReadInputTokens"),
    ("cache_creation_input_tokens", "cacheCreationInputTokens"),
    ("thinking_tokens", "thinkingTokens"),
)


def read_usage(envelope):
    """Per model, the call's token counts and cost from the envelope's `modelUsage`, or None when
    it holds none. A call can bill more than one model: Claude Code may run a small one too."""
    models = envelope.get("modelUsage") if isinstance(envelope, dict) else None
    if not isinstance(models, dict) or not models:
        return None
    usage = {}
    for model, counts in models.items():
        if not isinstance(model, str) or not isinstance(counts, dict):
            return None
        row = {}
        for name, field in USAGE_FIELDS:
            value = counts.get(field, 0)
            if not (isinstance(value, int) and not isinstance(value, bool) and value >= 0):
                return None
            row[name] = value
        cost = counts.get("costUSD")
        row["cost_usd"] = cost if is_number(cost) else None
        usage[model] = row
    return usage


def add_usage(rows):
    """Each model's counts and cost summed over the calls, or None when a call has no usage."""
    if not rows or None in rows:
        return None
    total = {}
    for usage in rows:
        for model, row in usage.items():
            into = total.setdefault(model, {name: 0 for name, _ in USAGE_FIELDS} | {"cost_usd": 0})
            for name, _ in USAGE_FIELDS:
                into[name] += row[name]
            into["cost_usd"] = (
                None if None in (into["cost_usd"], row["cost_usd"])
                else into["cost_usd"] + row["cost_usd"]
            )
    return total


def loose_envelope(out):
    """The JSON object a call printed, or {} when it printed none."""
    try:
        envelope = strict_json(out) if out else None
    except ValueError:
        envelope = None
    return envelope if isinstance(envelope, dict) else {}


def envelope_cost(out):
    """A call's `total_cost_usd`, or None, whatever else its output holds."""
    cost = loose_envelope(out).get("total_cost_usd")
    return cost if is_number(cost) else None


def out_of_budget(out):
    """Whether the call ended on --max-budget-usd: the same call again would only bill again."""
    return loose_envelope(out).get("subtype") == "error_max_budget_usd"


def read_envelope(out):
    """The answer object of a `claude -p --output-format json` result, its cost and its usage
    (`read_usage`)."""
    try:
        envelope = strict_json(out)
    except ValueError as error:
        raise CallFailed(f"claude's output is not JSON ({error})")
    if not isinstance(envelope, dict):
        raise CallFailed("claude's output is not a JSON object")
    if out_of_budget(out):
        raise Failed("claude's run ended as error_max_budget_usd")
    if envelope.get("is_error") is not False:
        raise CallFailed(f"claude reported an error: {last_line(str(envelope.get('result')))}")
    if envelope.get("subtype") != "success":
        raise CallFailed(f"claude's run ended as {envelope.get('subtype')}")
    answer = envelope.get("structured_output")
    if not isinstance(answer, dict):
        result = envelope.get("result")
        try:
            answer = strict_json(result) if isinstance(result, str) else None
        except ValueError:
            answer = None
        if not isinstance(answer, dict):
            raise AnswerRefused("claude's answer is not the JSON object the schema asks for")
    cost = envelope.get("total_cost_usd")
    return answer, cost if is_number(cost) else None, read_usage(envelope)


def check_answer(answer, bounds):
    """The controls (in look file order) and the reasons, or why the answer is refused."""

    def check(value, template, limits, path):
        if isinstance(template, dict):
            if not isinstance(value, dict):
                raise AnswerRefused(f"the answer's {path} is not an object")
            allowed = set(template) | ({"reasons"} if not path else set())
            for key in value:
                if key not in allowed:
                    raise AnswerRefused(f"the answer has an unknown key {f'{path}.' if path else ''}{key}")
            for key in template:
                if key not in value:
                    raise AnswerRefused(f"the answer has no {f'{path}.' if path else ''}{key}")
            return {
                key: check(value[key], template[key], limits[key], f"{path}.{key}" if path else key)
                for key in template
            }
        if not is_number(value):
            raise AnswerRefused(f"the answer's {path} is not a number")
        if not limits["min"] <= value <= limits["max"]:
            low, high = limits["min"], limits["max"]
            raise AnswerRefused(f"the answer's {path} = {value} is outside {low} to {high}")
        return value

    controls = check(answer, controls_of(bounds["auto"]), bounds["bounds"], "")
    weight = controls["dark_weight"]
    if not weight["full_at_nits"] < weight["none_at_nits"]:
        raise AnswerRefused("the answer's dark_weight.full_at_nits is not below none_at_nits")
    reasons = answer.get("reasons")
    if not isinstance(reasons, dict) or set(reasons) != set(REASONS):
        raise AnswerRefused(f"the answer's reasons are not exactly {', '.join(REASONS)}")
    for name in REASONS:
        text = reasons[name]
        if not isinstance(text, str) or not text.strip():
            raise AnswerRefused(f"the answer's reason for {name} is empty or not text")
        if "\n" in text or "\r" in text:
            raise AnswerRefused(f"the answer's reason for {name} is not one line")
        if len(text) > MAX_REASON:
            raise AnswerRefused(f"the answer's reason for {name} is over {MAX_REASON} characters")
    return controls, {name: reasons[name].strip() for name in REASONS}


def write_files(files):
    """Stages every file beside its target, then renames them in order; on any error removes what
    it staged or renamed. The last file appears last."""
    umask = os.umask(0)
    os.umask(umask)
    staged, renamed = [], []
    try:
        for path, data in files:
            handle, temporary = tempfile.mkstemp(
                dir=path.parent, prefix=f".{path.name}.", suffix=".part"
            )
            staged.append(temporary)
            with os.fdopen(handle, "wb") as stream:
                stream.write(data)
            os.chmod(temporary, 0o666 & ~umask)
        for (path, _), temporary in zip(files, staged):
            os.replace(temporary, path)
            renamed.append(path)
    except OSError as error:
        for path in [*staged, *renamed]:
            try:
                os.unlink(path)
            except OSError:
                pass
        raise Failed(f"the look file cannot be written ({error.strerror})")


def remove_outputs(args):
    """Moves the old look file and note aside, then deletes them. When one cannot be moved, the
    other is put back, so a refusal leaves both old files as they were."""
    moved = []
    for path in (args.out, note_path(args.out)):
        aside = path.with_name(f".{path.name}.old-{os.getpid()}")
        try:
            os.rename(path, aside)
        except FileNotFoundError:
            continue
        except OSError as error:
            for original, kept in reversed(moved):
                os.rename(kept, original)
            raise Refused(f"{path} cannot be removed ({error.strerror})")
        moved.append((path, aside))
    for _, aside in moved:
        try:
            os.unlink(aside)
        except OSError:
            pass


def prepare(args):
    """Every check before any work; the shots with their weights, classes and seek times."""
    check_arguments(args)
    if args.out is not None:
        check_outputs(args)
    if args.sheets_dir is not None:
        check_sheets_dir(args.sheets_dir)
        if args.out is not None:
            check_outside_sheets(args.out, args.sheets_dir)
    try:
        bounds = strict_json(load_data_file(BOUNDS_FILE))
    except ValueError as error:
        raise Refused(f"{BOUNDS_FILE} is not JSON ({error})")
    template = load_data_file(PROMPT_FILE)
    shots, leading = read_sidecar(args.sidecar, args.input)
    font = check_ffmpeg()
    fps, offset = probe_timing(args.input)
    knees = bounds["auto"]["dark_weight"]
    weights = dark_weights(
        [shot["middle_nits"] for shot in shots], knees["full_at_nits"], knees["none_at_nits"]
    )
    for shot, (apl, weight) in zip(shots, weights):
        shot["median_nits"], shot["dark_weight"] = apl, weight
        shot["class"] = "dark" if weight == 1.0 else "bright" if weight == 0.0 else "mid"
        shot["stream_frame"] = shot["frame"] + leading
        # Input -ss lands on the first frame at or after it: a quarter frame early.
        shot["seconds"] = max(0.0, (shot["stream_frame"] - 0.25) / fps) + offset
    if args.sheets_dir is not None:
        # Last check, so a refused run leaves no new folder; before --overwrite removes anything.
        try:
            args.sheets_dir.mkdir(parents=True, exist_ok=True)
        except OSError as error:
            raise Refused(f"--sheets-dir {args.sheets_dir} cannot be made ({error.strerror})")
    return bounds, template, shots, font


def median_look(answers):
    """Each control's median over the answers' controls (look file order), and its spread (the
    largest value less the smallest), both as nested dicts like the controls."""

    def walk(nodes):
        if isinstance(nodes[0], dict):
            pairs = {key: walk([node[key] for node in nodes]) for key in nodes[0]}
            return (
                {key: pair[0] for key, pair in pairs.items()},
                {key: pair[1] for key, pair in pairs.items()},
            )
        values = sorted(nodes)
        middle = len(values) // 2
        median = values[middle] if len(values) % 2 else (values[middle - 1] + values[middle]) / 2
        # Rounded, so the note does not show float noise such as 0.09999999999999998.
        return median, round(values[-1] - values[0], 9)

    return walk(answers)


def closest_answer(answers, medians, bounds):
    """The index of the answer whose controls lie nearest the medians: the smallest sum over the
    controls of the absolute difference, each divided by the width of the control's bounds so
    nits and trim values weigh alike. A tie goes to the earlier answer."""

    def distance(controls):
        return sum(
            abs(at(controls, path) - at(medians, path)) / (limit["max"] - limit["min"])
            for path, limit in limits_of(bounds["bounds"])
        )

    return min(range(len(answers)), key=lambda k: (distance(answers[k]), k))


def ask_for_answers(args, prompt, schema, cwd, bounds, calls):
    """ANSWERS answers, one after the other: each one's controls, reasons, cost and usage.

    Every call is appended to `calls` (its answer number, what became of it, its raw output, cost
    and usage). A failed call or a refused answer is asked again within the run's CALL_RETRIES and
    REFUSAL_RETRIES; past them the run fails, naming the answer and what the calls so far cost,
    since no note is written then."""
    answers = []
    left = {CallFailed: CALL_RETRIES, AnswerRefused: REFUSAL_RETRIES}
    while len(answers) < ANSWERS:
        number = len(answers) + 1
        refusal = ""
        while True:
            print(f"Asking claude ({args.model}, effort {args.effort}), answer {number} of "
                  f"{ANSWERS}.", file=sys.stderr)
            out = None
            try:
                out = ask_claude(args, prompt + refusal, schema, cwd)
                answer, cost, usage = read_envelope(out)
                controls, reasons = check_answer(answer, bounds)
            except Failed as error:
                # A call that failed before its answer was read may still have been billed.
                printed = out if out is not None else getattr(error, "out", None)
                calls.append({
                    "answer": number,
                    "result": "refused" if isinstance(error, AnswerRefused) else "failed",
                    "raw": printed,
                    "cost_usd": envelope_cost(printed),
                    "usage": read_usage(loose_envelope(printed)),
                })
                if left.get(type(error), 0) == 0:
                    spent = spent_text([call["cost_usd"] for call in calls])
                    raise Failed(f"{error} (answer {number} of {ANSWERS}; {spent})")
                left[type(error)] -= 1
                print(f"{error}; asking again.", file=sys.stderr)
                if isinstance(error, AnswerRefused):
                    refusal = REFUSED_BEFORE.format(reason=error)
                else:
                    time.sleep(args.retry_wait)
                continue
            calls.append({
                "answer": number, "result": "taken", "raw": out, "cost_usd": cost, "usage": usage,
            })
            answers.append(
                {"controls": controls, "reasons": reasons, "cost_usd": cost, "usage": usage}
            )
            break
    return answers


# Added to the prompt when an answer is asked for again after the check refused it.
REFUSED_BEFORE = """
An earlier answer to this request was refused: {reason}. Give a whole new answer that keeps to the
bounds and the form above.
"""


def look_of(answers, costs):
    """The medians of the answers' controls and their spread, or why they are no look."""
    controls, spread = median_look([answer["controls"] for answer in answers])
    weight = controls["dark_weight"]
    if not weight["full_at_nits"] < weight["none_at_nits"]:
        raise Failed(
            "the median dark_weight.full_at_nits is not below the median none_at_nits "
            f"({spent_text(costs)})"
        )
    return controls, spread


def keep_failed(args, sheets_dir, calls):
    """Keeps a failed run's sheets and what each call printed; the folder, or why there is none.
    Called after the last call, so no call reads an earlier answer."""
    try:
        folder = args.sheets_dir
        if folder is None:
            prefix = f"{args.out.stem}.failed-"
            try:
                folder = Path(tempfile.mkdtemp(prefix=prefix, dir=args.out.parent))
            except OSError:  # --out's folder may be what failed
                folder = Path(tempfile.mkdtemp(prefix=prefix))
            shutil.copytree(sheets_dir, folder, dirs_exist_ok=True)
        for index, call in enumerate(calls, 1):
            if call["raw"]:
                (folder / f"call-{index}-answer-{call['answer']}.json").write_bytes(call["raw"])
    except OSError as error:
        return f"The sheets and answers could not be kept ({error.strerror})."
    return f"The sheets and claude's answers are in {folder}."


def spent_text(costs):
    """What the calls of a failed run cost, as its message says it."""
    if not costs:
        return "no call was billed"
    known = sum(cost for cost in costs if cost is not None)
    unknown = sum(1 for cost in costs if cost is None)
    calls = f"{len(costs)} call{'s' if len(costs) > 1 else ''}"
    return f"spent USD {known:.4f} on {calls}" + (f", {unknown} of unknown cost" if unknown else "")


def write_look(args, controls, spread, reasons, answers, calls, shown_sheets):
    """Writes the look file and its note; the look's name in the conversion record."""
    costs = [call["cost_usd"] for call in calls]
    look = {"version": LOOK_VERSION, **controls}
    look_bytes = (json.dumps(look, indent=2, allow_nan=False) + "\n").encode("utf-8")
    name = f"file:{hashlib.sha256(look_bytes).hexdigest()[:HASH_DIGITS]}"
    note = {
        "look": name,
        "model": args.model,
        "effort": args.effort,
        **shown_sheets,
        "cost_usd": None if None in costs else sum(costs),
        "usage": add_usage([call["usage"] for call in calls]),
        "reasons": reasons,
        "spread": spread,
        "answers": answers,
        # The calls that gave no answer; cost_usd and usage above count them too.
        "failed_calls": [
            {key: call[key] for key in ("answer", "result", "cost_usd", "usage")}
            for call in calls
            if call["result"] != "taken"
        ],
    }
    note_bytes = (json.dumps(note, indent=2, allow_nan=False) + "\n").encode("utf-8")
    try:
        write_files([(note_path(args.out), note_bytes), (args.out, look_bytes)])
    except Failed as error:
        raise Failed(f"{error} ({spent_text(costs)})")
    return name


def run(args):
    bounds, template, shots, font = prepare(args)
    # From here on a failure leaves no --out: under --overwrite the old files go first.
    if args.out is not None and args.overwrite:
        remove_outputs(args)
    if not args.sheets_only and shutil.which("claude") is None:
        raise Failed("claude is not on PATH")
    sheets = plan_sheets(shots, args.max_sheets)
    lifted = sum(1 for sheet in sheets if sheet["lifted"])
    with tempfile.TemporaryDirectory(prefix="look-advisor-") as scratch:
        work = Path(scratch) / "tiles"
        work.mkdir()
        sheets_dir = args.sheets_dir or Path(scratch) / "sheets"
        sheets_dir.mkdir(parents=True, exist_ok=True)
        shown = sum(len(sheet["shots"]) for sheet in sheets)
        print(
            f"Rendering {shown} of {len(shots)} shots on {len(sheets)} sheets, plus {lifted} "
            "lifted dark sheets.",
            file=sys.stderr,
        )
        render_sheets(args.input, sheets, sheets_dir, work, font)
        write_index(sheets, sheets_dir / "sheets.tsv")
        if args.sheets_only:
            names = [name for sheet in sheets for _, name in sheet_views(sheet)]
            print(f"Sheets in {sheets_dir}: {', '.join(names)}")
            return 0
        prompt = build_prompt(template, bounds, shots, sheets, args.max_sheets)
        calls = []
        try:
            answers = ask_for_answers(
                args, prompt, answer_schema(bounds), sheets_dir, bounds, calls
            )
            costs = [call["cost_usd"] for call in calls]
            controls, spread = look_of(answers, costs)
            nearest = closest_answer([a["controls"] for a in answers], controls, bounds)
            reasons = answers[nearest]["reasons"]
            shown_sheets = {
                "sheets": len(sheets), "lifted_sheets": lifted, "shots": len(shots),
                "shots_shown": shown,
            }
            name = write_look(args, controls, spread, reasons, answers, calls, shown_sheets)
        except Failed as error:
            error.kept = keep_failed(args, sheets_dir, calls)
            raise
    auto = bounds["auto"]
    print(f"Wrote {args.out} ({name}) and {note_path(args.out)}: the median of {ANSWERS} answers.")
    for path, _ in limits_of(bounds["bounds"]):
        print(
            f"  {path}: {at(controls, path)} (spread {at(spread, path):g}, auto {at(auto, path)})"
        )
    for reason, text in reasons.items():
        print(f"  {reason}: {text}")
    return 0


def main(argv=None):
    args = parse_args(argv)
    try:
        return run(args)
    except Refused as error:
        print(f"look-advisor: {error}. No look file written.", file=sys.stderr)
        return 2
    except Failed as error:
        if args.sheets_only:
            print(f"look-advisor: {error}.", file=sys.stderr)
        else:
            print(
                f"No look file written: {error}. {f'{error.kept} ' if error.kept else ''}"
                "Run the advisor again, or convert with --look auto.",
                file=sys.stderr,
            )
        return 1


if __name__ == "__main__":
    sys.exit(main())
