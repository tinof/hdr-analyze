//! The frame's mean light level, PQ path (sidecar v9 `frames.luminance_nits`).
//!
//! Every analyzed pixel of the crop contributes its linear-light BT.2020 luminance
//! Y = 0.2627 R + 0.6780 G + 0.0593 B, from its PQ-path R'G'B' (`reduced_set::pq_rgb`, the
//! analyzer's own 4:2:0 chroma sample) with each component clamped to [0, 1] and converted through
//! the ST 2084 EOTF table ([`PQ_EOTF_LUT`]). The per-pixel value is summed in 32.32 fixed point,
//! which is exact and order-independent, so `pixel_light` in `kernels.cu` (the same f32 operations
//! in the same order) gives the same sum bit for bit; [`mean_luminance_nits`] turns the sum into
//! nits for both backends.
//!
//! [`pixel_light`] and [`light_fixed_point`] are that per-pixel definition, the kernel's mirror.
//! The CPU analysis sums it a chroma row at a time ([`chroma_row_light_sum`]), in blocks of
//! plain loops the compiler can vectorise. The blocks perform the same f32 operations on the same
//! operands; only the integer forms of two exact steps differ (see [`block_light_sum`]).

use crate::analysis::frame::reduced_set::{eotf, pq_rgb, Planes, EOTF_LUT_INTERVALS};

/// 2^32: the per-pixel light (linear light / 10000 nits, in [0, 1]) is summed in 32.32 fixed
/// point. Multiplying by a power of two is exact, so truncating the product loses nothing the
/// kernel keeps.
const FIXED_POINT_SCALE: f32 = 4_294_967_296.0;

/// The EOTF table (`PQ_EOTF_LUT`) as an array, so the row pass looks it up without bounds checks.
pub(crate) type EotfTable = [f32; EOTF_LUT_INTERVALS + 1];

/// Pixels per block of the row pass. Each pixel adds at most 2^16 (the light is at most 1 plus
/// rounding) to the block's integer part and less than 2^16 to its fraction, so a block of 64
/// stays far inside `u32`.
const BLOCK: usize = 64;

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

/// The sum of [`light_fixed_point`] over the pixels of chroma row `cy`'s luma rows that the CPU
/// analysis counts: rows in `y_start..y_end`, columns in `x_start..x_end`, and only pixels whose
/// luma code and both chroma codes lie inside their planes (the analysis loop's checks).
pub(crate) fn chroma_row_light_sum(
    table: &EotfTable,
    planes: &Planes<'_>,
    cy: usize,
    (x_start, x_end): (usize, usize),
    (y_start, y_end): (usize, usize),
) -> u64 {
    let (Some(u_row), Some(v_row)) = (
        planes.u.get(cy.saturating_mul(planes.u_stride)..),
        planes.v.get(cy.saturating_mul(planes.v_stride)..),
    ) else {
        return 0;
    };
    // Column x reads chroma sample x / 2, whose two bytes must lie inside both chroma rows.
    let chroma_stop = 2 * (u_row.len() / 2).min(v_row.len() / 2);
    let mut rows: [Option<(&[u8], usize)>; 2] = [None, None];
    for (slot, y) in rows.iter_mut().zip([2 * cy, 2 * cy + 1]) {
        if y < y_start || y >= y_end {
            continue;
        }
        if let Some(luma_row) = planes.y.get(y.saturating_mul(planes.y_stride)..) {
            *slot = Some((luma_row, x_end.min(chroma_stop).min(luma_row.len() / 2)));
        }
    }
    let chroma = (u_row, v_row);
    match rows {
        // Both luma rows of the pair share the chroma decode.
        [Some((top, top_stop)), Some((bottom, bottom_stop))] if top_stop == bottom_stop => {
            rows_light_sum(table, &[top, bottom], chroma, x_start, top_stop)
        }
        _ => rows
            .into_iter()
            .flatten()
            .map(|(luma_row, stop)| rows_light_sum(table, &[luma_row], chroma, x_start, stop))
            .sum(),
    }
}

