use super::*;

// The limits are the `dolby_vision` 3.4 writer's: `ExtMetadataBlockLevel2::validate`,
// `ExtMetadataBlockLevel3::validate`, `ExtMetadataBlockLevel8::validate` (12 bits; L2 `ms_weight`
// -1..=4095), `CmV29DmData::validate` (8 L2) and `CmV40DmData::validate` (5 L8).

fn v40(default_l2_codes: &[u16]) -> TrimContext {
    TrimContext {
        cm_version: CmVersion::V40,
        default_l2_codes: default_l2_codes.to_vec(),
    }
}

fn v29() -> TrimContext {
    TrimContext {
        cm_version: CmVersion::V29,
        default_l2_codes: Vec::new(),
    }
}

/// mkvdovi's default L2 targets: 100, 600 and 1000 nits.
const DEFAULTS: [u16; 3] = [2081, 2851, 3079];

fn l2(target_max_pq: u16) -> ShotTrims {
    ShotTrims {
        l2: vec![L2Trim::neutral(target_max_pq)],
        ..Default::default()
    }
}

fn l8(indices: impl IntoIterator<Item = u8>) -> ShotTrims {
    ShotTrims {
        l8: indices.into_iter().map(L8Trim::neutral).collect(),
        ..Default::default()
    }
}

fn l3(offsets: L3Offsets) -> ShotTrims {
    ShotTrims {
        l3: Some(offsets),
        ..Default::default()
    }
}

fn out_of_range(result: Result<Vec<TrimBlock>>) -> bool {
    matches!(result, Err(Error::OutOfRange(_)))
}

#[test]
fn signed_l3_offsets_take_the_2048_bias() {
    assert_eq!(
        L3Offsets::from_signed(-2048, 0, 2047).unwrap(),
        L3Offsets {
            min_pq_offset: 0,
            avg_pq_offset: 2048,
            max_pq_offset: 4095,
        }
    );
    // Three distinct values: a swapped parameter shows.
    assert_eq!(
        L3Offsets::from_signed(-5, 7, 300).unwrap(),
        L3Offsets {
            min_pq_offset: 2043,
            avg_pq_offset: 2055,
            max_pq_offset: 2348,
        }
    );
    assert_eq!(L3Offsets::from_signed(0, 0, 0).unwrap(), L3Offsets::NEUTRAL);
    for (min, avg, max) in [
        (-2049, 0, 0),
        (0, 2048, 0),
        (0, 0, i16::MAX),
        (i16::MIN, 0, 0),
    ] {
        assert!(
            matches!(
                L3Offsets::from_signed(min, avg, max),
                Err(Error::OutOfRange(_))
            ),
            "{min} {avg} {max}"
        );
    }
}

#[test]
fn empty_trims_give_no_blocks_and_no_check() {
    let empty = ShotTrims::default();
    assert!(empty.is_empty());
    // Nine default targets would be refused with any L2; empty trims are not checked at all.
    let nine: Vec<u16> = (1000..1009).collect();
    for context in [v29(), v40(&[]), v40(&DEFAULTS), v40(&nine)] {
        assert_eq!(empty.blocks(&context).unwrap(), []);
    }
    assert!(!l3(L3Offsets::NEUTRAL).is_empty());
    assert!(!l2(2081).is_empty());
    assert!(!l8([1]).is_empty());
}

#[test]
fn l3_and_l8_need_cm_v40_and_l2_works_under_both() {
    assert!(matches!(
        l3(L3Offsets::NEUTRAL).blocks(&v29()),
        Err(Error::BlockLevel(_))
    ));
    assert!(matches!(l8([1]).blocks(&v29()), Err(Error::BlockLevel(_))));
    assert_eq!(l3(L3Offsets::NEUTRAL).blocks(&v40(&[])).unwrap().len(), 1);
    assert_eq!(l8([1]).blocks(&v40(&[])).unwrap().len(), 1);
    assert_eq!(l2(2081).blocks(&v29()).unwrap().len(), 1);
    assert_eq!(l2(2081).blocks(&v40(&DEFAULTS)).unwrap().len(), 1);
}

