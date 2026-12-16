//! The checks of the experimental trim preview (`--mode proxy|both`) and the blind export. The
//! expected values are worked by hand from the clip (`clip.rs`): the L1 + L3 each look gives the
//! curve, the L8 each panel takes, and the grey fade of shot 2 traced through the curve (the
//! validated `curves::Mapping` of the hand-made L1 + L3) and proxy-v1's tone step written out
//! here with auto's 100-nit power 1853: gamma = 390 / 3901, so the exponent is 3901 / 4291.

use std::collections::HashMap;
use std::path::Path;

use display_sim::curves::{Curve, Display, Mapping, Metadata};
use display_sim::preview::image::{DIFF_ZERO, GAP};
use serde_json::{json, Value};

use crate::checks::{check_hashes, read_csv, read_png, shot_of};
use crate::clip::{halves, FRAMES, HEIGHT, PANELS, SAMPLES, WIDTH, WRITTEN};

/// Written L1 + L3 (min, avg, max) of the `l3` and `auto` looks, by shot.
pub const PROXY_L1: [(i32, i32, i32); 3] = [(690, 2076, 3697), (0, 1145, 2021), (12, 1500, 3100)];
pub const LOOKS: [&str; 3] = ["off", "l3", "auto"];
pub const VARIANTS: [&str; 3] = ["reference", "candidate-1", "candidate-2"];
const BLACK: f64 = 0.005;

/// The curve's L1 (min, avg, max) of one look's shot in the trim preview.
pub fn proxy_l1(look: &str, shot: usize) -> (i32, i32, i32) {
    if look == "off" {
        let (min, avg, max) = WRITTEN[shot];
        (i32::from(min), i32::from(avg), i32::from(max))
    } else {
        PROXY_L1[shot]
    }
}

/// The L8 (index, power, saturation gain) a look applies on a panel.
pub fn l8(look: &str, panel: &str) -> Option<(u8, u16, u16)> {
    match (look, panel) {
        ("auto", "100") => Some((1, 1853, 2171)),
        ("auto", "600") => Some((27, 2048, 2171)),
        _ => None,
    }
}

fn value(row: &HashMap<String, String>, column: &str) -> f64 {
    row[column]
        .parse()
        .unwrap_or_else(|_| panic!("{column}: '{}'", row[column]))
}

fn all_zero(row: &HashMap<String, String>, prefix: &str, what: &str) {
    for stat in ["mean", "p01", "p50", "p99", "peak", "chroma_mean"] {
        let column = format!("{prefix}_delta_{stat}_nits");
        assert_eq!(row[&column], "0", "{what}: {column}");
    }
}

/// The trim preview's displayed luminance of a uniform grey of 10-bit luma `code` on a panel.
fn grey_by_hand(code: u16, look: &str, shot: usize, panel: f64) -> f64 {
    let (_, avg, max) = proxy_l1(look, shot);
    let display = Display {
        source_black_nits: BLACK,
        panel_black_nits: BLACK,
        panel_peak_nits: panel,
    };
    let metadata = Metadata {
        max_code: f64::from(max),
        avg_code: f64::from(avg),
    };
    let mapping = Mapping::new(Curve::Spline, &display, &metadata).unwrap();
    let l3_stage = mapping.displayed_nits((f64::from(code) - 64.0) / 876.0);
    match l8(look, &format!("{panel}")) {
        Some((_, 1853, _)) => {
            let x = (l3_stage - BLACK) / (panel - BLACK);
            BLACK + x.powf(3901.0 / 4291.0) * (panel - BLACK)
        }
        // Saturation alone leaves a grey alone; no L8 leaves the L3 stage.
        _ => l3_stage,
    }
}

