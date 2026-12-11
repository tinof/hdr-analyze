//! The look advisor (`scripts/look-advisor/look-advisor.py`, ROADMAP WS4.4, WS4.15) on real x265
//! clips. The sheets show each shot's middle frame, grouped by the dark weight of docs/LOOK.md,
//! and each dark sheet has a lifted twin; each of the three `claude -p` calls is a PATH shim that
//! records its arguments, folder, environment and stdin and replies with a canned result, so no
//! test makes a paid call. The look file holds each control's median of the three answers. A
//! refused input (exit 2) and a failed call or answer (exit 1) leave no look file and no note; the
//! last test converts with the advised file through mkvdovi.
//!
//! Expected classes and weights are worked out by hand from the light levels the tests write, and
//! in the end-to-end test taken from mkvdovi's own conversion record. A tile's picture is told by
//! its brightness: each clip is dark before a step picture and bright from it.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no current `hdr_analyzer_mvp` is built next to mkvdovi. A missing python3
//! fails.

#![cfg(unix)]

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/conversion.rs"]
mod conversion;

use std::collections::HashMap;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use self::conversion::with_audio;
use self::playback::*;

const SIDECAR: &str = "clip_measurements.bin.l1.json";
const LOOK: &str = "advised.look.json";
const NOTE: &str = "advised.look.advice.json";
const CONVERSION_RECORD: &str = "clip.DV.look.json";
/// The PQ luma codes of the dark and the bright pictures: about 20 and 250 of 255 in a tile.
const DARK: u32 = 200;
const BRIGHT: u32 = 700;
const TILE: (u32, u32) = (256, 162);
const SHEET: (u32, u32) = (1536, 648);
/// Every number of a look file, as a JSON pointer.
const CONTROLS: [&str; 10] = [
    "/dark_weight/full_at_nits",
    "/dark_weight/none_at_nits",
    "/target_100/gamma/bright",
    "/target_100/gamma/dark",
    "/target_100/saturation/bright",
    "/target_100/saturation/dark",
    "/target_600/gamma/bright",
    "/target_600/gamma/dark",
    "/target_600/saturation/bright",
    "/target_600/saturation/dark",
];

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/look-advisor/look-advisor.py")
}

