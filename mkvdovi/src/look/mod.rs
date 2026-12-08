//! The look of a generated Profile 8.1 CM v4.0 RPU (docs/LOOK.md, ROADMAP WS4.3): per shot an L3
//! that carries the measured L1 past the generator's limits, and for the graded looks (`auto` and
//! a look file) L8 trims at the 100-nit and the 600-nit target with the same saturation in L2.
//! Pure: the conversion phase is `pipeline::look`, the look file `file`, the record `record`.

use dovi_rpu_builder::{nits_to_pq_code, CmVersion, L2Trim, L3Offsets, L8Trim, ShotTrims, L1};

use crate::metadata::L1Sidecar;

pub mod file;
pub mod record;

/// The average a shot's L1 + L3 reconstructs is `max(avg, AVG_OFFSET + AVG_SLOPE × avg)`: on the
/// one retail CM v4.0 title measured on 2026-12-07 the authored average followed the measured
/// mean as `0.51 × mean + 595` (r = 0.967). Both constants are fitted to that title's shipped
/// metadata (docs/PROVENANCE.md).
pub const AVG_SLOPE: f64 = 0.51;
/// See [`AVG_SLOPE`].
pub const AVG_OFFSET: f64 = 595.0;

/// The lowest light level the dark weight's median takes, in nits: a black shot has 0.
/// `scripts/look-advisor/look-advisor.py` keeps a copy (checked by `advisor_tests`).
pub const APL_FLOOR_NITS: f64 = 0.01;

/// Shots on each side of a shot whose light levels its dark weight takes the median of, so a
/// scene keeps one look across its cuts. The look advisor script keeps a copy.
pub const WEIGHT_NEIGHBOURS: usize = 3;

/// The L8 target display index of the 100-nit trim; its L2 trim targets [`TARGET_100_NITS`].
pub const TARGET_100_INDEX: u8 = 1;
/// The peak of the 100-nit target display.
pub const TARGET_100_NITS: u32 = 100;
/// The L8 target display index of the 600-nit trim; its L2 trim targets [`TARGET_600_NITS`].
pub const TARGET_600_INDEX: u8 = 27;
/// The peak of the 600-nit target display.
pub const TARGET_600_NITS: u32 = 600;

/// An L3 offset is a signed 12-bit field.
const L3_RANGE: std::ops::RangeInclusive<i32> = -2048..=2047;

/// One control of the look (gamma or saturation, in Dolby's metadata XML units), at the two ends
/// of the dark weight: `dark` applies at weight 1, `bright` at weight 0, linear between.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub bright: f64,
    pub dark: f64,
}

impl Control {
    /// The value at dark weight `weight`.
    pub fn at(self, weight: f64) -> f64 {
        self.dark * weight + self.bright * (1.0 - weight)
    }
}

/// The controls of one target display.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetLook {
    pub gamma: Control,
    pub saturation: Control,
}

/// The light levels between which the dark weight falls from 1 to 0:
/// `w = clamp((none_at - APL) / (none_at - full_at), 0, 1)`.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DarkWeight {
    pub full_at_nits: f64,
    pub none_at_nits: f64,
}

impl DarkWeight {
    /// The weight of a shot whose (median) light level is `apl_nits`.
    pub fn at(self, apl_nits: f64) -> f64 {
        ((self.none_at_nits - apl_nits) / (self.none_at_nits - self.full_at_nits)).clamp(0.0, 1.0)
    }
}

/// The controls of a graded look: the built-in `auto` or a look file.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct LookParams {
    pub dark_weight: DarkWeight,
    pub target_100: TargetLook,
    pub target_600: TargetLook,
}

impl LookParams {
    /// The default look `auto` (docs/LOOK.md "The default look"): the 600-nit target lifts gamma
    /// by 0.10 in dark shots and adds 0.04 to 0.06 saturation; the 100-nit target lifts gamma by
    /// 0.10 to 0.18 and adds 0.06 saturation.
    pub const AUTO: Self = Self {
        dark_weight: DarkWeight {
            full_at_nits: 6.0,
            none_at_nits: 30.0,
        },
        target_100: TargetLook {
            gamma: Control {
                bright: 0.10,
                dark: 0.18,
            },
            saturation: Control {
                bright: 0.06,
                dark: 0.06,
            },
        },
        target_600: TargetLook {
            gamma: Control {
                bright: 0.0,
                dark: 0.10,
            },
            saturation: Control {
                bright: 0.06,
                dark: 0.04,
            },
        },
    };
}

/// Where the controls of a graded look come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookSource {
    /// The built-in `auto`.
    Auto,
    /// A look file; the first 12 hex digits of the SHA-256 of its bytes.
    File { sha256: String },
}

