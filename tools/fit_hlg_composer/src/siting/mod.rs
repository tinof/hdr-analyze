//! `chroma-siting`: how the analyzer's 4:2:0 handling of the Profile 8.4 decode compares with
//! the spec composer and with a renderer that upsamples chroma first (docs/HLG_COMPOSER.md §9).
//!
//! Three decodes of the same 10-bit 4:2:0 HLG frame:
//! - **analyzer** (`hdr_analyzer_mvp` `analysis/frame.rs`): each chroma sample is shared by its
//!   2×2 quad and the MMR takes each pixel's own luma.
//! - **spec** (ETSI GS CCM 001 v1.1.1 §5.4.2.3.3): the MMR runs at chroma resolution on luma
//!   down-sampled to the chroma positions; the display upsamples the composed chroma. `spec-float`
//!   keeps the analyzer's arithmetic (`code / 1023`, f32) so only the structure differs;
//!   `spec-fixed` is the spec's integer arithmetic (`code / 1024`, 16-bit output, input clamps
//!   to the pivot ranges).
//! - **renderer** (libplacebo): chroma upsampled to full resolution first, then the MMR with each
//!   pixel's own luma.
//!
//! Every variant ends in max(R′,G′,B′) clamped to the RPU's source range, as the analyzer.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};

use anyhow::{bail, ensure, Context, Result};
use dolby_vision::rpu::profiles::{profile84::Profile84, DoviProfile};
use dolby_vision::rpu::rpu_data_mapping::RpuDataMapping;
use dovi84_composer::Composer;
use rayon::prelude::*;

use crate::model::{Decoder, LUMA_GAIN, LUMA_OFFSET};
use crate::report::FlatDecode;

mod resample;
mod spec;

#[cfg(test)]
pub use resample::taps;
use resample::Plane;
pub use resample::{downsample_luma, Upsample};
#[cfg(test)]
use spec::cumulative_pivots;
pub use spec::{SpecComposer, OUTPUT_ONE};

/// Variant names, in output order. Index 0 is the analyzer, which the differences refer to.
pub const VARIANTS: [&str; 9] = [
    "analyzer",
    "spec-float-nearest",
    "spec-float-left",
    "spec-float-topleft",
    "spec-fixed-nearest",
    "spec-fixed-left",
    "spec-fixed-topleft",
    "renderer-left",
    "renderer-topleft",
];
const RENDERER_LEFT: usize = 7;
const RENDERER_TOPLEFT: usize = 8;

/// Histogram of per-pixel differences: 0.02-code bins over the whole 12-bit range, so no
/// percentile saturates.
const DIFF_STEP: f64 = 0.02;
const DIFF_BINS: usize = (4096.0 / DIFF_STEP) as usize + 1;

/// Everything one frame needs, built once per composer.
pub struct Variants {
    decoder: Decoder,
    spec: SpecComposer,
    /// Spec-fixed luma term per BL code, as the analyzer's luma term but from the 16-bit output.
    fixed_luma_term: Vec<f32>,
    source_range: [f32; 2],
}

impl Variants {
    pub fn new(mapping: &RpuDataMapping) -> Result<Self> {
        let decoder = Decoder::new(mapping);
        let spec = SpecComposer::new(mapping)?;
        let fixed_luma_term = (0..1024_u16)
            .map(|code| {
                let y = f64::from(spec.luma(code)) / f64::from(OUTPUT_ONE);
                ((y - LUMA_OFFSET) * LUMA_GAIN) as f32
            })
            .collect();
        let dm = Profile84::dm_data();
        Ok(Self {
            decoder,
            spec,
            fixed_luma_term,
            source_range: [
                (f64::from(dm.source_min_pq) / 4095.0) as f32,
                (f64::from(dm.source_max_pq) / 4095.0) as f32,
            ],
        })
    }

    fn max_rgb(&self, rgb: [f32; 3]) -> f32 {
        rgb[0]
            .max(rgb[1])
            .max(rgb[2])
            .clamp(self.source_range[0], self.source_range[1])
    }

