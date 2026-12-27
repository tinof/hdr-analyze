//! The numbers the look advisor shows Claude (ROADMAP WS4.30), on real x265 clips: each shot's
//! measured minimum, average and peak from the sidecar, and for a graded title the studio's own L2
//! trims of the shot's middle picture, read from the title's RPUs with the real dovi_tool.
//! `look_advisor.rs` holds the tests of everything else in the script.
//!
//! The expected controls are worked out by hand from the trim codes the tests author, with the
//! formulas of the Dolby Vision XML (2048 is neutral, x = (code - 2048) / 2048):
//! slope = (gain + 2)(1 - lift/2) - 2, offset = (gain + 2) lift/2, power = 2/(1 + gamma/2) - 2,
//! and saturation and chroma weight are x itself. The PQ codes of the levels come from the
//! dolby_vision crate; a 12-bit code misses a round number of nits by up to 0.6%, so 1000 nits
//! read back as 1001 and 10 as 9.996.
//!
//! Skipped (with a message) under the conditions of `look_advisor.rs`.

#![cfg(unix)]

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/advisor.rs"]
mod advisor;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use dolby_vision::utils::nits_to_pq_12_bit;
use serde_json::{json, Value};

use self::advisor::*;
use self::playback::*;

/// `target_max_pq` of a 100, a 600 and a 1000-nit display.
const NITS_100: u16 = 2081;
const NITS_600: u16 = 2851;
const NITS_1000: u16 = 3079;

/// Slope, offset, power, saturation gain and chroma weight of an L2 block.
type Codes = [u16; 5];

fn level2(target: u16, [slope, offset, power, saturation, chroma]: Codes) -> Value {
    json!({"Level2": {"target_max_pq": target, "trim_slope": slope, "trim_offset": offset,
        "trim_power": power, "trim_chroma_weight": chroma, "trim_saturation_gain": saturation,
        "ms_weight": 2048}})
}

/// `<dir>/clip.mkv`: a CM v2.9 Profile 8.1 clip of 48 pictures with B-frames, whose picture n has
/// the L2 blocks `trims(n)`.
fn graded_clip(dir: &Path, trims: &dyn Fn(u32) -> Vec<Value>) {
    let x265 = format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}");
    let raw = encode(dir, "graded", STEP, 48, &x265);
    let shots: Vec<Value> = (0..48)
        .map(|picture| {
            let mut blocks = vec![json!({"Level1": {"min_pq": 0, "max_pq": 2800, "avg_pq": 1500}})];
            blocks.extend(trims(picture));
            json!({"start": picture, "duration": 1, "metadata_blocks": blocks})
        })
        .collect();
    let config = dir.join("generate.json");
    let settings = json!({"cm_version": "V29", "length": 48, "profile": "8.1", "shots": shots});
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
    mux(dir, SOURCE, &injected, &[]);
}

/// Sets the minimum, average and peak of the sidecar's scene `scene`, given in nits.
fn set_levels(sidecar: &mut Value, scene: usize, [min, avg, peak]: [f64; 3]) {
    let scene = &mut sidecar["scenes"][scene];
    scene["min_pq_12bit"] = json!(nits_to_pq_12_bit(min));
    scene["avg_max_rgb_pq_12bit"] = json!(nits_to_pq_12_bit(avg));
    scene["max_pq_12bit"] = json!(nits_to_pq_12_bit(peak));
}

/// The sandbox of a title that gets `answer()`, with the real dovi_tool on its PATH.
fn with_dovi_tool(dir: &Path) -> String {
    reply(dir, &envelope(&answer()).to_string(), 0);
    let path = sandbox(dir, "bin", true, None);
    symlink(which("dovi_tool"), Path::new(&path).join("dovi_tool")).unwrap();
    path
}

/// What an advised look left: the prompt, the note and the advisor's stderr.
struct Advised {
    prompt: String,
    note: Value,
    stderr: String,
}

