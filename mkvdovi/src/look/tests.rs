use super::*;

/// One fixture shot: measured min, avg and max, and the experiment's light level of its middle
/// frame in tenths of a nit (over the full frame; the experiment's planner divides it by the
/// active fraction [`ACTIVE`]).
type Input = (u16, u16, u16, u32);
/// The experiment's codes for one shot: written L1, L3, and the L8 power and saturation at index
/// 1 and 27 of the `grade` plan (the default look) and of the `bright` plan (a stronger look).
type Expected = ([u16; 3], [i32; 3], [u16; 4], [u16; 4]);

/// The active fraction of the experiment's frames (3840x1634 inside 3840x2160).
const ACTIVE: f64 = 1634.0 / 2160.0;

// Three runs of consecutive shots of the A/B title of the 2026-12-07 experiment (docs/LOOK.md "The
// blinded comparison") and the codes its planner wrote, which the owner viewed. Only rows whose
// seven-shot window lies inside a run, or that are at an end of the title, are compared.

/// The first shots of the title: dark weight 1, a black shot whose L3 reaches the limit.
const HEAD: [Input; 13] = [
    (0, 0, 0, 0),
    (0, 1113, 2647, 36),
    (0, 10, 1173, 0),
    (0, 41, 2342, 19),
    (0, 9, 1360, 0),
    (0, 72, 2342, 33),
    (0, 5, 1374, 0),
    (75, 302, 3091, 4),
    (1, 351, 3327, 8),
    (0, 1324, 3271, 1600),
    (0, 1048, 3069, 1191),
    (0, 968, 3261, 1059),
    (0, 503, 3249, 6),
];
const HEAD_EXPECTED: [Expected; 10] = [
    (
        [0, 819, 2081],
        [0, -224, -2048],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [0, 1113, 2647],
        [0, 50, 0],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [0, 819, 2081],
        [0, -219, -908],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [0, 819, 2342],
        [0, -203, 0],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [0, 819, 2081],
        [0, -219, -721],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [0, 819, 2342],
        [0, -187, 0],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [0, 819, 2081],
        [0, -221, -707],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [12, 819, 3091],
        [63, -70, 0],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [1, 819, 3327],
        [0, -45, 0],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
    (
        [0, 1324, 3271],
        [0, 0, 0],
        [1710, 2171, 1853, 2130],
        [1593, 2171, 1593, 2212],
    ),
];

/// A run whose dark weight lies between 0 and 1.
const MIDDLE: [Input; 13] = [
    (96, 905, 2835, 157),
    (0, 1852, 3319, 1438),
    (137, 1017, 3380, 158),
    (73, 676, 3325, 497),
    (3, 832, 3268, 524),
    (8, 881, 3261, 100),
    (0, 903, 3310, 93),
    (138, 641, 2533, 51),
    (108, 706, 3215, 149),
    (91, 866, 3268, 87),
    (119, 1048, 3201, 64),
    (144, 868, 3311, 10),
    (116, 802, 3247, 302),
];
const MIDDLE_EXPECTED: [Expected; 7] = [
    (
        [12, 819, 3325],
        [61, 121, 0],
        [1797, 2171, 1972, 2155],
        [1696, 2171, 1750, 2186],
    ),
    (
        [3, 832, 3268],
        [0, 187, 0],
        [1797, 2171, 1972, 2155],
        [1696, 2171, 1750, 2186],
    ),
    (
        [8, 881, 3261],
        [0, 163, 0],
        [1790, 2171, 1962, 2153],
        [1688, 2171, 1737, 2188],
    ),
    (
        [0, 903, 3310],
        [0, 153, 0],
        [1752, 2171, 1910, 2142],
        [1642, 2171, 1667, 2200],
    ),
    (
        [12, 819, 2533],
        [126, 103, 0],
        [1746, 2171, 1902, 2141],
        [1636, 2171, 1658, 2201],
    ),
    (
        [12, 819, 3215],
        [96, 136, 0],
        [1742, 2171, 1896, 2139],
        [1630, 2171, 1649, 2202],
    ),
    (
        [12, 866, 3268],
        [79, 171, 0],
        [1742, 2171, 1896, 2139],
        [1630, 2171, 1649, 2202],
    ),
];

/// The last shots of the title: dark weight 0 and between, averages above the crossing at 1214,
/// a black last shot whose L3 reaches the limit.
const TAIL: [Input; 13] = [
    (138, 960, 3028, 62),
    (198, 1282, 3284, 898),
    (101, 1125, 2976, 130),
    (0, 1148, 2849, 89),
    (0, 82, 2506, 30),
    (0, 200, 2533, 70),
    (0, 133, 2435, 23),
    (939, 2414, 2766, 2266),
    (192, 2214, 2520, 1676),
    (192, 2220, 2536, 1686),
    (1844, 2201, 2777, 582),
    (351, 844, 2548, 82),
    (0, 0, 23, 0),
];
const TAIL_EXPECTED: [Expected; 10] = [
    (
        [0, 1148, 2849],
        [0, 32, 0],
        [1729, 2171, 1878, 2135],
        [1615, 2171, 1626, 2206],
    ),
    (
        [0, 819, 2506],
        [0, -182, 0],
        [1743, 2171, 1898, 2140],
        [1632, 2171, 1652, 2202],
    ),
    (
        [0, 819, 2533],
        [0, -122, 0],
        [1743, 2171, 1898, 2140],
        [1632, 2171, 1652, 2202],
    ),
    (
        [0, 819, 2435],
        [0, -156, 0],
        [1743, 2171, 1898, 2140],
        [1632, 2171, 1652, 2202],
    ),
    (
        [12, 2414, 2766],
        [927, 0, 0],
        [1853, 2171, 2048, 2171],
        [1762, 2171, 1853, 2171],
    ),
    (
        [12, 2214, 2520],
        [180, 0, 0],
        [1853, 2171, 2048, 2171],
        [1762, 2171, 1853, 2171],
    ),
    (
        [12, 2220, 2536],
        [180, 0, 0],
        [1853, 2171, 2048, 2171],
        [1762, 2171, 1853, 2171],
    ),
    (
        [12, 2201, 2777],
        [1832, 0, 0],
        [1853, 2171, 2048, 2171],
        [1762, 2171, 1853, 2171],
    ),
    (
        [12, 844, 2548],
        [339, 181, 0],
        [1853, 2171, 2048, 2171],
        [1762, 2171, 1853, 2171],
    ),
    (
        [0, 819, 2081],
        [0, -224, -2048],
        [1846, 2171, 2038, 2169],
        [1754, 2171, 1840, 2173],
    ),
];

/// The experiment's `bright` look, as a look file.
const BRIGHT_FILE: &str = r#"{"version": 1,
  "dark_weight": {"full_at_nits": 6, "none_at_nits": 30},
  "target_100": {"gamma": {"bright": 0.15, "dark": 0.25}, "saturation": {"bright": 0.06, "dark": 0.06}},
  "target_600": {"gamma": {"bright": 0.10, "dark": 0.25}, "saturation": {"bright": 0.06, "dark": 0.08}}}"#;