fn bounds() -> Value {
    read_json(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/look-advisor/bounds.json"))
}

/// Where `tool` is on the test's own PATH.
fn which(tool: &str) -> PathBuf {
    let found = run(Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {tool}")));
    PathBuf::from(String::from_utf8_lossy(&found.stdout).trim())
}

fn step_source(step: u32) -> String {
    format!(
        "nullsrc=s=256x144:r=24,format=yuv420p10le,\
         geq=lum='if(lt(N\\,{step})\\,{DARK}\\,{BRIGHT})+mod(X+N\\,32)':cb='512':cr='512'"
    )
}

fn step_raw(dir: &Path, frames: u32, step: u32) -> PathBuf {
    let x265 = format!("keyint=12:min-keyint=12:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}");
    encode(dir, "step", &step_source(step), frames, &x265)
}

/// `<dir>/clip.mkv`: `frames` pictures, dark before `step` and bright from it, muxed by mkvmerge
/// with `extra` options before the video.
fn step_clip(dir: &Path, frames: u32, step: u32, extra: &[&str]) {
    let raw = step_raw(dir, frames, step);
    mux(dir, SOURCE, &raw, extra);
}

/// A sidecar v9 for `<dir>/clip.mkv` with these scenes (first and last measured frame, light
/// level of each of its frames), after `leading` undecodable pictures.
fn sidecar(dir: &Path, scenes: &[(u32, u32, f64)], leading: u64) -> Value {
    let size = std::fs::metadata(dir.join(SOURCE)).unwrap().len();
    let light: Vec<f64> = scenes
        .iter()
        .flat_map(|&(start, end, nits)| (start..=end).map(move |_| nits))
        .collect();
    let scenes: Vec<Value> = scenes
        .iter()
        .map(|&(start, end, nits)| {
            json!({"start": start, "end": end, "min_pq_12bit": 0, "avg_luma_pq_12bit": 0,
                   "avg_max_rgb_pq_12bit": 0, "max_pq_12bit": 0, "mean_luminance_nits": nits})
        })
        .collect();
    json!({
        "version": 9,
        "analyzer_version": "hdr_analyzer_mvp test",
        "source": {"file_name": SOURCE, "size_bytes": size, "width": 256, "height": 144,
                   "transfer_function": "PQ", "stream_frames": light.len() as u64 + leading,
                   "leading_skipped_frames": leading},
        "analysis": {"downscale": 1, "sample_rate": 1, "gpu": false, "no_crop": false,
                     "luminance_mapping": "pq"},
        "scenes": scenes,
        "frames": {"luminance_nits": light},
    })
}

fn write_sidecar(dir: &Path, sidecar: &Value) {
    std::fs::write(dir.join(SIDECAR), sidecar.to_string()).unwrap();
}

/// One-frame scenes at these light levels.
fn one_frame_scenes(light: &[f64]) -> Vec<(u32, u32, f64)> {
    (0u32..)
        .zip(light)
        .map(|(frame, &nits)| (frame, frame, nits))
        .collect()
}

fn executable(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A PATH of its own, `<dir>/<bin>`: ffmpeg (a shim that hides the `hidden` filter from
/// `-filters`, when given) and ffprobe, and with `claude` a shim that counts its calls in
/// `<dir>/calls`, records its arguments, folder, files, environment and stdin as `<dir>/claude.*`
/// (the last call) and its stdin as `<dir>/claude.<n>.stdin` (call n, from 1), then hangs while
/// `<dir>/hang` exists, or prints `<dir>/reply.<n>` and exits with `<dir>/status.<n>` when they
/// exist, else `<dir>/reply` and `<dir>/status`.
fn sandbox(dir: &Path, bin: &str, claude: bool, hidden: Option<&str>) -> String {
    let bin = dir.join(bin);
    std::fs::create_dir_all(&bin).unwrap();
    let ffmpeg = which("ffmpeg");
    match hidden {
        None => symlink(&ffmpeg, bin.join("ffmpeg")).unwrap(),
        Some(filter) => executable(
            &bin.join("ffmpeg"),
            &format!(
                "#!/bin/sh\ncase \"$*\" in\n  *-filters*) '{0}' \"$@\" | \
                 PATH=/usr/bin:/bin grep -v -w {filter}; exit 0 ;;\nesac\nexec '{0}' \"$@\"\n",
                ffmpeg.display()
            ),
        ),
    }
    symlink(which("ffprobe"), bin.join("ffprobe")).unwrap();
    if claude {
        executable(
            &bin.join("claude"),
            &format!(
                "#!/bin/sh\nPATH=/usr/bin:/bin\nD='{}'\n\
                 N=$(( $(cat \"$D/calls\" 2>/dev/null || echo 0) + 1 ))\necho $N > \"$D/calls\"\n\
                 printf '%s\\n' \"$@\" > \"$D/claude.argv\"\npwd > \"$D/claude.cwd\"\n\
                 ls -A > \"$D/claude.files\"\nenv > \"$D/claude.env\"\n\
                 cat > \"$D/claude.stdin\"\ncp \"$D/claude.stdin\" \"$D/claude.$N.stdin\"\n\
                 [ -f \"$D/hang\" ] && exec sleep 60\n\
                 if [ -f \"$D/reply.$N\" ]; then cat \"$D/reply.$N\"; exit \"$(cat \"$D/status.$N\")\"; fi\n\
                 cat \"$D/reply\"\nexit \"$(cat \"$D/status\")\"\n",
                dir.display()
            ),
        );
    }
    bin.display().to_string()
}

/// The advisor in `dir` with this PATH; CLAUDECODE is set, as in a Claude Code session.
fn advise(dir: &Path, path: &str, args: &[&str]) -> Output {
    Command::new(which("python3"))
        .arg(script())
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .env("CLAUDECODE", "1")
        .output()
        .unwrap()
}

fn status_of(output: &Output) -> i32 {
    output.status.code().expect("the advisor exited")
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// An answer inside the bounds that moves every control away from auto.
fn answer() -> Value {
    json!({
        "dark_weight": {"full_at_nits": 8, "none_at_nits": 36},
        "target_100": {"gamma": {"bright": 0.14, "dark": 0.24},
                       "saturation": {"bright": 0.04, "dark": 0.08}},
        "target_600": {"gamma": {"bright": 0.02, "dark": 0.16},
                       "saturation": {"bright": 0.05, "dark": 0.02}},
        "reasons": {
            "dark_weight": "Night exteriors sit between 6 and 36 nits.",
            "target_100.gamma": "Faces in the dark sheets sink into the shadows.",
            "target_100.saturation": "Skin is already warm.",
            "target_600.gamma": "Dark interiors keep detail with a small lift.",
            "target_600.saturation": "Bright exteriors are saturated enough.",
        },
    })
}

/// `answer()` with the value at `pointer` replaced.
fn answer_with(pointer: &str, value: Value) -> Value {
    let mut answer = answer();
    *answer.pointer_mut(pointer).unwrap() = value;
    answer
}

/// `claude -p --output-format json`'s result with `answer` as the structured output, billed
/// to two models as Claude Code reports it in `modelUsage`.
fn envelope(answer: &Value) -> Value {
    json!({"type": "result", "subtype": "success", "is_error": false, "result": "",
    "structured_output": answer, "total_cost_usd": 0.25,
    "modelUsage": {
        "claude-opus-5-5": {"inputTokens": 30, "outputTokens": 900,
            "cacheReadInputTokens": 80000, "cacheCreationInputTokens": 7000,
            "thinkingTokens": 600, "costUSD": 0.24, "contextWindow": 1000000},
        "claude-haiku-5-5": {"inputTokens": 3000, "outputTokens": 20, "costUSD": 0.01}
    }})
}

/// Every call replies `text` and exits with `status`; the call count starts again.
fn reply(dir: &Path, text: &str, status: i32) {
    replies(dir, &[]);
    std::fs::write(dir.join("reply"), text).unwrap();
    std::fs::write(dir.join("status"), status.to_string()).unwrap();
}

/// Call n (from 1) replies `each[n - 1]`; a later call replies as `reply` set. The call count
/// starts again and earlier per-call replies and stdin records go.
fn replies(dir: &Path, each: &[(String, i32)]) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        let per_call = name.starts_with("reply.")
            || name.starts_with("status.")
            || (name.starts_with("claude.") && name.ends_with(".stdin") && name != "claude.stdin");
        if per_call || name == "calls" {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
    }
    for (n, (text, status)) in each.iter().enumerate() {
        std::fs::write(dir.join(format!("reply.{}", n + 1)), text).unwrap();
        std::fs::write(dir.join(format!("status.{}", n + 1)), status.to_string()).unwrap();
    }
}

/// How many times the claude shim ran since the last `reply` or `replies`.
fn calls(dir: &Path) -> u32 {
    std::fs::read_to_string(dir.join("calls")).map_or(0, |text| text.trim().parse().unwrap())
}

/// No look file, no note, and nothing left staged beside them.
fn assert_nothing_written(dir: &Path, context: &str) {
    for name in [LOOK, NOTE] {
        assert!(!dir.join(name).exists(), "{context}: {name} exists");
    }
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".part"), "{context}: {name}");
    }
}

/// One shot on a 24-picture clip, and a sandbox whose claude shim replies with `answer()`.
fn one_shot_title(dir: &Path) -> String {
    step_clip(dir, 24, 12, &[]);
    write_sidecar(dir, &sidecar(dir, &[(0, 23, 5.0)], 0));
    reply(dir, &envelope(&answer()).to_string(), 0);
    sandbox(dir, "bin", true, None)
}

/// `sheets.tsv` as one map per tile.
fn index(sheets: &Path) -> Vec<HashMap<String, String>> {
    let text = std::fs::read_to_string(sheets.join("sheets.tsv")).unwrap();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split('\t').collect();
    lines
        .map(|line| {
            let values = line.split('\t').map(str::to_owned);
            header
                .iter()
                .map(|key| (*key).to_owned())
                .zip(values)
                .collect()
        })
        .collect()
}

fn number(row: &HashMap<String, String>, key: &str) -> f64 {
    row[key].parse().unwrap()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Width and height of a PNG, from its IHDR chunk.
fn png_size(path: &Path) -> (u32, u32) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{}", path.display());
    let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    (word(16), word(20))
}

/// The mean and the largest of the RGB samples of a region of a PNG.
fn region(path: &Path, (x, y): (u32, u32), (width, height): (u32, u32)) -> (f64, u8) {
    let output = run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-vf", &format!("crop={width}:{height}:{x}:{y}")])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]));
    let samples = &output.stdout;
    assert_eq!(samples.len() as u32, width * height * 3);
    let sum: u64 = samples.iter().map(|&sample| u64::from(sample)).sum();
    (
        sum as f64 / samples.len() as f64,
        *samples.iter().max().unwrap(),
    )
}

/// The top-left corner of tile `tile` (from 1) of a sheet of 6 by 4.
fn tile_corner(tile: u32) -> (u32, u32) {
    ((tile - 1) % 6 * TILE.0, (tile - 1) / 6 * TILE.1)
}

/// Whether the picture of an index row is bright; its label must be drawn.
fn tile_is_bright(sheets: &Path, row: &HashMap<String, String>) -> bool {
    let sheet = sheets.join(&row["sheet"]);
    let (x, y) = tile_corner(row["tile"].parse().unwrap());
    let (mean, _) = region(&sheet, (x, y), (TILE.0, 144));
    let (_, label) = region(&sheet, (x, y + 144), (TILE.0, 18));
    assert!(label > 128, "no label on {row:?}");
    assert!(
        !(64.0..=160.0).contains(&mean),
        "tile mean {mean} for {row:?}"
    );
    mean > 160.0
}

#[test]
fn sheets_group_shots_by_dark_weight_and_show_each_shot_s_middle_frame() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    // 30 pictures, bright from picture 22. The sidecar counts two undecodable leading pictures,
    // so measured frame i is picture i + 2.
    step_clip(dir, 30, 22, &[]);
    // 1 nit for the shots on dark pictures, 100 for the others. Shot 2 is the last dark picture
    // (21) alone, shot 3 the first bright one (22), shot 6 the last picture alone.
    let scenes = [
        (0, 9, 1.0),
        (10, 18, 1.0),
        (19, 19, 1.0),
        (20, 20, 100.0),
        (21, 25, 100.0),
        (26, 26, 100.0),
        (27, 27, 100.0),
    ];
    write_sidecar(dir, &sidecar(dir, &scenes, 2));
    let path = sandbox(dir, "bin", true, None);
    let output = advise(
        dir,
        &path,
        &[SOURCE, "--sheets-only", "--sheets-dir", "sheets"],
    );
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert!(
        !dir.join("claude.argv").exists(),
        "--sheets-only asked claude"
    );

    // The median of the log light over a shot and three on each side, worked by hand: shot 2's
    // window holds three 1-nit and three 100-nit shots, so its median is 10 nits and its weight
    // (30 - 10) / 24.
    let expected = [
        ("dark", 4, 1.0, 1.0),
        ("dark", 14, 1.0, 1.0),
        ("mid", 19, 10.0, 20.0 / 24.0),
        ("bright", 20, 100.0, 0.0),
        ("bright", 23, 100.0, 0.0),
        ("bright", 26, 100.0, 0.0),
        ("bright", 27, 100.0, 0.0),
    ];
    let sheets = dir.join("sheets");
    let rows = index(&sheets);
    assert_eq!(rows.len(), expected.len());
    for (shot, (row, &(class, frame, median, weight))) in rows.iter().zip(&expected).enumerate() {
        assert_eq!(row["shot"], shot.to_string(), "{row:?}");
        assert_eq!(row["class"], class, "{row:?}");
        assert_eq!(row["sheet"], format!("{class}-1.png"), "{row:?}");
        assert_eq!(row["frame"], frame.to_string(), "{row:?}");
        assert_eq!(row["stream_frame"], (frame + 2).to_string(), "{row:?}");
        assert!(
            (number(row, "median_nits") - median).abs() < 1e-9,
            "{row:?}"
        );
        assert!(
            (number(row, "dark_weight") - weight).abs() < 1e-12,
            "{row:?}"
        );
        assert_eq!(tile_is_bright(&sheets, row), frame + 2 >= 22, "{row:?}");
        let twin = if class == "dark" {
            "dark-1-lifted.png"
        } else {
            ""
        };
        assert_eq!(row["lifted_sheet"], twin, "{row:?}");
    }
    assert_eq!(
        listing(&sheets),
        [
            "bright-1.png",
            "dark-1-lifted.png",
            "dark-1.png",
            "mid-1.png",
            "sheets.tsv"
        ]
    );
    for name in [
        "bright-1.png",
        "dark-1-lifted.png",
        "dark-1.png",
        "mid-1.png",
    ] {
        assert_eq!(png_size(&sheets.join(name)), SHEET, "{name}");
    }
    // The lifted twin shows the same dark pictures in the same places, clearly brighter (about 20
    // of 255 plain, five times the light lifted), still below the bright picture, and labelled.
    for tile in [1, 2] {
        let corner = tile_corner(tile);
        let (plain, _) = region(&sheets.join("dark-1.png"), corner, (TILE.0, 144));
        let (lifted, _) = region(&sheets.join("dark-1-lifted.png"), corner, (TILE.0, 144));
        assert!(plain < 40.0, "tile {tile}: plain {plain}");
        assert!(
            lifted > 2.0 * plain && lifted < 160.0,
            "tile {tile}: plain {plain}, lifted {lifted}"
        );
        let label_at = (corner.0, corner.1 + 144);
        let (_, label) = region(&sheets.join("dark-1-lifted.png"), label_at, (TILE.0, 18));
        assert!(label > 128, "tile {tile}: no label");
    }
    // Where the plain sheet has no tile, the twin has none either.
    let (mean, _) = region(&sheets.join("dark-1-lifted.png"), tile_corner(3), TILE);
    assert_eq!(mean, 0.0);
    // The empty tiles of a partly filled sheet are black.
    let (mean, _) = region(&sheets.join("mid-1.png"), tile_corner(2), TILE);
    assert_eq!(mean, 0.0);
}

