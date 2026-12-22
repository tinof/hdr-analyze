use clap::Parser;
use ffmpeg_next::util::{chroma, color};
use serde_json::{json, Value};

use super::super::live_order::tests::{feed, recorder};
use super::super::scenes::detect_scene_cuts;
use super::*;
use crate::analysis::scene::convert_scene_cuts_to_scenes;
use crate::cli::PeakDomain;
use crate::ffmpeg_io::{TransferFunction, VideoInfo};
use crate::l1_sidecar::build_l1_sidecar;

const CRA: u8 = 21;
const TRAIL_R: u8 = 1;

fn cli(flags: &[&str]) -> Cli {
    let base = ["hdr_analyzer_mvp", "film.mkv", "--au-table"];
    Cli::try_parse_from(base.iter().chain(flags)).unwrap()
}

fn video_info(transfer_function: TransferFunction) -> VideoInfo {
    VideoInfo {
        width: 640,
        height: 360,
        total_frames: None,
        transfer_function,
        color_range: color::Range::MPEG,
        color_space: color::Space::BT2020NCL,
        chroma_location: chroma::Location::Left,
    }
}

/// The options of a run whose shots change after the frame loop, and their neighbours that do not.
#[test]
fn only_options_that_change_a_shot_later_are_refused() {
    let check = |flags: &[&str]| {
        let cli = cli(flags);
        let domain = cli.peak_domain.unwrap_or(PeakDomain::MaxRgb);
        check_live_options(&cli, domain).map_err(|error| error.to_string())
    };
    for accepted in [
        &[][..],
        &["--sample-rate", "1"],
        &["--peak-source", "max", "--peak-domain", "luma"],
        &[
            "--peak-domain",
            "luma",
            "--optimizer-profile",
            "conservative",
        ],
        // The histogram pass does not run, so its peak source is not applied.
        &["--peak-source", "histogram99", "--hist-bin-ema-beta", "0"],
        &["--hist-temporal-median", "5", "--hist-bin-ema-beta", "0.5"],
        &["--disable-optimizer", "--header-peak-source", "histogram99"],
        &["--downscale", "2", "--no-crop", "--pre-denoise", "median3"],
        &["--peak-estimator", "robust", "--min-scene-length", "24"],
    ] {
        assert_eq!(check(accepted), Ok(()), "{accepted:?}");
    }
    for (refused, reason) in [
        (&["--sample-rate", "2"][..], "--sample-rate 1"),
        (&["--peak-source", "histogram99"], "the histogram99 peak"),
        (&["--peak-source", "histogram999"], "the histogram999 peak"),
        (&["--peak-domain", "luma"], "the histogram99 peak"),
        (
            &[
                "--peak-source",
                "histogram99",
                "--hist-bin-ema-beta",
                "0",
                "--hist-temporal-median",
                "3",
            ],
            "the histogram99 peak",
        ),
    ] {
        let error = check(refused).unwrap_err();
        assert!(error.contains(reason), "{refused:?}: {error}");
    }
}

#[test]
fn the_live_log_needs_the_au_table() {
    let parse = |flags: &[&str]| {
        Cli::try_parse_from(
            ["hdr_analyzer_mvp", "film.mkv", "--live-log", "l"]
                .iter()
                .chain(flags),
        )
        .map(|_| ())
        .map_err(|error| error.kind())
    };
    assert_eq!(parse(&["--au-table"]), Ok(()));
    for flags in [&[][..], &["--au-table-only"]] {
        assert!(parse(flags).is_err(), "{flags:?}");
    }
}

const CROP: CropRect = CropRect {
    x: 0,
    y: 48,
    width: 640,
    height: 264,
};

