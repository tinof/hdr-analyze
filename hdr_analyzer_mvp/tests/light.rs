//! `--light` on real files (ROADMAP WS4.26): lossless x265 clips with open GOPs of four pictures,
//! B-frames and temporal layers, and CM v2.9 RPUs whose L4 follows the brightness.
//!
//! The expected values come from an ordinary run of the analyzer, which decodes every picture.
//! Skipped (with a message) without ffmpeg with libx265, mkvmerge or dovi_tool; CI installs them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use assert_cmd::prelude::*;
use dolby_vision::rpu::extension_metadata::blocks::{
    ExtMetadataBlock, ExtMetadataBlockLevel1, ExtMetadataBlockLevel4,
};
use dolby_vision::rpu::generate::{GenerateConfig, ShotFrameEdit, VideoShot};
use dolby_vision::rpu::vdr_dm_data::CmVersion;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[path = "support/live_log.rs"]
mod live_log;
#[allow(dead_code)]
#[path = "support/range_server.rs"]
mod range_server;

const WIDTH: usize = 192;
const HEIGHT: usize = 128;
/// Pictures per group; x265 makes all but the keyframe leading pictures of the next keyframe.
const GOP: usize = 4;

fn missing_prerequisite() -> Option<String> {
    for tool in ["ffmpeg", "mkvmerge", "dovi_tool"] {
        let started = Command::new(tool).arg("--version").output();
        if started.is_err() {
            return Some(format!("{tool} not found in PATH"));
        }
    }
    let encoders = Command::new("ffmpeg").arg("-encoders").output().ok()?;
    if !String::from_utf8_lossy(&encoders.stdout).contains("libx265") {
        return Some("ffmpeg has no libx265 encoder".into());
    }
    None
}

macro_rules! require_tools {
    () => {
        if let Some(reason) = missing_prerequisite() {
            eprintln!("Skipping light measurement test: {reason}");
            return;
        }
    };
}

fn run(command: &mut Command) -> Output {
    let output = command.output().expect("the tool starts");
    assert!(
        output.status.success(),
        "{command:?}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// 12-bit PQ of a 10-bit limited-range code.
fn code12(luma: u16) -> f64 {
    (f64::from(luma) - 64.0) / 876.0 * 4095.0
}

/// One shot of a clip: the luma level of each frame, and what the studio wrote about it.
#[derive(Clone)]
struct TestShot {
    levels: Vec<u16>,
    /// L4 anchor per frame.
    anchors: Vec<u16>,
    studio_avg: u16,
}

impl TestShot {
    /// The L4 of real grades follows the brightness at a slope other than 1.
    fn new(levels: Vec<u16>, studio_avg: u16) -> Self {
        let anchors = levels
            .iter()
            .map(|&level| (code12(level) / 1.25).round() as u16)
            .collect();
        Self {
            levels,
            anchors,
            studio_avg,
        }
    }
}

/// Grey frames at the given levels with a fine pattern, flat in 2x2 blocks so that every second
/// pixel stands for its neighbours.
fn frames(levels: impl Iterator<Item = u16>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for level in levels {
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let pattern = [0, 2, 0, -2][(x / 2 + y / 2) % 4];
                bytes.extend(level.saturating_add_signed(pattern).to_le_bytes());
            }
        }
        bytes.extend([0, 2].repeat(WIDTH * HEIGHT / 2));
    }
    bytes
}

