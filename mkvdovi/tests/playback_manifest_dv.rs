//! `mkvdovi manifest` of a Dolby Vision MKV (ROADMAP WS4.9, docs/PLAYBACK_MANIFEST.md). A
//! labelled Profile 8.1 or Profile 7 MEL clip whose RPUs are CM v2.9 gets the manifest of its HDR10
//! base layer: its `shots`, `look` and `rpu` equal those of its RPU-stripped twin (the same base
//! layer without RPUs, `dovi_tool remove`, muxed the same way and measured in its own directory),
//! and its AU table is the Dolby Vision file's own, so every packet of the file passes `AuMatcher`.
//! CM v4.0 RPUs, Profile 5, RPUs without a configuration record and `--look off` are refused
//! before any analysis with exit status 65 and one reason line.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no `hdr_analyzer_mvp` that writes the AU table (`au-table-v1`) is built
//! next to the test's mkvdovi binary (`cargo build -p hdr_analyzer_mvp`).

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/conversion.rs"]
mod conversion;

use std::path::Path;
use std::process::{Command, Output};

use dolby_vision::rpu::rpu_data_nlq::DoviELType;
use dovi_rpu_builder::manifest::{AuMatcher, AuVerdict};
use dovi_rpu_builder::{CmVersion, L1};
use serde_json::{json, Value};

use self::conversion::*;
use self::playback::*;

/// The exit status of a final refusal (`pipeline::manifest::FINAL_REFUSAL_EXIT`).
const FINAL: i32 = 65;

/// The configuration record's profile and compatibility ID, read by ffprobe independently of
/// mkvdovi; `None` without a record.
fn record(mkv: &Path) -> Option<(u8, u8)> {
    let output = run(Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_streams"])
        .args(["-of", "default=nw=1"])
        .arg(mkv));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|value| value.trim().parse().ok())
    };
    Some((
        field("dv_profile=")?,
        field("dv_bl_signal_compatibility_id=")?,
    ))
}

/// For every shot, the generator's written L1 average plus the JSON L3 average offset, minus the
/// measured mean, is the look's mid-tone lift `max(m, round_ties_even(595 + 0.51 m)) - m`: the
/// identity the player derives the lift from (fork DV8.5).
fn assert_lift_identity(json: &Value) {
    assert_eq!(json["rpu"]["l1_avg_pq_cm_version"], "V29");
    let column = |value: &Value| -> Vec<u16> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|code| u16::try_from(code.as_u64().unwrap()).unwrap())
            .collect()
    };
    let shots = &json["shots"];
    let (min, avg, max) = (
        column(&shots["min"]),
        column(&shots["avg"]),
        column(&shots["max"]),
    );
    let l3_avg = json["look"]["shots"]["l3"]["avg"].as_array().unwrap();
    for shot in 0..avg.len() {
        let written = L1::new(min[shot], avg[shot], max[shot])
            .clamped(CmVersion::V29)
            .avg_pq;
        let m = f64::from(avg[shot]);
        let target = (595.0 + 0.51 * m).round_ties_even().max(m);
        assert_eq!(
            f64::from(written) + l3_avg[shot].as_f64().unwrap() - m,
            target - m,
            "shot {shot}: {json}"
        );
    }
}