    /// max(R′,G′,B′) of every variant for every pixel of one frame, in normalized PQ. Without
    /// `per_pixel_mmr` the variants that run the MMR per pixel (analyzer, renderer) are NaN:
    /// they cost most of the time and the spec variants do not need them.
    pub fn frame(&self, frame: &Frame<'_>, per_pixel_mmr: bool) -> Vec<[f32; 9]> {
        let (width, height) = (frame.width, frame.height);
        let (width_c, height_c) = (width / 2, height / 2);
        let down = downsample_luma(frame.y, width, height);
        let composed: Vec<([f32; 2], [f32; 2])> = (0..width_c * height_c)
            .into_par_iter()
            .map(|k| {
                let (s0, s1, s2) = (down[k], frame.cb[k], frame.cr[k]);
                let (float, _) = self.decoder.reshape_chroma(
                    Decoder::normalize(s0),
                    Decoder::normalize(s1),
                    Decoder::normalize(s2),
                );
                let fixed = [0, 1].map(|c| f32::from(self.spec.chroma(c, s0, s1, s2)) / OUTPUT_ONE);
                (float, fixed)
            })
            .collect();
        let float_planes: [Vec<f32>; 2] =
            [0, 1].map(|c| composed.iter().map(|(float, _)| float[c]).collect());
        let fixed_planes: [Vec<f32>; 2] =
            [0, 1].map(|c| composed.iter().map(|(_, fixed)| fixed[c]).collect());
        let float = float_planes
            .each_ref()
            .map(|data| Plane::new(data, width_c, height_c));
        let fixed = fixed_planes
            .each_ref()
            .map(|data| Plane::new(data, width_c, height_c));
        let bl = [
            Plane {
                data: frame.cb,
                width_c,
                height_c,
            },
            Plane {
                data: frame.cr,
                width_c,
                height_c,
            },
        ];

        (0..height)
            .into_par_iter()
            .flat_map_iter(|y| {
                let (float, fixed, bl) = (&float, &fixed, &bl);
                (0..width).map(move |x| {
                    let y_code = frame.y[y * width + x];
                    let luma = self.decoder.luma_term_f32(y_code);
                    let quad = (y / 2) * width_c + x / 2;
                    let mut out = [f32::NAN; 9];
                    if per_pixel_mmr {
                        out[0] = self.max_rgb(
                            self.decoder
                                .rgb_pq(y_code, frame.cb[quad], frame.cr[quad])
                                .0,
                        );
                    }
                    for (k, mode) in [Upsample::Nearest, Upsample::Left, Upsample::TopLeft]
                        .into_iter()
                        .enumerate()
                    {
                        let chroma = [float[0].sample(mode, x, y), float[1].sample(mode, x, y)];
                        out[1 + k] = self.max_rgb(self.decoder.compose(luma, chroma));
                        let chroma = [fixed[0].sample(mode, x, y), fixed[1].sample(mode, x, y)];
                        out[4 + k] = self.max_rgb(
                            self.decoder
                                .compose(self.fixed_luma_term[usize::from(y_code)], chroma),
                        );
                    }
                    for (slot, mode) in [
                        (RENDERER_LEFT, Upsample::Left),
                        (RENDERER_TOPLEFT, Upsample::TopLeft),
                    ]
                    .into_iter()
                    .filter(|_| per_pixel_mmr)
                    {
                        let (chroma, _) = self.decoder.reshape_chroma(
                            Decoder::normalize(y_code),
                            bl[0].sample(mode, x, y) / 1023.0,
                            bl[1].sample(mode, x, y) / 1023.0,
                        );
                        out[slot] = self.max_rgb(self.decoder.compose(luma, chroma));
                    }
                    out
                })
            })
            .collect()
    }
}

/// The spec composer on a flat field: every pixel the same code triple, so the down-sampled luma
/// is the luma code itself (`(c + 2c + c + 2) >> 2 = c`, `(c + c + 1) >> 1 = c`) and every
/// upsampler returns the one composed chroma value. This is what the criteria of
/// docs/HLG_COMPOSER.md section 6 measure.
impl Variants {
    /// The two 16-bit composed chroma outputs of a flat field.
    pub fn flat_chroma16(&self, y: u16, cb: u16, cr: u16) -> [u16; 2] {
        [0, 1].map(|c| self.spec.chroma(c, y, cb, cr))
    }

    /// The 16-bit mapped luma of one code.
    pub fn luma16(&self, code: u16) -> u16 {
        self.spec.luma(code)
    }

    /// Raw spec-fixed R′G′B′ of a flat field, normalized PQ, no source-range clamp.
    pub fn flat_rgb(&self, y: u16, cb: u16, cr: u16) -> [f32; 3] {
        let chroma = self
            .flat_chroma16(y, cb, cr)
            .map(|c| f32::from(c) / OUTPUT_ONE);
        self.decoder
            .compose(self.fixed_luma_term[usize::from(y.min(1023))], chroma)
    }