fn advised(dir: &Path, path: &str, extra: &[&str]) -> Advised {
    let args = [&[SOURCE, "--out", LOOK, "--overwrite"], extra].concat();
    let output = advise(dir, path, &args);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    // The numbers only inform Claude: the look file is its answer, whatever the trims are.
    let mut expected = answer();
    expected.as_object_mut().unwrap().remove("reasons");
    expected["version"] = json!(1);
    assert_eq!(read_json(&dir.join(LOOK)), expected);
    let advised = Advised {
        prompt: std::fs::read_to_string(dir.join("claude.stdin")).unwrap(),
        note: read_json(&dir.join(NOTE)),
        stderr: stderr_of(&output),
    };
    for text in [&advised.prompt, &advised.note.to_string()] {
        for name in ["clip", "{{", dir.to_str().unwrap()] {
            assert!(!text.contains(name), "{name} in {text}");
        }
    }
    advised
}

/// The prompt's table: its header, then one row for each shot.
fn table(prompt: &str) -> Vec<&str> {
    let start = prompt.find("\nshot | ").expect("a table") + 1;
    let rows: Vec<&str> = prompt[start..].lines().collect();
    let end = rows.iter().position(|row| row.is_empty()).unwrap();
    rows[..end].to_vec()
}

fn assert_has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "no '{part}' in\n{text}");
    }
}

fn assert_has_none(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(!text.contains(part), "'{part}' in\n{text}");
    }
}

/// The trims of the pictures the next test's shots show; every other picture has these codes.
const DECOY: Codes = [3000, 3000, 900, 3600, 3600];

fn trims_per_picture(picture: u32) -> Vec<Value> {
    match picture {
        // Gain 0.25, gamma 0.29 (x = -0.25: 4 / 1.75 - 2), saturation 0.25.
        3 => vec![level2(NITS_100, [2560, 2048, 1536, 2560, 2048])],
        // Lift 0.25 at gain 0 (-0.25 + 0.25), gamma -0.40 (x = 0.5: 4 / 2.5 - 2), saturation
        // -0.10, chroma weight -0.13 (-0.125); at 600 nits gamma 0.67 (x = -0.5: 4 / 1.5 - 2) and
        // saturation 0.13 (0.125).
        6 => vec![
            level2(NITS_600, [2048, 2048, 1024, 2304, 2048]),
            level2(NITS_100, [1536, 2560, 3072, 1843, 1792]),
        ],
        // A trim that is there and neutral.
        9 => vec![level2(NITS_100, [2048; 5])],
        // None at 100 or 600 nits, but one for another display.
        12 => vec![level2(NITS_1000, DECOY)],
        // Only 600 nits: gain -0.25, gamma -0.22 (x = 0.25: 4 / 2.25 - 2), saturation 0, chroma
        // weight 0.13 (0.125).
        16 => vec![level2(NITS_600, [1536, 2048, 2560, 2048, 2304])],
        // Lift -0.13 (2 x -0.125 / 1.875) and gain -0.13 (-0.125), gamma 0.13 (x = -0.125).
        33 => vec![level2(NITS_100, [2048, 1792, 1792, 2048, 2304])],
        _ => vec![level2(NITS_100, DECOY), level2(NITS_600, DECOY)],
    }
}

