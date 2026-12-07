use super::*;
use crate::analysis::histogram::nits_to_pq;
use crate::analysis::hlg::{downsample_luma, upsample_chroma, ChromaSiting};

#[test]
fn pq_lut_matches_limited_range_contract() {
    let lut = build_transfer_lut(TransferFunction::Pq, Composer::Preset);
    assert_eq!(lut.len(), 1024);
    assert_eq!(lut[0], 0.0);
    assert_eq!(lut[64], 0.0);
    assert!((f64::from(lut[502]) - 0.5).abs() < 1.0e-6);
    assert_eq!(lut[940], 1.0);
    assert_eq!(lut[1023], 1.0);
}

#[test]
fn hlg_lut_is_monotonic_and_peak_limited() {
    let lut = build_transfer_lut(TransferFunction::Hlg, Composer::Preset);
    // The DV 8.4 curve has a ~3e-7 PQ seam at the 910/911 piece boundary.
    assert!(lut
        .windows(2)
        .all(|pair| f64::from(pair[1]) >= f64::from(pair[0]) - 1.0e-6));
    let source_max = (3079.0_f64 / 4095.0) as f32;
    assert_eq!(lut[940], source_max);
    assert_eq!(lut[1023], source_max);
    assert!(lut.iter().all(|&pq| pq <= source_max));
}

#[test]
fn hlg_transfer_lut_equals_dovi84_lut_bit_exactly() {
    for composer in Composer::ALL {
        let lut = build_transfer_lut(TransferFunction::Hlg, composer);
        let reference = dovi84_pq_lut(composer);
        assert_eq!(lut.len(), reference.len());
        for (code, (&gpu, &cpu)) in lut.iter().zip(reference.iter()).enumerate() {
            assert_eq!(gpu.to_bits(), cpu.to_bits(), "{composer:?} code {code}");
        }
    }
}

/// Line-by-line transcription of `dovi84_reshape_chroma` as `compose_chroma` in
/// kernels.cu calls it, reading the flat parameter buffer by the kernel's offsets.
fn kernel_composed(params: &[f32], mmr_luma: u16, cb_code: u16, cr_code: u16) -> [f32; 2] {
    let reshape = |mmr: &[f32], y: f32, u: f32, v: f32| {
        let (yu, yv, uv) = (y * u, y * v, u * v);
        let x = [y, u, v, yu, yv, uv, yu * v];
        let mut s = mmr[0];
        for order in 0..MMR_MAX_ORDER {
            for (term, &value) in x.iter().enumerate() {
                let mut p = value;
                if order >= 1 {
                    p = value * value;
                }
                if order == 2 {
                    p *= value;
                }
                s += mmr[1 + order * MMR_TERMS + term] * p;
            }
        }
        s.max(params[DOVI_CHROMA_CLAMP])
            .min(params[DOVI_CHROMA_CLAMP + 1])
    };
    let (y, u, v) = (
        f32::from(mmr_luma) / 1023.0,
        f32::from(cb_code) / 1023.0,
        f32::from(cr_code) / 1023.0,
    );
    [
        reshape(&params[DOVI_MMR_CB..], y, u, v),
        reshape(&params[DOVI_MMR_CR..], y, u, v),
    ]
}

/// Transcription of `dovi84_max_rgb_composed` in kernels.cu.
fn kernel_max_rgb_composed(params: &[f32], y_code: u16, composed: [f32; 2]) -> f32 {
    let cb = composed[0] - params[DOVI_CHROMA_OFFSET];
    let cr = composed[1] - params[DOVI_CHROMA_OFFSET + 1];
    let luma = params[usize::from(y_code)];
    let m = &params[DOVI_YCC..];
    let red = luma + m[0] * cb + m[1] * cr;
    let green = luma + m[2] * cb + m[3] * cr;
    let blue = luma + m[4] * cb + m[5] * cr;
    red.max(green)
        .max(blue)
        .max(params[DOVI_SOURCE_RANGE])
        .min(params[DOVI_SOURCE_RANGE + 1])
}

