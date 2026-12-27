//! Clips, sidecars and the `claude` shim shared by the tests of `scripts/look-advisor/`
//! (`look_advisor.rs`, `look_convert.rs`). Declared after `support/playback.rs`, whose helpers it
//! uses.

#![allow(dead_code)]

use std::collections::HashMap;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

use super::playback::*;

pub const SIDECAR: &str = "clip_measurements.bin.l1.json";
pub const LOOK: &str = "advised.look.json";
pub const NOTE: &str = "advised.look.advice.json";

/// The PQ luma codes of the dark and the bright pictures: about 20 and 250 of 255 in a tile.
pub const DARK: u32 = 200;
pub const BRIGHT: u32 = 700;

pub fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/look-advisor/look-advisor.py")
}

/// Where `tool` is on the test's own PATH.
pub fn which(tool: &str) -> PathBuf {
    let found = run(Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {tool}")));
    PathBuf::from(String::from_utf8_lossy(&found.stdout).trim())
}

/// The interpreter behind `python3` on the test's own PATH. pyenv puts a bash script there, which
/// cannot start under the PATH of `sandbox`.
pub fn python3() -> PathBuf {
    let found =
        run(Command::new(which("python3")).args(["-c", "import sys; print(sys.executable)"]));
    PathBuf::from(String::from_utf8_lossy(&found.stdout).trim())
}

pub fn step_source(step: u32) -> String {
    format!(
        "nullsrc=s=256x144:r=24,format=yuv420p10le,\
         geq=lum='if(lt(N\\,{step})\\,{DARK}\\,{BRIGHT})+mod(X+N\\,32)':cb='512':cr='512'"
    )
}

pub fn step_raw(dir: &Path, frames: u32, step: u32) -> PathBuf {
    let x265 = format!("keyint=12:min-keyint=12:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}");
    encode(dir, "step", &step_source(step), frames, &x265)
}

/// `<dir>/clip.mkv`: `frames` pictures, dark before `step` and bright from it, muxed by mkvmerge
/// with `extra` options before the video.
pub fn step_clip(dir: &Path, frames: u32, step: u32, extra: &[&str]) {
    let raw = step_raw(dir, frames, step);
    mux(dir, SOURCE, &raw, extra);
}

/// A sidecar v9 for `<dir>/clip.mkv` with these scenes (first and last measured frame, light
/// level of each of its frames), after `leading` undecodable pictures.
pub fn sidecar(dir: &Path, scenes: &[(u32, u32, f64)], leading: u64) -> Value {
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

pub fn write_sidecar(dir: &Path, sidecar: &Value) {
    std::fs::write(dir.join(SIDECAR), sidecar.to_string()).unwrap();
}

pub fn executable(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A PATH of its own, `<dir>/<bin>`: ffmpeg (a shim that hides the `hidden` filter from
/// `-filters`, when given) and ffprobe, and with `claude` a shim that counts its calls in
/// `<dir>/calls`, records its arguments, folder, files, environment and stdin as `<dir>/claude.*`
/// (the last call) and its stdin as `<dir>/claude.<n>.stdin` (call n, from 1), then hangs while
/// `<dir>/hang` exists, or prints `<dir>/reply.<n>` and exits with `<dir>/status.<n>` when they
/// exist, else `<dir>/reply` and `<dir>/status`.
pub fn sandbox(dir: &Path, bin: &str, claude: bool, hidden: Option<&str>) -> String {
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
                 printf '%s\\n' \"$@\" > \"$D/claude.argv\"\necho $$ > \"$D/claude.pid\"\npwd > \"$D/claude.cwd\"\n\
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

pub fn status_of(output: &Output) -> i32 {
    output.status.code().expect("the advisor exited")
}

pub fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// An answer inside the bounds that moves every control away from auto.
pub fn answer() -> Value {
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

/// `claude -p --output-format json`'s result with `answer` as the structured output, billed
/// to two models as Claude Code reports it in `modelUsage`.
pub fn envelope(answer: &Value) -> Value {
    json!({"type": "result", "subtype": "success", "is_error": false, "result": "",
    "structured_output": answer, "total_cost_usd": 0.25,
    "modelUsage": {
        "claude-opus-5-6": {"inputTokens": 30, "outputTokens": 900,
            "cacheReadInputTokens": 80000, "cacheCreationInputTokens": 7000,
            "thinkingTokens": 600, "costUSD": 0.24, "contextWindow": 1000000},
        "claude-haiku-5-5": {"inputTokens": 3000, "outputTokens": 20, "costUSD": 0.01}
    }})
}

/// Every call replies `text` and exits with `status`; the call count starts again.
pub fn reply(dir: &Path, text: &str, status: i32) {
    replies(dir, &[]);
    std::fs::write(dir.join("reply"), text).unwrap();
    std::fs::write(dir.join("status"), status.to_string()).unwrap();
}

/// Call n (from 1) replies `each[n - 1]`; a later call replies as `reply` set. The call count
/// starts again and earlier per-call replies and stdin records go.
pub fn replies(dir: &Path, each: &[(String, i32)]) {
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
pub fn calls(dir: &Path) -> u32 {
    std::fs::read_to_string(dir.join("calls")).map_or(0, |text| text.trim().parse().unwrap())
}

/// One shot on a 24-picture clip, and a sandbox whose claude shim replies with `answer()`.
pub fn one_shot_title(dir: &Path) -> String {
    step_clip(dir, 24, 12, &[]);
    write_sidecar(dir, &sidecar(dir, &[(0, 23, 5.0)], 0));
    reply(dir, &envelope(&answer()).to_string(), 0);
    sandbox(dir, "bin", true, None)
}

/// The advisor in `dir` with this PATH; CLAUDECODE is set, as in a Claude Code session.
pub fn advise(dir: &Path, path: &str, args: &[&str]) -> Output {
    Command::new(python3())
        .arg(script())
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .env("CLAUDECODE", "1")
        .output()
        .unwrap()
}

/// `sheets.tsv` as one map per tile.
pub fn index(sheets: &Path) -> Vec<HashMap<String, String>> {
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
