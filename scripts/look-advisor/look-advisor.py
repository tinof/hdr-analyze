#!/usr/bin/env python3
"""Advise a look file for one HDR10 or CM v2.9 Dolby Vision title from contact sheets of its shots
(ROADMAP WS4.4, WS4.15, WS4.25, WS4.30).

Reads the source and the L1 sidecar (version 9, or 10 of a light measurement) that
hdr_analyzer_mvp wrote for it, renders the middle frame of each shot into labelled contact sheets
grouped by dark weight, plus a copy of each dark sheet with the shadows lifted, and asks headless
Claude Code, as the title's colourist, for the controls of a version 1 look file (docs/LOOK.md). It takes one answer; the `claude -p` call
may only read the sheets and answers numbers and a reason per control. This script checks the
answer against bounds.json and writes it as the look file, plus a note beside it with the reasons
and what the calls cost. `mkvdovi --look FILE` reads the file; no model runs inside mkvdovi.
convert-with-look.py beside this script runs the analysis, this advisor and the conversion in one
command.

The prompt also lists each shown shot's measured minimum, average and peak from the sidecar and, for
a title with a Dolby Vision record, the studio's own trims (L2 at 100 and 600 nits) of the shot's
middle picture, read with dovi_tool. sheets.tsv holds the same values in its last columns. When the
trims cannot be read the look is made without them: stderr, the prompt and the note say so.

A run asks again after a timeout or a claude error (at most twice, after --retry-wait seconds) and
once after an answer the check refuses, with the refusal in the prompt. A call that ran out of its
budget is not repeated. When it gives up it keeps the sheets and the raw answers in a folder it
names: --sheets-dir, or a new <out stem>.failed-* beside --out.

    look-advisor.py INPUT.mkv --out LOOK.json [--sidecar FILE] [--sheets-dir DIR]
        [--max-sheets 4] [--model opus] [--effort high] [--timeout 600]
        [--max-budget-usd 2] [--retry-wait 10] [--overwrite]
    look-advisor.py INPUT.mkv --sheets-only --sheets-dir DIR

The sidecar defaults to <input stem>_measurements.bin.l1.json beside the input, where mkvdovi
leaves it. --timeout and --max-budget-usd hold for each call. The note
<out stem>.advice.json holds the model, the effort, the sheet count, studio_grade, studio_trims
("shown", "none" when the title has none at 100 or 600 nits, "unreadable: <reason>", or null without
a studio's grade), the reasons, the cost and usage of every call, the failed calls and the look's
name in the conversion record (file:<12 hex digits of the file's SHA-256>). Neither file, the
prompt nor the sheets hold a file name, title or path.

Exit status: 0 written (or, with --sheets-only, sheets rendered); 1 no look file written (a sheet,
a Claude call or an answer failed, or claude is not on PATH); 2 refused before any work
(arguments, input, sidecar, ffmpeg or ffprobe).

Standard library only. Needs ffmpeg (with zscale, tonemap, drawtext and tile), ffprobe and, unless
--sheets-only, claude on PATH; dovi_tool 2.3.3 or newer for the studio's trims.
"""

import argparse
import concurrent.futures
import hashlib
import json
import math
import os
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BOUNDS_FILE = HERE / "bounds.json"
PROMPT_FILE = HERE / "prompt.txt"

SIDECAR_VERSION = 9
# The light measurement of a graded film (`mkvdovi manifest --light`): its version and `sampling`.
LIGHT_SIDECAR = (10, "studio-keyframes-v1")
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
# How often one run asks again: after a timeout or a claude error, and after a refused answer.
CALL_RETRIES = 2
REFUSAL_RETRIES = 1

# The headless Claude call. The values in braces are filled in per run; the prompt goes to stdin and
# the working directory is the sheet folder. Keep every flag here.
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
        description="Advise a version 1 look file for one HDR10 or CM v2.9 Dolby Vision title "
        "(ROADMAP WS4.4, WS4.15)."
    )
    parser.add_argument("input", type=Path, help="the HDR10 or Dolby Vision source (MKV)")
    parser.add_argument("--out", type=Path, help="the look file to write")
    parser.add_argument("--sidecar", type=Path, help="the L1 sidecar (version 9 or 10) of the input")
    parser.add_argument("--sheets-dir", type=Path, help="keep the sheets in this empty folder")
    parser.add_argument("--sheets-only", action="store_true", help="render the sheets, ask no one")
    parser.add_argument("--max-sheets", type=int, default=4, help="sheets per class (default 4)")
    parser.add_argument("--model", default="opus", help="Claude model (default opus)")
    parser.add_argument("--effort", default="high", help="Claude effort (default high)")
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


