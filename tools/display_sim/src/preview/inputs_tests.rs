//! Expected written L1 follows the generator's clamp as `dovi_tool generate` documents it (min at
//! most 12, max at least 2081, avg at least 819 under V29 and 1229 under V40, and below max),
//! worked out by hand per shot.

use dovi_rpu_builder::{CmMetadata, HlgComposer};

use super::*;
use crate::preview::manifest_fixtures::{auto_look, l3_look, simple};

const BRIGHT: L1 = L1 {
    min_pq: 690,
    avg_pq: 2076,
    max_pq: 3697,
};
const DARK: L1 = L1 {
    min_pq: 5,
    avg_pq: 300,
    max_pq: 1500,
};

fn variant(label: &str, manifest: PlaybackManifest) -> Variant {
    Variant {
        label: label.into(),
        path: PathBuf::from(format!("{label}.json")),
        sha256: String::new(),
        manifest,
    }
}

fn two_shots() -> PlaybackManifest {
    simple(8, &[(0, BRIGHT), (4, DARK)])
}

#[test]
fn shot_codes_keep_measured_written_and_trims_apart() {
    let off = variant("reference", two_shots());
    let mut l3 = two_shots();
    l3.look = Some(l3_look("l3", 2, (678, 0, 0)));
    let mut auto = two_shots();
    auto.look = Some(auto_look(2, (678, 138, -1300)));
    let mut neutral = two_shots();
    neutral.look = Some(l3_look("file:000000000000", 2, (0, 0, 0)));
    let variants = [
        off,
        variant("candidate-1", l3),
        variant("candidate-2", auto),
        variant("candidate-3", neutral),
    ];
    let shots = shot_codes(&variants);
    assert_eq!(shots.len(), 2);
    assert_eq!((shots[0].start, shots[0].end), (0, 4));
    assert_eq!((shots[1].start, shots[1].end), (4, 8));
    assert_eq!(shots[0].measured, BRIGHT);
    // V29 average floor (the manifest's l1_avg_pq_cm_version inside a V40 RPU).
    assert_eq!(shots[0].written, L1::new(12, 2076, 3697));
    assert_eq!(shots[1].written, L1::new(5, 819, 2081));
    let l3_of = |shot: usize, variant: usize| shots[shot].trims[variant].l3;
    assert_eq!(l3_of(0, 0), None, "off has no L3 block");
    let lift = L3Signed {
        min: 678,
        avg: 0,
        max: 0,
    };
    assert_eq!(l3_of(1, 1), Some(lift));
    let auto_l3 = L3Signed {
        min: 678,
        avg: 138,
        max: -1300,
    };
    assert_eq!(l3_of(1, 2), Some(auto_l3));
    let zero = L3Signed {
        min: 0,
        avg: 0,
        max: 0,
    };
    assert_eq!(
        l3_of(0, 3),
        Some(zero),
        "a neutral L3 is a block, not a missing one"
    );
    let auto_l8 = &shots[0].trims[2].l8;
    let l8: Vec<(u8, u16, u16)> = auto_l8
        .iter()
        .map(|trim| {
            (
                trim.target_display_index,
                trim.trim_power,
                trim.trim_saturation_gain,
            )
        })
        .collect();
    assert_eq!(l8, [(1, 1853, 2171), (27, 2048, 2171)]);
    assert!(shots[0].trims[1].l8.is_empty());
}

#[test]
fn the_average_clamps_below_max_and_under_v40() {
    let mut manifest = simple(4, &[(0, L1::new(20, 2950, 2900))]);
    let shots = shot_codes(&[variant("reference", manifest.clone())]);
    assert_eq!(shots[0].written, L1::new(12, 2899, 2900));
    manifest.shots[0].l1 = DARK;
    manifest.rpu.l1_avg_pq_cm_version = CmVersion::V40;
    let shots = shot_codes(&[variant("reference", manifest)]);
    assert_eq!(shots[0].written, L1::new(5, 1229, 2081));
}

#[test]
fn a_candidate_must_share_source_and_measurements() {
    let reference = variant("reference", two_shots());
    let mut candidate = two_shots();
    candidate.look = Some(l3_look("l3", 2, (678, 0, 0)));
    check_same(&reference, &variant("candidate-1", candidate.clone())).unwrap();
    candidate.shots[1].l1.max_pq += 1;
    candidate.rpu.level6.max_content_light_level += 1;
    let error = check_same(&reference, &variant("candidate-1", candidate))
        .unwrap_err()
        .to_string();
    assert!(error.contains("in rpu, shots"), "{error}");
    let mut moved = two_shots();
    moved.shots[1].start = 5;
    let error = check_same(&reference, &variant("candidate-2", moved))
        .unwrap_err()
        .to_string();
    assert!(error.contains("in shots"), "{error}");
    let mut other_source = two_shots();
    other_source.source.size_bytes += 1;
    assert!(check_same(&reference, &variant("candidate-3", other_source)).is_err());
}