#[test]
fn a_class_with_more_shots_than_its_sheets_is_spread_and_a_partial_sheet_is_full_size() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    step_clip(dir, 30, 30, &[]);
    let path = sandbox(dir, "bin", true, None);

    // 30 dark shots on one sheet of 24, spread over the class in time order; no other class.
    write_sidecar(dir, &sidecar(dir, &one_frame_scenes(&[2.0; 30]), 0));
    let args = [
        SOURCE,
        "--sheets-only",
        "--sheets-dir",
        "capped",
        "--max-sheets",
        "1",
    ];
    let output = advise(dir, &path, &args);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    let rows = index(&dir.join("capped"));
    let shots: Vec<u32> = rows
        .iter()
        .map(|row| row["shot"].parse().unwrap())
        .collect();
    assert_eq!(shots.len(), 24, "{shots:?}");
    assert_eq!(shots[0], 0);
    assert!(shots
        .windows(2)
        .all(|pair| pair[1] > pair[0] && pair[1] - pair[0] <= 2));
    assert!(*shots.last().unwrap() >= 28, "{shots:?}");
    assert_eq!(
        listing(&dir.join("capped")),
        ["dark-1-lifted.png", "dark-1.png", "sheets.tsv"]
    );

    // 25 shots: a full sheet and one with a single tile, both full size.
    let mut scenes = one_frame_scenes(&[2.0; 24]);
    scenes.push((24, 29, 2.0));
    write_sidecar(dir, &sidecar(dir, &scenes, 0));
    let output = advise(
        dir,
        &path,
        &[SOURCE, "--sheets-only", "--sheets-dir", "partial"],
    );
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    let rows = index(&dir.join("partial"));
    assert_eq!(rows.len(), 25);
    assert_eq!(
        (rows[24]["sheet"].as_str(), rows[24]["tile"].as_str()),
        ("dark-2.png", "1")
    );
    for name in [
        "dark-1.png",
        "dark-2.png",
        "dark-1-lifted.png",
        "dark-2-lifted.png",
    ] {
        assert_eq!(png_size(&dir.join("partial").join(name)), SHEET, "{name}");
    }
    assert!(!dir.join("claude.argv").exists());
}

/// Input `-ss` counts from the start of the file. When the video starts 2 s after an audio track,
/// the seek adds the difference; when the video alone starts late, there is none to add.
#[test]
fn tiles_show_the_middle_frame_when_the_video_starts_late() {
    require_tools!();
    for audio in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        if audio {
            let raw = step_raw(dir, 24, 20);
            with_audio(dir, &raw, &["--sync", "0:2000"]);
        } else {
            step_clip(dir, 24, 20, &["--sync", "0:2000"]);
        }
        let scenes = [(0, 18, 1.0), (19, 19, 1.0), (20, 20, 1.0), (21, 23, 1.0)];
        write_sidecar(dir, &sidecar(dir, &scenes, 0));
        // --sheets-only needs no claude.
        let path = sandbox(dir, "bin", false, None);
        let output = advise(
            dir,
            &path,
            &[SOURCE, "--sheets-only", "--sheets-dir", "sheets"],
        );
        assert_eq!(status_of(&output), 0, "{}", log_of(&output));
        let bright: Vec<bool> = index(&dir.join("sheets"))
            .iter()
            .map(|row| tile_is_bright(&dir.join("sheets"), row))
            .collect();
        assert_eq!(bright, [false, false, true, true], "audio {audio}");
    }
}

fn argv(dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join("claude.argv")).unwrap();
    text.lines().map(str::to_owned).collect()
}

fn flag<'a>(argv: &'a [String], name: &str) -> &'a str {
    let at = argv.iter().position(|arg| arg == name);
    &argv[at.unwrap_or_else(|| panic!("no {name} in {argv:?}")) + 1]
}

