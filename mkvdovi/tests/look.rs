//! `mkvdovi --look` (ROADMAP WS4.3, docs/LOOK.md) on a real HDR10 clip: by default every frame
//! carries the look the formula gives for the run's own measurements and `--verify` passes;
//! `--look l3` writes the L3 alone; `--look off` writes neither; each conversion with a look
//! leaves a record without names or paths; measurements without light levels are reused only by
//! a look that needs none; a look file mkvdovi cannot use stops the run before any work (ROADMAP
//! WS4.10).
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool is
//! missing, or when no current `hdr_analyzer_mvp` is built next to mkvdovi.

#[macro_use]
#[path = "support/playback.rs"]
mod playback;

use std::path::{Path, PathBuf};
use std::process::Command;

use dolby_vision::rpu::dovi_rpu::DoviRpu;
use dolby_vision::rpu::extension_metadata::blocks::ExtMetadataBlock;
use dolby_vision::rpu::utils::parse_rpu_file;
use serde_json::Value;

use self::playback::*;

const SIDECAR: &str = "clip_measurements.bin.l1.json";
const RECORD: &str = "clip.DV.look.json";

/// Dark (about 1.6 nits) before frame 20 and brighter (about 200 nits) from it: the two shots
/// share the geometric mean of their light levels, about 18 nits, so their dark weight lies
/// between 0 and 1 and the trims are interpolated.
const DIM_STEP: &str = "nullsrc=s=256x144:r=24,format=yuv420p10le,\
                        geq=lum='if(lt(N\\,20)\\,200\\,560)+mod(X+N\\,32)':cb='512':cr='512'";

/// A clip of 24 frames of [`DIM_STEP`], muxed as `<dir>/clip.mkv`.
fn clip(dir: &Path) {
    let raw = encode(dir, "clip", DIM_STEP, 24, &format!("{PQ_TAGS}:{MASTERING}"));
    mux(dir, SOURCE, &raw, &[]);
}

/// mkvdovi on `clip.mkv` in `dir` with these flags and environment; the log, after asserting
/// success. The output is removed first, so each call converts.
fn convert_in(dir: &Path, flags: &[&str], env: &[(&str, &Path)]) -> String {
    let _ = std::fs::remove_file(dir.join(OUTPUT));
    let mut command = mkvdovi_cmd();
    command
        .current_dir(dir)
        .arg(SOURCE)
        .args(["--keep-source", "--hwaccel", "none"])
        .args(flags);
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().unwrap();
    let log = log_of(&output);
    assert!(output.status.success(), "mkvdovi failed:\n{log}");
    log
}

/// The RPUs of the converted `clip.DV.mkv`, as `dovi_tool` extracts them.
fn output_rpus(dir: &Path) -> Vec<DoviRpu> {
    let rpu = dir.join("output_RPU.bin");
    let _ = std::fs::remove_file(&rpu);
    run(Command::new("dovi_tool")
        .arg("extract-rpu")
        .arg("-i")
        .arg(dir.join(OUTPUT))
        .arg("-o")
        .arg(&rpu));
    parse_rpu_file(&rpu).unwrap()
}

/// The look blocks of one frame: L1 (min, avg, max), L3 offsets as signed values, L8 (index,
/// slope, offset, power, chroma weight, saturation, ms weight) and L2 (target, the same six).
#[derive(Debug, PartialEq)]
struct Blocks {
    l1: [u16; 3],
    l3: Option<[i32; 3]>,
    l8: Vec<[i64; 7]>,
    l2: Vec<[i64; 7]>,
}

fn blocks(rpu: &DoviRpu) -> Blocks {
    let dm = rpu.vdr_dm_data.as_ref().expect("display management data");
    let mut found = Blocks {
        l1: [0; 3],
        l3: None,
        l8: Vec::new(),
        l2: Vec::new(),
    };
    for level in [1, 2, 3, 8] {
        for block in dm.level_blocks_iter(level) {
            match block {
                ExtMetadataBlock::Level1(b) => found.l1 = [b.min_pq, b.avg_pq, b.max_pq],
                ExtMetadataBlock::Level3(b) => {
                    let signed = |code: u16| i32::from(code) - 2048;
                    found.l3 = Some([
                        signed(b.min_pq_offset),
                        signed(b.avg_pq_offset),
                        signed(b.max_pq_offset),
                    ]);
                }
                ExtMetadataBlock::Level8(b) => {
                    assert_eq!(b.length, 10, "no mid contrast or clip trim");
                    found.l8.push([
                        i64::from(b.target_display_index),
                        i64::from(b.trim_slope),
                        i64::from(b.trim_offset),
                        i64::from(b.trim_power),
                        i64::from(b.trim_chroma_weight),
                        i64::from(b.trim_saturation_gain),
                        i64::from(b.ms_weight),
                    ]);
                }
                ExtMetadataBlock::Level2(b) => found.l2.push([
                    i64::from(b.target_max_pq),
                    i64::from(b.trim_slope),
                    i64::from(b.trim_offset),
                    i64::from(b.trim_power),
                    i64::from(b.trim_chroma_weight),
                    i64::from(b.trim_saturation_gain),
                    i64::from(b.ms_weight),
                ]),
                _ => {}
            }
        }
    }
    found.l8.sort();
    found.l2.sort();
    found
}

