//! `run.json` (format `hdr-analyze.display-preview-run`, version 1): input hashes, the command,
//! versions, the decode and display assumptions, the inputs the curve consumes and those it
//! ignores, the trim preview's formula version and operation order, warnings, per-shot codes,
//! what the images hold and the SHA-256 of every other output file. It records no time and no host, so two runs on the same inputs differ only in the paths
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
use crate::preview::proxy::{self, Excursions, ProxyShot};
use crate::preview::render::{DiffSummary, RunState};
use crate::preview::stats::AT_LIMIT;
use crate::preview::tables::trims_applied;
use crate::preview::{blind, decode, html, Plan, CAVEAT};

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

fn trims(plan: &Plan, trims: &Trims) -> Value {
    json!({
        "l3": trims.l3.map(|l3| json!({"min": l3.min, "avg": l3.avg, "max": l3.max})),
        "l8": trims.l8.iter().map(l8).collect::<Vec<_>>(),
        "l2": trims.l2.iter().map(l2).collect::<Vec<_>>(),
        "applied": trims_applied(plan.mode),
    })
}

/// One variant's trim-preview inputs on one shot: the input change; `frames.csv` has the pixel
/// change.
fn proxy_shot(plan: &Plan, written: L1, setting: &ProxyShot, shot: usize) -> Result<Value> {
    let l1 = setting.l1;
    let mut noop = Vec::new();
    if setting.l1.problem().is_none() {
        for display in &plan.displays {
            if Mapping::new(plan.curve, display, &l1.metadata())?.is_noop() {
                noop.push(display.panel_peak_nits);
            }
        }
    }
    let panels: Vec<Value> = plan
        .displays
        .iter()
        .zip(&setting.steps)
        .map(|(display, step)| {
            json!({
                "peak_nits": display.panel_peak_nits,
                "label": step.map_or_else(|| proxy::NO_MATCHING_L8.to_owned(), |step| step.label()),
                "l8": step.map(|step| json!({
                    "target_display_index": step.index,
                    "power": step.power,
                    "saturation_gain": step.saturation_gain,
                    "gamma": step.gamma(),
                    "gain": step.gain(),
                    "tone_step": step.tones(),
                    "saturation_step": step.saturates(),
                })),
            })
        })
        .collect();
    Ok(json!({
        "proxy_l1": {"min": l1.min, "avg": l1.avg, "max": l1.max},
        "l1_min_reported_not_applied": l1.min,
        "input_change": {
            "l1_avg_codes": l1.avg - i32::from(written.avg_pq),
            "l1_max_codes": l1.max - i32::from(written.max_pq),
        },
        "curve_inputs": {
            "l1_max_code": f64::from(l1.max),
            "l1_avg_code": f64::from(l1.avg),
            "noop_on_panels_nits": noop,
        },
        "panels": panels,
        "ignored": setting.ignored,
        "rendered": plan.selects_shot(shot),
        "problem": setting.problem,
    }))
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
            let mut entry = json!({
                "variant": variant.label,
                "look": variant.look(),
                "trims": trims(plan, &shot.trims[number]),
                "curve_inputs": {
                    "l1_max_code": metadata.max_code,
                    "l1_avg_code": metadata.avg_code,
                    "noop_on_panels_nits": noop,
                },
            });
            if plan.mode.proxy() {
                let setting = plan.proxy_setting(number, index);
                entry["proxy"] = proxy_shot(plan, shot.written, setting, index)?;
            }
            variants.push(entry);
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
        "mode": plan.mode.name(),
        "panels_nits": args.panels,
        "frames": plan.selection.describe(),
        "samples": plan.samples,
        "samples_default": args.samples.is_none(),
        "curve": plan.curve.name(),
        "source_black_nits": args.source_black,
        "panel_black_nits": args.panel_black,
        "expect_looks": args.expect_looks,
        "blind": args.blind,
        "blind_seed": plan.blind.as_ref().map(|letters| letters.seed),
    })
}

