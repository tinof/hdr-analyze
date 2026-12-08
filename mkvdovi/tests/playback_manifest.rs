//! `mkvdovi manifest` (ROADMAP P15.3, docs/PLAYBACK_MANIFEST.md) end to end. For each source the
//! manifest is written into a separate work directory, the same source is then converted with
//! `--keep-source` and the same flags, and the player's path is replayed: the source's packets go
//! through `AuMatcher` in decode order, and the RPU the builder writes for each AU, from the
//! shot's L1 and the look's trims, must equal, byte for byte, the RPU NAL that AU carries in the
//! converted file. The two runs analyze independently.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no `hdr_analyzer_mvp` that writes the AU table (`au-table-v1`) is built
//! next to the test's mkvdovi binary (`cargo build -p hdr_analyzer_mvp`). The HDR10+ refusal also
//! needs hdr10plus_tool.

#[macro_use]
#[path = "support/playback.rs"]
mod playback;

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use dovi_rpu_builder::manifest::{AuMatcher, AuVerdict, QualityClass};
use dovi_rpu_builder::{HlgComposer, Profile};
use serde_json::Value;

use self::playback::*;

#[test]
fn pq_with_b_frames_matches_the_conversion_and_rejects_another_encode() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "pq",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=3:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let source = mux(dir.path(), SOURCE, &raw, &[]);
    let outcome = check_parity(dir.path(), &source, LOOK_OFF);
    let manifest = &outcome.manifest;
    assert!(matches!(manifest.rpu.profile, Profile::P81 { .. }));
    assert_no_look(dir.path(), &outcome);
    assert_eq!(manifest.luminance_mapping().unwrap(), "pq");
    assert!(distinct_l1(manifest) >= 2, "{:?}", manifest.shots);
    assert_eq!(manifest.coverage[0].class, QualityClass::Full);
    assert_eq!(outcome.json["l1_policy"], "measured");
    // Decode order differs from presentation order.
    assert!(manifest.aus.pts.windows(2).any(|pair| pair[1] < pair[0]));

    // The candidate step accepts the file the manifest was made for, and nothing else.
    let bytes = std::fs::read(&source).unwrap();
    let chunk = |range: std::ops::Range<usize>| sha256(&bytes[range]);
    let size = bytes.len();
    let head = chunk(0..size.min(1 << 20));
    let tail = chunk(size.saturating_sub(1 << 20)..size);
    manifest.check_source(size as u64, &head, &tail).unwrap();

    // Another encode of the same picture and timing: the candidate step refuses it, and a player
    // that reads it anyway is rejected at the first IRAP.
    let other_raw = encode(
        dir.path(),
        "other",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=3:b-adapt=0:crf=12:{PQ_TAGS}:{MASTERING}"),
    );
    let other = mux(dir.path(), "other.mkv", &other_raw, &[]);
    let other_bytes = std::fs::read(&other).unwrap();
    assert!(manifest
        .check_source(
            other_bytes.len() as u64,
            &sha256(&other_bytes),
            &sha256(&other_bytes)
        )
        .is_err());
    let mut matcher = AuMatcher::new(manifest).unwrap();
    let verdicts: Vec<AuVerdict> = packets(&other)
        .iter()
        .map(|(pts, data)| matcher.next(*pts, data, false))
        .collect();
    assert!(
        matches!(verdicts[0], AuVerdict::Rejected(_)),
        "{:?}",
        verdicts[0]
    );
    assert!(!verdicts
        .iter()
        .any(|verdict| matches!(verdict, AuVerdict::Inject { .. })));
}

/// A manifest without a look: no `look` key, no trims and no record beside it.
fn assert_no_look(dir: &Path, outcome: &Outcome) {
    assert_eq!(outcome.manifest.look, None);
    assert!(
        outcome.json.get("look").is_none(),
        "{}",
        outcome.json["look"]
    );
    assert!(
        !dir.join("work").join(RECORD).exists(),
        "a record was written"
    );
}

