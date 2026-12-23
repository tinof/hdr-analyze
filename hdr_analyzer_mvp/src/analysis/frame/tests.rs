use super::*;
use crate::analysis::hlg::ChromaSiting;

#[test]
fn full_precision_mean_uses_sum_and_count() {
    assert_eq!(mean_or_zero(1.5, 3), 0.5);
    assert_eq!(mean_or_zero(123.0, 0), 0.0);
}

#[test]
fn low_percentile_rejects_only_the_configured_dark_tail() {
    let mut histogram = [0u64; PQ_HIST_BINS];
    histogram[2] = 1;
    histogram[51] = 999;

    assert_eq!(low_percentile_pq(&histogram, 0.0), 2.0 / 4095.0);
    assert_eq!(low_percentile_pq(&histogram, 0.1), 51.0 / 4095.0);
    assert_eq!(low_percentile_pq(&[0; PQ_HIST_BINS], 0.1), 0.0);
}

#[test]
fn mean_nits_averages_in_linear_light() {
    assert_eq!(mean_nits_from_pq_hist(&[0; PQ_HIST_BINS]), 0.0);

    // 12-bit PQ 2081 is about 100 nits and 3079 about 1000 nits.
    let mut histogram = [0u64; PQ_HIST_BINS];
    histogram[3079] = 10;
    let peak = pq_to_nits(3079.0 / 4095.0);
    assert!((mean_nits_from_pq_hist(&histogram) - peak).abs() < 1e-9);

    histogram[2081] = 30;
    let expected = (10.0 * peak + 30.0 * pq_to_nits(2081.0 / 4095.0)) / 40.0;
    assert!((mean_nits_from_pq_hist(&histogram) - expected).abs() < 1e-9);
    // The PQ-domain mean would give far less than the linear mean.
    let pq_mean = (10.0 * 3079.0 + 30.0 * 2081.0) / 40.0 / 4095.0;
    assert!(pq_to_nits(pq_mean) < 0.6 * expected);
}

/// A 10-bit planar 4:2:0 frame: luma `luma(x, y)`, chroma `chroma(cx, cy)` (Cb, Cr codes).
fn planar_frame(
    width: u32,
    height: u32,
    luma: impl Fn(u32, u32) -> u16,
    chroma: impl Fn(u32, u32) -> (u16, u16),
) -> frame::Video {
    let mut frame = frame::Video::new(ffmpeg_next::format::Pixel::YUV420P10LE, width, height);
    for plane in 0..3 {
        let stride = frame.stride(plane);
        let (w, h) = if plane == 0 {
            (width, height)
        } else {
            (width / 2, height / 2)
        };
        let data = frame.data_mut(plane);
        for y in 0..h {
            for x in 0..w {
                let code = match plane {
                    0 => luma(x, y),
                    1 => chroma(x, y).0,
                    _ => chroma(x, y).1,
                };
                let offset = y as usize * stride + x as usize * 2;
                data[offset..offset + 2].copy_from_slice(&code.to_le_bytes());
            }
        }
    }
    frame
}

fn light_options(transfer_function: TransferFunction) -> FrameAnalysisOptions<'static> {
    FrameAnalysisOptions {
        denoise_mode: "none",
        transfer_function,
        hlg_composer: Composer::Preset,
        chroma_siting: ChromaSiting::Left,
        peak_domain: PeakDomain::MaxRgb,
        min_percentile: 0.1,
        peak_estimator: PeakEstimator::Max,
        peak_percentile: 99.99,
        dump_max_rgb: false,
    }
}

/// BT.2020 luminance in nits of a pixel's codes: the BT.2020 NCL inverse in f64 (written out
/// here, not `reduced_set::pq_rgb`), each component clamped and through the exact f64 EOTF.
fn reference_light_nits(y_code: u16, cb_code: u16, cr_code: u16) -> f64 {
    let y = (f64::from(y_code) - 64.0) / 876.0;
    let cb = (f64::from(cb_code) - 512.0) / 896.0;
    let cr = (f64::from(cr_code) - 512.0) / 896.0;
    let red = y + 1.4746 * cr;
    let blue = y + 1.8814 * cb;
    let green = (y - 0.2627 * red - 0.0593 * blue) / 0.6780;
    let eotf = |component: f64| pq_to_nits(component.clamp(0.0, 1.0));
    0.2627 * eotf(red) + 0.6780 * eotf(green) + 0.0593 * eotf(blue)
}