/// A lossless Annex B stream of the frames.
fn encode(path: &Path, levels: &[u16], transfer: &str, layers: &str) {
    let mut child = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-r", "25"])
        .args(["-s", &format!("{WIDTH}x{HEIGHT}"), "-i", "-"])
        .args(["-c:v", "libx265", "-preset", "ultrafast", "-x265-params"])
        .arg(format!(
            "log-level=error:lossless=1:keyint={GOP}:min-keyint={GOP}:open-gop=1:bframes=3:\
             b-adapt=0:scenecut=0:temporal-layers={layers}:colorprim=bt2020:\
             transfer={transfer}:colormatrix=bt2020nc:range=limited"
        ))
        .args(["-f", "hevc"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(&frames(levels.iter().copied())).unwrap();
    drop(input);
    assert!(child.wait().unwrap().success());
}

/// The NAL units of an Annex B stream, each with its start code.
fn units(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut starts: Vec<usize> = (0..stream.len().saturating_sub(2))
        .filter(|&index| stream[index..index + 3] == [0, 0, 1])
        .collect();
    starts.push(stream.len());
    starts
        .windows(2)
        .map(|pair| stream[pair[0]..pair[1]].to_vec())
        .collect()
}

fn unit_type(unit: &[u8]) -> u8 {
    (unit[3] >> 1) & 0x3F
}

fn has_temporal_layers(stream: &[u8]) -> bool {
    units(stream).iter().any(|unit| unit[4] & 7 > 1)
}

/// The RPU file for the shots, changed by `edit` before it is written.
fn rpus(shots: &[TestShot], cm_version: CmVersion, edit: impl Fn(&mut GenerateConfig)) -> Vec<u8> {
    let mut start = 0;
    let shots: Vec<VideoShot> = shots
        .iter()
        .map(|shot| {
            let duration = shot.levels.len();
            let block = |level4| ExtMetadataBlock::Level4(level4);
            let video = VideoShot {
                start,
                duration,
                metadata_blocks: vec![ExtMetadataBlock::Level1(ExtMetadataBlockLevel1 {
                    min_pq: 0,
                    max_pq: 3000,
                    avg_pq: shot.studio_avg,
                })],
                frame_edits: (0..duration)
                    .map(|frame| ShotFrameEdit {
                        edit_offset: frame,
                        metadata_blocks: vec![block(ExtMetadataBlockLevel4 {
                            anchor_pq: shot.anchors[frame],
                            anchor_power: 0,
                        })],
                    })
                    .collect(),
                ..Default::default()
            };
            start += duration;
            video
        })
        .collect();
    let mut config = GenerateConfig {
        cm_version,
        length: start,
        shots,
        ..Default::default()
    };
    edit(&mut config);
    let list = config.generate_rpu_list().unwrap();
    GenerateConfig::encode_rpus(&list)
        .flat_map(|unit| [&[0, 0, 0, 1], &unit.unwrap()[2..]].concat())
        .collect()
}

/// A test clip on its way to a Matroska file.
struct Builder<'a> {
    directory: &'a Path,
    shots: Vec<TestShot>,
    transfer: &'static str,
}

impl<'a> Builder<'a> {
    fn new(directory: &'a Path, shots: Vec<TestShot>) -> Self {
        Self {
            directory,
            shots,
            transfer: "smpte2084",
        }
    }

    /// The video without RPUs.
    fn video(&self) -> PathBuf {
        let path = self.directory.join("video.hevc");
        let levels: Vec<u16> = self.shots.iter().flat_map(|s| s.levels.clone()).collect();
        // x265 3.x takes the option as a switch, x265 4 as the number of layers.
        for layers in ["3", "1"] {
            encode(&path, &levels, self.transfer, layers);
            if has_temporal_layers(&std::fs::read(&path).unwrap()) {
                return path;
            }
        }
        panic!("x265 wrote no temporal layers");
    }

    /// The video with an RPU in every access unit.
    fn dolby_vision(&self, rpus: &[u8]) -> PathBuf {
        let (video, file) = (self.video(), self.directory.join("rpu.bin"));
        std::fs::write(&file, rpus).unwrap();
        let output = self.directory.join("dovi.hevc");
        run(Command::new("dovi_tool")
            .arg("inject-rpu")
            .arg("-i")
            .arg(&video)
            .arg("--rpu-in")
            .arg(&file)
            .arg("-o")
            .arg(&output));
        output
    }

    fn mux(&self, stream: &Path) -> PathBuf {
        let output = self.directory.join("clip.mkv");
        run(Command::new("mkvmerge")
            .arg("-q")
            .arg("-o")
            .arg(&output)
            .arg(stream));
        output
    }

    /// The usual clip: CM v2.9 with L1 and L4.
    fn build(&self) -> PathBuf {
        self.mux(&self.dolby_vision(&rpus(&self.shots, CmVersion::V29, |_| {})))
    }
}

/// Runs the analyzer; the outputs are named `<name>.bin...` in a directory of their own.
fn analyze(directory: &Path, input: &Path, name: &str, options: &[&str]) -> (Output, PathBuf) {
    let outputs = directory.join("out");
    std::fs::create_dir_all(&outputs).unwrap();
    let bin = outputs.join(format!("{name}.bin"));
    #[allow(deprecated)]
    let output = Command::cargo_bin("hdr_analyzer_mvp")
        .unwrap()
        .arg(input)
        .arg("-o")
        .arg(&bin)
        .args(options)
        .output()
        .unwrap();
    (output, bin)
}

fn succeeded(run: (Output, PathBuf)) -> (String, PathBuf) {
    let (output, bin) = run;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    (String::from_utf8_lossy(&output.stdout).into_owned(), bin)
}

fn beside(bin: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", bin.display()))
}

fn json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn numbers(value: &Value) -> Vec<f64> {
    let values = value.as_array().unwrap();
    values.iter().map(|value| value.as_f64().unwrap()).collect()
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// The numbers in a line of the output, in order.
fn counts(stdout: &str, start: &str) -> Vec<u64> {
    let line = stdout.lines().find(|line| line.starts_with(start)).unwrap();
    line.split(|character: char| !character.is_ascii_digit())
        .filter_map(|number| number.parse().ok())
        .collect()
}

/// How the light measurement should treat a shot of [`film`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Expected {
    Full,
    Keyframes,
    KeyframesAndMiddle,
}

/// Seven shots, each for one way through the decision, on the studio's list and not on GOP
/// boundaries.
fn film() -> Vec<(TestShot, Expected)> {
    // The first 16 keyframes: too few to trust them.
    let warm_up = TestShot::new((0..62).map(|frame| 270 + frame % 7).collect(), 819);
    // The keyframes (62 + 2 = 64, 68, ...) are 40 codes darker than the frames between them.
    let between = TestShot::new(
        (0..41)
            .map(|frame| if frame % 4 == 2 { 280 } else { 289 })
            .collect(),
        819,
    );
    // Frames 103..116 brighten fast; the middle one, 109, is a frame away from keyframe 108.
    let ramp = TestShot::new((0..14).map(|frame| 262 + 18 * frame).collect(), 819);
    // Its brightness jumps from keyframe to keyframe and L4 does not say so.
    let mut restless = TestShot::new(
        (0..131)
            .map(|frame| 240 + 60 * ((frame + 117) / 4 % 3) + frame % 3)
            .collect(),
        819,
    );
    restless.anchors = vec![700; 131];
    // Bright enough that no error moves the lift.
    let bright = TestShot::new((0..41).map(|frame| 520 + frame % 2).collect(), 1000);
    // Frames 289..292 lie between two keyframes.
    let short = TestShot::new(vec![300, 301, 302], 819);
    // It ends three frames after a keyframe: x265 3.x gives a second temporal layer only to
    // B-frames that no keyframe follows.
    let last = TestShot::new((0..32).map(|frame| 560 + frame % 3).collect(), 1000);
    vec![
        (warm_up, Expected::Full),
        (between, Expected::KeyframesAndMiddle),
        (ramp, Expected::KeyframesAndMiddle),
        (restless, Expected::Full),
        (bright, Expected::Keyframes),
        (short, Expected::Full),
        (last, Expected::Keyframes),
    ]
}

#[test]
fn every_shot_matches_a_full_decode_and_the_threads_change_nothing() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let film = film();
    let shots: Vec<TestShot> = film.iter().map(|(shot, _)| shot.clone()).collect();
    let clip = Builder::new(directory, shots).build();

    let (stdout, one) = succeeded(analyze(
        directory,
        &clip,
        "one",
        &["--light", "--analysis-threads", "1"],
    ));
    let (_, three) = succeeded(analyze(
        directory,
        &clip,
        "three",
        &["--light", "--analysis-threads", "3"],
    ));
    let (_, full) = succeeded(analyze(directory, &clip, "full", &["--disable-optimizer"]));
    for suffix in [".l1.json", ".au.json"] {
        let [a, b] = [&one, &three].map(|bin| std::fs::read(beside(bin, suffix)).unwrap());
        assert!(a == b, "{suffix} depends on the thread count");
    }
    assert!(!one.exists(), "--light writes no .bin");

    let light = json(&beside(&one, ".l1.json"));
    let full = json(&beside(&full, ".l1.json"));
    assert_eq!(light["version"], 10);
    assert_eq!(light["analysis"]["sampling"], "studio-keyframes-v1");
    assert_eq!(light["analysis"]["downscale"], 1);
    assert_eq!(light["analysis"]["sample_rate"], 1);
    assert!(light.get("light_level").is_none());
    // An ordinary run stays what it was.
    assert_eq!(full["version"], 9);
    assert!(full["analysis"].get("sampling").is_none());
    for same in ["source", "crop", "crop_space", "peak_source", "peak_domain"] {
        assert_eq!(light[same], full[same], "{same}");
    }

    let series = |sidecar: &Value, name: &str| numbers(&sidecar["frames"][name]);
    let names = [
        "min_pq_12bit",
        "avg_luma_pq_12bit",
        "avg_max_rgb_pq_12bit",
        "max_pq_12bit",
        "luminance_nits",
    ];
    let scenes = light["scenes"].as_array().unwrap();
    assert_eq!(scenes.len(), film.len());
    let codes = series(&full, "avg_max_rgb_pq_12bit");
    let filled = series(&light, "avg_max_rgb_pq_12bit");
    let mut start = 0;
    for (index, ((shot, expected), scene)) in film.iter().zip(scenes).enumerate() {
        let end = start + shot.levels.len();
        assert_eq!(scene["start"], start, "shot {index}");
        assert_eq!(scene["end"], end - 1, "shot {index}");

        // Every frame has the values the full decode found for the nearest measured frame.
        let middle = (start + end - 1) / 2;
        let measured: Vec<usize> = (start..end)
            .filter(|frame| match expected {
                Expected::Full => true,
                Expected::Keyframes => frame % GOP == 0,
                Expected::KeyframesAndMiddle => frame % GOP == 0 || *frame == middle,
            })
            .collect();
        for frame in start..end {
            let nearest = *measured
                .iter()
                .min_by_key(|&&other| (other.abs_diff(frame), other))
                .unwrap();
            for name in names {
                assert_eq!(
                    series(&light, name)[frame],
                    series(&full, name)[nearest],
                    "{name} of frame {frame} in shot {index}"
                );
            }
        }

        // The mean of all its pictures, though most of them were not decoded.
        let average = scene["avg_max_rgb_pq_12bit"].as_f64().unwrap();
        let truth = mean(&codes[start..end]);
        let tolerance = if *expected == Expected::Full {
            1.0
        } else {
            3.0
        };
        assert!(
            (average - truth).abs() <= tolerance,
            "shot {index}: {average}, not {truth}"
        );
        start = end;
    }
    // Shot 1 is where the frames of the sidecar alone would say something else.
    let without_l4 = mean(&filled[62..103]);
    let estimate = scenes[1]["avg_max_rgb_pq_12bit"].as_f64().unwrap();
    assert!(estimate - without_l4 > 25.0, "{estimate} and {without_l4}");

    // Shots, full shots, decoded, pictures, keyframes, middle pictures.
    let effort = counts(&stdout, "Light measurement: 7");
    let pictures = start as u64;
    assert_eq!(pictures, 324);
    let count = |kind| {
        film.iter()
            .filter(|(_, expected)| *expected == kind)
            .count() as u64
    };
    assert_eq!(effort[..2], [7, count(Expected::Full)]);
    assert_eq!(
        effort[3..],
        [pictures, 81, count(Expected::KeyframesAndMiddle)]
    );
    // 196 pictures belong to the full shots. The other 128 are 32 keyframes, the middle picture
    // and pictures that stay undecoded; what is decoded twice are keyframes, and what the ranges
    // need before their first picture.
    assert!((229..300).contains(&effort[2]), "{effort:?}");
}

