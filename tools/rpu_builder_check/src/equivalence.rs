//! The config reading below follows dovi_tool 2.3.4 `src/dovi/generator.rs`, Copyright (c) 2026
//! quietvoid, MIT License; the full notice is in `NOTICE` at the repository root.
//!
//! `RpuParams::extra_json` read the way `dovi_tool generate` 2.3.4 reads a config
//! (`src/dovi/generator.rs`: serde into `GenerateConfig`, `l1_avg_pq_cm_version` defaulted to
//! the CM version, `fixup_l1`, `generate_rpu_list`) gives the same bytes as the in-process
//! builder, over a grid of parameters. No `dovi_tool` needed; the fixtures and the live test in
//! `dovi_rpu_builder` check the binary itself.

use dolby_vision::rpu::generate::GenerateConfig;
use dovi_rpu_builder::{
    nits_to_pq_code, source_range_81, CmMetadata, CmV40Config, CmVersion, Error, ExtraShot,
    ExtraShots, HlgComposer, L2Trim, L3Offsets, L8Trim, Level5, Level6, Profile, RpuBuilder,
    RpuParams, ShotTrims, L1,
};

use crate::cases;

/// `json` read and generated as `dovi_tool generate` does.
fn dovi_tool_generate(json: serde_json::Value) -> anyhow::Result<Vec<Vec<u8>>> {
    let mut config: GenerateConfig = serde_json::from_value(json)?;
    config.l1_avg_pq_cm_version.get_or_insert(config.cm_version);
    config.fixup_l1();
    config
        .generate_rpu_list()?
        .iter()
        .map(|rpu| rpu.write_hevc_unspec62_nalu())
        .collect()
}

fn dovi_tool_rpus(params: &RpuParams, shots: &ExtraShots) -> Vec<Vec<u8>> {
    dovi_tool_generate(params.extra_json(Some(shots)).unwrap()).unwrap()
}

fn builder_rpus(params: &RpuParams, shots: &ExtraShots) -> Vec<Vec<u8>> {
    let builder = RpuBuilder::new(params).unwrap();
    let mut out = Vec::new();
    for shot in &shots.shots {
        let mut rpu = builder.shot_with_trims(shot.l1, &shot.trims).unwrap();
        for frame in 0..shot.duration {
            out.push(rpu.write(frame == 0).unwrap());
        }
    }
    out
}

fn shots(l1s: &[L1]) -> ExtraShots {
    let mut start = 0;
    let shots = l1s
        .iter()
        .enumerate()
        .map(|(index, &l1)| {
            let duration = 1 + index as u64 % 3;
            let shot = ExtraShot {
                start,
                duration,
                l1,
                trims: ShotTrims::default(),
            };
            start += duration;
            shot
        })
        .collect();
    ExtraShots {
        length: start,
        shots,
    }
}

