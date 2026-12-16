//! Expected values come from the standards' published numbers and from the BT.2020 encoding
//! equations run forward, not from the decode functions.

use super::*;

fn close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} against {want} (tolerance {tolerance})"
    );
}

/// ITU-R BT.2100 / BT.2408 PQ reference points: 100 nits is 0.5081 and 1000 nits 0.7518 of full
/// scale (10-bit full-range codes 520 and 769), 10,000 nits is 1. The 12-bit codes 2081 and
/// 3079 are the same points (`dovi_tool`'s L1 max floor and the 1000-nit source range).
#[test]
fn pq_matches_the_published_reference_points() {
    close(pq_inverse(100.0), 0.5081, 5e-5, "PQ of 100 nits");
    close(pq_inverse(1000.0), 0.7518, 5e-5, "PQ of 1000 nits");
    close(pq_inverse(10_000.0), 1.0, 1e-15, "PQ of 10000 nits");
    assert_eq!(pq_inverse(0.0), (C1).powf(M2));
    assert_eq!((pq_inverse(100.0) * 4095.0).round(), 2081.0);
    assert_eq!((pq_inverse(1000.0) * 4095.0).round(), 3079.0);
    assert_eq!((pq_inverse(100.0) * 1023.0).round(), 520.0);
    assert_eq!((pq_inverse(1000.0) * 1023.0).round(), 769.0);
    close(pq_eotf(1.0), 10_000.0, 1e-9, "EOTF of 1");
    assert_eq!(pq_eotf(0.0), 0.0);
    // Outside [0, 1] the EOTF clamps.
    assert_eq!(pq_eotf(-0.2), 0.0);
    assert_eq!(pq_eotf(1.3), pq_eotf(1.0));
}

/// The f64 EOTF agrees with libplacebo's f32 one (an independent implementation) at every
/// 12-bit code, and inverts to 1e-12.
///
/// The agreement is measured where the curve's input lives, in 12-bit codes: libplacebo's
/// output mapped back through our inverse must land within 0.05 of the code it came from. A
/// bound in nits would depend on the platform's f32 `powf`, because the EOTF is steep near the
/// top: an f32 evaluation of the ST 2084 formula is off by 5.5e-5 in nits (0.024 of a code) at
/// code 3959 with x86-64 glibc, against 2e-5 on aarch64.
#[test]
fn pq_agrees_with_libplacebo_and_inverts() {
    for code in 1..4096 {
        let e = f64::from(code) / 4095.0;
        let ours = pq_eotf(e);
        let theirs = f64::from(crate::lp::pq_to_nits(e as f32));
        let code_error = (pq_inverse(theirs) - e).abs() * 4095.0;
        assert!(
            code_error < 0.05,
            "code {code}: {ours} against libplacebo {theirs} ({code_error} codes apart)"
        );
        close(pq_inverse(ours), e, 1e-12, "round trip");
    }
}

/// BT.2020's encoding equations run forward (Y' = Kr R' + Kg G' + Kb B',
/// Cb = (B' - Y') / 1.8814, Cr = (R' - Y') / 1.4746) give back R'G'B' through the decode matrix.
#[test]
fn the_matrix_inverts_the_bt2020_encoding() {
    assert_eq!(KG, 1.0 - 0.2627 - 0.0593);
    for prime in [
        [0.6, 0.3, 0.2],
        [0.1, 0.9, 0.4],
        [0.5, 0.5, 0.5],
        [1.0, 0.0, 1.0],
    ] {
        let [r, g, b] = prime;
        let y = 0.2627 * r + 0.678 * g + 0.0593 * b;
        let cb = (b - y) / 1.8814;
        let cr = (r - y) / 1.4746;
        let got = rgb_prime(y, cb, cr);
        for channel in 0..3 {
            close(got[channel], prime[channel], 1e-12, "R'G'B'");
        }
    }
}

fn plane(codes: &[u16]) -> Vec<u16> {
    codes.to_vec()
}

/// A 2x2 grey frame with code 502: Y' = 438 / 876 = 0.5 exactly, neutral chroma, so every
/// channel is the EOTF of 0.5 (92.24 nits by BT.2100's table).
#[test]
fn a_grey_frame_converts_to_equal_channels() {
    let y = plane(&[502; 4]);
    let chroma = plane(&[512]);
    let frame = to_linear(&Planes {
        width: 2,
        height: 2,
        y: &y,
        cb: &chroma,
        cr: &chroma,
    });
    assert_eq!(frame.counts, DomainCounts::default());
    for pixel in &frame.rgb {
        for channel in pixel {
            close(*channel, pq_eotf(0.5), 1e-9, "grey channel");
        }
    }
    close(pq_eotf(0.5), 92.24, 0.01, "EOTF of 0.5");
    close(
        luminance(frame.rgb[0]),
        pq_eotf(0.5),
        1e-9,
        "grey luminance",
    );
}

