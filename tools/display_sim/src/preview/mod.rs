//! `display_preview` (docs/DISPLAY_PREVIEW_PLAN.md): the review package that compares looks on
//! the decoded pictures of one HDR10 MKV. Two models, chosen by `--mode`:
//!
//! - the open-curve control ("Open curve · L1 only", `open`): every variant's pictures go
//!   through libplacebo 7.387.0's curve set up from the written L1, so manifests that differ in
//!   their look alone render the same pictures;
//! - the experimental trim preview ("Experimental trim preview", `proxy`, formula `proxy-v1`):
//!   the curve from the written L1 plus L3, then a gamma and saturation proxy of the panel's L8.
//!   It is our visualisation hypothesis, not Dolby behaviour.
//!
//! `both` renders the two side by side, and `--blind` adds a viewer folder with the trim
//! preview under random letters (`blind`).
//!
//! The run, in order:
//!
//! 1. [`prepare`]: every check that needs no decoding. The mode, the panels, the linked
//!    libplacebo, the manifests (`inputs`: what version 1 covers, one source and measurement,
//!    the look guard), full coverage, the crop, the frame selection and, for the trim preview,
//!    every selected shot's proxy L1 and applied L8 (`proxy`).
//! 2. The source against the reference manifest: size, head and tail digests and lookup key
//!    (`identity`), the track (`check_track`), and every packet in decode order through the AU
//!    matcher (`matching::PacketCheck`). The frame-to-shot table (`frame_map.csv`) and the shot
//!    codes (`shots.csv`) are written before any rendering.
//! 3. One decode in presentation order (`decode`), each frame's pts matched to its stream index
//!    (`matching::PresentationMap`), the selected frames converted (`convert`), mapped
//!    (`lanes`: `open`, `proxy`), measured (`stats`) and written (`render`, `image`), up to the
//!    last selected frame.
//! 4. The source identity again, then the blind viewer and key (`blind`), `index.html` and
//!    `run.json` (`record`), and the partial output directory renamed into place (`output`).

pub mod blind;
pub mod cli;
pub mod convert;
pub mod decode;
pub mod html;
pub mod identity;
pub mod image;
pub mod inputs;
pub mod lanes;
#[cfg(test)]
mod manifest_fixtures;
pub mod matching;
pub mod open;
pub mod output;
pub mod proxy;
pub mod record;
pub mod render;
pub mod sdr;
pub mod stats;
pub mod tables;

use std::path::Path;

use anyhow::{bail, ensure, Context, Result};

use crate::curves::{Curve, Display, Mapping, Metadata};
use crate::lp;
use crate::preview::blind::Letters;
use crate::preview::cli::{Args, Mode, Selection};
use crate::preview::decode::SourceFile;
use crate::preview::identity::SourceIdentity;
use crate::preview::inputs::{Crop, ShotCodes, Variant};
use crate::preview::matching::{PacketCheck, PacketRow, PresentationMap};
use crate::preview::output::Output;
use crate::preview::proxy::ProxyShot;
use crate::preview::render::Renderer;

/// The model label and the caveat every export carries (plan, top).
pub const MODEL_LABEL: &str = "Open curve · L1 only";
pub const CAVEAT: &str = "Dolby display response unknown";

/// Everything checked before the source is read.
pub struct Plan {
    pub mode: Mode,
    pub variants: Vec<Variant>,
    pub shots: Vec<ShotCodes>,
    pub map: PresentationMap,
    pub selection: Selection,
    pub samples: Vec<u64>,
    pub curve: Curve,
    pub displays: Vec<Display>,
    pub crop: Crop,
    pub warnings: Vec<String>,
    /// The trim preview's settings, per shot then per variant; empty in open mode.
    pub proxy: Vec<Vec<ProxyShot>>,
    /// The blind letters (`--blind`).
    pub blind: Option<Letters>,
}

impl Plan {
    pub fn reference(&self) -> &dovi_rpu_builder::manifest::PlaybackManifest {
        &self.variants[0].manifest
    }

    /// The curve's metadata for one variant's shot: the L1 max and avg its manifest makes the
    /// generator write (`L1::clamped` with its `rpu.l1_avg_pq_cm_version`). Nothing else of the
    /// manifest reaches the open curve.
    pub fn variant_metadata(&self, variant: usize, shot: usize) -> Metadata {
        let manifest = &self.variants[variant].manifest;
        let written = manifest.shots[shot]
            .l1
            .clamped(manifest.rpu.l1_avg_pq_cm_version);
        Metadata {
            max_code: f64::from(written.max_pq),
            avg_code: f64::from(written.avg_pq),
        }
    }

    /// The trim preview's setting of one variant's shot (proxy or both mode).
    pub fn proxy_setting(&self, variant: usize, shot: usize) -> &ProxyShot {
        &self.proxy[shot][variant]
    }