/// The default L2 targets of mkvdovi (100, 600 and 1000 nits) with neutral trims.
fn neutral_l2() -> Vec<[i64; 7]> {
    [2081, 2851, 3079]
        .map(|target| [target, 2048, 2048, 2048, 2048, 2048, 2048])
        .to_vec()
}

/// docs/LOOK.md, written out: per scene of the sidecar, the dark weight from the median of the
/// log light levels of the middle frames of the scene and its three neighbours on each side
/// (each at least 0.01 nits; an even count takes the mean of the two middle values), then
/// `w = clamp((30 - APL) / 24, 0, 1)`.
fn dark_weights(sidecar: &Value) -> Vec<f64> {
    let light = sidecar["frames"]["luminance_nits"].as_array().unwrap();
    let logs: Vec<f64> = sidecar["scenes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scene| {
            let middle = (scene["start"].as_u64().unwrap() + scene["end"].as_u64().unwrap()) / 2;
            light[middle as usize].as_f64().unwrap().max(0.01).ln()
        })
        .collect();
    (0..logs.len())
        .map(|i| {
            let mut window = logs[i.saturating_sub(3)..(i + 4).min(logs.len())].to_vec();
            window.sort_by(f64::total_cmp);
            let n = window.len();
            let median = if n % 2 == 1 {
                window[n / 2]
            } else {
                (window[n / 2 - 1] + window[n / 2]) / 2.0
            };
            ((30.0 - median.exp()) / 24.0).clamp(0.0, 1.0)
        })
        .collect()
}

/// Dolby's metadata XML mapping: power `2048 + 2048 × (2 / (1 + gamma / 2) - 2)`, saturation
/// `2048 + 2048 × value`, rounded half to even.
fn power(gamma: f64) -> i64 {
    ((2.0 / (1.0 + gamma / 2.0) - 2.0) * 2048.0 + 2048.0).round_ties_even() as i64
}

fn saturation(value: f64) -> i64 {
    (value * 2048.0 + 2048.0).round_ties_even() as i64
}

/// The L3 offsets that turn the written L1 into the measured one, with the average at
/// `max(avg, 595 + 0.51 × avg)`, each within -2048..2047.
fn l3(measured: [u16; 3], written: [u16; 3]) -> [i32; 3] {
    let avg = f64::from(measured[1]);
    let want = [
        f64::from(measured[0]),
        avg.max((595.0 + 0.51 * avg).round_ties_even()),
        f64::from(measured[2]),
    ];
    std::array::from_fn(|k| ((want[k] as i32) - i32::from(written[k])).clamp(-2048, 2047))
}

/// For each RPU frame: the scene's measured L1 and dark weight, from the sidecar.
fn per_frame(sidecar: &Value) -> Vec<([u16; 3], f64)> {
    assert_eq!(sidecar["source"]["leading_skipped_frames"], 0);
    let weights = dark_weights(sidecar);
    let mut frames = Vec::new();
    for (scene, weight) in sidecar["scenes"].as_array().unwrap().iter().zip(weights) {
        let code = |key: &str| scene[key].as_u64().unwrap() as u16;
        let measured = [
            code("min_pq_12bit"),
            code("avg_max_rgb_pq_12bit"),
            code("max_pq_12bit"),
        ];
        for _ in scene["start"].as_u64().unwrap()..=scene["end"].as_u64().unwrap() {
            frames.push((measured, weight));
        }
    }
    frames
}

