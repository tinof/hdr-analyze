//! The images of the review package (docs/DISPLAY_PREVIEW_PLAN.md, "Build decisions"):
//!
//! - target frames: 16-bit PNG in PQ over BT.2020 with a `cICP` chunk (9, 16, 0, 1), the
//!   displayed nits as PQ code values `round(65535 x PQ(nits))`, clipped to 0..10,000 nits;
//! - SDR sheets: the variants side by side through the panel's fixed transform (`sdr`), 8-bit
//!   PNG with an `sRGB` chunk, at most 1600 px on the long edge (a box filter over linear
//!   light by a whole factor);
//! - difference images: candidate minus reference displayed luminance in 12-bit PQ codes on one
//!   common scale ([`DIFF_SCALE_CODES`]) for every frame, panel and candidate, mid grey at 0.
//!
//! No text is drawn into any image; `index.html` carries the captions and the legend's values.
//! Every statistic is measured before resizing.

use anyhow::{Context, Result};
use png::{BitDepth, ColorType, Encoder, SrgbRenderingIntent};

use crate::preview::convert::{pq_inverse, PQ_PEAK_NITS};
use crate::preview::sdr;

/// The long edge of a sheet, at most.
pub const SHEET_MAX: usize = 1600;
/// Pixels between the tiles of a sheet, in a dark grey that no difference colour uses.
pub const GAP: usize = 4;
pub const GAP_CODE: u8 = 40;
/// Full scale of a difference image: candidate minus reference of this many 12-bit PQ codes
/// or more shows the end colour.
pub const DIFF_SCALE_CODES: f64 = 64.0;
/// Difference colours (8-bit sRGB): no change, darker, brighter.
pub const DIFF_ZERO: [u8; 3] = [128, 128, 128];
pub const DIFF_DARKER: [u8; 3] = [0, 90, 230];
pub const DIFF_BRIGHTER: [u8; 3] = [230, 120, 0];

/// A 16-bit PQ BT.2020 PNG of displayed nits, and the channels clipped at 10,000 nits.
pub fn pq_png(width: usize, height: usize, rgb: &[[f64; 3]]) -> Result<(Vec<u8>, u64)> {
    let mut clipped = 0;
    let mut data = Vec::with_capacity(rgb.len() * 6);
    for channel in rgb.iter().flatten() {
        if *channel > PQ_PEAK_NITS {
            clipped += 1;
        }
        let code = (pq_inverse(*channel) * 65535.0).round() as u16;
        data.extend_from_slice(&code.to_be_bytes());
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = Encoder::new(&mut bytes, width as u32, height as u32);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Sixteen);
        let mut writer = encoder.write_header().context("writing a PNG header")?;
        // cICP: BT.2020 primaries, PQ transfer, RGB (identity matrix), full range. It must
        // precede IDAT.
        writer
            .write_chunk(png::chunk::cICP, &[9, 16, 0, 1])
            .context("writing the cICP chunk")?;
        writer
            .write_image_data(&data)
            .context("writing PNG pixels")?;
        writer.finish().context("finishing a PNG")?;
    }
    Ok((bytes, clipped))
}

/// An 8-bit sRGB PNG.
pub fn srgb_png(width: usize, height: usize, rgb: &[[u8; 3]]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = Encoder::new(&mut bytes, width as u32, height as u32);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_source_srgb(SrgbRenderingIntent::Perceptual);
        let mut writer = encoder.write_header().context("writing a PNG header")?;
        writer
            .write_image_data(rgb.as_flattened())
            .context("writing PNG pixels")?;
        writer.finish().context("finishing a PNG")?;
    }
    Ok(bytes)
}

/// The whole factor that keeps `count` tiles of `width x height`, with gaps, within
/// [`SHEET_MAX`] on the long edge.
pub fn sheet_factor(width: usize, height: usize, count: usize) -> usize {
    (1..)
        .find(|&factor| {
            let tile_width = width.div_ceil(factor);
            let tile_height = height.div_ceil(factor);
            tile_width * count + GAP * (count - 1) <= SHEET_MAX && tile_height <= SHEET_MAX
        })
        .expect("a large enough factor fits")
}

