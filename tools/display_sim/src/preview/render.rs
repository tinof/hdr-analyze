//! The selected frames, one at a time with bounded memory: the conversion of the decoded
//! frame, then per panel every variant through its curve settings (one thread per variant,
//! `lanes`): the open control, the experimental trim preview or both, as `--mode` asks. Then
//! the `frames.csv` rows (one per frame, variant, mode and panel) and, for a sample frame, each
//! model's target frames, sheet and difference images, and the blind viewer's sheet and target
//! frames. The open control's images keep their places; the trim preview's go under `proxy/`.

use std::fs::File;
use std::io::BufWriter;

use anyhow::{ensure, Context, Result};
use ffmpeg_next::frame;

use crate::curves::Display;
use crate::preview::convert::{luminance, to_linear, DomainCounts, LinearFrame, Planes};
use crate::preview::decode::{packed_planes, ColourTags, TrackIdentity};
use crate::preview::image::{self, delta_codes, DIFF_SCALE_CODES};
use crate::preview::inputs::Crop;
use crate::preview::lanes::{variant_lanes, Lane, ProxyLane, VariantLanes};
use crate::preview::matching::FrameRef;
use crate::preview::output::{csv_line, Output};
use crate::preview::proxy::{self, Excursions};
use crate::preview::stats::{Deltas, Temporal};
use crate::preview::{blind, Plan, MODEL_LABEL};

pub const FRAMES_CSV_HEADER: [&str; 59] = [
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
    "chroma_mean_nits",
    "delta_chroma_mean_nits",
    "curve_l1_max",
    "curve_l1_avg",
    "l8_label",
    "l8_index",
    "l8_power",
    "l8_saturation_gain",
    "proxy_gamma",
    "proxy_gain",
    "l3_delta_mean_nits",
    "l3_delta_p01_nits",
    "l3_delta_p50_nits",
    "l3_delta_p99_nits",
    "l3_delta_peak_nits",
    "l3_delta_chroma_mean_nits",
    "l8_delta_mean_nits",
    "l8_delta_p01_nits",
    "l8_delta_p50_nits",
    "l8_delta_p99_nits",
    "l8_delta_peak_nits",
    "l8_delta_chroma_mean_nits",
    "proxy_x_outside_share",
    "proxy_x_min",
    "proxy_x_max",
    "proxy_negative_share",
    "proxy_channel_min_nits",
];

/// The trim-preview columns at the end of a `frames.csv` row, from `l8_label` on; an open-control
/// row leaves them empty.
const PROXY_COLUMNS: usize = 23;

/// What a row or an image shows: the open control or the experimental trim preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Open,
    Proxy,
}

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Proxy => "proxy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => MODEL_LABEL,
            Self::Proxy => proxy::LABEL,
        }
    }

    /// The folder of its images: the open control's stay where they were before the trim
    /// preview existed.
    pub fn dir(self) -> &'static str {
        match self {
            Self::Open => "",
            Self::Proxy => "proxy/",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Open => 0,
            Self::Proxy => 1,
        }
    }
}

/// The images of one sample frame on one panel under one model, as paths in the output
/// directory.
#[derive(Clone, Debug)]
pub struct PanelImages {
    pub model: Model,
    pub peak: f64,
    pub sheet: String,
    pub diff: String,
    /// The trim preview's L3 effect and L8 effect, one tile per variant.
    pub effects: Option<(String, String)>,
    /// Per variant.
    pub targets: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SampleRecord {
    pub frame: FrameRef,
    pub source: String,
    /// The box-filter factor of its sheets.
    pub factor: usize,
    /// Per panel, the open control first when the mode has it.
    pub panels: Vec<PanelImages>,
}

/// One difference over the sample frames' active pixels.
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
    /// The open control: per panel, then per candidate.
    pub diffs: Vec<Vec<DiffSummary>>,
    /// The trim preview: per panel, then per candidate.
    pub proxy_diffs: Vec<Vec<DiffSummary>>,
    /// The trim preview's L3 effect and L8 effect: per panel, then per variant.
    pub l3_effects: Vec<Vec<DiffSummary>>,
    pub l8_effects: Vec<Vec<DiffSummary>>,
    /// The trim preview's boundary excursions over every rendered frame: per panel, then per
    /// variant.
    pub excursions: Vec<Vec<Excursions>>,
}