/// The built-in `auto`, written out as a look file.
const AUTO_FILE: &str = r#"{"version": 1,
  "dark_weight": {"full_at_nits": 6, "none_at_nits": 30},
  "target_100": {"gamma": {"bright": 0.10, "dark": 0.18}, "saturation": {"bright": 0.06, "dark": 0.06}},
  "target_600": {"gamma": {"bright": 0.0, "dark": 0.10}, "saturation": {"bright": 0.06, "dark": 0.04}}}"#;

fn inputs(run: &[Input]) -> Vec<SceneInput> {
    run.iter()
        .map(|&(min, avg, max, tenths)| SceneInput {
            measured: L1::new(min, avg, max),
            middle_light_nits: Some(f64::from(tenths) / 10.0 / ACTIVE),
            scene_mean_nits: None,
        })
        .collect()
}

fn graded(params: LookParams) -> Look {
    Look::Graded {
        params,
        source: LookSource::Auto,
    }
}

/// The plans of `look` over all of `run`, for the `count` rows from `first` on.
fn planned(run: &[Input], first: usize, count: usize, look: &Look) -> Vec<ShotPlan> {
    let mut shots = plan(&inputs(run), look).unwrap();
    assert_eq!(shots.len(), run.len());
    shots.drain(first..first + count).collect()
}

/// The fixture runs with their expected codes and the first compared row.
fn runs() -> [(&'static [Input], &'static [Expected], usize); 3] {
    [
        (&HEAD, &HEAD_EXPECTED, 0),
        (&MIDDLE, &MIDDLE_EXPECTED, 3),
        (&TAIL, &TAIL_EXPECTED, 3),
    ]
}

