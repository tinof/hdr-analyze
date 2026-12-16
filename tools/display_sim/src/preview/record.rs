//! `run.json` (format `hdr-analyze.display-preview-run`, version 1): input hashes, the command,
//! versions, the decode and display assumptions, the inputs the curve consumes and those it
//! ignores, warnings, per-shot codes, what the images hold and the SHA-256 of every other output
//! file. It records no time and no host, so two runs on the same inputs differ only in the paths
//! they were given. `index.html` (`html`) is written first so `run.json` can hash it.

use anyhow::{Context, Result};
use dovi_rpu_builder::{L2Trim, L8Trim, Profile, L1};
use serde_json::{json, Value};

use crate::curves::Mapping;
use crate::preview::cli::Args;
use crate::preview::convert::pq_eotf;
use crate::preview::identity::SourceIdentity;
use crate::preview::image::{
    self, DIFF_BRIGHTER, DIFF_DARKER, DIFF_SCALE_CODES, DIFF_ZERO, SHEET_MAX,
};
use crate::preview::inputs::Trims;
use crate::preview::output::Output;
use crate::preview::render::RunState;
use crate::preview::stats::AT_LIMIT;
use crate::preview::{decode, html, Plan, CAVEAT, MODEL_LABEL};

pub const RUN_FORMAT: &str = "hdr-analyze.display-preview-run";
pub const RUN_VERSION: u64 = 1;

fn l1(l1: L1) -> Value {
    json!({"min": l1.min_pq, "avg": l1.avg_pq, "max": l1.max_pq})
}

fn l8(trim: &L8Trim) -> Value {
    json!({
        "target_display_index": trim.target_display_index,
        "slope": trim.trim_slope,
        "offset": trim.trim_offset,
        "power": trim.trim_power,
        "chroma_weight": trim.trim_chroma_weight,
        "saturation_gain": trim.trim_saturation_gain,
        "ms_weight": trim.ms_weight,
    })
}

fn l2(trim: &L2Trim) -> Value {
    json!({
        "target_max_pq": trim.target_max_pq,
        "slope": trim.trim_slope,
        "offset": trim.trim_offset,
        "power": trim.trim_power,
        "chroma_weight": trim.trim_chroma_weight,
        "saturation_gain": trim.trim_saturation_gain,
        "ms_weight": trim.ms_weight,
    })
}

fn trims(trims: &Trims) -> Value {
    json!({
        "l3": trims.l3.map(|l3| json!({"min": l3.min, "avg": l3.avg, "max": l3.max})),
        "l8": trims.l8.iter().map(l8).collect::<Vec<_>>(),
        "l2": trims.l2.iter().map(l2).collect::<Vec<_>>(),
        "applied": "none (open mode)",
    })
}

fn shots(plan: &Plan) -> Result<Value> {
    let mut shots = Vec::with_capacity(plan.shots.len());
    for (index, shot) in plan.shots.iter().enumerate() {
        let mut variants = Vec::with_capacity(plan.variants.len());
        for (number, variant) in plan.variants.iter().enumerate() {
            let metadata = plan.variant_metadata(number, index);
            let mut noop = Vec::new();
            for display in &plan.displays {
                if Mapping::new(plan.curve, display, &metadata)?.is_noop() {
                    noop.push(display.panel_peak_nits);
                }
            }
            variants.push(json!({
                "variant": variant.label,
                "look": variant.look(),
                "trims": trims(&shot.trims[number]),
                "curve_inputs": {
                    "l1_max_code": metadata.max_code,
                    "l1_avg_code": metadata.avg_code,
                    "noop_on_panels_nits": noop,
                },
            }));
        }
        shots.push(json!({
            "index": index,
            "start": shot.start,
            "end": shot.end,
            "measured_l1": l1(shot.measured),
            "written_l1": l1(shot.written),
            "variants": variants,
        }));
    }
    Ok(Value::Array(shots))
}

fn inputs(plan: &Plan, args: &Args, identity: &SourceIdentity) -> Value {
    let manifests: Vec<Value> = plan
        .variants
        .iter()
        .map(|variant| {
            let producer = &variant.manifest.producer;
            json!({
                "variant": variant.label,
                "path": variant.path.display().to_string(),
                "sha256": variant.sha256,
                "look": variant.look(),
                "producer": {
                    "mkvdovi_version": producer.mkvdovi_version,
                    "analyzer_version": producer.analyzer_version,
                    "sidecar_version": producer.sidecar_version,
                    "sidecar_sha256": producer.sidecar_sha256,
                    "rpu_builder_version": producer.rpu_builder_version,
                },
            })
        })
        .collect();
    json!({
        "source": {
            "path": args.source.display().to_string(),
            "size_bytes": identity.size_bytes,
            "head_sha256": identity.head_sha256,
            "tail_sha256": identity.tail_sha256,
            "lookup_key": identity.lookup_key,
            "checked": [
                "size, head and tail SHA-256 and lookup key, before and after the run",
                "track: CodecPrivate SHA-256, dimensions, time base",
                "every packet in decode order through dovi_rpu_builder's AuMatcher (pts, size, IRAP CRC-32, order, no lacing)",
                "every decoded frame's pts against the presentation order",
            ],
        },
        "manifests": manifests,
    })
}