/// Transcription of `downsample_luma` in kernels.cu (signed arithmetic, as there).
fn kernel_downsample(luma: &[u16], width: i32, height: i32, cx: i32, cy: i32) -> u16 {
    let code = |x: i32, y: i32| u32::from(luma[(y * width + x) as usize]);
    let mut x = 2 * cx;
    let left = (x - 1).max(0);
    let right = (x + 1).min(width - 1);
    x = x.min(width - 1);
    let rows: [u32; 2] = std::array::from_fn(|k| {
        let y = (2 * cy + k as i32).min(height - 1);
        (code(left, y) + 2 * code(x, y) + code(right, y) + 2) >> 2
    });
    ((rows[0] + rows[1] + 1) >> 1) as u16
}

/// Transcription of `chroma_taps` in kernels.cu.
fn kernel_taps(pos: i32, len: i32, centred: bool) -> (i32, f32, i32, f32) {
    let j = (pos / 2).min(len - 1);
    let last = len - 1;
    match (centred, pos & 1) {
        (false, 0) => (j, 1.0, j, 0.0),
        (false, _) => (j, 0.5, (j + 1).min(last), 0.5),
        (true, 0) => (j, 0.75, (j - 1).max(0), 0.25),
        (true, _) => (j, 0.75, (j + 1).min(last), 0.25),
    }
}

/// Transcription of `upsample_chroma` in kernels.cu, on the interleaved composed buffer.
#[allow(clippy::too_many_arguments)]
fn kernel_upsample(
    composed: &[f32],
    component: i32,
    (cx0, cy0, rect_width): (i32, i32, i32),
    chroma_width: i32,
    chroma_height: i32,
    centred: bool,
    x: i32,
    y: i32,
) -> f32 {
    let (c0, cw0, c1, cw1) = kernel_taps(x, chroma_width, false);
    let (r0, rw0, r1, rw1) = kernel_taps(y, chroma_height, centred);
    let at = |cx: i32, cy: i32| {
        composed[(2 * ((cy - cy0) * rect_width + (cx - cx0)) + component) as usize]
    };
    let row0 = cw0 * at(c0, r0) + cw1 * at(c1, r0);
    let row1 = cw0 * at(c0, r1) + cw1 * at(c1, r1);
    rw0 * row0 + rw1 * row1
}

#[test]
fn dovi84_kernel_params_reproduce_the_cpu_decoder_bit_exactly() {
    for composer in Composer::ALL {
        let decoder = dovi84_decoder(composer);
        let params = build_dovi84_params(decoder);
        assert_eq!(params.len(), DOVI_PARAM_WORDS);
        for mmr_luma in (0..1024_u16).step_by(7) {
            for cb in (0..1024_u16).step_by(31) {
                for cr in (0..1024_u16).step_by(29) {
                    let cpu = decoder.composed_chroma(mmr_luma, &decoder.chroma(cb, cr));
                    let kernel = kernel_composed(&params, mmr_luma, cb, cr);
                    assert_eq!(
                        cpu.map(f32::to_bits),
                        kernel.map(f32::to_bits),
                        "{composer:?} codes ({mmr_luma}, {cb}, {cr})"
                    );
                    // The pixel's own luma differs from the MMR's in general.
                    let y = 1023 - mmr_luma;
                    assert_eq!(
                        decoder.max_rgb_pq_composed(y, cpu).to_bits(),
                        kernel_max_rgb_composed(&params, y, kernel).to_bits(),
                        "{composer:?} pixel {y} with composed chroma of ({mmr_luma}, {cb}, {cr})"
                    );
                }
            }
        }
    }
}