/// The L8 power and saturation of index 1 and 27, in that order.
fn l8_codes(shot: &ShotPlan) -> [u16; 4] {
    let [a, b] = shot.trims.l8.as_slice() else {
        panic!("two L8 trims expected, got {:?}", shot.trims.l8);
    };
    assert_eq!((a.target_display_index, b.target_display_index), (1, 27));
    [
        a.trim_power,
        a.trim_saturation_gain,
        b.trim_power,
        b.trim_saturation_gain,
    ]
}

#[test]
fn the_default_look_reproduces_the_viewed_plan_on_fixture_shots() {
    for (run, expected, first) in runs() {
        let shots = planned(run, first, expected.len(), &Look::auto());
        assert_eq!(shots.len(), expected.len());
        for (index, (shot, &(written, l3, grade, _))) in shots.iter().zip(expected).enumerate() {
            let row = first + index;
            let shot_written = [
                shot.written.min_pq,
                shot.written.avg_pq,
                shot.written.max_pq,
            ];
            assert_eq!(shot_written, written, "row {row}");
            assert_eq!(shot.l3, l3, "row {row}");
            assert_eq!(l8_codes(shot), grade, "row {row}");
            // L2: the saturation of the same target's L8 at 100 and 600 nits, the rest neutral.
            let l2: Vec<_> = shot.trims.l2.iter().map(|t| (t.target_max_pq, t)).collect();
            assert_eq!(l2.len(), 2, "row {row}");
            assert_eq!((l2[0].0, l2[1].0), (2081, 2851), "row {row}");
            for ((_, trim), saturation) in l2.iter().zip([grade[1], grade[3]]) {
                assert_eq!(
                    **trim,
                    L2Trim {
                        trim_saturation_gain: saturation,
                        ..L2Trim::neutral(trim.target_max_pq)
                    },
                    "row {row}"
                );
            }
            // Every other L8 field is neutral.
            for trim in &shot.trims.l8 {
                assert_eq!(
                    *trim,
                    L8Trim {
                        trim_power: trim.trim_power,
                        trim_saturation_gain: trim.trim_saturation_gain,
                        ..L8Trim::neutral(trim.target_display_index)
                    }
                );
            }
            let offsets = shot.trims.l3.expect("L3 on every shot");
            let code = |offset: i32| (offset + 2048) as u16;
            assert_eq!(
                (
                    offsets.min_pq_offset,
                    offsets.avg_pq_offset,
                    offsets.max_pq_offset
                ),
                (code(l3[0]), code(l3[1]), code(l3[2])),
                "row {row}"
            );
        }
    }
}

#[test]
fn a_look_file_with_the_bright_controls_reproduces_the_bright_plan() {
    let bright = graded(file::parse(BRIGHT_FILE.as_bytes()).unwrap());
    for (run, expected, first) in runs() {
        let shots = planned(run, first, expected.len(), &bright);
        for (index, (shot, &(written, l3, _, codes))) in shots.iter().zip(expected).enumerate() {
            let row = first + index;
            assert_eq!(
                [
                    shot.written.min_pq,
                    shot.written.avg_pq,
                    shot.written.max_pq
                ],
                written,
                "row {row}"
            );
            assert_eq!(shot.l3, l3, "row {row}");
            assert_eq!(l8_codes(shot), codes, "row {row}");
            assert_eq!(
                (
                    shot.trims.l2[0].trim_saturation_gain,
                    shot.trims.l2[1].trim_saturation_gain
                ),
                (codes[1], codes[3]),
                "row {row}"
            );
        }
    }
}

#[test]
fn the_l3_look_writes_the_same_l3_and_no_trims() {
    for (run, expected, first) in runs() {
        let shots = planned(run, first, expected.len(), &Look::L3);
        for (index, (shot, &(written, l3, _, _))) in shots.iter().zip(expected).enumerate() {
            let row = first + index;
            assert_eq!(
                [
                    shot.written.min_pq,
                    shot.written.avg_pq,
                    shot.written.max_pq
                ],
                written,
                "row {row}"
            );
            assert_eq!(shot.l3, l3, "row {row}");
            assert!(
                shot.trims.l8.is_empty() && shot.trims.l2.is_empty(),
                "row {row}"
            );
            assert!(shot.trims.l3.is_some(), "row {row}");
            assert_eq!((shot.apl_nits, shot.dark_weight), (None, None), "row {row}");
        }
    }
}