#[test]
fn the_answer_becomes_a_look_file_and_a_note_and_claude_sees_only_the_sheets() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let folder = dir.to_str().unwrap();
    step_clip(dir, 24, 12, &[]);
    // Four 1-nit shots, one at 12 nits and four at 100: dark, mid and bright sheets.
    let light = [1.0, 1.0, 1.0, 1.0, 12.0, 100.0, 100.0, 100.0, 100.0];
    let ends = [1, 3, 5, 7, 10, 13, 16, 19, 23];
    let scenes: Vec<(u32, u32, f64)> = (0..9)
        .map(|k| (if k == 0 { 0 } else { ends[k - 1] + 1 }, ends[k], light[k]))
        .collect();
    write_sidecar(dir, &sidecar(dir, &scenes, 0));
    reply(dir, &envelope(&answer()).to_string(), 0);
    let path = sandbox(dir, "bin", true, None);
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));

    // The look file holds version 1 and the answer's numbers, nothing else.
    let bytes = std::fs::read(dir.join(LOOK)).unwrap();
    let mut expected = answer();
    let reasons = expected.as_object_mut().unwrap().remove("reasons").unwrap();
    expected["version"] = json!(1);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
    let note_text = std::fs::read_to_string(dir.join(NOTE)).unwrap();
    let note: Value = serde_json::from_str(&note_text).unwrap();
    assert_eq!(note["look"], format!("file:{}", &sha256(&bytes)[..12]));
    assert_eq!(note["reasons"], reasons);
    assert_eq!(
        (&note["model"], &note["effort"]),
        (&json!("opus"), &json!("low"))
    );
    assert_eq!((&note["sheets"], &note["shots"]), (&json!(3), &json!(9)));
    assert_eq!(note["lifted_sheets"], 1);
    // Three alike answers: each is in the note, the spread is 0 and the cost is their sum.
    assert_eq!(note["answers"].as_array().unwrap().len(), 3);
    assert_eq!(note["answers"][2]["reasons"], reasons);
    assert_eq!(note["spread"]["target_100"]["gamma"]["dark"], 0.0);
    assert_eq!(note["spread"]["dark_weight"]["none_at_nits"], 0.0);
    assert_eq!(note["cost_usd"], 0.75);
    // Each answer keeps its usage per model, and the note sums the three.
    assert_eq!(
        note["answers"][0]["usage"]["claude-opus-5-5"]["output_tokens"],
        900
    );
    assert_eq!(
        note["answers"][0]["usage"]["claude-haiku-5-5"]["thinking_tokens"],
        0
    );
    let opus = &note["usage"]["claude-opus-5-5"];
    assert_eq!(
        [
            &opus["input_tokens"],
            &opus["output_tokens"],
            &opus["thinking_tokens"]
        ],
        [&json!(90), &json!(2700), &json!(1800)]
    );
    assert_eq!(
        (
            &opus["cache_read_input_tokens"],
            &opus["cache_creation_input_tokens"]
        ),
        (&json!(240000), &json!(21000))
    );
    assert!((opus["cost_usd"].as_f64().unwrap() - 0.72).abs() < 1e-9);
    assert_eq!(note["usage"]["claude-haiku-5-5"]["input_tokens"], 9000);
    for text in [note_text.as_str(), std::str::from_utf8(&bytes).unwrap()] {
        assert!(!text.contains("clip") && !text.contains(folder), "{text}");
    }

    // Three headless calls with one prompt: print mode, the model and effort, read-only tools, no
    // bypass, and without the parent session's CLAUDECODE.
    assert_eq!(calls(dir), 3);
    let first = std::fs::read_to_string(dir.join("claude.1.stdin")).unwrap();
    for n in [2, 3] {
        let stdin = std::fs::read_to_string(dir.join(format!("claude.{n}.stdin"))).unwrap();
        assert_eq!(stdin, first, "call {n}");
    }
    let argv = argv(dir);
    assert_eq!(argv[0], "-p");
    assert_eq!(flag(&argv, "--model"), "opus");
    assert_eq!(flag(&argv, "--effort"), "low");
    assert_eq!(flag(&argv, "--tools"), "Read");
    assert_eq!(flag(&argv, "--output-format"), "json");
    let schema: Value = serde_json::from_str(flag(&argv, "--json-schema")).unwrap();
    let required = ["dark_weight", "target_100", "target_600", "reasons"];
    assert_eq!(schema["required"], json!(required));
    assert!(!argv
        .iter()
        .any(|arg| arg.contains("dangerously") || arg.contains("bypass")));
    let env = std::fs::read_to_string(dir.join("claude.env")).unwrap();
    assert!(!env.lines().any(|line| line.starts_with("CLAUDECODE=")));

    // It ran in a folder of its own that held only the sheets and their index, now gone.
    let cwd = std::fs::read_to_string(dir.join("claude.cwd")).unwrap();
    let cwd = Path::new(cwd.trim());
    assert!(!cwd.starts_with(dir) && !cwd.exists(), "{}", cwd.display());
    let files = std::fs::read_to_string(dir.join("claude.files")).unwrap();
    let mut files: Vec<&str> = files.lines().collect();
    files.sort_unstable();
    assert_eq!(
        files,
        [
            "bright-1.png",
            "dark-1-lifted.png",
            "dark-1.png",
            "mid-1.png",
            "sheets.tsv"
        ]
    );

    // The prompt holds auto, the owner's limits and the sheets with the lifted twin; no
    // placeholder, name or path.
    let stdin = std::fs::read_to_string(dir.join("claude.stdin")).unwrap();
    for part in [
        "\"full_at_nits\": 6",
        "\"none_at_nits\": 30",
        "target_100.gamma.dark: -0.15 to 0.4 (auto 0.18)",
        "dark_weight.full_at_nits: 1 to 20 (auto 6)",
        "dark_weight.none_at_nits: 10 to 100 (auto 30)",
        "target_600.saturation.dark: -0.15 to 0.25 (auto 0.04)",
        "dark-1.png",
        "- dark-1-lifted.png: the same tiles as dark-1.png, shadows lifted 5 times.",
        "mid-1.png",
        "bright-1.png",
    ] {
        assert!(stdin.contains(part), "no {part} in\n{stdin}");
    }
    assert!(!stdin.contains("{{") && !stdin.contains("clip") && !stdin.contains(folder));

    // Overrides reach the call; --overwrite replaces both files.
    let args = [
        SOURCE,
        "--out",
        LOOK,
        "--overwrite",
        "--model",
        "fable",
        "--effort",
        "high",
    ];
    let output = advise(
        dir,
        &path,
        &[&args[..], &["--max-budget-usd", "0.5"]].concat(),
    );
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    let argv = self::argv(dir);
    let used = ["--model", "--effort", "--max-budget-usd"].map(|name| flag(&argv, name));
    assert_eq!(used, ["fable", "high", "0.5"]);
    assert_eq!(read_json(&dir.join(NOTE))["model"], "fable");

    // Without structured output, the result text is read as strict JSON.
    let mut result_only = envelope(&json!(null));
    result_only
        .as_object_mut()
        .unwrap()
        .remove("structured_output");
    result_only["result"] = json!(answer().to_string());
    reply(dir, &result_only.to_string(), 0);
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK, "--overwrite"]);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert_eq!(read_json(&dir.join(LOOK)), expected);
}