/// A look file (docs/LOOK.md) whose controls differ from auto's at both ends of the dark weight.
const LOOK_FILE: &str = r#"{"version": 1,
 "dark_weight": {"full_at_nits": 4, "none_at_nits": 40},
 "target_100": {"gamma": {"bright": 0.20, "dark": 0.30}, "saturation": {"bright": 0.10, "dark": 0.02}},
 "target_600": {"gamma": {"bright": 0.05, "dark": 0.15}, "saturation": {"bright": 0.00, "dark": 0.08}}}"#;

/// ROADMAP WS4.8: a manifest carries the look of the conversion with the same `--look`, through
/// the conversion's own look phase. For `auto`, `l3` and a look file every AU's RPU equals the
/// conversion's byte for byte, the record lies beside the manifest, and the `look` key is the only
/// difference from the manifest without a look, so a reader that predates the key (the fork's pin
/// of `dovi_rpu_builder`) reads the same manifest and writes the same L1-only RPUs.
#[test]
fn the_look_matches_the_conversion_for_auto_l3_and_a_look_file() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    // Dark before frame 20 and bright after: the shots take the two ends of the dark weight.
    let raw = encode(
        dir.path(),
        "pq",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=3:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let source = mux(dir.path(), SOURCE, &raw, &[]);
    let work = dir.path().join("work");
    // First without a look: its pair (sidecar v9) is reused by every look below.
    let off = write_manifest(dir.path(), LOOK_OFF);
    assert_no_look(dir.path(), &off);
    assert!(distinct_l1(&off.manifest) >= 2, "{:?}", off.manifest.shots);

    let look_file = dir.path().join("dark.look.json");
    std::fs::write(&look_file, LOOK_FILE).unwrap();
    let file_name = format!("file:{}", &sha256(LOOK_FILE.as_bytes())[..12]);
    let mut graded = Vec::new();
    for (look, name) in [
        ("auto", "auto"),
        ("l3", "l3"),
        (look_file.to_str().unwrap(), file_name.as_str()),
    ] {
        let outcome = check_parity(dir.path(), &source, &["--look", look]);
        assert!(
            outcome.log.contains("Reusing the measurements"),
            "{}",
            outcome.log
        );
        let manifest_look = outcome
            .manifest
            .look
            .as_ref()
            .expect("a manifest with a look");
        assert_eq!(manifest_look.name, name);
        assert_eq!(outcome.json["look"]["name"], name);
        let trims = &manifest_look.shots;
        assert_eq!(trims.len(), outcome.manifest.shots.len());
        assert!(trims.iter().all(|shot| shot.l3.is_some()), "{trims:?}");
        assert!(trims.windows(2).any(|pair| pair[0] != pair[1]), "{trims:?}");
        if name == "l3" {
            assert!(trims
                .iter()
                .all(|shot| shot.l8.is_empty() && shot.l2.is_empty()));
        } else {
            // L8 at 100 and 600 nits with L2 at their peaks; the 100-nit gamma lift lowers the
            // power code below neutral. (Two shots share one dark weight: it is the median over
            // a shot and three neighbours on each side.)
            let targets: Vec<u8> = trims[0]
                .l8
                .iter()
                .map(|trim| trim.target_display_index)
                .collect();
            assert_eq!(targets, [1, 27]);
            assert_eq!(trims[0].l2.len(), 2);
            assert!(trims[0].l8[0].trim_power < 2048, "{trims:?}");
            graded.push(trims.clone());
        }
        let record = read_json(&work.join(RECORD));
        assert_eq!(record["look"], name);
        assert_eq!(record["origin"], "manifest");

        let mut without_look = outcome.json.clone();
        without_look.as_object_mut().unwrap().remove("look");
        assert_eq!(without_look, off.json);

        std::fs::remove_file(work.join(RECORD)).unwrap();
        std::fs::remove_dir_all(dir.path().join("conversion")).unwrap();
    }
    assert_ne!(graded[0], graded[1], "the look file gave auto's trims");

    // An explicit look under CM v2.9 is refused before any analysis, as for a conversion.
    let refused = mkvdovi_cmd()
        .current_dir(dir.path())
        .args([
            "manifest",
            SOURCE,
            "--work-dir",
            "refused",
            "--hwaccel",
            "none",
        ])
        .args(["--look", "auto", "--cm-version", "v29"])
        .output()
        .unwrap();
    let log = log_of(&refused);
    assert!(!refused.status.success(), "{log}");
    assert!(
        log.contains("--cm-version v29") && log.contains("--look off"),
        "{log}"
    );
    assert!(!dir.path().join("refused").exists());
}