#[test]
fn the_au_table_is_the_one_of_a_full_decode() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let shots = film().into_iter().take(2).map(|(shot, _)| shot).collect();
    let clip = Builder::new(directory, shots).build();
    let (_, light) = succeeded(analyze(directory, &clip, "light", &["--light"]));
    let (_, table) = succeeded(analyze(directory, &clip, "table", &["--au-table-only"]));
    let light_table = json(&beside(&light, ".au.json"));
    let table = json(&beside(&table, ".au.json"));
    for same in ["version", "aus", "source", "track", "leading_skipped"] {
        assert_eq!(light_table[same], table[same], "{same}");
    }
    assert_eq!(table["scene"]["detector"], "global");
    assert_eq!(light_table["scene"]["detector"], "studio");
    let sidecar = std::fs::read(beside(&light, ".l1.json")).unwrap();
    let digest: String = Sha256::digest(&sidecar)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(light_table["sidecar_sha256"], digest);
}

/// The L1 of a picture that the studio blends into the next shot.
fn blended_l1(avg_pq: u16) -> ExtMetadataBlock {
    ExtMetadataBlock::Level1(ExtMetadataBlockLevel1 {
        min_pq: 0,
        max_pq: 3000,
        avg_pq,
    })
}

/// A studio can blend its values into the next shot without a flag. The shot stays one, with
/// every picture measured, and the others are decided as if nothing had changed.
#[test]
fn a_shot_that_the_studio_blends_into_the_next_is_decoded_in_full() {
    require_tools!();
    const BLENDED: usize = 4; // its keyframes would be enough
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let film = film();
    assert_eq!(film[BLENDED].1, Expected::Keyframes);
    let shots: Vec<TestShot> = film.iter().map(|(shot, _)| shot.clone()).collect();
    let builder = Builder::new(directory, shots);
    let (_, plain) = succeeded(analyze(directory, &builder.build(), "plain", &["--light"]));
    let blended = rpus(&builder.shots, CmVersion::V29, |config| {
        for (step, edit) in (1..).zip(&mut config.shots[BLENDED].frame_edits[30..]) {
            edit.metadata_blocks.push(blended_l1(1000 + 20 * step));
        }
    });
    let clip = builder.mux(&builder.dolby_vision(&blended));
    let (_, light) = succeeded(analyze(directory, &clip, "light", &["--light"]));
    let (_, full) = succeeded(analyze(directory, &clip, "full", &[]));
    let [plain, light, full] = [plain, light, full].map(|bin| json(&beside(&bin, ".l1.json")));

    let scenes = |sidecar: &Value| sidecar["scenes"].as_array().unwrap().clone();
    for (index, (scene, expected)) in scenes(&light).iter().zip(scenes(&plain)).enumerate() {
        assert_eq!(scene["start"], expected["start"], "shot {index}");
        assert_eq!(scene == &expected, index != BLENDED, "shot {index}");
    }
    let scene = &scenes(&light)[BLENDED];
    let [start, end] = ["start", "end"].map(|key| scene[key].as_u64().unwrap() as usize);
    for name in ["avg_max_rgb_pq_12bit", "max_pq_12bit", "luminance_nits"] {
        let [light, full] = [&light, &full].map(|sidecar| numbers(&sidecar["frames"][name]));
        assert_eq!(light[start..=end], full[start..=end], "{name}");
    }
    assert_eq!(scenes(&light).len(), film.len());
}

