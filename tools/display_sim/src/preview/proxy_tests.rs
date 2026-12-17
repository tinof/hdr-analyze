//! Checkpoint 3 of docs/DISPLAY_PREVIEW_PLAN.md, on f64 values before any SDR encoding. The
//! expected values are derived by hand: the gamma of a power code as an exact fraction, powers
//! of 0.5 and the saturation products worked to 40 digits (Python `decimal`) and written here as
//! literals, the L8 target nits from `dolby_vision`'s own `trim_target_nits`, and the curve of
//! the L3 stage from display_sim's histogram path (`sim::Response`). Tolerances follow f64
//! rounding: a few units in the last place of the values involved.

use dolby_vision::rpu::extension_metadata::blocks::ExtMetadataBlockLevel8;
use dovi_rpu_builder::{L2Trim, L8Trim};

use super::*;
use crate::curves::Curve;
use crate::hist::BINS;
use crate::preview::convert::pq_eotf;
use crate::sim::Response;

fn display(panel: f64) -> Display {
    Display {
        source_black_nits: 0.005,
        panel_black_nits: 0.005,
        panel_peak_nits: panel,
    }
}

const PANELS: [f64; 3] = [100.0, 600.0, 1000.0];

fn displays() -> Vec<Display> {
    PANELS.map(display).to_vec()
}

/// The mkvdovi fixture's written L1 (min, avg, max 12 / 2076 / 3697).
const WRITTEN: L1 = L1 {
    min_pq: 12,
    avg_pq: 2076,
    max_pq: 3697,
};

fn written_metadata() -> Metadata {
    Metadata {
        max_code: 3697.0,
        avg_code: 2076.0,
    }
}

fn l3(min: i32, avg: i32, max: i32) -> Option<L3Signed> {
    Some(L3Signed { min, avg, max })
}

fn l8(index: u8, power: u16, saturation_gain: u16) -> L8Trim {
    L8Trim {
        trim_power: power,
        trim_saturation_gain: saturation_gain,
        ..L8Trim::neutral(index)
    }
}

/// `auto` on the fixture: L3 +678 on min, L8 1853 / 2171 at 100 nits and 2048 / 2171 at 600.
fn auto() -> Trims {
    Trims {
        l3: l3(678, 0, 0),
        l8: vec![l8(1, 1853, 2171), l8(27, 2048, 2171)],
        l2: vec![L2Trim {
            trim_saturation_gain: 2171,
            ..L2Trim::neutral(2081)
        }],
    }
}

fn step(index: u8, power: u16, saturation_gain: u16) -> TrimStep {
    TrimStep {
        index,
        power,
        saturation_gain,
    }
}

/// A 4 x 2 frame of greys, colours, black and a saturated primary, all active.
fn frame() -> (LinearFrame, Crop) {
    let pixels = vec![
        [0.0; 3],
        [0.5; 3],
        [20.0; 3],
        [300.0; 3],
        [80.0, 40.0, 10.0],
        [5.0, 9.0, 30.0],
        [0.0, 140.0, 0.0],
        [2000.0, 1500.0, 900.0],
    ];
    let frame = LinearFrame {
        width: 4,
        height: 2,
        rgb: pixels,
        counts: Default::default(),
    };
    let crop = Crop {
        x: 0,
        y: 0,
        width: 4,
        height: 2,
    };
    (frame, crop)
}

fn keep_all() -> Keep {
    Keep {
        open_rgb: true,
        y: true,
        full_rgb: true,
    }
}

fn mapping(panel: f64, metadata: &Metadata) -> Mapping {
    Mapping::new(Curve::Spline, &display(panel), metadata).unwrap()
}

/// `n` units in the last place of `value`.
fn ulps(value: f64, n: f64) -> f64 {
    n * f64::EPSILON * value.abs().max(f64::MIN_POSITIVE)
}