#[test]
fn each_shot_gets_the_studio_s_trims_of_its_own_middle_picture() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    graded_clip(dir, &trims_per_picture);
    // Two leading pictures no decoder outputs, so measured frame i is picture i + 2: the middle
    // pictures are 3, 6, 9, 12, 16 and 33.
    let scenes = [(0, 2), (3, 5), (6, 8), (9, 11), (12, 16), (17, 45)];
    let pictures = [3, 6, 9, 12, 16, 33];
    let mut measured = sidecar(dir, &scenes.map(|(start, end)| (start, end, 1.0)), 2);
    set_levels(&mut measured, 0, [0.0, 1.0, 100.0]);
    set_levels(&mut measured, 1, [0.005, 10.0, 1000.0]);
    set_levels(&mut measured, 5, [0.5, 50.0, 10000.0]);
    write_sidecar(dir, &measured);

    // The order matters on this clip: at every one of those indices the stream, in decode order,
    // holds another picture.
    let decoded: Vec<i64> = packets(&dir.join(SOURCE))
        .iter()
        .map(|&(pts, _)| pts)
        .collect();
    let mut presented = decoded.clone();
    presented.sort_unstable();
    for picture in pictures {
        assert_ne!(decoded[picture], presented[picture], "picture {picture}");
    }

    let path = with_dovi_tool(dir);
    let run = advised(dir, &path, &["--sheets-dir", "sheets"]);
    assert_eq!(
        table(&run.prompt),
        [
            "shot | min avg peak | lift gain gamma sat chroma | \
             lift600 gain600 gamma600 sat600 chroma600",
            "0 | 0 1.00 100 | 0 0.25 0.29 0.25 0 | - - - - -",
            "1 | 0.005 10.0 1001 | 0.25 0 -0.40 -0.10 -0.12 | 0 0 0.67 0.12 0",
            "2 | 0 0 0 | 0 0 0 0 0 | - - - - -",
            "3 | 0 0 0 | - - - - - | - - - - -",
            "4 | 0 0 0 | - - - - - | 0 -0.25 -0.22 0 0.12",
            "5 | 0.50 50 10000 | -0.13 -0.12 0.13 0 0.12 | - - - - -",
        ]
    );
    assert_has(
        &run.prompt,
        &[
            "evidence of what the studio wanted, not numbers to copy",
            "by default it drops the\n  studio's lift, gain and gamma",
            "Judge the sum: where the studio already adds colour, add less or nothing.",
            "It drops all of the studio's 600-nit trims, saturation too.",
            // The medians of the four trimmed shots' lifts (-0.13, 0, 0, 0.25), gains (-0.125,
            // 0, 0, 0.25), gammas (-0.40, 0, 0.13, 0.29) and saturations (-0.10, 0, 0, 0.25).
            "studio lift 0 (-0.13 to 0.25); studio gain 0 (-0.12 to 0.25); studio gamma 0.07 (-0.40 to 0.29); studio saturation 0 (-0.10 to 0.25); \
             no 100-nit studio trim on 2",
        ],
    );
    assert_has_none(
        &run.prompt,
        &["You do not see the studio's trims", "could not be read"],
    );
    assert_eq!(run.note["studio_trims"], "shown");
    assert_eq!(run.note["studio_grade"], true);
    assert_has_none(&run.stderr, &["could not be read"]);

    // sheets.tsv holds the same after its earlier columns, to four decimals.
    let text = std::fs::read_to_string(dir.join("sheets/sheets.tsv")).unwrap();
    let header: Vec<&str> = text.lines().next().unwrap().split('\t').collect();
    let earlier = "sheet tile shot class frame stream_frame seconds middle_nits median_nits \
                   dark_weight lifted_sheet";
    let added = "min_nits pq_average_nits peak_nits studio_100_lift studio_100_gain \
                 studio_100_gamma studio_100_saturation studio_100_chroma_weight \
                 studio_600_lift studio_600_gain studio_600_gamma studio_600_saturation \
                 studio_600_chroma_weight";
    assert_eq!(header.join(" "), format!("{earlier} {added}"));
    let rows = index(&dir.join("sheets"));
    let trims = |shot: usize| -> Vec<&str> {
        added
            .split(' ')
            .skip(3)
            .map(|name| rows[shot][name].as_str())
            .collect()
    };
    assert_eq!(rows.len(), 6);
    assert_eq!(
        trims(1),
        [
            "0.2500", "0.0000", "-0.4000", "-0.1001", "-0.1250", "0.0000", "0.0000", "0.6667",
            "0.1250", "0.0000"
        ]
    );
    assert_eq!(trims(3), ["-"; 10]);
    assert_eq!(
        trims(4),
        ["-", "-", "-", "-", "-", "0.0000", "-0.2500", "-0.2222", "0.0000", "0.1250"],
        "a 600-nit trim stays out of the 100-nit columns"
    );
    let nits = |name: &str| rows[5][name].parse::<f64>().unwrap();
    for (name, expected) in [
        ("min_nits", 0.5),
        ("pq_average_nits", 50.0),
        ("peak_nits", 10000.0),
    ] {
        // Half a 12-bit code is at most 0.6% of the light at these levels.
        assert!(
            (nits(name) / expected - 1.0).abs() < 0.006,
            "{name}: {}",
            nits(name)
        );
    }

    // --sheets-only renders the same index and asks no one.
    let args = [SOURCE, "--sheets-only", "--sheets-dir", "only"];
    let output = advise(dir, &path, &args);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert_eq!(
        std::fs::read_to_string(dir.join("only/sheets.tsv")).unwrap(),
        text
    );
}