# A scene's minimum, average and peak in the sidecar: 12-bit PQ codes.
LEVEL_CODES = ("min_pq_12bit", "avg_max_rgb_pq_12bit", "max_pq_12bit")
MAX_PQ_CODE = 4095


def pq_nits(code):
    """The light of a 12-bit PQ code in nits (SMPTE ST 2084)."""
    signal_level = (code / MAX_PQ_CODE) ** (32 / 2523)
    linear = max(signal_level - 3424 / 4096, 0) / (2413 / 128 - 2392 / 128 * signal_level)
    return MAX_NITS * linear ** (8192 / 1305)


def read_sidecar(path, input_path):
    """The shots of a PQ sidecar v9, or v10 of a light measurement, with every frame's light level,
    checked as mkvdovi checks it (mkvdovi/src/metadata/sidecar.rs, sampling.rs, luminance.rs)."""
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
    if version not in (SIDECAR_VERSION, LIGHT_SIDECAR[0]) or not is_int(version):
        refuse(
            f"is version {version}; the advisor reads version {SIDECAR_VERSION}, and "
            f"{LIGHT_SIDECAR[0]} of a light measurement"
        )
    source, analysis, frames = (data.get(key) for key in ("source", "analysis", "frames"))
    if not all(isinstance(part, dict) for part in (source, analysis, frames)):
        refuse("lacks its source, analysis or frames")
    sampling = analysis.get("sampling")
    if (version, sampling) not in ((SIDECAR_VERSION, None), LIGHT_SIDECAR):
        refuse(f"is version {version} with the sampling {sampling!r}, which the advisor does not know")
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
        # Their order is no reason to refuse: mkvdovi only warns about it, since a percentile peak
        # or a light measurement can put one past another.
        codes = [scene.get(key) for key in LEVEL_CODES]
        if not all(is_int(code) and 0 <= code <= MAX_PQ_CODE for code in codes):
            refuse(f"has no valid minimum, average and peak for scene {index}")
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
        shots[-1]["levels"] = tuple(pq_nits(scene[key]) for key in LEVEL_CODES)
        # Whether only a part of the shot's pictures was measured, and the picture it ends on.
        shots[-1]["sampled"] = version == LIGHT_SIDECAR[0]
        shots[-1]["last_stream_frame"] = scene["end"] + leading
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


# ffprobe's name for the Dolby Vision configuration record.
DOVI_RECORD = "DOVI configuration record"
# How the prompt opens for an HDR10 title, and for a Dolby Vision (CM v2.9) title.
HDR10_SOURCE = """\
You are the colourist of one HDR10 title. mkvdovi turns the title into Dolby Vision and writes
the look into the metadata of every shot, as trims a Dolby Vision TV applies."""
GRADED_SOURCE = """\
You are the colourist of one Dolby Vision title that a studio has already graded. Your look goes
into the metadata of every shot during playback, as trims a Dolby Vision TV applies."""
STUDIO_GRADE = """
The studio's grade stays:
- The player keeps the studio's light levels and adds your 100-nit values to the 100-nit trims it
  keeps from the studio. Those are saturation and chroma weight only: by default it drops the
  studio's lift, gain and gamma, so your gamma is the only one at 100 nits.
- The 600-nit trims are yours alone. A 0 adds nothing to a trim.
- The sheets show the picture before any trim. The studio's saturation is not in them, and yours is
  added to it, so do not add again what the studio already added.
- So change only what the pictures call for, and prefer the smaller step. The "auto" below was
  judged on a title without a studio's grade and can be too strong here.
"""


def rational(text):
    try:
        numerator, _, denominator = str(text).partition("/")
        value = float(numerator) / float(denominator or 1)
    except (ValueError, ZeroDivisionError):
        return None
    return value if value > 0 and math.isfinite(value) else None