/// Box average over `factor x factor` blocks (partial blocks at the edges average what they
/// hold), of any per-pixel value.
pub fn downscale<T: Copy>(
    width: usize,
    height: usize,
    values: &[T],
    factor: usize,
    mut average: impl FnMut(&[T]) -> T,
) -> (usize, usize, Vec<T>) {
    let (out_width, out_height) = (width.div_ceil(factor), height.div_ceil(factor));
    let mut out = Vec::with_capacity(out_width * out_height);
    let mut block = Vec::with_capacity(factor * factor);
    for by in 0..out_height {
        for bx in 0..out_width {
            block.clear();
            for y in by * factor..((by + 1) * factor).min(height) {
                for x in bx * factor..((bx + 1) * factor).min(width) {
                    block.push(values[y * width + x]);
                }
            }
            out.push(average(&block));
        }
    }
    (out_width, out_height, out)
}

pub fn mean_rgb(block: &[[f64; 3]]) -> [f64; 3] {
    let n = block.len() as f64;
    std::array::from_fn(|channel| block.iter().map(|pixel| pixel[channel]).sum::<f64>() / n)
}

pub fn mean(block: &[f64]) -> f64 {
    block.iter().sum::<f64>() / block.len() as f64
}

/// Tiles of one size side by side with grey gaps.
pub fn sheet(
    tile_width: usize,
    tile_height: usize,
    tiles: &[Vec<[u8; 3]>],
) -> (usize, Vec<[u8; 3]>) {
    let width = tile_width * tiles.len() + GAP * (tiles.len() - 1);
    let mut pixels = vec![[GAP_CODE; 3]; width * tile_height];
    for (index, tile) in tiles.iter().enumerate() {
        let left = index * (tile_width + GAP);
        for y in 0..tile_height {
            let row = &tile[y * tile_width..(y + 1) * tile_width];
            pixels[y * width + left..y * width + left + tile_width].copy_from_slice(row);
        }
    }
    (width, pixels)
}

/// One SDR tile: the panel's fixed transform at full resolution, then the box filter over
/// linear light, then the sRGB OETF.
pub fn sdr_tile(
    width: usize,
    height: usize,
    rgb: &[[f64; 3]],
    peak: f64,
    factor: usize,
) -> Vec<[u8; 3]> {
    let linear: Vec<[f64; 3]> = rgb
        .iter()
        .map(|&pixel| sdr::to_sdr(pixel, peak).0)
        .collect();
    let (_, _, small) = downscale(width, height, &linear, factor, mean_rgb);
    small
        .iter()
        .map(|pixel| pixel.map(sdr::srgb_code))
        .collect()
}

/// Candidate minus reference displayed luminance in 12-bit PQ codes.
pub fn delta_codes(candidate: f64, reference: f64) -> f64 {
    4095.0 * (pq_inverse(candidate) - pq_inverse(reference))
}

/// The colour of a difference on the common scale: mid grey at 0, towards blue when darker and
/// orange when brighter, the end colours at [`DIFF_SCALE_CODES`] and beyond.
pub fn diff_colour(codes: f64) -> [u8; 3] {
    let t = (codes / DIFF_SCALE_CODES).clamp(-1.0, 1.0);
    let end = if t < 0.0 { DIFF_DARKER } else { DIFF_BRIGHTER };
    std::array::from_fn(|channel| {
        let zero = f64::from(DIFF_ZERO[channel]);
        (zero + t.abs() * (f64::from(end[channel]) - zero)).round() as u8
    })
}

/// The legend strip: the scale from -[`DIFF_SCALE_CODES`] to +, left to right, 256 x 16.
pub fn legend() -> Result<Vec<u8>> {
    let row: Vec<[u8; 3]> = (0..256)
        .map(|x| diff_colour((f64::from(x) / 255.0 * 2.0 - 1.0) * DIFF_SCALE_CODES))
        .collect();
    let pixels: Vec<[u8; 3]> = (0..16).flat_map(|_| row.iter().copied()).collect();
    srgb_png(256, 16, &pixels)
}

#[cfg(test)]
#[path = "image_tests.rs"]
mod tests;
