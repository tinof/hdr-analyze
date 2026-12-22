//! One picture measured for `--light`: the PQ path of `analyze_native_frame_cropped` on one pixel
//! of every 2x2 block.
//!
//! It runs on one thread and sums in pixel order, because the workers already take a core each and
//! a sum of floating-point rows must not depend on how threads share them.

use anyhow::Result;
use ffmpeg_next::{format, frame};

use crate::analysis::frame::reduced_set::{pq_rgb, PQ_EOTF_LUT};
use crate::analysis::frame::{
    light_fixed_point, low_percentile_pq, mean_luminance_nits, pixel_pq_bin, PQ_HIST_BINS,
};
use crate::crop::CropRect;

/// Side of the blocks. The chroma of 4:2:0 video has that spacing too, so each chroma sample is
/// read once. Which pixel of a block is read changes from block to block: always the same one
/// would see only every second row and column, and miss half of a picture of fine lines.
const BLOCK: usize = 2;

/// What `--light` records of a picture; the fields mean what they mean in `FrameL1Measurement`,
/// over the sampled pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureLight {
    pub min_pq: f64,
    pub avg_luma_pq: f64,
    pub avg_max_rgb_pq: f64,
    pub max_rgb_pq: f64,
    pub luminance_nits: f64,
}

/// The 10-bit codes of one row of a plane.
fn row(picture: &frame::Video, plane: usize, y: usize) -> impl Fn(usize) -> u16 + '_ {
    let data = &picture.data(plane)[y * picture.stride(plane)..];
    move |x| u16::from_le_bytes([data[2 * x], data[2 * x + 1]]) & 0x03FF
}