/// frames.csv's trim-preview rows: the curve input, the L8 per panel, the L3 and L8 effects and
/// the grey fade by hand.
pub fn check_proxy_frames(out: &Path, modes: usize) {
    let rows = read_csv(&out.join("frames.csv"));
    assert_eq!(rows.len(), FRAMES * 3 * PANELS.len() * modes);
    let proxy: Vec<_> = rows.iter().filter(|row| row["mode"] == "proxy").collect();
    assert_eq!(proxy.len(), FRAMES * 3 * PANELS.len());
    for row in proxy {
        let stream: u64 = row["stream_frame"].parse().unwrap();
        let shot = shot_of(stream);
        let (look, panel) = (row["look"].as_str(), row["panel_nits"].as_str());
        let what = format!("stream frame {stream} {look} at {panel} nits");
        let (_, avg, max) = proxy_l1(look, shot);
        assert_eq!(row["curve_l1_max"], max.to_string(), "{what}");
        assert_eq!(row["curve_l1_avg"], avg.to_string(), "{what}");
        let (_, written_avg, written_max) = WRITTEN[shot];
        assert_eq!(row["l1_max_written"], written_max.to_string());
        assert_eq!(row["l1_avg_written"], written_avg.to_string());
        match l8(look, panel) {
            Some((index, power, saturation)) => {
                assert_eq!(row["l8_label"], format!("L8 index {index}"), "{what}");
                assert_eq!(row["l8_index"], index.to_string());
                assert_eq!(row["l8_power"], power.to_string());
                assert_eq!(row["l8_saturation_gain"], saturation.to_string());
            }
            None => {
                assert_eq!(row["l8_label"], "no matching L8", "{what}");
                for column in ["l8_index", "l8_power", "l8_saturation_gain", "proxy_gamma"] {
                    assert_eq!(row[column], "", "{what}: {column}");
                }
                all_zero(row, "l8", &what);
            }
        }
        if (look, panel) == ("auto", "600") {
            // Saturation keeps luminance exactly and moves chroma only where there is colour.
            for stat in ["mean", "p01", "p50", "p99", "peak"] {
                assert_eq!(row[&format!("l8_delta_{stat}_nits")], "0", "{what}");
            }
            let chroma = value(row, "l8_delta_chroma_mean_nits");
            if shot == 2 {
                assert_eq!(chroma, 0.0, "{what}");
            } else {
                assert!(chroma > 0.0, "{what}: {chroma}");
            }
            assert_eq!(row["proxy_x_min"], "", "{what}: no tone step");
        }
        if (look, panel) == ("auto", "100") {
            assert!(value(row, "l8_delta_mean_nits") > 0.0, "{what}: the lift");
            assert!(value(row, "proxy_x_min") >= 0.0 && value(row, "proxy_x_max") <= 1.0);
        }
        // L3 min alone (shot 0), no L3 (off) and two no-op curves (shot 1 above 100 nits)
        // change nothing; L3 max +300 on the fade compresses it at every panel.
        if look == "off" || shot == 0 || (shot == 1 && panel != "100") {
            all_zero(row, "l3", &what);
        }
        if look != "off" && shot == 2 {
            assert!(value(row, "l3_delta_mean_nits") < 0.0, "{what}");
        }
        if stream >= 10 {
            let grey = halves(stream as usize)[0].0;
            let want = grey_by_hand(grey, look, shot, panel.parse().unwrap());
            for column in ["mean_nits", "p50_nits", "peak_nits"] {
                let got = value(row, column);
                assert!(
                    (got / want - 1.0).abs() <= 1e-5,
                    "{what}: {column} {got} against {want}"
                );
            }
        }
    }
}

/// shots.csv: the curve's input change per shot and look.
pub fn check_proxy_tables(out: &Path) {
    let shots = read_csv(&out.join("shots.csv"));
    assert_eq!(shots.len(), 9);
    for row in &shots {
        let shot: usize = row["shot"].parse().unwrap();
        let look = row["look"].as_str();
        let (min, avg, max) = proxy_l1(look, shot);
        assert_eq!(
            [
                &row["proxy_l1_min"],
                &row["proxy_l1_avg"],
                &row["proxy_l1_max"]
            ],
            [min, avg, max].map(|code| code.to_string()).each_ref(),
            "shot {shot} {look}"
        );
        let l8 = if look == "auto" {
            "100: L8 index 1 power 1853 saturation_gain 2171; 600: L8 index 27 power 2048 \
             saturation_gain 2171; 1000: no matching L8"
        } else {
            "100: no matching L8; 600: no matching L8; 1000: no matching L8"
        };
        assert_eq!(row["proxy_l8"], l8);
        assert_eq!(row["proxy_status"], "ok");
        assert!(row["trims_applied"].contains("proxy-v1"));
    }
}

