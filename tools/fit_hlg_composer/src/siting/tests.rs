use super::*;

#[test]
fn zero_or_odd_dimensions_are_refused() {
    let args = |w: &str, h: &str| ["bt2100", w, h].map(String::from).to_vec();
    assert!(parse(&args("0", "2")).is_err());
    assert!(parse(&args("2", "0")).is_err());
    assert!(parse(&args("3", "2")).is_err());
    assert!(parse(&args("2", "2")).is_ok());
}

#[test]
fn a_companion_file_must_cover_every_frame() {
    let mut buffer = [0_u8; 4];
    let mut empty: &[u8] = &[];
    assert!(read_companion(&mut empty, &mut buffer, "--render", 0).is_err());
    let mut one_frame: &[u8] = &[1, 2, 3, 4];
    assert!(read_companion(&mut one_frame, &mut buffer, "--render", 0).unwrap());
    assert!(read_companion(&mut one_frame, &mut buffer, "--render", 1).is_err());
}

#[test]
fn large_differences_do_not_saturate_the_percentile() {
    let mut histogram = vec![0_u64; DIFF_BINS];
    histogram[(1000.0 / DIFF_STEP) as usize] = 100;
    assert!((percentile(&histogram, 0.99) - 1000.0).abs() < 1e-9);
}

#[test]
fn flat_field_shortcut_equals_the_frame_decode() {
    // On a flat field the down-sampled luma is the luma code and every upsampler returns the
    // one composed value, so `flat_max_rgb` must equal the spec-fixed variants of `frame`.
    for composer in Composer::ALL {
        let variants = Variants::new(&composer.rpu_data_mapping()).unwrap();
        for (y, cb, cr) in [
            (64, 512, 512),
            (721, 512, 512),
            (502, 64, 960),
            (300, 960, 64),
        ] {
            let (width, height) = (6, 4);
            let luma = vec![y; width * height];
            let (cb_plane, cr_plane) = (vec![cb; 6], vec![cr; 6]);
            let frame = Frame {
                width,
                height,
                y: &luma,
                cb: &cb_plane,
                cr: &cr_plane,
            };
            let expected = variants.flat_max_rgb(y, cb, cr).to_bits();
            for pixel in variants.frame(&frame, true) {
                for value in &pixel[4..=6] {
                    assert_eq!(value.to_bits(), expected, "{composer:?} ({y}, {cb}, {cr})");
                }
            }
        }
    }
}

#[test]
fn taps_follow_the_chroma_location() {
    // Horizontal (both sitings): co-sited with even columns, midway at odd ones.
    assert_eq!(taps(4, 8, false), [(2, 1.0), (2, 0.0)]);
    assert_eq!(taps(5, 8, false), [(2, 0.5), (3, 0.5)]);
    assert_eq!(taps(15, 8, false), [(7, 0.5), (7, 0.5)]);
    // Vertical, type 0: chroma row j sits between luma rows 2j and 2j+1.
    assert_eq!(taps(4, 8, true), [(2, 0.75), (1, 0.25)]);
    assert_eq!(taps(5, 8, true), [(2, 0.75), (3, 0.25)]);
    assert_eq!(taps(0, 8, true), [(0, 0.75), (0, 0.25)]);
    assert_eq!(taps(15, 8, true), [(7, 0.75), (7, 0.25)]);
}

#[test]
fn spec_luma_downsampling_with_edge_replication() {
    #[rustfmt::skip]
    let luma: Vec<u16> = vec![
        100, 200, 300, 400,
        500, 600, 700, 800,
        10, 20, 30, 40,
        50, 60, 70, 80,
    ];
    let down = downsample_luma(&luma, 4, 4);
    // (i, j) = (0, 0): left edge replicates column 0.
    let row = |a: u32, b: u32, c: u32| (a + 2 * b + c + 2) >> 2;
    let expect = |r0: u32, r1: u32| ((r0 + r1 + 1) >> 1) as u16;
    assert_eq!(down[0], expect(row(100, 100, 200), row(500, 500, 600)));
    assert_eq!(down[1], expect(row(200, 300, 400), row(600, 700, 800)));
    assert_eq!(down[2], expect(row(10, 10, 20), row(50, 50, 60)));
    assert_eq!(down[3], expect(row(20, 30, 40), row(60, 70, 80)));
}