/// A look that writes something.
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    /// L3 only, with the retail-like average (`--look l3`).
    L3,
    /// L3, then L8 and L2 from these controls (`--look auto` and a look file).
    Graded {
        params: LookParams,
        source: LookSource,
    },
}

impl Look {
    /// The built-in default look.
    pub fn auto() -> Self {
        Self::Graded {
            params: LookParams::AUTO,
            source: LookSource::Auto,
        }
    }

    /// Whether the look reads the shots' light levels (sidecar v9).
    pub fn needs_light(&self) -> bool {
        matches!(self, Self::Graded { .. })
    }

    /// The name the resume fingerprint and the record use: `l3`, `auto` or `file:<hash>`.
    pub fn name(&self) -> String {
        match self {
            Self::L3 => "l3".to_owned(),
            Self::Graded {
                source: LookSource::Auto,
                ..
            } => "auto".to_owned(),
            Self::Graded {
                source: LookSource::File { sha256 },
                ..
            } => format!("file:{sha256}"),
        }
    }
}

/// What the look needs of one scene of the settled sidecar: its measured L1 and the light level
/// of its middle frame (sidecar v9; `None` before v9). `scene_mean_nits` is only recorded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneInput {
    pub measured: L1,
    pub middle_light_nits: Option<f64>,
    pub scene_mean_nits: Option<f64>,
}

impl SceneInput {
    /// One input per scene of `sidecar`, in order. The middle frame is `(start + end) / 2` in
    /// measured frames, the index of `frames.luminance_nits`.
    pub fn from_sidecar(sidecar: &L1Sidecar) -> Vec<Self> {
        let light = sidecar
            .frames
            .as_ref()
            .map(|frames| frames.luminance_nits.as_slice())
            .unwrap_or_default();
        sidecar
            .scenes
            .iter()
            .map(|scene| Self {
                measured: L1::new(
                    scene.min_pq_12bit,
                    scene.avg_max_rgb_pq_12bit,
                    scene.max_pq_12bit,
                ),
                middle_light_nits: light.get(((scene.start + scene.end) / 2) as usize).copied(),
                scene_mean_nits: scene.mean_luminance_nits,
            })
            .collect()
    }
}

/// The plan of one shot.
#[derive(Debug, Clone, PartialEq)]
pub struct ShotPlan {
    /// The L1 the generator writes ([`L1::clamped`] with the CM v2.9 average floor, which mkvdovi
    /// selects for measured shots).
    pub written: L1,
    /// L3 offsets on min, avg and max, after the limit.
    pub l3: [i32; 3],
    /// Whether an offset was limited to -2048..2047.
    pub l3_limited: bool,
    /// The median light level the dark weight came from (graded looks only).
    pub apl_nits: Option<f64>,
    /// The dark weight (graded looks only).
    pub dark_weight: Option<f64>,
    /// The blocks for `extra.json`.
    pub trims: ShotTrims,
}

/// The average a shot's L1 + L3 reconstructs: `max(avg, 595 + 0.51 × avg)`, rounded half to even
/// as the experiment's planner rounded it.
pub fn avg_target(avg: u16) -> u16 {
    let mapped = (AVG_OFFSET + AVG_SLOPE * f64::from(avg)).round_ties_even();
    // 595 + 0.51 × 4095 is below 2684, so the cast is exact.
    avg.max(mapped as u16)
}

/// The L3 offsets that carry `measured` past the L1 the generator writes (`written`), with the
/// average at [`avg_target`], each limited to -2048..2047; true when one was limited.
pub fn l3_offsets(measured: L1, written: L1) -> ([i32; 3], bool) {
    let want = [
        i32::from(measured.min_pq),
        i32::from(avg_target(measured.avg_pq)),
        i32::from(measured.max_pq),
    ];
    let have = [
        i32::from(written.min_pq),
        i32::from(written.avg_pq),
        i32::from(written.max_pq),
    ];
    let mut limited = false;
    let offsets = std::array::from_fn(|k| {
        let offset = want[k] - have[k];
        let kept = offset.clamp(*L3_RANGE.start(), *L3_RANGE.end());
        limited |= kept != offset;
        kept
    });
    (offsets, limited)
}