#[test]
fn a_failed_call_or_answer_writes_no_look_file() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let mut missing = answer();
    missing["target_600"]["saturation"]
        .as_object_mut()
        .unwrap()
        .remove("dark");
    let mut unknown = answer();
    unknown["target_100"]["gamma"]["mid"] = json!(0.1);
    let mut extra = answer();
    extra["contrast"] = json!(0.1);
    let mut four_reasons = answer();
    four_reasons["reasons"]
        .as_object_mut()
        .unwrap()
        .remove("target_600.gamma");
    let mut meeting = answer();
    meeting["dark_weight"] = json!({"full_at_nits": 15, "none_at_nits": 15});
    let mut is_error = envelope(&answer());
    is_error["is_error"] = json!(true);
    is_error["result"] = json!("API Error: overloaded");
    let mut budget = envelope(&answer());
    budget["subtype"] = json!("error_max_budget_usd");
    let mut prose = envelope(&json!(null));
    prose.as_object_mut().unwrap().remove("structured_output");
    prose["result"] = json!(format!("Here is the look: {}", answer()));
    let nan = envelope(&answer()).to_string().replacen("0.14", "NaN", 1);
    let wrapped = |answer: Value| envelope(&answer).to_string();
    let cases = [
        ("boom".to_owned(), 1, "claude exited with status 1"),
        ("hello".to_owned(), 0, "claude's output is not JSON"),
        (nan, 0, "claude's output is not JSON"),
        (
            is_error.to_string(),
            0,
            "claude reported an error: API Error: overloaded",
        ),
        (
            budget.to_string(),
            0,
            "claude's run ended as error_max_budget_usd",
        ),
        (
            prose.to_string(),
            0,
            "claude's answer is not the JSON object the schema asks for",
        ),
        (
            wrapped(missing),
            0,
            "the answer has no target_600.saturation.dark",
        ),
        (
            wrapped(unknown),
            0,
            "the answer has an unknown key target_100.gamma.mid",
        ),
        (wrapped(extra), 0, "the answer has an unknown key contrast"),
        (
            wrapped(answer_with("/target_100/gamma/dark", json!(true))),
            0,
            "the answer's target_100.gamma.dark is not a number",
        ),
        (
            wrapped(answer_with("/dark_weight/full_at_nits", json!("8"))),
            0,
            "the answer's dark_weight.full_at_nits is not a number",
        ),
        (
            wrapped(answer_with("/target_600/gamma", json!(0.1))),
            0,
            "the answer's target_600.gamma is not an object",
        ),
        (
            wrapped(meeting),
            0,
            "the answer's dark_weight.full_at_nits is not below none_at_nits",
        ),
        (
            wrapped(four_reasons),
            0,
            "the answer's reasons are not exactly",
        ),
        (
            wrapped(answer_with("/reasons/dark_weight", json!("  "))),
            0,
            "the answer's reason for dark_weight is empty or not text",
        ),
        (
            wrapped(answer_with(
                "/reasons/target_600.gamma",
                json!("Dark.\nInteriors."),
            )),
            0,
            "the answer's reason for target_600.gamma is not one line",
        ),
        (
            wrapped(answer_with(
                "/reasons/target_100.saturation",
                json!("x".repeat(201)),
            )),
            0,
            "the answer's reason for target_100.saturation is over 200 characters",
        ),
    ];
    for (text, status, expected) in cases {
        reply(dir, &text, status);
        let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
        let log = stderr_of(&output);
        assert_eq!(status_of(&output), 1, "{expected}: {log}");
        assert!(
            log.contains(&format!("No look file written: {expected}")),
            "{log}"
        );
        assert!(log.contains("mkvdovi falls back to --look auto."), "{log}");
        assert_nothing_written(dir, expected);
    }
    // The other side: a reason of 200 characters is taken.
    let longest = answer_with("/reasons/target_100.saturation", json!("x".repeat(200)));
    reply(dir, &wrapped(longest), 0);
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    std::fs::remove_file(dir.join(LOOK)).unwrap();
    std::fs::remove_file(dir.join(NOTE)).unwrap();

    // A claude that does not answer in time is stopped.
    std::fs::write(dir.join("hang"), "").unwrap();
    let started = Instant::now();
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK, "--timeout", "1"]);
    assert_eq!(status_of(&output), 1, "{}", log_of(&output));
    assert!(stderr_of(&output).contains("claude did not answer within 1 s"));
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_nothing_written(dir, "timeout");

    // No claude on PATH.
    let tools_only = sandbox(dir, "tools", false, None);
    let output = advise(dir, &tools_only, &[SOURCE, "--out", LOOK]);
    assert_eq!(status_of(&output), 1, "{}", log_of(&output));
    assert!(stderr_of(&output).contains("No look file written: claude is not on PATH"));
    assert_nothing_written(dir, "no claude");
}

/// An answer with these controls, in look file order, and `answer()`'s reasons with the
/// dark_weight reason replaced by `tag`.
fn answer_of(controls: [f64; 10], tag: &str) -> Value {
    let mut answer = answer();
    for (pointer, value) in CONTROLS.iter().zip(controls) {
        *answer.pointer_mut(pointer).unwrap() = json!(value);
    }
    answer["reasons"]["dark_weight"] = json!(tag);
    answer
}

#[test]
fn the_look_is_each_control_s_median_of_three_answers() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    // Ten controls in CONTROLS order; each answer holds the median of some and not of others.
    let first = [8.0, 36.0, 0.14, 0.24, 0.04, 0.08, 0.02, 0.16, 0.05, 0.02];
    let second = [4.0, 50.0, 0.30, 0.10, -0.10, 0.20, -0.05, 0.35, 0.10, -0.10];
    let third = [10.0, 20.0, 0.20, 0.30, 0.0, 0.12, 0.0, 0.20, 0.07, 0.0];
    let answers = [
        answer_of(first, "First."),
        answer_of(second, "Second."),
        answer_of(third, "Third."),
    ];
    let each: Vec<(String, i32)> = answers
        .iter()
        .map(|answer| (envelope(answer).to_string(), 0))
        .collect();
    replies(dir, &each);
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert_eq!(calls(dir), 3);

    // The middle value of each control, sorted by hand, and the largest less the smallest.
    let median = [8.0, 36.0, 0.20, 0.24, 0.0, 0.12, 0.0, 0.20, 0.07, 0.0];
    let spread = [6.0, 30.0, 0.16, 0.20, 0.14, 0.12, 0.07, 0.19, 0.05, 0.12];
    let look = read_json(&dir.join(LOOK));
    let note = read_json(&dir.join(NOTE));
    assert_eq!(look["version"], 1);
    for (k, pointer) in CONTROLS.iter().enumerate() {
        assert_eq!(
            look.pointer(pointer).unwrap().as_f64(),
            Some(median[k]),
            "{pointer}"
        );
        let got = note["spread"].pointer(pointer).unwrap().as_f64().unwrap();
        assert!((got - spread[k]).abs() < 1e-9, "{pointer}: spread {got}");
    }
    // Each answer is in the note, in order, with its cost.
    for (k, answer) in answers.iter().enumerate() {
        let kept = &note["answers"][k];
        for pointer in CONTROLS {
            assert_eq!(kept["controls"].pointer(pointer), answer.pointer(pointer));
        }
        assert_eq!(kept["reasons"], answer["reasons"]);
        assert_eq!(kept["cost_usd"], 0.25);
    }
    assert_eq!(note["cost_usd"], 0.75);
    // The reasons are the third answer's: off the medians by 2/19 + 16/90 + 0.06/0.55 of the
    // bounds' widths, where the first is off by 0.06/0.55 + 0.04/0.55 + 0.02/0.55 + 2 x 0.04/0.40
    // + 2 x 0.02/0.40 and the second further still.
    assert_eq!(note["reasons"]["dark_weight"], "Third.");
    assert_eq!(note["reasons"], answers[2]["reasons"]);
}