/// The fixed-point composer is the float composer evaluated at `code / 1024`, to within its
/// 16-bit output and intermediate truncation.
#[test]
fn fixed_point_matches_float_at_code_over_1024() {
    for composer in Composer::ALL {
        let mapping = composer.rpu_data_mapping();
        let spec = SpecComposer::new(&mapping).unwrap();
        let decoder = Decoder::new(&mapping);
        for s0 in (64..=1019).step_by(37) {
            for s1 in (64..=960).step_by(53) {
                for s2 in (64..=960).step_by(59) {
                    // The spec clamps MMR inputs to the pivot ranges; the float decoder
                    // does not (the preset's last luma pivot is 942).
                    let inside = |pivots: &[i64], s: u16| {
                        (pivots[0]..=pivots[pivots.len() - 1]).contains(&i64::from(s))
                    };
                    if !inside(&spec.luma_pivots, s0)
                        || !inside(&spec.chroma_pivots[0], s1)
                        || !inside(&spec.chroma_pivots[1], s2)
                    {
                        continue;
                    }
                    let (float, _) = decoder.reshape_chroma(
                        s0 as f32 / 1024.0,
                        s1 as f32 / 1024.0,
                        s2 as f32 / 1024.0,
                    );
                    for (c, expected) in float.iter().enumerate() {
                        let fixed = f32::from(spec.chroma(c, s0, s1, s2)) / OUTPUT_ONE;
                        assert!(
                            (fixed - expected).abs() < 2e-4,
                            "{composer:?} c{c} ({s0},{s1},{s2}): {fixed} vs {expected}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn fixed_point_luma_matches_the_polynomial_at_code_over_1024() {
    for composer in Composer::ALL {
        let mapping = composer.rpu_data_mapping();
        let spec = SpecComposer::new(&mapping).unwrap();
        let luma = &mapping.curves[0];
        let poly = luma.polynomial.as_ref().unwrap();
        let pivots = cumulative_pivots(luma);
        for code in pivots[0]..=pivots[pivots.len() - 1] {
            let piece = (0..pivots.len() - 1)
                .find(|&k| code < pivots[k + 1])
                .unwrap_or(pivots.len() - 2);
            let s = code as f64 / 1024.0;
            let expected: f64 = (0..=poly.poly_order_minus1[piece] as usize + 1)
                .map(|i| {
                    crate::model::fixed(poly.poly_coef_int[piece][i], poly.poly_coef[piece][i])
                        * s.powi(i as i32)
                })
                .sum();
            let fixed = f64::from(spec.luma(code as u16)) / f64::from(OUTPUT_ONE);
            assert!(
                (fixed - expected.clamp(0.0, 65535.0 / 65536.0)).abs() < 3e-5,
                "{composer:?} code {code}: {fixed} vs {expected}"
            );
        }
    }
}

#[test]
fn flat_frames_agree_where_the_clamp_policies_agree() {
    let mapping = Composer::Bt2100V1.rpu_data_mapping();
    let variants = Variants::new(&mapping).unwrap();
    // In the pivot ranges, so the spec's input clamps are inactive.
    for (y, cb, cr) in [
        (600_u16, 600_u16, 450_u16),
        (900, 512, 512),
        (300, 700, 400),
    ] {
        let (w, h) = (8, 6);
        let luma = vec![y; w * h];
        let (cbs, crs) = (vec![cb; w * h / 4], vec![cr; w * h / 4]);
        let frame = Frame {
            width: w,
            height: h,
            y: &luma,
            cb: &cbs,
            cr: &crs,
        };
        for pixel in variants.frame(&frame, true) {
            for v in [1, 2, 3, 7, 8] {
                assert!(
                    (pixel[v] - pixel[0]).abs() < 1e-6,
                    "{} at ({y},{cb},{cr}): {} vs {}",
                    VARIANTS[v],
                    pixel[v],
                    pixel[0]
                );
            }
        }
    }
}
