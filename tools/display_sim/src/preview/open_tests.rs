//! Checkpoint 2 of docs/DISPLAY_PREVIEW_PLAN.md at the pixel level. The expected values are
//! display_sim's own histogram path (`sim::Response`, validated against the standalone
//! libplacebo oracle in `curves_tests.rs`), the WS7 gate's printed numbers
//! (docs/ROADMAP_LOG.md "WS7 (Open)", as in `gate_tests.rs`), and the luminance ratio's
//! hand-derivable properties.

use super::*;
use crate::curves::{nits_to_pq, Curve, Metadata};
use crate::hist::BINS;
use crate::preview::convert::{luminance, pq_eotf};
use crate::sim::Response;

fn display(panel: f64) -> Display {
    Display {
        source_black_nits: 0.005,
        panel_black_nits: 0.005,
        panel_peak_nits: panel,
    }
}

fn code(nits: f64) -> f64 {
    4095.0 * nits_to_pq(nits)
}

fn mapping(panel: f64, max_code: f64, avg_code: f64) -> Mapping {
    Mapping::new(
        Curve::Spline,
        &display(panel),
        &Metadata { max_code, avg_code },
    )
    .unwrap()
}

/// The scalar path against display_sim on identical PQ bins: a neutral ramp through every one
/// of the 4096 bins agrees within 1e-6 nits, on all three curves and panels, for the fixture's
/// written L1 (3697 / 2076) and a dark shot's (2081 / 819).
#[test]
fn a_neutral_ramp_matches_the_simulator_at_every_bin() {
    for curve in Curve::ALL {
        for panel in [100.0, 600.0, 1000.0] {
            for (max_code, avg_code) in [(3697.0, 2076.0), (2081.0, 819.0)] {
                let metadata = Metadata { max_code, avg_code };
                let response = Response::new(curve, &display(panel), &metadata).unwrap();
                let mapping = Mapping::new(curve, &display(panel), &metadata).unwrap();
                assert_eq!(response.bins.len(), BINS);
                for (bin, &want) in response.bins.iter().enumerate() {
                    let nits = pq_eotf(bin as f64 / 4095.0);
                    let got = displayed_luminance(&mapping, nits);
                    let (rgb, y) = displayed_rgb(&mapping, [nits; 3]);
                    for value in [got, y, rgb[0], rgb[1], rgb[2]] {
                        assert!(
                            (value - want).abs() <= 1e-6,
                            "{} {panel} nits, L1 {max_code}/{avg_code}, bin {bin}: {value} against {want}",
                            curve.name()
                        );
                    }
                }
            }
        }
    }
}

/// Zero maps to neutral display black on all channels; a colour keeps its channel ratios and
/// its luminance becomes the curve's output.
#[test]
fn the_luminance_ratio_keeps_colour_and_maps_zero_to_black() {
    let mapping = mapping(600.0, 3697.0, 2076.0);
    let (black, y) = displayed_rgb(&mapping, [0.0; 3]);
    assert!((y - 0.005).abs() < 1e-6, "display black {y}");
    assert_eq!(black, [y; 3]);
    let source = [800.0, 300.0, 50.0];
    let (rgb, y) = displayed_rgb(&mapping, source);
    assert!((rgb[0] / rgb[1] - 800.0 / 300.0).abs() < 1e-12);
    assert!((rgb[2] / rgb[1] - 50.0 / 300.0).abs() < 1e-12);
    assert!((luminance(rgb) - y).abs() < 1e-9 * y);
    assert_eq!(y, displayed_luminance(&mapping, luminance(source)));
}

fn frame(pixels: &[[f64; 3]], width: usize) -> LinearFrame {
    LinearFrame {
        width,
        height: pixels.len() / width,
        rgb: pixels.to_vec(),
        counts: Default::default(),
    }
}

fn change_pct(reference: f64, candidate: f64) -> f64 {
    (candidate / reference - 1.0) * 100.0
}