/// Writes the manifests of `<dir>/dv/clip.mkv` and of its twin `<dir>/twin/clip.mkv` (default
/// look) and checks what the player relies on. Returns the Dolby Vision file's manifest JSON.
fn assert_base_layer_manifest(dir: &Path) -> Value {
    let (dv_dir, twin_dir) = (dir.join("dv"), dir.join("twin"));
    let dv = write_manifest(&dv_dir, &[]);
    let twin = write_manifest(&twin_dir, &[]);
    for key in ["shots", "look", "rpu", "analysis", "coverage"] {
        assert_eq!(
            dv.json[key], twin.json[key],
            "{key} differs from the twin's"
        );
    }
    assert_eq!(dv.json["look"]["name"], "auto", "{}", dv.log);
    assert!(distinct_l1(&dv.manifest) >= 2, "{:?}", dv.manifest.shots);
    assert_lift_identity(&dv.json);

    // The AU table is the Dolby Vision file's own: its packets carry the RPU NAL units, so every
    // one passes the matcher, and the twin's table describes other packets.
    let source = dv_dir.join(SOURCE);
    let packets = packets(&source);
    assert_eq!(packets.len(), dv.manifest.aus.pts.len());
    let mut matcher = AuMatcher::new(&dv.manifest).unwrap();
    for (index, (pts, data)) in packets.iter().enumerate() {
        let verdict = matcher.next(*pts, data, false);
        assert!(
            matches!(verdict, AuVerdict::Inject { .. }),
            "AU {index} (pts {pts}): {verdict:?}"
        );
    }
    let mut twin_matcher = AuMatcher::new(&twin.manifest).unwrap();
    assert!(
        packets.iter().any(|(pts, data)| matches!(
            twin_matcher.next(*pts, data, false),
            AuVerdict::Rejected(_)
        )),
        "the twin's AU table matched the Dolby Vision file's packets"
    );
    dv.json
}

#[test]
fn a_cm_v29_profile_8_1_file_gets_the_manifest_of_its_base_layer() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let (dv_dir, twin_dir) = (dir.path().join("dv"), dir.path().join("twin"));
    std::fs::create_dir_all(&dv_dir).unwrap();
    let source = profile8_source(&dv_dir, "V29");
    assert_eq!(record(&source), Some((8, 1)), "the fixture must be 8.1");
    let base_layer = rpu_stripped_base_layer(&dv_dir, &twin_dir);
    let twin = mux(&twin_dir, SOURCE, &base_layer, &[]);
    assert_eq!(record(&twin), None, "the twin must carry no record");

    assert_base_layer_manifest(dir.path());
}

#[test]
fn a_cm_v29_profile_7_mel_file_gets_the_manifest_of_its_base_layer() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let (dv_dir, twin_dir) = (dir.path().join("dv"), dir.path().join("twin"));
    std::fs::create_dir_all(&dv_dir).unwrap();
    let source = profile7_mel_source_cm(&dv_dir, "V29");
    assert_eq!(record(&source).map(|(profile, _)| profile), Some(7));
    let base_layer = rpu_stripped_base_layer(&dv_dir, &twin_dir);
    let twin = with_audio(&twin_dir, &base_layer, &["--sync", "0:2000"]);
    assert_eq!(record(&twin), None, "the twin must carry no record");

    let json = assert_base_layer_manifest(dir.path());
    // The non-zero start: the manifest's pts are the Dolby Vision file's, shifted by 2000 ms.
    assert!(json["aus"]["pts_first"].as_i64().unwrap() >= 2000, "{json}");
}

/// A FEL file's packets also carry the enhancement layer, which the decoder skips: the base layer
/// measures the same, and the AU table counts the enhancement layer's bytes.
#[test]
fn a_cm_v29_profile_7_fel_file_with_its_enhancement_layer_gets_the_manifest_of_its_base_layer() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let (dv_dir, twin_dir) = (dir.path().join("dv"), dir.path().join("twin"));
    std::fs::create_dir_all(&dv_dir).unwrap();
    let source = profile7_fel_source(&dv_dir, "V29");
    assert_eq!(record(&source).map(|(profile, _)| profile), Some(7));
    // The fixture is what it claims: the muxed file's RPUs are FEL, and every packet carries
    // enhancement-layer NAL units (UNSPEC63; Matroska stores 4-byte NAL lengths).
    let extracted = dir.path().join("extracted.RPU.bin");
    run(Command::new("dovi_tool")
        .arg("extract-rpu")
        .arg("-i")
        .arg(dv_dir.join("injected.hevc"))
        .arg("-o")
        .arg(&extracted));
    let rpus = dolby_vision::rpu::utils::parse_rpu_file(&extracted).unwrap();
    assert_eq!(rpus.len(), 48);
    assert!(rpus.iter().all(|rpu| rpu.el_type == Some(DoviELType::FEL)));
    for (pts, data) in packets(&source) {
        let mut types = Vec::new();
        let mut rest = data.as_slice();
        while let [a, b, c, d, tail @ ..] = rest {
            let length = u32::from_be_bytes([*a, *b, *c, *d]) as usize;
            types.push((tail[0] >> 1) & 0x3f);
            rest = &tail[length..];
        }
        assert!(types.contains(&63), "pts {pts}: NAL types {types:?}");
    }
    let base_layer = demuxed_base_layer(&dv_dir, &twin_dir);
    let twin = with_audio(&twin_dir, &base_layer, &["--sync", "0:2000"]);
    assert_eq!(record(&twin), None, "the twin must carry no record");

    let json = assert_base_layer_manifest(dir.path());
    assert!(json["aus"]["pts_first"].as_i64().unwrap() >= 2000, "{json}");
}