#[test]
fn a_failed_second_call_or_a_refused_third_answer_writes_no_look_file() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let good = envelope(&answer()).to_string();
    let outside = envelope(&answer_with("/target_100/gamma/dark", json!(0.41))).to_string();
    let mut budget = envelope(&answer());
    budget["subtype"] = json!("error_max_budget_usd");
    let cases = [
        // A run that ran out of budget is billed: its cost counts.
        (
            vec![(good.clone(), 0), (budget.to_string(), 0)],
            2,
            "claude's run ended as error_max_budget_usd (answer 2 of 3; spent USD 0.5000 on 2 \
             calls)",
        ),
        // A reply that is not JSON has no cost to read.
        (
            vec![(good.clone(), 0), ("hello".to_owned(), 0)],
            2,
            "claude's output is not JSON (Expecting value: line 1 column 1 (char 0)) (answer 2 \
             of 3; spent USD 0.2500 on 2 calls, 1 of unknown cost)",
        ),
        (
            vec![(good.clone(), 0), ("boom".to_owned(), 1)],
            2,
            "claude exited with status 1: boom (answer 2 of 3; spent USD 0.2500 on 2 calls, 1 of \
             unknown cost)",
        ),
        (
            vec![(good.clone(), 0), (good.clone(), 0), (outside, 0)],
            3,
            "the answer's target_100.gamma.dark = 0.41 is outside -0.15 to 0.4 (answer 3 of 3; \
             spent USD 0.7500 on 3 calls)",
        ),
    ];
    for (each, made, expected) in cases {
        replies(dir, &each);
        let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
        let log = stderr_of(&output);
        assert_eq!(status_of(&output), 1, "{expected}: {log}");
        assert!(
            log.contains(&format!("No look file written: {expected}.")),
            "{log}"
        );
        assert_eq!(calls(dir), made, "{expected}");
        assert_nothing_written(dir, expected);
    }
}

/// A call that exits non-zero after printing a billed result still counts its cost.
#[test]
fn a_billed_call_that_exits_non_zero_counts_its_cost() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let good = envelope(&answer()).to_string();
    let mut budget = envelope(&answer());
    budget["subtype"] = json!("error_max_budget_usd");
    budget["is_error"] = json!(true);
    replies(dir, &[(good, 0), (budget.to_string(), 1)]);
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
    let log = stderr_of(&output);
    assert_eq!(status_of(&output), 1, "{log}");
    assert!(
        log.contains("No look file written: claude exited with status 1: "),
        "{log}"
    );
    assert!(
        log.contains("(answer 2 of 3; spent USD 0.5000 on 2 calls)."),
        "{log}"
    );
    assert_nothing_written(dir, "a billed call that exits 1");
}

/// Each control at its bound is taken, and 0.01 past it is refused.
#[test]
fn each_bound_is_taken_and_a_step_past_it_is_refused() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let bounds = bounds();
    let mut base = bounds["auto"].clone();
    base.as_object_mut().unwrap().remove("version");
    base["reasons"] = answer()["reasons"].clone();
    for control in CONTROLS {
        let dotted = control[1..].replace('/', ".");
        for (end, step) in [("min", -0.01), ("max", 0.01)] {
            let limit = bounds["bounds"].pointer(control).unwrap()[end]
                .as_f64()
                .unwrap();
            for (value, taken) in [(limit, true), (limit + step, false)] {
                let mut answer = base.clone();
                *answer.pointer_mut(control).unwrap() = json!(value);
                reply(dir, &envelope(&answer).to_string(), 0);
                let output = advise(dir, &path, &[SOURCE, "--out", LOOK, "--overwrite"]);
                let log = stderr_of(&output);
                if taken {
                    assert_eq!(status_of(&output), 0, "{dotted} = {value}: {log}");
                    let look = read_json(&dir.join(LOOK));
                    assert_eq!(look.pointer(control).unwrap().as_f64(), Some(value));
                } else {
                    assert_eq!(status_of(&output), 1, "{dotted} = {value}: {log}");
                    let refusal = format!("the answer's {dotted} = ");
                    assert!(
                        log.contains(&refusal) && log.contains(" is outside "),
                        "{log}"
                    );
                    assert_nothing_written(dir, &dotted);
                }
            }
        }
    }
}

/// A refusal before any work: exit 2, the reason, no call and no file.
fn assert_refused(dir: &Path, path: &str, args: &[&str], expected: &str) {
    let _ = std::fs::remove_file(dir.join("claude.argv"));
    let output = advise(dir, path, args);
    let log = stderr_of(&output);
    assert_eq!(status_of(&output), 2, "{expected}: {log}");
    assert!(log.contains(expected), "no '{expected}' in {log}");
    assert!(log.contains("No look file written."), "{log}");
    assert!(
        !dir.join("claude.argv").exists(),
        "{expected}: claude was called"
    );
}

#[test]
fn an_existing_or_aliased_output_is_refused_and_overwrite_replaces_it() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let out = [SOURCE, "--out", LOOK];
    for name in [LOOK, NOTE] {
        std::fs::write(dir.join(name), "old").unwrap();
        assert_refused(dir, &path, &out, "exists; pass --overwrite to replace it");
        assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), "old");
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    // Under --overwrite the old files go before the call, so a failure leaves neither.
    let overwrite = [SOURCE, "--out", LOOK, "--overwrite"];
    std::fs::write(dir.join(LOOK), "old").unwrap();
    std::fs::write(dir.join(NOTE), "old").unwrap();
    reply(dir, "boom", 1);
    assert_eq!(status_of(&advise(dir, &path, &overwrite)), 1);
    assert_nothing_written(dir, "overwrite, then failed");
    std::fs::write(dir.join(LOOK), "old").unwrap();
    reply(dir, &envelope(&answer()).to_string(), 0);
    assert_eq!(status_of(&advise(dir, &path, &overwrite)), 0);
    assert_eq!(read_json(&dir.join(LOOK))["version"], 1);

    // Never the input or its sidecar, by name, through a link, or as the note.
    let source = std::fs::read(dir.join(SOURCE)).unwrap();
    symlink(dir.join(SIDECAR), dir.join("linked.json")).unwrap();
    std::fs::copy(dir.join(SIDECAR), dir.join("side.advice.json")).unwrap();
    for args in [
        [SOURCE, "--out", SOURCE, "--overwrite"].as_slice(),
        &[SOURCE, "--out", SIDECAR, "--overwrite"],
        &[SOURCE, "--out", "linked.json", "--overwrite"],
        &[
            SOURCE,
            "--sidecar",
            "side.advice.json",
            "--out",
            "side.json",
            "--overwrite",
        ],
    ] {
        assert_refused(dir, &path, args, "is the input or its sidecar");
    }
    assert_eq!(std::fs::read(dir.join(SOURCE)).unwrap(), source);
    assert_eq!(read_json(&dir.join(SIDECAR))["version"], 9);

    std::fs::create_dir(dir.join("folder")).unwrap();
    std::fs::create_dir(dir.join("full")).unwrap();
    std::fs::write(dir.join("full").join("x"), "").unwrap();
    for (args, expected) in [
        (vec![SOURCE, "--out", "none/look.json"], "does not exist"),
        (vec![SOURCE, "--out", "folder"], "is a folder"),
        (
            vec![SOURCE, "--out", LOOK, "--overwrite", "--sheets-dir", "full"],
            "is not empty",
        ),
        (
            vec![SOURCE, "--sheets-only"],
            "--sheets-only needs --sheets-dir",
        ),
        (
            vec![
                SOURCE,
                "--sheets-only",
                "--sheets-dir",
                "s",
                "--out",
                "x.json",
            ],
            "--sheets-only writes no look file",
        ),
        (vec![SOURCE], "--out is required"),
    ] {
        assert_refused(dir, &path, &args, expected);
    }
}