/// The summary counts every shot of the class; the table holds those on the sheets.
#[test]
fn the_summary_covers_the_shots_the_sheets_leave_out() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    // Gain -0.25, gamma -0.40 and saturation -0.10 on shot 1 alone; of the others 24 have gamma 0.13 and 23
    // have 0.29, all with saturation 0.25. No trim at 600 nits.
    graded_clip(dir, &|picture| {
        let codes = match picture {
            1 => [1536, 2048, 3072, 1843, 2048],
            0 | 2..=24 => [2048, 2048, 1792, 2560, 2048],
            _ => [2048, 2048, 1536, 2560, 2048],
        };
        vec![level2(NITS_100, codes)]
    });
    let scenes: Vec<(u32, u32, f64)> = (0..48).map(|frame| (frame, frame, 1.0)).collect();
    let mut measured = sidecar(dir, &scenes, 0);
    for scene in 0..48 {
        let peak = if scene == 1 { 4000.0 } else { 100.0 };
        set_levels(&mut measured, scene, [0.0, 1.0, peak]);
    }
    write_sidecar(dir, &measured);
    let path = with_dovi_tool(dir);
    let run = advised(dir, &path, &["--max-sheets", "1"]);
    // 24 values of 0.13 follow the one of -0.40, so the middle two of the 48 are 0.13.
    let line = run
        .prompt
        .lines()
        .find(|line| line.starts_with("- 48 dark: "))
        .unwrap();
    assert_has(
        line,
        &[
            "avg 1.00 (1.00 to 1.00); peak 100 (100 to ",
            "; studio lift 0 (0 to 0); studio gain 0 (-0.25 to 0); studio gamma 0.13 (-0.40 to \
             0.29); studio saturation 0.25 (-0.10 to 0.25)",
        ],
    );
    let (_, highest) = line.split_once("peak 100 (100 to ").unwrap();
    let highest: f64 = highest.split(')').next().unwrap().parse().unwrap();
    assert!((highest / 4000.0 - 1.0).abs() < 0.006, "{line}");
    assert_has_none(line, &["no 100-nit studio trim"]);
    // One sheet of 24 spreads over the 48 shots: every second one.
    let rows = table(&run.prompt);
    assert_eq!(rows[0], "shot | min avg peak | lift gain gamma sat chroma");
    assert_has_none(
        &run.prompt,
        &["ends in 600", "end in 600", "600-nit trims, saturation"],
    );
    let shown: Vec<u32> = rows[1..]
        .iter()
        .map(|row| row.split(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(shown, (0..24).map(|k| 2 * k).collect::<Vec<u32>>());
}

#[test]
fn a_graded_title_without_trims_is_told_so() {
    require_tools!();
    // No L2 at all, and L2 for a 1000-nit display only.
    for other_target in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        graded_clip(dir, &|_| {
            let block = level2(NITS_1000, DECOY);
            if other_target {
                vec![block]
            } else {
                Vec::new()
            }
        });
        let mut measured = sidecar(dir, &[(0, 19, 1.0), (20, 47, 1.0)], 0);
        set_levels(&mut measured, 1, [0.0, 10.0, 600.0]);
        write_sidecar(dir, &measured);
        let path = with_dovi_tool(dir);
        let run = advised(dir, &path, &["--sheets-dir", "sheets"]);
        assert_has(
            &run.prompt,
            &[
                "The studio's grade stays:",
                "The studio made no trims for a 100-nit or a 600-nit display",
            ],
        );
        assert_has_none(
            &run.prompt,
            &["could not be read", "studio gamma", "as set on the shot's"],
        );
        assert_eq!(
            table(&run.prompt),
            ["shot | min avg peak", "0 | 0 0 0", "1 | 0 10.0 600"]
        );
        assert_eq!(run.note["studio_trims"], "none");
        assert_has_none(&run.stderr, &["could not be read"]);
        assert!(!index(&dir.join("sheets"))[0]
            .keys()
            .any(|name| name.starts_with("studio")));
    }
}