#[test]
fn the_default_look_writes_the_formula_on_every_frame_and_verifies() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    clip(dir.path());
    let log = convert_in(dir.path(), &["--verify"], &[]);
    assert!(log.contains("Look auto:"), "{log}");
    assert!(
        log.contains("Look: the planned L3, L8 and L2 on all 24 frames"),
        "{log}"
    );
    let sidecar = read_json(&dir.path().join(SIDECAR));
    assert_eq!(sidecar["version"], 9, "the look needs sidecar v9");
    let expected = per_frame(&sidecar);
    assert!(
        expected.iter().all(|&(_, w)| w > 0.0 && w < 1.0),
        "the clip no longer gives a dark weight between 0 and 1: {expected:?}"
    );
    let rpus = output_rpus(dir.path());
    assert_eq!(rpus.len(), expected.len());
    for (frame, (rpu, &(measured, w))) in rpus.iter().zip(&expected).enumerate() {
        let found = blocks(rpu);
        assert_eq!(found.l3, Some(l3(measured, found.l1)), "frame {frame}");
        let (sat_100, sat_600) = (saturation(0.06), saturation(0.04 * w + 0.06 * (1.0 - w)));
        assert_eq!(
            found.l8,
            [
                [1, 2048, 2048, power(0.10 + 0.08 * w), 2048, sat_100, 2048],
                [27, 2048, 2048, power(0.10 * w), 2048, sat_600, 2048],
            ],
            "frame {frame} (w {w})"
        );
        let mut l2 = neutral_l2();
        l2[0][5] = sat_100;
        l2[1][5] = sat_600;
        assert_eq!(found.l2, l2, "frame {frame}");
    }
    // The record: the look, and per shot what was measured and written; no name or path.
    let record_text = std::fs::read_to_string(dir.path().join(RECORD)).unwrap();
    assert!(!record_text.contains("clip"), "{record_text}");
    assert!(!record_text.contains(dir.path().to_str().unwrap()));
    let record: Value = serde_json::from_str(&record_text).unwrap();
    assert_eq!(record["look"], "auto");
    let shots = record["shots"].as_array().unwrap();
    assert_eq!(shots.len(), sidecar["scenes"].as_array().unwrap().len());
    assert_eq!(
        shots
            .iter()
            .map(|s| s["frames"].as_u64().unwrap())
            .sum::<u64>(),
        24
    );
}

#[test]
fn look_l3_writes_the_l3_alone_and_look_off_writes_nothing() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    clip(dir.path());

    let log = convert_in(dir.path(), &["--look", "l3", "--verify"], &[]);
    assert!(log.contains("Look l3:"), "{log}");
    let sidecar = read_json(&dir.path().join(SIDECAR));
    let expected = per_frame(&sidecar);
    for (frame, (rpu, &(measured, _))) in output_rpus(dir.path()).iter().zip(&expected).enumerate()
    {
        let found = blocks(rpu);
        assert_eq!(found.l3, Some(l3(measured, found.l1)), "frame {frame}");
        assert!(found.l8.is_empty(), "frame {frame}");
        assert_eq!(found.l2, neutral_l2(), "frame {frame}");
    }
    let record = read_json(&dir.path().join(RECORD));
    assert_eq!(record["look"], "l3");
    std::fs::remove_file(dir.path().join(RECORD)).unwrap();

    let log = convert_in(dir.path(), &["--look", "off", "--verify"], &[]);
    assert!(!log.contains("Look "), "{log}");
    assert!(
        log.contains("No look: no L8, a neutral L3 and neutral L2"),
        "{log}"
    );
    for (frame, rpu) in output_rpus(dir.path()).iter().enumerate() {
        let found = blocks(rpu);
        assert!(
            found.l3.is_none() || found.l3 == Some([0, 0, 0]),
            "frame {frame}: {found:?}"
        );
        assert!(found.l8.is_empty(), "frame {frame}");
        assert_eq!(found.l2, neutral_l2(), "frame {frame}");
    }
    assert!(!dir.path().join(RECORD).exists(), "no look, no record");
}

#[test]
fn the_look_record_goes_to_mkvdovi_record_dir_when_set() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    clip(dir.path());
    let records = dir.path().join("records");
    convert_in(
        dir.path(),
        &["--look", "l3"],
        &[("MKVDOVI_RECORD_DIR", &records)],
    );
    assert!(!dir.path().join(RECORD).exists());
    let collected: Vec<PathBuf> = std::fs::read_dir(&records)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(collected.len(), 1, "{collected:?}");
    let name = collected[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        name.starts_with("clip.DV.")
            && name.ends_with(".look.json")
            && name.len() == "clip.DV.".len() + 8 + ".look.json".len(),
        "{name}"
    );
    // A second conversion of the same output replaces its record.
    convert_in(
        dir.path(),
        &["--look", "l3"],
        &[("MKVDOVI_RECORD_DIR", &records)],
    );
    assert_eq!(std::fs::read_dir(&records).unwrap().count(), 1);
}