/// The light sum of columns `x_start..x_stop` of luma rows that share the chroma rows `u_row`,
/// `v_row` (all slices start at column 0 and hold the columns' codes). An odd first or last
/// column goes through [`light_fixed_point`]; the even-aligned rest through [`block_light_sum`].
fn rows_light_sum(
    table: &EotfTable,
    luma_rows: &[&[u8]],
    (u_row, v_row): (&[u8], &[u8]),
    x_start: usize,
    x_stop: usize,
) -> u64 {
    if x_start >= x_stop {
        return 0;
    }
    let code =
        |row: &[u8], offset: usize| u16::from_le_bytes([row[offset], row[offset + 1]]) & 0x03FF;
    let single = |luma_row: &[u8], x: usize| {
        let chroma = 2 * (x / 2);
        let rgb = pq_rgb(
            code(luma_row, 2 * x),
            code(u_row, chroma),
            code(v_row, chroma),
        );
        light_fixed_point(table, rgb)
    };
    let mut sum = 0;
    let mut start = x_start;
    if start % 2 == 1 {
        sum += luma_rows.iter().map(|row| single(row, start)).sum::<u64>();
        start += 1;
    }
    let mut stop = x_stop;
    if stop % 2 == 1 {
        stop -= 1;
        sum += luma_rows.iter().map(|row| single(row, stop)).sum::<u64>();
    }
    // Columns start..stop, both even: chroma samples start / 2..stop / 2, whose bytes are
    // start..stop of the chroma rows.
    for block_start in (start..stop).step_by(BLOCK) {
        let block_stop = (block_start + BLOCK).min(stop);
        let offsets = chroma_offsets(
            &u_row[block_start..block_stop],
            &v_row[block_start..block_stop],
        );
        for luma_row in luma_rows {
            sum += block_light_sum(table, &luma_row[2 * block_start..2 * block_stop], &offsets);
        }
    }
    sum
}

/// Per pixel of a block, `1.4746 * cr` and `1.8814 * cb` of its chroma sample: the products
/// `pq_rgb` adds to Y', computed once per sample and repeated for its two columns.
struct ChromaOffsets {
    red: [f32; BLOCK],
    blue: [f32; BLOCK],
    pixels: usize,
}

fn chroma_offsets(cb_bytes: &[u8], cr_bytes: &[u8]) -> ChromaOffsets {
    let mut offsets = ChromaOffsets {
        red: [0.0; BLOCK],
        blue: [0.0; BLOCK],
        pixels: cb_bytes.len(),
    };
    for (((cb_code, cr_code), red), blue) in cb_bytes
        .chunks_exact(2)
        .zip(cr_bytes.chunks_exact(2))
        .zip(offsets.red.chunks_exact_mut(2))
        .zip(offsets.blue.chunks_exact_mut(2))
    {
        let cb_code = u16::from_le_bytes([cb_code[0], cb_code[1]]) & 0x03FF;
        let cr_code = u16::from_le_bytes([cr_code[0], cr_code[1]]) & 0x03FF;
        let cb = (f32::from(cb_code) - 512.0) / 896.0;
        let cr = (f32::from(cr_code) - 512.0) / 896.0;
        red.fill(1.4746 * cr);
        blue.fill(1.8814 * cb);
    }
    offsets
}