/// A pair measured before the light levels (sidecar v8) is reused by a look that does not read
/// them (`l3`) and measured again for one that does (the default `auto`).
#[test]
fn a_pair_without_light_levels_is_measured_again_for_a_look_that_reads_them() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "pq",
        STEP,
        24,
        &format!("keyint=12:min-keyint=12:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    mux(dir.path(), SOURCE, &raw, &[]);
    let off = write_manifest(dir.path(), LOOK_OFF);
    let work = dir.path().join("work");
    let sidecar_path = work.join("clip_measurements.bin.l1.json");
    let table_path = work.join("clip_measurements.bin.au.json");

    // The same measurements as an analyzer before version 9 writes them, with the table bound
    // to the new sidecar bytes so that only the light levels are missing.
    let mut sidecar = read_json(&sidecar_path);
    assert_eq!(sidecar["version"], 9);
    sidecar["version"] = serde_json::json!(8);
    sidecar["frames"]
        .as_object_mut()
        .unwrap()
        .remove("luminance_nits");
    for scene in sidecar["scenes"].as_array_mut().unwrap() {
        scene.as_object_mut().unwrap().remove("mean_luminance_nits");
    }
    let bytes = serde_json::to_vec(&sidecar).unwrap();
    std::fs::write(&sidecar_path, &bytes).unwrap();
    let mut table = read_json(&table_path);
    table["sidecar_sha256"] = serde_json::json!(sha256(&bytes));
    std::fs::write(&table_path, serde_json::to_vec(&table).unwrap()).unwrap();

    let l3 = write_manifest(dir.path(), &["--look", "l3"]);
    assert!(l3.log.contains("Reusing the measurements"), "{}", l3.log);
    assert_eq!(l3.json["look"]["name"], "l3");
    assert_eq!(read_json(&sidecar_path)["version"], 8);

    let auto = write_manifest(dir.path(), &[]);
    assert!(
        auto.log.contains("records no mean light level") && auto.log.contains("re-analyzing"),
        "{}",
        auto.log
    );
    assert_eq!(auto.json["look"]["name"], "auto");
    assert_eq!(read_json(&sidecar_path)["version"], 9);
    // The new measurement gives the same shots.
    assert_eq!(auto.json["shots"], off.json["shots"]);
}

