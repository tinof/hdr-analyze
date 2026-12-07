//! Per-shot trims: L3 (offsets on L1), L8 (CM v4.0 trims per target display index) and L2 (CM v2.9
//! trims per target peak), as the raw 12-bit codes the RPU and `extra.json` carry. One conversion
//! for both front ends: [`ShotTrims::blocks`] checks a shot's trims once and returns the blocks
//! that [`RpuParams::extra_json`] serialises and [`RpuBuilder::shot_with_trims`] applies, so the
//! two cannot drift apart.
//!
//! Out-of-range trims are refused, never clamped: `dovi_tool generate` refuses them too (unlike
//! L1, which it clamps).
//!
//! [`RpuParams::extra_json`]: crate::RpuParams::extra_json
//! [`RpuBuilder::shot_with_trims`]: crate::RpuBuilder::shot_with_trims

use dolby_vision::rpu::extension_metadata::blocks::level10::PRESET_TARGET_DISPLAYS;
use dolby_vision::rpu::extension_metadata::blocks::{
    ExtMetadataBlock, ExtMetadataBlockLevel2, ExtMetadataBlockLevel3, ExtMetadataBlockLevel8,
};
use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::params::{writable, CmVersion, MAX_TRIM_TARGETS};

/// The code of a neutral trim field and of a zero L3 offset.
const NEUTRAL: u16 = 2048;

/// The L8 length this crate writes: the fields up to `ms_weight`, without mid contrast, clip
/// trim or the vector fields. The `dolby_vision` crate panics on a length it does not know.
const L8_LENGTH: u64 = 10;

/// The most L8 blocks an RPU carries (`CmV40DmData::validate`).
pub const MAX_L8_TRIMS: usize = 5;

/// Whether an L8 `target_display_index` names a preset display, one that needs no L10 block:
/// the `dolby_vision` crate's preset list (`PRESET_TARGET_DISPLAYS`, the indices an L10 block may
/// not take) and 24 and 25, which `ExtMetadataBlockLevel8::trim_target_nits` maps to 300 nits
/// (owner decision 2026-11-15). This crate writes no L10, so an L8 trim must name one of these;
/// mkvdovi's `--verify` applies the same rule to every RPU it checks.
pub fn is_preset_target_display(target_display_index: u8) -> bool {
    PRESET_TARGET_DISPLAYS.contains(&target_display_index)
        || matches!(target_display_index, 24 | 25)
}

/// L3: offsets on the shot's L1 minimum, average and maximum, as 12-bit codes where 2048 is no
/// offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct L3Offsets {
    pub min_pq_offset: u16,
    pub avg_pq_offset: u16,
    pub max_pq_offset: u16,
}

impl L3Offsets {
    /// No offset on any of the three.
    pub const NEUTRAL: Self = Self {
        min_pq_offset: NEUTRAL,
        avg_pq_offset: NEUTRAL,
        max_pq_offset: NEUTRAL,
    };

    /// Offsets in PQ codes, -2048..=2047 each, as their 12-bit codes. Refuses a value outside
    /// that range as `Error::OutOfRange`.
    pub fn from_signed(min: i16, avg: i16, max: i16) -> Result<Self> {
        let code = |name: &str, offset: i16| {
            u16::try_from(i32::from(offset) + i32::from(NEUTRAL))
                .ok()
                .filter(|&code| code <= 4095)
                .ok_or_else(|| {
                    Error::OutOfRange(format!("L3 {name} offset {offset}: needs -2048..=2047"))
                })
        };
        Ok(Self {
            min_pq_offset: code("min", min)?,
            avg_pq_offset: code("avg", avg)?,
            max_pq_offset: code("max", max)?,
        })
    }
}

/// L8: a CM v4.0 trim for one target display (`target_display_index`, as in Dolby's metadata
/// XML; a preset display, [`is_preset_target_display`]). Written with length 10: mid contrast
/// and clip trim are not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct L8Trim {
    pub target_display_index: u8,
    pub trim_slope: u16,
    pub trim_offset: u16,
    pub trim_power: u16,
    pub trim_chroma_weight: u16,
    pub trim_saturation_gain: u16,
    pub ms_weight: u16,
}

impl L8Trim {
    /// A trim for `target_display_index` with every field neutral.
    pub fn neutral(target_display_index: u8) -> Self {
        Self {
            target_display_index,
            trim_slope: NEUTRAL,
            trim_offset: NEUTRAL,
            trim_power: NEUTRAL,
            trim_chroma_weight: NEUTRAL,
            trim_saturation_gain: NEUTRAL,
            ms_weight: NEUTRAL,
        }
    }
}

