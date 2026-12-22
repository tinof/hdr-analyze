//! `mkvdovi manifest --live-dir` (ROADMAP P15.8, docs/LIVE_MANIFEST.md) end to end. The oracle is
//! the version 1 manifest: the parts of a live manifest, joined here in JSON, must be the finished
//! manifest of their own run, and that one the bytes of a run without the flag.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no `hdr_analyzer_mvp` that writes the AU table (`au-table-v1`) is built
//! next to the test's mkvdovi binary (`cargo build -p hdr_analyzer_mvp`).

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/film_server.rs"]
mod film_server;
#[path = "support/live_parts.rs"]
mod live_parts;
#[path = "support/live_run.rs"]
mod live_run;

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use self::film_server::{Behaviour, FilmServer};
use self::live_run::*;
use self::playback::*;

/// Starts a run with both flags, for the tests that look at it while it runs.
fn start_live(dir: &Path, name: &str, server: &FilmServer) -> Child {
    let live = format!("{name}-live");
    command(
        dir,
        name,
        &["--read-url", &server.url(), "--live-dir", &live],
    )
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(300), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Reads the live directory again and again while `child` runs: a part has its whole content from
/// the moment its name is there, no chunk is there before the header, and the last chunk comes after
/// `manifest`. Returns how many parts it saw.
fn watch_parts(live: &Path, manifest: &Path, child: &mut Child) -> usize {
    let mut seen: Vec<String> = Vec::new();
    loop {
        let over = child.try_wait().unwrap().is_some();
        for file in std::fs::read_dir(live).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.ends_with(".json") && !seen.contains(&name) {
                let bytes = std::fs::read(file.path()).unwrap();
                let Ok(part) = serde_json::from_slice::<Value>(&bytes) else {
                    panic!("{name} was there half written");
                };
                assert!(part.get("last") != Some(&json!(true)) || manifest.exists());
                assert!(live.join("header.json").exists(), "{name} came first");
                seen.push(name);
            }
        }
        if over {
            return seen.len();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// HDR10 with light levels in the source: through a slow server with `auto`, and from the file
/// with a look file.
#[test]
fn the_parts_of_an_hdr10_film_are_its_manifest_also_through_a_slow_server() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let bytes = std::fs::read(film(dir, &format!("{PQ_TAGS}:{MASTERING}"))).unwrap();
    let plain = run_manifest(dir, "plain", &[]);
    assert!(plain.output.status.success(), "{}", plain.text());

    let pace = Some((bytes.len() / 40, Duration::from_millis(5)));
    let server = FilmServer::start(
        bytes.clone(),
        Behaviour {
            pace,
            ..Behaviour::default()
        },
    );
    let mut child = start_live(dir, "slow", &server);
    let manifest = dir.join("slow").join(MANIFEST);
    let seen = watch_parts(&dir.join("slow-live"), &manifest, &mut child);
    let slow = finished(dir, "slow", child.wait_with_output().unwrap());
    let (header, covered) = slow.assert_live();
    assert_eq!(covered, BORDERS);
    assert_eq!(seen, 1 + BORDERS.len());
    assert!(slow.manifest() == plain.manifest(), "the manifests differ");
    assert_eq!(header["look"], json!({"name": "auto"}));
    assert_eq!(header["provisional"], json!([]));
    assert_eq!(header["class"], "full");
    slow.assert_no_token();

    // A pair that is there is not reused: its shots are final already, but a log has to be written.
    let look_file = dir.join("dark.look.json");
    let look = r#"{"version": 1, "dark_weight": {"full_at_nits": 4, "none_at_nits": 40},
        "target_100": {"gamma": {"bright": 0.2, "dark": 0.3}, "saturation": {"bright": 0.1, "dark": 0.02}},
        "target_600": {"gamma": {"bright": 0.05, "dark": 0.15}, "saturation": {"bright": 0, "dark": 0.08}}}"#;
    std::fs::write(&look_file, look).unwrap();
    let flags = ["--look", look_file.to_str().unwrap()];
    std::fs::rename(dir.join("plain"), dir.join("file")).unwrap();
    let file = run_live(dir, "file", &flags);
    assert!(!file.text().contains("Reusing"), "{}", file.text());
    let (header, covered) = file.assert_live();
    assert_eq!(covered, BORDERS);
    let name = format!("file:{}", &sha256(look.as_bytes())[..12]);
    assert_eq!(header["look"]["name"], name);
    // The same chunks but for the look, whatever the timing.
    let without_look = |run: &Run| -> Vec<Value> {
        let mut parts: Vec<Value> = run.parts().into_values().collect();
        for part in &mut parts {
            part.as_object_mut().unwrap().remove("look");
        }
        parts
    };
    assert!(without_look(&file) == without_look(&slow));
}

/// A run with `--live-dir` and `--read-url`. Its manifest must have the bytes of a run with neither.
fn run_through_the_address(dir: &Path, film: &Path, name: &str, flags: &[&str]) -> Run {
    let plain = run_manifest(dir, &format!("{name}-plain"), flags);
    let server = FilmServer::start(std::fs::read(film).unwrap(), Behaviour::default());
    let url = server.url();
    let run = run_live(dir, name, &[flags, &["--read-url", &url]].concat());
    assert!(
        run.manifest() == plain.manifest(),
        "{name}: the manifests differ"
    );
    run.assert_no_token();
    run
}

/// HDR10 without light levels in the source: the header has the defaults, the manifest what was
/// measured. With both looks and without one.
#[test]
fn unstated_light_levels_are_provisional_until_the_manifest_has_them() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let film = film(dir, &format!("{PQ_TAGS}:{MASTERING_ONLY}"));
    for look in ["auto", "l3", "off"] {
        let run = run_through_the_address(dir, &film, look, &["--look", look]);
        let (header, covered) = run.assert_live();
        assert_eq!(covered, BORDERS);
        let expected = ["max_content_light_level", "max_frame_average_light_level"];
        assert_eq!(header["provisional"], json!(expected));
        let level6 = &header["rpu"]["level6"];
        assert_eq!(
            (&level6[expected[0]], &level6[expected[1]]),
            (&json!(1000), &json!(400))
        );
        let finished: Value = serde_json::from_slice(&run.manifest()).unwrap();
        assert_ne!(finished["rpu"]["level6"][expected[0]], 1000);
        assert_eq!(header.get("look").is_some(), look != "off");
    }
}

