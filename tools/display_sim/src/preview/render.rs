//! The selected frames, one at a time with bounded memory: the conversion of the decoded
//! frame, then per panel every variant through its curve setting (one thread per variant), the
//! `frames.csv` rows (one per frame, variant, mode and panel) and, for a sample frame, its
//! target frames, sheet and difference image.

use std::fs::File;
use std::io::BufWriter;

use anyhow::{ensure, Context, Result};
use ffmpeg_next::frame;

use crate::curves::{Display, Mapping, Metadata};
use crate::preview::convert::{luminance, to_linear, DomainCounts, LinearFrame, Planes};
use crate::preview::decode::{packed_planes, ColourTags, TrackIdentity};
use crate::preview::image::{self, delta_codes, DIFF_SCALE_CODES};
use crate::preview::matching::FrameRef;
use crate::preview::open::map_frame;
use crate::preview::output::{csv_line, Output};
use crate::preview::stats::{Deltas, FrameStats, Temporal};
use crate::preview::Plan;

pub const FRAMES_CSV_HEADER: [&str; 32] = [
    "frame",
    "stream_frame",
    "pts",
    "shot",
    "variant",
    "look",
    "mode",
    "panel_nits",
    "curve",
    "l1_max_written",
    "l1_avg_written",
    "mean_nits",
    "p01_nits",
    "p50_nits",
    "p99_nits",
    "peak_nits",
    "black_share",
    "peak_share",
    "over_peak_share",
    "sdr_clip_share",
    "delta_mean_nits",
    "delta_p01_nits",
    "delta_p50_nits",
    "delta_p99_nits",
    "delta_peak_nits",
    "boundary",
    "step_delta_mean_nits",
    "source_mean_nits",
    "source_peak_nits",
    "source_luma_codes_outside",
    "source_chroma_codes_outside",
    "source_rgb_outside",
];

/// The images of one sample frame on one panel, as paths in the output directory.
#[derive(Clone, Debug)]
pub struct PanelImages {
    pub peak: f64,
    pub sheet: String,
    pub diff: String,
    /// Per variant.
    pub targets: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SampleRecord {
    pub frame: FrameRef,
    pub source: String,
    /// The box-filter factor of its sheets.
    pub factor: usize,
    pub panels: Vec<PanelImages>,
}

/// One candidate's difference on one panel over the sample frames' active pixels.
#[derive(Clone, Debug, Default)]
pub struct DiffSummary {
    pub pixels: u64,
    /// Pixels at or beyond the common scale.
    pub saturated: u64,
    pub max_abs_codes: f64,
}

/// What the run saw, for `run.json`.
#[derive(Debug, Default)]
pub struct RunState {
    pub rendered: u64,
    pub domain: DomainCounts,
    pub tags: Option<ColourTags>,
    pub tag_notes: Vec<String>,
    pub samples: Vec<SampleRecord>,
    /// Target-frame channels clipped at 10,000 nits.
    pub target_clipped: u64,
    /// Per panel, then per candidate.
    pub diffs: Vec<Vec<DiffSummary>>,
}

pub struct Renderer<'a> {
    plan: &'a Plan,
    track: TrackIdentity,
    out: &'a mut Output,
    csv: BufWriter<File>,
    /// Per panel, then per variant.
    temporal: Vec<Vec<Temporal>>,
    decoded: u64,
    state: RunState,
}

/// One variant's frame on one panel.
struct Lane {
    metadata: Metadata,
    stats: FrameStats,
    target: Option<(Vec<u8>, u64)>,
    tile: Option<Vec<[u8; 3]>>,
    y: Option<Vec<f64>>,
}

fn lane(
    plan: &Plan,
    frame: &LinearFrame,
    metadata: Metadata,
    display: &Display,
    factor: Option<usize>,
) -> Result<Lane> {
    let mapping = Mapping::new(plan.curve, display, &metadata)?;
    let mut mapped = map_frame(frame, &plan.crop, &mapping, display, factor.is_some());
    let stats = FrameStats::of(&mut mapped, display);
    let (target, tile) = match (factor, mapped.rgb.take()) {
        (Some(factor), Some(rgb)) => (
            Some(image::pq_png(frame.width, frame.height, &rgb)?),
            Some(image::sdr_tile(
                frame.width,
                frame.height,
                &rgb,
                display.panel_peak_nits,
                factor,
            )),
        ),
        _ => (None, None),
    };
    Ok(Lane {
        metadata,
        stats,
        target,
        tile,
        y: mapped.y,
    })
}

/// A full-precision number (the shortest text that reads back to the same f64).
fn number(value: f64) -> String {
    format!("{value}")
}

