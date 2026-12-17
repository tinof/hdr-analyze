//! display_preview end to end (docs/DISPLAY_PREVIEW_PLAN.md). Each test encodes its own clip
//! with the ffmpeg CLI: 10-bit 4:2:0 frames written here, libx265 lossless with three B-frames
//! (the packets arrive out of presentation order and the decoder returns exactly these codes),
//! in Matroska. The manifests are built in Rust with `PlaybackManifest` from ffprobe's packet
//! list and stream description and from SHA-256 over the file, apart from the tool's own FFmpeg
//! reading. No mkvdovi, no corpus, no media in the repo; a missing ffmpeg or ffprobe fails.
//! The clip is described in `clip.rs`; the trim preview's and blind export's checks are in
//! `trims.rs`.

mod checks;
mod clip;
mod trims;

use dovi_rpu_builder::L3Offsets;
use serde_json::Value;

use crate::checks::{check_frames, check_images, check_record, check_tables, read_csv, succeed};
use crate::clip::{identity, look, Clip, FRAMES, PANELS};
use crate::trims::{
    check_blind, check_proxy_frames, check_proxy_images, check_proxy_record, check_proxy_tables,
};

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
    // A blind open comparison has nothing to rank; a seed needs --blind.
    refuse(
        &clip,
        &args(&[&frames[..], &["--blind"]].concat()),
        "--blind needs --mode proxy or both",
    );
    refuse(
        &clip,
        &args(&[&frames[..], &["--mode", "proxy", "--blind-seed", "3"]].concat()),
        "--blind",
    );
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

    // Dolby Vision RPUs (HEVC type 62) without a configuration record: the manifests
    // describe the file, but it is not plain HDR10. The check runs on the first packet.
    let dv = Clip::with_type_62_units();
    refuse(
        &dv,
        &args(&["--frames", "0", "--mode", "both", "--out", "out"]),
        "HEVC type 62 (possible Dolby Vision RPU): use the original HDR10 source",
    );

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

#[test]
fn both_mode_puts_the_trim_preview_beside_an_unchanged_open_control() {
    let clip = Clip::new();
    succeed(&clip.run(&args(&["--frames", "0-15", "--out", "open"])));
    let output = clip.run(&args(&[
        "--frames", "0-15", "--mode", "both", "--out", "both",
    ]));
    succeed(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains(
        "Open curve · L1 only; Experimental trim preview; Dolby display response unknown"
    ));
    clip.assert_no_partial("both");
    let (open, both) = (clip.path("open"), clip.path("both"));
    // The open control is the open run's, row for row and byte for byte.
    let open_rows = read_csv(&open.join("frames.csv"));
    let both_open: Vec<_> = read_csv(&both.join("frames.csv"))
        .into_iter()
        .filter(|row| row["mode"] == "open")
        .collect();
    assert_eq!(both_open, open_rows);
    let record: Value =
        serde_json::from_slice(&std::fs::read(open.join("run.json")).unwrap()).unwrap();
    for file in record["outputs"].as_object().unwrap().keys() {
        if [
            "frames/",
            "sheets/",
            "diffs/",
            "legend.png",
            "frame_map.csv",
        ]
        .iter()
        .any(|prefix| file.starts_with(prefix))
        {
            assert_eq!(
                std::fs::read(open.join(file)).unwrap(),
                std::fs::read(both.join(file)).unwrap(),
                "{file}"
            );
        }
    }
    check_proxy_frames(&both, 2);
    check_proxy_tables(&both);
    check_proxy_images(&both);
    let record = check_proxy_record(
        &both,
        "both",
        "Open curve · L1 only; Experimental trim preview",
    );
    assert!(record["blind"].is_null());
    let page = std::fs::read_to_string(both.join("index.html")).unwrap();
    for text in [
        "Open curve · L1 only",
        "Experimental trim preview",
        "Dolby display response unknown",
        "no matching L8",
        "proxy-v1",
        "sheets/p600/s000007.png",
        "proxy/sheets/p600/s000007.png",
        "proxy/l3/p1000/s000012.png",
        "proxy/l8/p100/s000002.png",
    ] {
        assert!(page.contains(text), "index.html lacks {text}");
    }
    assert!(!page.contains("<script") && !page.contains("http"));
}