/// The records of a live log that may still grow: whole lines only.
fn read_log(path: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let whole = text.rfind('\n').map_or("", |end| &text[..end]);
    whole
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The log says what the finished files say, for every way through the decision and for any
/// number of threads, and it changes neither file.
#[test]
fn every_shot_goes_into_the_live_log_as_the_finished_files_have_it() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let film = film();
    let shots: Vec<TestShot> = film.iter().map(|(shot, _)| shot.clone()).collect();
    let starts: Vec<u64> = shots
        .iter()
        .scan(0, |next, shot| {
            let start = *next;
            *next += shot.levels.len() as u64;
            Some(start)
        })
        .collect();
    let clip = Builder::new(directory, shots).build();
    let (_, plain) = succeeded(analyze(directory, &clip, "plain", &["--light"]));
    for threads in ["1", "3"] {
        let log = directory.join(format!("{threads}.jsonl"));
        let flags = ["--light", "--au-table", "--analysis-threads", threads];
        let flags = [&flags[..], &["--live-log", log.to_str().unwrap()]].concat();
        let (_, bin) = succeeded(analyze(directory, &clip, threads, &flags));
        for suffix in [".l1.json", ".au.json"] {
            let [live, plain] = [&bin, &plain].map(|bin| std::fs::read(beside(bin, suffix)));
            assert!(live.unwrap() == plain.unwrap(), "{suffix} with a live log");
        }
        let [sidecar, table] = [".l1.json", ".au.json"].map(|suffix| json(&beside(&bin, suffix)));
        let logged = live_log::assert_log_matches(&read_log(&log), &sidecar, &table);
        assert_eq!(logged, starts);
    }
}

