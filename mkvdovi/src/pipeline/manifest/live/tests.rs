//! The thread that follows the live log, with logs written by the test instead of the analyzer.

use std::io::Write;
use std::sync::mpsc;
use std::time::Instant;

use clap::Parser;
use serde_json::{json, Value};

use super::super::identity::{hex, FileIdentity};
use super::*;
use crate::film::{Address, Film};
use crate::metadata::HdrFormat;

const FRAMES_PER_SHOT: u64 = 100;

fn args(flags: &[&str]) -> Args {
    Args::try_parse_from(["mkvdovi"].iter().chain(flags)).unwrap()
}

/// The log of an HDR10 film of `shots` shots without B-frames, line by line; the last line is the
/// `end` record.
fn log_lines(shots: u64) -> Vec<String> {
    let digest = hex(&[0xaa; 32]);
    let mut lines = vec![json!({
        "record": "start", "format": "hdr-analyze.live-log", "version": 1,
        "analyzer_version": "0.10.1", "au_table_version": 1,
        "source": {"file_name": "film.mkv", "size_bytes": 1000, "head_sha256": digest,
                   "tail_sha256": digest},
        "track": {"container": "matroska", "codec": "hevc", "width": 64, "height": 64,
                  "codec_private_sha256": digest, "time_base": [1, 1000]},
        "leading_skipped": 0,
        "scene": {"detector": "global", "metric": "hist", "threshold": 3.0, "min_length": 12},
        "sidecar": {
            "version": 9, "source": {"file_name": "film.mkv", "size_bytes": 1000, "width": 64,
                                     "height": 64, "leading_skipped_frames": 0},
            "analysis": {"downscale": 1, "sample_rate": 1, "gpu": false, "no_crop": false,
                         "luminance_mapping": "pq"},
        },
    })];
    let rows = shots * FRAMES_PER_SHOT;
    lines.push(json!({
        "record": "aus", "start": 0, "count": rows, "pts_first": 0,
        "pts_delta": vec![42; rows as usize - 1], "size": vec![9; rows as usize],
        "non_picture": [], "irap_crc32": [[0, 7]],
    }));
    for index in 0..shots {
        let start = index * FRAMES_PER_SHOT;
        lines.push(json!({
            "record": "shot", "index": index,
            "scene": {"start": start, "end": start + FRAMES_PER_SHOT - 1, "min_pq_12bit": 0,
                      "avg_luma_pq_12bit": 700, "avg_max_rgb_pq_12bit": 700 + index,
                      "max_pq_12bit": 2100, "mean_luminance_nits": 10.0},
            "luminance_nits": vec![10.0; FRAMES_PER_SHOT as usize],
        }));
    }
    lines.push(json!({"record": "end", "aus": rows}));
    lines.iter().map(|line| format!("{line}\n")).collect()
}

struct Run {
    _dir: tempfile::TempDir,
    live: Live,
    /// Whether the chunks are there for the last one.
    complete: bool,
}

impl Run {
    fn files(&self) -> Vec<String> {
        files(&self.live.dir)
    }
}

fn files(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Runs the live part beside `analysis`, which gets the log's path and the live directory. Fails
/// when it has not ended within a minute.
fn follow(analysis: impl FnOnce(&Path, &Path) + Send + 'static) -> Run {
    follow_with(false, analysis)
}

/// [`follow`], for a run with or without `--light`.
fn follow_with(light: bool, analysis: impl FnOnce(&Path, &Path) + Send + 'static) -> Run {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new("film.mkv", Some(dir.path()), None);
        let target = dir.path().join("live");
        let mut live = Live::start(&target, "film.mkv", &paths).unwrap();
        let address = Address::parse("http://127.0.0.1:9/film.mkv").unwrap();
        let answer = json!({"media": {"track": [{"@type": "Video", "MaxCLL": "1000"}]}});
        address.quick_mediainfo.set(Some(answer)).unwrap();
        let mut args = args(&[]);
        args.light = light;
        let settings = Settings {
            film: Film::new("film.mkv", Some(&address)),
            args: &args,
            hdr_type: HdrFormat::Hdr10Unsupported,
            hlg_composer: None,
            look: None,
            identity: FileIdentity {
                size_bytes: 1000,
                head: [0xaa; 32],
                tail: [0xaa; 32],
            },
        };
        let log = live.log.clone();
        let ((), chunks) = live.during(&settings, || analysis(&log, &target));
        let complete = chunks.is_some_and(|chunks| chunks.is_complete());
        let _ = sender.send(Run {
            _dir: dir,
            live,
            complete,
        });
    });
    let minute = Duration::from_secs(60);
    receiver.recv_timeout(minute).expect("the thread goes on")
}