/// power = 2048 + 2048 (2 / (1 + gamma / 2) - 2) (docs/LOOK.md) inverted: 1853 gives
/// gamma = 8192 / 3901 - 2 = 390 / 3901 (auto's 0.10 before the code was rounded), 2300 gives
/// -126 / 1087; 2048 gives exactly 0, and the gain of 2171 is exactly 2171 / 2048.
#[test]
fn the_look_codes_invert_by_hand() {
    assert!((step(1, 1853, 2048).gamma() - 390.0 / 3901.0).abs() <= 1e-15);
    assert!((step(1, 2300, 2048).gamma() + 126.0 / 1087.0).abs() <= 1e-15);
    // 0.10 maps to 1852.95, written as 1853.
    assert!((step(1, 1853, 2048).gamma() - 0.10).abs() < 1e-4);
    assert_eq!(step(1, 2048, 2048).gamma(), 0.0);
    assert_eq!(step(1, 2048, 2171).gain(), 1.060_058_593_75);
    assert_eq!(step(1, 2048, 2048).gain(), 1.0);
    assert!(!step(1, 2048, 2048).tones() && !step(1, 2048, 2048).saturates());
    assert!(step(1, 2047, 2048).tones() && step(1, 2048, 2049).saturates());
}

/// The panel's exact index: 100 and 600 nits as `dolby_vision` names indices 1 and 27; no other
/// panel, not even one a nit away, has one.
#[test]
fn l8_targets_follow_trim_target_nits() {
    for (index, nits) in L8_TARGETS {
        let block = ExtMetadataBlockLevel8 {
            target_display_index: index,
            ..Default::default()
        };
        assert_eq!(f64::from(block.trim_target_nits()), nits, "index {index}");
    }
    assert_eq!(l8_index(100.0), Some(1));
    assert_eq!(l8_index(600.0), Some(27));
    for panel in [1000.0, 300.0, 101.0, 99.0, 599.5] {
        assert_eq!(l8_index(panel), None, "{panel} nits");
    }
}

/// L3 max and avg add to the written L1 (12 / 2076 / 3697 + 678 / 138 / -1300 = 690 / 2214 /
/// 2397); L3 min is carried but never reaches the curve; no L3 keeps the written L1.
#[test]
fn l3_max_and_avg_move_the_curve_input_and_min_does_not() {
    let proxy = ProxyL1::new(WRITTEN, l3(678, 138, -1300));
    assert_eq!(
        proxy,
        ProxyL1 {
            min: 690,
            avg: 2214,
            max: 2397
        }
    );
    assert_eq!(
        proxy.metadata(),
        Metadata {
            max_code: 2397.0,
            avg_code: 2214.0
        }
    );
    assert_eq!(proxy.problem(), None);
    let min_only = ProxyL1::new(WRITTEN, l3(678, 0, 0));
    assert_eq!(min_only.min, 690);
    assert_eq!(min_only.metadata(), written_metadata());
    assert_eq!(ProxyL1::new(WRITTEN, None).metadata(), written_metadata());
}

/// The L3 stage of a neutral ramp is display_sim's curve for the proxy L1 at every one of the
/// 4096 bins (within 1e-6 nits, as the open control's ramp), so L3 reaches the curve before
/// its setup.
#[test]
fn the_l3_stage_is_the_curve_of_the_proxy_l1() {
    let proxy = ProxyL1::new(WRITTEN, l3(678, 138, -1300)).metadata();
    let ramp: Vec<[f64; 3]> = (0..BINS)
        .map(|bin| [pq_eotf(bin as f64 / 4095.0); 3])
        .collect();
    let frame = LinearFrame {
        width: BINS,
        height: 1,
        rgb: ramp,
        counts: Default::default(),
    };
    let crop = Crop {
        x: 0,
        y: 0,
        width: BINS,
        height: 1,
    };
    for panel in PANELS {
        let open = mapping(panel, &written_metadata());
        let l3 = mapping(panel, &proxy);
        let stages = Stages {
            open: &open,
            l3: Some(&l3),
            step: None,
        };
        let staged = map_staged(&frame, &crop, &stages, &display(panel), keep_all());
        let want = Response::new(Curve::Spline, &display(panel), &proxy).unwrap();
        for (bin, (&got, &want)) in staged.l3.active_y.iter().zip(&want.bins).enumerate() {
            assert!(
                (got - want).abs() <= 1e-6,
                "{panel} nits bin {bin}: {got} against {want}"
            );
        }
        // Without a step the trim preview is the L3 stage.
        assert_eq!(staged.full.active_y, staged.l3.active_y);
    }
    // At 100 nits the lower max moves the picture; the open stage is the written L1's.
    let open = mapping(100.0, &written_metadata());
    let l3 = mapping(100.0, &proxy);
    let stages = Stages {
        open: &open,
        l3: Some(&l3),
        step: None,
    };
    let staged = map_staged(&frame, &crop, &stages, &display(100.0), keep_all());
    assert_ne!(staged.l3.active_y, staged.open.active_y);
}