#[test]
fn the_look_guard_compares_names_in_order() {
    let mut l3 = two_shots();
    l3.look = Some(l3_look("l3", 2, (678, 0, 0)));
    let mut file = two_shots();
    file.look = Some(l3_look("file:0123456789ab", 2, (1, 2, 3)));
    let candidates = [
        variant("candidate-1", l3),
        variant("candidate-2", file),
        variant("candidate-3", two_shots()),
    ];
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    check_expected_looks(&candidates, &[]).unwrap();
    check_expected_looks(&candidates, &names(&["l3", "file:0123456789ab", "off"])).unwrap();
    let swapped = check_expected_looks(&candidates, &names(&["file:0123456789ab", "l3", "off"]));
    assert!(swapped
        .unwrap_err()
        .to_string()
        .contains("carries look 'l3'"));
    assert!(check_expected_looks(&candidates, &names(&["l3", "auto", "off"])).is_err());
    assert!(check_expected_looks(&candidates, &names(&["l3"])).is_err());
}

#[test]
fn only_measured_8_1_cm_v4_0_pq_manifests_are_covered() {
    check_supported(&two_shots()).unwrap();
    let mut hlg = two_shots();
    hlg.rpu.profile = Profile::P84 {
        composer: HlgComposer::Bt2100,
    };
    assert!(check_supported(&hlg)
        .unwrap_err()
        .to_string()
        .contains("8.4"));
    let mut v29 = two_shots();
    v29.rpu.cm = CmMetadata::V29;
    assert!(check_supported(&v29)
        .unwrap_err()
        .to_string()
        .contains("CM v2.9"));
    let mut imported = two_shots();
    imported.l1_policy = L1Policy::RpuBin;
    assert!(check_supported(&imported)
        .unwrap_err()
        .to_string()
        .contains("rpu-bin"));
}

#[test]
fn coverage_must_reach_every_picture() {
    let mut manifest = two_shots();
    assert!(check_coverage(&manifest).unwrap().is_empty());
    manifest.coverage[0].class = QualityClass::Approximate;
    assert_eq!(check_coverage(&manifest).unwrap().len(), 1);
    manifest.coverage[0].end = 4;
    assert!(check_coverage(&manifest).is_err());
    manifest.coverage[0].start = 4;
    manifest.coverage[0].end = 8;
    assert!(check_coverage(&manifest).is_err());
}

#[test]
fn the_crop_comes_from_the_analysis_and_lies_inside_the_track() {
    let mut manifest = two_shots();
    let full = crop(&manifest).unwrap();
    assert_eq!(
        full,
        Crop {
            x: 0,
            y: 0,
            width: 64,
            height: 48
        }
    );
    assert!(full.contains(63, 47) && !full.contains(64, 0));
    manifest.analysis["crop"] = serde_json::json!({"x": 0, "y": 6, "width": 64, "height": 36});
    let letterbox = crop(&manifest).unwrap();
    assert!(!letterbox.contains(10, 5) && letterbox.contains(10, 6) && !letterbox.contains(10, 42));
    assert_eq!(letterbox.pixels(), 64 * 36);
    manifest.analysis["crop"] = serde_json::json!({"x": 0, "y": 20, "width": 64, "height": 36});
    assert!(crop(&manifest).is_err());
    manifest.analysis.remove("crop");
    assert!(crop(&manifest).is_err());
}

/// A corrupt manifest whose crop offset plus size overflows is refused with an error, not a
/// panic (debug) or a wrapped sum that passes the bounds check (release).
#[test]
fn a_crop_whose_end_overflows_is_refused() {
    let mut manifest = two_shots();
    for (x, y) in [(u64::MAX, 0), (0, u64::MAX), (u64::MAX - 1, u64::MAX - 1)] {
        manifest.analysis["crop"] = serde_json::json!({"x": x, "y": y, "width": 2, "height": 2});
        let outcome = std::panic::catch_unwind(|| crop(&manifest));
        let refused = outcome.expect("crop() panicked on an overflowing crop");
        let error = refused.expect_err("an overflowing crop must be refused");
        assert!(
            format!("{error:#}").contains("does not lie inside"),
            "{error:#}"
        );
    }
}
