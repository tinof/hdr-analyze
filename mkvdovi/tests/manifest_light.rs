//! `mkvdovi manifest --light` (ROADMAP WS4.27, docs/PLAYBACK_MANIFEST.md): a Dolby Vision film with
//! CM v2.9 RPUs is measured on its studio's shot list from the keyframes. Its measurements never
//! stand for a full measurement of the same film, nor the reverse, in one work directory.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no `hdr_analyzer_mvp` that writes the AU table is built next to the test's
//! mkvdovi binary (`cargo build -p hdr_analyzer_mvp`).

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/conversion.rs"]
mod conversion;

use std::path::{Path, PathBuf};
use std::process::Command;

use dovi_rpu_builder::manifest::{AuMatcher, AuVerdict};
use serde_json::{json, Value};

use self::conversion::*;
use self::playback::*;

const LIGHT: [&str; 2] = ["clip_light.bin.l1.json", "clip_light.bin.au.json"];
const FULL: [&str; 3] = [
    "clip_measurements.bin",
    "clip_measurements.bin.l1.json",
    "clip_measurements.bin.au.json",
];
const REUSED: &str = "Reusing the measurements and AU table";
const LOOK_FILE: &str = r#"{"version": 1,
 "dark_weight": {"full_at_nits": 4, "none_at_nits": 40},
 "target_100": {"gamma": {"bright": 0.20, "dark": 0.30}, "saturation": {"bright": 0.10, "dark": 0.02}},
 "target_600": {"gamma": {"bright": 0.05, "dark": 0.15}, "saturation": {"bright": 0.00, "dark": 0.08}}}"#;

/// `<dir>/clip.mkv`: 48 frames in Profile 8.1 with CM v2.9 RPUs that carry L1 and L4. The studio's
/// second shot starts at frame 30; the picture itself, which the analyzer's own detector follows,
/// changes at frame 20.
fn graded_source(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let raw = encode(
        dir,
        "graded",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let shot = |start: u32, duration: u32, avg: u16| {
        json!({
            "start": start,
            "duration": duration,
            "metadata_blocks": [
                {"Level1": {"min_pq": 0, "max_pq": 2800, "avg_pq": avg}},
                {"Level4": {"anchor_pq": avg, "anchor_power": 100}},
            ],
        })
    };
    let config = dir.join("generate.json");
    let settings = json!({
        "cm_version": "V29",
        "length": 48,
        "profile": "8.1",
        "shots": [shot(0, 30, 1300), shot(30, 18, 2400)],
    });
    std::fs::write(&config, settings.to_string()).unwrap();
    let (rpu, injected) = (dir.join("RPU.bin"), dir.join("injected.hevc"));
    run(Command::new("dovi_tool")
        .args(["generate", "-j"])
        .arg(&config)
        .arg("-o")
        .arg(&rpu));
    run(Command::new("dovi_tool")
        .args(["inject-rpu", "-i"])
        .arg(&raw)
        .arg("--rpu-in")
        .arg(&rpu)
        .arg("-o")
        .arg(&injected));
    mux(dir, SOURCE, &injected, &[])
}

/// The names in `<dir>/work`, sorted.
fn work_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("work"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn read_all<const N: usize>(dir: &Path, names: [&str; N]) -> [Vec<u8>; N] {
    names.map(|name| std::fs::read(dir.join("work").join(name)).unwrap())
}

#[test]
fn a_graded_film_gets_its_manifest_from_the_light_measurement() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let source = graded_source(dir);

    let light = write_manifest(dir, &["--light"]);
    assert_eq!(
        light.json["shots"]["start"],
        json!([0, 30]),
        "{}",
        light.log
    );
    assert_eq!(light.json["analysis"]["sampling"], "studio-keyframes-v1");
    assert_eq!(light.json["analysis"]["scene"]["detector"], "studio");
    assert_eq!(light.json["producer"]["sidecar_version"], 10);
    assert_eq!(light.json["coverage"][0]["class"], "approximate");
    assert_eq!(light.json["look"]["name"], "auto");
    let mut expected = vec![MANIFEST, RECORD, "clip.manifest-analyzer.log"];
    expected.extend(LIGHT);
    expected.sort_unstable();
    assert_eq!(work_files(dir), expected);
    let mut matcher = AuMatcher::new(&light.manifest).unwrap();
    for (index, (pts, data)) in packets(&source).iter().enumerate() {
        let verdict = matcher.next(*pts, data, false);
        assert!(
            matches!(verdict, AuVerdict::Inject { .. }),
            "AU {index} (pts {pts}): {verdict:?}"
        );
    }

    // The advised look comes later, for the same measurements.
    let before = read_all(dir, LIGHT);
    let look = dir.join("advised.look.json");
    std::fs::write(&look, LOOK_FILE).unwrap();
    let advised = write_manifest(dir, &["--light", "--look", look.to_str().unwrap()]);
    assert!(advised.log.contains(REUSED), "{}", advised.log);
    assert_eq!(read_all(dir, LIGHT), before);
    let name = advised.json["look"]["name"].as_str().unwrap();
    assert!(name.starts_with("file:"), "{name}");
    assert_eq!(advised.json["shots"], light.json["shots"]);

    // Those of another analyzer version are reused too, and the advice names a file that exists.
    let [sidecar, table] = LIGHT.map(|name| dir.join("work").join(name));
    let mut older = read_json(&sidecar);
    older["analyzer_version"] = json!("0.0.1");
    std::fs::write(&sidecar, older.to_string()).unwrap();
    let mut bound = read_json(&table);
    bound["sidecar_sha256"] = json!(sha256(older.to_string().as_bytes()));
    std::fs::write(&table, bound.to_string()).unwrap();
    let again = write_manifest(dir, &["--light"]);
    assert!(again.log.contains(REUSED), "{}", again.log);
    let advice = "clip_light.bin.l1.json' to measure again";
    assert!(again.log.contains(advice), "{}", again.log);
}

#[test]
fn a_light_and_a_full_measurement_never_stand_for_each_other() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    graded_source(dir);
    let starts = |json: &Value| json["shots"]["start"].clone();

    // Side by side: neither run takes or replaces the other's files.
    let full = write_manifest(dir, &[]);
    assert_eq!(starts(&full.json), json!([0, 20]));
    assert!(full.json["analysis"].get("sampling").is_none());
    let full_files = read_all(dir, FULL);
    let light = write_manifest(dir, &["--light"]);
    assert_eq!(starts(&light.json), json!([0, 30]), "{}", light.log);
    assert!(!light.log.contains(REUSED), "{}", light.log);
    assert_eq!(read_all(dir, FULL), full_files);
    let light_files = read_all(dir, LIGHT);
    let again = write_manifest(dir, &[]);
    assert!(again.log.contains(REUSED), "{}", again.log);
    assert_eq!(again.json, full.json);
    assert_eq!(read_all(dir, LIGHT), light_files);

    // Under the other's names they are measured again, with the reason.
    let work = dir.join("work");
    for (from, to) in LIGHT.iter().zip(&FULL[1..]) {
        std::fs::copy(work.join(from), work.join(to)).unwrap();
    }
    let renamed = write_manifest(dir, &[]);
    assert!(
        renamed.log.contains("is a light measurement"),
        "{}",
        renamed.log
    );
    assert_eq!(renamed.json, full.json);
    for (from, to) in FULL[1..].iter().zip(&LIGHT) {
        std::fs::copy(work.join(from), work.join(to)).unwrap();
    }
    let renamed = write_manifest(dir, &["--light"]);
    assert!(
        renamed.log.contains("measures every picture"),
        "{}",
        renamed.log
    );
    assert_eq!(renamed.json, light.json);
}