/// Codes outside 0..4095 and inverted ranges are refused; the boundaries pass.
#[test]
fn invalid_reconstructions_are_refused() {
    let refused = |l3: Option<L3Signed>, text: &str| {
        let problem = ProxyL1::new(WRITTEN, l3).problem().expect("refused");
        assert!(problem.contains(text), "{problem}");
        assert!(!problem.contains(','), "{problem}");
    };
    refused(l3(0, 0, 399), "max + L3 max is 4096");
    refused(l3(-13, 0, 0), "min + L3 min is -1");
    refused(l3(0, 1622, 0), "inverted range");
    refused(l3(2065, 0, 0), "inverted range");
    for l3 in [l3(0, 0, 398), l3(-12, 0, 0), l3(0, 1621, 0), l3(2064, 0, 0)] {
        assert_eq!(ProxyL1::new(WRITTEN, l3).problem(), None, "{l3:?}");
    }
}

/// Neutral controls skip their steps, so every value stays bit-identical: a neutral L8 against
/// no L8, and a neutral L3 (whose proxy L1 is the written L1) against the open control.
#[test]
fn neutral_controls_preserve_pixels_bit_exactly() {
    let (frame, crop) = frame();
    for panel in PANELS {
        let open = mapping(panel, &written_metadata());
        let run = |step: Option<TrimStep>| {
            let stages = Stages {
                open: &open,
                l3: None,
                step,
            };
            map_staged(&frame, &crop, &stages, &display(panel), keep_all())
        };
        let neutral = run(Some(step(1, 2048, 2048)));
        let none = run(None);
        assert_eq!(neutral.full.rgb, none.full.rgb, "{panel} nits");
        assert_eq!(neutral.full.y, none.full.y, "{panel} nits");
        assert_eq!(neutral.full.rgb, neutral.open.rgb, "{panel} nits");
        assert_eq!(neutral.excursions, Excursions::default());
    }
    let neutral_l3 = Trims {
        l3: l3(0, 0, 0),
        l8: vec![l8(1, 2048, 2048), l8(27, 2048, 2048)],
        l2: Vec::new(),
    };
    let setting = setting(WRITTEN, &neutral_l3, &displays());
    assert_eq!(setting.l1.metadata(), written_metadata());
    assert_eq!(setting.problem, None);
}

/// x = 0.5 on a 100-nit panel (Y = 0.005 + 0.5 x 99.995 = 50.0025) becomes 0.5^(3901/4291) =
/// 0.53251272470760985 under power 1853, so Y' = 53.253609907137447; under power 2300,
/// 0.5^(1087/961) = 0.4565632289631922. Black and peak stay where they are.
#[test]
fn a_positive_gamma_lifts_mid_grey_with_endpoints_fixed() {
    let panel = display(100.0);
    let mid = 0.005 + 0.5 * 99.995;
    let lifted = trim_pixel([mid; 3], mid, &panel, &step(1, 1853, 2048));
    assert!((lifted.y - 53.253_609_907_137_447).abs() <= ulps(53.25, 16.0));
    assert_eq!(lifted.rgb, [lifted.y; 3]);
    assert_eq!(lifted.x, Some((mid - 0.005) / 99.995));
    let lowered = trim_pixel([mid; 3], mid, &panel, &step(1, 2300, 2048));
    let want = 0.005 + 0.456_563_228_963_192_2 * 99.995;
    assert!((lowered.y - want).abs() <= ulps(want, 16.0));
    for power in [1853, 2300] {
        let black = trim_pixel([0.005; 3], 0.005, &panel, &step(1, power, 2048));
        assert_eq!(black.y, 0.005);
        let peak = trim_pixel([100.0; 3], 100.0, &panel, &step(1, power, 2048));
        assert!((peak.y - 100.0).abs() <= ulps(100.0, 2.0), "{}", peak.y);
    }
}

