//! display_preview end to end (docs/DISPLAY_PREVIEW_PLAN.md). Each test encodes its own clip
//! with the ffmpeg CLI: 10-bit 4:2:0 frames written here, libx265 lossless with three B-frames
//! (the packets arrive out of presentation order and the decoder returns exactly these codes),
//! in Matroska. The manifests are built in Rust with `PlaybackManifest` from ffprobe's packet
//! list and stream description and from SHA-256 over the file, apart from the tool's own FFmpeg
//! reading. No mkvdovi, no corpus, no media in the repo; a missing ffmpeg or ffprobe fails.
//! The clip is described in `clip.rs`.

mod checks;
mod clip;

use serde_json::Value;

use crate::checks::{check_frames, check_images, check_record, check_tables, read_csv, succeed};
use crate::clip::{identity, look, Clip, FRAMES, PANELS};

const THREE_LOOKS: [&str; 14] = [
    "--source",
    "clip.mkv",
    "--reference",
    "off.json",
    "--candidate",
    "l3.json",
    "--candidate",
    "auto.json",
    "--expect-look",
    "l3",
    "--expect-look",
    "auto",
    "--panels",
    "100,600,1000",
];

fn args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    THREE_LOOKS
        .iter()
        .copied()
        .chain(extra.iter().copied())
        .collect()
}

#[test]
fn three_looks_preview_identically_in_open_mode() {
    let clip = Clip::new();
    let before = identity(&clip.path("clip.mkv"));
    let output = clip.run(&args(&["--frames", "0-15", "--out", "out"]));
    succeed(&output);
    assert!(String::from_utf8_lossy(&output.stdout)
        .contains("Open curve · L1 only; Dolby display response unknown"));
    clip.assert_no_partial("out");
    let out = clip.path("out");
    check_tables(&out, &clip.probe);
    check_frames(&out);
    check_images(&out);
    check_record(&out, &clip);
    assert_eq!(identity(&clip.path("clip.mkv")), before);

    // A second run repeats every file; run.json differs only in the command line.
    succeed(&clip.run(&args(&["--frames", "0-15", "--out", "again"])));
    let again = clip.path("again");
    let mut first: Value =
        serde_json::from_slice(&std::fs::read(out.join("run.json")).unwrap()).unwrap();
    let mut second: Value =
        serde_json::from_slice(&std::fs::read(again.join("run.json")).unwrap()).unwrap();
    first["command"]["argv"] = Value::Null;
    second["command"]["argv"] = Value::Null;
    assert_eq!(first, second);
    for file in first["outputs"].as_object().unwrap().keys() {
        assert_eq!(
            std::fs::read(out.join(file)).unwrap(),
            std::fs::read(again.join(file)).unwrap(),
            "{file}"
        );
    }
}

#[test]
fn a_selection_with_a_gap_resets_the_steps_and_stops_decoding_early() {
    let clip = Clip::new();
    succeed(&clip.run(&args(&[
        "--frames",
        "2-3,5-7",
        "--samples",
        "6",
        "--out",
        "out",
    ])));
    let out = clip.path("out");
    let map = read_csv(&out.join("frame_map.csv"));
    let selected: Vec<usize> = (0..FRAMES)
        .filter(|&stream| map[stream]["selected"] == "1")
        .collect();
    assert_eq!(selected, [2, 3, 5, 6, 7]);
    let samples: Vec<usize> = (0..FRAMES)
        .filter(|&stream| map[stream]["sample"] == "1")
        .collect();
    assert_eq!(samples, [6]);
    let rows = read_csv(&out.join("frames.csv"));
    assert_eq!(rows.len(), 5 * 3 * PANELS.len());
    let boundaries: Vec<(String, String)> = rows
        .iter()
        .filter(|row| row["variant"] == "candidate-1" && row["panel_nits"] == "600")
        .map(|row| (row["stream_frame"].clone(), row["boundary"].clone()))
        .collect();
    let want = [
        ("2", "first"),
        ("3", "continues"),
        ("5", "gap"),
        ("6", "cut"),
        ("7", "continues"),
    ];
    assert_eq!(
        boundaries,
        want.map(|(frame, boundary)| (frame.to_owned(), boundary.to_owned()))
    );
    let record: Value =
        serde_json::from_slice(&std::fs::read(out.join("run.json")).unwrap()).unwrap();
    // Decoding stops after stream frame 7, the last selected one.
    assert_eq!(record["stream"]["decoded_through"], 8);
    assert_eq!(record["command"]["frames"], "2-3,5-7");
    assert!(out.join("sheets/p100/s000006.png").exists());
    assert!(!out.join("sheets/p100/s000002.png").exists());
}