pub struct Renderer<'a> {
    plan: &'a Plan,
    track: TrackIdentity,
    out: &'a mut Output,
    csv: BufWriter<File>,
    /// Per model, per panel, then per variant.
    temporal: [Vec<Vec<Temporal>>; 2],
    decoded: u64,
    state: RunState,
}

/// A full-precision number (the shortest text that reads back to the same f64).
fn number(value: f64) -> String {
    format!("{value}")
}

pub fn stream_name(stream: u64) -> String {
    format!("s{stream:06}")
}

pub fn panel_name(peak: f64) -> String {
    format!("p{peak}")
}

/// The five luminance deltas (mean, p01, p50, p99, peak).
fn delta_cells(deltas: &Deltas) -> [String; 5] {
    [deltas.mean, deltas.p01, deltas.p50, deltas.p99, deltas.peak].map(number)
}

/// The proxy columns of one trim-preview row over `active` pixels.
fn proxy_cells(proxy: &ProxyLane, active: f64) -> Vec<String> {
    let step = proxy.step;
    let code = |value: Option<u16>| value.map_or_else(String::new, |code| code.to_string());
    let optional = |value: Option<f64>| value.map_or_else(String::new, number);
    let excursions = &proxy.excursions;
    let mut cells = vec![
        step.map_or_else(|| proxy::NO_MATCHING_L8.to_owned(), |step| step.label()),
        code(step.map(|step| u16::from(step.index))),
        code(step.map(|step| step.power)),
        code(step.map(|step| step.saturation_gain)),
        optional(step.map(|step| step.gamma())),
        optional(step.map(|step| step.gain())),
    ];
    cells.extend(delta_cells(&proxy.l3));
    cells.push(number(proxy.l3.chroma));
    cells.extend(delta_cells(&proxy.l8));
    cells.push(number(proxy.l8.chroma));
    cells.extend([
        number(excursions.x_outside as f64 / active),
        optional(excursions.x_range.map(|range| range.0)),
        optional(excursions.x_range.map(|range| range.1)),
        number(excursions.negative as f64 / active),
        optional(excursions.channel_min),
    ]);
    cells
}

/// A difference image of each pair (minuend, subtrahend) as a tile on the common scale, left
/// to right; every pair's active pixels are added to its summary.
fn diff_image(
    linear: &LinearFrame,
    crop: &Crop,
    factor: usize,
    pairs: &[(&[f64], &[f64])],
    summaries: &mut [DiffSummary],
) -> Result<Vec<u8>> {
    let (width, height) = (linear.width, linear.height);
    let (tile_width, tile_height) = (width.div_ceil(factor), height.div_ceil(factor));
    let mut tiles = Vec::with_capacity(pairs.len());
    for (&(minuend, subtrahend), summary) in pairs.iter().zip(summaries) {
        let deltas: Vec<f64> = minuend
            .iter()
            .zip(subtrahend)
            .map(|(&a, &b)| delta_codes(a, b))
            .collect();
        for (index, &delta) in deltas.iter().enumerate() {
            if crop.contains(index % width, index / width) {
                summary.pixels += 1;
                summary.saturated += u64::from(delta.abs() >= DIFF_SCALE_CODES);
                summary.max_abs_codes = summary.max_abs_codes.max(delta.abs());
            }
        }
        let (_, _, small) = image::downscale(width, height, &deltas, factor, image::mean);
        tiles.push(small.into_iter().map(image::diff_colour).collect());
    }
    let (sheet_width, pixels) = image::sheet(tile_width, tile_height, &tiles);
    image::srgb_png(sheet_width, tile_height, &pixels)
}