#[test]
fn blocks_come_as_l2_then_l3_then_l8_in_the_callers_order() {
    let trims = ShotTrims {
        l3: Some(L3Offsets::NEUTRAL),
        l8: vec![L8Trim::neutral(27), L8Trim::neutral(1)],
        l2: vec![L2Trim::neutral(2851), L2Trim::neutral(2081)],
    };
    assert_eq!(
        trims.blocks(&v40(&DEFAULTS)).unwrap(),
        [
            TrimBlock::L2(L2Trim::neutral(2851)),
            TrimBlock::L2(L2Trim::neutral(2081)),
            TrimBlock::L3(L3Offsets::NEUTRAL),
            TrimBlock::L8(L8Trim::neutral(27)),
            TrimBlock::L8(L8Trim::neutral(1)),
        ]
    );
}

#[test]
fn one_target_twice_in_a_shot_is_refused() {
    let twice = ShotTrims {
        l2: vec![L2Trim::neutral(2081), L2Trim::neutral(2081)],
        ..Default::default()
    };
    assert!(out_of_range(twice.blocks(&v40(&DEFAULTS))));
    assert!(out_of_range(l8([27, 27]).blocks(&v40(&[]))));
    // Distinct ones pass, also an L2 on a default target (it replaces the default).
    let distinct = ShotTrims {
        l2: vec![L2Trim::neutral(2081), L2Trim::neutral(2082)],
        ..Default::default()
    };
    assert_eq!(distinct.blocks(&v40(&DEFAULTS)).unwrap().len(), 2);
    assert_eq!(l8([27, 28]).blocks(&v40(&[])).unwrap().len(), 2);
}

/// Every 12-bit field of the three blocks at 4095 passes and at 4096 is refused.
#[test]
fn each_field_is_checked_at_12_bits() {
    type L2Edit = fn(&mut L2Trim, u16);
    let l2_fields: [L2Edit; 6] = [
        |t, v| t.target_max_pq = v,
        |t, v| t.trim_slope = v,
        |t, v| t.trim_offset = v,
        |t, v| t.trim_power = v,
        |t, v| t.trim_chroma_weight = v,
        |t, v| t.trim_saturation_gain = v,
    ];
    for (field, edit) in l2_fields.iter().enumerate() {
        for (value, ok) in [(4095, true), (4096, false)] {
            let mut trim = L2Trim::neutral(2081);
            edit(&mut trim, value);
            let trims = ShotTrims {
                l2: vec![trim],
                ..Default::default()
            };
            assert_eq!(trims.blocks(&v29()).is_ok(), ok, "L2 field {field} {value}");
        }
    }
    let mut zero_target = l2(0);
    assert!(zero_target.blocks(&v29()).is_ok());
    for (ms_weight, ok) in [(-1, true), (4095, true), (-2, false), (4096, false)] {
        zero_target.l2[0].ms_weight = ms_weight;
        assert_eq!(
            zero_target.blocks(&v29()).is_ok(),
            ok,
            "L2 ms_weight {ms_weight}"
        );
    }

    type L3Edit = fn(&mut L3Offsets, u16);
    let l3_fields: [L3Edit; 3] = [
        |o, v| o.min_pq_offset = v,
        |o, v| o.avg_pq_offset = v,
        |o, v| o.max_pq_offset = v,
    ];
    for (field, edit) in l3_fields.iter().enumerate() {
        for (value, ok) in [(4095, true), (4096, false)] {
            let mut offsets = L3Offsets::NEUTRAL;
            edit(&mut offsets, value);
            assert_eq!(
                l3(offsets).blocks(&v40(&[])).is_ok(),
                ok,
                "L3 field {field} {value}"
            );
        }
    }

    type L8Edit = fn(&mut L8Trim, u16);
    let l8_fields: [L8Edit; 6] = [
        |t, v| t.trim_slope = v,
        |t, v| t.trim_offset = v,
        |t, v| t.trim_power = v,
        |t, v| t.trim_chroma_weight = v,
        |t, v| t.trim_saturation_gain = v,
        |t, v| t.ms_weight = v,
    ];
    for (field, edit) in l8_fields.iter().enumerate() {
        for (value, ok) in [(4095, true), (4096, false)] {
            let mut trim = L8Trim::neutral(27);
            edit(&mut trim, value);
            let trims = ShotTrims {
                l8: vec![trim],
                ..Default::default()
            };
            assert_eq!(
                trims.blocks(&v40(&[])).is_ok(),
                ok,
                "L8 field {field} {value}"
            );
        }
    }
    // The lowest and highest preset index pass.
    assert!(l8([1, 49]).blocks(&v40(&[])).is_ok());
}