#[test]
fn proxy_mode_writes_a_repeatable_blind_viewer() {
    let clip = Clip::new();
    let blind = |out: &'static str| {
        args(&[
            "--frames",
            "0-15",
            "--mode",
            "proxy",
            "--blind",
            "--blind-seed",
            "7",
            "--out",
            out,
        ])
    };
    let output = clip.run(&blind("out"));
    succeed(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Experimental trim preview; Dolby display response unknown"));
    assert!(stdout.contains("blind viewer"), "{stdout}");
    let out = clip.path("out");
    check_proxy_frames(&out, 1);
    check_proxy_tables(&out);
    check_proxy_images(&out);
    let record = check_proxy_record(&out, "proxy", "Experimental trim preview");
    assert_eq!(record["blind"]["seed"], 7);
    assert_eq!(record["command"]["blind_seed"], 7);
    // Proxy mode renders no open-control images.
    for dir in ["sheets", "diffs", "frames/p100"] {
        assert!(!out.join(dir).exists(), "{dir}");
    }
    let key = check_blind(&out, 7);
    // The same seed repeats the key and every file of the viewer.
    succeed(&clip.run(&blind("again")));
    let again = clip.path("again");
    let key_again: Value =
        serde_json::from_slice(&std::fs::read(again.join("blind/key.json")).unwrap()).unwrap();
    assert_eq!(key_again, key);
    let outputs = record["outputs"].as_object().unwrap();
    let viewer: Vec<&String> = outputs
        .keys()
        .filter(|file| file.starts_with("blind/viewer/"))
        .collect();
    assert!(viewer.len() > 20, "{viewer:?}");
    for file in viewer {
        assert_eq!(
            std::fs::read(out.join(file)).unwrap(),
            std::fs::read(again.join(file)).unwrap(),
            "{file}"
        );
    }
}

#[test]
fn the_trim_preview_refuses_what_proxy_v1_cannot_render() {
    let clip = Clip::new();
    // An applied L8 with a non-neutral slope: refused before decoding, in proxy and both mode.
    let mut sloped = look("auto", true);
    for trims in &mut sloped.shots {
        trims.l8[0].trim_slope = 2100;
    }
    clip.write("sloped.json", &clip.manifest(Some(sloped)));
    let mut sloped_args = args(&["--frames", "0-15", "--out", "out"]);
    sloped_args[7] = "sloped.json";
    for mode in ["proxy", "both"] {
        refuse(
            &clip,
            &[&sloped_args[..], &["--mode", mode]].concat(),
            "L8 index 1 has a non-neutral slope",
        );
    }
    // Shot 0's L1 max 3697 + L3 max 500 is 4197: refused when the run selects shot 0.
    let mut lifted = look("l3", false);
    lifted.shots[0].l3 = Some(L3Offsets::from_signed(678, 0, 500).unwrap());
    clip.write("lifted.json", &clip.manifest(Some(lifted)));
    let mut lifted_args = args(&["--mode", "proxy"]);
    lifted_args[5] = "lifted.json";
    refuse(
        &clip,
        &[&lifted_args[..], &["--frames", "0-15", "--out", "out"]].concat(),
        "L1 max + L3 max is 4197",
    );

    // The open control renders the sloped look; without the 100-nit panel the trim preview
    // lists the trim as ignored.
    succeed(&clip.run(&sloped_args));
    let mut no_100 = [&sloped_args[..], &["--mode", "proxy"]].concat();
    no_100[13] = "600,1000";
    no_100[17] = "no-100";
    succeed(&clip.run(&no_100));
    let record: Value =
        serde_json::from_slice(&std::fs::read(clip.path("no-100/run.json")).unwrap()).unwrap();
    let auto = &record["shots"][0]["variants"][2]["proxy"];
    assert!(auto["problem"].is_null());
    assert!(auto["ignored"]
        .to_string()
        .contains("L8 index 1 (slope 2100 power 1853 saturation_gain 2171)"));
    // Without shot 0 in the selection the lifted look renders, and shot 0 is reported.
    succeed(&clip.run(&[&lifted_args[..], &["--frames", "6-15", "--out", "later"]].concat()));
    let shots = read_csv(&clip.path("later/shots.csv"));
    assert!(shots[1]["proxy_status"]
        .starts_with("not renderable (not selected): L1 max + L3 max is 4197"));
    assert_eq!(shots[4]["proxy_status"], "ok");
    let record: Value =
        serde_json::from_slice(&std::fs::read(clip.path("later/run.json")).unwrap()).unwrap();
    assert_eq!(
        record["shots"][0]["variants"][1]["proxy"]["rendered"],
        false
    );
    assert_eq!(record["shots"][1]["variants"][1]["proxy"]["rendered"], true);
}