/// The [`light_fixed_point`] sum of one block's pixels (`luma` holds their codes). Per pixel and
/// component the f32 operations of `pq_rgb`, `eotf` and [`pixel_light`] run in the same order on
/// the same operands, in loops without branches. Two steps take another, exact form:
/// - The table index is `(position as i32).clamp(0, 4095)`, which equals `eotf`'s
///   `(position as usize).min(4095)` for every f32 position.
/// - The fixed point splits at 2^16: `scaled = light * 2^16`, `high = scaled as i32` and
///   `low = ((scaled - high) * 2^16) as i32`. Both scalings are exact, and so is the subtraction
///   (Sterbenz: `high <= scaled < 2 * high` once `scaled >= 1`), so `high * 2^16 + low` equals
///   `(light * 2^32) as u64` for 0 <= light < 2^15.
#[inline(never)]
fn block_light_sum(table: &EotfTable, luma: &[u8], offsets: &ChromaOffsets) -> u64 {
    const MAX_INDEX: i32 = EOTF_LUT_INTERVALS as i32 - 1;
    let pixels = offsets.pixels;
    let mut index = [[0u32; BLOCK]; 3];
    let mut fraction = [[0.0f32; BLOCK]; 3];
    for (pixel, (code, (red_offset, blue_offset))) in luma
        .chunks_exact(2)
        .zip(offsets.red[..pixels].iter().zip(&offsets.blue[..pixels]))
        .enumerate()
    {
        let y_code = u16::from_le_bytes([code[0], code[1]]) & 0x03FF;
        let y_signal = (f32::from(y_code) - 64.0) / 876.0;
        let red = y_signal + red_offset;
        let blue = y_signal + blue_offset;
        let green = (y_signal - 0.2627 * red - 0.0593 * blue) / 0.6780;
        for (channel, component) in [red, green, blue].into_iter().enumerate() {
            let position = component.clamp(0.0, 1.0) * EOTF_LUT_INTERVALS as f32;
            let table_index = (position as i32).clamp(0, MAX_INDEX);
            index[channel][pixel] = table_index as u32;
            fraction[channel][pixel] = position - table_index as f32;
        }
    }
    let mut high_sum = 0u32;
    let mut low_sum = 0u32;
    for pixel in 0..pixels {
        let [red, green, blue] = [0, 1, 2].map(|channel| {
            let table_index = index[channel][pixel] as usize;
            let (value, next) = (table[table_index], table[table_index + 1]);
            value + fraction[channel][pixel] * (next - value)
        });
        let (high, low) = fixed_point_halves(0.2627 * red + 0.6780 * green + 0.0593 * blue);
        high_sum += high;
        low_sum += low;
    }
    (u64::from(high_sum) << 16) + u64::from(low_sum)
}