#[test]
fn the_l2_count_includes_the_defaults_once() {
    let new_targets = |count: u16| ShotTrims {
        l2: (0..count).map(|i| L2Trim::neutral(100 + i)).collect(),
        ..Default::default()
    };
    // Three defaults plus five new targets are eight; a sixth is one too many.
    assert!(new_targets(5).blocks(&v40(&DEFAULTS)).is_ok());
    assert!(out_of_range(new_targets(6).blocks(&v40(&DEFAULTS))));
    // An L2 on a default target replaces it and does not count twice.
    let mut replacing = new_targets(5);
    replacing.l2.push(L2Trim::neutral(DEFAULTS[0]));
    assert!(replacing.blocks(&v40(&DEFAULTS)).is_ok());
    // Under CM v2.9 there are no defaults: eight pass, nine do not.
    assert!(new_targets(8).blocks(&v29()).is_ok());
    assert!(out_of_range(new_targets(9).blocks(&v29())));
}

#[test]
fn at_most_five_l8() {
    assert!(l8([1, 16, 18, 21, 27]).blocks(&v40(&[])).is_ok());
    assert!(out_of_range(l8([1, 16, 18, 21, 27, 28]).blocks(&v40(&[]))));
}

#[test]
fn an_l8_must_name_a_preset_display() {
    // The crate's preset list and 24, 25 (300 nits): mkvdovi's `--verify` accepts these without an
    // L10 block, and this crate writes none.
    for index in [1, 16, 18, 21, 24, 25, 27, 28, 37, 38, 42, 48, 49] {
        assert!(is_preset_target_display(index), "{index}");
        assert!(l8([index]).blocks(&v40(&[])).is_ok(), "{index}");
    }
    for index in [0, 2, 20, 26, 50, 255] {
        assert!(!is_preset_target_display(index), "{index}");
        assert!(out_of_range(l8([index]).blocks(&v40(&[]))), "{index}");
    }
}

#[test]
fn json_names_every_field_as_dovi_tool_reads_it() {
    // Every value differs from the neutral 2048, which `dovi_tool` would read for a misnamed key.
    let l2 = TrimBlock::L2(L2Trim {
        target_max_pq: 2851,
        trim_slope: 1,
        trim_offset: 2,
        trim_power: 3,
        trim_chroma_weight: 4,
        trim_saturation_gain: 5,
        ms_weight: -1,
    });
    assert_eq!(
        l2.json(),
        json!({"Level2": {"target_max_pq": 2851, "trim_slope": 1, "trim_offset": 2,
            "trim_power": 3, "trim_chroma_weight": 4, "trim_saturation_gain": 5, "ms_weight": -1}})
    );
    let l3 = TrimBlock::L3(L3Offsets {
        min_pq_offset: 10,
        avg_pq_offset: 20,
        max_pq_offset: 30,
    });
    assert_eq!(
        l3.json(),
        json!({"Level3": {"min_pq_offset": 10, "avg_pq_offset": 20, "max_pq_offset": 30}})
    );
    let l8 = TrimBlock::L8(L8Trim {
        target_display_index: 27,
        trim_slope: 11,
        trim_offset: 12,
        trim_power: 13,
        trim_chroma_weight: 14,
        trim_saturation_gain: 15,
        ms_weight: 16,
    });
    assert_eq!(
        l8.json(),
        json!({"Level8": {"length": 10, "target_display_index": 27, "trim_slope": 11,
            "trim_offset": 12, "trim_power": 13, "trim_chroma_weight": 14,
            "trim_saturation_gain": 15, "ms_weight": 16}})
    );
}