#[test]
fn the_parts_of_an_hlg_film_are_its_manifest_without_a_look() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let film = film(dir.path(), HLG_TAGS);
    let run = run_through_the_address(dir.path(), &film, "hlg", &[]);
    let (header, covered) = run.assert_live();
    assert_eq!(covered, BORDERS);
    assert_eq!(header["rpu"]["profile"], "8.4");
    assert_eq!(header["rpu"]["composer"], "bt2100");
    assert!(header.get("look").is_none());
    assert_eq!(header["provisional"].as_array().unwrap().len(), 2);
}

/// The leading pictures of an open-GOP start belong to shot 0, and a film of one shot has only the
/// last chunk, however long the shot is.
#[test]
fn an_open_gop_start_and_a_film_of_one_shot() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let step = "nullsrc=s=128x72:r=24,format=yuv420p10le,\
                geq=lum='if(lt(N\\,268)\\,200\\,700)+mod(X+N\\,32)':cb='512':cr='512'";
    let gop = format!("keyint=24:min-keyint=24:open-gop=1:bframes=3:b-adapt=0:{PQ_TAGS}");
    let raw = encode(dir, "open", step, 330, &gop);
    let full = mux(dir, "full.mkv", &raw, &[]);
    run(Command::new("mkvmerge")
        .arg("-q")
        .arg("-o")
        .arg(dir.join(SOURCE))
        .args(["--split", "parts:00:00:01-00:00:20"])
        .arg(&full));
    let open = run_live(dir, "open", &[]);
    let (header, covered) = open.assert_live();
    // The cut starts at the CRA picture of frame 24, with three pictures before it on screen.
    assert_eq!(header["leading_skipped"], 3);
    assert_eq!(covered, [268 - 24 + 3, 330 - 24 + 3]);

    let raw = encode(dir, "one", &step.replace("268", "0"), 300, &gop);
    mux(dir, SOURCE, &raw, &[]);
    let one = run_live(dir, "one", &[]);
    assert_eq!(one.assert_live().1, [300]);
}