def probe_video(input_path):
    """Frame rate, how far the video starts after the file (input -ss counts from the file), and
    whether the video carries a Dolby Vision record, so a studio's grade."""
    text = tool_output(
        [
            "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
            "stream=avg_frame_rate,r_frame_rate,start_time:stream_side_data=side_data_type"
            ":format=start_time", "-of", "json",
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
    side_data = stream.get("side_data_list")
    graded = isinstance(side_data, list) and any(
        isinstance(entry, dict) and entry.get("side_data_type") == DOVI_RECORD
        for entry in side_data
    )
    return fps, max(0.0, offset), graded


def nits_text(nits):
    if nits < 1:
        return f"{nits:.2f}"
    if nits < 10:
        return f"{nits:.1f}"
    return f"{nits:.0f}"


# The studio's trims: the L2 blocks of the title's RPUs, by their target's PQ code. The names are
# the look's controls and, in this order, what `studio_controls` gives.
STUDIO_TARGETS = {2081: 100, 2851: 600}
STUDIO_CONTROLS = ("lift", "gain", "gamma", "saturation", "chroma_weight")
L2_CODES = ("trim_slope", "trim_offset", "trim_power", "trim_saturation_gain", "trim_chroma_weight")
# dovi_tool reads the whole film; past this it is not coming back.
DOVI_TIMEOUT = 1800


class TrimsUnreadable(Exception):
    """Why the studio's trims are not shown. The reason goes into the note, so it names no file;
    `detail` is the tool's own message, for stderr only."""

    def __init__(self, reason, detail=""):
        super().__init__(reason)
        self.detail = detail


def studio_controls(row):
    """An L2 block's codes as the colourist's controls: the inverse of how dovi_tool turns the
    controls of a CM v2.9 XML into codes. None for the lift when the gain is its lowest, -2: then
    every lift gives the same codes."""
    slope, offset, power, saturation, chroma = ((row[key] - 2048) / 2048 for key in L2_CODES)
    gain = slope + offset
    lift = 2 * offset / (gain + 2) if gain > -2 else None
    return dict(zip(STUDIO_CONTROLS, (lift, gain, 4 / (power + 2) - 2, saturation, chroma)))


def run_dovi_tool(command, argv, output):
    name = f"dovi_tool {command}"
    try:
        done = subprocess.run(
            ["dovi_tool", command, *argv], capture_output=True, text=True, errors="replace",
            stdin=subprocess.DEVNULL, timeout=DOVI_TIMEOUT, check=False,
        )
    except OSError as error:
        raise TrimsUnreadable("dovi_tool cannot be run", error.strerror or "")
    except subprocess.TimeoutExpired:
        raise TrimsUnreadable(f"{name} took over {DOVI_TIMEOUT} s")
    if done.returncode != 0 or not output.is_file():
        raise TrimsUnreadable(f"{name} failed", last_line(done.stderr or done.stdout))


def studio_trims(input_path, pictures, wanted, work):
    """{stream frame: {target nits: controls}} of the `wanted` pictures, or None when no picture of
    the title has a trim at 100 or 600 nits. `pictures` is how many the sidecar counts."""
    if shutil.which("dovi_tool") is None:
        raise TrimsUnreadable("dovi_tool is not on PATH")
    try:
        work.mkdir()
    except OSError as error:
        raise TrimsUnreadable("no folder could be made for them", error.strerror or "")
    rpus, export = work / "RPU.bin", work / "level2.json"
    found = {}
    any_target = False

    def row_of(row):
        # Every row is checked and only the wanted ones are kept: a film has some 100,000.
        nonlocal any_target
        numbers = [row.get(key) for key in ("frame", "target_max_pq", *L2_CODES)]
        if not all(is_int(number) and number >= 0 for number in numbers):
            raise ValueError("a row lacks a number")
        if row["frame"] >= pictures or max(numbers[1:]) > MAX_PQ_CODE:
            raise ValueError("a number is out of range")
        target = STUDIO_TARGETS.get(row["target_max_pq"])
        if target is not None:
            any_target = True
            if row["frame"] in wanted:
                found.setdefault(row["frame"], {})[target] = studio_controls(row)

    try:
        run_dovi_tool("extract-rpu", ["-i", str(input_path), "-o", str(rpus)], rpus)
        # One RPU for each picture, in presentation order, each behind a start code that cannot
        # occur inside one. The export numbers them but skips a picture without L2.
        count = rpus.read_bytes().count(b"\0\0\0\1")
        if count != pictures:
            raise TrimsUnreadable(f"the title has {count} RPUs for {pictures} pictures")
        argv = ["-i", str(rpus), "--levels", f"level2={export}", "-f", "json"]
        run_dovi_tool("export", argv, export)
        rows = json.loads(export.read_text(encoding="utf-8"), object_hook=row_of)
        if not isinstance(rows, list) or any(row is not None for row in rows):
            raise ValueError("no list of rows")
    except OSError as error:
        raise TrimsUnreadable("dovi_tool's output cannot be read", error.strerror or "")
    except (ValueError, RecursionError) as error:
        raise TrimsUnreadable("dovi_tool's export is not a list of trims", str(error))
    return found if any_target else None


def add_studio_trims(input_path, shots, work):
    """Gives each shot the studio's trims of its middle picture (`shot["studio"]`), and returns
    the note's `studio_trims`. A title whose trims cannot be read still gets its look."""
    print("Reading the studio's trims.", file=sys.stderr)
    pictures = shots[-1]["last_stream_frame"] + 1
    try:
        found = studio_trims(input_path, pictures, {shot["stream_frame"] for shot in shots}, work)
    except TrimsUnreadable as error:
        detail = f": {error.detail}" if error.detail else ""
        print(
            f"The studio's trims could not be read ({error}{detail}); going on without them.",
            file=sys.stderr,
        )
        return f"unreadable: {error}"
    if found is None:
        return "none"
    for shot in shots:
        shot["studio"] = found.get(shot["stream_frame"], {})
    return "shown"


def studio_value(shot, target, control):
    return shot["studio"].get(target, {}).get(control)


def level_text(nits):
    """As `nits_text`, with the thousandths a black level needs."""
    if nits < 0.0005:
        return "0"
    return f"{nits:.3f}" if nits < 0.1 else nits_text(nits)


def trim_text(value):
    if value is None:
        return "-"
    text = f"{value:.2f}"
    return "0" if float(text) == 0 else text


def spread_text(values, text):
    """The median and, in brackets, the lowest and highest."""
    return f"{text(statistics.median(values))} ({text(min(values))} to {text(max(values))})"


def number_columns(shots):
    """(sheets.tsv column, value of a shot) of the measured levels and, when shown, the trims."""
    columns = [
        (name, lambda shot, index=index: shot["levels"][index])
        for index, name in enumerate(("min_nits", "pq_average_nits", "peak_nits"))
    ]
    if "studio" in shots[0]:
        columns += [
            (
                f"studio_{target}_{control}",
                lambda shot, key=(target, control): studio_value(shot, *key),
            )
            for target in STUDIO_TARGETS.values()
            for control in STUDIO_CONTROLS
        ]
    return columns


def number_cells(columns, shot):
    values = [value(shot) for _, value in columns]
    # Adding 0.0 turns a negative zero into a plain one.
    return ["-" if value is None else f"{round(value, 4) + 0.0:.4f}" for value in values]


LEVELS_HELP = """\
The shots in numbers. What the analysis measured in each shot, in nits:
- min and peak are the darkest and the brightest level in the shot.
- avg is the mean of the PQ signal turned into nits. It is not the shot's mean light, so do not
  compare it with the APL."""
SAMPLED_HELP = """
- Only keyframes and some more pictures of this title were measured. A flash or a highlight
  between them can be missing, so a shot's true peak can be higher, and its min lower."""
TRIMS_HELP = """

The studio's trims, as set on the shot's middle picture: lift, gain, gamma, saturation (sat) and
chroma weight (chroma) for a 100-nit display{more}.
0 is neutral, and - means the studio set none there. They are in the units of your controls, but
they are evidence of what the studio wanted, not numbers to copy:
- Compare the shots with each other. Where the studio's lift, gain or gamma is higher than in other
  shots, it wanted that shot brighter on a 100-nit display; where it is lower, darker.
- Do not take over their size. They were set for the older CM v2.9 processing, and the same grade
  needs other values in the CM v4.0 trims you choose.
- The player drops the studio's lift, gain and gamma, so what they did for a shot is lost unless
  your gamma brings it back.
- It keeps the studio's 100-nit saturation and chroma weight and adds your 100-nit saturation.
  Judge the sum: where the studio already adds colour, add less or nothing."""
TRIMS_600_HELP = """
- It drops all of the studio's 600-nit trims, saturation too."""
NO_TRIMS_HELP = """

The studio made no trims for a 100-nit or a 600-nit display, so yours are the only ones."""
UNREADABLE_HELP = """

The studio's trims could not be read, so you do not see them. Assume it made some."""


def class_summary(shots):
    """One line for each class over all of its shots, shown on a sheet or not."""
    lines = []
    for name in CLASSES:
        members = [shot for shot in shots if shot["class"] == name]
        if not members:
            continue
        parts = [
            f"{label} {spread_text([shot['levels'][index] for shot in members], level_text)}"
            for index, label in enumerate(("min", "avg", "peak"))
        ]
        if "studio" in shots[0]:
            trimmed = [shot for shot in members if 100 in shot["studio"]]
            for control in ("lift", "gain", "gamma", "saturation"):
                values = [studio_value(shot, 100, control) for shot in trimmed]
                values = [value for value in values if value is not None]
                if values:
                    parts.append(f"studio {control} {spread_text(values, trim_text)}")
            if len(trimmed) < len(members):
                parts.append(f"no 100-nit studio trim on {len(members) - len(trimmed)}")
        lines.append(f"- {len(members)} {name}: {'; '.join(parts)}")
    return "\n".join(lines)


def shot_table(shots, with_600):
    """A row for each of these shots, in the order of their numbers."""
    trims = "studio" in shots[0]
    header = "shot | min avg peak"
    if trims:
        header += " | lift gain gamma sat chroma"
        header += " | lift600 gain600 gamma600 sat600 chroma600" if with_600 else ""
    rows = [header]
    for shot in sorted(shots, key=lambda shot: shot["shot"]):
        cells = [str(shot["shot"]), " ".join(level_text(nits) for nits in shot["levels"])]
        for target in ((100, 600) if with_600 else (100,)) if trims else ():
            cells.append(
                " ".join(trim_text(studio_value(shot, target, name)) for name in STUDIO_CONTROLS)
            )
        rows.append(" | ".join(cells))
    return "\n".join(rows)


def numbers_text(shots, sheets, trims):
    """The prompt's measured levels and, for a graded title (`trims` not None), what is known of
    the studio's trims. It names no file, and no reason why the trims are missing."""
    with_600 = trims == "shown" and any(600 in shot["studio"] for shot in shots)
    text = LEVELS_HELP + (SAMPLED_HELP if shots[0]["sampled"] else "")
    if trims == "shown":
        more = ", and for a 600-nit one\n(the names that end in 600)"
        text += TRIMS_HELP.format(more=more if with_600 else "")
        text += TRIMS_600_HELP if with_600 else ""
    elif trims == "none":
        text += NO_TRIMS_HELP
    elif trims is not None:
        text += UNREADABLE_HELP
    shown = [shot for sheet in sheets for shot in sheet["shots"]]
    return (
        f"{text}\n\nEach class over all its shots, as the median (lowest to highest):\n"
        f"{class_summary(shots)}\n\nEach shot on the sheets:\n{shot_table(shown, with_600)}"
    )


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
    numbers = number_columns(sheets[0]["shots"])
    lines = ["\t".join((*columns, *(name for name, _ in numbers)))]
    for sheet in sheets:
        for tile, shot in enumerate(sheet["shots"], start=1):
            lines.append(
                "\t".join(
                    (
                        sheet["name"], str(tile), str(shot["shot"]), sheet["class"],
                        str(shot["frame"]), str(shot["stream_frame"]), f"{shot['seconds']:.6f}",
                        repr(shot["middle_nits"]), repr(shot["median_nits"]),
                        repr(shot["dark_weight"]), sheet["lifted"] or "",
                        *number_cells(numbers, shot),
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


def build_prompt(template, bounds, shots, sheets, max_sheets, graded):
    auto = bounds["auto"]
    bounds_lines = [
        f"- {path}: {limit['min']} to {limit['max']} (auto {at(auto, path)})"
        for path, limit in limits_of(bounds["bounds"])
    ]
    prompt = (
        template.replace("{{SOURCE}}", GRADED_SOURCE if graded else HDR10_SOURCE)
        .replace("{{GRADE}}", STUDIO_GRADE if graded else "")
        .replace("{{AUTO}}", json.dumps(controls_of(auto), indent=2))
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
    """Every check before any work; the shots with their weights, classes and seek times, and
    whether the title carries a studio's Dolby Vision grade."""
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
    fps, offset, graded = probe_video(args.input)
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
    return bounds, template, shots, font, graded


def ask_for_look(args, prompt, schema, cwd, bounds, calls):
    """The controls and the reasons of the first answer the check takes.

    Every call is appended to `calls` (what became of it, its raw output, cost and usage). A failed
    call or a refused answer is asked again within CALL_RETRIES and REFUSAL_RETRIES; past them the
    run fails and says what the calls cost, since no note is written then."""
    left = {CallFailed: CALL_RETRIES, AnswerRefused: REFUSAL_RETRIES}
    refusal = ""
    while True:
        print(f"Asking claude ({args.model}, effort {args.effort}).", file=sys.stderr)
        out = None
        try:
            out = ask_claude(args, prompt + refusal, schema, cwd)
            answer, cost, usage = read_envelope(out)
            controls, reasons = check_answer(answer, bounds)
        except Failed as error:
            # A call that failed before its answer was read may still have been billed.
            printed = out if out is not None else getattr(error, "out", None)
            calls.append({
                "result": "refused" if isinstance(error, AnswerRefused) else "failed",
                "raw": printed,
                "cost_usd": envelope_cost(printed),
                "usage": read_usage(loose_envelope(printed)),
            })
            if left.get(type(error), 0) == 0:
                raise Failed(f"{error} ({spent_text([call['cost_usd'] for call in calls])})")
            left[type(error)] -= 1
            print(f"{error}; asking again.", file=sys.stderr)
            if isinstance(error, AnswerRefused):
                refusal = REFUSED_BEFORE.format(reason=error)
            else:
                time.sleep(args.retry_wait)
            continue
        calls.append({"result": "taken", "raw": out, "cost_usd": cost, "usage": usage})
        return controls, reasons


# Added to the prompt when an answer is asked for again after the check refused it.
REFUSED_BEFORE = """
An earlier answer to this request was refused: {reason}. Give a whole new answer that keeps to the
bounds and the form above.
"""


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
                (folder / f"call-{index}.json").write_bytes(call["raw"])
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


def write_look(args, controls, reasons, calls, shown_sheets):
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
        # The calls that gave no answer; cost_usd and usage above count them too.
        "failed_calls": [
            {key: call[key] for key in ("result", "cost_usd", "usage")}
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
    bounds, template, shots, font, graded = prepare(args)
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
        trims = add_studio_trims(args.input, shots, Path(scratch) / "trims") if graded else None
        write_index(sheets, sheets_dir / "sheets.tsv")
        if args.sheets_only:
            names = [name for sheet in sheets for _, name in sheet_views(sheet)]
            print(f"Sheets in {sheets_dir}: {', '.join(names)}")
            return 0
        template = template.replace("{{SHOTS}}", numbers_text(shots, sheets, trims))
        prompt = build_prompt(template, bounds, shots, sheets, args.max_sheets, graded)
        calls = []
        try:
            controls, reasons = ask_for_look(
                args, prompt, answer_schema(bounds), sheets_dir, bounds, calls
            )
            shown_sheets = {
                "studio_grade": graded,
                "studio_trims": trims,
                "sheets": len(sheets), "lifted_sheets": lifted, "shots": len(shots),
                "shots_shown": shown,
            }
            name = write_look(args, controls, reasons, calls, shown_sheets)
        except Failed as error:
            error.kept = keep_failed(args, sheets_dir, calls)
            raise
    auto = bounds["auto"]
    print(f"Wrote {args.out} ({name}) and {note_path(args.out)}.")
    for path, _ in limits_of(bounds["bounds"]):
        print(f"  {path}: {at(controls, path)} (auto {at(auto, path)})")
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