fn command(plan: &Plan, args: &Args, command: &[String]) -> Value {
    json!({
        "argv": command,
        "mode": "open",
        "panels_nits": args.panels,
        "frames": plan.selection.describe(),
        "samples": plan.samples,
        "samples_default": args.samples.is_none(),
        "curve": plan.curve.name(),
        "source_black_nits": args.source_black,
        "panel_black_nits": args.panel_black,
        "expect_looks": args.expect_looks,
    })
}

fn decoding(state: &RunState) -> Value {
    let tags = state.tags.map(|tags| {
        json!({
            "range": format!("{:?}", tags.range),
            "matrix": format!("{:?}", tags.matrix),
            "transfer": format!("{:?}", tags.transfer),
            "primaries": format!("{:?}", tags.primaries),
            "chroma_location": format!("{:?}", tags.chroma),
        })
    });
    json!({
        "decoder": "FFmpeg libavcodec HEVC, software, frame threads; no swscale, no filters",
        "pixel_format": "yuv420p10le",
        "tags": tags,
        "tag_notes": state.tag_notes,
        "tone_mapping": "none: libavcodec applies no tone mapping and no dynamic metadata; frame side data is ignored",
        "range": "limited: Y' = (Y - 64) / 876, Cb = (Cb - 512) / 896, Cr = (Cr - 512) / 896",
        "chroma": "4:2:0, left siting (type 0; an unspecified location reads as left), upsampled bilinearly: co-sited with even luma columns (weights 1, or 0.5 and 0.5), midway between luma rows 2j and 2j+1 (0.75 and 0.25); edges repeat",
        "matrix": "BT.2020 non-constant luminance, Kr 0.2627, Kb 0.0593, Kg 0.6780",
        "transfer": "SMPTE ST 2084 EOTF in f64",
        "negative_channels": "R'G'B' outside [0, 1] is counted, then clamped to [0, 1] before the EOTF, so linear channels lie in [0, 10000] nits and none is negative",
        "precision": "f64 from the 10-bit codes to displayed nits; libplacebo's curve runs in f32",
        "out_of_domain": {
            "frames": state.rendered,
            "luma_codes_outside_64_940": state.domain.luma_codes,
            "chroma_codes_outside_64_960": state.domain.chroma_codes,
            "pixels_with_rgb_prime_outside_0_1": state.domain.rgb,
            "counted": "over whole frames, before any clipping",
        },
    })
}

fn curve(plan: &Plan) -> Value {
    json!({
        "name": plan.curve.name(),
        "label": plan.curve.label(),
        "libplacebo": {"linked": crate::lp::version(), "pinned": "7.387.0 (commit 275f7dea27924cdd34ab2e6c20e448b6bc4fab65)"},
        "setup": "as display_sim and libplacebo 7.387.0's renderer set the curve's parameters (tools/display_sim/src/tm_shim.c)",
        "consumes": ["written L1 max", "written L1 avg", "source black (--source-black)", "panel black (--panel-black)", "panel peak"],
        "ignores": ["L1 min", "L2", "L3", "L5", "L6", "L8", "L9", "L11", "the RPU's source range", "the source's mastering metadata"],
        "effective_target": "the panel peak: libplacebo's dynamic target for frames whose L1 max exceeds the panel is not modelled",
        "exposure": 1.0,
        "peak_detection": "off; keep it off in any external render comparison",
        "rgb": "Y = 0.2627 R + 0.6780 G + 0.0593 B through the curve (PQ by the f64 inverse EOTF), then linear RGB scaled by Yout / Y; Y = 0 maps to neutral display black (the curve's output at PQ 0) on all channels. A full libplacebo render can differ in exposure and gamut mapping",
    })
}

fn panels(plan: &Plan) -> Value {
    plan.displays
        .iter()
        .map(|display| {
            json!({
                "peak_nits": display.panel_peak_nits,
                "black_nits": display.panel_black_nits,
                "source_black_nits": display.source_black_nits,
                "sdr_encoding": format!(
                    "displayed nits / {}, BT.2020 to BT.709 (3x3 matrix of the primaries, D65), channels outside 0..1 counted and clipped, sRGB OETF, 8-bit PNG with an sRGB chunk; no highlight compression, no per-image normalization",
                    display.panel_peak_nits
                ),
            })
        })
        .collect()
}

fn source_range(plan: &Plan) -> Value {
    match plan.reference().rpu.profile {
        Profile::P81 {
            source_range: Some((min, max)),
        } => json!({
            "min_pq": min,
            "max_pq": max,
            "min_nits": pq_eotf(f64::from(min) / 4095.0),
            "max_nits": pq_eotf(f64::from(max) / 4095.0),
            "used_by_the_curve": false,
        }),
        _ => Value::Null,
    }
}

