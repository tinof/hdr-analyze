//! Films and runs shared by the tests of `mkvdovi manifest --read-url` (`manifest_address.rs`) and
//! `--live-dir` (`live_manifest.rs`). Each test crate uses a different subset.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use dovi_rpu_builder::manifest::{LiveChunk, LiveHeader, LiveManifest, PlaybackManifest};
use serde_json::{json, Value};

use crate::film_server::TOKEN;
use crate::live_parts::assert_parts_are;
use crate::playback::*;

/// Lengths and luma levels of the shots: 640 frames, with the light levels on both ends of the
/// look's dark weight and between them. By hand, the chunk borders are 260 (after shot 5) and 510
/// (after shot 10).
pub const SHOTS: [(u32, u32); 14] = [
    (30, 150),
    (60, 600),
    (20, 300),
    (50, 420),
    (40, 180),
    (60, 800),
    (70, 350),
    (25, 500),
    (15, 160),
    (80, 700),
    (60, 260),
    (40, 640),
    (50, 330),
    (40, 560),
];
pub const BORDERS: [u64; 3] = [260, 510, 640];

pub fn shots_source() -> String {
    let mut first = 0;
    let levels: Vec<String> = SHOTS
        .iter()
        .map(|&(length, level)| {
            let shot = format!("{level}*between(N\\,{first}\\,{})", first + length - 1);
            first += length;
            shot
        })
        .collect();
    format!(
        "nullsrc=s=128x72:r=24,format=yuv420p10le,geq=lum='{}+mod(X*3+N*7\\,40)':cb='512':cr='512'",
        levels.join("+")
    )
}

pub const GOP: &str = "keyint=24:min-keyint=24:bframes=3:b-adapt=0";
/// `MASTERING` without the light levels.
pub const MASTERING_ONLY: &str = "hdr10=1:\
     master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1)";

/// `<dir>/clip.mkv` of the 640-frame source with these x265 parameters.
pub fn film(dir: &Path, x265: &str) -> PathBuf {
    film_of(dir, &shots_source(), x265)
}

pub fn film_of(dir: &Path, source: &str, x265: &str) -> PathBuf {
    let raw = encode(dir, "film", source, 640, &format!("{GOP}:{x265}"));
    let film = mux(dir, SOURCE, &raw, &[]);
    std::fs::remove_file(raw).unwrap();
    film
}

/// A few MB of the same shots with noise, for the tests where the film ends or waits midway. Within
/// 32 KB FFmpeg reads forward instead of seeking, so in a smaller film it would run into that place
/// on its way to the index at the end.
pub fn noisy_film(dir: &Path) -> PathBuf {
    let source = shots_source().replace("+mod(", "+random(1)*60+mod(");
    let film = film_of(dir, &source, &format!("crf=12:{PQ_TAGS}:{MASTERING}"));
    let bytes = std::fs::metadata(&film).unwrap().len();
    assert!(bytes > 1_000_000, "{bytes}");
    film
}

/// A 48-frame film in `dir`, for the cases that end before or without an analysis.
pub fn short_film(dir: &Path) -> PathBuf {
    let raw = encode(
        dir,
        "short",
        STEP,
        48,
        &format!("{GOP}:{PQ_TAGS}:{MASTERING}"),
    );
    mux(dir, SOURCE, &raw, &[])
}

/// `mkvdovi manifest clip.mkv` in `dir` with its work directory `name`.
pub fn command(dir: &Path, name: &str, flags: &[&str]) -> Command {
    let mut command = mkvdovi_cmd();
    command
        .current_dir(dir)
        .args(["manifest", SOURCE, "--hwaccel", "none", "--work-dir", name])
        .args(flags);
    // No read of an address may go through a proxy.
    for proxy in ["http_proxy", "all_proxy"] {
        command.env(proxy, "http://127.0.0.1:9");
    }
    command
}

pub struct Run {
    pub output: Output,
    pub work: PathBuf,
    pub live: PathBuf,
}

impl Run {
    pub fn text(&self) -> String {
        log_of(&self.output)
    }