fn excursions(plan: &Plan, state: &RunState) -> Value {
    let rows: Vec<Value> = plan
        .displays
        .iter()
        .zip(&state.excursions)
        .flat_map(|(display, variants)| {
            plan.variants
                .iter()
                .zip(variants)
                .map(move |(variant, total): (_, &Excursions)| {
                    json!({
                        "panel_nits": display.panel_peak_nits,
                        "variant": variant.label,
                        "x_outside_pixels": total.x_outside,
                        "x_min": total.x_range.map(|range| range.0),
                        "x_max": total.x_range.map(|range| range.1),
                        "negative_channel_pixels": total.negative,
                        "channel_min_nits": total.channel_min,
                    })
                })
        })
        .collect();
    json!({
        "counted": "active pixels of every rendered frame, before any clip; frames.csv has them per frame",
        "totals": rows,
    })
}

/// The trim preview's model: formula version, operation order and limits.
fn proxy_model(plan: &Plan, state: &RunState) -> Value {
    let targets: Vec<Value> = proxy::L8_TARGETS
        .iter()
        .map(|&(index, nits)| json!({"target_display_index": index, "panel_nits": nits}))
        .collect();
    json!({
        "label": proxy::LABEL,
        "formula": proxy::FORMULA,
        "status": format!("{}; {CAVEAT}; never fitted to licensed tool output", proxy::HYPOTHESIS),
        "operation_order": proxy::OPERATION_ORDER,
        "l8_targets": targets,
        "l8_targets_source": "dolby_vision 3.4.0 ExtMetadataBlockLevel8::trim_target_nits",
        "consumes": ["written L1 max + L3 max", "written L1 avg + L3 avg", "the L8 power and saturation_gain of the panel's exact target index", "source black", "panel black", "panel peak"],
        "ignores": ["L1 min", "L3 min (reported)", "L2 (every field; never stacked on L8)", "L8 of any other target index (never borrowed)", "L8 slope, offset, chroma_weight and ms_weight (refused when not neutral in an applied L8)", "L5", "L6", "L9", "L11", "the RPU's source range"],
        "excursions": excursions(plan, state),
        "effects": "frames.csv l3_delta_* (L3 stage minus open control) and l8_delta_* (trim preview minus L3 stage); proxy/l3 and proxy/l8 hold the sample frames' per-pixel images",
    })
}