/// A dovi_tool that runs `script` for the subcommand `command` and the real tool for others. Its
/// output file is `$5` of both subcommands' arguments: `extract-rpu -i FILE -o FILE`.
fn broken_dovi_tool(dir: &Path, name: &str, command: &str, script: &str) -> String {
    let path = sandbox(dir, name, true, None);
    executable(
        &PathBuf::from(&path).join("dovi_tool"),
        &format!(
            "#!/bin/sh\nif [ \"$1\" = {command} ]; then\n{script}\nfi\nexec '{}' \"$@\"\n",
            which("dovi_tool").display()
        ),
    );
    path
}

/// The pictures alone were enough before WS4.30, so a title whose trims cannot be read keeps its
/// look; stderr, the prompt and the note say what is missing, and only stderr quotes the tool.
#[test]
fn a_graded_title_whose_trims_cannot_be_read_still_gets_its_look() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    graded_clip(dir, &|_| {
        vec![level2(NITS_100, [2048, 2048, 1536, 2560, 2048])]
    });
    let measured = sidecar(dir, &[(0, 19, 1.0), (20, 47, 1.0)], 0);
    write_sidecar(dir, &measured);
    let whole = with_dovi_tool(dir);
    let missing = sandbox(dir, "missing", true, None);
    let fails = "echo 'Error: clip.mkv is broken' >&2; exit 1";
    let extract = broken_dovi_tool(dir, "extract", "extract-rpu", fails);
    let export = broken_dovi_tool(dir, "export", "export", fails);
    let silent = broken_dovi_tool(dir, "silent", "extract-rpu", "exit 0");
    let export_as = |name: &str, text: &str| {
        // export -i FILE --levels level2=FILE -f json
        let script = format!("echo '{text}' > \"${{5#level2=}}\"; exit 0");
        broken_dovi_tool(dir, name, "export", &script)
    };
    let row = r#"{"frame":FRAME,"target_max_pq":2081,"trim_slope":2048,"trim_offset":2048,"trim_power":POWER,"trim_chroma_weight":2048,"trim_saturation_gain":2048,"ms_weight":2048}"#;
    let one_row = |frame: &str, power: &str| {
        let row = row.replace("FRAME", frame).replace("POWER", power);
        format!("[{row}]")
    };
    let no_list = "dovi_tool's export is not a list of trims";
    let cases = [
        (missing, "dovi_tool is not on PATH", ""),
        (
            extract,
            "dovi_tool extract-rpu failed",
            ": Error: clip.mkv is broken",
        ),
        (silent, "dovi_tool extract-rpu failed", ": "),
        (
            export,
            "dovi_tool export failed",
            ": Error: clip.mkv is broken",
        ),
        (export_as("not-json", "frame,trim_slope"), no_list, ": "),
        (export_as("no-list", "7"), no_list, ": "),
        (export_as("numbers", "[1, 2]"), no_list, ": "),
        (export_as("no-row", r#"[{"frame": 0}]"#), no_list, ": "),
        (export_as("past", &one_row("48", "2048")), no_list, ": "),
        (export_as("range", &one_row("0", "4096")), no_list, ": "),
    ];
    let assert_unreadable = |run: &Advised, reason: &str, detail: &str| {
        let line = format!("The studio's trims could not be read ({reason}{detail}");
        let lines: Vec<&str> = run
            .stderr
            .lines()
            .filter(|line| line.contains("could not be read"))
            .collect();
        assert_eq!(lines.len(), 1, "{reason}: {}", run.stderr);
        assert!(lines[0].starts_with(&line), "{reason}: {}", lines[0]);
        assert_eq!(run.note["studio_trims"], format!("unreadable: {reason}"));
        assert_has(
            &run.prompt,
            &["The studio's trims could not be read, so you do not see them."],
        );
        assert_has_none(
            &run.prompt,
            &["made no trims", "studio gamma", "dovi_tool", "as set on"],
        );
        assert_eq!(table(&run.prompt)[0], "shot | min avg peak", "{reason}");
    };
    for (path, reason, detail) in &cases {
        assert_unreadable(&advised(dir, path, &[]), reason, detail);
    }

    // The other side: the same rows within range, and the untouched tool, are read.
    let inside = export_as("inside", &one_row("9", "4095"));
    for path in [&inside, &whole] {
        assert_eq!(advised(dir, path, &[]).note["studio_trims"], "shown");
    }

    // The lowest slope and offset give a gain of -2, at which every lift gives the same codes: the
    // lift is not known, and that is no reason to lose the other trims.
    let lowest = one_row("9", "2048")
        .replace(r#""trim_slope":2048"#, r#""trim_slope":0"#)
        .replace(r#""trim_offset":2048"#, r#""trim_offset":0"#);
    let run = advised(dir, &export_as("lowest", &lowest), &[]);
    assert_eq!(run.note["studio_trims"], "shown");
    assert_eq!(table(&run.prompt)[1], "0 | 0 0 0 | - -2.00 0 0 0");
    assert_has(
        &run.prompt,
        &["; studio gain -2.00 (-2.00 to -2.00); studio gamma 0"],
    );
    assert_has_none(&run.prompt, &["studio lift"]);

    // A sidecar that counts fewer or more pictures than the title has RPUs: no picture can be
    // told from its neighbour.
    for (last, pictures) in [(46, 47), (48, 49)] {
        let measured = sidecar(dir, &[(0, 19, 1.0), (20, last, 1.0)], 0);
        write_sidecar(dir, &measured);
        let reason = format!("the title has 48 RPUs for {pictures} pictures");
        assert_unreadable(&advised(dir, &whole, &[]), &reason, "");
    }
}

/// A scratch disk that is full once the sheets are rendered takes no folder for the trims. An
/// ffmpeg that puts a file in that folder's place gives the same error where the script makes it.
#[test]
fn a_scratch_folder_that_cannot_be_made_costs_the_trims_and_not_the_look() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    graded_clip(dir, &|_| vec![level2(NITS_100, DECOY)]);
    write_sidecar(dir, &sidecar(dir, &[(0, 47, 1.0)], 0));
    let path = with_dovi_tool(dir);
    let ffmpeg = Path::new(&path).join("ffmpeg");
    std::fs::remove_file(&ffmpeg).unwrap();
    executable(
        &ffmpeg,
        &format!(
            "#!/bin/sh\nfor last; do :; done\ncase \"$last\" in\n  \
             */tiles/*) : > \"${{last%%/tiles/*}}/trims\" ;;\nesac\nexec '{}' \"$@\"\n",
            which("ffmpeg").display()
        ),
    );
    let run = advised(dir, &path, &[]);
    let reason = "no folder could be made for them";
    assert_eq!(run.note["studio_trims"], format!("unreadable: {reason}"));
    assert_has(
        &run.stderr,
        &[&format!("The studio's trims could not be read ({reason}: ")],
    );
    assert_has(&run.prompt, &["The studio's trims could not be read"]);
}

#[test]
fn an_hdr10_title_shows_its_measured_levels_by_class_and_no_studio() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    step_clip(dir, 28, 22, &[]);
    // As in look_advisor.rs: shots 0 and 1 are dark, 2 is between (its window's median is 10
    // nits), 3 to 6 are bright.
    let scenes = [
        (0, 9, 1.0),
        (10, 18, 1.0),
        (19, 19, 1.0),
        (20, 20, 100.0),
        (21, 25, 100.0),
        (26, 26, 100.0),
        (27, 27, 100.0),
    ];
    let mut measured = sidecar(dir, &scenes, 0);
    for (scene, peak) in [100.0, 600.0, 10.0, 1000.0, 100.0, 100.0, 10000.0]
        .into_iter()
        .enumerate()
    {
        set_levels(&mut measured, scene, [0.0, 5.0, peak]);
    }
    write_sidecar(dir, &measured);
    reply(dir, &envelope(&answer()).to_string(), 0);
    let ran = "touch \"$(dirname \"$0\")/ran\"; exit 1";
    let path = broken_dovi_tool(dir, "bin", "extract-rpu", ran);
    let run = advised(dir, &path, &["--sheets-dir", "sheets"]);
    assert_has(
        &run.prompt,
        &[
            // The middle two bright peaks are 100 and 1000 nits, and of the dark ones 100 and 600.
            "- 2 dark: min 0 (0 to 0); avg 5.0 (5.0 to 5.0); peak 350 (100 to 600)\n",
            "- 1 mid: min 0 (0 to 0); avg 5.0 (5.0 to 5.0); peak 10.0 (10.0 to 10.0)\n",
            "- 4 bright: min 0 (0 to 0); avg 5.0 (5.0 to 5.0); peak 550 (100 to 10000)\n",
        ],
    );
    let rows = table(&run.prompt);
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0], "shot | min avg peak");
    assert_eq!(rows[2], "1 | 0 5.0 600");
    assert_has_none(
        &run.prompt.to_lowercase(),
        &["studio", "dolby vision title", "only keyframes"],
    );
    assert_eq!(run.note["studio_trims"], Value::Null);
    assert!(run.note.as_object().unwrap().contains_key("studio_trims"));
    assert!(!dir.join("bin/ran").exists(), "dovi_tool ran");
    assert_has_none(&run.stderr, &["studio"]);
    let row = &index(&dir.join("sheets"))[0];
    assert!(row.contains_key("peak_nits") && !row.keys().any(|name| name.starts_with("studio")));
}