/// ROADMAP WS4.4: a manifest takes a look file mkvdovi cannot use (missing, or another version)
/// as a conversion does: a warning that names the file and the reason, then `auto`. The manifest
/// equals the one `--look auto` writes, and its record says `auto`.
#[test]
fn a_missing_or_invalid_look_file_gives_the_manifest_auto() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "pq",
        STEP,
        24,
        &format!("keyint=12:min-keyint=12:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    mux(dir.path(), SOURCE, &raw, &[]);
    let work = dir.path().join("work");
    let auto = write_manifest(dir.path(), &["--look", "auto"]);
    assert_eq!(auto.json["look"]["name"], "auto");
    std::fs::remove_file(work.join(RECORD)).unwrap();

    let missing = dir.path().join("missing.look.json");
    let version_2 = dir.path().join("v2.look.json");
    std::fs::write(
        &version_2,
        LOOK_FILE.replacen("\"version\": 1", "\"version\": 2", 1),
    )
    .unwrap();
    for (path, reason) in [
        (&missing, "cannot be read ("),
        (
            &version_2,
            "has version 2, and this mkvdovi reads version 1",
        ),
    ] {
        let outcome = write_manifest(dir.path(), &["--look", path.to_str().unwrap()]);
        let warning = format!("The look file '{}' {reason}", path.display());
        assert!(outcome.log.contains(&warning), "{}", outcome.log);
        assert!(
            outcome.log.contains("; using --look auto."),
            "{}",
            outcome.log
        );
        assert_eq!(outcome.json, auto.json);
        let record = read_json(&work.join(RECORD));
        assert_eq!(record["look"], "auto");
        assert_eq!(record["origin"], "manifest");
        std::fs::remove_file(work.join(RECORD)).unwrap();
    }
}

#[test]
fn hlg_bt2100_matches_the_conversion_and_a_preset_pair_is_not_reused() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "hlg",
        HLG,
        48,
        &format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{HLG_TAGS}"),
    );
    let source = mux(dir.path(), SOURCE, &raw, &[]);

    // A pair measured through the preset first: the bt2100 run must not reuse it.
    let preset = write_manifest(dir.path(), &["--hlg-composer", "preset"]);
    assert_eq!(
        preset.manifest.rpu.profile,
        Profile::P84 {
            composer: HlgComposer::Preset
        }
    );

    // At the default look, which HLG does not take.
    let outcome = check_parity(dir.path(), &source, &[]);
    let manifest = &outcome.manifest;
    assert_no_look(dir.path(), &outcome);
    assert!(
        outcome.log.contains("cannot be reused") && outcome.log.contains("re-analyzing"),
        "{}",
        outcome.log
    );
    assert_eq!(
        manifest.rpu.profile,
        Profile::P84 {
            composer: HlgComposer::Bt2100
        }
    );
    assert_eq!(outcome.json["rpu"]["composer"], "bt2100");
    assert_eq!(
        manifest.luminance_mapping().unwrap(),
        dovi84_composer::Composer::Bt2100V1.luminance_mapping()
    );
    assert!(distinct_l1(manifest) >= 2, "{:?}", manifest.shots);
    // A player that writes another composer refuses the manifest.
    manifest.check_composer(HlgComposer::Bt2100).unwrap();
    assert!(manifest.check_composer(HlgComposer::Preset).is_err());
}

#[test]
fn variable_frame_rate_matches_the_conversion() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "vfr",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    // 24 frames at 24 fps, a 500 ms gap, then 24 frames at 30 fps (timestamps v2).
    let mut stamps = String::from("# timestamp format v2\n");
    for frame in 0..48u32 {
        let ms = if frame < 24 {
            f64::from(frame) * 1000.0 / 24.0
        } else {
            1500.0 + f64::from(frame - 24) * 1000.0 / 30.0
        };
        stamps.push_str(&format!("{ms:.3}\n"));
    }
    let stamps_path = dir.path().join("v2.txt");
    std::fs::write(&stamps_path, stamps).unwrap();
    let timestamps = format!("0:{}", stamps_path.display());
    let source = mux(dir.path(), SOURCE, &raw, &["--timestamps", &timestamps]);
    let outcome = check_parity(dir.path(), &source, LOOK_OFF);
    let mut pts = outcome.manifest.aus.pts.clone();
    pts.sort_unstable();
    let steps: BTreeSet<i64> = pts.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(steps.contains(&42) && steps.contains(&33), "{steps:?}");
}

#[test]
fn non_zero_start_matches_the_conversion() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "late",
        STEP,
        48,
        &format!("keyint=12:min-keyint=12:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let source = mux(dir.path(), SOURCE, &raw, &["--sync", "0:2000"]);
    let outcome = check_parity(dir.path(), &source, LOOK_OFF);
    assert_eq!(outcome.manifest.aus.pts.iter().min(), Some(&2000));
}

