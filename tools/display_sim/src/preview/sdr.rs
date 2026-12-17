//! The fixed SDR transform of one panel (docs/DISPLAY_PREVIEW_PLAN.md, "Build decisions", SDR
//! sheets), the same for every variant and frame: displayed nits divided by the panel peak,
//! BT.2020 to BT.709 through the 3x3 matrix of the two sets of primaries (D65), each channel
//! outside 0..1 counted and clipped, then the sRGB OETF (IEC 61966-2-1) to 8 bits. No highlight
//! compression, because the curve has already mapped into the panel, and no per-image
//! normalization.

use std::sync::LazyLock;

type Matrix = [[f64; 3]; 3];

/// Chromaticities (x, y) of red, green, blue and the white point.
type Primaries = [(f64, f64); 4];

const D65: (f64, f64) = (0.3127, 0.3290);
const BT2020: Primaries = [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046), D65];
const BT709: Primaries = [(0.640, 0.330), (0.300, 0.600), (0.150, 0.060), D65];

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum())
    })
}

fn apply(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|row| m[row][0] * v[0] + m[row][1] * v[1] + m[row][2] * v[2])
}

fn invert(m: &Matrix) -> Matrix {
    let cofactor = |row: usize, column: usize| {
        let (r0, r1) = ((row + 1) % 3, (row + 2) % 3);
        let (c0, c1) = ((column + 1) % 3, (column + 2) % 3);
        m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
    };
    let determinant: f64 = (0..3)
        .map(|column| m[0][column] * cofactor(0, column))
        .sum();
    // The inverse is the transposed cofactor matrix over the determinant.
    std::array::from_fn(|row| std::array::from_fn(|column| cofactor(column, row) / determinant))
}

/// RGB to XYZ of a set of primaries (SMPTE RP 177's normalised primary matrix).
fn rgb_to_xyz(primaries: &Primaries) -> Matrix {
    let column = |(x, y): (f64, f64)| [x / y, 1.0, (1.0 - x - y) / y];
    let [red, green, blue] = [primaries[0], primaries[1], primaries[2]].map(column);
    let p: Matrix = std::array::from_fn(|row| [red[row], green[row], blue[row]]);
    let scale = apply(&invert(&p), column(primaries[3]));
    std::array::from_fn(|row| std::array::from_fn(|k| p[row][k] * scale[k]))
}

/// Linear BT.2020 RGB to linear BT.709 RGB.
pub static BT2020_TO_BT709: LazyLock<Matrix> =
    LazyLock::new(|| multiply(&invert(&rgb_to_xyz(&BT709)), &rgb_to_xyz(&BT2020)));

/// Matrix roundoff at zero. Keep the lower bound tight for real negative channels.
pub const CLIP_TOLERANCE: f64 = 1e-9;

/// Relative margin for f32 PQ curve roundoff at white (the 600-nit oracle reaches
/// 600.008728). Use the same peak band as the proxy and luminance statistics.
/// This affects counts only. The encoder still clips at exactly 1.
pub const PEAK_TOLERANCE: f64 = super::stats::AT_LIMIT;

/// Displayed BT.2020 nits to relative linear BT.709 in 0..1, and whether a channel was clipped.
pub fn to_sdr(rgb_nits: [f64; 3], peak_nits: f64) -> ([f64; 3], bool) {
    let relative = rgb_nits.map(|channel| channel / peak_nits);
    let bt709 = apply(&BT2020_TO_BT709, relative);
    // The matrix's rows sum to 1 only within rounding, so grey at the peak must not count.
    let clipped = bt709
        .iter()
        .any(|&channel| !(-CLIP_TOLERANCE..=1.0 + PEAK_TOLERANCE).contains(&channel));
    (bt709.map(|channel| channel.clamp(0.0, 1.0)), clipped)
}

/// The sRGB OETF of linear `v` in 0..1.
pub fn srgb_oetf(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Linear 0..1 to an 8-bit sRGB code.
pub fn srgb_code(v: f64) -> u8 {
    (srgb_oetf(v.clamp(0.0, 1.0)) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ITU-R BT.2087 (Table 1, linear BT.2020 to BT.709), published to four decimals.
    const BT2087: Matrix = [
        [1.6605, -0.5876, -0.0728],
        [-0.1246, 1.1329, -0.0083],
        [-0.0182, -0.1006, 1.1187],
    ];

    #[test]
    fn the_matrix_matches_bt2087_and_keeps_white() {
        for row in 0..3 {
            for column in 0..3 {
                let got = BT2020_TO_BT709[row][column];
                assert!(
                    (got - BT2087[row][column]).abs() < 1e-4,
                    "[{row}][{column}]: {got}"
                );
            }
            let sum: f64 = BT2020_TO_BT709[row].iter().sum();
            assert!((sum - 1.0).abs() < 1e-12, "row {row} sums to {sum}");
        }
    }

    /// Grey at the panel peak is white; above it clips; pure BT.2020 green lies outside
    /// BT.709 (negative red and blue) and clips.
    #[test]
    fn the_transform_divides_by_the_peak_and_counts_clips() {
        let (white, clipped) = to_sdr([600.0; 3], 600.0);
        assert!(!clipped);
        assert!(white.iter().all(|&v| (v - 1.0).abs() < 1e-12));
        let (half, _) = to_sdr([50.0; 3], 100.0);
        assert!(half.iter().all(|&v| (v - 0.5).abs() < 1e-12));
        assert!(to_sdr([601.0; 3], 600.0).1);
        let (green, clipped) = to_sdr([0.0, 100.0, 0.0], 600.0);
        assert!(clipped);
        assert_eq!((green[0], green[2]), (0.0, 0.0));
    }

    /// IEC 61966-2-1: linear 0.0031308 encodes to 0.04045, 0.18 to 0.4614, 1 to 1.
    #[test]
    fn the_srgb_oetf_matches_its_breakpoints() {
        assert!((srgb_oetf(0.003_130_8) - 0.04045).abs() < 1e-5);
        assert!((srgb_oetf(0.18) - 0.4614).abs() < 1e-4);
        assert!((srgb_oetf(1.0) - 1.0).abs() < 1e-12);
        assert_eq!(
            (srgb_code(0.0), srgb_code(1.0), srgb_code(2.0)),
            (0, 255, 255)
        );
        assert_eq!(srgb_code(0.18), 118);
    }
}