/// Hand-derived weights for left siting: columns co-sited, rows centred between luma rows
/// `2j` and `2j + 1` (0.75 to the nearer chroma row, 0.25 to the other), edges repeated.
#[test]
fn chroma_taps_follow_left_siting() {
    assert_eq!(chroma_taps(0, 2, false), [(0, 1.0), (0, 0.0)]);
    assert_eq!(chroma_taps(1, 2, false), [(0, 0.5), (1, 0.5)]);
    assert_eq!(chroma_taps(3, 2, false), [(1, 0.5), (1, 0.5)]);
    assert_eq!(chroma_taps(0, 2, true), [(0, 0.75), (0, 0.25)]);
    assert_eq!(chroma_taps(1, 2, true), [(0, 0.75), (1, 0.25)]);
    assert_eq!(chroma_taps(2, 2, true), [(1, 0.75), (0, 0.25)]);
    assert_eq!(chroma_taps(3, 2, true), [(1, 0.75), (1, 0.25)]);
    // An odd luma width: the last column is co-sited with the last chroma sample.
    assert_eq!(chroma_taps(2, 2, false), [(1, 1.0), (1, 0.0)]);
}

/// A 2x2 chroma plane (100 200 / 300 400) upsampled to 4x4 luma positions, derived by hand from
/// the weights above.
#[test]
fn chroma_upsamples_bilinearly() {
    let chroma = [100, 200, 300, 400];
    let expected = [
        ((0, 0), 100.0),
        ((1, 0), 150.0),
        ((2, 0), 200.0),
        ((0, 1), 0.75 * 100.0 + 0.25 * 300.0),
        ((1, 1), 0.75 * 150.0 + 0.25 * 350.0),
        ((0, 2), 0.75 * 300.0 + 0.25 * 100.0),
        ((0, 3), 300.0),
        ((3, 3), 400.0),
    ];
    for ((x, y), want) in expected {
        assert_eq!(upsample(&chroma, 2, 2, x, y), want, "at ({x}, {y})");
    }
}

/// Codes outside the nominal range and R'G'B' outside [0, 1] are counted, then clamped before
/// the EOTF; a 3x3 frame (odd sizes, 2x2 chroma) converts without reading past a plane.
#[test]
fn out_of_domain_samples_are_counted_before_clipping() {
    // Luma 50 (footroom) and 1000 (headroom); Cr 960 is the nominal top, Cb 40 lies below 64.
    let y = plane(&[50, 502, 502, 502, 1000, 502, 502, 502, 502]);
    let cb = plane(&[512, 512, 512, 40]);
    let cr = plane(&[960, 512, 512, 512]);
    let frame = to_linear(&Planes {
        width: 3,
        height: 3,
        y: &y,
        cb: &cb,
        cr: &cr,
    });
    assert_eq!(frame.rgb.len(), 9);
    assert_eq!(frame.counts.luma_codes, 2);
    assert_eq!(frame.counts.chroma_codes, 1);
    // Pixel (0, 0): Y' = -14 / 876, Cb 0 and Cr (960 - 512) / 896 = 0.5 (chroma row 0 only):
    // R' = Y' + 1.4746 * 0.5 = 0.7213 stays, B' = Y' < 0 and
    // G' = (Y' - 0.2627 R' - 0.0593 B') / 0.678 = -0.30 clamp to 0.
    assert_eq!(frame.rgb[0][1], 0.0);
    assert_eq!(frame.rgb[0][2], 0.0);
    close(
        frame.rgb[0][0],
        pq_eotf(-14.0 / 876.0 + 1.4746 * 0.5),
        1e-9,
        "R",
    );
    // Pixel (0, 1): Y' = 0.5, Cr = (0.75 * 960 + 0.25 * 512 - 512) / 896 = 0.375, so
    // R' = 0.5 + 1.4746 * 0.375 = 1.053 clamps to 1: 10,000 nits.
    close(frame.rgb[3][0], PQ_PEAK_NITS, 1e-9, "clamped R");
    // Pixel (1, 1): Y' = 936 / 876, Cr = (0.75 * (960 + 512) / 2 + 0.25 * 512 - 512) / 896 =
    // 0.1875, so R' = 1.068 + 0.2765 > 1 clamps too.
    close(frame.rgb[4][0], PQ_PEAK_NITS, 1e-9, "clamped R");
    assert!(frame.counts.rgb >= 3, "{:?}", frame.counts);
    assert!(frame
        .rgb
        .iter()
        .flatten()
        .all(|&channel| (0.0..=PQ_PEAK_NITS).contains(&channel)));
}