#[test]
fn open_gop_cut_matches_the_conversion() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "open",
        STEP_40,
        96,
        &format!("keyint=24:min-keyint=24:open-gop=1:bframes=3:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let full = mux(dir.path(), "full.mkv", &raw, &[]);
    let source = dir.path().join(SOURCE);
    run(Command::new("mkvmerge")
        .arg("-q")
        .arg("-o")
        .arg(&source)
        .args(["--split", "parts:00:00:01-00:00:10"])
        .arg(&full));
    std::fs::remove_file(&full).unwrap();
    let outcome = check_parity(dir.path(), &source, LOOK_OFF);
    let manifest = &outcome.manifest;
    assert_eq!(manifest.leading_skipped, 3);
    // Shot 0 absorbs the leading pictures, so the step is 3 pictures later than measured.
    assert_eq!(manifest.shots.len(), 2, "{:?}", manifest.shots);
    assert_eq!(manifest.shots[1].start, 40 - 24 + 3);
}

/// ROADMAP P15.5, as decided in docs/PLAYBACK_MANIFEST.md: an FFmpeg-cut open-GOP file is
/// refused with the mkvmerge remux as the remedy, its conversion works, and the remux gets a
/// manifest whose RPUs equal that conversion's, AU for AU.
#[test]
fn ffmpeg_open_gop_cut_is_refused_and_its_mkvmerge_remux_matches_the_conversion() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let cut = ffmpeg_open_gop_cut(dir.path());
    let cut_packets = packets_with_optional_pts(&cut);
    let without_pts = cut_packets.iter().filter(|(pts, _)| pts.is_none()).count();
    assert_eq!(
        without_pts, 1,
        "the fixture no longer gives its RASL picture a negative timestamp"
    );

    // Refused after the measurement: the .bin and the sidecar stay, no AU table, no manifest.
    let work = dir.path().join("work");
    let output = mkvdovi_cmd()
        .current_dir(dir.path())
        .args(["manifest", SOURCE, "--work-dir"])
        .arg(&work)
        .args(["--hwaccel", "none"])
        .output()
        .unwrap();
    let log = log_of(&output);
    assert!(!output.status.success(), "the cut must be refused:\n{log}");
    assert!(log.contains("video packet 1 has no pts"), "{log}");
    assert!(
        log.contains("Remux the file with `mkvmerge -o <new>.mkv <input>`"),
        "{log}"
    );
    assert!(!work.join(MANIFEST).exists(), "a refusal wrote a manifest");
    assert!(!work.join("clip_measurements.bin.au.json").exists());
    let measurements = std::fs::metadata(work.join("clip_measurements.bin")).unwrap();
    assert!(measurements.len() > 0);
    let sidecar = read_json(&work.join("clip_measurements.bin.l1.json"));
    assert_eq!(sidecar["source"]["leading_skipped_frames"], 1);
    assert_eq!(sidecar["source"]["stream_frames"], cut_packets.len());

    let converted = convert(dir.path(), LOOK_OFF);

    let remux = mkvmerge_remux(&cut, &dir.path().join("remux"));
    // `packets` also asserts that every packet of the remux has a pts.
    let remux_payloads: Vec<Vec<u8>> = packets(&remux).into_iter().map(|(_, d)| d).collect();
    let cut_payloads: Vec<Vec<u8>> = cut_packets.into_iter().map(|(_, d)| d).collect();
    assert!(
        remux_payloads == cut_payloads,
        "the remux must keep every packet, in decode order"
    );
    let outcome = write_manifest(&dir.path().join("remux"), LOOK_OFF);
    assert_eq!(outcome.manifest.leading_skipped, 1);
    assert_rpus_equal_the_conversion(&outcome.manifest, &remux, &converted);
}