/// A colour keeps its channel ratios through the tone step and its luminance through the
/// saturation step. [80, 40, 10] has Y = 48.729 (0.2627 R + 0.6780 G + 0.0593 B). Saturation
/// gain 2171 alone gives Y + 2171/2048 (C - Y) = [81.87809228515625, 39.47574853515625,
/// 7.67399072265625]; with power 1853 first, x = 0.48726436321816091, Y' = 52.01913150506401
/// and the channels [87.4064160964787, 42.141110105094112, 8.19213061155568]. Chroma
/// (max - min channel) grows by the gain exactly where there is colour.
#[test]
fn saturation_leaves_greys_fixed_and_changes_coloured_patches() {
    let panel = display(100.0);
    let colour = [80.0, 40.0, 10.0];
    let y = 48.729;
    let saturated = trim_pixel(colour, y, &panel, &step(1, 2048, 2171));
    let want = [
        81.878_092_285_156_25,
        39.475_748_535_156_25,
        7.673_990_722_656_25,
    ];
    for (got, want) in saturated.rgb.iter().zip(want) {
        assert!((got - want).abs() <= ulps(want, 8.0), "{saturated:?}");
    }
    assert_eq!((saturated.y, saturated.x), (y, None));
    let both = trim_pixel(colour, y, &panel, &step(1, 1853, 2171));
    let want = [
        87.406_416_096_478_7,
        42.141_110_105_094_112,
        8.192_130_611_555_68,
    ];
    assert!((both.y - 52.019_131_505_064_01).abs() <= ulps(52.0, 32.0));
    for (got, want) in both.rgb.iter().zip(want) {
        assert!((got - want).abs() <= ulps(want, 64.0), "{both:?}");
    }
    // Grey stays grey, exactly when its channels equal its luminance.
    for grey in [0.005, 7.5, 50.0, 100.0] {
        let out = trim_pixel([grey; 3], grey, &panel, &step(1, 2048, 2171));
        assert_eq!(out.rgb, [grey; 3]);
    }
    // Through the whole path the greys of the frame move by rounding only, the colours by
    // about 6 % of their difference from Y'.
    let (frame, crop) = frame();
    let open = mapping(600.0, &written_metadata());
    let stages = Stages {
        open: &open,
        l3: None,
        step: Some(step(27, 2048, 2171)),
    };
    let staged = map_staged(&frame, &crop, &stages, &display(600.0), keep_all());
    let before = staged.open.rgb.unwrap();
    let after = staged.full.rgb.unwrap();
    for (pixel, (before, after)) in before.iter().zip(&after).enumerate() {
        if pixel < 4 {
            for (b, a) in before.iter().zip(after) {
                assert!((a - b).abs() <= ulps(*b, 8.0), "grey {pixel}: {b} to {a}");
            }
        } else {
            assert!((after[0] - before[0]).abs() > 1e-3, "colour {pixel}");
        }
    }
    assert_eq!(staged.full.y, staged.open.y);
    let (open_chroma, chroma) = (staged.open.chroma_sum, staged.full.chroma_sum);
    assert!(open_chroma > 0.0);
    assert!(
        (chroma - 1.060_058_593_75 * open_chroma).abs() <= ulps(chroma, 16.0),
        "{open_chroma} to {chroma}"
    );
}