/// Fails with a message containing `expected` and leaves nothing that looks like a report.
fn refuse(clip: &Clip, args: &[&str], expected: &str) {
    let output = clip.run(args);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{args:?} succeeded");
    assert!(stderr.contains(expected), "{args:?}: {stderr}");
    clip.assert_no_output("out");
}

#[test]
fn refusals_leave_no_report() {
    let clip = Clip::new();
    let frames = ["--frames", "0-15", "--out", "out"];
    for mode in ["proxy", "both"] {
        refuse(
            &clip,
            &args(&[&frames[..], &["--mode", mode]].concat()),
            "is not implemented yet",
        );
    }
    // The look guard runs before the source is read: the source here does not exist.
    let mut swapped = args(&frames);
    swapped[1] = "missing.mkv";
    swapped[9] = "auto";
    swapped[11] = "l3";
    refuse(
        &clip,
        &swapped,
        "carries look 'l3', not the expected 'auto'",
    );
    refuse(
        &clip,
        &args(&["--frames", "0-16", "--out", "out"]),
        "the stream has 16 pictures",
    );

    // A changed source: one byte of the copy differs.
    let mut bytes = std::fs::read(clip.path("clip.mkv")).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(clip.path("stale.mkv"), &bytes).unwrap();
    let mut stale = args(&frames);
    stale[1] = "stale.mkv";
    refuse(&clip, &stale, "is not the file the manifests describe");

    // A manifest of another file among the candidates.
    let mut other = clip.manifest(Some(look("auto", true)));
    other.source = identity(&clip.path("stale.mkv"));
    clip.write("other.json", &other);
    let mut mixed = args(&frames);
    mixed[7] = "other.json";
    refuse(&clip, &mixed, "differs from the reference");

    // Every manifest with one timestamp moved by a millisecond: the packets do not match.
    for (name, look) in [
        ("off", None),
        ("l3", Some(look("l3", false))),
        ("auto", Some(look("auto", true))),
    ] {
        let mut shifted = clip.manifest(look);
        shifted.aus.pts[1] += 1;
        clip.write(&format!("shifted-{name}.json"), &shifted);
    }
    let shifted = [
        "--reference",
        "shifted-off.json",
        "--candidate",
        "shifted-l3.json",
        "--candidate",
        "shifted-auto.json",
    ];
    let mut moved = args(&frames);
    moved[2..8].copy_from_slice(&shifted);
    refuse(&clip, &moved, "AU matcher, reason 1");

    // Manifests of a longer file: the clip ends before the AU table does.
    for (name, look) in [
        ("off", None),
        ("l3", Some(look("l3", false))),
        ("auto", Some(look("auto", true))),
    ] {
        let mut longer = clip.manifest(look);
        longer.aus.pts.push(1000);
        longer.aus.size.push(100);
        longer.coverage[0].end += 1;
        clip.write(&format!("longer-{name}.json"), &longer);
    }
    let longer = [
        "--reference",
        "longer-off.json",
        "--candidate",
        "longer-l3.json",
        "--candidate",
        "longer-auto.json",
    ];
    let mut truncated = args(&frames);
    truncated[2..8].copy_from_slice(&longer);
    refuse(&clip, &truncated, "the file is truncated");

    // An existing --out stays as it was.
    std::fs::create_dir(clip.path("out")).unwrap();
    std::fs::write(clip.path("out/keep"), "owner's").unwrap();
    let output = clip.run(&args(&frames));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("exists; choose a new directory"));
    assert_eq!(
        std::fs::read_to_string(clip.path("out/keep")).unwrap(),
        "owner's"
    );
}