fn stream_name(stream: u64) -> String {
    format!("s{stream:06}")
}

pub fn panel_name(peak: f64) -> String {
    format!("p{peak}")
}

impl<'a> Renderer<'a> {
    pub fn new(plan: &'a Plan, track: TrackIdentity, out: &'a mut Output) -> Result<Self> {
        let mut csv = out.writer("frames.csv")?;
        csv_line(&mut csv, &FRAMES_CSV_HEADER.map(str::to_owned))?;
        let variants = plan.variants.len();
        Ok(Self {
            plan,
            track,
            out,
            csv,
            temporal: vec![vec![Temporal::default(); variants]; plan.displays.len()],
            decoded: 0,
            state: RunState {
                diffs: vec![vec![DiffSummary::default(); variants - 1]; plan.displays.len()],
                ..RunState::default()
            },
        })
    }

    /// One decoded frame; false once the last selected frame is done.
    pub fn frame(&mut self, decoded: &frame::Video) -> Result<bool> {
        let index = self.decoded;
        self.decoded += 1;
        let frame = self.plan.map.check(index, decoded.pts())?;
        let tags = ColourTags::of(decoded);
        match self.state.tags {
            None => {
                self.state.tag_notes = tags.check()?;
                self.state.tags = Some(tags);
            }
            Some(first) => ensure!(
                first == tags,
                "decoded frame {index} has the colour tags {tags:?}, frame 0 {first:?}"
            ),
        }
        ensure!(
            (decoded.width(), decoded.height()) == (self.track.width, self.track.height),
            "decoded frame {index} is {}x{}, the track {}x{}",
            decoded.width(),
            decoded.height(),
            self.track.width,
            self.track.height
        );
        if self.plan.selection.contains(frame.stream) {
            let planes = packed_planes(decoded)?;
            let linear = to_linear(&Planes {
                width: planes.width,
                height: planes.height,
                y: &planes.y,
                cb: &planes.cb,
                cr: &planes.cr,
            });
            self.render(frame, &linear)
                .with_context(|| format!("stream frame {}", frame.stream))?;
            self.state.rendered += 1;
        }
        Ok(frame.stream < self.plan.selection.last())
    }