/// Measured frames of a film whose shots start at `starts`.
fn film(starts: &[usize], count: usize, pq: bool) -> (Vec<MadVRFrame>, Vec<FrameL1Measurement>) {
    (0..count)
        .map(|index| {
            let shot = starts.partition_point(|&start| start <= index);
            let mut lum_histogram = vec![0.0; 256];
            lum_histogram[shot * 9 % 200] = 97.0;
            lum_histogram[shot * 9 % 200 + 1] = 3.0;
            let level = (shot * 37 % 11) as f64 / 20.0 + (index % 7) as f64 / 1000.0;
            let frame = MadVRFrame {
                lum_histogram,
                peak_pq_2020: level + 0.3,
                avg_pq: level,
                ..Default::default()
            };
            let measurement = FrameL1Measurement {
                min_pq: level / 50.0,
                avg_luma_pq: level,
                avg_max_rgb_pq: level + 0.01,
                max_rgb_pq: level + 0.3,
                fall_nits: level,
                luminance_nits: pq.then_some(level * 100.0 / 3.0),
            };
            (frame, measurement)
        })
        .unzip()
}

/// Runs a film through the log, one picture per packet, the decoder two packets behind. `frame_of`
/// gives what the loop says about each frame. Returns the log's records.
fn run(
    settings: RunSettings<'_>,
    frames: &[MadVRFrame],
    measurements: &[FrameL1Measurement],
    frame_of: impl Fn(usize) -> (bool, Option<CropRect>),
) -> Vec<Value> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.jsonl");
    let mut live = LiveShots::create(&path, settings).unwrap();
    let mut recorder = recorder();
    let mut output = |recorder: &AuRecorder, index: usize| {
        let (gpu, crop) = frame_of(index);
        let pts = Some(index as i64 * 40);
        let seen = index + 1;
        let frame = LiveFrame { pts, gpu, crop };
        live.observe_frame(recorder, &frames[..seen], &measurements[..seen], frame);
    };
    for index in 0..frames.len() {
        let kind = if index == 0 { CRA } else { TRAIL_R };
        feed(&mut recorder, index, kind, index as i64 * 40);
        if index >= 2 {
            output(&recorder, index - 2);
        }
    }
    for index in frames.len().saturating_sub(2)..frames.len() {
        output(&recorder, index);
    }
    live.finish_stream(&recorder, frames, measurements, CROP);
    drop(live);
    std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn kinds(records: &[Value]) -> Vec<&str> {
    records
        .iter()
        .map(|record| record["record"].as_str().unwrap())
        .collect()
}

/// The shots of the log against the sidecar that the offline path builds from the same frames.
#[test]
fn the_shots_are_the_sidecars_scenes() {
    for (transfer, pq, minimum) in [
        (TransferFunction::Pq, true, "12"),
        (TransferFunction::Hlg, false, "12"),
        (TransferFunction::Pq, true, "24"),
    ] {
        let cli = cli(&["--min-scene-length", minimum, "--min-percentile", "0.5"]);
        let info = video_info(transfer);
        let settings = RunSettings {
            cli: &cli,
            video_info: &info,
            input_path: Path::new("/nowhere/film.mkv"),
            downscale: 1,
            peak_domain: PeakDomain::MaxRgb,
        };
        // Close cuts in the middle and one in the last frames.
        let (frames, measurements) = film(&[40, 46, 80, 95, 110, 121, 170, 205, 228], 230, pq);
        let records = run(settings, &frames, &measurements, |_| (false, Some(CROP)));

        let (cuts, _, _) = detect_scene_cuts(&frames, 1, cli.scene_threshold, cli.min_scene_length);
        let scenes = convert_scene_cuts_to_scenes(cuts, frames.len() as u32);
        assert!(scenes.len() > 4, "{}", scenes.len());
        let stream_frames = StreamFrames {
            stream: 230,
            leading_skipped: 0,
        };
        let sidecar = serde_json::to_value(build_l1_sidecar(
            &scenes,
            &frames,
            &measurements,
            cli.min_percentile,
            &cli.pre_denoise,
            PeakDomain::MaxRgb,
            cli.peak_estimator,
            "max",
            cli.peak_percentile,
            CROP,
            &settings.provenance(stream_frames, false),
        ))
        .unwrap();

        let shots: Vec<&Value> = records
            .iter()
            .filter(|record| record["record"] == "shot")
            .collect();
        let scenes: Vec<Value> = shots.iter().map(|shot| shot["scene"].clone()).collect();
        assert_eq!(json!(scenes), sidecar["scenes"], "{transfer} {minimum}");
        let light: Vec<Value> = shots
            .iter()
            .filter_map(|shot| shot.get("luminance_nits"))
            .flat_map(|light| light.as_array().unwrap().clone())
            .collect();
        let expected = &sidecar["frames"]["luminance_nits"];
        assert_eq!(pq, expected.is_array());
        if pq {
            assert_eq!(json!(light), *expected);
        } else {
            assert!(light.is_empty());
        }
        for (index, shot) in shots.iter().enumerate() {
            assert_eq!(shot["index"], index);
        }

        // The start record is the sidecar without its measurements and totals.
        assert_eq!(kinds(&records)[..2], ["start", "aus"]);
        let mut head = sidecar.clone();
        for total in ["scenes", "frames", "light_level"] {
            head.as_object_mut().unwrap().remove(total);
        }
        head["source"]
            .as_object_mut()
            .unwrap()
            .remove("stream_frames");
        assert_eq!(records[0]["sidecar"], head);
        assert_eq!(records[0]["scene"]["min_length"].to_string(), minimum);
    }
}

