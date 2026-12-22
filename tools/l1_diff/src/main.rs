//! Compare hdr_analyzer_mvp measurements against reference Dolby Vision L1 metadata.
//!
//! Reference input is a CSV with header `frame,min_pq,max_pq,avg_pq` where PQ values
//! are 12-bit codes (0..4095; `max_pq` may carry decimals), e.g. extracted from `dovi_tool export -d all=rpu.json`
//! (dovi_tool 2.3.3+ `export --levels level1` writes a much smaller per-frame L1 CSV;
//! check its header against the one above before use).
//!
//! Definitional caveats (reported, never silently corrected):
//! 1. Direct peaks may be max-RGB or Y-luma (`--peak-domain`); DV L1 max is max-RGB derived.
//! 2. For Profile 7 FEL sources, reference L1 describes the composed BL+EL picture,
//!    while measurements taken on the BL alone see a 10-bit subset of that signal.
//!
//! Without limits the tool only reports. The `--max-*` options turn it into a gate: any
//! breach is listed and the exit status is nonzero. `--export-reference` writes an analyzer
//! run as a reference CSV, for regression references and CPU/GPU comparisons.
//!
//! Frame coordinates: an open-GOP cut that starts at a CRA has leading (RASL) pictures no
//! decoder outputs. Sidecar v5 records them (`source.leading_skipped_frames`): our measured
//! frame `i` is stream frame `i + leading`. The reference's frame labels say which frames it
//! describes. A reference over the whole stream (labels from 0, one row per stream picture, as
//! Dolby Vision RPU exports are) has its rows for the leading pictures skipped; nothing is
//! measured there, so they are not scored. `--export-reference` labels rows with stream frames,
//! so an export reads back the same way. A reference labelled from 0 with one row per decoded
//! frame (exports from before this) is read in decoded-frame coordinates, and then refuses shot
//! and cut lists, which cannot be told apart from stream lists. `--scenes` and `--per-shot`
//! lists are in the reference's coordinates. Any other count difference is an error.

mod alignment;
mod scoring;

use anyhow::{bail, Context, Result};
use clap::Parser;
use madvr_parse::MadVRMeasurements;
use serde::Deserialize;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::alignment::{
    align_reference, parse_reference, to_decoded_cuts, to_decoded_ranges, Coordinates,
};
use crate::scoring::{limit_breaches, parse_shotlist, scene_mismatches, score, ShotAggregate};

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Our measurement .bin file (madVR format, from hdr_analyzer_mvp)
    #[arg(long)]
    ours: PathBuf,

    /// Reference L1 CSV: frame,min_pq,max_pq,avg_pq (12-bit PQ codes). Frame labels count up by
    /// one; they cover the whole stream (rows for undecodable leading pictures are skipped) or
    /// exactly our measured frames.
    #[arg(long, required_unless_present = "export_reference")]
    reference: Option<PathBuf>,

    /// Write our run as a reference CSV (minimum, peak with three decimals, max-RGB average)
    /// and exit without scoring. Needs the L1 sidecar. Rows are labelled with stream frames, so
    /// they start at the sidecar's leading_skipped_frames.
    #[arg(long, value_name = "CSV", conflicts_with = "reference")]
    export_reference: Option<PathBuf>,

    /// Analyzer L1 JSON sidecar. Defaults to <ours>.l1.json.
    #[arg(long)]
    sidecar: Option<PathBuf>,

    /// Optional reference scene-cut list (one start frame per line, dovi_tool `scenes` export),
    /// in the reference's frame coordinates. A trailing sentinel equal to the frame count is
    /// dropped; a cut beyond it is an error.
    #[arg(long)]
    scenes: Option<PathBuf>,

    /// Optional shotlist for per-shot aggregation: one 0-based shot-start frame per line,
    /// optionally ending with a sentinel line equal to the total frame count, in the
    /// reference's frame coordinates. Both series are aggregated per shot (peak = max,
    /// average = mean, minimum = min) before scoring.
    #[arg(long, value_name = "SHOTLIST")]
    per_shot: Option<PathBuf>,

    /// Optional per-frame delta dump as CSV
    #[arg(long)]
    csv: Option<PathBuf>,

    /// Fail when |bias| of the peak exceeds this many 12-bit PQ codes. All limits apply to the
    /// series that is scored: per shot with --per-shot, per frame otherwise.
    #[arg(long, value_name = "CODES")]
    max_peak_bias: Option<f64>,

    /// Fail when the largest absolute peak error exceeds this many codes.
    #[arg(long, value_name = "CODES")]
    max_peak_error: Option<f64>,

    /// Fail when |bias| of the minimum exceeds this many codes. Needs the L1 sidecar.
    #[arg(long, value_name = "CODES")]
    max_min_bias: Option<f64>,

    /// Fail when the largest absolute minimum error exceeds this many codes. Needs the L1 sidecar.
    #[arg(long, value_name = "CODES")]
    max_min_error: Option<f64>,

    /// Fail when |bias| of the max-RGB average (the Dolby Vision L1 average) exceeds this many
    /// codes. The Y-luma average is reported but never gated. Needs the L1 sidecar.
    #[arg(long, value_name = "CODES")]
    max_avg_bias: Option<f64>,

    /// Fail when the largest absolute max-RGB average error exceeds this many codes. Needs the
    /// L1 sidecar.
    #[arg(long, value_name = "CODES")]
    max_avg_error: Option<f64>,

    /// Fail when more than this many scene cuts differ from --scenes (reference cuts we miss
    /// plus cuts of ours the reference lacks, ±1 frame).
    #[arg(long, value_name = "COUNT", requires = "scenes")]
    max_scene_mismatches: Option<usize>,
}