    /// Spec-fixed max(R′,G′,B′) of a flat field, clamped to the source range as the analyzer.
    pub fn flat_max_rgb(&self, y: u16, cb: u16, cr: u16) -> f32 {
        self.max_rgb(self.flat_rgb(y, cb, cr))
    }
}

impl FlatDecode for Variants {
    /// The clamp flag reports a saturated 16-bit chroma output (0 or 0xFFFF), the spec's only
    /// output clamp.
    fn rgb_pq(&self, y: u16, cb: u16, cr: u16) -> ([f32; 3], bool) {
        let saturated = self
            .flat_chroma16(y, cb, cr)
            .iter()
            .any(|&c| c == 0 || c == 0xffff);
        (self.flat_rgb(y, cb, cr), saturated)
    }

    fn luma_term(&self, code: u16) -> f64 {
        f64::from(self.fixed_luma_term[usize::from(code.min(1023))])
    }

    /// The spec has no output clamp on the luma curve.
    fn luma_clamp_active(&self, _code: u16) -> bool {
        false
    }
}

/// One 10-bit 4:2:0 frame, codes masked to 10 bits.
pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub y: &'a [u16],
    pub cb: &'a [u16],
    pub cr: &'a [u16],
}

/// Per-variant frame statistics in 12-bit codes.
pub struct FrameStats {
    pub max: [f64; 9],
    pub avg: [f64; 9],
    /// |variant − analyzer| per pixel: 99th percentile and maximum.
    pub diff_p99: [f64; 9],
    pub diff_max: [f64; 9],
    /// Maximum |variant − analyzer| over the region-of-interest pixels, when a mask is given.
    pub roi_diff_max: Option<[f64; 9]>,
}

fn code(pq: f32) -> f64 {
    f64::from(pq) * 4095.0
}

fn percentile(histogram: &[u64], fraction: f64) -> f64 {
    let total: u64 = histogram.iter().sum();
    let target = (total as f64 * fraction).ceil() as u64;
    let mut seen = 0;
    for (bin, count) in histogram.iter().enumerate() {
        seen += count;
        if seen >= target.max(1) {
            return bin as f64 * DIFF_STEP;
        }
    }
    (histogram.len() - 1) as f64 * DIFF_STEP
}

pub fn frame_stats(values: &[[f32; 9]], mask: Option<&[u8]>) -> FrameStats {
    let n = values.len() as f64;
    let mut max = [0.0_f64; 9];
    let mut sum = [0.0_f64; 9];
    let mut diff_max = [0.0_f64; 9];
    let mut roi = [0.0_f64; 9];
    let mut histogram = vec![vec![0_u64; DIFF_BINS]; 9];
    for (i, pixel) in values.iter().enumerate() {
        let in_roi = mask.is_some_and(|m| m[i] != 0);
        for v in 0..9 {
            let value = code(pixel[v]);
            max[v] = max[v].max(value);
            sum[v] += f64::from(pixel[v]);
            if value.is_nan() || pixel[0].is_nan() {
                // A variant `--spec-only` skipped, or no analyzer variant to differ from.
                continue;
            }
            let diff = (value - code(pixel[0])).abs();
            diff_max[v] = diff_max[v].max(diff);
            histogram[v][((diff / DIFF_STEP) as usize).min(DIFF_BINS - 1)] += 1;
            if in_roi {
                roi[v] = roi[v].max(diff);
            }
        }
    }
    // A skipped variant (`--spec-only`) has no maximum either; f64::max ignored its NaNs.
    for (m, s) in max.iter_mut().zip(sum) {
        if s.is_nan() {
            *m = f64::NAN;
        }
    }
    FrameStats {
        max,
        avg: sum.map(|s| s / n * 4095.0),
        diff_p99: std::array::from_fn(|v| percentile(&histogram[v], 0.99)),
        diff_max,
        roi_diff_max: mask.map(|_| roi),
    }
}