#[test]
fn cm_v29_trims_l5_and_measured_light_levels_match_the_conversion() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    // No MaxCLL / MaxFALL in the stream: the configuration fills them from the measurements.
    let raw = encode(
        dir.path(),
        "box",
        LETTERBOX,
        48,
        &format!(
            "keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:\
             master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1)"
        ),
    );
    let source = mux(dir.path(), SOURCE, &raw, &[]);
    for flags in [
        // At the default look, which CM v2.9 does not take.
        &["--cm-version", "v29"][..],
        &[
            "--trim-targets",
            "100,1000",
            "--content-type",
            "game",
            "--source-primaries",
            "1",
            "--reference-mode",
            "true",
            "--look",
            "off",
        ],
    ] {
        let outcome = check_parity(dir.path(), &source, flags);
        let manifest = &outcome.manifest;
        assert_no_look(dir.path(), &outcome);
        let level5 = manifest.rpu.level5.expect("the letterbox gives L5");
        assert!(level5.top > 0 && level5.top != level5.bottom, "{level5:?}");
        assert_ne!(manifest.rpu.level6.max_content_light_level, 1000);
        let cm = &outcome.json["rpu"]["cm"];
        if flags[0] == "--cm-version" {
            assert_eq!(cm["version"], "V29");
        } else {
            assert_eq!(cm["trim_targets_nits"], serde_json::json!([100, 1000]));
            assert_eq!(cm["content_type"], 2);
            assert_eq!(cm["source_primary_index"], 1);
            assert_eq!(cm["reference_mode"], true);
        }
        std::fs::remove_dir_all(dir.path().join("conversion")).unwrap();
    }
}

#[test]
fn a_tampered_pair_is_analyzed_again() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "pq",
        STEP,
        24,
        &format!("keyint=12:min-keyint=12:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    mux(dir.path(), SOURCE, &raw, &[]);
    let first = write_manifest(dir.path(), &[]);
    // The default look of an HDR10 manifest is the conversion's, auto.
    assert_eq!(first.json["look"]["name"], "auto");
    let work = dir.path().join("work");
    let sidecar = work.join("clip_measurements.bin.l1.json");
    let table = work.join("clip_measurements.bin.au.json");

    let again = write_manifest(dir.path(), &[]);
    assert!(
        again.log.contains("Reusing the measurements"),
        "{}",
        again.log
    );
    assert_eq!(again.json, first.json);

    // Valid JSON, other bytes: the table's digest no longer names it.
    let mut bytes = std::fs::read(&sidecar).unwrap();
    bytes.push(b'\n');
    std::fs::write(&sidecar, bytes).unwrap();
    let after_sidecar = write_manifest(dir.path(), &[]);
    assert!(
        after_sidecar.log.contains("is bound to sidecar")
            && after_sidecar.log.contains("re-analyzing"),
        "{}",
        after_sidecar.log
    );
    assert_eq!(after_sidecar.json["shots"], first.json["shots"]);

    // A table whose arrays do not fit its count, with the digest still right.
    let mut value = read_json(&table);
    value["aus"]["size"].as_array_mut().unwrap().pop();
    std::fs::write(&table, serde_json::to_vec(&value).unwrap()).unwrap();
    let after_table = write_manifest(dir.path(), &[]);
    assert!(
        after_table.log.contains("do not fit") && after_table.log.contains("re-analyzing"),
        "{}",
        after_table.log
    );
    assert_eq!(after_table.json, first.json);
}

/// Runs `mkvdovi manifest` and expects a refusal that names `expected` and leaves no work dir.
fn assert_refused(dir: &Path, input: &str, path_env: Option<&Path>, expected: &str) {
    let work = dir.join("work");
    let mut command = mkvdovi_cmd();
    command
        .current_dir(dir)
        .args(["manifest", input, "--work-dir"])
        .arg(&work)
        .args(["--hwaccel", "none"]);
    if let Some(path) = path_env {
        command.env("PATH", path);
    }
    let output = command.output().unwrap();
    let log = log_of(&output);
    assert!(!output.status.success(), "{input} must be refused:\n{log}");
    assert!(log.contains(expected), "{log}");
    assert!(
        !work.exists(),
        "a refused input must not reach the analysis"
    );
}