/// The purpose of both flags: shots of a graded film whose end has not arrived yet, and the
/// finished files are those of the film on disk. A read that fails ends the run without files.
#[test]
fn shots_come_out_while_the_film_is_still_arriving() {
    use range_server::{Behaviour, RangeServer};
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let shots = film().into_iter().map(|(shot, _)| shot).collect();
    let clip = Builder::new(directory, shots).build();
    let (_, plain) = succeeded(analyze(directory, &clip, "plain", &["--light"]));
    let bytes = std::fs::read(&clip).unwrap();
    let four_fifths = bytes.len() * 4 / 5;
    let run = |name: &str, server: &RangeServer| {
        let log = directory.join(format!("{name}.jsonl"));
        let bin = directory.join("out").join(format!("{name}.bin"));
        #[allow(deprecated)]
        let child = Command::cargo_bin("hdr_analyzer_mvp")
            .unwrap()
            .arg(&clip)
            .arg("-o")
            .arg(&bin)
            .args(["--light", "--au-table", "--read-url", &server.url()])
            .arg("--live-log")
            .arg(&log)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        (child, bin, log)
    };
    let is_shot = |record: &Value| record["record"] == "shot";

    let held = Behaviour {
        hold_at: Some(four_fifths),
        ..Behaviour::default()
    };
    let server = RangeServer::start(bytes.clone(), held);
    let (mut child, bin, log) = run("held", &server);
    let started = std::time::Instant::now();
    while read_log(&log)
        .iter()
        .filter(|record| is_shot(record))
        .count()
        < 3
    {
        assert!(child.try_wait().unwrap().is_none(), "the run ended early");
        assert!(started.elapsed().as_secs() < 300, "no shots yet");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!beside(&bin, ".l1.json").exists());
    server.release();
    let (_, bin) = succeeded((child.wait_with_output().unwrap(), bin));
    for suffix in [".l1.json", ".au.json"] {
        let [live, plain] = [&bin, &plain].map(|bin| std::fs::read(beside(bin, suffix)));
        assert!(
            live.unwrap() == plain.unwrap(),
            "{suffix} of a film that arrived late"
        );
    }

    let cut = Behaviour {
        cut_at: Some(four_fifths),
        ..Behaviour::default()
    };
    let server = RangeServer::start(bytes, cut);
    let (child, bin, log) = run("cut", &server);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    for suffix in ["", ".l1.json", ".au.json"] {
        assert!(!beside(&bin, suffix).exists(), "{suffix}");
    }
    assert_eq!(read_log(&log).last().unwrap()["record"], "stopped");
}