fn tile(png: &crate::checks::Png, index: usize) -> Vec<[u16; 3]> {
    (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x + index * (WIDTH + GAP), y)))
        .map(|(x, y)| png.pixel(x, y))
        .collect()
}

/// The trim preview's images: target frames per look, and the effect images where the L8 has
/// nothing to change.
pub fn check_proxy_images(out: &Path) {
    let read = |path: String| std::fs::read(out.join(path)).unwrap();
    for sample in SAMPLES {
        let name = format!("s{sample:06}.png");
        for panel in PANELS {
            let target = |variant: &str| read(format!("proxy/frames/p{panel}/{variant}/{name}"));
            let png = read_png(&out.join(format!("proxy/frames/p{panel}/reference/{name}")));
            assert_eq!((png.depth, png.cicp), (16, Some([9, 16, 0, 1])));
            // auto and l3 share their L3, so only the L8 can part them: never at 1000 nits.
            if panel == "1000" {
                assert_eq!(target("candidate-2"), target("candidate-1"), "{name}");
            }
            if panel == "100" {
                assert_ne!(target("candidate-2"), target("candidate-1"), "{name}");
            }
            // Shot 0's L3 moves L1 min only: off and l3 are the same pictures.
            if sample == 2 {
                assert_eq!(target("candidate-1"), target("reference"), "{name}");
            }
            for kind in ["sheets", "diffs", "l3", "l8"] {
                assert!(out.join(format!("proxy/{kind}/p{panel}/{name}")).exists());
            }
            let l8_effect = read_png(&out.join(format!("proxy/l8/p{panel}/{name}")));
            assert_eq!(l8_effect.width, 3 * WIDTH + 2 * GAP);
            let zero = vec![DIFF_ZERO.map(u16::from); WIDTH * HEIGHT];
            assert_eq!(tile(&l8_effect, 0), zero, "off has no L8");
            assert_eq!(tile(&l8_effect, 1), zero, "l3 has no L8");
            // The grey fade: saturation leaves it, the 100-nit gamma lifts it.
            if sample == 12 {
                if panel == "100" {
                    assert_ne!(tile(&l8_effect, 2), zero);
                } else {
                    assert_eq!(tile(&l8_effect, 2), zero, "{panel} nits");
                }
            }
            let l3_effect = read_png(&out.join(format!("proxy/l3/p{panel}/{name}")));
            assert_eq!(tile(&l3_effect, 0), zero, "off has no L3");
        }
    }
}

/// run.json of a trim-preview run.
pub fn check_proxy_record(out: &Path, mode: &str, model: &str) -> Value {
    let record: Value =
        serde_json::from_slice(&std::fs::read(out.join("run.json")).unwrap()).unwrap();
    assert_eq!(record["mode"], mode);
    assert_eq!(record["command"]["mode"], mode);
    assert_eq!(record["model"], model);
    assert_eq!(record["caveat"], "Dolby display response unknown");
    let proxy = &record["proxy"];
    assert_eq!(proxy["formula"], "proxy-v1");
    assert_eq!(proxy["label"], "Experimental trim preview");
    assert!(proxy["status"]
        .as_str()
        .unwrap()
        .contains("not Dolby behaviour"));
    assert_eq!(proxy["operation_order"].as_array().unwrap().len(), 7);
    assert_eq!(
        proxy["l8_targets"],
        json!([
            {"target_display_index": 1, "panel_nits": 100.0},
            {"target_display_index": 27, "panel_nits": 600.0},
        ])
    );
    for (shot, entry) in record["shots"].as_array().unwrap().iter().enumerate() {
        for (variant, look) in entry["variants"].as_array().unwrap().iter().zip(LOOKS) {
            let trim = &variant["proxy"];
            let (min, avg, max) = proxy_l1(look, shot);
            assert_eq!(
                trim["proxy_l1"],
                json!({"min": min, "avg": avg, "max": max})
            );
            let (_, written_avg, written_max) = WRITTEN[shot];
            assert_eq!(
                trim["input_change"],
                json!({
                    "l1_avg_codes": avg - i32::from(written_avg),
                    "l1_max_codes": max - i32::from(written_max),
                })
            );
            assert_eq!(trim["panels"][2]["label"], "no matching L8");
            assert_eq!(trim["rendered"], true);
            let ignored = trim["ignored"].to_string();
            if look == "auto" {
                assert_eq!(trim["panels"][0]["label"], "L8 index 1");
                assert!(ignored.contains("L2 target 2081 (saturation_gain 2171)"));
            }
            if look != "off" {
                assert!(ignored.contains("(reported, not applied)"));
            }
        }
    }
    check_hashes(out, &record);
    record
}