#[test]
fn the_l3_limit_is_counted_where_it_applies() {
    let flags: Vec<bool> = plan(&inputs(&HEAD), &Look::L3)
        .unwrap()
        .iter()
        .map(|shot| shot.l3_limited)
        .collect();
    // Only the black first shot: its maximum of 0 sits 2081 codes below the written 2081.
    assert_eq!(flags.iter().filter(|&&limited| limited).count(), 1);
    assert!(flags[0]);
}

#[test]
fn the_average_target_follows_the_retail_mapping_rounded_half_to_even() {
    // max(avg, round(595 + 0.51 × avg)) from Python's round (half to even) over IEEE doubles.
    for (avg, target) in [
        (0, 595),
        (49, 620),
        (50, 620),
        (150, 672),
        (250, 722),
        (350, 774),
        (450, 824),
        (1050, 1130),
        (1212, 1213),
        (1213, 1214),
        (1214, 1214),
        (1215, 1215),
        (1216, 1216),
        (2000, 2000),
        (4095, 4095),
    ] {
        assert_eq!(avg_target(avg), target, "avg {avg}");
    }
}

#[test]
fn l3_offsets_carry_the_measured_l1_past_the_generators_clamp() {
    let l3 = |min, avg, max| {
        let measured = L1::new(min, avg, max);
        l3_offsets(measured, measured.clamped(CmVersion::V29))
    };
    // Black: min kept, avg to 595 against the 819 floor, max limited at -2048 (not -2081).
    assert_eq!(l3(0, 0, 0), ([0, -224, -2048], true));
    // Min above the generator's 12, avg below its 819 floor, max kept.
    assert_eq!(l3(75, 302, 3091), ([63, -70, 0], false));
    // An average at the maximum: the generator writes max - 1, the L3 adds the 1 back.
    assert_eq!(l3(100, 2500, 2500), ([88, 1, 0], false));
    // A minimum of 4095 sits 4083 above the written 12: limited at +2047.
    assert_eq!(l3(4095, 4095, 4095), ([2047, 1, 0], true));
    // Inside every limit and above the crossing: nothing to add.
    assert_eq!(l3(10, 1500, 3000), ([0, 0, 0], false));
}

#[test]
fn the_dark_weight_takes_the_median_of_logs_over_seven_shots() {
    let check = |light: &[f64], expected: &[(f64, f64)]| {
        let got = dark_weights(light, LookParams::AUTO.dark_weight);
        assert_eq!(got.len(), expected.len());
        for ((apl, weight), (want_apl, want_weight)) in got.iter().zip(expected) {
            assert!((apl - want_apl).abs() < 1e-12, "{light:?}: {got:?}");
            assert!((weight - want_weight).abs() < 1e-12, "{light:?}: {got:?}");
        }
    };
    // numpy's median over the logs (an even count averages the two middle ones), then exp.
    check(&[1.0, 100.0], &[(10.0, 0.833_333_333_333_333_4); 2]);
    check(&[0.0], &[(0.01, 1.0)]);
    check(
        &[2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0],
        &[
            (5.656_854_249_492_379, 1.0),
            (8.0, 0.916_666_666_666_666_6),
            (11.313_708_498_984_76, 0.778_595_479_208_968_3),
            (16.0, 0.583_333_333_333_333_4),
            (32.0, 0.0),
            (64.0, 0.0),
            (90.509_667_991_878_06, 0.0),
            (128.0, 0.0),
            (181.019_335_983_756_12, 0.0),
        ],
    );
    // One bright shot among dark neighbours keeps the scene's weight.
    check(
        &[10.0, 10.0, 10.0, 1000.0, 10.0, 10.0, 10.0],
        &[(10.0, 0.833_333_333_333_333_4); 7],
    );
}

#[test]
fn controls_map_to_codes_as_in_dolbys_metadata_xml() {
    // From the experiment's planner: power 2048 + 2048 × (2 / (1 + gamma / 2) - 2), saturation
    // 2048 + 2048 × value, Python's round.
    for (gamma, power) in [
        (0.0, 2048.0),
        (0.1, 1853.0),
        (0.18, 1710.0),
        (0.25, 1593.0),
        (2.0, 0.0),
    ] {
        assert_eq!(gamma_code(gamma), power, "gamma {gamma}");
    }
    assert_eq!(gamma_code(-1.0), 6144.0);
    for (value, saturation) in [(0.0, 2048.0), (0.04, 2130.0), (0.06, 2171.0), (-1.0, 0.0)] {
        assert_eq!(unit_code(value), saturation, "saturation {value}");
    }
    assert_eq!(unit_code(1.0), 4096.0);
    assert_eq!(graded_l2_codes(), [2081, 2851]);
}