/// A file cut at a CRA starts with RASL pictures that no decoder outputs; the frames count from
/// the first one that comes out.
#[test]
fn a_cut_open_gop_start_lines_up_with_a_full_decode() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let levels = (0..100).map(|frame| 250 + 3 * (frame % 40)).collect();
    let (first, second): (Vec<u16>, Vec<u16>) = {
        let levels: Vec<u16> = levels;
        (levels[..50].to_vec(), levels[50..].to_vec())
    };
    let shots = vec![TestShot::new(first, 819), TestShot::new(second, 900)];
    let whole = Builder::new(directory, shots).build();
    let clip = directory.join("cut.mkv");
    run(Command::new("mkvmerge")
        .arg("-q")
        .arg("-o")
        .arg(&clip)
        .args(["--split", "parts:00:00:01-00:00:10"])
        .arg(&whole));
    let log = directory.join("light.jsonl");
    let flags = ["--light", "--au-table", "--live-log", log.to_str().unwrap()];
    let (_, light) = succeeded(analyze(directory, &clip, "light", &flags));
    let (_, full) = succeeded(analyze(directory, &clip, "full", &[]));
    let table = json(&beside(&light, ".au.json"));
    let light = json(&beside(&light, ".l1.json"));
    live_log::assert_log_matches(&read_log(&log), &light, &table);
    let full = json(&beside(&full, ".l1.json"));
    assert!(light["source"]["leading_skipped_frames"].as_u64() > Some(0));
    assert_eq!(light["source"], full["source"]);
    let frames = full["frames"]["min_pq_12bit"].as_array().unwrap().len();
    assert!(frames > 50);
    // Under 20 keyframes in the first shot, and too little L4 movement matters after it: where
    // the light run decoded everything, its frames are the full run's.
    let scenes = light["scenes"].as_array().unwrap();
    assert_eq!(scenes.len(), 2);
    assert_eq!(scenes[1]["end"], frames - 1);
    assert_eq!(scenes[1]["start"], frames - 50);
    for name in ["avg_max_rgb_pq_12bit", "luminance_nits"] {
        let [light, full] = [&light, &full].map(|sidecar| numbers(&sidecar["frames"][name]));
        assert_eq!(light[..frames - 50], full[..frames - 50], "{name}");
    }
}

/// The names of everything under the output directory.
fn left_over(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory.join("out"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Asserts a refusal: exit status 1, one line that names the reason, and no file.
fn assert_refused(directory: &Path, input: &Path, options: &[&str], reason: &str) -> String {
    let (output, _) = analyze(directory, input, "refused", options);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "{reason}: {stderr}");
    let errors: Vec<&str> = stderr
        .lines()
        .skip_while(|line| !line.starts_with("Error: "))
        .collect();
    assert_eq!(errors.len(), 1, "{reason}: {stderr}");
    assert!(errors[0].contains(reason), "{reason}: {stderr}");
    assert_eq!(left_over(directory), Vec::<String>::new(), "{reason}");
    errors[0].to_owned()
}

fn plain_shot(frames: usize) -> TestShot {
    TestShot::new(
        (0..frames as u16).map(|frame| 280 + frame % 5).collect(),
        819,
    )
}

#[test]
fn a_file_the_studio_data_does_not_cover_is_refused_and_leaves_nothing() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let builder = Builder::new(directory, vec![plain_shot(60)]);
    let refused = |clip: &Path, reason: &str| {
        let line = assert_refused(directory, clip, &["--light"], reason);
        assert!(line.contains("A full measurement (without --light) still works"));
    };

    refused(&builder.mux(&builder.video()), "has no Dolby Vision RPU");

    // One picture in the middle of the stream without an RPU: jobs are running by then.
    let usual = rpus(&builder.shots, CmVersion::V29, |_| {});
    let stream = std::fs::read(builder.dolby_vision(&usual)).unwrap();
    let mut units = units(&stream);
    let rpu = (0..units.len())
        .filter(|&index| unit_type(&units[index]) == 62)
        .nth(50)
        .unwrap();
    units.remove(rpu);
    let damaged = directory.join("damaged.hevc");
    std::fs::write(&damaged, units.concat()).unwrap();
    refused(
        &builder.mux(&damaged),
        "picture 50 of the video has no Dolby Vision RPU",
    );

    let clip_with = |rpus: &[u8]| builder.mux(&builder.dolby_vision(rpus));
    refused(
        &clip_with(&rpus(&builder.shots, CmVersion::V40, |_| {})),
        "CM v4.0",
    );
    refused(
        &clip_with(&rpus(&builder.shots, CmVersion::V29, |config| {
            config.shots[0].frame_edits.remove(20);
        })),
        "has no L4",
    );
    // A live log starts before the first shot is measured. It ends with the reason.
    let log = directory.join("refused.jsonl");
    let flags = ["--light", "--au-table", "--live-log", log.to_str().unwrap()];
    analyze(directory, &directory.join("clip.mkv"), "m", &flags);
    let records: Vec<Value> = read_log(&log);
    let kinds: Vec<&Value> = records.iter().map(|record| &record["record"]).collect();
    assert_eq!(kinds, ["start", "stopped"]);
    refused(
        &clip_with(&rpus(&builder.shots, CmVersion::V29, |config| {
            config.shots[0].metadata_blocks.clear();
        })),
        "has no L1",
    );
}