/// First sidecar version that records the stream's picture count and leading pictures.
const STREAM_FRAMES_VERSION: u32 = 5;

#[derive(Deserialize)]
struct L1Sidecar {
    version: u32,
    min_percentile: f64,
    /// The analyzer's `--peak-estimator` (`max`, `percentile`, `robust`, `st2094-10`); the
    /// frame peaks scored here are that estimator's; older sidecars may not record it.
    #[serde(default)]
    peak_estimator: Option<String>,
    #[serde(default)]
    source: Option<SidecarSource>,
    frames: SidecarFrames,
}

#[derive(Deserialize)]
struct SidecarSource {
    /// Coded pictures in the video stream (version 5+).
    #[serde(default)]
    stream_frames: Option<u64>,
    /// Undecodable leading pictures before the first measured frame (version 5+).
    #[serde(default)]
    leading_skipped_frames: Option<u64>,
}

#[derive(Deserialize)]
struct SidecarFrames {
    min_pq_12bit: Vec<u16>,
    avg_luma_pq_12bit: Vec<u16>,
    avg_max_rgb_pq_12bit: Vec<u16>,
}

/// The report line naming the peak estimator whose frame peaks the max score compares.
fn peak_estimator_line(sidecar: &L1Sidecar) -> String {
    format!(
        "peak:      --peak-estimator {}",
        sidecar.peak_estimator.as_deref().unwrap_or("not recorded")
    )
}

fn default_sidecar_path(ours: &Path) -> PathBuf {
    let mut path: OsString = ours.as_os_str().to_owned();
    path.push(".l1.json");
    PathBuf::from(path)
}

fn read_sidecar(path: &Path, required: bool) -> Result<Option<L1Sidecar>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !required => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("reading sidecar {}", path.display()));
        }
    };
    let sidecar: L1Sidecar = serde_json::from_reader(file)
        .with_context(|| format!("parsing sidecar {}", path.display()))?;
    // Versions 2 and 3 only add provenance (full-resolution crop, luminance mapping); version 4
    // stores unfiltered averages; version 5 records the stream's picture count and undecodable
    // leading pictures (`leading_pictures`); version 6 adds a per-frame peak and the analyzer's
    // peak source; version 7 reads NVDEC frames unconverted for CPU analysis at downscale 1;
    // version 8 reads histogram percentile peaks at their bins' PQ; version 9 adds the PQ light
    // levels (`frames.luminance_nits`, `scenes[].mean_luminance_nits`), which this tool does not
    // score. The L1 data layout, indexed by measured (decoded) frame, is unchanged.
    if !matches!(sidecar.version, 1..=9) {
        bail!(
            "unsupported L1 sidecar version {} in {}",
            sidecar.version,
            path.display()
        );
    }
    Ok(Some(sidecar))
}

