//! The frame's mean light level, PQ path (sidecar v9 `frames.luminance_nits`).
//!
//! Every analyzed pixel of the crop contributes its linear-light BT.2020 luminance
//! Y = 0.2627 R + 0.6780 G + 0.0593 B, from its PQ-path R'G'B' (`reduced_set::pq_rgb`, the
//! analyzer's own 4:2:0 chroma sample) with each component clamped to [0, 1] and converted through
//! the ST 2084 EOTF table ([`PQ_EOTF_LUT`]). The per-pixel value is summed in 32.32 fixed point,
//! which is exact and order-independent, so `pixel_light` in `kernels.cu` (the same f32 operations
//! in the same order) gives the same sum bit for bit; [`mean_luminance_nits`] turns the sum into
//! nits for both backends.

use crate::analysis::frame::reduced_set::eotf;

/// 2^32: the per-pixel light (linear light / 10000 nits, in [0, 1]) is summed in 32.32 fixed
/// point. Multiplying by a power of two is exact, so truncating the product loses nothing the
/// kernel keeps.
const FIXED_POINT_SCALE: f32 = 4_294_967_296.0;

/// Linear-light luminance / 10000 nits of one pixel's PQ R'G'B', operation for operation as
/// `pixel_light` in `kernels.cu`. Rust never contracts these operations into an FMA.
pub(crate) fn pixel_light(lut: &[f32], rgb: [f32; 3]) -> f32 {
    let [red, green, blue] = rgb.map(|component| eotf(lut, component.clamp(0.0, 1.0)));
    0.2627 * red + 0.6780 * green + 0.0593 * blue
}

/// [`pixel_light`] in 32.32 fixed point, as the kernel's `fixed_point(pixel_light(...))`.
pub(crate) fn light_fixed_point(lut: &[f32], rgb: [f32; 3]) -> u64 {
    (pixel_light(lut, rgb) * FIXED_POINT_SCALE) as u64
}

/// Mean light level in nits of `count` pixels whose [`light_fixed_point`] values sum to `sum`;
/// 0 when no pixel was analyzed.
pub(crate) fn mean_luminance_nits(sum: u64, count: u64) -> f64 {
    if count == 0 {
        return 0.0;
    }
    sum as f64 / f64::from(FIXED_POINT_SCALE) / count as f64 * 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::frame::reduced_set::PQ_EOTF_LUT;

    /// SMPTE ST 2084 EOTF in f64, normalized signal to nits, written out from the standard's
    /// constants (independent of the analyzer's table and of `histogram::pq_to_nits`).
    fn st2084_nits(signal: f64) -> f64 {
        let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
        let (c1, c2, c3) = (
            3424.0 / 4096.0,
            2413.0 / 4096.0 * 32.0,
            2392.0 / 4096.0 * 32.0,
        );
        let e = signal.clamp(0.0, 1.0).powf(1.0 / m2);
        10_000.0 * ((e - c1).max(0.0) / (c2 - c3 * e)).powf(1.0 / m1)
    }

    #[test]
    fn pixel_luminance_matches_the_f64_reference() {
        let lut = PQ_EOTF_LUT.as_slice();
        for (label, rgb) in [
            ("neutral", [0.5f32, 0.5, 0.5]),
            ("dark neutral", [0.1, 0.1, 0.1]),
            ("saturated", [0.62, 0.18, 0.08]),
            ("clipping", [1.2, -0.1, 0.3]),
            ("white", [1.0, 1.0, 1.0]),
        ] {
            let [r, g, b] = rgb.map(|c| st2084_nits(f64::from(c)));
            let expected = 0.2627 * r + 0.6780 * g + 0.0593 * b;
            let measured = f64::from(pixel_light(lut, rgb)) * 10_000.0;
            assert!(
                (measured - expected).abs() <= 2e-4 * expected + 1e-4,
                "{label}: {measured} nits vs {expected}"
            );
            // The fixed point keeps the f32 value: a single pixel reads back unchanged.
            let mean = mean_luminance_nits(light_fixed_point(lut, rgb), 1);
            assert!(
                (mean - measured).abs() <= 1e-5,
                "{label}: {mean} vs {measured}"
            );
        }
        // Luminance weighs green most: equal PQ signals in one channel give unequal light.
        let red = pixel_light(lut, [0.6, 0.0, 0.0]);
        let green = pixel_light(lut, [0.0, 0.6, 0.0]);
        assert!(green > 2.0 * red, "{green} vs {red}");
    }

    #[test]
    fn mean_luminance_from_the_fixed_point_sum() {
        // 100 pixels at 1/100 of 10000 nits sum to 2^32 in 32.32 fixed point.
        assert_eq!(mean_luminance_nits(1 << 32, 100), 100.0);
        assert_eq!(mean_luminance_nits(1 << 32, 1), 10_000.0);
        assert_eq!(mean_luminance_nits(0, 7), 0.0);
        assert_eq!(mean_luminance_nits(123, 0), 0.0);
    }
}