/// The dark weight of every shot: the median of the logarithms of the light levels of the shot
/// and its [`WEIGHT_NEIGHBOURS`] neighbours on each side (fewer at the ends of the title; an even
/// count takes the mean of the two middle values), each at least [`APL_FLOOR_NITS`], then
/// [`DarkWeight::at`]. Returns the median light levels and the weights.
pub fn dark_weights(light_nits: &[f64], dark_weight: DarkWeight) -> Vec<(f64, f64)> {
    let logs: Vec<f64> = light_nits
        .iter()
        .map(|&nits| nits.max(APL_FLOOR_NITS).ln())
        .collect();
    (0..logs.len())
        .map(|index| {
            let lo = index.saturating_sub(WEIGHT_NEIGHBOURS);
            let hi = (index + WEIGHT_NEIGHBOURS + 1).min(logs.len());
            let mut window = logs[lo..hi].to_vec();
            window.sort_by(f64::total_cmp);
            let half = window.len() / 2;
            let median = if window.len() % 2 == 1 {
                window[half]
            } else {
                (window[half - 1] + window[half]) / 2.0
            };
            let apl = median.exp();
            (apl, dark_weight.at(apl))
        })
        .collect()
}

/// An L8 power code from a gamma control: `2048 + 2048 × (2 / (1 + gamma / 2) - 2)`, rounded half
/// to even.
pub fn gamma_code(gamma: f64) -> f64 {
    ((2.0 / (1.0 + gamma / 2.0) - 2.0) * 2048.0 + 2048.0).round_ties_even()
}

/// An L8 or L2 saturation code from a saturation control: `2048 + 2048 × value`, rounded half to
/// even.
pub fn unit_code(value: f64) -> f64 {
    (value * 2048.0 + 2048.0).round_ties_even()
}

/// A code within 0..=4095 as `u16`, or why not.
fn code(value: f64, what: &str) -> Result<u16, String> {
    if (0.0..=4095.0).contains(&value) {
        Ok(value as u16)
    } else {
        Err(format!("{what} code {value} is outside 0..4095"))
    }
}

/// The L8 trim of one target and the L2 trim of the same target's peak, at dark weight `weight`.
fn target_trims(
    look: &TargetLook,
    weight: f64,
    index: u8,
    peak_nits: u32,
) -> Result<(L8Trim, L2Trim), String> {
    let power = code(gamma_code(look.gamma.at(weight)), "L8 power")?;
    let saturation = code(unit_code(look.saturation.at(weight)), "saturation")?;
    let l8 = L8Trim {
        trim_power: power,
        trim_saturation_gain: saturation,
        ..L8Trim::neutral(index)
    };
    // `nits_to_pq_code` caps at 4095.
    let l2 = L2Trim {
        trim_saturation_gain: saturation,
        ..L2Trim::neutral(nits_to_pq_code(peak_nits) as u16)
    };
    Ok((l8, l2))
}

/// The plan of every scene for `look`. A graded look needs the middle-frame light of every scene
/// and refuses a scene without it.
pub fn plan(scenes: &[SceneInput], look: &Look) -> Result<Vec<ShotPlan>, String> {
    let weights = match look {
        Look::L3 => None,
        Look::Graded { params, .. } => {
            let light = scenes
                .iter()
                .enumerate()
                .map(|(index, scene)| {
                    scene
                        .middle_light_nits
                        .ok_or_else(|| format!("scene {index} has no light level"))
                })
                .collect::<Result<Vec<f64>, String>>()?;
            Some((params, dark_weights(&light, params.dark_weight)))
        }
    };
    scenes
        .iter()
        .enumerate()
        .map(|(index, scene)| {
            let written = scene.measured.clamped(CmVersion::V29);
            let (l3, l3_limited) = l3_offsets(scene.measured, written);
            let offsets = L3Offsets::from_signed(l3[0] as i16, l3[1] as i16, l3[2] as i16)
                .map_err(|error| error.to_string())?;
            let mut shot = ShotPlan {
                written,
                l3,
                l3_limited,
                apl_nits: None,
                dark_weight: None,
                trims: ShotTrims {
                    l3: Some(offsets),
                    ..ShotTrims::default()
                },
            };
            if let Some((params, weights)) = &weights {
                let (apl, weight) = weights[index];
                let (l8_100, l2_100) = target_trims(
                    &params.target_100,
                    weight,
                    TARGET_100_INDEX,
                    TARGET_100_NITS,
                )?;
                let (l8_600, l2_600) = target_trims(
                    &params.target_600,
                    weight,
                    TARGET_600_INDEX,
                    TARGET_600_NITS,
                )?;
                shot.apl_nits = Some(apl);
                shot.dark_weight = Some(weight);
                shot.trims.l8 = vec![l8_100, l8_600];
                shot.trims.l2 = vec![l2_100, l2_600];
            }
            Ok(shot)
        })
        .collect()
}

/// The L2 target codes a graded look writes, as `RpuParams::trim_context` computes the default
/// targets' codes.
pub fn graded_l2_codes() -> [u16; 2] {
    [
        nits_to_pq_code(TARGET_100_NITS) as u16,
        nits_to_pq_code(TARGET_600_NITS) as u16,
    ]
}

#[cfg(test)]
mod advisor_tests;
#[cfg(test)]
mod tests;