/// Check the sidecar against the measurement file's `decoded` frames and return the
/// undecodable leading pictures in front of them: our frame `i` is stream frame
/// `i + leading`. Without a sidecar, or before version 5, nothing records them and this is 0.
fn leading_pictures(sidecar: Option<&L1Sidecar>, decoded: usize) -> Result<usize> {
    if decoded == 0 {
        bail!("the measurement file has no frames");
    }
    let Some(sidecar) = sidecar else {
        return Ok(0);
    };
    let frames = &sidecar.frames;
    for (name, count) in [
        ("min", frames.min_pq_12bit.len()),
        ("luma average", frames.avg_luma_pq_12bit.len()),
        ("max-RGB average", frames.avg_max_rgb_pq_12bit.len()),
    ] {
        if count != decoded {
            bail!(
                "{name} sidecar frame count mismatch: sidecar {count} vs measurement file {decoded}"
            );
        }
    }
    if sidecar.version < STREAM_FRAMES_VERSION {
        return Ok(0);
    }
    let source = sidecar.source.as_ref();
    let (Some(stream), Some(leading)) = (
        source.and_then(|source| source.stream_frames),
        source.and_then(|source| source.leading_skipped_frames),
    ) else {
        bail!(
            "sidecar v{} does not record the stream's picture count",
            sidecar.version
        );
    };
    if decoded as u64 + leading != stream {
        bail!(
            "sidecar does not describe this measurement file: {decoded} measured frames after \
             {leading} leading pictures, but the stream has {stream}"
        );
    }
    usize::try_from(leading).context("leading_skipped_frames does not fit in memory")
}