/// Excursions are counted before the clip: x above 1 and below 0 clip to the peak and the
/// black; pure green at 100 nits saturates to a negative red of 67.8 (1 - 2171/2048) =
/// -4.07197265625, kept unclipped.
#[test]
fn boundary_excursions_are_counted_and_kept() {
    let panel = display(100.0);
    let over = trim_pixel([120.0; 3], 120.0, &panel, &step(1, 1853, 2048));
    assert_eq!(over.x, Some((120.0 - 0.005) / 99.995));
    assert!((over.y - 100.0).abs() <= ulps(100.0, 2.0));
    let under = trim_pixel([0.001; 3], 0.001, &panel, &step(1, 1853, 2048));
    assert_eq!(under.y, 0.005);
    let green = trim_pixel([0.0, 100.0, 0.0], 67.8, &panel, &step(1, 2048, 2171));
    assert!((green.rgb[0] + 4.071_972_656_25).abs() <= ulps(4.07, 8.0));
    let mut excursions = Excursions::default();
    excursions.add(&over, &step(1, 1853, 2048));
    excursions.add(&under, &step(1, 1853, 2048));
    let inside = trim_pixel([50.0; 3], 50.0, &panel, &step(1, 1853, 2048));
    excursions.add(&inside, &step(1, 1853, 2048));
    assert_eq!(excursions.x_outside, 2);
    let (low, high) = excursions.x_range.unwrap();
    assert_eq!(
        (low, high),
        ((0.001 - 0.005) / 99.995, (120.0 - 0.005) / 99.995)
    );
    assert_eq!((excursions.negative, excursions.channel_min), (0, None));
    let mut saturated = Excursions::default();
    saturated.add(&green, &step(1, 2048, 2171));
    assert_eq!(saturated.negative, 1);
    assert_eq!(saturated.x_range, None);
    let mut total = excursions;
    total.merge(&saturated);
    assert_eq!((total.x_outside, total.negative), (2, 1));
    assert_eq!(total.x_range, excursions.x_range);
    assert_eq!(total.channel_min, Some(green.rgb[0]));
}

/// The 100-nit trim (index 1) changes the 100-nit picture and leaves 600 and 1000 nits
/// bit-identical; the 600-nit trim (index 27) acts at 600 only; an L8 at index 28 (600 nits to
/// `trim_target_nits`) and one at 48 (1000 nits) are never borrowed.
#[test]
fn the_100_nit_trim_cannot_affect_600_or_1000() {
    let (frame, crop) = frame();
    let only_100 = Trims {
        l3: None,
        l8: vec![l8(1, 1853, 2171)],
        l2: Vec::new(),
    };
    let setting_100 = setting(WRITTEN, &only_100, &displays());
    assert_eq!(setting_100.steps, [Some(step(1, 1853, 2171)), None, None]);
    let neighbours = Trims {
        l3: None,
        l8: vec![l8(28, 1853, 2171), l8(48, 1853, 2171)],
        l2: Vec::new(),
    };
    let borrowed = setting(WRITTEN, &neighbours, &displays());
    assert_eq!(borrowed.steps, [None, None, None]);
    assert_eq!(borrowed.ignored.len(), 2);
    assert!(borrowed.ignored[0].starts_with("L8 index 28 (power 1853 saturation_gain 2171)"));
    let auto = setting(WRITTEN, &auto(), &displays());
    assert_eq!(
        auto.steps,
        [Some(step(1, 1853, 2171)), Some(step(27, 2048, 2171)), None]
    );
    for (panel, peak) in PANELS.into_iter().enumerate() {
        let open = mapping(peak, &written_metadata());
        let stages = Stages {
            open: &open,
            l3: None,
            step: setting_100.steps[panel],
        };
        let staged = map_staged(&frame, &crop, &stages, &display(peak), keep_all());
        if panel == 0 {
            assert_ne!(staged.full.y, staged.open.y);
            assert_ne!(staged.full.rgb, staged.open.rgb);
        } else {
            assert_eq!(staged.full.y, staged.open.y, "{peak} nits");
            assert_eq!(staged.full.rgb, staged.open.rgb, "{peak} nits");
        }
    }
}

/// L2 alone, however far from neutral, sets no step and leaves the proxy L1 alone; it is
/// listed as ignored.
#[test]
fn an_l2_only_change_has_no_effect() {
    let l2_only = Trims {
        l3: None,
        l8: Vec::new(),
        l2: vec![L2Trim {
            trim_power: 1500,
            trim_saturation_gain: 2600,
            trim_slope: 2300,
            ..L2Trim::neutral(2081)
        }],
    };
    let none = Trims {
        l3: None,
        l8: Vec::new(),
        l2: Vec::new(),
    };
    let with_l2 = setting(WRITTEN, &l2_only, &displays());
    let without = setting(WRITTEN, &none, &displays());
    assert_eq!((with_l2.l1, &with_l2.steps), (without.l1, &without.steps));
    assert_eq!(with_l2.problem, None);
    assert_eq!(
        with_l2.ignored,
        ["L2 target 2081 (slope 2300 power 1500 saturation_gain 2600): L2 is never applied"]
    );
    assert!(without.ignored.is_empty());
}

