//! The expected decisions and means come from the prototype that was scored on the development
//! cuts (the rule of ROADMAP WS4.26, in Python and numpy), run on the same numbers, or from the
//! rule's definition by hand where the comment says so.

use super::*;

/// One shot of a synthetic film.
struct TestShot {
    anchors: Vec<u16>,
    studio_avg: u16,
    keyframes: Vec<KeyframeLight>,
}

fn decide(estimator: &mut Estimator, shot: &TestShot) -> Decision {
    estimator.decide(&ShotFacts {
        anchors: &shot.anchors,
        studio_avg: shot.studio_avg,
        keyframes: &shot.keyframes,
    })
}

fn decide_all(shots: &[TestShot]) -> Vec<Decision> {
    let mut estimator = Estimator::default();
    shots
        .iter()
        .map(|shot| decide(&mut estimator, shot))
        .collect()
}

fn shot(anchors: Vec<u16>, codes: &[(usize, f64)], studio_avg: u16, nits: f64) -> TestShot {
    TestShot {
        anchors,
        studio_avg,
        keyframes: codes
            .iter()
            .map(|&(frame, mean_code)| KeyframeLight {
                frame,
                mean_code,
                nits,
            })
            .collect(),
    }
}

/// Every frame a keyframe with the same L4, half of them `scatter` codes above 1000 and half
/// below: 20 keyframes that end the warm-up with a known scatter.
fn warm_up(scatter: f64) -> TestShot {
    let codes: Vec<(usize, f64)> = (0..20)
        .map(|frame| {
            let sign = if frame % 2 == 0 { -1.0 } else { 1.0 };
            (frame, 1000.0 + sign * scatter)
        })
        .collect();
    shot(vec![1000; 20], &codes, 819, 50.0)
}

/// Eleven shots with L4 ramps up and down and brightness that follows L4 at a slope of 1.25 with
/// noise; the prototype's script builds the same numbers with the same generator.
fn film() -> Vec<TestShot> {
    let mut state = 7u64;
    let mut random = |below: u64| {
        state = (state * 1_103_515_245 + 12_345) % (1 << 31);
        (state >> 8) % below
    };
    // Frames, L4 at the start and its step, noise, keyframe spacing, studio average, nits.
    let plan: [(usize, i64, i64, i64, usize, u16, f64); 11] = [
        (96, 900, 0, 8, 8, 819, 30.0),
        (60, 1200, 3, 9, 10, 900, 20.0),
        (48, 600, 1, 12, 12, 819, 2.0),
        (5, 800, 0, 0, 99, 819, 5.0),
        (72, 1500, 6, 10, 12, 1200, 80.0),
        (90, 700, 8, 90, 15, 819, 4.0),
        (40, 1100, -13, 6, 20, 700, 9.0),
        (40, 1100, -13, 6, 20, 700, 90.0),
        (24, 2200, 0, 5, 24, 1900, 300.0),
        (64, 650, 2, 200, 16, 600, 3.0),
        (30, 500, 10, 4, 10, 819, 1.0),
    ];
    plan.into_iter()
        .map(|(frames, base, step, noise, spacing, studio_avg, nits)| {
            let mut anchors = Vec::new();
            let mut keyframes = Vec::new();
            for frame in 0..frames {
                let anchor = base + step * frame as i64;
                let error = match noise {
                    0 => 0,
                    noise => random(2 * noise as u64 + 1) as i64 - noise,
                };
                anchors.push(anchor as u16);
                if spacing < 99 && frame % spacing == 3 {
                    keyframes.push(KeyframeLight {
                        frame,
                        mean_code: (anchor * 5 / 4 + 60 + error) as f64,
                        nits: nits + frame as f64 / 100.0,
                    });
                }
            }
            TestShot {
                anchors,
                studio_avg,
                keyframes,
            }
        })
        .collect()
}

#[test]
fn the_film_is_decided_like_the_prototype_decides_it() {
    // The mean and whether the middle frame is decoded; `None` where every frame is.
    let expected = [
        None, // 12 keyframes
        None, // 18
        Some((845.493262, false)),
        None, // no keyframe
        Some((2202.212467, false)),
        Some((1362.142111, false)),
        Some((1114.590494, true)),
        // The same L4 distance, but the picture is bright.
        Some((1118.243534, false)),
        Some((2809.0, false)),
        None, // the keyframes leave 34 codes of error
        Some((867.106988, false)),
    ];
    for (index, (decision, expected)) in decide_all(&film()).iter().zip(expected).enumerate() {
        match (decision, expected) {
            (Decision::Full, None) => {}
            (
                Decision::Estimated {
                    mean_code,
                    decode_middle,
                },
                Some((mean, middle)),
            ) => {
                assert!((mean_code - mean).abs() < 1e-5, "shot {index}: {mean_code}");
                assert_eq!(*decode_middle, middle, "shot {index}");
            }
            _ => panic!("shot {index}: {decision:?}, expected {expected:?}"),
        }
    }
}

#[test]
fn a_later_shot_never_changes_an_earlier_decision() {
    let whole = decide_all(&film());
    for shots in 1..whole.len() {
        assert_eq!(decide_all(&film()[..shots]), whole[..shots]);
    }
}