    pub fn last_line(&self) -> String {
        let text = String::from_utf8_lossy(&self.output.stderr).into_owned();
        let line = text.trim_end().lines().next_back().unwrap_or_default();
        // After the mark of its kind.
        line.trim_start().chars().skip(2).collect()
    }

    pub fn manifest(&self) -> Vec<u8> {
        std::fs::read(self.work.join(MANIFEST)).unwrap_or_else(|_| panic!("{}", self.text()))
    }

    pub fn assert_no_manifest(&self, status: i32) {
        assert_eq!(self.output.status.code(), Some(status), "{}", self.text());
        assert!(!self.work.join(MANIFEST).exists(), "{}", self.text());
    }

    /// The address shows up with its host and port only, in messages and in every file.
    pub fn assert_no_token(&self) {
        assert!(!self.text().contains(TOKEN), "{}", self.text());
        for dir in [&self.work, &self.live] {
            for file in std::fs::read_dir(dir).into_iter().flatten() {
                let file = file.unwrap().path();
                let bytes = std::fs::read(&file).unwrap();
                let found = bytes
                    .windows(TOKEN.len())
                    .any(|part| part == TOKEN.as_bytes());
                assert!(!found, "{}", file.display());
            }
        }
    }

    /// No chunk in the live directory is marked as the last one.
    pub fn assert_no_last_chunk(&self) {
        let is_last = |part: &Value| part.get("last") == Some(&json!(true));
        assert!(!self.parts().values().any(is_last), "{}", self.text());
    }

    /// The parts in the live directory, by name.
    pub fn parts(&self) -> BTreeMap<String, Value> {
        let mut parts = BTreeMap::new();
        for file in std::fs::read_dir(&self.live).unwrap() {
            let file = file.unwrap();
            let name = file.file_name().to_string_lossy().into_owned();
            parts.insert(name, read_json(&file.path()));
        }
        parts
    }

    /// The live directory holds the header and the numbered chunks of this run's manifest and
    /// nothing else. Returns the header and the picture each chunk covers up to.
    pub fn assert_live(&self) -> (Value, Vec<u64>) {
        assert!(self.output.status.success(), "{}", self.text());
        let mut parts = self.parts();
        let header = parts.remove("header.json").unwrap();
        let names: Vec<String> = parts.keys().cloned().collect();
        let expected: Vec<String> = (0..parts.len())
            .map(|index| format!("chunk-{index:06}.json"))
            .collect();
        assert_eq!(names, expected);
        let line = format!(
            "Live manifest: {} chunks written to {}, the last one included.",
            names.len(),
            self.live.file_name().unwrap().to_string_lossy()
        );
        assert_eq!(self.last_line(), line);

        let chunks: Vec<Value> = parts.into_values().collect();
        let finished: Value = serde_json::from_slice(&self.manifest()).unwrap();
        assert_parts_are(&header, &chunks, &finished);

        // The player's reader comes to the same result.
        let header_text = LiveHeader::parse(&header.to_string()).unwrap();
        let mut reader = LiveManifest::new(header_text).unwrap();
        for chunk in &chunks {
            reader
                .append(&LiveChunk::parse(&chunk.to_string()).unwrap())
                .unwrap();
        }
        let finished = PlaybackManifest::from_value(&finished).unwrap();
        reader.matches_playback(&finished).unwrap();
        let covered = chunks.iter().map(|chunk| chunk["covered_to"].as_u64());
        (header, covered.map(Option::unwrap).collect())
    }
}

pub fn run_manifest(dir: &Path, name: &str, flags: &[&str]) -> Run {
    finished(dir, name, command(dir, name, flags).output().unwrap())
}

pub fn finished(dir: &Path, name: &str, output: Output) -> Run {
    Run {
        output,
        work: dir.join(name),
        live: dir.join(format!("{name}-live")),
    }
}

/// A run with `--live-dir <name>-live`.
pub fn run_live(dir: &Path, name: &str, flags: &[&str]) -> Run {
    let live = format!("{name}-live");
    run_manifest(dir, name, &[&["--live-dir", &live], flags].concat())
}