#[test]
fn a_light_measurement_s_prompt_warns_of_a_missing_peak() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let warning = "Only keyframes and some more pictures of this title were measured.";
    assert_has_none(&advised(dir, &path, &[]).prompt, &[warning]);
    let mut light = sidecar(dir, &[(0, 23, 5.0)], 0);
    light["version"] = json!(10);
    light["analysis"]["sampling"] = json!("studio-keyframes-v1");
    write_sidecar(dir, &light);
    assert_has(
        &advised(dir, &path, &[]).prompt,
        &[warning, "a shot's true peak can be higher"],
    );
}

#[test]
fn a_sidecar_without_valid_level_codes_is_refused() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let good = sidecar(dir, &[(0, 11, 5.0), (12, 23, 5.0)], 0);
    let bad = [
        json!(4096),
        json!(-1),
        json!(1.5),
        json!("7"),
        json!(true),
        Value::Null,
    ];
    for key in ["min_pq_12bit", "avg_max_rgb_pq_12bit", "max_pq_12bit"] {
        let missing = {
            let mut sidecar = good.clone();
            sidecar["scenes"][1].as_object_mut().unwrap().remove(key);
            sidecar
        };
        let invalid = bad.iter().map(|value| {
            let mut sidecar = good.clone();
            sidecar["scenes"][1][key] = value.clone();
            sidecar
        });
        for sidecar in std::iter::once(missing).chain(invalid) {
            write_sidecar(dir, &sidecar);
            let output = advise(dir, &path, &[SOURCE, "--out", LOOK]);
            let context = format!("{key} {}: {}", sidecar["scenes"][1], stderr_of(&output));
            assert_eq!(status_of(&output), 2, "{context}");
            assert!(
                context.contains("has no valid minimum, average and peak for scene 1"),
                "{context}"
            );
            assert!(!dir.join(LOOK).exists() && calls(dir) == 0, "{context}");
        }
    }

    // The ends of the range are read. So is a peak below the average and the minimum: mkvdovi
    // only warns about that (`ordering_advisories` in mkvdovi/src/metadata/sidecar.rs).
    let mut edges = good.clone();
    edges["scenes"][0]["max_pq_12bit"] = json!(4095);
    edges["scenes"][1]["min_pq_12bit"] = json!(nits_to_pq_12_bit(600.0));
    edges["scenes"][1]["avg_max_rgb_pq_12bit"] = json!(nits_to_pq_12_bit(100.0));
    edges["scenes"][1]["max_pq_12bit"] = json!(nits_to_pq_12_bit(10.0));
    write_sidecar(dir, &edges);
    let run = advised(dir, &path, &[]);
    assert_eq!(
        table(&run.prompt)[1..],
        ["0 | 0 0 10000", "1 | 600 100 10.0"]
    );
}
