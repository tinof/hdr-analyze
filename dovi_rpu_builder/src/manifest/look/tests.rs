use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::super::tests::{p81_manifest, refused_from};
use super::super::{L1Policy, PlaybackManifest};
use super::ManifestLook;
use crate::builder::RpuBuilder;
use crate::params::{nits_to_pq_code, CmMetadata};
use crate::trims::{L2Trim, L3Offsets, L8Trim, ShotTrims};

const DIGEST: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn pq(nits: u32) -> u16 {
    nits_to_pq_code(nits) as u16
}

/// One shot of a look shaped as mkvdovi's `auto` writes it: an L3, L8 at the 100-nit (index 1)
/// and 600-nit (index 27) targets, and L2 at their peaks.
fn graded_shot(l3: [i16; 3], power_100: u16, saturation_600: u16, ms_weight_100: i16) -> ShotTrims {
    ShotTrims {
        l3: Some(L3Offsets::from_signed(l3[0], l3[1], l3[2]).unwrap()),
        l8: vec![
            L8Trim {
                trim_power: power_100,
                trim_saturation_gain: 2171,
                ..L8Trim::neutral(1)
            },
            L8Trim {
                trim_saturation_gain: saturation_600,
                ..L8Trim::neutral(27)
            },
        ],
        l2: vec![
            L2Trim {
                trim_saturation_gain: 2171,
                ms_weight: ms_weight_100,
                ..L2Trim::neutral(pq(100))
            },
            L2Trim {
                trim_saturation_gain: saturation_600,
                ..L2Trim::neutral(pq(600))
            },
        ],
    }
}

/// A look for the fixture's two shots, with both ends of the L3 range and an L2 `ms_weight` of -1.
fn graded() -> ManifestLook {
    ManifestLook {
        name: "auto".into(),
        shots: vec![
            graded_shot([-12, 340, -1041], 1745, 2130, -1),
            graded_shot([0, -2048, 2047], 1860, 2171, 2048),
        ],
    }
}

fn with_look(look: ManifestLook) -> PlaybackManifest {
    let mut manifest = p81_manifest();
    manifest.look = Some(look);
    manifest
}

/// A look of the same L2 trim on every shot, which the builder also writes under CM v2.9.
fn l2_only() -> ManifestLook {
    let trims = ShotTrims {
        l2: vec![L2Trim {
            trim_saturation_gain: 2171,
            ..L2Trim::neutral(pq(100))
        }],
        ..ShotTrims::default()
    };
    ManifestLook {
        name: "file:0123456789ab".into(),
        shots: vec![trims.clone(), trims],
    }
}

#[test]
fn a_look_round_trips_with_signed_l3_and_a_column_per_trim_field() {
    let manifest = with_look(graded());
    let json = manifest.to_json().unwrap();
    let neutral = json!([2048, 2048]);
    assert_eq!(
        json["look"],
        json!({
            "name": "auto",
            "shots": {
                "l3": {"min": [-12, 0], "avg": [340, -2048], "max": [-1041, 2047]},
                "l8": [
                    {"target_display_index": 1, "slope": neutral, "offset": neutral,
                     "power": [1745, 1860], "chroma_weight": neutral,
                     "saturation_gain": [2171, 2171], "ms_weight": neutral},
                    {"target_display_index": 27, "slope": neutral, "offset": neutral,
                     "power": neutral, "chroma_weight": neutral,
                     "saturation_gain": [2130, 2171], "ms_weight": neutral},
                ],
                "l2": [
                    {"target_max_pq": pq(100), "slope": neutral, "offset": neutral,
                     "power": neutral, "chroma_weight": neutral,
                     "saturation_gain": [2171, 2171], "ms_weight": [-1, 2048]},
                    {"target_max_pq": pq(600), "slope": neutral, "offset": neutral,
                     "power": neutral, "chroma_weight": neutral,
                     "saturation_gain": [2130, 2171], "ms_weight": neutral},
                ],
            },
        })
    );
    let parsed = PlaybackManifest::parse(&serde_json::to_string(&json).unwrap()).unwrap();
    assert_eq!(parsed, manifest);

    // Each shot renders with its own trims, which change its RPU.
    let builder = RpuBuilder::new(&parsed.rpu).unwrap();
    for (index, shot) in parsed.shots.iter().enumerate() {
        let trims = parsed.shot_trims(index).unwrap();
        assert_eq!(trims, &graded().shots[index]);
        let with = builder.shot_with_trims(shot.l1, trims).unwrap().write(true);
        let plain = builder.shot(shot.l1).unwrap().write(true);
        assert_ne!(with.unwrap(), plain.unwrap(), "shot {index}");
    }
    assert_eq!(parsed.shot_trims(2), None);
}