/// The blind export: the key maps each letter to its variant, the viewer holds that variant's
/// trim preview, and nothing in the viewer names a look.
pub fn check_blind(out: &Path, seed: u64) -> Value {
    let key: Value =
        serde_json::from_slice(&std::fs::read(out.join("blind/key.json")).unwrap()).unwrap();
    assert_eq!(key["format"], "hdr-analyze.display-preview-blind-key");
    assert_eq!(
        (key["version"].as_u64(), key["seed"].as_u64()),
        (Some(1), Some(seed))
    );
    let letters = key["letters"].as_array().unwrap();
    let mut variants: Vec<&str> = Vec::new();
    for (k, entry) in letters.iter().enumerate() {
        let letter = char::from(b'A' + k as u8).to_string();
        assert_eq!(entry["letter"], letter.as_str());
        let variant = entry["variant"].as_str().unwrap();
        let index = VARIANTS.iter().position(|&name| name == variant).unwrap();
        assert_eq!(entry["look"], LOOKS[index]);
        variants.push(variant);
    }
    let mut sorted = variants.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, ["candidate-1", "candidate-2", "reference"]);
    let viewer = out.join("blind/viewer");
    for sample in SAMPLES {
        let name = format!("s{sample:06}.png");
        for panel in PANELS {
            let identified = read_png(&out.join(format!("proxy/sheets/p{panel}/{name}")));
            let blind = read_png(&viewer.join(format!("sheets/p{panel}/{name}")));
            assert!(blind.srgb && blind.depth == 8);
            for (k, variant) in variants.iter().enumerate() {
                let index = VARIANTS.iter().position(|name| name == variant).unwrap();
                assert_eq!(tile(&blind, k), tile(&identified, index), "{name} {panel}");
                let letter = char::from(b'A' + k as u8);
                assert_eq!(
                    std::fs::read(viewer.join(format!("frames/p{panel}/{letter}/{name}"))).unwrap(),
                    std::fs::read(out.join(format!("proxy/frames/p{panel}/{variant}/{name}")))
                        .unwrap()
                );
            }
        }
    }
    // Nothing inside the viewer names a variant, a look or a manifest.
    let mut pending = vec![viewer.clone()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(&viewer).unwrap().to_string_lossy();
            for word in ["reference", "candidate", "auto", "off", "l3", ".json"] {
                assert!(!relative.contains(word), "{relative}");
            }
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext != "png") {
                let text = std::fs::read_to_string(&path).unwrap();
                for word in ["reference", "candidate", "auto", "off.json", "l3.json"] {
                    assert!(!text.contains(word), "{relative} names '{word}'");
                }
            }
        }
    }
    let page = std::fs::read_to_string(viewer.join("index.html")).unwrap();
    for text in [
        "Experimental trim preview",
        "Dolby display response unknown",
        "proxy-v1",
        "not Dolby behaviour",
        "no matching L8",
        "responses.csv",
        "../key.json",
        "sheets/p100/s000002.png",
        "frames/p1000/C/s000012.png",
    ] {
        assert!(page.contains(text), "the viewer lacks {text}");
    }
    assert!(!page.contains("<script") && !page.contains("http"));
    let responses = read_csv(&viewer.join("responses.csv"));
    assert_eq!(responses.len(), SAMPLES.len() * PANELS.len());
    for (row, (sample, panel)) in responses.iter().zip(
        SAMPLES
            .iter()
            .flat_map(|&sample| PANELS.map(|panel| (sample, panel))),
    ) {
        assert_eq!(row["stream_frame"], sample.to_string());
        assert_eq!(row["panel_nits"], panel);
        for column in [
            "preferred",
            "ties",
            "timestamp",
            "region",
            "observed_difference",
            "confidence",
        ] {
            assert_eq!(row[column], "", "{column}");
        }
    }
    key
}