/// Runs `mkvdovi manifest <dir>/<input>` with `flags`; the output and the work directory.
fn manifest_run(dir: &Path, input: &str, flags: &[&str]) -> (Output, std::path::PathBuf) {
    let work = dir.join(format!("work-{}", input.replace(['.', '/'], "-")));
    let output = mkvdovi_cmd()
        .current_dir(dir)
        .args(["manifest", input, "--work-dir"])
        .arg(&work)
        .args(["--hwaccel", "none"])
        .args(flags)
        .output()
        .unwrap();
    (output, work)
}

/// A refusal with exit status `code`, whose last line is the one reason line (the only error
/// line, naming `expected`), before any analysis: no work directory.
fn assert_refused_with(dir: &Path, input: &str, flags: &[&str], code: i32, expected: &str) {
    let (output, work) = manifest_run(dir, input, flags);
    let log = log_of(&output);
    assert_eq!(
        output.status.code(),
        Some(code),
        "{input} {flags:?}:\n{log}"
    );
    let errors: Vec<&str> = log.lines().filter(|line| line.starts_with('✗')).collect();
    assert_eq!(
        errors.len(),
        1,
        "{input} {flags:?}: one reason line:\n{log}"
    );
    let last = String::from_utf8_lossy(&output.stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .to_owned();
    assert_eq!(
        last, errors[0],
        "{input} {flags:?}: the reason is the last line:\n{log}"
    );
    assert!(last.contains(expected), "{input} {flags:?}:\n{log}");
    assert!(
        !work.exists(),
        "{input} {flags:?}: refused after the analysis began"
    );
}

/// A 12-frame clip without B-frames whose RPUs are a generated `profile` RPU of `cm_version`,
/// injected; the Annex B stream's path.
fn injected_clip(dir: &Path, name: &str, profile: &str, cm_version: &str) -> std::path::PathBuf {
    let raw = encode(dir, name, STEP, 12, &format!("bframes=0:{PQ_TAGS}"));
    let config = dir.join(format!("{name}.json"));
    std::fs::write(
        &config,
        json!({"cm_version": cm_version, "length": 12, "profile": profile}).to_string(),
    )
    .unwrap();
    let rpu = dir.join(format!("{name}.RPU.bin"));
    run(Command::new("dovi_tool")
        .arg("generate")
        .arg("-j")
        .arg(&config)
        .arg("-o")
        .arg(&rpu));
    let injected = dir.join(format!("{name}.dv.hevc"));
    run(Command::new("dovi_tool")
        .arg("inject-rpu")
        .arg("-i")
        .arg(&raw)
        .arg("--rpu-in")
        .arg(&rpu)
        .arg("-o")
        .arg(&injected));
    injected
}

#[test]
fn final_refusals_exit_65_with_one_reason_line_before_any_analysis() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();

    // CM v4.0 RPUs: the player keeps them as they are.
    let v40_dir = path.join("v40");
    std::fs::create_dir_all(&v40_dir).unwrap();
    profile8_source(&v40_dir, "V40");
    assert_refused_with(
        path,
        "v40/clip.mkv",
        &[],
        FINAL,
        "This release already carries CM v4.0 metadata; the player keeps it.",
    );

    // Profile 5: mkvmerge writes a Profile 5 record.
    let p5 = mux(path, "p5.mkv", &injected_clip(path, "p5", "5", "V29"), &[]);
    assert_eq!(record(&p5).map(|(profile, _)| profile), Some(5));
    assert_refused_with(path, "p5.mkv", &[], FINAL, "Profile 5");

    // RPUs without a configuration record: FFmpeg's muxer writes none for a raw HEVC input, so a
    // player takes the file for HDR10.
    let unlabelled = path.join("unlabelled.mkv");
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-fflags", "+genpts"])
        .args(["-r", "24", "-f", "hevc", "-i"])
        .arg(injected_clip(path, "unlabelled", "8.1", "V29"))
        .args(["-c", "copy", "-y"])
        .arg(&unlabelled));
    assert_eq!(record(&unlabelled), None);
    assert_refused_with(
        path,
        "unlabelled.mkv",
        &[],
        FINAL,
        "no Dolby Vision configuration record",
    );

    // The same for Profile 5 RPUs, which format detection reads as an unsupported format.
    let p5_unlabelled = path.join("p5_unlabelled.mkv");
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-fflags", "+genpts"])
        .args(["-r", "24", "-f", "hevc", "-i"])
        .arg(injected_clip(path, "p5u", "5", "V29"))
        .args(["-c", "copy", "-y"])
        .arg(&p5_unlabelled));
    assert_eq!(record(&p5_unlabelled), None);
    assert_refused_with(
        path,
        "p5_unlabelled.mkv",
        &[],
        FINAL,
        "no Dolby Vision configuration record",
    );

    // A CM v2.9 Profile 8.1 file without the look: --look off, the --cm-version v29 default and
    // an --rpu import.
    let p81 = mux(
        path,
        "p81.mkv",
        &injected_clip(path, "p81", "8.1", "V29"),
        &[],
    );
    assert_eq!(record(&p81), Some((8, 1)));
    let rpu = path.join("p81.RPU.bin");
    for (flags, why) in [
        (&["--look", "off"][..], "--look off turns it off"),
        (&["--cm-version", "v29"][..], "--cm-version v29"),
        (&["--rpu", rpu.to_str().unwrap()][..], "--rpu import"),
    ] {
        assert_refused_with(path, "p81.mkv", flags, FINAL, why);
    }

    // A refusal that is not final keeps exit status 1: the elementary stream is not Matroska.
    assert_refused_with(path, "p81.dv.hevc", &[], 1, "Matroska input only");
}