/// `(light * 2^32) as u64` split at 2^16 as `(high, low)`, value `(high << 16) + low`, for
/// 0 <= light < 2^15 (see [`block_light_sum`]). `i32` casts, which vectorise, then reinterpreted
/// (both halves are non-negative).
#[inline(always)]
fn fixed_point_halves(light: f32) -> (u32, u32) {
    let scaled = light * 65_536.0;
    let high = scaled as i32;
    let low = ((scaled - high as f32) * 65_536.0) as i32;
    (high as u32, low as u32)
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

    /// The split fixed point of the row pass equals the kernel's `(light * 2^32) as u64` for
    /// every light value a pixel can take: a sweep of f32 bit patterns over [0, 1], every
    /// multiple of 2^-16 and its neighbours (where `high` steps), and the edge values.
    #[test]
    fn split_fixed_point_equals_the_truncated_product() {
        let check = |light: f32| {
            let (high, low) = fixed_point_halves(light);
            assert_eq!(
                (u64::from(high) << 16) + u64::from(low),
                (light * FIXED_POINT_SCALE) as u64,
                "light {light:e} (bits {:#010x})",
                light.to_bits()
            );
        };
        for bits in (0..=1.0f32.to_bits()).step_by(997) {
            check(f32::from_bits(bits));
        }
        for step in 0..=65_536u32 {
            let light = step as f32 / 65_536.0;
            for value in [light.next_down(), light, light.next_up()] {
                if value >= 0.0 {
                    check(value);
                }
            }
        }
        let two_to_minus_32 = 1.0 / FIXED_POINT_SCALE;
        for light in [
            -0.0,
            f32::from_bits(1),
            two_to_minus_32.next_down(),
            two_to_minus_32,
            1.0f32.next_down(),
            1.0,
            1.0f32.next_up(),
            1.001,
        ] {
            check(light);
        }
    }

    /// One 10-bit row of `codes`, little-endian, optionally cut `short` bytes before its end.
    fn row(codes: impl IntoIterator<Item = u16>, short: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = codes.into_iter().flat_map(u16::to_le_bytes).collect();
        bytes.truncate(bytes.len() - short);
        bytes
    }

    /// The row pass sums exactly what [`light_fixed_point`] gives pixel by pixel, over the
    /// pixels whose luma and chroma codes lie inside their rows: blocks of peak white (the
    /// largest per-block integer sums), saturated chroma, codes above 10 bits, rows cut short
    /// at odd byte counts, and spans that start and stop on odd columns.
    #[test]
    fn row_pass_equals_the_per_pixel_sum() {
        let table: &EotfTable = PQ_EOTF_LUT.as_slice().try_into().expect("table size");
        let oracle = |luma: [&[u8]; 2], u: &[u8], v: &[u8], (x_start, x_end): (usize, usize)| {
            let code = |data: &[u8], offset: usize| {
                data.get(offset..offset + 2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]) & 0x03FF)
            };
            let mut sum = 0;
            for luma_row in luma {
                for x in x_start..x_end {
                    let codes = (
                        code(luma_row, 2 * x),
                        code(u, x / 2 * 2),
                        code(v, x / 2 * 2),
                    );
                    if let (Some(y_code), Some(cb), Some(cr)) = codes {
                        sum += light_fixed_point(table, pq_rgb(y_code, cb, cr));
                    }
                }
            }
            sum
        };
        let width = 200;
        let mixed = |seed: u16| {
            (0..width as u16).map(move |i| match (i + seed) % 5 {
                0 => 1023,
                1 => 0,
                2 => 0xFC00 | 700,
                3 => 940,
                _ => 64 + (i * 37 + seed) % 960,
            })
        };
        let cases: [(&str, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>); 5] = [
            (
                "peak white",
                row([1023; 200], 0),
                row([1023; 200], 0),
                row([512; 100], 0),
                row([512; 100], 0),
            ),
            (
                "saturated chroma",
                row([1023; 200], 0),
                row([940; 200], 0),
                row([0; 100], 0),
                row([1023; 100], 0),
            ),
            (
                "mixed codes",
                row(mixed(0), 0),
                row(mixed(3), 0),
                row(mixed(1).take(100), 0),
                row(mixed(2).take(100), 0),
            ),
            (
                "bottom row cut short",
                row(mixed(4), 0),
                row(mixed(1), 77),
                row(mixed(2).take(100), 0),
                row(mixed(3).take(100), 0),
            ),
            (
                "chroma rows cut short",
                row(mixed(5), 0),
                row(mixed(6), 0),
                row(mixed(7).take(100), 31),
                row(mixed(8).take(100), 1),
            ),
        ];
        for (label, top, bottom, u, v) in &cases {
            let luma: Vec<u8> = top.iter().chain(bottom).copied().collect();
            let planes = Planes {
                y: &luma,
                y_stride: top.len(),
                u,
                u_stride: u.len(),
                v,
                v_stride: v.len(),
                width,
                height: 2,
            };
            for span in [
                (0, width),
                (1, width),
                (0, 199),
                (3, 130),
                (64, 128),
                (5, 6),
                (7, 7),
            ] {
                for rows in [(0, 2), (0, 1), (1, 2)] {
                    let luma_rows = match rows {
                        (0, 2) => [top.as_slice(), bottom.as_slice()],
                        (0, 1) => [top.as_slice(), &[]],
                        _ => [&[], bottom.as_slice()],
                    };
                    assert_eq!(
                        chroma_row_light_sum(table, &planes, 0, span, rows),
                        oracle(luma_rows, u, v, span),
                        "{label}, columns {span:?}, rows {rows:?}"
                    );
                }
            }
        }
        // Peak white is the largest light a pixel takes (1 - 2^-24 in f32, just under 2^32 in
        // fixed point): 2 rows x 200 pixels of it, the u32 block sums at their fullest.
        let white = &cases[0];
        let luma: Vec<u8> = white.1.iter().chain(&white.2).copied().collect();
        let planes = Planes {
            y: &luma,
            y_stride: white.1.len(),
            u: &white.3,
            u_stride: white.3.len(),
            v: &white.4,
            v_stride: white.4.len(),
            width,
            height: 2,
        };
        assert_eq!(
            chroma_row_light_sum(table, &planes, 0, (0, width), (0, 2)),
            400 * ((1 << 32) - (1 << 8))
        );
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