#[test]
fn a_sidecar_the_advisor_cannot_read_or_an_ffmpeg_without_its_filters_is_refused() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    step_clip(dir, 24, 12, &[]);
    let good = sidecar(dir, &[(0, 11, 1.0), (12, 23, 80.0)], 0);
    reply(dir, &envelope(&answer()).to_string(), 0);
    let path = sandbox(dir, "bin", true, None);
    let edit = |change: &dyn Fn(&mut Value)| {
        let mut sidecar = good.clone();
        change(&mut sidecar);
        sidecar.to_string()
    };
    let size = good["source"]["size_bytes"].as_u64().unwrap();
    let cases: Vec<(Option<String>, String)> = vec![
        (None, "cannot be read".into()),
        (Some("{".into()), "is not JSON".into()),
        (
            Some(good.to_string().replacen(
                "\"luminance_nits\":[1.0",
                "\"luminance_nits\":[NaN",
                1,
            )),
            "is not JSON".into(),
        ),
        (
            Some(edit(&|s| s["version"] = json!(8))),
            "is version 8; the advisor reads version 9".into(),
        ),
        (
            Some(edit(&|s| s["version"] = json!(10))),
            "is version 10".into(),
        ),
        (
            Some(edit(&|s| s["frames"] = json!({}))),
            "records no light levels".into(),
        ),
        (
            Some(edit(&|s| s["analysis"]["sample_rate"] = json!(3))),
            "skips frames (sample rate 3)".into(),
        ),
        (
            Some(edit(&|s| s["source"]["size_bytes"] = json!(size + 1))),
            format!("was written for 'clip.mkv' ({} bytes)", size + 1),
        ),
        (
            Some(edit(&|s| s["source"]["file_name"] = json!("other.mkv"))),
            "was written for 'other.mkv'".into(),
        ),
        (
            Some(edit(&|s| {
                s["analysis"]["luminance_mapping"] = json!("dovi84-bt2100-v1-spec420")
            })),
            "is an HLG measurement".into(),
        ),
        (
            Some(edit(&|s| s["scenes"] = json!([]))),
            "has no scenes".into(),
        ),
        (
            Some(edit(&|s| s["scenes"][0]["start"] = json!(1))),
            "has scene 0 out of order".into(),
        ),
        (
            Some(edit(&|s| s["scenes"][1]["start"] = json!(13))),
            "has scene 1 out of order".into(),
        ),
        (
            Some(edit(&|s| {
                s["scenes"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("mean_luminance_nits");
            })),
            "has no valid light level for scene 0".into(),
        ),
        (
            Some(edit(&|s| {
                s["frames"]["luminance_nits"].as_array_mut().unwrap().pop();
            })),
            "covers 24 frames but has 23 light levels".into(),
        ),
        (
            Some(edit(&|s| s["frames"]["luminance_nits"][3] = json!(10001.0))),
            "has an invalid light level at frame 3".into(),
        ),
        (
            Some(edit(&|s| s["source"]["stream_frames"] = json!(25))),
            "covers 24 frames after 0 leading pictures of 25".into(),
        ),
        (
            Some(edit(&|s| {
                s["source"]
                    .as_object_mut()
                    .unwrap()
                    .remove("leading_skipped_frames");
            })),
            "covers 24 frames after None leading pictures".into(),
        ),
    ];
    for (text, expected) in &cases {
        match text {
            Some(text) => std::fs::write(dir.join(SIDECAR), text).unwrap(),
            None => {
                let _ = std::fs::remove_file(dir.join(SIDECAR));
            }
        }
        assert_refused(dir, &path, &[SOURCE, "--out", LOOK], expected);
        assert_nothing_written(dir, expected);
    }

    // An ffmpeg without zscale cannot render the sheets.
    write_sidecar(dir, &good);
    let no_zscale = sandbox(dir, "no-zscale", true, Some("zscale"));
    let args = [SOURCE, "--out", LOOK];
    assert_refused(dir, &no_zscale, &args, "ffmpeg has no zscale filter");

    // The other side: the same sidecar under another name, given by --sidecar, is read.
    std::fs::rename(dir.join(SIDECAR), dir.join("measured.json")).unwrap();
    let output = advise(
        dir,
        &path,
        &[SOURCE, "--sidecar", "measured.json", "--out", LOOK],
    );
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
}

/// Leaves of a JSON object as (pointer, number).
fn numbers(value: &Value, prefix: &str, found: &mut Vec<(String, f64)>) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                numbers(child, &format!("{prefix}/{key}"), found);
            }
        }
        other => found.push((prefix.to_owned(), other.as_f64().unwrap())),
    }
}

/// On mkvdovi's own measurements: the sheets' light levels and dark weights are the conversion
/// record's, and mkvdovi converts with the advised file without falling back.
#[test]
fn mkvdovi_converts_with_the_advised_file_and_the_weights_match_its_record() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    // Three levels of 16 pictures, about 1.6, 16 and 900 nits: three shots that share one median,
    // which gives a dark weight between 0 and 1 (a mean of the logs would not).
    let source = format!(
        "nullsrc=s=256x144:r=24,format=yuv420p10le,geq=lum='if(lt(N\\,16)\\,{DARK}\\,\
         if(lt(N\\,32)\\,330\\,{BRIGHT}))+mod(X+N\\,32)':cb='512':cr='512'"
    );
    let x265 = format!("keyint=12:min-keyint=12:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}");
    let raw = encode(dir, "levels", &source, 48, &x265);
    mux(dir, SOURCE, &raw, &[]);
    let convert = |flags: &[&str]| {
        let _ = std::fs::remove_file(dir.join(OUTPUT));
        let _ = std::fs::remove_file(dir.join(CONVERSION_RECORD));
        let output = mkvdovi_cmd()
            .current_dir(dir)
            .arg(SOURCE)
            .args(["--keep-source", "--hwaccel", "none"])
            .args(flags)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", log_of(&output));
        (log_of(&output), read_json(&dir.join(CONVERSION_RECORD)))
    };
    let (_, record) = convert(&[]);
    assert_eq!(record["look"], "auto");

    reply(dir, &envelope(&answer()).to_string(), 0);
    let path = sandbox(dir, "bin", true, None);
    let output = advise(
        dir,
        &path,
        &[SOURCE, "--out", LOOK, "--sheets-dir", "sheets"],
    );
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    let rows = index(&dir.join("sheets"));
    let shots = record["shots"].as_array().unwrap();
    assert!(
        shots
            .iter()
            .any(|shot| (0.01..0.99).contains(&shot["dark_weight"].as_f64().unwrap())),
        "{shots:?}"
    );
    assert_eq!(rows.len(), shots.len());
    for row in &rows {
        let shot = &shots[row["shot"].parse::<usize>().unwrap()];
        let close = |key: &str, field: &str| {
            let (ours, theirs) = (number(row, key), shot[field].as_f64().unwrap());
            assert!(
                (ours - theirs).abs() <= 1e-9 * theirs.abs().max(1.0),
                "{key}: {row:?} {shot}"
            );
        };
        close("middle_nits", "middle_frame_nits");
        close("median_nits", "median_nits");
        close("dark_weight", "dark_weight");
    }

    let bytes = std::fs::read(dir.join(LOOK)).unwrap();
    let name = format!("file:{}", &sha256(&bytes)[..12]);
    assert_eq!(read_json(&dir.join(NOTE))["look"], name);
    let (log, record) = convert(&["--look", LOOK]);
    assert!(!log.contains("The look file"), "{log}");
    assert_eq!(record["look"], name);
    let (mut theirs, mut ours) = (Vec::new(), Vec::new());
    numbers(&record["controls"], "", &mut theirs);
    numbers(&serde_json::from_slice(&bytes).unwrap(), "", &mut ours);
    theirs.sort_by(|a, b| a.0.cmp(&b.0));
    ours.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(theirs, ours);
}