#[test]
fn extra_json_through_dovi_tools_reader_equals_the_builder() {
    let l1s = [
        L1::new(0, 0, 0),
        L1::new(0, 900, 2800),
        L1::new(20, 500, 2000),
        L1::new(5, 3000, 3000),
        L1::new(12, 1229, 2081),
        L1::new(4095, 4095, 4095),
    ];
    let profiles = [
        Profile::P81 { source_range: None },
        Profile::P81 {
            source_range: source_range_81(0.0001, 4000.0),
        },
        Profile::P84 {
            composer: HlgComposer::Preset,
        },
    ];
    let cms = [
        CmMetadata::V29,
        CmMetadata::mkvdovi_default(),
        CmMetadata::V40 {
            config: CmV40Config {
                source_primary_index: 1,
                content_type: 0,
                reference_mode: true,
            },
            trim_targets_nits: vec![],
        },
        CmMetadata::V40 {
            config: CmV40Config::default(),
            trim_targets_nits: vec![48, 300, 600, 1000, 2000],
        },
    ];
    let level5s = [
        None,
        Some(Level5 {
            left: 1,
            right: 2,
            top: 3,
            bottom: 4,
        }),
    ];
    let level6s = [
        Level6::mkvdovi_default(),
        Level6::from_nits(0.0001, 4000.0, 0.0, 0.0),
    ];
    let mut checked = 0;
    for profile in profiles {
        for cm in &cms {
            for level5 in level5s {
                for level6 in level6s {
                    for l1_avg_pq_cm_version in [CmVersion::V29, CmVersion::V40] {
                        let params = RpuParams {
                            profile,
                            cm: cm.clone(),
                            level6,
                            level5,
                            l1_avg_pq_cm_version,
                        };
                        let shots = shots(&l1s);
                        assert_eq!(
                            builder_rpus(&params, &shots),
                            dovi_tool_rpus(&params, &shots),
                            "{params:?}"
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 3 * 4 * 2 * 2 * 2);
}

#[test]
fn fixture_cases_through_dovi_tools_reader_equal_the_builder() {
    // The composer is installed after generation (`Post`), so only the preset cases compare here.
    for case in cases::shot_cases().into_iter().chain(cases::trim_cases()) {
        if case.post != cases::Post::None {
            continue;
        }
        let shots = case.extra_shots();
        assert_eq!(
            builder_rpus(&case.params, &shots),
            dovi_tool_rpus(&case.params, &shots),
            "{}",
            case.name
        );
    }
}

fn pq(nits: u32) -> u16 {
    nits_to_pq_code(nits) as u16
}

/// An L8 or L2 field set that differs from neutral and between fields, from `base`.
fn l8(target_display_index: u8, base: u16) -> L8Trim {
    L8Trim {
        target_display_index,
        trim_slope: base,
        trim_offset: base + 1,
        trim_power: base + 2,
        trim_chroma_weight: base + 3,
        trim_saturation_gain: base + 4,
        ms_weight: base + 5,
    }
}

fn l2(target_max_pq: u16, base: u16) -> L2Trim {
    L2Trim {
        target_max_pq,
        trim_slope: base,
        trim_offset: base + 1,
        trim_power: base + 2,
        trim_chroma_weight: base + 3,
        trim_saturation_gain: base + 4,
        ms_weight: base as i16 + 5,
    }
}

/// The trim variants of the grid. "L2 on a default" uses 600 nits, a target of every CM v4.0 set
/// with targets below; "L2 on a new target" uses 400 nits, a target of none.
fn trim_variants() -> Vec<(&'static str, ShotTrims)> {
    let l3 = L3Offsets::from_signed(-40, 150, -300).unwrap();
    vec![
        (
            "L3 only",
            ShotTrims {
                l3: Some(l3),
                ..Default::default()
            },
        ),
        (
            "L8 ascending",
            ShotTrims {
                l8: vec![l8(1, 1900), l8(27, 2100)],
                ..Default::default()
            },
        ),
        (
            "L8 descending",
            ShotTrims {
                l8: vec![l8(27, 2100), l8(1, 1900)],
                ..Default::default()
            },
        ),
        (
            "L2 on a default",
            ShotTrims {
                l2: vec![l2(pq(600), 1950)],
                ..Default::default()
            },
        ),
        (
            "L2 on a new target",
            ShotTrims {
                l2: vec![l2(pq(400), 2150)],
                ..Default::default()
            },
        ),
        (
            "all three",
            ShotTrims {
                l3: Some(l3),
                l8: vec![l8(27, 2100), l8(1, 1900)],
                l2: vec![l2(pq(600), 1950), l2(pq(400), 2150)],
            },
        ),
        (
            "L2 ms_weight -1",
            ShotTrims {
                l2: vec![L2Trim {
                    ms_weight: -1,
                    ..l2(pq(400), 2150)
                }],
                ..Default::default()
            },
        ),
        (
            "codes 0 and 4095",
            ShotTrims {
                l3: Some(L3Offsets {
                    min_pq_offset: 0,
                    avg_pq_offset: 4095,
                    max_pq_offset: 0,
                }),
                l8: vec![L8Trim {
                    trim_slope: 0,
                    trim_power: 4095,
                    ..l8(48, 2000)
                }],
                l2: vec![L2Trim {
                    trim_slope: 4095,
                    trim_power: 0,
                    ms_weight: 4095,
                    ..l2(4095, 2000)
                }],
            },
        ),
    ]
}

fn uses_cm_v40(trims: &ShotTrims) -> bool {
    trims.l3.is_some() || !trims.l8.is_empty()
}

/// A trims shot, then a plain one (the next shot must not keep the trims).
fn trim_shots(trims: &ShotTrims) -> ExtraShots {
    let mut shots = shots(&[L1::new(0, 900, 2800), L1::new(20, 1500, 3000)]);
    shots.shots[0].trims = trims.clone();
    shots
}

#[test]
fn trims_through_dovi_tools_reader_equal_the_builder() {
    let profiles = [
        Profile::P81 { source_range: None },
        Profile::P84 {
            composer: HlgComposer::Preset,
        },
    ];
    let cms = [
        CmMetadata::V29,
        CmMetadata::mkvdovi_default(),
        CmMetadata::V40 {
            config: CmV40Config::default(),
            trim_targets_nits: vec![],
        },
        CmMetadata::V40 {
            config: CmV40Config::default(),
            trim_targets_nits: vec![48, 300, 600, 1000, 2000],
        },
    ];
    let mut checked = 0;
    for profile in profiles {
        for cm in &cms {
            for (variant, trims) in trim_variants() {
                if cm.cm_version() == CmVersion::V29 && uses_cm_v40(&trims) {
                    continue;
                }
                let params = RpuParams {
                    profile,
                    cm: cm.clone(),
                    level6: Level6::mkvdovi_default(),
                    level5: None,
                    l1_avg_pq_cm_version: CmVersion::V29,
                };
                let shots = trim_shots(&trims);
                let ours = builder_rpus(&params, &shots);
                assert_eq!(
                    ours,
                    dovi_tool_rpus(&params, &shots),
                    "{variant}: {params:?}"
                );
                let mut plain = shots.clone();
                plain.shots[0].trims = ShotTrims::default();
                assert_ne!(ours, builder_rpus(&params, &plain), "{variant}: no change");
                checked += 1;
            }
        }
    }
    // Per profile: 8 variants under each CM v4.0 set, the 3 L2-only ones under CM v2.9.
    assert_eq!(checked, 2 * (3 * 8 + 3));
}

#[test]
fn l3_and_l8_under_cm_v29_are_refused_on_both_sides() {
    let params = RpuParams {
        profile: Profile::P81 { source_range: None },
        cm: CmMetadata::V29,
        level6: Level6::mkvdovi_default(),
        level5: None,
        l1_avg_pq_cm_version: CmVersion::V29,
    };
    let builder = RpuBuilder::new(&params).unwrap();
    let l8_only = ShotTrims {
        l8: vec![l8(1, 1900)],
        ..Default::default()
    };
    assert!(matches!(
        builder.shot_with_trims(L1::new(0, 900, 2800), &l8_only),
        Err(Error::BlockLevel(_))
    ));
    assert!(matches!(
        params.extra_json(Some(&trim_shots(&l8_only))),
        Err(Error::BlockLevel(_))
    ));
    // dovi_tool refuses an L8 under CM v2.9 too, when the block reaches it.
    let mut json = params
        .extra_json(Some(&trim_shots(&ShotTrims::default())))
        .unwrap();
    json["shots"][0]["metadata_blocks"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"Level8": {"length": 10, "target_display_index": 1}}));
    assert!(dovi_tool_generate(json).is_err());
    // An L3 it would drop silently, which is why the builder refuses it.
    let l3_only = ShotTrims {
        l3: Some(L3Offsets::NEUTRAL),
        ..Default::default()
    };
    assert!(matches!(
        builder.shot_with_trims(L1::new(0, 900, 2800), &l3_only),
        Err(Error::BlockLevel(_))
    ));
    let mut json = params
        .extra_json(Some(&trim_shots(&ShotTrims::default())))
        .unwrap();
    json["shots"][0]["metadata_blocks"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"Level3": {"min_pq_offset": 0}}));
    assert_eq!(
        dovi_tool_generate(json).unwrap(),
        dovi_tool_rpus(&params, &trim_shots(&ShotTrims::default()))
    );
}