/// libplacebo's render (packed rgba64le) against the two renderer variants: per-pixel
/// |difference| p99 and maximum over the region of interest, and the frame-max difference.
pub fn render_anchor(
    values: &[[f32; 9]],
    render: &[u8],
    mask: Option<&[u8]>,
    source_range: [f32; 2],
) -> [[f64; 3]; 2] {
    let rendered: Vec<f64> = render
        .chunks_exact(8)
        .map(|px| {
            let channel = |k: usize| f64::from(u16::from_le_bytes([px[2 * k], px[2 * k + 1]]));
            let max = channel(0).max(channel(1)).max(channel(2)) / 65535.0;
            (max.clamp(f64::from(source_range[0]), f64::from(source_range[1]))) * 4095.0
        })
        .collect();
    let render_max = rendered.iter().copied().fold(0.0, f64::max);
    [RENDERER_LEFT, RENDERER_TOPLEFT].map(|slot| {
        let mut histogram = vec![0_u64; DIFF_BINS];
        let mut roi_max = 0.0_f64;
        let mut variant_max = 0.0_f64;
        for (i, (pixel, reference)) in values.iter().zip(&rendered).enumerate() {
            let value = code(pixel[slot]);
            variant_max = variant_max.max(value);
            let diff = (value - reference).abs();
            histogram[((diff / DIFF_STEP) as usize).min(DIFF_BINS - 1)] += 1;
            if mask.is_none_or(|m| m[i] != 0) {
                roi_max = roi_max.max(diff);
            }
        }
        [
            percentile(&histogram, 0.99),
            roi_max,
            (variant_max - render_max).abs(),
        ]
    })
}

struct Options {
    width: usize,
    height: usize,
    every: usize,
    render: Option<String>,
    mask: Option<String>,
    anchor_out: Option<String>,
    dump_pixels: Option<String>,
    spec_only: bool,
}

fn parse(args: &[String]) -> Result<(String, Options)> {
    const USAGE: &str = "chroma-siting <preset|bt2100> <width> <height> [--every N] \
                         [--render <rgba64le>] [--mask <u8 per pixel>] [--anchor-out <csv>] \
                         [--dump-pixels <dir>] [--spec-only] < yuv420p10le";
    let composer = args.first().context(USAGE)?.clone();
    let width: usize = args.get(1).context(USAGE)?.parse()?;
    let height: usize = args.get(2).context(USAGE)?.parse()?;
    ensure!(
        width > 0 && height > 0 && width.is_multiple_of(2) && height.is_multiple_of(2),
        "width and height must be even and non-zero"
    );
    let mut options = Options {
        width,
        height,
        every: 1,
        render: None,
        mask: None,
        anchor_out: None,
        dump_pixels: None,
        spec_only: false,
    };
    let mut rest = args[3..].iter();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .with_context(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--every" => options.every = value()?.parse::<usize>()?.max(1),
            "--render" => options.render = Some(value()?),
            "--mask" => options.mask = Some(value()?),
            "--anchor-out" => options.anchor_out = Some(value()?),
            "--dump-pixels" => options.dump_pixels = Some(value()?),
            "--spec-only" => options.spec_only = true,
            other => bail!("unknown argument {other}\n{USAGE}"),
        }
    }
    ensure!(
        options.render.is_none() || options.anchor_out.is_some(),
        "--render needs --anchor-out"
    );
    ensure!(
        !(options.spec_only && options.render.is_some()),
        "--render compares the renderer variants, which --spec-only skips"
    );
    Ok((composer, options))
}

fn read_frame(reader: &mut impl Read, buffer: &mut [u8]) -> Result<bool> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..])? {
            0 if filled == 0 => return Ok(false),
            0 => bail!("truncated frame: {filled} of {} bytes", buffer.len()),
            n => filled += n,
        }
    }
    Ok(true)
}

/// One frame of a file that must cover every input frame (`--render`, `--mask`): ending early
/// is an error, so a missing render cannot pass the anchor by producing no rows.
fn read_companion(
    reader: &mut impl Read,
    buffer: &mut [u8],
    option: &str,
    index: usize,
) -> Result<bool> {
    ensure!(
        read_frame(reader, buffer)?,
        "{option} ended before input frame {index}"
    );
    Ok(true)
}

fn codes(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]) & 0x03FF)
        .collect()
}

/// Variants `--dump-pixels` writes: the analyzer's decode target (`spec-float`) at each
/// chroma location.
const DUMPED_VARIANTS: [usize; 2] = [2, 3];
const _: () = assert!(
    matches!(VARIANTS[2].as_bytes(), b"spec-float-left")
        && matches!(VARIANTS[3].as_bytes(), b"spec-float-topleft")
);