/// Until the in-stream crop detection commits (a black opening), the log has no start record.
#[test]
fn shots_wait_for_the_crop() {
    let cli = cli(&["--crop-probes", "0"]);
    let info = video_info(TransferFunction::Pq);
    let settings = RunSettings {
        cli: &cli,
        video_info: &info,
        input_path: Path::new("film.mkv"),
        downscale: 1,
        peak_domain: PeakDomain::MaxRgb,
    };
    let (frames, measurements) = film(&[40, 80, 120], 200, true);
    let early = run(settings, &frames, &measurements, |_| (false, Some(CROP)));
    let shots_of = |records: &[Value]| -> Vec<Value> {
        let shots = records.iter().filter(|record| record["record"] == "shot");
        shots.cloned().collect()
    };
    assert_eq!(kinds(&early)[..3], ["start", "aus", "shot"]);
    // The first shot is final at frame 63, the second at 103; the crop comes at 110, or never.
    for committed in [110, usize::MAX] {
        let late = run(settings, &frames, &measurements, |index| {
            (false, (index >= committed).then_some(CROP))
        });
        assert_eq!(kinds(&late)[..4], ["start", "aus", "shot", "shot"]);
        assert_eq!(late[0], early[0]);
        assert_eq!(shots_of(&late), shots_of(&early));
        // The rows up to the frame that brought the crop, or all of them.
        let rows = committed.saturating_add(3).min(200);
        assert_eq!(late[1]["count"], rows);
    }
}

#[test]
fn a_cpu_fallback_in_a_gpu_run_stops_the_log() {
    let cli = cli(&[]);
    let info = video_info(TransferFunction::Pq);
    let settings = RunSettings {
        cli: &cli,
        video_info: &info,
        input_path: Path::new("film.mkv"),
        downscale: 1,
        peak_domain: PeakDomain::MaxRgb,
    };
    let (frames, measurements) = film(&[40, 80, 120], 200, true);
    let gpu = run(settings, &frames, &measurements, |_| (true, Some(CROP)));
    assert_eq!(gpu[0]["sidecar"]["analysis"]["gpu"], true);
    // The first shot is out at frame 63, the second would be at 103.
    let fallen = run(settings, &frames, &measurements, |index| {
        (index < 90, Some(CROP))
    });
    assert_eq!(kinds(&fallen), ["start", "aus", "shot", "stopped"]);
    assert_eq!(fallen[..3], gpu[..3]);
    let reason = fallen[3]["reason"].as_str().unwrap();
    assert!(reason.contains("the CPU measures the rest"), "{reason}");
}