#[test]
fn a_graded_look_refuses_a_scene_without_a_light_level() {
    let mut scenes = inputs(&HEAD);
    scenes[4].middle_light_nits = None;
    let error = plan(&scenes, &Look::auto()).unwrap_err();
    assert!(error.contains("scene 4"), "{error}");
    // L3 does not read it.
    assert!(plan(&scenes, &Look::L3).is_ok());
}

#[test]
fn one_and_two_shot_titles_get_a_look() {
    // One shot: its own light level.
    let one = plan(&inputs(&[(0, 100, 2000, 30)]), &Look::auto()).unwrap();
    assert_eq!(one.len(), 1);
    let apl = 3.0 / ACTIVE;
    assert!((one[0].apl_nits.unwrap() - apl).abs() < 1e-12);
    assert_eq!(one[0].dark_weight, Some(1.0));
    // Two shots share the geometric mean of their light levels.
    let two = plan(
        &inputs(&[(0, 100, 2000, 10), (0, 1500, 3000, 1000)]),
        &Look::auto(),
    )
    .unwrap();
    let mean = (1.0_f64 / ACTIVE * 100.0 / ACTIVE).sqrt();
    for shot in &two {
        assert!((shot.apl_nits.unwrap() - mean).abs() < 1e-9);
        assert!((shot.dark_weight.unwrap() - (30.0 - mean) / 24.0).abs() < 1e-12);
    }
}

#[test]
fn the_auto_look_file_is_the_built_in_look() {
    assert_eq!(file::parse(AUTO_FILE.as_bytes()).unwrap(), LookParams::AUTO);
}

#[test]
fn a_look_file_is_hashed_from_the_bytes_it_was_read_from() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("look.json");
    std::fs::write(&path, AUTO_FILE).unwrap();
    let loaded = file::load(&path).unwrap();
    assert_eq!(loaded.params, LookParams::AUTO);
    // `sha256sum` of AUTO_FILE's bytes, first 12 hex digits.
    assert_eq!(loaded.sha256, "c3a764fef114");
    assert_eq!(
        Look::Graded {
            params: loaded.params,
            source: LookSource::File {
                sha256: loaded.sha256
            }
        }
        .name(),
        "file:c3a764fef114"
    );
    let missing = file::load(&dir.path().join("none.json")).unwrap_err();
    assert!(missing.contains("cannot be read"), "{missing}");
}

#[test]
fn look_files_outside_version_1_are_refused() {
    let refused = |text: &str, reason: &str| {
        let error = file::parse(text.as_bytes()).unwrap_err();
        assert!(error.contains(reason), "{text}: {error}");
    };
    let with = |from: &str, to: &str| {
        assert!(AUTO_FILE.contains(from), "{from}");
        AUTO_FILE.replacen(from, to, 1)
    };
    refused("not json", "is not a look file");
    refused(&with("\"version\": 1", "\"version\": 2"), "version 2");
    refused(&with("{\"version\": 1,", "{"), "missing field `version`");
    refused(
        &with("\"version\": 1,", "\"version\": 1, \"l3\": true,"),
        "unknown field `l3`",
    );
    refused(
        &with("\"dark\": 0.18}", "\"dark\": 0.18, \"mid\": 0}"),
        "unknown field `mid`",
    );
    refused(
        &with("\"full_at_nits\": 6", "\"full_at_nits\": 30"),
        "full_at_nits <",
    );
    refused(&with("\"full_at_nits\": 6", "\"full_at_nits\": -1"), "0 <=");
    // Gamma -2 has no code; gamma -1 gives 6144, gamma 2.5 a negative code.
    refused(
        &with(
            "\"bright\": 0.10, \"dark\": 0.18",
            "\"bright\": -2, \"dark\": 0.18",
        ),
        "target_100.gamma.bright",
    );
    refused(
        &with(
            "\"bright\": 0.10, \"dark\": 0.18",
            "\"bright\": 0.10, \"dark\": -1",
        ),
        "target_100.gamma.dark",
    );
    refused(
        &with(
            "\"bright\": 0.0, \"dark\": 0.10",
            "\"bright\": 2.5, \"dark\": 0.10",
        ),
        "target_600.gamma.bright",
    );
    // Saturation 1.0 is code 4096.
    refused(
        &with(
            "\"bright\": 0.06, \"dark\": 0.04",
            "\"bright\": 0.06, \"dark\": 1.0",
        ),
        "target_600.saturation.dark",
    );
    // The edges are accepted: saturation -1 is code 0, gamma 2 is power 0, full_at 0.
    let edges = with(
        "\"bright\": 0.06, \"dark\": 0.04",
        "\"bright\": -1, \"dark\": 0.04",
    )
    .replacen(
        "\"bright\": 0.0, \"dark\": 0.10",
        "\"bright\": 2, \"dark\": 0.10",
        1,
    )
    .replacen("\"full_at_nits\": 6", "\"full_at_nits\": 0", 1);
    let params = file::parse(edges.as_bytes()).unwrap();
    assert_eq!(params.target_600.saturation.bright, -1.0);
    assert_eq!(params.target_600.gamma.bright, 2.0);
    assert_eq!(params.dark_weight.full_at_nits, 0.0);
}