fn summaries(plan: &Plan, per_panel: &[Vec<DiffSummary>], names: &[String]) -> Vec<Value> {
    plan.displays
        .iter()
        .zip(per_panel)
        .flat_map(|(display, summaries)| {
            summaries.iter().zip(names).map(move |(diff, name)| {
                json!({
                    "panel_nits": display.panel_peak_nits,
                    "variant": name,
                    "active_pixels": diff.pixels,
                    "at_or_beyond_scale": diff.saturated,
                    "max_abs_codes": diff.max_abs_codes,
                })
            })
        })
        .collect()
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
                    "displayed nits / {}, BT.2020 to BT.709 (3x3 matrix of the primaries, D65), channels clipped to 0..1, sRGB OETF, 8-bit PNG with an sRGB chunk; no highlight compression, no per-image normalization",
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
    let labels: Vec<String> = plan
        .variants
        .iter()
        .map(|variant| variant.label.clone())
        .collect();
    let candidates = &labels[1..];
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
                    "mode": panel.model.name(),
                    "model": panel.model.label(),
                    "peak_nits": panel.peak,
                    "sheet": panel.sheet,
                    "diff": panel.diff,
                    "l3_effect": panel.effects.as_ref().map(|effects| &effects.0),
                    "l8_effect": panel.effects.as_ref().map(|effects| &effects.1),
                    "targets": panel.targets,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut diffs = json!({
        "quantity": "candidate minus reference displayed luminance in 12-bit PQ codes, per pixel, before resizing",
        "scale_codes": DIFF_SCALE_CODES,
        "colours": {"zero": DIFF_ZERO, "darker_at_scale": DIFF_DARKER, "brighter_at_scale": DIFF_BRIGHTER},
        "layout": "candidates left to right, aligned with their tiles in the sheet",
        "legend": "legend.png, from -scale (left) to +scale (right)",
    });
    if plan.mode.open() {
        diffs["summary"] = json!(summaries(plan, &state.diffs, candidates));
    }
    if plan.mode.proxy() {
        diffs["proxy_summary"] = json!(summaries(plan, &state.proxy_diffs, candidates));
        diffs["effects"] = json!({
            "l3": "proxy/l3: the L3 stage minus the open control of the same variant, one tile per variant in variant order, on the same scale",
            "l8": "proxy/l8: the trim preview minus the L3 stage of the same variant, one tile per variant in variant order, on the same scale",
            "l3_summary": summaries(plan, &state.l3_effects, &labels),
            "l8_summary": summaries(plan, &state.l8_effects, &labels),
        });
    }
    json!({
        "targets": "16-bit PNG, PQ over BT.2020 (cICP 9, 16, 0, 1): code = round(65535 x PQ(nits)), clipped to 0..10000 nits (a negative trim-preview channel writes 0); exact values are in frames.csv, counted before any clip",
        "target_channels_clipped_at_10000_nits": state.target_clipped,
        "layout": "the open control's images under frames/, sheets/ and diffs/; the trim preview's under proxy/",
        "sheets": format!("variants left to right in variant order, {} px gaps of sRGB grey {}, a whole-factor box filter over linear light to at most {SHEET_MAX} px on the long edge; no text in pixels", image::GAP, image::GAP_CODE),
        "diffs": diffs,
        "statistics": format!("active area (analysis.crop) only, before SDR encoding; percentiles by nearest rank; at black within {}% of the panel black, at peak within {}% of the panel peak; over_peak_share and sdr_clip_share ignore overshoots up to {}% of the panel peak; chroma is max(R, G, B) - min(R, G, B) of the displayed channels in nits, which a saturation change moves while luminance stays", AT_LIMIT * 100.0, AT_LIMIT * 100.0, super::sdr::PEAK_TOLERANCE * 100.0),
        "samples": samples,
    })
}

fn unsupported(plan: &Plan) -> Vec<&'static str> {
    let mut list = Vec::new();
    if plan.mode.open() {
        list.push("open control: L3, L8 and L2 are read and reported per shot but not applied; the curve takes the written L1 only");
    }
    if plan.mode.proxy() {
        list.push("trim preview: L1 min, L3 min, L2, L8 slope, offset, chroma_weight and ms_weight, and the L8 of any target other than index 1 at 100 nits and 27 at 600 nits are not applied; it is a visualisation hypothesis, not Dolby behaviour");
    }
    list.push("L5, L6, L9 and L11 do not reach any curve");
    list
}

fn blind_record(plan: &Plan) -> Value {
    plan.blind.as_ref().map_or(Value::Null, |letters| {
        json!({
            "viewer": format!("{}/index.html", blind::VIEWER),
            "key": blind::KEY,
            "responses": blind::RESPONSES,
            "seed": letters.seed,
            "content": "the trim preview of every variant under a random letter: sheets in letter order and 16-bit target frames; the key and every identifying name stay outside the viewer folder",
        })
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
        "mode": plan.mode.name(),
        "model": plan.model_label(),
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
        "proxy": if plan.mode.proxy() { proxy_model(plan, state) } else { Value::Null },
        "blind": blind_record(plan),
        "panels": panels(plan),
        "source_range": source_range(plan),
        "shots": shots(plan)?,
        "unsupported": unsupported(plan),
        "warnings": warnings,
        "images": images(plan, state),
    });
    record["outputs"] = json!(out.hashes()?);
    let text = serde_json::to_string_pretty(&record).context("serializing run.json")? + "\n";
    out.write("run.json", text.as_bytes())
}