/// The reader the NuvioTV fork pins (0.8.0) reads named keys only and ignores the rest of version
/// 1. The look adds its own key and changes no other, so that reader sees the manifest it saw
/// before and writes the same L1-only RPUs.
#[test]
fn a_manifest_without_a_look_is_written_as_before_and_the_look_adds_only_its_key() {
    let plain = p81_manifest().to_json().unwrap();
    let keys: BTreeSet<&str> = plain
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let before: BTreeSet<&str> = [
        "format",
        "version",
        "producer",
        "source",
        "track",
        "aus",
        "leading_skipped",
        "analysis",
        "rpu",
        "l1_policy",
        "shots",
        "coverage",
    ]
    .into();
    assert_eq!(keys, before);

    let mut with = with_look(graded()).to_json().unwrap();
    assert!(with.as_object_mut().unwrap().remove("look").is_some());
    assert_eq!(
        serde_json::to_string(&with).unwrap(),
        serde_json::to_string(&plain).unwrap()
    );
    assert_eq!(PlaybackManifest::from_value(&with).unwrap(), p81_manifest());
}

#[test]
fn shot_trims_are_empty_without_a_look_and_never_panic() {
    let plain = p81_manifest();
    assert_eq!(plain.shot_trims(0), Some(&ShotTrims::default()));
    assert_eq!(plain.shot_trims(1), Some(&ShotTrims::default()));
    assert_eq!(plain.shot_trims(2), None);
    assert_eq!(plain.shot_trims(usize::MAX), None);

    // A look built by hand with a shot missing: no panic, and validate refuses it.
    let mut short = with_look(graded());
    short.look.as_mut().unwrap().shots.pop();
    assert_eq!(short.shot_trims(1), None);
    let error = short.validate().unwrap_err().to_string();
    assert!(
        error.contains("the look has 1 shots, the manifest 2"),
        "{error}"
    );
}

#[test]
fn every_column_has_one_entry_per_shot() {
    let json = with_look(graded()).to_json().unwrap();
    refused_from(
        json.clone(),
        |json| {
            json["look"]["shots"]["l3"]["avg"]
                .as_array_mut()
                .unwrap()
                .pop();
        },
        "look.shots.l3.avg has 1 entries for 2 shots",
    );
    refused_from(
        json.clone(),
        |json| {
            let power = json["look"]["shots"]["l8"][1]["power"]
                .as_array_mut()
                .unwrap();
            power.push(json!(2048));
        },
        "look.shots.l8[1].power has 3 entries for 2 shots",
    );
    refused_from(
        json,
        |json| json["look"]["shots"]["l2"][0]["ms_weight"] = json!([2048]),
        "look.shots.l2[0].ms_weight has 1 entries for 2 shots",
    );
}

#[test]
fn a_look_needs_measured_l1_and_a_cm_v40_rpu() {
    // An imported RPU.bin carries no look.
    let json = with_look(graded()).to_json().unwrap();
    refused_from(
        json,
        |json| {
            json["l1_policy"] = json!("rpu-bin");
            json["producer"]["sidecar_version"] = Value::Null;
            json["producer"]["sidecar_sha256"] = Value::Null;
            json["producer"]["rpu_bin_sha256"] = json!(DIGEST);
        },
        "a look needs l1_policy measured",
    );
    let mut imported = with_look(graded());
    imported.l1_policy = L1Policy::RpuBin;
    imported.producer.sidecar_version = None;
    imported.producer.sidecar_sha256 = None;
    imported.producer.rpu_bin_sha256 = Some(DIGEST.into());
    assert!(imported.to_json().is_err());
    imported.look = None;
    imported.validate().unwrap();

    // The builder writes an L2-only look under CM v2.9: the refusal is the look's own rule.
    let mut v29 = with_look(l2_only());
    v29.rpu.cm = CmMetadata::V29;
    let builder = RpuBuilder::new(&v29.rpu).unwrap();
    builder
        .shot_with_trims(v29.shots[0].l1, &l2_only().shots[0])
        .unwrap();
    let error = v29.validate().unwrap_err().to_string();
    assert!(error.contains("a look needs a CM v4.0 rpu"), "{error}");
    refused_from(
        with_look(l2_only()).to_json().unwrap(),
        |json| json["rpu"]["cm"] = json!({"version": "V29"}),
        "a look needs a CM v4.0 rpu",
    );
    v29.look = None;
    v29.validate().unwrap();
}