#[test]
fn measurements_without_light_levels_are_reused_by_look_l3_and_re_analyzed_by_the_default_look() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    clip(dir.path());
    convert_in(dir.path(), &["--look", "off"], &[]);
    // The same measurements as an analyzer before sidecar v9 wrote them.
    let path = dir.path().join(SIDECAR);
    let mut sidecar = read_json(&path);
    sidecar["version"] = 8.into();
    sidecar["frames"]
        .as_object_mut()
        .unwrap()
        .remove("luminance_nits");
    for scene in sidecar["scenes"].as_array_mut().unwrap() {
        scene.as_object_mut().unwrap().remove("mean_luminance_nits");
    }
    std::fs::write(&path, sidecar.to_string()).unwrap();

    let log = convert_in(dir.path(), &["--look", "l3"], &[]);
    assert!(log.contains("Using existing measurements file"), "{log}");
    assert_eq!(read_json(&path)["version"], 8);

    let log = convert_in(dir.path(), &[], &[]);
    assert!(log.contains("records no mean light level"), "{log}");
    assert!(log.contains("Look auto:"), "{log}");
    assert_eq!(read_json(&path)["version"], 9);
}

/// A version 1 look file whose controls differ from `auto`'s at both ends of the dark weight.
const OTHER_LOOK: &str = r#"{"version": 1,
 "dark_weight": {"full_at_nits": 4, "none_at_nits": 40},
 "target_100": {"gamma": {"bright": 0.20, "dark": 0.30}, "saturation": {"bright": 0.10, "dark": 0.02}},
 "target_600": {"gamma": {"bright": 0.05, "dark": 0.15}, "saturation": {"bright": 0.00, "dark": 0.08}}}"#;

/// ROADMAP WS4.10 gate: a look file mkvdovi cannot use stops the conversion before any work, and
/// the message names the file, the reason and the ways on. No output, record, measurement or temp
/// directory appears, and the source stays although `--keep-source` is not given. A usable file
/// (the other side) is taken and its trims differ from `auto`'s.
#[test]
fn a_missing_or_invalid_look_file_stops_the_conversion_before_any_work() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    clip(dir.path());
    let half = &OTHER_LOOK[..OTHER_LOOK.len() / 2];
    let version_2 = OTHER_LOOK.replacen("\"version\": 1", "\"version\": 2", 1);
    let no_code = OTHER_LOOK.replacen("\"dark\": 0.15", "\"dark\": -2", 1);
    let unknown = OTHER_LOOK.replacen("\"version\": 1,", "\"version\": 1, \"contrast\": 0.1,", 1);
    let cases: [(&str, Option<&str>, &str); 6] = [
        ("missing.look.json", None, "cannot be read ("),
        ("empty.look.json", Some(""), "is not a look file ("),
        ("cut.look.json", Some(half), "is not a look file ("),
        (
            "v2.look.json",
            Some(&version_2),
            "has version 2, and this mkvdovi reads version 1",
        ),
        (
            "no-code.look.json",
            Some(&no_code),
            "target_600.gamma.dark = -2 gives no code in 0..4095",
        ),
        (
            "unknown.look.json",
            Some(&unknown),
            "is not a look file (unknown field `contrast`",
        ),
    ];
    let listing = || {
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let source = std::fs::read(dir.path().join(SOURCE)).unwrap();
    for (name, text, reason) in cases {
        let path = dir.path().join(name);
        if let Some(text) = text {
            std::fs::write(&path, text).unwrap();
        }
        let before = listing();
        let output = mkvdovi_cmd()
            .current_dir(dir.path())
            .arg(SOURCE)
            .args(["--hwaccel", "none", "--look"])
            .arg(&path)
            .output()
            .unwrap();
        let log = log_of(&output);
        assert_eq!(output.status.code(), Some(1), "{name}: {log}");
        let refusal = format!("The look file '{}' {reason}", path.display());
        assert!(log.contains(&refusal), "{name}: no '{refusal}' in\n{log}");
        assert!(log.contains("or pass --look auto."), "{name}: {log}");
        assert_eq!(listing(), before, "{name}: the run left files behind");
        assert_eq!(std::fs::read(dir.path().join(SOURCE)).unwrap(), source);
    }

    let record = dir.path().join(RECORD);
    convert_in(dir.path(), &["--look", "auto"], &[]);
    assert_eq!(read_json(&record)["look"], "auto");
    let auto: Vec<Blocks> = output_rpus(dir.path()).iter().map(blocks).collect();
    let usable = dir.path().join("other.look.json");
    std::fs::write(&usable, OTHER_LOOK).unwrap();
    std::fs::remove_file(&record).unwrap();
    convert_in(dir.path(), &["--look", usable.to_str().unwrap()], &[]);
    let hash = &sha256(OTHER_LOOK.as_bytes())[..12];
    assert_eq!(read_json(&record)["look"], format!("file:{hash}"));
    let other: Vec<Blocks> = output_rpus(dir.path()).iter().map(blocks).collect();
    assert_ne!(other, auto, "the usable file wrote auto's trims");
}
