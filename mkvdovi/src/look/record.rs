//! The conversion record (docs/LOOK.md): per shot, what was measured, what the RPU carries and
//! the look's inputs, so the fitted constants and the look can be reviewed against real
//! conversions. It holds no file name and no path. Written after a successful conversion that
//! applied a look, as `<output stem>.look.json` beside the output, or in `MKVDOVI_RECORD_DIR`.

use std::path::{Path, PathBuf};

use dovi_rpu_builder::{ExtraShots, L1};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{file, Look, LookParams, SceneInput, ShotPlan, AVG_OFFSET, AVG_SLOPE};
use crate::metadata::L1Sidecar;

/// The environment variable naming a directory that collects every record instead.
pub const RECORD_DIR_ENV: &str = "MKVDOVI_RECORD_DIR";

/// The record's own format version.
const RECORD_VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct Record {
    record_version: u32,
    mkvdovi_version: &'static str,
    /// `conversion`, or `manifest` for a `mkvdovi manifest` run, so a review of the collected
    /// records can tell the two runs of one title apart.
    origin: &'static str,
    /// `auto`, `l3` or `file:<first 12 hex digits of its SHA-256>`.
    look: String,
    /// The controls of a graded look, in the look file's form.
    #[serde(skip_serializing_if = "Option::is_none")]
    controls: Option<Controls>,
    average: AverageMapping,
    measurements: Measurements,
    summary: Summary,
    shots: Vec<ShotRecord>,
}

#[derive(Debug, Serialize)]
struct Controls {
    version: u32,
    #[serde(flatten)]
    params: LookParams,
}

#[derive(Debug, Serialize)]
struct AverageMapping {
    slope: f64,
    offset: f64,
}

#[derive(Debug, Serialize)]
struct Measurements {
    sidecar_version: u32,
    analyzer_version: Option<String>,
    /// RPUs: the measured frames plus the undecodable leading pictures.
    frames: u64,
    leading_frames: u64,
}

#[derive(Debug, Default, Serialize)]
struct Summary {
    shots: usize,
    /// Shots with a non-zero L3 offset.
    l3_nonzero: usize,
    /// Shots with an L3 offset limited to -2048..2047.
    l3_limited: usize,
    /// Shots whose reconstructed average (L1 + L3) lies above their reconstructed maximum.
    average_above_maximum: usize,
    /// Shots at dark weight 1 and at 0 (graded looks).
    dark_weight_full: usize,
    dark_weight_none: usize,
}

#[derive(Debug, Serialize)]
struct ShotRecord {
    /// The first RPU and the number of RPUs.
    start: u64,
    frames: u64,
    measured: [u16; 3],
    written: [u16; 3],
    l3: [i32; 3],
    /// The light level of the middle frame and the scene mean, in nits (sidecar v9).
    middle_frame_nits: Option<f64>,
    scene_mean_nits: Option<f64>,
    /// The median light level the dark weight came from, and the weight.
    #[serde(skip_serializing_if = "Option::is_none")]
    median_nits: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dark_weight: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    l8: Vec<L8Record>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    l2: Vec<L2Record>,
}

#[derive(Debug, Serialize)]
struct L8Record {
    target_display_index: u8,
    power: u16,
    saturation_gain: u16,
}

#[derive(Debug, Serialize)]
struct L2Record {
    target_max_pq: u16,
    saturation_gain: u16,
}

fn codes(l1: L1) -> [u16; 3] {
    [l1.min_pq, l1.avg_pq, l1.max_pq]
}