    /// Whether the selection takes a frame of shot `shot`.
    pub fn selects_shot(&self, shot: usize) -> bool {
        let (start, end) = self.map.shot_range(shot);
        self.selection.within(start, end).next().is_some()
    }

    /// The model label(s) of the run.
    pub fn model_label(&self) -> String {
        match self.mode {
            Mode::Open => MODEL_LABEL.to_owned(),
            Mode::Proxy => proxy::LABEL.to_owned(),
            Mode::Both => format!("{MODEL_LABEL}; {}", proxy::LABEL),
        }
    }
}

fn displays(args: &Args) -> Result<Vec<Display>> {
    ensure!(!args.panels.is_empty(), "--panels names no display");
    let mut displays = Vec::with_capacity(args.panels.len());
    for &peak in &args.panels {
        ensure!(
            !displays
                .iter()
                .any(|display: &Display| display.panel_peak_nits == peak),
            "--panels names {peak} nits twice"
        );
        let display = Display {
            source_black_nits: args.source_black,
            panel_black_nits: args.panel_black,
            panel_peak_nits: peak,
        };
        display.validate()?;
        displays.push(display);
    }
    Ok(displays)
}

/// The middle selected frame of each shot's part of the selection.
fn shot_midpoints(map: &PresentationMap, selection: &Selection) -> Vec<u64> {
    (0..map.shots())
        .filter_map(|shot| {
            let (start, end) = map.shot_range(shot);
            let frames: Vec<u64> = selection.within(start, end).collect();
            frames.get(frames.len().checked_sub(1)? / 2).copied()
        })
        .collect()
}

fn samples(args: &Args, map: &PresentationMap, selection: &Selection) -> Result<Vec<u64>> {
    let Some(requested) = &args.samples else {
        return Ok(shot_midpoints(map, selection));
    };
    let mut samples = requested.clone();
    samples.sort_unstable();
    samples.dedup();
    if let Some(outside) = samples.iter().find(|&&stream| !selection.contains(stream)) {
        bail!(
            "--samples names stream frame {outside}, which --frames {} does not select",
            selection.describe()
        );
    }
    Ok(samples)
}

/// Refuses a trim preview that cannot render a selected shot, before any decoding: its proxy
/// L1 or applied L8 (`proxy::setting`), or a curve libplacebo would not set up.
fn check_proxy(plan: &Plan) -> Result<()> {
    for (shot, settings) in plan.proxy.iter().enumerate() {
        if !plan.selects_shot(shot) {
            continue;
        }
        let (start, end) = plan.map.shot_range(shot);
        for (variant, setting) in plan.variants.iter().zip(settings) {
            if let Some(problem) = &setting.problem {
                bail!(
                    "--mode {}: proxy-v1 cannot render shot {shot} (stream frames {start}..{end}) \
                     of the {} manifest {} (look '{}'): {problem}; --mode open stays available, \
                     or leave the shot out of --frames",
                    plan.mode.name(),
                    variant.label,
                    variant.path.display(),
                    variant.look()
                );
            }
            for display in &plan.displays {
                Mapping::new(plan.curve, display, &setting.l1.metadata()).with_context(|| {
                    format!(
                        "the trim preview's curve for shot {shot} of {}",
                        variant.label
                    )
                })?;
            }
        }
    }
    Ok(())
}

/// Every check that needs no decoding, in the order the plan gives them.
pub fn prepare(args: &Args) -> Result<Plan> {
    ensure!(
        !args.blind || args.mode.proxy(),
        "--blind needs --mode proxy or both: in open mode every look renders the same pictures, \
         so a blind comparison has nothing to rank"
    );
    let displays = displays(args)?;
    lp::check_version()?;
    let mut variants = vec![inputs::read_variant("reference", &args.reference)?];
    for (index, path) in args.candidates.iter().enumerate() {
        variants.push(inputs::read_variant(
            &format!("candidate-{}", index + 1),
            path,
        )?);
    }
    for candidate in &variants[1..] {
        inputs::check_same(&variants[0], candidate)?;
    }
    inputs::check_expected_looks(&variants[1..], &args.expect_looks)?;
    let reference = &variants[0].manifest;
    let warnings = inputs::check_coverage(reference)?;
    let crop = inputs::crop(reference)?;
    let starts: Vec<u64> = reference.shots.iter().map(|shot| shot.start).collect();
    let map = PresentationMap::new(
        &reference.aus.pts,
        &reference.aus.non_picture,
        reference.leading_skipped,
        &starts,
    )?;
    let selection = Selection::parse(&args.frames)?;
    selection.check_bounds(map.leading(), map.pictures())?;
    let samples = samples(args, &map, &selection)?;
    let shots = inputs::shot_codes(&variants);
    let proxy = if args.mode.proxy() {
        shots
            .iter()
            .map(|shot| {
                shot.trims
                    .iter()
                    .map(|trims| proxy::setting(shot.written, trims, &displays))
                    .collect()
            })
            .collect()
    } else {
        Vec::new()
    };
    let blind = args
        .blind
        .then(|| Letters::new(args.blind_seed, variants.len()))
        .transpose()?;
    let plan = Plan {
        mode: args.mode,
        variants,
        shots,
        map,
        selection,
        samples,
        curve: args.curve,
        displays,
        crop,
        warnings,
        proxy,
        blind,
    };
    // Every curve setting the run will use must exist before the first frame.
    for variant in 0..plan.variants.len() {
        for shot in 0..plan.shots.len() {
            for display in &plan.displays {
                Mapping::new(plan.curve, display, &plan.variant_metadata(variant, shot))
                    .with_context(|| format!("the curve for shot {shot}"))?;
            }
        }
    }
    check_proxy(&plan)?;
    Ok(plan)
}