pub fn measure_picture(
    picture: &frame::Video,
    crop: &CropRect,
    min_percentile: f64,
) -> Result<PictureLight> {
    if picture.format() != format::Pixel::YUV420P10LE {
        anyhow::bail!(
            "the video decodes to {:?}, and --light measures 10-bit 4:2:0 only",
            picture.format()
        );
    }
    let (right, bottom) = (crop.x + crop.width, crop.y + crop.height);
    if right > picture.width() || bottom > picture.height() || crop.width == 0 || crop.height == 0 {
        anyhow::bail!(
            "the active area {}x{} at ({}, {}) does not fit a {}x{} picture",
            crop.width,
            crop.height,
            crop.x,
            crop.y,
            picture.width(),
            picture.height()
        );
    }
    let eotf = PQ_EOTF_LUT.as_slice();
    let mut histogram = vec![0u64; PQ_HIST_BINS];
    let (mut sum_luma, mut sum_max_rgb, mut sum_light) = (0.0f64, 0.0f64, 0u64);
    let mut highest = 0.0f32;
    let mut count = 0u64;
    let (right, bottom) = (right as usize, bottom as usize);
    for (line, top) in (crop.y as usize..bottom).step_by(BLOCK).enumerate() {
        let rows = [top, (top + 1).min(bottom - 1)].map(|y| {
            (
                row(picture, 0, y),
                row(picture, 1, y / 2),
                row(picture, 2, y / 2),
            )
        });
        for (column, left) in (crop.x as usize..right).step_by(BLOCK).enumerate() {
            // The right column in every second row of blocks, the lower row in every second column.
            let x = (left + line % 2).min(right - 1);
            let (luma, cb, cr) = &rows[column % 2];
            let code = luma(x);
            let rgb = pq_rgb(code, cb(x / 2), cr(x / 2));
            let [red, green, blue] = rgb;
            let max_rgb = red.max(green.max(blue)).clamp(0.0, 1.0);
            sum_luma += ((f64::from(code) - 64.0) / 876.0).clamp(0.0, 1.0);
            sum_max_rgb += f64::from(max_rgb);
            sum_light += light_fixed_point(eotf, rgb);
            highest = highest.max(max_rgb);
            histogram[pixel_pq_bin(max_rgb)] += 1;
            count += 1;
        }
    }
    Ok(PictureLight {
        min_pq: low_percentile_pq(&histogram, min_percentile),
        avg_luma_pq: sum_luma / count as f64,
        avg_max_rgb_pq: sum_max_rgb / count as f64,
        max_rgb_pq: f64::from(highest),
        luminance_nits: mean_luminance_nits(sum_light, count),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::frame::{analyze_native_frame_cropped, FrameAnalysisOptions};
    use crate::analysis::hlg::ChromaSiting;
    use crate::cli::{PeakDomain, PeakEstimator};
    use crate::ffmpeg_io::TransferFunction;

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 48;
    const CROP: CropRect = CropRect {
        x: 4,
        y: 6,
        width: 52,
        height: 36,
    };

    /// `code(plane, x, y)` gives the 10-bit code of every sample.
    fn picture(code: impl Fn(usize, usize, usize) -> u16) -> frame::Video {
        let mut picture = frame::Video::new(format::Pixel::YUV420P10LE, WIDTH, HEIGHT);
        for plane in 0..3 {
            let shift = usize::from(plane > 0);
            let stride = picture.stride(plane);
            let data = picture.data_mut(plane);
            for y in 0..HEIGHT as usize >> shift {
                for x in 0..WIDTH as usize >> shift {
                    let bytes = code(plane, x, y).to_le_bytes();
                    data[y * stride + 2 * x..][..2].copy_from_slice(&bytes);
                }
            }
        }
        picture
    }

    /// A luma gradient, dark to bright, that is flat inside each 2x2 block; the chroma runs from
    /// neutral to saturated red and blue.
    fn gradient(plane: usize, x: usize, y: usize) -> u16 {
        match plane {
            0 => (70 + 11 * (x / 2) + 23 * (y / 2)) as u16,
            1 => (512 + 9 * x) as u16,
            _ => (300 + 15 * y) as u16,
        }
    }

    fn full(picture: &frame::Video, min_percentile: f64) -> crate::l1_sidecar::FrameL1Measurement {
        let options = FrameAnalysisOptions {
            denoise_mode: "off",
            transfer_function: TransferFunction::Pq,
            hlg_composer: dovi84_composer::Composer::Bt2100V1,
            chroma_siting: ChromaSiting::Left,
            peak_domain: PeakDomain::MaxRgb,
            min_percentile,
            peak_estimator: PeakEstimator::Max,
            peak_percentile: 99.99,
            dump_max_rgb: false,
        };
        analyze_native_frame_cropped(picture, &CROP, &options)
            .unwrap()
            .l1
    }

    /// The four pixels of every 2x2 block are equal, so one of them stands for all four and the
    /// full analysis of the same picture is the expected value.
    #[test]
    fn a_picture_flat_in_2x2_blocks_measures_like_the_full_analysis() {
        let picture = picture(gradient);
        let expected = full(&picture, 5.0);
        let measured = measure_picture(&picture, &CROP, 5.0).unwrap();
        // The clip reaches both a dark minimum and a clipped maximum, or the test shows little.
        assert!(expected.min_pq > 0.0 && expected.min_pq < 0.5);
        assert!(expected.max_rgb_pq > 0.9, "{}", expected.max_rgb_pq);
        assert_eq!(measured.min_pq, expected.min_pq);
        assert_eq!(measured.max_rgb_pq, expected.max_rgb_pq);
        assert_eq!(Some(measured.luminance_nits), expected.luminance_nits);
        assert!((measured.avg_max_rgb_pq - expected.avg_max_rgb_pq).abs() < 1e-12);
        assert!((measured.avg_luma_pq - expected.avg_luma_pq).abs() < 1e-12);
    }

    /// Neutral luma that alternates between two codes, so a sample that always took the same pixel
    /// of a block would see only one of them. Every pixel is the expected value.
    #[test]
    fn fine_lines_and_checks_measure_like_every_pixel() {
        let patterns: [fn(usize, usize) -> usize; 5] = [
            |_, y| y % 2,
            |x, _| x % 2,
            |x, y| (x + y) % 2,
            |_, y| y / 2 % 2,
            |x, _| x / 2 % 2,
        ];
        for (index, pattern) in patterns.iter().enumerate() {
            let picture = picture(|plane, x, y| match plane {
                0 => [240, 320][pattern(x, y)],
                _ => 512,
            });
            let expected = full(&picture, 0.1);
            let measured = measure_picture(&picture, &CROP, 0.1).unwrap();
            let difference = 4095.0 * (measured.avg_max_rgb_pq - expected.avg_max_rgb_pq);
            assert!(
                difference.abs() < 1e-6,
                "pattern {index}: {difference} codes"
            );
            assert_eq!(measured.max_rgb_pq, expected.max_rgb_pq, "pattern {index}");
        }
    }

    /// One pixel of every 2x2 block is read: the right column in every second row of blocks and
    /// the lower row in every second column of them. None is read outside the crop.
    #[test]
    fn the_other_pixels_do_not_count() {
        let expected = measure_picture(&picture(gradient), &CROP, 0.1).unwrap();
        let disturbed = picture(|plane, x, y| {
            // The corner of the crop is on even pixels, and at an odd block row (6 / 2).
            let (column, line) = (x / 2 + CROP.x as usize / 2, y / 2 + CROP.y as usize / 2);
            let sampled = plane > 0 || (x % 2 == line % 2 && y % 2 == column % 2);
            let shift = usize::from(plane > 0);
            let (left, top) = (CROP.x as usize >> shift, CROP.y as usize >> shift);
            let inside = (left..left + (CROP.width as usize >> shift)).contains(&x)
                && (top..top + (CROP.height as usize >> shift)).contains(&y);
            if sampled && inside {
                gradient(plane, x, y)
            } else {
                940
            }
        });
        assert_eq!(measure_picture(&disturbed, &CROP, 0.1).unwrap(), expected);
    }

    #[test]
    fn a_picture_it_cannot_read_is_an_error() {
        let eight_bit = frame::Video::new(format::Pixel::YUV420P, WIDTH, HEIGHT);
        let error = measure_picture(&eight_bit, &CROP, 0.1).unwrap_err();
        assert!(error.to_string().contains("10-bit 4:2:0"), "{error}");
        let wide = CropRect {
            width: WIDTH - CROP.x + 2,
            ..CROP
        };
        let error = measure_picture(&picture(gradient), &wide, 0.1).unwrap_err();
        assert!(error.to_string().contains("does not fit"), "{error}");
    }
}