/// L1 max above the 1000-nit panel peak: +75 and +140 codes over a 1000-nit shot move grey
/// pixels at 10 / 100 / 200 / 1000 nits by the WS7 gate's printed spline changes (within 0.06
/// percentage points), the highlights most; the source pixels are the same, only L1 differs.
#[test]
fn l1_max_above_the_panel_peak_moves_the_highlights() {
    let levels = [10.0, 100.0, 200.0, 1000.0];
    let pixels: Vec<[f64; 3]> = levels.iter().map(|&nits| [nits; 3]).collect();
    let source = frame(&pixels, 4);
    let crop = Crop {
        x: 0,
        y: 0,
        width: 4,
        height: 1,
    };
    let shot = code(1000.0);
    let reference = map_frame(
        &source,
        &crop,
        &mapping(1000.0, shot, code(10.0)),
        &display(1000.0),
        false,
    );
    for (offset, printed) in [
        (75.0, [-3.5, -5.9, -7.8, -14.6]),
        (140.0, [-6.5, -10.4, -13.6, -24.4]),
    ] {
        let candidate = map_frame(
            &source,
            &crop,
            &mapping(1000.0, shot + offset, code(10.0)),
            &display(1000.0),
            false,
        );
        for (index, printed) in printed.iter().enumerate() {
            let got = change_pct(reference.active_y[index], candidate.active_y[index]);
            assert!(
                (got - printed).abs() <= 0.06,
                "+{offset} at {} nits: {got:.4}% against the printed {printed}%",
                levels[index]
            );
        }
    }
}

/// A 600-nit shot on a 1000-nit display: L1 max +75 or +140 codes stays below the panel peak,
/// so every pixel, coloured or not, displays exactly as before.
#[test]
fn l1_max_below_the_panel_peak_changes_no_pixel() {
    let pixels = [
        [0.0; 3],
        [5.0; 3],
        [120.0, 40.0, 10.0],
        [600.0; 3],
        [550.0, 610.0, 20.0],
        [0.01, 0.02, 0.03],
    ];
    let source = frame(&pixels, 3);
    let crop = Crop {
        x: 0,
        y: 0,
        width: 3,
        height: 2,
    };
    let shot = code(600.0);
    let run = |max_code: f64| {
        map_frame(
            &source,
            &crop,
            &mapping(1000.0, max_code, code(10.0)),
            &display(1000.0),
            true,
        )
    };
    let reference = run(shot);
    for offset in [75.0, 140.0] {
        let candidate = run(shot + offset);
        assert_eq!(candidate.rgb, reference.rgb, "+{offset}");
        assert_eq!(candidate.active_y, reference.active_y, "+{offset}");
    }
    // Crossing the peak (+300 codes) changes the picture.
    assert_ne!(run(shot + 300.0).rgb, reference.rgb);
}

/// Only the active area enters the statistics; a saturated channel above the peak is counted,
/// and so is a colour the SDR transform clips.
#[test]
fn the_crop_masks_the_statistics_and_clips_are_counted() {
    // Row 0 is a bar; row 1 holds a grey and a saturated green whose G exceeds a 100-nit peak
    // once mapped (its luminance stays below the peak).
    let pixels = [[0.0; 3], [0.0; 3], [50.0; 3], [0.0, 140.0, 0.0]];
    let source = frame(&pixels, 2);
    let crop = Crop {
        x: 0,
        y: 1,
        width: 2,
        height: 1,
    };
    let mapped = map_frame(
        &source,
        &crop,
        &mapping(100.0, code(100.0), code(10.0)),
        &display(100.0),
        true,
    );
    assert_eq!(mapped.active_y.len(), 2);
    assert_eq!(mapped.rgb.as_ref().unwrap().len(), 4);
    assert_eq!(mapped.over_peak, 1);
    // Pure BT.2020 green lies outside BT.709 (negative red and blue): clipped in SDR.
    assert_eq!(mapped.sdr_clipped, 1);
}

#[test]
fn pq_rounding_at_white_does_not_count_as_clipping() {
    let mut frame = MappedFrame::default();
    // Neutral white at a 600-nit target, from the f32 curve oracle and the CLI.
    for y in [600.007385, 600.001708984375] {
        frame.push(true, [y; 3], y, 600.0);
    }
    assert_eq!((frame.over_peak, frame.sdr_clipped), (0, 0));
    assert_eq!(frame.active_y[0], 600.007385);
    frame.push(true, [601.0, 600.0, 600.0], 600.2627, 600.0);
    assert_eq!((frame.over_peak, frame.sdr_clipped), (1, 1));
    assert!(sdr::to_sdr([0.0, 1.0, 0.0], 600.0).1);
}