#[test]
fn the_first_twenty_keyframes_are_a_warm_up() {
    let even = |count: usize| {
        let codes: Vec<(usize, f64)> = (0..count).map(|frame| (frame, 2000.0)).collect();
        shot(vec![1000; count], &codes, 819, 50.0)
    };
    assert_eq!(decide_all(&[even(19)]), [Decision::Full]);
    let twentieth = Decision::Estimated {
        mean_code: 2000.0,
        decode_middle: false,
    };
    assert_eq!(decide_all(&[even(20)]), [twentieth]);
}

/// Even frames are keyframes at L4 1000 and `1000 + range`, odd frames have L4 `other`. By the
/// rule, an odd frame adds `slope * (other - L4 of the keyframe before it)` to that keyframe.
fn mean_with(range: u16, codes: [f64; 2], other: u16) -> f64 {
    let anchors = (0..40)
        .map(|frame| [1000, other, 1000 + range, other][frame % 4])
        .collect();
    let codes: Vec<(usize, f64)> = (0..20).map(|key| (2 * key, codes[key % 2])).collect();
    match decide_all(&[shot(anchors, &codes, 819, 50.0)])[0] {
        Decision::Estimated { mean_code, .. } => mean_code,
        Decision::Full => panic!("the shot should be certain"),
    }
}

#[test]
fn the_slope_is_fitted_above_an_l4_range_of_30_and_stays_within_its_limits() {
    let near = |value: f64, expected: f64| {
        assert!((value - expected).abs() < 1e-6, "{value}, not {expected}");
    };
    // Brightness moves twice as much as L4: slope 1 at a range of 30, 2 at 31.
    near(mean_with(30, [2000.0, 2060.0], 1100), 2030.0 + 85.0 / 2.0);
    near(mean_with(31, [2000.0, 2062.0], 1100), 2031.0 + 84.5);
    // Slopes of 4 and 0.1 count as 2 and 0.5.
    near(mean_with(100, [2000.0, 2400.0], 1200), 2200.0 + 150.0);
    near(
        mean_with(100, [2000.0, 2010.0], 1200),
        2005.0 + 150.0 * 0.5 / 2.0,
    );
}

/// The keyframe of the second shot has 34 codes at L4 1000, and the rest of the shot an L4 100
/// lower: 34 - 100 * 9 / 10 is -56.
#[test]
fn an_estimate_below_black_is_black() {
    let mut anchors = vec![900; 10];
    anchors[0] = 1000;
    let dark = shot(anchors, &[(0, 34.0)], 819, 50.0);
    let expected = Decision::Estimated {
        mean_code: 0.0,
        decode_middle: true,
    };
    assert_eq!(decide_all(&[warm_up(0.0), dark])[1], expected);
}

/// With one keyframe the error is the typical scatter: sqrt(20/19) times the warm-up's. The
/// prototype reads a lift spread of 20 codes at a scatter of 20 and 22 at 21.
#[test]
fn a_lift_that_can_move_by_more_than_20_codes_needs_every_frame() {
    let single = || shot(vec![1000; 3], &[(0, 900.0)], 819, 50.0);
    let second = |scatter| decide_all(&[warm_up(scatter), single()])[1];
    assert!(matches!(second(20.0), Decision::Estimated { .. }));
    assert_eq!(second(21.0), Decision::Full);
}

/// 20 single keyframes say nothing about the scatter inside a shot. A shot of 5 keyframes that
/// agree is too little to drop the assumed 60 codes (which make the next shot uncertain); one of
/// 6 is enough.
#[test]
fn the_scatter_is_assumed_until_six_residuals_are_known() {
    let last = |count: usize| {
        let mut shots: Vec<TestShot> = (0..20)
            .map(|_| shot(vec![1000], &[(0, 900.0)], 819, 50.0))
            .collect();
        let codes: Vec<(usize, f64)> = (0..count).map(|frame| (frame, 900.0)).collect();
        shots.push(shot(vec![1000; count], &codes, 819, 50.0));
        shots.push(shot(vec![1000; 3], &[(0, 900.0)], 819, 50.0));
        *decide_all(&shots).last().unwrap()
    };
    assert_eq!(last(5), Decision::Full);
    assert!(matches!(last(6), Decision::Estimated { .. }));
}

/// The slope is 1 here (all keyframes have L4 1000), so the L4 difference is the difference.
#[test]
fn the_middle_frame_is_decoded_when_it_is_dark_and_far_from_the_keyframe() {
    let middle = |anchor: u16, nits: f64| {
        let second = shot(vec![1000, anchor, 1000], &[(0, 2000.0)], 819, nits);
        match decide_all(&[warm_up(0.0), second])[1] {
            Decision::Estimated { decode_middle, .. } => decode_middle,
            Decision::Full => panic!("the shot should be certain"),
        }
    };
    assert!(!middle(1060, 59.9));
    assert!(middle(1061, 59.9));
    assert!(middle(939, 59.9), "darker counts as well");
    assert!(!middle(1061, 60.0));
}

#[test]
fn a_tie_goes_to_the_earlier_keyframe() {
    let keyframes = [2, 6, 7];
    let expected = [0, 0, 0, 0, 0, 1, 1, 2, 2, 2];
    let found: Vec<usize> = (0..10).map(|frame| nearest(&keyframes, frame)).collect();
    assert_eq!(found, expected);
}

/// `(start + end) / 2` with `end` the last frame, as readers of the sidecar compute it.
#[test]
fn the_middle_frame_is_the_earlier_of_two() {
    assert_eq!([1, 2, 3, 4].map(middle_frame), [0, 0, 1, 1]);
}