/// The kernels' spatial decode (pre-pass rectangle, down-sampling, taps, upsampling) equals
/// the CPU's building blocks pixel for pixel, on even and odd frames, both chroma
/// locations and crops at and away from the frame edge.
#[test]
fn dovi84_kernel_spatial_decode_matches_the_cpu() {
    for composer in Composer::ALL {
        let decoder = dovi84_decoder(composer);
        let params = build_dovi84_params(decoder);
        for (width, height) in [(10_i32, 6_i32), (9, 5)] {
            let (chroma_width, chroma_height) = ((width + 1) / 2, (height + 1) / 2);
            let mut state = 0x2545_f491_u32;
            let mut code = |range: u32| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state % range) as u16
            };
            let luma: Vec<u16> = (0..width * height).map(|_| 64 + code(877)).collect();
            let cb: Vec<u16> = (0..chroma_width * chroma_height)
                .map(|_| 64 + code(897))
                .collect();
            let cr: Vec<u16> = (0..chroma_width * chroma_height)
                .map(|_| 64 + code(897))
                .collect();
            for siting in [ChromaSiting::Left, ChromaSiting::TopLeft] {
                let centred = siting == ChromaSiting::Left;
                for (crop_x, crop_y, crop_width, crop_height) in
                    [(0, 0, width, height), (2, 2, width - 4, height - 3)]
                {
                    // As launch_and_collect.
                    let cx0 = crop_x / 2;
                    let cy0 = (crop_y / 2 - 1).max(0);
                    let cx1 = ((crop_x + crop_width - 1) / 2 + 1).min(chroma_width - 1);
                    let cy1 = ((crop_y + crop_height - 1) / 2 + 1).min(chroma_height - 1);
                    let rect_width = cx1 + 1 - cx0;
                    let mut composed = Vec::new();
                    for cy in cy0..=cy1 {
                        for cx in cx0..=cx1 {
                            let index = (cy * chroma_width + cx) as usize;
                            let mmr_luma = kernel_downsample(&luma, width, height, cx, cy);
                            composed
                                .extend(kernel_composed(&params, mmr_luma, cb[index], cr[index]));
                        }
                    }
                    let cpu_composed = |cx: usize, cy: usize| {
                        let mmr_luma = downsample_luma(
                            |x, y| luma[y * width as usize + x],
                            width as usize,
                            height as usize,
                            cx,
                            cy,
                        );
                        let index = cy * chroma_width as usize + cx;
                        decoder.composed_chroma(mmr_luma, &decoder.chroma(cb[index], cr[index]))
                    };
                    for y in crop_y..crop_y + crop_height {
                        for x in crop_x..crop_x + crop_width {
                            let pixel = luma[(y * width + x) as usize];
                            let cpu_chroma: [f32; 2] = std::array::from_fn(|k| {
                                upsample_chroma(
                                    |cx, cy| cpu_composed(cx, cy)[k],
                                    chroma_width as usize,
                                    chroma_height as usize,
                                    siting,
                                    x as usize,
                                    y as usize,
                                )
                            });
                            let kernel_chroma: [f32; 2] = std::array::from_fn(|k| {
                                kernel_upsample(
                                    &composed,
                                    k as i32,
                                    (cx0, cy0, rect_width),
                                    chroma_width,
                                    chroma_height,
                                    centred,
                                    x,
                                    y,
                                )
                            });
                            assert_eq!(
                                decoder.max_rgb_pq_composed(pixel, cpu_chroma).to_bits(),
                                kernel_max_rgb_composed(&params, pixel, kernel_chroma).to_bits(),
                                "{composer:?} {width}x{height} {siting:?} crop ({crop_x}, {crop_y}) pixel ({x}, {y})"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn result_diff_hist_reads_the_words_after_the_sums() {
    let mut results = vec![0u32; RESULT_WORDS];
    // kernels.cu: results[DIFF_WORD + band * DIFF_BINS + difference]
    results[DIFF_WORD] = 7;
    results[DIFF_WORD + 3 * DIFF_BINS + 5] = 11;
    results[RESULT_WORDS - 1] = 13;
    let diff_hist = result_diff_hist(&results);
    assert_eq!(diff_hist[0][0], 7);
    assert_eq!(diff_hist[3][5], 11);
    assert_eq!(diff_hist[DIFF_VALUE_BANDS - 1][DIFF_BINS - 1], 13);
    let total: u32 = diff_hist.iter().flatten().sum();
    assert_eq!(total, 31);
    // kernels.cu: four u64 sums (8 words) from SUMS_WORD 4386, then the difference histogram.
    assert_eq!(DIFF_WORD, 4394);
    assert_eq!(RESULT_WORDS, 5418);
}

#[test]
fn result_sums_read_the_kernels_u64_words() {
    let mut results = vec![0u32; RESULT_WORDS];
    // Luma, max-RGB, pixel count and (word 3) the PQ path's light sum.
    let expected = [u64::MAX - 5, 1u64 << 32, 8_294_400, (1u64 << 55) + 3];
    for (index, value) in expected.iter().enumerate() {
        let bytes = value.to_ne_bytes();
        let offset = SUMS_WORD + 2 * index;
        results[offset] = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
        results[offset + 1] = u32::from_ne_bytes(bytes[4..].try_into().unwrap());
    }
    assert_eq!(result_sums(&results), expected);
}

#[test]
fn f32_fixed_point_matches_the_former_f64_conversion() {
    // The kernel now computes truncate(x * 2^32) in f32; the scale is a power of two,
    // so the product is exact and equals the old f64 path for every x in [0, 1].
    let check = |x: f32| {
        let old = (f64::from(x) * 4_294_967_296.0) as u64;
        let new = (x * 4_294_967_296.0_f32) as u64;
        assert_eq!(old, new, "x = {x:e}");
    };
    for x in [0.0, f32::MIN_POSITIVE, 1.0e-30, 0.5, 0.999_999_94, 1.0] {
        check(x);
    }
    for lut in [
        build_transfer_lut(TransferFunction::Pq, Composer::Preset),
        build_transfer_lut(TransferFunction::Hlg, Composer::Preset),
        build_transfer_lut(TransferFunction::Hlg, Composer::Bt2100V1),
    ] {
        lut.into_iter().for_each(check);
    }
}

#[test]
fn luminance_bin_lut_uses_exact_cpu_boundaries() {
    let bins = build_luminance_bin_lut(TransferFunction::Pq, Composer::Preset);
    let sdr_peak_pq = nits_to_pq(100.0);
    let sdr_step = sdr_peak_pq / 64.0;
    for (code, &bin) in bins.iter().enumerate() {
        let pq = pq_for_code(code as i32, TransferFunction::Pq, Composer::Preset);
        if pq < sdr_peak_pq {
            assert_eq!(usize::from(bin), (pq / sdr_step).floor() as usize);
        }
    }
}

// cuDriverGetVersion reports 1000 * major + 10 * minor (CUDA driver API docs); the embedded PTX
// is ISA 8.5 from NVRTC 12.6, which a CUDA 12.6 driver (R560) is the first to JIT.
#[test]
fn driver_version_accepts_cuda_12_6_and_newer() {
    for version in [12_060, 12_080, 13_000, 13_010] {
        assert!(check_driver_version(version).is_ok(), "{version}");
    }
}

#[test]
fn driver_version_refuses_older_than_cuda_12_6() {
    for version in [0, 11_080, 12_000, 12_050] {
        let error = check_driver_version(version).unwrap_err().to_string();
        assert!(error.contains("needs CUDA 12.6"), "{version}: {error}");
    }
    let error = check_driver_version(12_040).unwrap_err().to_string();
    assert!(error.contains("supports CUDA 12.4;"), "{error}");
}

/// `--peak-estimator st2094-10` on the GPU against the CPU path, on crops the analyzer's crop
/// detection never produces (odd anchor, odd size, so partial edge blocks), for planar and P010
/// input, over consecutive frames whose peak falls and whose minimum rises (the kernel's result
/// words must be cleared per frame). The 4096-bin PQ histograms (`--dump-pq-hist`) must match
/// bin for bin and count every pixel of the crop. Needs a CUDA device; `scripts/cuda-parity.sh` runs it with
/// `HDR_ANALYZE_CUDA_PARITY_REQUIRED`, under which a missing device fails.
#[cfg(feature = "cuda")]
#[test]
fn reduced_set_on_the_gpu_matches_the_cpu_on_odd_crops() {
    use crate::analysis::frame::analyze_native_frame_cropped;
    use crate::analysis::hlg::ChromaSiting;
    use crate::cli::{PeakDomain, PeakEstimator};

    const WIDTH: u32 = REDUCED_SET_TEST_WIDTH;
    const HEIGHT: u32 = REDUCED_SET_TEST_HEIGHT;
    let mut gpu = match GpuAnalyzer::new(TransferFunction::Pq, Composer::Preset) {
        Ok(gpu) => gpu,
        Err(error) => {
            assert!(
                std::env::var_os("HDR_ANALYZE_CUDA_PARITY_REQUIRED").is_none(),
                "no CUDA device: {error}"
            );
            eprintln!("Skipping: no CUDA device ({error})");
            return;
        }
    };
    let planar = |level: u16, lift: u16| reduced_set_test_frame(false, level, lift);
    let p010 = |level: u16, lift: u16| reduced_set_test_frame(true, level, lift);
    let options = FrameAnalysisOptions {
        denoise_mode: "none",
        transfer_function: TransferFunction::Pq,
        hlg_composer: Composer::Preset,
        chroma_siting: ChromaSiting::Left,
        peak_domain: PeakDomain::MaxRgb,
        min_percentile: 0.1,
        peak_estimator: PeakEstimator::ReducedSet,
        peak_percentile: 99.99,
        dump_max_rgb: false,
    };
    let crops = [
        CropRect {
            x: 0,
            y: 0,
            width: WIDTH,
            height: HEIGHT,
        },
        CropRect {
            x: 3,
            y: 5,
            width: 37,
            height: 21,
        },
        CropRect {
            x: 1,
            y: 0,
            width: 62,
            height: 47,
        },
        CropRect {
            x: 7,
            y: 9,
            width: 1,
            height: 1,
        },
    ];
    for crop in &crops {
        let mut previous: Option<(f64, f64)> = None;
        for (level, lift) in [(900, 120), (500, 300), (250, 400)] {
            let cpu_frame = analyze_native_frame_cropped(&planar(level, lift), crop, &options)
                .expect("CPU analysis");
            let cpu = cpu_frame.peak_stats;
            // The `--dump-pq-hist` histogram counts every pixel of the crop once.
            assert_eq!(
                cpu_frame.pq_hist.iter().sum::<u64>(),
                u64::from(crop.width * crop.height),
                "{crop:?}: CPU histogram total"
            );
            for (layout, frame) in [("planar", planar(level, lift)), ("p010", p010(level, lift))] {
                let gpu_frame = gpu
                    .analyze(&frame, crop, 1, &options)
                    .expect("GPU analysis");
                let first_difference = (0..cpu_frame.pq_hist.len())
                    .find(|&bin| gpu_frame.pq_hist.get(bin) != cpu_frame.pq_hist.get(bin));
                assert!(
                    first_difference.is_none() && gpu_frame.pq_hist.len() == cpu_frame.pq_hist.len(),
                    "{layout} {crop:?} level {level}: PQ histograms differ, first at bin {first_difference:?}"
                );
                let gpu_stats = gpu_frame.peak_stats;
                assert_eq!(
                    (
                        gpu_stats.reduced_max_pq.to_bits(),
                        gpu_stats.reduced_min_pq.to_bits()
                    ),
                    (cpu.reduced_max_pq.to_bits(), cpu.reduced_min_pq.to_bits()),
                    "{layout} {crop:?} level {level}: GPU {gpu_stats:?} vs CPU {cpu:?}"
                );
                assert_eq!(
                    gpu_stats.selected_peak_pq.to_bits(),
                    cpu.reduced_max_pq.to_bits()
                );
                // The PQ light level (sidecar v9) is equal bit for bit, and present.
                let light = |nits: Option<f64>| nits.map(f64::to_bits);
                assert!(cpu_frame.l1.luminance_nits.is_some(), "{crop:?}");
                assert_eq!(
                    light(gpu_frame.l1.luminance_nits),
                    light(cpu_frame.l1.luminance_nits),
                    "{layout} {crop:?} level {level}: GPU {:?} vs CPU {:?} nits",
                    gpu_frame.l1.luminance_nits,
                    cpu_frame.l1.luminance_nits
                );
            }
            if let Some((high, low)) = previous {
                if crop.width > 1 {
                    assert!(
                        cpu.reduced_max_pq < high && cpu.reduced_min_pq > low,
                        "{crop:?} {cpu:?}"
                    );
                }
            }
            previous = Some((cpu.reduced_max_pq, cpu.reduced_min_pq));
        }
    }
    // A sampling stride is refused before any CUDA work.
    let Err(error) = gpu.analyze(&planar(900, 120), &crops[0], 2, &options) else {
        panic!("a sampling stride must be refused");
    };
    assert!(error.to_string().contains("--downscale 1"), "{error}");
}

/// Every 10-bit chroma pair, binned on the CPU and by the kernel (ROADMAP E12.3): a 2048x2048
/// frame whose chroma sample (cx, cy) holds the pair (u_of(cx), v_of(cy)), whole and as every row
/// and every column of the table. The kernel used to bin with
/// its own f32 `atan2f`, which put the centred pairs (254, -109) and (508, -218) in bin 29 where
/// the CPU puts them in bin 28; both now read the CPU's table.
#[cfg(feature = "cuda")]
#[test]
fn every_chroma_pair_gets_the_same_hue_bin_on_the_gpu_and_the_cpu() {
    use crate::analysis::frame::analyze_native_frame_cropped;
    use crate::analysis::hlg::ChromaSiting;
    use crate::cli::{PeakDomain, PeakEstimator};
    use ffmpeg_next::format::Pixel;

    let mut gpu = match GpuAnalyzer::new(TransferFunction::Pq, Composer::Preset) {
        Ok(gpu) => gpu,
        Err(error) => {
            assert!(
                std::env::var_os("HDR_ANALYZE_CUDA_PARITY_REQUIRED").is_none(),
                "no CUDA device: {error}"
            );
            eprintln!("Skipping: no CUDA device ({error})");
            return;
        }
    };
    const SIDE: u32 = 2048;
    // The codes are a bijection of the chroma coordinates per axis, not the coordinates
    // themselves: a kernel that looked the table up by position instead of by the decoded codes
    // would then bin other pairs in each strip below.
    let u_of = |cx: u32| ((cx * 389 + 7) & 1023) as u16;
    let v_of = |cy: u32| ((cy * 601 + 13) & 1023) as u16;
    let mut frame = frame::Video::new(Pixel::YUV420P10LE, SIDE, SIDE);
    for plane in 0..3 {
        let stride = frame.stride(plane);
        let side = if plane == 0 { SIDE } else { SIDE / 2 };
        let data = frame.data_mut(plane);
        for y in 0..side {
            for x in 0..side {
                let code: u16 = match plane {
                    0 => 512,
                    1 => u_of(x),
                    _ => v_of(y),
                };
                let offset = y as usize * stride + x as usize * 2;
                data[offset..offset + 2].copy_from_slice(&code.to_le_bytes());
            }
        }
    }
    let options = FrameAnalysisOptions {
        denoise_mode: "none",
        transfer_function: TransferFunction::Pq,
        hlg_composer: Composer::Preset,
        chroma_siting: ChromaSiting::Left,
        peak_domain: PeakDomain::MaxRgb,
        min_percentile: 0.1,
        peak_estimator: PeakEstimator::Max,
        peak_percentile: 99.99,
        dump_max_rgb: false,
    };
    let crop = CropRect {
        x: 0,
        y: 0,
        width: SIDE,
        height: SIDE,
    };
    let cpu = analyze_native_frame_cropped(&frame, &crop, &options).expect("CPU analysis");
    let whole = gpu
        .analyze(&frame, &crop, 1, &options)
        .expect("GPU analysis");
    let bits = |histogram: &Option<Vec<f64>>| -> Vec<u64> {
        histogram
            .as_ref()
            .expect("a hue histogram")
            .iter()
            .map(|percent| percent.to_bits())
            .collect()
    };
    assert_eq!(
        bits(&whole.frame.hue_histogram),
        bits(&cpu.frame.hue_histogram)
    );
    // The whole frame holds every pair once, so its totals cannot see a kernel index that maps
    // pairs one-to-one onto other entries (a transposed index, swapped U and V planes). Every row
    // (fixed v) and every column (fixed u) of the table, as a 2-pixel strip, can: a transposed
    // lookup turns a row into a column, and a lookup by position bins other pairs.
    let mut strips = Vec::with_capacity(2 * 1024);
    for index in 0..1024u32 {
        strips.push(CropRect {
            x: 0,
            y: 2 * index,
            width: SIDE,
            height: 2,
        });
        strips.push(CropRect {
            x: 2 * index,
            y: 0,
            width: 2,
            height: SIDE,
        });
    }
    for strip in &strips {
        let cpu = analyze_native_frame_cropped(&frame, strip, &options).expect("CPU analysis");
        let gpu_strip = gpu
            .analyze(&frame, strip, 1, &options)
            .expect("GPU analysis");
        assert_eq!(
            bits(&gpu_strip.frame.hue_histogram),
            bits(&cpu.frame.hue_histogram),
            "{strip:?}"
        );
    }
    // The table itself matches the CPU's f64 formula, including the two pairs the kernel's f32
    // formula moved: an independent recomputation of their angle in degrees.
    use crate::analysis::histogram::{hue_bin, hue_lut};
    for (u, v) in [(254i32, -109i32), (508, -218)] {
        let degrees = (f64::from(v).atan2(f64::from(u)).to_degrees() + 360.0) % 360.0;
        let expected = (degrees * 31.0 / 360.0).floor() as u8;
        let (u_code, v_code) = ((u + 512) as u16, (v + 512) as u16);
        assert_eq!(hue_bin(u_code, v_code), expected, "({u}, {v})");
        assert_eq!(expected, 28, "({u}, {v}) sits in bin 28");
        assert_eq!(
            hue_lut()[(usize::from(u_code) << 10) | usize::from(v_code)],
            28
        );
    }
}

#[cfg(feature = "cuda")]
const REDUCED_SET_TEST_WIDTH: u32 = 64;
#[cfg(feature = "cuda")]
const REDUCED_SET_TEST_HEIGHT: u32 = 48;

/// A 10-bit test frame for `reduced_set_on_the_gpu_matches_the_cpu_on_odd_crops`, planar or P010.
#[cfg(feature = "cuda")]
fn reduced_set_test_frame(p010_layout: bool, level: u16, lift: u16) -> frame::Video {
    use ffmpeg_next::format::Pixel;

    const WIDTH: u32 = REDUCED_SET_TEST_WIDTH;
    const HEIGHT: u32 = REDUCED_SET_TEST_HEIGHT;
    // Chromatic content; `level` sets the luma range above `lift`, the darkest luma, so later
    // frames have a lower peak and a higher minimum.
    let codes = |level: u16, lift: u16| {
        // 64 steps over [lift, lift + level]; every 16x16 window holds all of them, so each
        // crop wider than one pixel spans most of the frame's range.
        let luma =
            move |x: u32, y: u32| (lift + ((x * 7 + y * 13) % 64) as u16 * level / 63).min(1019);
        // Moderate chroma: the first frame still clips (R' above 1, B' below 0), the later
        // ones do not, so their reduced-set minimum rises above the clipped zero.
        let chroma = |cx: u32, cy: u32| match (cx + 2 * cy) % 4 {
            0 => (512, 592),
            1 => (592, 432),
            2 => (432, 512),
            _ => (500 + (cx % 7) as u16, 530),
        };
        (luma, chroma)
    };
    let planar = |level: u16, lift: u16| {
        let (luma, chroma) = codes(level, lift);
        let mut frame = frame::Video::new(Pixel::YUV420P10LE, WIDTH, HEIGHT);
        for plane in 0..3 {
            let stride = frame.stride(plane);
            let (w, h) = if plane == 0 {
                (WIDTH, HEIGHT)
            } else {
                (WIDTH / 2, HEIGHT / 2)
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
    };
    let p010 = |level: u16, lift: u16| {
        let (luma, chroma) = codes(level, lift);
        let mut frame = frame::Video::new(Pixel::P010LE, WIDTH, HEIGHT);
        let stride = frame.stride(0);
        let data = frame.data_mut(0);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let offset = y as usize * stride + x as usize * 2;
                data[offset..offset + 2].copy_from_slice(&(luma(x, y) << 6).to_le_bytes());
            }
        }
        let stride = frame.stride(1);
        let data = frame.data_mut(1);
        for y in 0..HEIGHT / 2 {
            for x in 0..WIDTH / 2 {
                let (cb, cr) = chroma(x, y);
                let offset = y as usize * stride + x as usize * 4;
                data[offset..offset + 2].copy_from_slice(&(cb << 6).to_le_bytes());
                data[offset + 2..offset + 4].copy_from_slice(&(cr << 6).to_le_bytes());
            }
        }
        frame
    };
    if p010_layout {
        p010(level, lift)
    } else {
        planar(level, lift)
    }
}
