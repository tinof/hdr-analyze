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

/// Pseudo-random 16-bit codes (splitmix64), biased towards the codes where the PQ-path light
/// clamps or saturates; some carry bits above the 10-bit code, which every reader masks off.
struct Codes(u64);

impl Codes {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn code(&mut self) -> u16 {
        let value = self.next();
        match value % 8 {
            0 => 0,
            1 => 1023,
            2 => 64,
            3 => 940,
            4 => (value >> 16) as u16,
            _ => (value >> 16) as u16 & 0x03FF,
        }
    }
}

/// A 10-bit 4:2:0 frame whose planes hold pseudo-random codes in every byte pair, the stride
/// padding included, so a crop past the frame edge reads known values.
fn random_frame(width: u32, height: u32, seed: u64) -> frame::Video {
    let mut codes = Codes(seed);
    let mut frame = frame::Video::new(ffmpeg_next::format::Pixel::YUV420P10LE, width, height);
    for plane in 0..3 {
        for pair in frame.data_mut(plane).chunks_exact_mut(2) {
            pair.copy_from_slice(&codes.code().to_le_bytes());
        }
    }
    frame
}

/// The fixed-point light sum and the pixel count of a crop, pixel by pixel from the per-pixel
/// definition (`pq_rgb`, then `light_fixed_point`): every pixel of the crop rect whose luma
/// code and both chroma codes lie inside their planes, on the luma plane `luma`.
fn per_pixel_light(frame: &frame::Video, luma: &[u8], rect: &CropRect) -> (u64, u64) {
    use super::light::light_fixed_point;
    use super::reduced_set::pq_rgb;

    let code = |data: &[u8], offset: usize| {
        data.get(offset..offset + 2)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]) & 0x03FF)
    };
    let (mut sum, mut count) = (0u64, 0u64);
    for y in rect.y as usize..(rect.y + rect.height) as usize {
        for x in rect.x as usize..(rect.x + rect.width) as usize {
            let codes = (
                code(luma, y * frame.stride(0) + x * 2),
                code(frame.data(1), (y / 2) * frame.stride(1) + (x / 2) * 2),
                code(frame.data(2), (y / 2) * frame.stride(2) + (x / 2) * 2),
            );
            if let (Some(y_code), Some(cb_code), Some(cr_code)) = codes {
                sum += light_fixed_point(PQ_EOTF_LUT.as_slice(), pq_rgb(y_code, cb_code, cr_code));
                count += 1;
            }
        }
    }
    (sum, count)
}

/// The frame light level is the mean of the per-pixel fixed-point light over exactly the
/// pixels the analysis counts, bit for bit: odd crop origins and sizes, crops of one pixel,
/// empty crops, crops on and past the frame edge, both frame parities, and the median3 luma.
#[test]
fn frame_light_level_is_the_per_pixel_sum_bit_for_bit() {
    let crop = |x, y, width, height| CropRect {
        x,
        y,
        width,
        height,
    };
    for (width, height, seed) in [(150, 38, 1), (141, 37, 2)] {
        let frame = random_frame(width, height, seed);
        let in_frame = [
            ("full", crop(0, 0, width, height)),
            ("odd origin, odd size", crop(3, 5, 31, 17)),
            ("odd origin, even size", crop(1, 1, 130, 20)),
            ("even origin, odd size", crop(2, 4, 131, 9)),
            ("one pixel, odd", crop(1, 1, 1, 1)),
            ("one pixel, even", crop(2, 2, 1, 1)),
            ("two pixels from odd x", crop(5, 3, 2, 1)),
            ("one column", crop(7, 0, 1, height)),
            ("one row", crop(0, 7, width, 1)),
            ("right and bottom edge", crop(width - 7, height - 5, 7, 5)),
            ("last column", crop(width - 1, 0, 1, height)),
        ];
        for (label, rect) in in_frame {
            let (sum, count) = per_pixel_light(&frame, frame.data(0), &rect);
            assert_eq!(count, u64::from(rect.width * rect.height), "{label}");
            let measured =
                analyze_native_frame_cropped(&frame, &rect, &light_options(TransferFunction::Pq))
                    .expect("CPU analysis")
                    .l1
                    .luminance_nits
                    .expect("a PQ light level");
            assert_eq!(
                measured.to_bits(),
                mean_luminance_nits(sum, count).to_bits(),
                "{label} on {width}x{height}: {measured} vs {}",
                mean_luminance_nits(sum, count)
            );
        }

        // Past the right and bottom edge: the stride padding counts as long as its codes lie
        // inside the planes; rows below the planes do not.
        let past = crop(width - 5, height - 3, 40, 10);
        let (sum, count) = per_pixel_light(&frame, frame.data(0), &past);
        assert!(count > 15 && count < 400, "past the edge: {count} pixels");
        for transfer in [TransferFunction::Pq, TransferFunction::Unknown] {
            let measured = analyze_native_frame_cropped(&frame, &past, &light_options(transfer))
                .expect("CPU analysis")
                .l1
                .luminance_nits;
            assert_eq!(
                measured.map(f64::to_bits),
                Some(mean_luminance_nits(sum, count).to_bits()),
                "past the edge, {transfer:?}"
            );
        }

        // Empty crops at odd origins: 0 for PQ, no light level for HLG.
        for rect in [crop(3, 5, 0, 7), crop(5, 3, 9, 0)] {
            for (transfer, expected) in [
                (TransferFunction::Pq, Some(0.0)),
                (TransferFunction::Hlg, None),
            ] {
                let measured =
                    analyze_native_frame_cropped(&frame, &rect, &light_options(transfer))
                        .expect("CPU analysis")
                        .l1
                        .luminance_nits;
                assert_eq!(measured, expected, "{rect:?} {transfer:?}");
            }
        }

        // median3 reads the denoised luma: the oracle over the denoised plane, not the raw one.
        let rect = crop(1, 3, width - 4, height - 6);
        let options = FrameAnalysisOptions {
            denoise_mode: "median3",
            ..light_options(TransferFunction::Pq)
        };
        let denoised = apply_median3_denoise(frame.data(0), frame.stride(0), &rect);
        let (sum, count) = per_pixel_light(&frame, &denoised, &rect);
        let (raw_sum, raw_count) = per_pixel_light(&frame, frame.data(0), &rect);
        assert_eq!(count, raw_count);
        assert_ne!(sum, raw_sum, "median3 changes the luma");
        let measured = analyze_native_frame_cropped(&frame, &rect, &options)
            .expect("CPU analysis")
            .l1
            .luminance_nits
            .expect("a PQ light level");
        assert_eq!(
            measured.to_bits(),
            mean_luminance_nits(sum, count).to_bits(),
            "median3 on {width}x{height}"
        );
        assert_ne!(
            measured.to_bits(),
            mean_luminance_nits(raw_sum, raw_count).to_bits()
        );
    }
}