#[test]
fn the_dark_weight_follows_the_file_s_light_levels() {
    let dark_weight = DarkWeight {
        full_at_nits: 10.0,
        none_at_nits: 50.0,
    };
    assert_eq!(dark_weight.at(5.0), 1.0);
    assert_eq!(dark_weight.at(10.0), 1.0);
    assert_eq!(dark_weight.at(30.0), 0.5);
    assert_eq!(dark_weight.at(50.0), 0.0);
    assert_eq!(dark_weight.at(500.0), 0.0);
}

/// A v9 sidecar of `file_name` with a black scene (frames 0-1) and a bright one (frames 2-3).
fn named_sidecar(file_name: &str) -> L1Sidecar {
    use crate::metadata::{L1SidecarFrames, L1SidecarScene, L1SidecarSource};
    let scene = |start, end, (min, avg, max), mean| L1SidecarScene {
        start,
        end,
        min_pq_12bit: min,
        avg_luma_pq_12bit: avg,
        avg_max_rgb_pq_12bit: avg,
        max_pq_12bit: max,
        mean_luminance_nits: Some(mean),
    };
    L1Sidecar {
        version: 9,
        analyzer_version: Some("0.9.0 (+cuda)".into()),
        scenes: vec![
            scene(0, 1, (0, 0, 0), 0.0),
            scene(2, 3, (30, 1500, 3000), 150.0),
        ],
        source: Some(L1SidecarSource {
            file_name: file_name.into(),
            size_bytes: 1,
            width: 3840,
            height: 2160,
            transfer_function: None,
            stream_frames: Some(4),
            leading_skipped_frames: Some(0),
        }),
        frames: Some(L1SidecarFrames {
            min_pq_12bit: vec![0, 0, 30, 30],
            avg_max_rgb_pq_12bit: vec![0, 0, 1500, 1500],
            max_pq_12bit: vec![0, 0, 3000, 3000],
            luminance_nits: vec![0.0, 0.0, 200.0, 100.0],
        }),
        ..Default::default()
    }
}

/// The record of `look` over `sidecar`, as JSON.
fn record_json(look: &Look, sidecar: &L1Sidecar) -> serde_json::Value {
    let inputs = SceneInput::from_sidecar(sidecar);
    let plans = plan(&inputs, look).unwrap();
    let mut shots = crate::metadata::sidecar_shots(sidecar);
    for (shot, planned) in shots.shots.iter_mut().zip(&plans) {
        shot.trims = planned.trims.clone();
    }
    serde_json::to_value(record::Record::new(look, &shots, &plans, &inputs, sidecar)).unwrap()
}