/// `--dump-pixels`: per analyzed frame and dumped variant, `frame_<index>_<variant>.f32` with
/// every pixel's max-RGB (normalized PQ) as little-endian f32, row by row; the analyzer writes
/// the same layout under `HDR_ANALYZER_DUMP_MAX_RGB`.
fn dump_pixels(dir: &str, index: usize, values: &[[f32; 9]]) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("create {dir}"))?;
    for variant in DUMPED_VARIANTS {
        let path = format!("{dir}/frame_{index:06}_{}.f32", VARIANTS[variant]);
        let bytes: Vec<u8> = values
            .iter()
            .flat_map(|pixel| pixel[variant].to_le_bytes())
            .collect();
        std::fs::write(&path, bytes).with_context(|| format!("write {path}"))?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let (composer, options) = parse(args)?;
    let composer = match composer.as_str() {
        "preset" => Composer::Preset,
        "bt2100" => Composer::Bt2100V1,
        other => bail!("unknown composer {other} (preset or bt2100)"),
    };
    let variants = Variants::new(&composer.rpu_data_mapping())?;
    let (width, height) = (options.width, options.height);
    let luma_bytes = width * height * 2;
    let chroma_bytes = luma_bytes / 4;
    let mut buffer = vec![0_u8; luma_bytes + 2 * chroma_bytes];
    let mut input = BufReader::with_capacity(1 << 22, std::io::stdin().lock());
    let mut render = options
        .render
        .as_deref()
        .map(|path| {
            File::open(path)
                .map(BufReader::new)
                .with_context(|| format!("open {path}"))
        })
        .transpose()?;
    let mut mask = options
        .mask
        .as_deref()
        .map(|path| {
            File::open(path)
                .map(BufReader::new)
                .with_context(|| format!("open {path}"))
        })
        .transpose()?;
    let mut anchor = options
        .anchor_out
        .as_deref()
        .map(|path| {
            File::create(path)
                .map(BufWriter::new)
                .with_context(|| format!("create {path}"))
        })
        .transpose()?;
    if let Some(anchor) = anchor.as_mut() {
        writeln!(anchor, "frame,variant,p99,roi_max,frame_max_diff")?;
    }
    let mut render_buffer = vec![0_u8; width * height * 8];
    let mut mask_buffer = vec![0_u8; width * height];
    let mut out = BufWriter::new(std::io::stdout().lock());
    writeln!(out, "frame,variant,max,avg,diff_p99,diff_max,roi_diff_max")?;

    let mut index = 0_usize;
    while read_frame(&mut input, &mut buffer)? {
        let has_render = match render.as_mut() {
            Some(reader) => read_companion(reader, &mut render_buffer, "--render", index)?,
            None => false,
        };
        let has_mask = match mask.as_mut() {
            Some(reader) => read_companion(reader, &mut mask_buffer, "--mask", index)?,
            None => false,
        };
        if index.is_multiple_of(options.every) {
            let y = codes(&buffer[..luma_bytes]);
            let cb = codes(&buffer[luma_bytes..luma_bytes + chroma_bytes]);
            let cr = codes(&buffer[luma_bytes + chroma_bytes..]);
            let frame = Frame {
                width,
                height,
                y: &y,
                cb: &cb,
                cr: &cr,
            };
            let values = variants.frame(&frame, !options.spec_only);
            if let Some(dir) = options.dump_pixels.as_deref() {
                dump_pixels(dir, index, &values)?;
            }
            let mask = has_mask.then_some(mask_buffer.as_slice());
            let stats = frame_stats(&values, mask);
            for (v, name) in VARIANTS.iter().enumerate() {
                let roi = stats
                    .roi_diff_max
                    .map(|roi| format!("{:.3}", roi[v]))
                    .unwrap_or_default();
                writeln!(
                    out,
                    "{index},{name},{:.3},{:.3},{:.2},{:.3},{roi}",
                    stats.max[v], stats.avg[v], stats.diff_p99[v], stats.diff_max[v]
                )?;
            }
            if let (true, Some(anchor)) = (has_render, anchor.as_mut()) {
                let result = render_anchor(&values, &render_buffer, mask, variants.source_range);
                for (slot, name) in [(RENDERER_LEFT, 0), (RENDERER_TOPLEFT, 1)] {
                    let [p99, roi_max, frame_max] = result[name];
                    writeln!(
                        anchor,
                        "{index},{},{p99:.2},{roi_max:.3},{frame_max:.3}",
                        VARIANTS[slot]
                    )?;
                }
            }
        }
        index += 1;
    }
    out.flush()?;
    if let Some(mut anchor) = anchor {
        anchor.flush()?;
    }
    eprintln!(
        "chroma-siting: {index} frames read, every {} analyzed",
        options.every
    );
    Ok(())
}

#[cfg(test)]
mod tests;