impl Record {
    /// The record of `look` over `shots` (the `extra.json` shots, with their trims), from the
    /// plans and the inputs they were made from and the sidecar the shots come from.
    pub fn new(
        look: &Look,
        shots: &ExtraShots,
        plans: &[ShotPlan],
        inputs: &[SceneInput],
        sidecar: &L1Sidecar,
    ) -> Self {
        let mut summary = Summary {
            shots: plans.len(),
            ..Summary::default()
        };
        let shot_records = shots
            .shots
            .iter()
            .zip(plans)
            .zip(inputs)
            .map(|((shot, plan), input)| {
                let written = codes(plan.written);
                summary.l3_nonzero += usize::from(plan.l3.iter().any(|&offset| offset != 0));
                summary.l3_limited += usize::from(plan.l3_limited);
                let reconstructed = |k: usize| i32::from(written[k]) + plan.l3[k];
                summary.average_above_maximum += usize::from(reconstructed(1) > reconstructed(2));
                summary.dark_weight_full += usize::from(plan.dark_weight == Some(1.0));
                summary.dark_weight_none += usize::from(plan.dark_weight == Some(0.0));
                ShotRecord {
                    start: shot.start,
                    frames: shot.duration,
                    measured: codes(input.measured),
                    written,
                    l3: plan.l3,
                    middle_frame_nits: input.middle_light_nits,
                    scene_mean_nits: input.scene_mean_nits,
                    median_nits: plan.apl_nits,
                    dark_weight: plan.dark_weight,
                    l8: plan
                        .trims
                        .l8
                        .iter()
                        .map(|trim| L8Record {
                            target_display_index: trim.target_display_index,
                            power: trim.trim_power,
                            saturation_gain: trim.trim_saturation_gain,
                        })
                        .collect(),
                    l2: plan
                        .trims
                        .l2
                        .iter()
                        .map(|trim| L2Record {
                            target_max_pq: trim.target_max_pq,
                            saturation_gain: trim.trim_saturation_gain,
                        })
                        .collect(),
                }
            })
            .collect();
        let controls = match look {
            Look::L3 => None,
            Look::Graded { params, .. } => Some(Controls {
                version: file::VERSION,
                params: *params,
            }),
        };
        Self {
            record_version: RECORD_VERSION,
            mkvdovi_version: env!("CARGO_PKG_VERSION"),
            origin: "conversion",
            look: look.name(),
            controls,
            average: AverageMapping {
                slope: AVG_SLOPE,
                offset: AVG_OFFSET,
            },
            measurements: Measurements {
                sidecar_version: sidecar.version,
                analyzer_version: sidecar.analyzer_version.clone(),
                frames: shots.length,
                leading_frames: sidecar.leading_frames(),
            },
            summary,
            shots: shot_records,
        }
    }
}

impl Record {
    /// Marks the record as one of a `mkvdovi manifest` run.
    pub fn for_manifest(mut self) -> Self {
        self.origin = "manifest";
        self
    }
}

/// Where the record of `output_file` goes: `<output stem>.look.json` beside it, or with
/// `record_dir` (`MKVDOVI_RECORD_DIR`) `<record_dir>/<output stem>.<8 hex digits>.look.json`,
/// where the digits hash the output's absolute path, so outputs of one name in two directories
/// keep two records and a re-run replaces its own.
pub fn path_for(output_file: &Path, record_dir: Option<&Path>) -> PathBuf {
    let stem = output_file
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    match record_dir {
        None => output_file.with_file_name(format!("{stem}.look.json")),
        Some(dir) => {
            let absolute =
                std::path::absolute(output_file).unwrap_or_else(|_| output_file.to_path_buf());
            let digest = Sha256::digest(absolute.as_os_str().as_encoded_bytes());
            let tag: String = digest[..4]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            dir.join(format!("{stem}.{tag}.look.json"))
        }
    }
}

/// The temporary file [`write`] stages the record at `path` in: `<path>.part`.
pub fn staged_path(path: &Path) -> PathBuf {
    let mut staged = path.as_os_str().to_owned();
    staged.push(".part");
    PathBuf::from(staged)
}

/// Writes `record` to `path` (replacing an earlier one), through a temporary file in the same
/// directory so a reader never sees a partial record.
pub fn write(record: &Record, path: &Path) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(record).map_err(|error| error.to_string())?;
    let staged = staged_path(path);
    std::fs::write(&staged, json)
        .and_then(|()| std::fs::rename(&staged, path))
        .map_err(|error| {
            let _ = std::fs::remove_file(&staged);
            error.to_string()
        })
}