/// Writes to the log as the analyzer does: into the file that exists.
fn append(log: &Path, text: &str) {
    let mut file = OpenOptions::new().append(true).open(log).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

fn wait_for(path: &Path) {
    let started = Instant::now();
    while !path.exists() {
        assert!(started.elapsed() < Duration::from_secs(60), "no {path:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Shot 2 closes chunk 0 and shot 5 chunk 1, each while the log is still open.
#[test]
fn each_part_is_written_while_the_analyzer_still_runs() {
    let run = follow(|log, dir| {
        let lines = log_lines(7);
        append(log, &lines[0]);
        wait_for(&dir.join("header.json"));
        // A line counts once it is whole.
        append(log, &lines[1]);
        append(log, &lines[2..4].concat());
        let (half, rest) = lines[4].split_at(40);
        append(log, half);
        std::thread::sleep(POLL * 4);
        assert_eq!(files(dir), ["header.json"]);
        append(log, rest);
        wait_for(&dir.join("chunk-000000.json"));
        append(log, &format!("\n{}", lines[5..8].concat()));
        wait_for(&dir.join("chunk-000001.json"));
        append(log, &lines[8..].concat());
    });
    assert!(run.complete);
    assert_eq!((run.live.written, run.live.finished), (2, false));
    let expected = ["chunk-000000.json", "chunk-000001.json", "header.json"];
    assert_eq!(run.files(), expected);
    let chunk = fs::read(run.live.dir.join(expected[1])).unwrap();
    let chunk: Value = serde_json::from_slice(&chunk).unwrap();
    assert_eq!(
        (&chunk["index"], &chunk["covered_to"]),
        (&json!(1), &json!(600))
    );
}

/// A killed analyzer leaves a log without its last record, perhaps in the middle of a line. What
/// was written stays, and the thread ends with the analyzer.
#[test]
fn an_analyzer_that_is_killed_ends_the_thread() {
    let run = follow(|log, _| {
        let lines = log_lines(7).concat();
        let cut = lines.find(r#""index":4"#).unwrap();
        append(log, &lines[..cut]);
    });
    assert!(!run.complete);
    assert_eq!(run.live.written, 1);
    assert_eq!(run.files(), ["chunk-000000.json", "header.json"]);

    // Killed before it wrote anything, or refused by its own checks.
    let run = follow(|_, _| {});
    assert!(!run.complete && run.files().is_empty());
}

#[test]
fn a_log_that_stops_or_does_not_parse_ends_the_live_part_only() {
    for (last, name) in [
        (
            json!({"record": "stopped", "reason": "the GPU failed"}).to_string(),
            "stopped",
        ),
        ("{\"record\":\"shot\",".to_owned(), "broken"),
        (json!({"record": "later"}).to_string(), "unknown"),
    ] {
        let run = follow(move |log, _| {
            let lines = log_lines(7);
            append(log, &lines[..5].concat());
            append(log, &format!("{last}\n"));
            // Nothing after such a line counts.
            append(log, &lines[5..].concat());
        });
        assert!(!run.complete, "{name}");
        assert_eq!(run.files(), ["chunk-000000.json", "header.json"], "{name}");
    }
}

#[test]
fn a_part_that_cannot_be_written_ends_the_live_part_only() {
    let run = follow(|log, dir| {
        let lines = log_lines(7);
        append(log, &lines[0]);
        wait_for(&dir.join("header.json"));
        // Another writer holds the second chunk's temp file.
        fs::write(dir.join("chunk-000001.json.tmp"), "theirs").unwrap();
        append(log, &lines[1..].concat());
    });
    assert!(!run.complete);
    assert_eq!(run.live.written, 1);
    let expected = ["chunk-000000.json", "chunk-000001.json.tmp", "header.json"];
    assert_eq!(run.files(), expected);
}

#[test]
fn a_log_of_another_film_or_format_gives_no_header() {
    let sidecar_version = |version: u64| {
        let start: Value = serde_json::from_str(&log_lines(3)[0]).unwrap();
        let mut sidecar = start["sidecar"].clone();
        sidecar["version"] = json!(version);
        sidecar
    };
    let newer = sidecar_version(u64::from(crate::metadata::L1_SIDECAR_MAX_VERSION) + 1);
    for (key, value, named) in [
        ("format", json!("other"), "format"),
        ("version", json!(2), "version"),
        ("au_table_version", json!(2), "table version"),
        (
            "source",
            json!({"file_name": "other.mkv", "size_bytes": 1000, "head_sha256": "",
                          "tail_sha256": ""}),
            "source",
        ),
        ("sidecar", json!({}), "sidecar"),
        ("sidecar", sidecar_version(0), "sidecar version"),
        ("sidecar", newer, "newer sidecar version"),
    ] {
        let run = follow(move |log, _| {
            let mut lines = log_lines(3);
            let mut start: Value = serde_json::from_str(&lines[0]).unwrap();
            start[key] = value;
            lines[0] = format!("{start}\n");
            append(log, &lines.concat());
        });
        assert!(!run.complete, "{named}");
        assert!(run.files().is_empty(), "{named}");
    }
}

/// The finished manifest would refuse the other kind of measurement, but only after the whole film.
#[test]
fn a_log_of_the_other_kind_of_measurement_gives_no_header() {
    for (asked, logged) in [(false, false), (false, true), (true, false), (true, true)] {
        let run = follow_with(asked, move |log, _| {
            let mut lines = log_lines(3);
            if logged {
                let mut start: Value = serde_json::from_str(&lines[0]).unwrap();
                start["sidecar"]["version"] = json!(10);
                start["sidecar"]["analysis"]["sampling"] = json!("studio-keyframes-v1");
                lines[0] = format!("{start}\n");
            }
            append(log, &lines.concat());
        });
        assert_eq!(run.complete, asked == logged, "{asked} {logged}");
        assert_eq!(run.files().is_empty(), asked != logged, "{asked} {logged}");
    }
}

#[test]
fn a_directory_with_anything_in_it_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let accurate = args(&[]);
    let new = dir.path().join("new");
    check(&new, &accurate).unwrap();
    assert!(!new.exists());
    fs::create_dir(&new).unwrap();
    check(&new, &accurate).unwrap();
    fs::write(new.join(".hidden"), "").unwrap();
    let refusal = check(&new, &accurate).unwrap_err();
    assert!(refusal.reason.contains("is not empty"), "{refusal:?}");
    let refusal = check(&new.join(".hidden"), &accurate).unwrap_err();
    assert!(refusal.reason.contains("cannot be used"), "{refusal:?}");

    // The analyzer refuses its live log when it skips frames; half resolution is no problem.
    let other = dir.path().join("other");
    check(&other, &args(&["--analysis-quality", "balanced"])).unwrap();
    let refusal = check(&other, &args(&["--analysis-quality", "fast"])).unwrap_err();
    assert!(refusal.reason.contains("skips frames"), "{refusal:?}");
}

#[test]
fn the_directory_must_be_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let (work, live) = (dir.path().join("work"), dir.path().join("live"));
    fs::create_dir(&work).unwrap();
    fs::create_dir(&live).unwrap();
    let out = live.join("film.json");
    for paths in [
        Paths::new("film.mkv", Some(&live), None),
        Paths::new("film.mkv", Some(&work.join("../live")), None),
        Paths::new("film.mkv", Some(&work), Some(&out)),
    ] {
        let refusal = Live::start(&live, "film.mkv", &paths).err().unwrap();
        assert!(refusal.reason.contains("choose another"), "{refusal:?}");
        assert!(files(&live).is_empty());
    }
}

/// Both runs saw an empty directory in [`check`]. The second is refused whether the first has written
/// its header or not, and leaves the first one's files alone.
#[test]
fn only_one_run_takes_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("live");
    let paths = Paths::new("film.mkv", Some(dir.path()), None);
    let refused = || {
        let refusal = Live::start(&target, "film.mkv", &paths).err().unwrap();
        assert!(
            refusal.reason.contains("another run took it"),
            "{refusal:?}"
        );
    };
    let mut first = Live::start(&target, "film.mkv", &paths).unwrap();
    refused();
    assert_eq!(files(&target), ["header.json.tmp"]);
    first.write_header("{}").unwrap();
    refused();
    drop(first);
    assert_eq!(files(&target), ["header.json"]);

    // A run that wrote nothing leaves the directory as it was.
    let other = dir.path().join("other");
    drop(Live::start(&other, "film.mkv", &paths).unwrap());
    assert!(files(&other).is_empty());
}

/// Neither may cost the finished manifest: the run goes on without the live part.
#[test]
fn a_directory_or_a_log_that_cannot_be_written_ends_the_live_part_only() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    fs::write(&file, "").unwrap();
    let paths = Paths::new("film.mkv", Some(dir.path()), None);
    let mut live = Live::start(&file.join("live"), "film.mkv", &paths).unwrap();
    assert!(live.usable().is_none());

    let target = dir.path().join("live");
    let no_work = Paths::new("film.mkv", Some(&dir.path().join("missing")), None);
    let mut live = Live::start(&target, "film.mkv", &no_work).unwrap();
    assert!(live.usable().is_none());
    drop(live);
    assert!(files(&target).is_empty());
}

#[test]
fn every_run_has_a_log_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let input = "/films/A Film.2024.mkv";
    let paths = Paths::new(input, Some(dir.path()), None);
    let mut logs = Vec::new();
    for run in 1..=3 {
        let target = dir.path().join(format!("live-{run}"));
        let live = Live::start(&target, input, &paths).unwrap();
        fs::write(&live.log, "an older run").unwrap();
        logs.push(live.log.file_name().unwrap().to_string_lossy().into_owned());
    }
    let expected = [1, 2, 3].map(|number| format!("A Film.2024.live-{number}.jsonl"));
    assert_eq!(logs, expected);
}