/// The source's size and digests against the reference manifest.
fn check_source(plan: &Plan, path: &Path) -> Result<SourceIdentity> {
    let identity = identity::source_identity(path)?;
    let reference = plan.reference();
    reference
        .check_source(
            identity.size_bytes,
            &identity.head_sha256,
            &identity.tail_sha256,
        )
        .map_err(anyhow::Error::from)
        .and_then(|()| {
            ensure!(
                identity.lookup_key == reference.source.lookup_key,
                "the lookup key differs"
            );
            Ok(())
        })
        .with_context(|| {
            format!(
                "{} is not the file the manifests describe ({}, {} bytes): the source changed \
                 or another file was given; make the manifests again with `mkvdovi manifest`",
                path.display(),
                reference.source.file_name,
                reference.source.size_bytes
            )
        })?;
    Ok(identity)
}

/// The track and every packet of the source, in decode order.
fn check_packets(plan: &Plan, path: &Path) -> Result<Vec<PacketRow>> {
    let mut source = SourceFile::open(path)?;
    let track = source.track.clone();
    plan.reference()
        .check_track(
            &track.codec_private_sha256,
            track.width,
            track.height,
            track.time_base,
        )
        .with_context(|| format!("the video track of {}", path.display()))?;
    let mut check = PacketCheck::new(plan.reference(), &plan.map)?;
    let mut rows = Vec::with_capacity(plan.reference().aus.pts.len());
    source.each_packet(|pts, position, data| {
        rows.push(check.next(pts, position, data)?);
        Ok(())
    })?;
    check.finish()?;
    Ok(rows)
}

/// Steps 2 to 4 of the run into `out`; `command` is the command line as given.
fn execute(plan: &Plan, args: &Args, command: &[String], out: &mut Output) -> Result<()> {
    let identity = check_source(plan, &args.source)?;
    let packets = check_packets(plan, &args.source)?;
    tables::write_frame_map(out, plan, &packets)?;
    tables::write_shots(out, plan)?;

    let source = SourceFile::open(&args.source)?;
    let track = source.track.clone();
    let mut renderer = Renderer::new(plan, track, out)?;
    let (decoded, complete) = source.each_frame(|frame| renderer.frame(frame))?;
    if complete {
        plan.map.finish(decoded)?;
    }
    let state = renderer.finish()?;
    ensure!(
        state.rendered == plan.selection.within(0, u64::MAX).count() as u64,
        "the decoder ended after {decoded} frames, before every selected frame"
    );
    let after = identity::source_identity(&args.source)?;
    ensure!(
        after == identity,
        "{} changed during the run",
        args.source.display()
    );
    if let Some(letters) = &plan.blind {
        blind::write(out, plan, &state, letters)?;
    }
    record::write(out, plan, args, command, &identity, &state, decoded)
}

/// The whole run: nothing is written before [`prepare`] passes, and a failure after it
/// removes what the run wrote.
pub fn run(args: &Args, command: &[String]) -> Result<()> {
    let plan = prepare(args)?;
    let mut out = Output::create(&args.out)?;
    match execute(&plan, args, command, &mut out) {
        Ok(()) => {
            let path = out.finish()?;
            println!(
                "display_preview: {} ({}; {CAVEAT})",
                path.join("index.html").display(),
                plan.model_label()
            );
            if plan.blind.is_some() {
                println!(
                    "display_preview: blind viewer {}; fill its responses.csv before opening {}",
                    path.join(blind::VIEWER).join("index.html").display(),
                    path.join(blind::KEY).display()
                );
            }
            Ok(())
        }
        Err(error) => {
            out.abandon();
            Err(error)
        }
    }
}