#[test]
fn a_file_or_an_option_outside_the_light_measurement_is_refused() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let mut builder = Builder::new(directory, vec![plain_shot(24)]);
    let clip = builder.build();
    assert_refused(
        directory,
        &clip,
        &["--light", "--hwaccel", "cuda"],
        "cannot be combined with --hwaccel",
    );
    let other = directory.join("clip.mp4");
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(&clip)
        .args(["-c", "copy"])
        .arg(&other));
    assert_refused(directory, &other, &["--light"], "needs a Matroska input");
    // A black picture shows no edge of the active area, and there is no later fallback.
    let black = Builder::new(directory, vec![TestShot::new(vec![64; 24], 819)]).build();
    let reason = "its active video area was not found";
    assert_refused(directory, &black, &["--light"], reason);
    builder.transfer = "arib-std-b67";
    assert_refused(directory, &builder.build(), &["--light"], "HLG");
}

/// FFmpeg opens a film by its content, so one that has the name of an output file is measured
/// too. It must not be removed as a file of an earlier run.
#[test]
fn a_film_under_the_name_of_an_output_file_is_refused_and_kept() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let clip = Builder::new(directory, vec![plain_shot(24)]).build();
    let bytes = std::fs::read(&clip).unwrap();
    std::fs::create_dir(directory.join("out")).unwrap();
    for suffix in [".l1.json", ".au.json", ".l1.json.tmp", ".au.json.tmp"] {
        let film = beside(&directory.join("out/m.bin"), suffix);
        std::fs::copy(&clip, &film).unwrap();
        let (output, _) = analyze(directory, &film, "m", &["--light"]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{suffix}: {stderr}");
        assert!(stderr.contains("choose another path"), "{suffix}: {stderr}");
        assert!(std::fs::read(&film).unwrap() == bytes, "{suffix} changed");
        std::fs::remove_file(&film).unwrap();
        assert_eq!(left_over(directory), Vec::<String>::new(), "{suffix}");
    }
}

/// The log is created before the first picture is measured, so a path that is taken would cost the
/// film or an output.
#[test]
fn a_live_log_under_the_name_of_the_film_or_an_output_is_refused() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let clip = Builder::new(directory, vec![plain_shot(24)]).build();
    let bytes = std::fs::read(&clip).unwrap();
    let bin = directory.join("out/m.bin");
    let mut logs = vec![clip.clone()];
    for suffix in ["", ".l1.json", ".au.json", ".l1.json.tmp", ".au.json.tmp"] {
        logs.push(beside(&bin, suffix));
    }
    for log in logs {
        let log = log.to_str().unwrap();
        let flags = ["--light", "--au-table", "--live-log", log];
        let (output, _) = analyze(directory, &clip, "m", &flags);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{log}: {stderr}");
        assert!(stderr.contains("choose another path"), "{log}: {stderr}");
        assert!(std::fs::read(&clip).unwrap() == bytes, "{log}");
        assert_eq!(left_over(directory), Vec::<String>::new(), "{log}");
    }
}

/// Without its bytes no read says anything about the film, wherever it fails.
#[test]
fn a_read_that_fails_is_not_taken_for_a_property_of_the_film() {
    use range_server::{Behaviour, RangeServer};
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let clip = Builder::new(directory, vec![plain_shot(60)]).build();
    let film = std::fs::read(&clip).unwrap();
    let run = |name: &str, dropped| {
        let behaviour = Behaviour {
            dropped,
            ..Behaviour::default()
        };
        let server = RangeServer::start(film.clone(), behaviour);
        let url = server.url();
        let flags = ["--light", "--analysis-threads", "1", "--read-url", &url];
        let (output, bin) = analyze(directory, &clip, name, &flags);
        (output, bin, server.requests().len())
    };
    let (output, bin, requests) = run("whole", None);
    succeeded((output, bin.clone()));
    std::fs::remove_dir_all(bin.parent().unwrap()).unwrap();
    assert!(requests > 5, "{requests}");
    for failed in 1..=requests {
        let (output, _, _) = run("m", Some(failed..=failed));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "request {failed}: {stderr}");
        let reason = "the connection ended in the response head";
        assert!(stderr.contains(reason), "request {failed}: {stderr}");
        assert!(!stderr.contains("A full measurement"), "{failed}: {stderr}");
        assert_eq!(left_over(directory), Vec::<String>::new());
    }
}