/// A run without a look is a final refusal even next to an analyzer that does not write the AU
/// table: the answer does not depend on the analyzer, so the add-on's worker must not retry it.
#[cfg(unix)]
#[test]
fn a_run_without_a_look_is_final_before_the_analyzer_capability_check() {
    use std::os::unix::fs::PermissionsExt;

    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let p81 = mux(
        path,
        "p81.mkv",
        &injected_clip(path, "p81", "8.1", "V29"),
        &[],
    );
    assert_eq!(record(&p81), Some((8, 1)));

    // mkvdovi takes the analyzer beside its own executable: a copy next to a stub that names no
    // AU table capability.
    let bin = path.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mkvdovi = bin.join("mkvdovi");
    #[allow(deprecated)]
    std::fs::copy(assert_cmd::cargo::cargo_bin("mkvdovi"), &mkvdovi).unwrap();
    let analyzer = bin.join("hdr_analyzer_mvp");
    std::fs::write(
        &analyzer,
        "#!/bin/sh\necho 'Capabilities: l1-sidecar-frame-peak'\n",
    )
    .unwrap();
    std::fs::set_permissions(&analyzer, std::fs::Permissions::from_mode(0o755)).unwrap();

    let work = path.join("work");
    let output = Command::new(&mkvdovi)
        .current_dir(path)
        .env_remove("MKVDOVI_RECORD_DIR")
        .args(["manifest", "p81.mkv", "--work-dir"])
        .arg(&work)
        .args(["--hwaccel", "none", "--look", "off"])
        .output()
        .unwrap();
    let log = log_of(&output);
    assert_eq!(output.status.code(), Some(FINAL), "{log}");
    assert!(log.contains("--look off turns it off"), "{log}");
    assert!(!log.contains("AU table"), "{log}");
    assert!(!work.exists(), "refused after the analysis began");
}