fn main() -> Result<()> {
    let args = Args::parse();

    let data = fs::read(&args.ours).with_context(|| format!("reading {}", args.ours.display()))?;
    let ours = MadVRMeasurements::parse_measurements(&data)
        .map_err(|e| anyhow::anyhow!("parsing {}: {e}", args.ours.display()))?;
    let sidecar_required = args.sidecar.is_some();
    let sidecar_path = args
        .sidecar
        .clone()
        .unwrap_or_else(|| default_sidecar_path(&args.ours));
    let sidecar = read_sidecar(&sidecar_path, sidecar_required)?;
    let decoded = ours.frames.len();
    let leading = leading_pictures(sidecar.as_ref(), decoded)?;

    if let Some(path) = &args.export_reference {
        let Some(sidecar) = &sidecar else {
            bail!(
                "--export-reference needs the L1 sidecar ({} not found)",
                sidecar_path.display()
            );
        };
        return export_reference(path, &ours, sidecar, leading);
    }
    let sidecar_limits = [
        args.max_min_bias,
        args.max_min_error,
        args.max_avg_bias,
        args.max_avg_error,
    ];
    if sidecar.is_none() && sidecar_limits.iter().any(Option::is_some) {
        bail!(
            "--max-min-* and --max-avg-* need the L1 sidecar ({} not found)",
            sidecar_path.display()
        );
    }

    let reference_path = args.reference.as_ref().context("--reference is required")?;
    let rows = parse_reference(reference_path)?;
    if rows.is_empty() {
        bail!("reference CSV {} has no frames", reference_path.display());
    }
    let mut breaches = Vec::new();

    println!("=== l1_diff: analyzer output vs reference DV L1 ===");
    println!(
        "ours:      {} ({} frames)",
        args.ours.display(),
        ours.frames.len()
    );
    if let Some(sidecar) = &sidecar {
        println!("sidecar:   {}", sidecar_path.display());
        println!(
            "minimum:   P{} (configured lower percentile)",
            sidecar.min_percentile
        );
        println!("{}", peak_estimator_line(sidecar));
    } else {
        println!(
            "sidecar:   not found ({}); using legacy .bin average fallback",
            sidecar_path.display()
        );
    }
    println!(
        "reference: {} ({} frames)",
        reference_path.display(),
        rows.len()
    );
    println!("\nCaveats: (1) compare DV L1 max against max-RGB direct-peak output;");
    println!("Y-luma output underreads saturated highlights; (2) for P7 FEL sources the reference");
    println!("describes the composed BL+EL picture while ours sees the BL only.");

    let stream_recorded = sidecar
        .as_ref()
        .is_some_and(|sidecar| sidecar.version >= STREAM_FRAMES_VERSION);
    let alignment = align_reference(&rows, decoded, leading, stream_recorded)?;
    println!(
        "\nframes:    {decoded} decoded + {leading} leading = {} stream; reference in {} coordinates",
        decoded + leading,
        match alignment.coordinates {
            Coordinates::Stream => "stream",
            Coordinates::Decoded => "decoded-frame",
        }
    );
    if alignment.skip > 0 {
        println!(
            "           {} reference frames describe undecodable leading pictures and are not scored",
            alignment.skip
        );
    }
    if alignment.coordinates == Coordinates::Decoded {
        println!(
            "warning:   the reference has one row per decoded frame, labelled from 0; it is \
             read in decoded-frame coordinates, not shifted by the {leading} leading pictures"
        );
        if args.per_shot.is_some() || args.scenes.is_some() {
            bail!(
                "--per-shot and --scenes cannot be lined up with a reference in decoded-frame \
                 coordinates when the stream has {leading} leading pictures; re-export the \
                 reference with this l1_diff, which labels it with stream frames"
            );
        }
    }
    // Only the rows that describe our frames from here on.
    let reference = &rows[alignment.skip..];
    if reference.len() != decoded {
        bail!(
            "internal: {} aligned reference rows for {decoded} frames",
            reference.len()
        );
    }

    let shots = match &args.per_shot {
        Some(path) => {
            let ranges = parse_shotlist(path, decoded + alignment.offset)?;
            let (ranges, dropped) = to_decoded_ranges(&ranges, alignment.offset);
            if dropped > 0 {
                println!(
                    "           {dropped} shots lie in the leading pictures and are not scored"
                );
            }
            Some(ranges)
        }
        None => None,
    };
    let shots = shots.as_deref();

    if let Some(sidecar) = &sidecar {
        let ref_min: Vec<f64> = reference.iter().map(|row| row.min_pq as f64).collect();
        let our_min: Vec<f64> = sidecar
            .frames
            .min_pq_12bit
            .iter()
            .map(|code| f64::from(*code))
            .collect();
        let summary = score(
            "Minimum (robust active-area min_pq)",
            &ref_min,
            &our_min,
            shots,
            ShotAggregate::Min,
        );
        breaches.extend(limit_breaches(
            "minimum",
            summary,
            args.max_min_bias,
            args.max_min_error,
        ));
    } else {
        println!("Minimum: unavailable without an L1 sidecar.");
    }

    let ref_max: Vec<f64> = reference.iter().map(|r| r.max_pq).collect();
    let our_max: Vec<f64> = ours
        .frames
        .iter()
        .map(|f| f.peak_pq_2020 * 4095.0)
        .collect();
    let summary = score(
        "Peak (L1 max_pq)",
        &ref_max,
        &our_max,
        shots,
        ShotAggregate::Max,
    );
    breaches.extend(limit_breaches(
        "peak",
        summary,
        args.max_peak_bias,
        args.max_peak_error,
    ));

    let ref_avg: Vec<f64> = reference.iter().map(|r| r.avg_pq as f64).collect();
    if let Some(sidecar) = &sidecar {
        let our_avg_luma: Vec<f64> = sidecar
            .frames
            .avg_luma_pq_12bit
            .iter()
            .map(|code| f64::from(*code))
            .collect();
        score(
            "Average (Y-luma mean)",
            &ref_avg,
            &our_avg_luma,
            shots,
            ShotAggregate::Mean,
        );
        let our_avg_max_rgb: Vec<f64> = sidecar
            .frames
            .avg_max_rgb_pq_12bit
            .iter()
            .map(|code| f64::from(*code))
            .collect();
        let summary = score(
            "Average (max-RGB mean)",
            &ref_avg,
            &our_avg_max_rgb,
            shots,
            ShotAggregate::Mean,
        );
        breaches.extend(limit_breaches(
            "max-RGB average",
            summary,
            args.max_avg_bias,
            args.max_avg_error,
        ));
    } else {
        let our_avg: Vec<f64> = ours
            .frames
            .iter()
            .map(|frame| frame.avg_pq * 4095.0)
            .collect();
        score(
            "Average (legacy embedded .bin avg_pq)",
            &ref_avg,
            &our_avg,
            shots,
            ShotAggregate::Mean,
        );
        println!("Max-RGB average: unavailable without an L1 sidecar.");
    }

    if let Some(scenes_path) = &args.scenes {
        let text = fs::read_to_string(scenes_path)
            .with_context(|| format!("reading scenes {}", scenes_path.display()))?;
        let listed: Vec<i64> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.trim().parse().context("scene frame"))
            .collect::<Result<Vec<i64>>>()?;
        let (ref_cuts, dropped) = to_decoded_cuts(&listed, alignment.offset, decoded)
            .with_context(|| format!("validating scenes {}", scenes_path.display()))?;
        if dropped > 0 {
            println!(
                "\n{dropped} reference cuts fall at or before our first frame (leading pictures) and are not scored"
            );
        }
        // Frame 0 starts the first scene on both sides and is not a cut.
        let our_cuts: Vec<i64> = ours
            .scenes
            .iter()
            .map(|s| s.start as i64)
            .filter(|cut| *cut > 0)
            .collect();
        let (missed, extra) = scene_mismatches(&ref_cuts, &our_cuts);
        let matched = ref_cuts.len() - missed;
        if let Some(limit) = args.max_scene_mismatches {
            if missed + extra > limit {
                breaches.push(format!(
                    "scene cuts: {missed} reference cuts missed and {extra} extra cuts exceed the limit of {limit}"
                ));
            }
        }
        println!("\nScene cuts (±1 frame tolerance):");
        println!("  reference: {}   ours: {}", ref_cuts.len(), our_cuts.len());
        println!(
            "  reference cuts matched by ours: {}/{} ({:.0}%)",
            matched,
            ref_cuts.len(),
            100.0 * matched as f64 / ref_cuts.len().max(1) as f64
        );
        println!("  cuts of ours without a reference partner: {extra}");
    }

    if let Some(csv_path) = &args.csv {
        let out = if let Some(sidecar) = &sidecar {
            let mut out = String::from(
                "frame,ref_min_pq,our_min_pq,ref_max_pq,our_max_pq,ref_avg_pq,our_avg_luma_pq,our_avg_max_rgb_pq\n",
            );
            for (index, (reference_frame, our_frame)) in
                reference.iter().zip(&ours.frames).enumerate()
            {
                out.push_str(&format!(
                    "{},{},{},{},{:.1},{},{},{}\n",
                    reference_frame.frame,
                    reference_frame.min_pq,
                    sidecar.frames.min_pq_12bit[index],
                    reference_frame.max_pq,
                    our_frame.peak_pq_2020 * 4095.0,
                    reference_frame.avg_pq,
                    sidecar.frames.avg_luma_pq_12bit[index],
                    sidecar.frames.avg_max_rgb_pq_12bit[index],
                ));
            }
            out
        } else {
            let mut out = String::from("frame,ref_max_pq,our_max_pq,ref_avg_pq,our_avg_pq\n");
            for (reference_frame, our_frame) in reference.iter().zip(&ours.frames) {
                out.push_str(&format!(
                    "{},{},{:.1},{},{:.1}\n",
                    reference_frame.frame,
                    reference_frame.max_pq,
                    our_frame.peak_pq_2020 * 4095.0,
                    reference_frame.avg_pq,
                    our_frame.avg_pq * 4095.0,
                ));
            }
            out
        };
        fs::write(csv_path, out).with_context(|| format!("writing {}", csv_path.display()))?;
        println!("\nPer-frame deltas written to {}", csv_path.display());
    }

    if !breaches.is_empty() {
        println!("\nLimits exceeded:");
        for breach in &breaches {
            println!("  {breach}");
        }
        bail!("{} limit(s) exceeded", breaches.len());
    }

    Ok(())
}

/// Write our run in the reference CSV layout. The peak keeps three decimals, so scoring the
/// same run against its own export reports no error. Rows are labelled with stream frames
/// (`index + leading`), so the export reads back in stream coordinates and lines up with shot
/// and cut lists of the stream. `leading_pictures` has checked the sidecar's frame counts.
fn export_reference(
    path: &Path,
    ours: &MadVRMeasurements,
    sidecar: &L1Sidecar,
    leading: usize,
) -> Result<()> {
    let frames = &sidecar.frames;
    let mut out = String::from("frame,min_pq,max_pq,avg_pq\n");
    for (index, frame) in ours.frames.iter().enumerate() {
        out.push_str(&format!(
            "{},{},{:.3},{}\n",
            index + leading,
            frames.min_pq_12bit[index],
            frame.peak_pq_2020 * 4095.0,
            frames.avg_max_rgb_pq_12bit[index],
        ));
    }
    fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    let labels = if leading > 0 {
        format!(", labelled from stream frame {leading}")
    } else {
        String::new()
    };
    println!(
        "Reference CSV written to {} ({} frames{labels})",
        path.display(),
        ours.frames.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests;