fn images(plan: &Plan, state: &RunState) -> Value {
    let diffs: Vec<Value> = plan
        .displays
        .iter()
        .zip(&state.diffs)
        .flat_map(|(display, candidates)| {
            candidates.iter().enumerate().map(move |(index, diff)| {
                json!({
                    "panel_nits": display.panel_peak_nits,
                    "variant": format!("candidate-{}", index + 1),
                    "active_pixels": diff.pixels,
                    "at_or_beyond_scale": diff.saturated,
                    "max_abs_codes": diff.max_abs_codes,
                })
            })
        })
        .collect();
    let samples: Vec<Value> = state
        .samples
        .iter()
        .map(|sample| {
            json!({
                "stream_frame": sample.frame.stream,
                "decoded_frame": sample.frame.decoded,
                "pts": sample.frame.pts,
                "shot": sample.frame.shot,
                "source": sample.source,
                "sheet_box_factor": sample.factor,
                "panels": sample.panels.iter().map(|panel| json!({
                    "peak_nits": panel.peak,
                    "sheet": panel.sheet,
                    "diff": panel.diff,
                    "targets": panel.targets,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "targets": "16-bit PNG, PQ over BT.2020 (cICP 9, 16, 0, 1): code = round(65535 x PQ(nits)), clipped to 0..10000 nits; exact values are in frames.csv, counted before any clip",
        "target_channels_clipped_at_10000_nits": state.target_clipped,
        "sheets": format!("variants left to right in variant order, {} px gaps of sRGB grey {}, a whole-factor box filter over linear light to at most {SHEET_MAX} px on the long edge; no text in pixels", image::GAP, image::GAP_CODE),
        "diffs": {
            "quantity": "candidate minus reference displayed luminance in 12-bit PQ codes, per pixel, before resizing",
            "scale_codes": DIFF_SCALE_CODES,
            "colours": {"zero": DIFF_ZERO, "darker_at_scale": DIFF_DARKER, "brighter_at_scale": DIFF_BRIGHTER},
            "layout": "candidates left to right, aligned with their tiles in the sheet",
            "legend": "legend.png, from -scale (left) to +scale (right)",
            "summary": diffs,
        },
        "statistics": format!("active area (analysis.crop) only, before SDR encoding; percentiles by nearest rank; at black within {}% of the panel black, at peak within {}% of the panel peak", AT_LIMIT * 100.0, AT_LIMIT * 100.0),
        "samples": samples,
    })
}

/// Writes the legend, `index.html` and `run.json`.
pub fn write(
    out: &mut Output,
    plan: &Plan,
    args: &Args,
    command_line: &[String],
    identity: &SourceIdentity,
    state: &RunState,
    decoded: u64,
) -> Result<()> {
    out.write("legend.png", &image::legend()?)?;
    out.write("index.html", html::page(plan, state).as_bytes())?;
    let reference = plan.reference();
    let mut warnings = plan.warnings.clone();
    warnings.extend(state.tag_notes.iter().cloned());
    let mut record = json!({
        "format": RUN_FORMAT,
        "version": RUN_VERSION,
        "mode": "open",
        "model": MODEL_LABEL,
        "caveat": CAVEAT,
        "tools": {
            "display_preview": env!("CARGO_PKG_VERSION"),
            "dovi_rpu_builder": dovi_rpu_builder::VERSION,
            "libplacebo": crate::lp::version(),
            "ffmpeg": decode::versions(),
        },
        "command": command(plan, args, command_line),
        "inputs": inputs(plan, args, identity),
        "stream": {
            "pictures": plan.map.pictures(),
            "leading_skipped": plan.map.leading(),
            "decoded_through": decoded,
            "time_base": [reference.track.time_base.0, reference.track.time_base.1],
            "width": reference.track.width,
            "height": reference.track.height,
            "active_area": reference.analysis.get("crop"),
            "coverage": reference.coverage.iter().map(|range| json!({
                "start": range.start, "end": range.end, "class": format!("{:?}", range.class).to_lowercase(),
            })).collect::<Vec<_>>(),
        },
        "decode": decoding(state),
        "curve": curve(plan),
        "panels": panels(plan),
        "source_range": source_range(plan),
        "shots": shots(plan)?,
        "unsupported": [
            "L3, L8 and L2 are read and reported per shot but not applied: open mode drives the curve with the written L1 only",
            "L1 min, L5, L6, L9 and L11 do not reach the curve",
            "the experimental trim preview (--mode proxy) and the blind export are not part of this version",
        ],
        "warnings": warnings,
        "images": images(plan, state),
    });
    record["outputs"] = json!(out.hashes()?);
    let text = serde_json::to_string_pretty(&record).context("serializing run.json")? + "\n";
    out.write("run.json", text.as_bytes())
}