/// L2: a CM v2.9 trim for one target peak (`target_max_pq`, a 12-bit PQ code). It replaces a
/// default L2 of the same target and adds a block for a new one. `ms_weight` may be -1, as the
/// `dolby_vision` crate allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct L2Trim {
    pub target_max_pq: u16,
    pub trim_slope: u16,
    pub trim_offset: u16,
    pub trim_power: u16,
    pub trim_chroma_weight: u16,
    pub trim_saturation_gain: u16,
    pub ms_weight: i16,
}

impl L2Trim {
    /// A trim for `target_max_pq` with every field neutral.
    pub fn neutral(target_max_pq: u16) -> Self {
        Self {
            target_max_pq,
            trim_slope: NEUTRAL,
            trim_offset: NEUTRAL,
            trim_power: NEUTRAL,
            trim_chroma_weight: NEUTRAL,
            trim_saturation_gain: NEUTRAL,
            ms_weight: NEUTRAL as i16,
        }
    }
}

/// The trims of one shot. Empty (the default) writes exactly what a shot without trims always
/// wrote. `l3` is an `Option` because a neutral L3 gives the same RPU but a different
/// `extra.json`. L3 and L8 need CM v4.0; L2 works under both CM versions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShotTrims {
    pub l3: Option<L3Offsets>,
    pub l8: Vec<L8Trim>,
    pub l2: Vec<L2Trim>,
}

impl ShotTrims {
    /// No trims at all.
    pub fn is_empty(&self) -> bool {
        self.l3.is_none() && self.l8.is_empty() && self.l2.is_empty()
    }

    /// The checked blocks: L2 in the caller's order, L3, then L8 in the caller's order (the
    /// `dolby_vision` crate sorts them on insertion, so the order does not change the RPU).
    /// Refuses L3 or L8 under CM v2.9 as `Error::BlockLevel`, and as `Error::OutOfRange` two L2
    /// for one target or two L8 for one index (the crate would keep the last one silently), an L8
    /// for a target display that is not a preset (no L10 defines it), a value the RPU writer
    /// would refuse, more than [`MAX_TRIM_TARGETS`] distinct L2 targets
    /// together with the defaults, and more than [`MAX_L8_TRIMS`] L8.
    pub(crate) fn blocks(&self, context: &TrimContext) -> Result<Vec<TrimBlock>> {
        if self.is_empty() {
            return Ok(Vec::new());
        }
        if context.cm_version == CmVersion::V29 && (self.l3.is_some() || !self.l8.is_empty()) {
            return Err(Error::BlockLevel(
                "L3 and L8 trims need a CM v4.0 RPU".to_string(),
            ));
        }
        let l2_targets = distinct(self.l2.iter().map(|trim| trim.target_max_pq), "L2 target")?;
        distinct(
            self.l8
                .iter()
                .map(|trim| u16::from(trim.target_display_index)),
            "L8 target display index",
        )?;
        if let Some(trim) = self
            .l8
            .iter()
            .find(|trim| !is_preset_target_display(trim.target_display_index))
        {
            return Err(Error::OutOfRange(format!(
                "L8 target display index {}: not a preset display, and no L10 defines it",
                trim.target_display_index
            )));
        }
        let blocks: Vec<TrimBlock> = self
            .l2
            .iter()
            .copied()
            .map(TrimBlock::L2)
            .chain(self.l3.map(TrimBlock::L3))
            .chain(self.l8.iter().copied().map(TrimBlock::L8))
            .collect();
        for block in &blocks {
            block.validate()?;
        }
        let mut targets = context.default_l2_codes.clone();
        targets.extend(l2_targets);
        targets.sort_unstable();
        targets.dedup();
        if targets.len() > MAX_TRIM_TARGETS {
            return Err(Error::OutOfRange(format!(
                "{} L2 targets with the defaults, at most {MAX_TRIM_TARGETS}",
                targets.len()
            )));
        }
        if self.l8.len() > MAX_L8_TRIMS {
            return Err(Error::OutOfRange(format!(
                "{} L8 trims, at most {MAX_L8_TRIMS}",
                self.l8.len()
            )));
        }
        Ok(blocks)
    }
}