#[test]
fn frame_luminance_is_the_linear_mean_inside_the_crop() {
    // 64x48: 10000-nit bars in rows 0-7 and 40-47; between them neutral grey (Y' 500) on the
    // left half and a saturated colour on the right half.
    const NEUTRAL: (u16, u16, u16) = (500, 512, 512);
    const SATURATED: (u16, u16, u16) = (530, 400, 684);
    let frame = planar_frame(
        64,
        48,
        |x, y| match y {
            8..40 if x >= 32 => SATURATED.0,
            8..40 => NEUTRAL.0,
            _ => 940,
        },
        |cx, cy| {
            if (4..20).contains(&cy) && cx >= 16 {
                (SATURATED.1, SATURATED.2)
            } else {
                (512, 512)
            }
        },
    );
    let neutral = reference_light_nits(NEUTRAL.0, NEUTRAL.1, NEUTRAL.2);
    let saturated = reference_light_nits(SATURATED.0, SATURATED.1, SATURATED.2);
    let bars = reference_light_nits(940, 512, 512);
    let crop = |x, y, width, height| CropRect {
        x,
        y,
        width,
        height,
    };
    let measure = |rect: CropRect, transfer: TransferFunction| {
        analyze_native_frame_cropped(&frame, &rect, &light_options(transfer))
            .expect("CPU analysis")
            .l1
    };
    let assert_nits = |label: &str, nits: Option<f64>, expected: f64| {
        let nits = nits.expect("a PQ light level");
        assert!(
            (nits - expected).abs() <= 2e-4 * expected,
            "{label}: {nits} nits vs {expected}"
        );
    };

    // The bars outside the crop are not averaged in.
    let inside = measure(crop(0, 8, 64, 32), TransferFunction::Pq);
    assert_nits(
        "inside the crop",
        inside.luminance_nits,
        (neutral + saturated) / 2.0,
    );
    let whole = measure(crop(0, 0, 64, 48), TransferFunction::Pq);
    // 16 of the 48 rows are bars; the other 32 split between grey and the colour.
    let with_bars = (bars + neutral + saturated) / 3.0;
    assert_nits("whole frame", whole.luminance_nits, with_bars);
    assert!(with_bars > 10.0 * (neutral + saturated) / 2.0);

    // A saturated colour reads below its max-RGB frame average (fall_nits).
    let colour = measure(crop(32, 8, 32, 32), TransferFunction::Pq);
    assert_nits("saturated", colour.luminance_nits, saturated);
    assert!(colour.fall_nits > 1.5 * saturated, "{colour:?}");
    // Neutral grey: the light level is the EOTF of Y' (R' = G' = B').
    let grey = measure(crop(0, 8, 32, 32), TransferFunction::Unknown);
    assert_nits("neutral", grey.luminance_nits, pq_to_nits(436.0 / 876.0));

    // HLG has no light level, with pixels or without; an empty PQ crop reads 0.
    assert_eq!(
        measure(crop(0, 8, 64, 32), TransferFunction::Hlg).luminance_nits,
        None
    );
    assert_eq!(
        measure(crop(0, 0, 0, 0), TransferFunction::Hlg).luminance_nits,
        None
    );
    assert_eq!(
        measure(crop(0, 0, 0, 0), TransferFunction::Pq).luminance_nits,
        Some(0.0)
    );
}

/// Rayon nests the parts of a frame on one worker, as deep as chance has it, and a worker has
/// 2 MiB of stack. With the histograms built on the stack the test build needed more than 1 MiB
/// (E1.5); an overflow aborts the whole test run. In PQ grey rows at eight levels take turns, so
/// each level fills one bin with an eighth of the pixels. The Profile 8.4 decode of HLG reads
/// neighbouring rows, so that frame is one even grey, which fills one bin.
#[test]
fn a_frame_is_measured_on_a_small_stack() {
    const WIDTH: u32 = 16;
    const HEIGHT: u32 = 2048;
    const LEVELS: [u16; 8] = [100, 200, 300, 400, 500, 600, 700, 800];
    const PIXELS: u64 = (WIDTH * HEIGHT) as u64;
    let grey =
        |level: fn(u32) -> u16| planar_frame(WIDTH, HEIGHT, |_, y| level(y), |_, _| (512, 512));
    let rows = grey(|y| LEVELS[y as usize % LEVELS.len()]);
    let even = grey(|_| 500);
    let crop = CropRect {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .stack_size(256 << 10)
        .build()
        .unwrap();
    let filled_bins = |frame: &frame::Video, transfer_function| -> Vec<(usize, u64)> {
        let options = light_options(transfer_function);
        let analysis = pool.install(|| analyze_native_frame_cropped(frame, &crop, &options));
        let histogram = analysis.unwrap().pq_hist;
        let filled = histogram.into_iter().enumerate();
        filled.filter(|&(_, count)| count > 0).collect()
    };
    // Grey has max-RGB equal to its limited-range luma, (code - 64) / 876.
    let expected = LEVELS.map(|code| {
        let bin = (f64::from(code) - 64.0) / 876.0 * 4095.0;
        (bin.round() as usize, PIXELS / LEVELS.len() as u64)
    });
    for _ in 0..50 {
        assert_eq!(filled_bins(&rows, TransferFunction::Pq), expected);
        let hlg = filled_bins(&even, TransferFunction::Hlg);
        assert!(matches!(hlg[..], [(_, PIXELS)]), "{hlg:?}");
    }
}