#[test]
fn a_trim_the_builder_refuses_is_refused() {
    let json = with_look(graded()).to_json().unwrap();
    for (edit, needle) in [
        // Above 12 bits.
        (
            (|json: &mut Value| json["look"]["shots"]["l8"][0]["power"][1] = json!(4096))
                as fn(&mut Value),
            "look shot 1 cannot be built",
        ),
        // No preset display, and no L10 defines it.
        (
            |json| json["look"]["shots"]["l8"][1]["target_display_index"] = json!(2),
            "look shot 0 cannot be built",
        ),
        // Two L8 for one display.
        (
            |json| json["look"]["shots"]["l8"][1]["target_display_index"] = json!(1),
            "look shot 0 cannot be built",
        ),
        // An L2 ms_weight below -1.
        (
            |json| json["look"]["shots"]["l2"][1]["ms_weight"][0] = json!(-2),
            "look shot 0 cannot be built",
        ),
        // An L3 offset outside the signed 12-bit range.
        (
            |json| json["look"]["shots"]["l3"]["max"][1] = json!(2048),
            "look.shots.l3, shot 1",
        ),
        // A negative code, and a value that is no integer.
        (
            |json| json["look"]["shots"]["l8"][0]["slope"][0] = json!(-1),
            "look.shots.l8[0].slope[0] is out of range",
        ),
        (
            |json| json["look"]["shots"]["l2"][0]["power"][1] = json!(2048.5),
            "look.shots.l2[0].power[1] is out of range",
        ),
    ] {
        refused_from(json.clone(), edit, needle);
    }
}

#[test]
fn every_shot_of_a_look_carries_the_same_blocks() {
    let refused = |edit: fn(&mut ManifestLook), needle: &str| {
        let mut look = graded();
        edit(&mut look);
        let manifest = with_look(look);
        let error = manifest.validate().unwrap_err().to_string();
        assert!(error.contains(needle), "'{needle}' not in: {error}");
        assert!(manifest.to_json().is_err(), "{needle}");
    };
    let other_blocks = "look shot 1 carries other blocks than shot 0";
    refused(|look| look.shots[1].l3 = None, other_blocks);
    refused(|look| look.shots[1].l8.reverse(), other_blocks);
    refused(|look| look.shots[1].l2.truncate(1), other_blocks);
    refused(
        |look| look.shots[1].l8[1].target_display_index = 28,
        other_blocks,
    );
    refused(
        |look| look.shots = vec![ShotTrims::default(); 2],
        "the look has no trims",
    );
    refused(|look| look.name.clear(), "look.name is empty");
}

#[test]
fn the_parser_refuses_unknown_keys_and_malformed_objects_inside_the_look() {
    let json = with_look(graded()).to_json().unwrap();
    for (edit, needle) in [
        (
            (|json: &mut Value| json["look"]["extra"] = json!(1)) as fn(&mut Value),
            "look.extra is not a known key",
        ),
        (
            |json| json["look"]["shots"]["l9"] = json!([]),
            "look.shots.l9 is not a known key",
        ),
        (
            |json| json["look"]["shots"]["l3"]["mid"] = json!([0, 0]),
            "look.shots.l3.mid is not a known key",
        ),
        (
            |json| json["look"]["shots"]["l8"][0]["mid_contrast"] = json!([2048, 2048]),
            "look.shots.l8[0].mid_contrast is not a known key",
        ),
        (|json| json["look"] = Value::Null, "look is not an object"),
        (
            |json| {
                json["look"].as_object_mut().unwrap().remove("name");
            },
            "look.name is missing",
        ),
        (
            |json| {
                json["look"]["shots"].as_object_mut().unwrap().remove("l2");
            },
            "look.shots.l2 is missing",
        ),
        (
            |json| {
                json["look"]["shots"]["l8"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("offset");
            },
            "look.shots.l8[0].offset is missing",
        ),
        (
            |json| json["look"]["shots"]["l8"][0]["target_display_index"] = json!(256),
            "target_display_index 256 is out of range",
        ),
        (
            |json| json["look"]["name"] = json!(""),
            "look.name is empty",
        ),
        // Every column emptied: the key without trims.
        (
            |json| json["look"]["shots"] = json!({"l3": null, "l8": [], "l2": []}),
            "the look has no trims",
        ),
    ] {
        refused_from(json.clone(), edit, needle);
    }
}