    fn render(&mut self, frame: FrameRef, linear: &LinearFrame) -> Result<()> {
        self.state.domain.add(&linear.counts);
        let crop = self.plan.crop;
        let active: Vec<f64> = linear
            .rgb
            .iter()
            .enumerate()
            .filter(|(index, _)| crop.contains(index % linear.width, index / linear.width))
            .map(|(_, &rgb)| luminance(rgb))
            .collect();
        let source = [
            number(active.iter().sum::<f64>() / active.len() as f64),
            number(active.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            linear.counts.luma_codes.to_string(),
            linear.counts.chroma_codes.to_string(),
            linear.counts.rgb.to_string(),
        ];
        let sample = self.plan.samples.binary_search(&frame.stream).is_ok();
        let factor = image::sheet_factor(linear.width, linear.height, self.plan.variants.len());
        let mut record = sample.then(|| SampleRecord {
            frame,
            source: format!("frames/source/{}.png", stream_name(frame.stream)),
            factor,
            panels: Vec::new(),
        });
        if let Some(record) = &record {
            let (bytes, clipped) = image::pq_png(linear.width, linear.height, &linear.rgb)?;
            self.out.write(&record.source, &bytes)?;
            self.state.target_clipped += clipped;
        }
        for panel in 0..self.plan.displays.len() {
            let display = self.plan.displays[panel];
            let lanes = self.lanes(frame, linear, &display, sample.then_some(factor))?;
            self.rows(frame, panel, &lanes, &source)?;
            if let Some(record) = record.as_mut() {
                let images = self.images(frame, panel, linear, factor, lanes)?;
                record.panels.push(images);
            }
        }
        self.state.samples.extend(record);
        Ok(())
    }

    /// Every variant on one panel, one thread each.
    fn lanes(
        &self,
        frame: FrameRef,
        linear: &LinearFrame,
        display: &Display,
        factor: Option<usize>,
    ) -> Result<Vec<Lane>> {
        let plan = self.plan;
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..plan.variants.len())
                .map(|variant| {
                    let metadata = plan.variant_metadata(variant, frame.shot);
                    scope.spawn(move || lane(plan, linear, metadata, display, factor))
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("a lane thread panicked"))
                .collect()
        })
    }

    fn rows(
        &mut self,
        frame: FrameRef,
        panel: usize,
        lanes: &[Lane],
        source: &[String; 5],
    ) -> Result<()> {
        let display = self.plan.displays[panel];
        let reference = lanes[0].stats;
        for (variant, lane) in lanes.iter().enumerate() {
            let stats = lane.stats;
            let (deltas, boundary, step) = if variant == 0 {
                (vec![String::new(); 5], String::new(), String::new())
            } else {
                let deltas = Deltas::between(&stats, &reference);
                let (boundary, step) =
                    self.temporal[panel][variant].step(frame.stream, frame.shot, deltas.mean);
                (
                    [deltas.mean, deltas.p01, deltas.p50, deltas.p99, deltas.peak]
                        .map(number)
                        .to_vec(),
                    boundary.name().to_owned(),
                    step.map_or_else(String::new, number),
                )
            };
            let entry = &self.plan.variants[variant];
            let mut cells = vec![
                frame.decoded.to_string(),
                frame.stream.to_string(),
                frame.pts.to_string(),
                frame.shot.to_string(),
                entry.label.clone(),
                entry.look().to_owned(),
                "open".to_owned(),
                number(display.panel_peak_nits),
                self.plan.curve.name().to_owned(),
                number(lane.metadata.max_code),
                number(lane.metadata.avg_code),
            ];
            cells.extend(
                [
                    stats.mean,
                    stats.p01,
                    stats.p50,
                    stats.p99,
                    stats.peak,
                    stats.black_share,
                    stats.peak_share,
                    stats.over_peak_share,
                    stats.sdr_clip_share,
                ]
                .map(number),
            );
            cells.extend(deltas);
            cells.push(boundary);
            cells.push(step);
            cells.extend(source.iter().cloned());
            csv_line(&mut self.csv, &cells)?;
        }
        Ok(())
    }

    /// The target frames, the sheet and the difference image of one sample on one panel.
    fn images(
        &mut self,
        frame: FrameRef,
        panel: usize,
        linear: &LinearFrame,
        factor: usize,
        lanes: Vec<Lane>,
    ) -> Result<PanelImages> {
        let peak = self.plan.displays[panel].panel_peak_nits;
        let (width, height) = (linear.width, linear.height);
        let (tile_width, tile_height) = (width.div_ceil(factor), height.div_ceil(factor));
        let name = stream_name(frame.stream);
        let mut images = PanelImages {
            peak,
            sheet: format!("sheets/{}/{name}.png", panel_name(peak)),
            diff: format!("diffs/{}/{name}.png", panel_name(peak)),
            targets: Vec::new(),
        };
        let mut tiles = Vec::with_capacity(lanes.len());
        let mut ys = Vec::with_capacity(lanes.len());
        for (variant, lane) in lanes.into_iter().enumerate() {
            let (bytes, clipped) = lane.target.context("a sample lane keeps its target")?;
            let path = format!(
                "frames/{}/{}/{name}.png",
                panel_name(peak),
                self.plan.variants[variant].label
            );
            self.out.write(&path, &bytes)?;
            self.state.target_clipped += clipped;
            images.targets.push(path);
            tiles.push(lane.tile.context("a sample lane keeps its tile")?);
            ys.push(lane.y.context("a sample lane keeps its pixels")?);
        }
        let (sheet_width, sheet) = image::sheet(tile_width, tile_height, &tiles);
        self.out.write(
            &images.sheet,
            &image::srgb_png(sheet_width, tile_height, &sheet)?,
        )?;
        let mut diff_tiles = Vec::with_capacity(ys.len() - 1);
        for (candidate, y) in ys[1..].iter().enumerate() {
            let deltas: Vec<f64> = y
                .iter()
                .zip(&ys[0])
                .map(|(&c, &r)| delta_codes(c, r))
                .collect();
            let summary = &mut self.state.diffs[panel][candidate];
            for (index, &delta) in deltas.iter().enumerate() {
                if self.plan.crop.contains(index % width, index / width) {
                    summary.pixels += 1;
                    summary.saturated += u64::from(delta.abs() >= DIFF_SCALE_CODES);
                    summary.max_abs_codes = summary.max_abs_codes.max(delta.abs());
                }
            }
            let (_, _, small) = image::downscale(width, height, &deltas, factor, image::mean);
            diff_tiles.push(small.into_iter().map(image::diff_colour).collect());
        }
        let (diff_width, diff) = image::sheet(tile_width, tile_height, &diff_tiles);
        self.out.write(
            &images.diff,
            &image::srgb_png(diff_width, tile_height, &diff)?,
        )?;
        Ok(images)
    }

    pub fn finish(self) -> Result<RunState> {
        let mut csv = self.csv;
        std::io::Write::flush(&mut csv).context("writing frames.csv")?;
        Ok(self.state)
    }
}