/// Exit status, log and whether the work directory holds a manifest.
fn light_run(mkvdovi: &mut Command, dir: &Path, flags: &[&str]) -> (Option<i32>, String, bool) {
    let output = mkvdovi
        .current_dir(dir)
        .args(["manifest", SOURCE, "--work-dir", "work", "--light"])
        .args(flags)
        .output()
        .unwrap();
    let written = dir.join("work").join(MANIFEST).exists();
    (output.status.code(), log_of(&output), written)
}

#[test]
fn what_the_light_measurement_does_not_cover_is_refused() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    for name in ["hdr10", "bare", "graded"] {
        std::fs::create_dir(dir.join(name)).unwrap();
    }
    pq_source(&dir.join("hdr10"), &[]);
    // CM v2.9 RPUs without L4.
    profile8_source(&dir.join("bare"), "V29");
    graded_source(&dir.join("graded"));

    for (name, flags, reason) in [
        ("hdr10", &[][..], "this file is HDR10; run without --light"),
        ("bare", &[], "L4"),
        (
            "graded",
            &["--hwaccel", "cuda"],
            "run it without --hwaccel cuda",
        ),
    ] {
        let (status, log, written) = light_run(&mut mkvdovi_cmd(), &dir.join(name), flags);
        assert_eq!(status, Some(1), "{name}: {log}");
        assert!(log.contains(reason), "{name}: {log}");
        assert!(!written, "{name}: {log}");
    }
    assert!(!dir.join("hdr10/work").exists());
    assert!(!dir.join("graded/work").exists());

    // Options that ask for another kind of measurement.
    for flags in [
        &["--analysis-quality", "accurate"][..],
        &["--require-gpu"],
        &["--live-dir", "live"],
        &["--read-url", "http://127.0.0.1:1/clip.mkv"],
        &["--rpu", "RPU.bin"],
    ] {
        let (status, log, _) = light_run(&mut mkvdovi_cmd(), &dir.join("graded"), flags);
        assert_eq!(status, Some(2), "{flags:?}: {log}");
    }
}

#[cfg(unix)]
#[test]
fn an_analyzer_without_the_light_measurement_is_named_before_any_analysis() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let help = "au-table-v1 l1-sidecar-luminance";
    let old = mkvdovi_with_stand_in_analyzer(&dir.join("old"), help);
    graded_source(&dir.join("graded"));
    let (status, log, _) = light_run(&mut Command::new(old), &dir.join("graded"), &[]);
    assert_eq!(status, Some(1), "{log}");
    assert!(log.contains("light-measurement-v1"), "{log}");
    assert!(!dir.join("old/calls").exists(), "{log}");
}