/// An applied L8 with a non-neutral slope, offset, chroma weight or ms weight is refused; the
/// same trim on a panel the run lacks is only listed as ignored.
#[test]
fn unsupported_l8_fields_are_refused_only_when_applied() {
    type Change = fn(&mut L8Trim);
    let fields: [(&str, Change); 4] = [
        ("slope", |trim| trim.trim_slope = 2100),
        ("offset", |trim| trim.trim_offset = 2000),
        ("chroma_weight", |trim| trim.trim_chroma_weight = 1900),
        ("ms_weight", |trim| trim.ms_weight = 2049),
    ];
    for (name, change) in fields {
        let mut trim = l8(1, 1853, 2171);
        change(&mut trim);
        let trims = Trims {
            l3: None,
            l8: vec![trim],
            l2: Vec::new(),
        };
        let applied = setting(WRITTEN, &trims, &[display(100.0)]);
        let problem = applied.problem.expect("refused");
        assert!(
            problem.contains(&format!("non-neutral {name}")),
            "{problem}"
        );
        assert!(!problem.contains(','), "{problem}");
        let elsewhere = setting(WRITTEN, &trims, &[display(600.0), display(1000.0)]);
        assert_eq!(elsewhere.problem, None, "{name}");
        assert!(elsewhere.ignored[0].contains("its 100-nit panel is not in --panels"));
    }
    // Power and saturation gain are what the model applies.
    assert_eq!(setting(WRITTEN, &auto(), &displays()).problem, None);
}

/// L3 min is listed as reported, not applied, with every ignored L8 and L2.
#[test]
fn ignored_fields_are_listed() {
    let ignored = setting(WRITTEN, &auto(), &[display(1000.0)]).ignored;
    assert_eq!(
        ignored,
        [
            "L3 min +678 (reported, not applied)",
            "L8 index 1 (power 1853 saturation_gain 2171): its 100-nit panel is not in --panels",
            "L8 index 27 (saturation_gain 2171): its 600-nit panel is not in --panels",
            "L2 target 2081 (saturation_gain 2171): L2 is never applied",
        ]
    );
}

/// The open curve's own black and peak come back through libplacebo's f32 PQ a hair off the
/// panel limits (curves_tests row J: spline black 0.00499998825 for 0.005). That rounding is
/// not an excursion: it lies within the `AT_LIMIT` band the statistics use (0.1% of the
/// limit), and its x reads as 0 or 1. A value outside the band still counts, with its raw x.
#[test]
fn f32_rounding_at_the_panel_limits_is_not_an_excursion() {
    let auto_100 = step(1, 1853, 2171);
    let panel = display(100.0);
    // f32 rounding size: one f32 ulp of 0.005 is 4.7e-10, of 100 is 7.6e-6.
    let under_black = 0.004_999_988_25;
    let over_peak = 100.000_007_6;
    let curve_black = mapping(100.0, &written_metadata()).displayed_nits(0.0);
    assert!((curve_black / 0.005 - 1.0).abs() < 1e-3, "{curve_black}");
    let at_black = trim_pixel([under_black; 3], under_black, &panel, &auto_100);
    assert_eq!(at_black.x, Some(0.0));
    let at_peak = trim_pixel([over_peak; 3], over_peak, &panel, &auto_100);
    assert_eq!(at_peak.x, Some(1.0));
    let mut excursions = Excursions::default();
    for trimmed in [
        at_black,
        at_peak,
        trim_pixel([curve_black; 3], curve_black, &panel, &auto_100),
    ] {
        excursions.add(&trimmed, &auto_100);
    }
    assert_eq!(excursions.x_outside, 0);
    assert_eq!(excursions.x_range, Some((0.0, 1.0)));
    // Just past the band on either side: counted, x kept raw.
    let below = 0.005 * (1.0 - 2e-3);
    let above = 100.0 * (1.0 + 2e-3);
    let mut real = Excursions::default();
    for y in [below, above] {
        real.add(&trim_pixel([y; 3], y, &panel, &auto_100), &auto_100);
    }
    assert_eq!(real.x_outside, 2);
    assert_eq!(
        real.x_range,
        Some(((below - 0.005) / 99.995, (above - 0.005) / 99.995))
    );
}