/// The parts are an extra: a directory that cannot be made does not cost the finished manifest.
#[cfg(unix)]
#[test]
fn a_live_directory_that_cannot_be_made_costs_only_the_parts() {
    use std::os::unix::fs::PermissionsExt;
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    short_film(dir);
    let locked = dir.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(locked.join("probe"), "").is_ok() {
        eprintln!("Skipping: this user writes to a read-only directory (root)");
        return;
    }
    let plain = run_manifest(dir, "plain", &[]);
    let run = run_manifest(dir, "run", &["--live-dir", "locked/live"]);
    assert!(run.output.status.success(), "{}", run.text());
    assert!(run.manifest() == plain.manifest());
    let line = "Live manifest: 0 chunks written to locked/live, without the last one.";
    assert_eq!(run.last_line(), line, "{}", run.text());
}

/// The purpose of both flags: the first parts are there while the rest of the film is not.
#[test]
fn parts_are_written_while_the_film_is_still_arriving_and_a_killed_analyzer_ends_the_run() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let bytes = std::fs::read(noisy_film(dir)).unwrap();
    // The crop probes lie between 15 and 85 % of the film, so only the main pass gets this far.
    let held = || {
        FilmServer::start(
            bytes.clone(),
            Behaviour {
                hold_at: Some(bytes.len() * 19 / 20),
                analyzer_only: true,
                ..Behaviour::default()
            },
        )
    };
    let server = held();
    let mut child = start_live(dir, "held", &server);
    let live = dir.join("held-live");
    wait_until("no chunk while the film arrives", || {
        assert!(child.try_wait().unwrap().is_none(), "the run ended early");
        live.join("chunk-000000.json").exists()
    });
    assert!(!dir.join("held").join(MANIFEST).exists());
    server.release();
    let held_run = finished(dir, "held", child.wait_with_output().unwrap());
    assert_eq!(held_run.assert_live().1, BORDERS);

    #[cfg(target_os = "linux")]
    {
        let server = held();
        let child = start_live(dir, "killed", &server);
        let live = dir.join("killed-live");
        wait_until("no chunk while the film arrives", || {
            live.join("chunk-000000.json").exists()
        });
        let analyzer = child_of(child.id());
        run(Command::new("kill").args(["-KILL", &analyzer.to_string()]));
        // The film never arrives, so only the analyzer's death can end this run.
        let killed = finished(dir, "killed", child.wait_with_output().unwrap());
        killed.assert_no_manifest(1);
        let written = killed.parts().len() - 1;
        let line = format!(
            "Live manifest: {written} chunks written to killed-live, without the last one."
        );
        assert_eq!(killed.last_line(), line);
        killed.assert_no_last_chunk();
    }
}

/// The only child process of `parent`.
#[cfg(target_os = "linux")]
fn child_of(parent: u32) -> u32 {
    let mut found = Vec::new();
    for thread in std::fs::read_dir(format!("/proc/{parent}/task")).unwrap() {
        let children = std::fs::read_to_string(thread.unwrap().path().join("children")).unwrap();
        found.extend(
            children
                .split_whitespace()
                .map(|pid| pid.parse::<u32>().unwrap()),
        );
    }
    assert_eq!(found.len(), 1, "{found:?}");
    found[0]
}