/// `values` sorted, or `Error::OutOfRange` when one repeats.
fn distinct(values: impl Iterator<Item = u16>, what: &str) -> Result<Vec<u16>> {
    let mut sorted: Vec<u16> = values.collect();
    sorted.sort_unstable();
    if let Some(pair) = sorted.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(Error::OutOfRange(format!(
            "{what} {} appears twice in one shot",
            pair[0]
        )));
    }
    Ok(sorted)
}

/// What [`ShotTrims::blocks`] needs to know about the RPU: its CM version and the L2 targets its
/// default blocks already carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrimContext {
    pub(crate) cm_version: CmVersion,
    /// Sorted and distinct.
    pub(crate) default_l2_codes: Vec<u16>,
}

/// One checked trim block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrimBlock {
    L2(L2Trim),
    L3(L3Offsets),
    L8(L8Trim),
}

impl TrimBlock {
    /// The block as `dovi_tool generate` reads it from a shot's `metadata_blocks`.
    pub(crate) fn json(&self) -> Value {
        match *self {
            TrimBlock::L2(trim) => json!({
                "Level2": {
                    "target_max_pq": trim.target_max_pq,
                    "trim_slope": trim.trim_slope,
                    "trim_offset": trim.trim_offset,
                    "trim_power": trim.trim_power,
                    "trim_chroma_weight": trim.trim_chroma_weight,
                    "trim_saturation_gain": trim.trim_saturation_gain,
                    "ms_weight": trim.ms_weight
                }
            }),
            TrimBlock::L3(offsets) => json!({
                "Level3": {
                    "min_pq_offset": offsets.min_pq_offset,
                    "max_pq_offset": offsets.max_pq_offset,
                    "avg_pq_offset": offsets.avg_pq_offset
                }
            }),
            TrimBlock::L8(trim) => json!({
                "Level8": {
                    "length": L8_LENGTH,
                    "target_display_index": trim.target_display_index,
                    "trim_slope": trim.trim_slope,
                    "trim_offset": trim.trim_offset,
                    "trim_power": trim.trim_power,
                    "trim_chroma_weight": trim.trim_chroma_weight,
                    "trim_saturation_gain": trim.trim_saturation_gain,
                    "ms_weight": trim.ms_weight
                }
            }),
        }
    }

    /// The block as the `dolby_vision` crate stores it.
    pub(crate) fn to_block(self) -> ExtMetadataBlock {
        match self {
            TrimBlock::L2(trim) => ExtMetadataBlock::Level2(trim.block()),
            TrimBlock::L3(offsets) => ExtMetadataBlock::Level3(offsets.block()),
            TrimBlock::L8(trim) => ExtMetadataBlock::Level8(trim.block()),
        }
    }

    /// The writer's own check of the block (`validate`, run on every write), as
    /// `Error::OutOfRange`.
    fn validate(&self) -> Result<()> {
        match self {
            TrimBlock::L2(trim) => writable(
                &format!("L2 target {}", trim.target_max_pq),
                trim.block().validate(),
            ),
            TrimBlock::L3(offsets) => writable("L3", offsets.block().validate()),
            TrimBlock::L8(trim) => writable(
                &format!("L8 target display index {}", trim.target_display_index),
                trim.block().validate(),
            ),
        }
    }
}

impl L2Trim {
    fn block(&self) -> ExtMetadataBlockLevel2 {
        ExtMetadataBlockLevel2 {
            target_max_pq: self.target_max_pq,
            trim_slope: self.trim_slope,
            trim_offset: self.trim_offset,
            trim_power: self.trim_power,
            trim_chroma_weight: self.trim_chroma_weight,
            trim_saturation_gain: self.trim_saturation_gain,
            ms_weight: self.ms_weight,
        }
    }
}

impl L3Offsets {
    fn block(&self) -> ExtMetadataBlockLevel3 {
        ExtMetadataBlockLevel3 {
            min_pq_offset: self.min_pq_offset,
            max_pq_offset: self.max_pq_offset,
            avg_pq_offset: self.avg_pq_offset,
        }
    }
}

impl L8Trim {
    fn block(&self) -> ExtMetadataBlockLevel8 {
        ExtMetadataBlockLevel8 {
            length: L8_LENGTH,
            target_display_index: self.target_display_index,
            trim_slope: self.trim_slope,
            trim_offset: self.trim_offset,
            trim_power: self.trim_power,
            trim_chroma_weight: self.trim_chroma_weight,
            trim_saturation_gain: self.trim_saturation_gain,
            ms_weight: self.ms_weight,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests;