#[test]
fn the_record_holds_each_shot_and_no_name_or_path() {
    let sidecar = named_sidecar("Secret Title S01E01.mkv");
    let json = record_json(&Look::auto(), &sidecar);
    let text = json.to_string();
    assert!(!text.contains("Secret") && !text.contains(".mkv"), "{text}");
    assert_eq!(json["record_version"], 1);
    assert_eq!(json["origin"], "conversion");
    assert_eq!(json["look"], "auto");
    assert_eq!(
        json["average"],
        serde_json::json!({"slope": 0.51, "offset": 595.0})
    );
    assert_eq!(
        json["measurements"],
        serde_json::json!({"sidecar_version": 9, "analyzer_version": "0.9.0 (+cuda)",
                           "frames": 4, "leading_frames": 0})
    );
    // The controls are a look file that gives the same look.
    let controls = serde_json::to_vec(&json["controls"]).unwrap();
    assert_eq!(file::parse(&controls).unwrap(), LookParams::AUTO);
    // Middle frames 0 (0 nits, floor 0.01) and 2 (200 nits): both shots take the geometric
    // mean, sqrt(2) nits, so dark weight 1. The black shot's maximum is limited at -2048, and
    // its reconstructed average (819 - 224) lies above its reconstructed maximum (2081 - 2048).
    assert_eq!(
        json["summary"],
        serde_json::json!({"shots": 2, "l3_nonzero": 2, "l3_limited": 1,
                           "average_above_maximum": 1, "dark_weight_full": 2,
                           "dark_weight_none": 0})
    );
    let shot = &json["shots"][1];
    assert_eq!(
        (shot["start"].as_u64(), shot["frames"].as_u64()),
        (Some(2), Some(2))
    );
    assert_eq!(shot["measured"], serde_json::json!([30, 1500, 3000]));
    assert_eq!(shot["written"], serde_json::json!([12, 1500, 3000]));
    assert_eq!(shot["l3"], serde_json::json!([18, 0, 0]));
    assert_eq!(shot["middle_frame_nits"], 200.0);
    assert_eq!(shot["scene_mean_nits"], 150.0);
    assert!((shot["median_nits"].as_f64().unwrap() - 2.0_f64.sqrt()).abs() < 1e-12);
    assert_eq!(shot["dark_weight"], 1.0);
    // Weight 1: gamma +0.18 (power 1710) and +0.10 (1853), saturation +0.06 and +0.04.
    assert_eq!(
        shot["l8"],
        serde_json::json!([
            {"target_display_index": 1, "power": 1710, "saturation_gain": 2171},
            {"target_display_index": 27, "power": 1853, "saturation_gain": 2130}
        ])
    );
    assert_eq!(
        shot["l2"],
        serde_json::json!([
            {"target_max_pq": 2081, "saturation_gain": 2171},
            {"target_max_pq": 2851, "saturation_gain": 2130}
        ])
    );
    // l3: no controls, no weights, no trims.
    let json = record_json(&Look::L3, &sidecar);
    assert_eq!(json["look"], "l3");
    assert!(json.get("controls").is_none());
    let shot = json["shots"][1].as_object().unwrap();
    for key in ["median_nits", "dark_weight", "l8", "l2"] {
        assert!(!shot.contains_key(key), "{key}");
    }
    assert_eq!(shot["middle_frame_nits"], 200.0);
}

#[test]
fn the_record_goes_beside_the_output_or_into_the_record_dir_under_a_hashed_name() {
    use std::path::Path;
    let output = Path::new("/media/tv/Show S01E01.DV.mkv");
    assert_eq!(
        record::path_for(output, None),
        Path::new("/media/tv/Show S01E01.DV.look.json")
    );
    let dir = Path::new("/records");
    // `sha256sum` of the output's absolute path, first 8 hex digits.
    assert_eq!(
        record::path_for(output, Some(dir)),
        Path::new("/records/Show S01E01.DV.fa86b913.look.json")
    );
    // The same name in another directory keeps its own record.
    let other = record::path_for(Path::new("/media/old/Show S01E01.DV.mkv"), Some(dir));
    assert_ne!(other, record::path_for(output, Some(dir)));
    assert_eq!(other.parent(), Some(dir));
}

#[test]
fn a_record_replaces_the_earlier_one_and_a_failed_write_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.DV.look.json");
    let sidecar = named_sidecar("clip.mkv");
    let to_record = |look: &Look| {
        let inputs = SceneInput::from_sidecar(&sidecar);
        let plans = plan(&inputs, look).unwrap();
        let shots = crate::metadata::sidecar_shots(&sidecar);
        record::Record::new(look, &shots, &plans, &inputs, &sidecar)
    };
    record::write(&to_record(&Look::auto()), &path).unwrap();
    record::write(&to_record(&Look::L3), &path).unwrap();
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written["look"], "l3");
    let missing = dir.path().join("missing").join("clip.DV.look.json");
    assert!(record::write(&to_record(&Look::L3), &missing).is_err());
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["clip.DV.look.json"]);
}