/// A picture that cannot be measured ends the run while the rest of the film has not arrived.
#[test]
fn a_refused_film_ends_the_run_while_a_read_still_waits() {
    use range_server::{Behaviour, RangeServer};
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let shots: Vec<TestShot> = film().into_iter().map(|(shot, _)| shot).collect();
    let builder = Builder::new(directory, shots);
    // A few pictures before the byte where the server stops, so the run is refused only when the
    // reader is there already.
    let clip = builder.build();
    let (_, bin) = succeeded(analyze(directory, &clip, "whole", &["--light"]));
    let sizes = numbers(&json(&beside(&bin, ".au.json"))["aus"]["size"]);
    let hold = std::fs::metadata(&clip).unwrap().len() * 4 / 5;
    let mut arrived = 0.0;
    let before_hold = sizes.iter().take_while(|&&size| {
        arrived += size;
        arrived < hold as f64
    });
    let mut frame = before_hold.count() - 12;
    let shot = builder.shots.iter().position(|shot| {
        let inside = frame < shot.levels.len();
        if !inside {
            frame -= shot.levels.len();
        }
        inside
    });
    let without_l4 = rpus(&builder.shots, CmVersion::V29, |config| {
        config.shots[shot.unwrap()].frame_edits.remove(frame);
    });
    let clip = builder.mux(&builder.dolby_vision(&without_l4));

    let held = Behaviour {
        hold_at: Some(hold as usize),
        ..Behaviour::default()
    };
    let server = RangeServer::start(std::fs::read(&clip).unwrap(), held);
    let log = directory.join("held.jsonl");
    #[allow(deprecated)]
    let mut child = Command::cargo_bin("hdr_analyzer_mvp")
        .unwrap()
        .arg(&clip)
        .arg("-o")
        .arg(directory.join("held.bin"))
        .args(["--light", "--au-table", "--read-url", &server.url()])
        .arg("--live-log")
        .arg(&log)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    server.wait_until_held();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed().as_secs() > 60 {
            child.kill().unwrap();
            panic!("the refused run still waits for the film");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("has no L4"), "{stderr}");
    assert_eq!(read_log(&log).last().unwrap()["record"], "stopped");
}

/// After the end of the file the workers read shots again. One of them fails while another waits
/// for its bytes: the run must not wait for that one.
#[test]
fn a_read_that_fails_ends_the_run_while_another_worker_waits() {
    use range_server::{Behaviour, RangeServer};
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    // One shot with too few keyframes to trust, so all of it is decoded, in more than one part.
    let clip = Builder::new(directory, vec![plain_shot(72)]).build();
    let film = std::fs::read(&clip).unwrap();
    let start = |threads: &str, behaviour| {
        let server = RangeServer::start(film.clone(), behaviour);
        #[allow(deprecated)]
        let child = Command::cargo_bin("hdr_analyzer_mvp")
            .unwrap()
            .arg(&clip)
            .arg("-o")
            .arg(directory.join(format!("{threads}.bin")))
            .args(["--light", "--analysis-threads", threads])
            .args(["--read-url", &server.url()])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        (server, child)
    };
    // The last time the file is opened, by the one worker, comes after everything else.
    let (server, child) = start("1", Behaviour::default());
    assert!(child.wait_with_output().unwrap().status.success());
    let requests = server.requests();
    let first_of_workers = 1 + requests.iter().rposition(|&start| start == 0).unwrap();

    let behaviour = Behaviour {
        unanswered: Some(first_of_workers),
        dropped: Some(first_of_workers + 1..=first_of_workers + 1),
        ..Behaviour::default()
    };
    let (server, mut child) = start("2", behaviour);
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed().as_secs() > 60 {
            child.kill().unwrap();
            panic!("the failed run still waits: {:?}", server.requests());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    let reason = "the connection ended in the response head";
    assert!(stderr.contains(reason), "{stderr}");
    assert_eq!(server.requests().len(), first_of_workers + 1);
}

#[test]
fn files_of_another_run_are_replaced_and_a_bin_stops_it() {
    require_tools!();
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let mut builder = Builder::new(directory, vec![plain_shot(24)]);
    let clip = builder.build();
    let (_, full) = succeeded(analyze(directory, &clip, "m", &["--au-table"]));
    let before = [".l1.json", ".au.json"].map(|suffix| std::fs::read(beside(&full, suffix)));

    let (output, bin) = analyze(directory, &clip, "m", &["--light"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("writes no .bin"), "{stderr}");
    for (suffix, before) in [".l1.json", ".au.json"].iter().zip(before) {
        assert_eq!(
            std::fs::read(beside(&bin, suffix)).unwrap(),
            before.unwrap()
        );
    }

    std::fs::remove_file(&bin).unwrap();
    let (_, bin) = succeeded(analyze(directory, &clip, "m", &["--light"]));
    assert_eq!(json(&beside(&bin, ".l1.json"))["version"], 10);
    assert_eq!(
        json(&beside(&bin, ".au.json"))["scene"]["detector"],
        "studio"
    );
    assert_eq!(left_over(directory), ["m.bin.au.json", "m.bin.l1.json"]);

    // Another film under the same output name, and it is refused: by its metadata, which the pass
    // reads, or by its transfer function, before the pass.
    // The builder gives every clip the same name.
    let keep = |clip: PathBuf, name: &str| {
        let kept = directory.join(name);
        std::fs::rename(clip, &kept).unwrap();
        kept
    };
    let film = keep(clip, "film.mkv");
    let bare = keep(builder.mux(&builder.video()), "bare.mkv");
    builder.transfer = "arib-std-b67";
    let hlg = builder.build();
    for (refused, reason) in [(bare, "has no Dolby Vision RPU"), (hlg, "HLG")] {
        succeeded(analyze(directory, &film, "m", &["--light"]));
        let (output, _) = analyze(directory, &refused, "m", &["--light"]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains(reason), "{stderr}");
        assert_eq!(left_over(directory), Vec::<String>::new(), "{reason}");
    }
}