impl<'a> Renderer<'a> {
    pub fn new(plan: &'a Plan, track: TrackIdentity, out: &'a mut Output) -> Result<Self> {
        let mut csv = out.writer("frames.csv")?;
        csv_line(&mut csv, &FRAMES_CSV_HEADER.map(str::to_owned))?;
        let (variants, panels) = (plan.variants.len(), plan.displays.len());
        let temporal = vec![vec![Temporal::default(); variants]; panels];
        let summaries = |count: usize| vec![vec![DiffSummary::default(); count]; panels];
        Ok(Self {
            plan,
            track,
            out,
            csv,
            temporal: [temporal.clone(), temporal],
            decoded: 0,
            state: RunState {
                diffs: summaries(variants - 1),
                proxy_diffs: summaries(variants - 1),
                l3_effects: summaries(variants),
                l8_effects: summaries(variants),
                excursions: vec![vec![Excursions::default(); variants]; panels],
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
            let lanes = self.lanes(frame, linear, panel, sample.then_some(factor))?;
            let (open, proxy): (Vec<_>, Vec<_>) = lanes
                .into_iter()
                .map(|lanes| (lanes.open, lanes.proxy))
                .unzip();
            let models = [
                (Model::Open, open.into_iter().collect::<Option<Vec<Lane>>>()),
                (Model::Proxy, proxy.into_iter().collect()),
            ];
            for (model, lanes) in models {
                let Some(lanes) = lanes else { continue };
                self.rows(frame, panel, model, &lanes, &source)?;
                if let Some(record) = record.as_mut() {
                    let images = self.images(frame, panel, model, linear, factor, lanes)?;
                    record.panels.push(images);
                }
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
        panel: usize,
        factor: Option<usize>,
    ) -> Result<Vec<VariantLanes>> {
        let plan = self.plan;
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..plan.variants.len())
                .map(|variant| {
                    scope.spawn(move || variant_lanes(plan, frame, linear, variant, panel, factor))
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
        model: Model,
        lanes: &[Lane],
        source: &[String; 5],
    ) -> Result<()> {
        let display: Display = self.plan.displays[panel];
        let reference = lanes[0].stats;
        let active = self.plan.crop.pixels() as f64;
        for (variant, lane) in lanes.iter().enumerate() {
            let stats = lane.stats;
            let (deltas, boundary, step, chroma) = if variant == 0 {
                (
                    vec![String::new(); 5],
                    String::new(),
                    String::new(),
                    String::new(),
                )
            } else {
                let deltas = Deltas::between(&stats, &reference);
                let temporal = &mut self.temporal[model.index()][panel][variant];
                let (boundary, step) = temporal.step(frame.stream, frame.shot, deltas.mean);
                (
                    delta_cells(&deltas).to_vec(),
                    boundary.name().to_owned(),
                    step.map_or_else(String::new, number),
                    number(deltas.chroma),
                )
            };
            let entry = &self.plan.variants[variant];
            let written = self.plan.variant_metadata(variant, frame.shot);
            let mut cells = vec![
                frame.decoded.to_string(),
                frame.stream.to_string(),
                frame.pts.to_string(),
                frame.shot.to_string(),
                entry.label.clone(),
                entry.look().to_owned(),
                model.name().to_owned(),
                number(display.panel_peak_nits),
                self.plan.curve.name().to_owned(),
                number(written.max_code),
                number(written.avg_code),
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
            cells.push(number(stats.chroma));
            cells.push(chroma);
            cells.push(number(lane.metadata.max_code));
            cells.push(number(lane.metadata.avg_code));
            match &lane.proxy {
                Some(proxy) => {
                    cells.extend(proxy_cells(proxy, active));
                    self.state.excursions[panel][variant].merge(&proxy.excursions);
                }
                None => cells.extend(vec![String::new(); PROXY_COLUMNS]),
            }
            csv_line(&mut self.csv, &cells)?;
        }
        Ok(())
    }

    /// One model's target frames, sheet and difference images of one sample on one panel,
    /// and for the trim preview of a blind run the viewer's sheet and target frames.
    fn images(
        &mut self,
        frame: FrameRef,
        panel: usize,
        model: Model,
        linear: &LinearFrame,
        factor: usize,
        lanes: Vec<Lane>,
    ) -> Result<PanelImages> {
        let peak = self.plan.displays[panel].panel_peak_nits;
        let (width, height) = (linear.width, linear.height);
        let (tile_width, tile_height) = (width.div_ceil(factor), height.div_ceil(factor));
        let (dir, panel_dir) = (model.dir(), panel_name(peak));
        let name = stream_name(frame.stream);
        let path = |kind: &str| format!("{dir}{kind}/{panel_dir}/{name}.png");
        let mut images = PanelImages {
            model,
            peak,
            sheet: path("sheets"),
            diff: path("diffs"),
            effects: (model == Model::Proxy).then(|| (path("l3"), path("l8"))),
            targets: Vec::new(),
        };
        let blind = self.plan.blind.as_ref().filter(|_| model == Model::Proxy);
        if let Some(letters) = blind {
            letters.write_targets(peak, frame.stream, |path, variant| {
                let (bytes, _) = lanes[variant]
                    .target
                    .as_ref()
                    .context("a sample lane keeps its target")?;
                self.out.write(&path, bytes)
            })?;
        }
        let mut tiles = Vec::with_capacity(lanes.len());
        let mut ys = Vec::with_capacity(lanes.len());
        let mut proxies = Vec::with_capacity(lanes.len());
        for (variant, lane) in lanes.into_iter().enumerate() {
            let (bytes, clipped) = lane.target.context("a sample lane keeps its target")?;
            let target = format!(
                "{dir}frames/{panel_dir}/{}/{name}.png",
                self.plan.variants[variant].label
            );
            self.out.write(&target, &bytes)?;
            self.state.target_clipped += clipped;
            images.targets.push(target);
            tiles.push(lane.tile.context("a sample lane keeps its tile")?);
            ys.push(lane.y.context("a sample lane keeps its pixels")?);
            proxies.extend(lane.proxy);
        }
        let (sheet_width, sheet) = image::sheet(tile_width, tile_height, &tiles);
        self.out.write(
            &images.sheet,
            &image::srgb_png(sheet_width, tile_height, &sheet)?,
        )?;
        if let Some(letters) = blind {
            let ordered: Vec<Vec<[u8; 3]>> = letters
                .order
                .iter()
                .map(|&variant| tiles[variant].clone())
                .collect();
            let (viewer_width, viewer) = image::sheet(tile_width, tile_height, &ordered);
            self.out.write(
                &blind::sheet_path(peak, frame.stream),
                &image::srgb_png(viewer_width, tile_height, &viewer)?,
            )?;
        }
        let crop = self.plan.crop;
        let pairs: Vec<(&[f64], &[f64])> = ys[1..]
            .iter()
            .map(|y| (y.as_slice(), ys[0].as_slice()))
            .collect();
        let summaries = match model {
            Model::Open => &mut self.state.diffs[panel],
            Model::Proxy => &mut self.state.proxy_diffs[panel],
        };
        let diff = diff_image(linear, &crop, factor, &pairs, summaries)?;
        self.out.write(&images.diff, &diff)?;
        if let Some((l3_path, l8_path)) = &images.effects {
            self.effects(linear, factor, panel, (l3_path, l8_path), &ys, &proxies)?;
        }
        Ok(images)
    }

    /// The trim preview's L3 effect (L3 stage minus open control) and L8 effect (trim preview
    /// minus L3 stage), one tile per variant.
    fn effects(
        &mut self,
        linear: &LinearFrame,
        factor: usize,
        panel: usize,
        (l3_path, l8_path): (&str, &str),
        ys: &[Vec<f64>],
        proxies: &[ProxyLane],
    ) -> Result<()> {
        let crop = self.plan.crop;
        let mut l3_pairs = Vec::with_capacity(proxies.len());
        let mut l8_pairs = Vec::with_capacity(proxies.len());
        for (proxy, y) in proxies.iter().zip(ys) {
            let open = proxy
                .open_y
                .as_deref()
                .context("a sample keeps its open stage")?;
            let l3 = proxy
                .l3_y
                .as_deref()
                .context("a sample keeps its L3 stage")?;
            l3_pairs.push((l3, open));
            l8_pairs.push((y.as_slice(), l3));
        }
        let l3 = diff_image(
            linear,
            &crop,
            factor,
            &l3_pairs,
            &mut self.state.l3_effects[panel],
        )?;
        self.out.write(l3_path, &l3)?;
        let l8 = diff_image(
            linear,
            &crop,
            factor,
            &l8_pairs,
            &mut self.state.l8_effects[panel],
        )?;
        self.out.write(l8_path, &l8)
    }

    pub fn finish(self) -> Result<RunState> {
        let mut csv = self.csv;
        std::io::Write::flush(&mut csv).context("writing frames.csv")?;
        Ok(self.state)
    }
}