#[test]
fn inputs_outside_version_1_are_refused_before_analysis() {
    require_tools!(("hdr10plus_tool", "--version"));
    let dir = tempfile::tempdir().unwrap();
    let raw = encode(
        dir.path(),
        "pq",
        STEP,
        24,
        &format!("keyint=12:min-keyint=12:bframes=0:{PQ_TAGS}:{MASTERING}"),
    );

    // Not Matroska: the elementary stream and an MP4.
    assert_refused(dir.path(), "pq.hevc", None, "Matroska input only");
    let mp4 = dir.path().join("pq.mp4");
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&raw)
        .args(["-c", "copy", "-y"])
        .arg(&mp4));
    assert_refused(dir.path(), "pq.mp4", None, "Matroska input only");

    // HDR10+: one frame of dynamic metadata is enough for the detection.
    let metadata = dir.path().join("hdr10plus.json");
    let frames: Vec<Value> = (0..24)
        .map(|frame| {
            serde_json::json!({
                "BezierCurveData": {"Anchors": [102, 205, 307, 410, 512, 614, 717, 819, 922],
                                    "KneePointX": 0, "KneePointY": 0},
                "LuminanceParameters": {
                    "AverageRGB": 300,
                    "LuminanceDistributions": {
                        "DistributionIndex": [1, 5, 10, 25, 50, 75, 90, 95, 99],
                        "DistributionValues": [0, 10, 100, 200, 300, 400, 500, 600, 7000],
                    },
                    "MaxScl": [0, 0, 0],
                },
                "NumberOfWindows": 1,
                "TargetedSystemDisplayMaximumLuminance": 400,
                "SceneFrameIndex": frame,
                "SceneId": 0,
                "SequenceFrameIndex": frame,
            })
        })
        .collect();
    std::fs::write(
        &metadata,
        serde_json::to_vec(&serde_json::json!({
            "JSONInfo": {"HDR10plusProfile": "B", "Version": "1.0"},
            "SceneInfo": frames,
            "SceneInfoSummary": {"SceneFirstFrameIndex": [0], "SceneFrameNumbers": [24]},
            "ToolInfo": {"Tool": "hdr10plus_tool", "Version": "1.7.2"},
        }))
        .unwrap(),
    )
    .unwrap();
    let with_sei = dir.path().join("hdr10plus.hevc");
    run(Command::new("hdr10plus_tool")
        .arg("inject")
        .arg("-i")
        .arg(&raw)
        .arg("-j")
        .arg(&metadata)
        .arg("-o")
        .arg(&with_sei));
    mux(dir.path(), "hdr10plus.mkv", &with_sei, &[]);
    assert_refused(dir.path(), "hdr10plus.mkv", None, "this file is HDR10+");

    // Without dovi_tool the Dolby Vision detection cannot run, so nothing is admitted.
    #[cfg(unix)]
    refused_without_dovi_tool(dir.path(), &raw);
}

#[cfg(unix)]
fn refused_without_dovi_tool(dir: &Path, raw: &Path) {
    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    // `which` too: mkvdovi looks tools up with it.
    for tool in ["ffmpeg", "ffprobe", "mkvmerge", "mediainfo", "which"] {
        let found = Command::new("sh")
            .args(["-c", &format!("command -v {tool}")])
            .output()
            .unwrap();
        let target = String::from_utf8_lossy(&found.stdout).trim().to_owned();
        std::os::unix::fs::symlink(target, bin.join(tool)).unwrap();
    }
    mux(dir, SOURCE, raw, &[]);
    assert_refused(dir, SOURCE, Some(&bin), "needs 'dovi_tool'");
}