/// Review F1: an --out that names no file is refused, never a traceback.
#[test]
fn an_out_that_names_no_file_is_refused() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    for out in [".", "./", "/", ""] {
        assert_refused(dir, &path, &[SOURCE, "--out", out], "is a folder");
    }
}

/// Review F3: when the old note cannot be moved away under --overwrite, both old files stay. The
/// filesystem refuses only the note (a sticky shared folder where another user owns it), so the
/// script runs with os's unlink, remove, rename and replace refusing to move that one file.
#[test]
fn an_overwrite_that_cannot_remove_the_note_keeps_both_old_files() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    std::fs::write(dir.join(LOOK), "old look").unwrap();
    std::fs::write(dir.join(NOTE), "old note").unwrap();
    let guarded = "import importlib.util, os, sys\n\
        def refuse(real):\n\
        \x20   def call(source, *rest, **kw):\n\
        \x20       if os.fspath(source).endswith('.advice.json'):\n\
        \x20           raise PermissionError(1, 'Operation not permitted', os.fspath(source))\n\
        \x20       return real(source, *rest, **kw)\n\
        \x20   return call\n\
        for name in ('unlink', 'remove', 'rename', 'replace'):\n\
        \x20   setattr(os, name, refuse(getattr(os, name)))\n\
        spec = importlib.util.spec_from_file_location('advisor', sys.argv[1])\n\
        advisor = importlib.util.module_from_spec(spec)\n\
        spec.loader.exec_module(advisor)\n\
        sys.exit(advisor.main(sys.argv[2:]))\n";
    let output = Command::new(which("python3"))
        .args(["-B", "-c", guarded])
        .arg(script())
        .args([SOURCE, "--out", LOOK, "--overwrite"])
        .current_dir(dir)
        .env("PATH", &path)
        .output()
        .unwrap();
    let log = stderr_of(&output);
    assert_eq!(status_of(&output), 2, "{log}");
    assert!(log.contains("cannot be removed"), "{log}");
    assert!(!dir.join("claude.argv").exists(), "claude was called");
    assert_eq!(std::fs::read_to_string(dir.join(LOOK)).unwrap(), "old look");
    assert_eq!(std::fs::read_to_string(dir.join(NOTE)).unwrap(), "old note");
}

/// Review F6: a look file or note inside the kept sheet folder is refused, so it cannot replace
/// the index or a sheet; beside the folder it is taken.
#[test]
fn an_out_inside_the_sheet_folder_is_refused() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    std::fs::create_dir(dir.join("sheets")).unwrap();
    for out in [
        "sheets/sheets.tsv",
        "sheets/look.json",
        "./sheets/../sheets/x.json",
    ] {
        assert_refused(
            dir,
            &path,
            &[SOURCE, "--out", out, "--sheets-dir", "sheets"],
            "lies in --sheets-dir",
        );
    }
    let output = advise(
        dir,
        &path,
        &[SOURCE, "--out", LOOK, "--sheets-dir", "sheets"],
    );
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert!(dir.join("sheets/sheets.tsv").is_file());
}

/// Review F7: a claude found through a relative PATH entry is the one started, although it runs
/// in the sheet folder.
#[test]
fn a_claude_on_a_relative_path_entry_is_started() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    one_shot_title(dir);
    let output = advise(dir, "bin", &[SOURCE, "--out", LOOK]);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert_eq!(read_json(&dir.join(LOOK))["version"], 1);
}

/// Review F8: a sheet folder that cannot be made is refused before any work, and under
/// --overwrite the old files stay.
#[test]
fn a_sheet_folder_that_cannot_be_made_is_refused_before_overwrite() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    std::fs::write(dir.join("plain"), "").unwrap();
    std::fs::write(dir.join(LOOK), "old look").unwrap();
    std::fs::write(dir.join(NOTE), "old note").unwrap();
    assert_refused(
        dir,
        &path,
        &[
            SOURCE,
            "--out",
            LOOK,
            "--overwrite",
            "--sheets-dir",
            "plain/sheets",
        ],
        "--sheets-dir plain/sheets cannot be made",
    );
    assert_eq!(std::fs::read_to_string(dir.join(LOOK)).unwrap(), "old look");
    assert_eq!(std::fs::read_to_string(dir.join(NOTE)).unwrap(), "old note");
}

/// Review F9: the answer schema carries the structure only. The bounds and the reason length are
/// the script's own checks (`each_bound_is_taken_and_a_step_past_it_is_refused`), so no keyword
/// the structured-output API may refuse is sent.
#[test]
fn the_answer_schema_sends_no_bound_keywords() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    let argv = argv(dir);
    let schema: Value = serde_json::from_str(flag(&argv, "--json-schema")).unwrap();
    let text = schema.to_string();
    for keyword in ["minimum", "maximum", "minLength", "maxLength"] {
        assert!(!text.contains(keyword), "{keyword} in {text}");
    }
    assert_eq!(
        schema.pointer("/properties/target_100/properties/gamma/properties/dark/type"),
        Some(&json!("number"))
    );
    assert_eq!(
        schema
            .pointer("/properties/reasons/required")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(5)
    );
}

/// Review F10: an integer too large for a float is an invalid number, in the sidecar (exit 2)
/// and in the answer (exit 1), never a traceback.
#[test]
fn an_integer_too_large_for_a_float_is_refused() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let huge = format!("1{}", "0".repeat(400));
    let answer = envelope(&answer()).to_string().replacen("0.14", &huge, 1);
    reply(dir, &answer, 0);
    let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
    let log = stderr_of(&output);
    assert_eq!(status_of(&output), 1, "{log}");
    assert!(
        log.contains("No look file written: the answer's target_100.gamma.bright = "),
        "{log}"
    );
    assert!(log.contains(" is outside "), "{log}");
    assert_nothing_written(dir, "huge answer");

    let sidecar = std::fs::read_to_string(dir.join(SIDECAR)).unwrap();
    let first = sidecar.find("\"luminance_nits\":[").unwrap() + "\"luminance_nits\":[".len();
    let end = first + sidecar[first..].find([',', ']']).unwrap();
    std::fs::write(
        dir.join(SIDECAR),
        format!("{}{huge}{}", &sidecar[..first], &sidecar[end..]),
    )
    .unwrap();
    assert_refused(
        dir,
        &path,
        &[SOURCE, "--out", LOOK],
        "has an invalid light level at frame 0",
    );
}
