//! `mkvdovi manifest --live-dir` for Dolby Vision films with CM v2.9 RPUs (ROADMAP WS4.28,
//! docs/LIVE_MANIFEST.md), measured with `--light` or in full. The oracle is the version 1
//! manifest, as in `live_manifest.rs`.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no `hdr_analyzer_mvp` that writes the AU table is built next to the test's
//! mkvdovi binary (`cargo build -p hdr_analyzer_mvp`).

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[allow(dead_code)]
#[path = "support/film_server.rs"]
mod film_server;
#[path = "support/graded.rs"]
mod graded;
#[path = "support/live_parts.rs"]
mod live_parts;
#[path = "support/live_run.rs"]
mod live_run;

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::json;

use self::film_server::{Behaviour, FilmServer};
use self::live_run::*;
use self::playback::*;

/// The shots of `live_run::SHOTS` with noise, graded by a studio that saw the same cuts. The file
/// states no light levels. Its bytes; the file is `<dir>/clip.mkv`.
fn graded_film(dir: &Path) -> Vec<u8> {
    let source = shots_source().replace("+mod(", "+random(1)*60+mod(");
    let settings = format!("{GOP}:crf=12:{PQ_TAGS}:{MASTERING_ONLY}");
    let raw = encode(dir, "film", &source, 640, &settings);
    // The noise adds 30 codes on average and the pattern 20.
    let mean = |level: u32| ((level + 50 - 64) * 4095 / 876) as u16;
    let shots = SHOTS.map(|(length, level)| (length, mean(level)));
    let bytes = std::fs::read(graded::grade(dir, &raw, &shots)).unwrap();
    assert!(bytes.len() > 1_000_000, "{}", bytes.len());
    bytes
}

/// The first shots of a graded film are there while its end has not arrived, and all parts
/// together are the manifest of a run on the whole film. A rerun gives the same files.
#[test]
fn a_graded_film_has_its_first_parts_before_it_has_arrived() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let film = graded_film(dir);
    let plain = run_manifest(dir, "plain", &["--light"]);
    assert!(plain.output.status.success(), "{}", plain.text());

    let held = Behaviour {
        hold_at: Some(film.len() * 19 / 20),
        analyzer_only: true,
        ..Behaviour::default()
    };
    let server = FilmServer::start(film, held);
    let url = server.url();
    let flags = ["--light", "--read-url", &url, "--live-dir", "held-live"];
    let mut child = command(dir, "held", &flags)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !dir.join("held-live/chunk-000000.json").exists() {
        assert!(child.try_wait().unwrap().is_none(), "the run ended early");
        assert!(started.elapsed() < Duration::from_secs(300), "no chunk yet");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!dir.join("held").join(MANIFEST).exists());
    server.release();
    let held = finished(dir, "held", child.wait_with_output().unwrap());
    let (header, covered) = held.assert_live();
    assert_eq!(covered, BORDERS);
    assert!(held.manifest() == plain.manifest(), "the manifests differ");
    assert_eq!(header["class"], "approximate");
    assert_eq!(header["analysis"]["sampling"], "studio-keyframes-v1");
    assert_eq!(header["look"], json!({"name": "auto"}));
    // A part of the pictures says nothing about the film's light levels, so they are final.
    assert_eq!(header["provisional"], json!([]));
    held.assert_no_token();

    let rerun = run_live(dir, "rerun", &["--light"]);
    rerun.assert_live();
    assert_eq!(rerun.parts(), held.parts());
}

/// Half a film must never look like a whole one.
#[test]
fn a_graded_film_that_stops_arriving_gets_no_manifest_and_no_last_part() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let film = graded_film(dir);
    let cut = Behaviour {
        cut_at: Some(film.len() * 19 / 20),
        analyzer_only: true,
        ..Behaviour::default()
    };
    let server = FilmServer::start(film, cut);
    let run = run_live(dir, "cut", &["--light", "--read-url", &server.url()]);
    run.assert_no_manifest(1);
    run.assert_no_last_chunk();
    let ending = "written to cut-live, without the last one.";
    assert!(run.last_line().ends_with(ending), "{}", run.text());
}

/// The full measurement of a graded film goes out in parts like that of an HDR10 film.
#[test]
fn a_full_measurement_of_a_graded_film_has_parts_too() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    graded_film(dir);
    let plain = run_manifest(dir, "plain", &[]);
    assert!(plain.output.status.success(), "{}", plain.text());
    let live = run_live(dir, "full", &[]);
    let (header, covered) = live.assert_live();
    assert_eq!(covered, BORDERS);
    assert!(live.manifest() == plain.manifest(), "the manifests differ");
    assert_eq!(header["class"], "full");
    assert!(header["analysis"].get("sampling").is_none());
    let light_levels = json!(["max_content_light_level", "max_frame_average_light_level"]);
    assert_eq!(header["provisional"], light_levels);
}
