//! The look of a playback manifest (`docs/PLAYBACK_MANIFEST.md` "Look", ROADMAP WS4.8): the
//! per-shot L3, L8 and L2 trims of mkvdovi's `--look`, so a player writes the RPUs of a conversion
//! with that look. Optional within version 1: a manifest without trims has no `look` key and is
//! written exactly as before the key existed, and a reader that predates the key ignores it and
//! writes L1 only.
//!
//! The JSON holds parallel columns with one entry per shot, so every shot carries the same blocks:
//! an L3 on every shot or on none, and the same L8 target displays and L2 targets in the same
//! order. A column cannot say that a shot lacks a block, and an absent block gives other RPU bytes
//! than a neutral one, so [`ManifestLook::validate`] refuses shots that differ. Unlike the rest of
//! version 1, unknown keys inside `look` are refused: a reader that skipped a trim field would
//! write an RPU other than the producer's.

use serde_json::{json, Map, Value};

use super::json::{array_at, fail, field, ints, object, only_keys, str_at, uint_at};
use super::{L1Policy, ManifestShot, PlaybackManifest};
use crate::builder::RpuBuilder;
use crate::error::{Error, Result};
use crate::params::{CmVersion, RpuParams};
use crate::trims::{L2Trim, L3Offsets, L8Trim, ShotTrims};

/// The columns of an L8 or L2 target, in the order of the trim's fields.
const TRIM_FIELDS: [&str; 6] = [
    "slope",
    "offset",
    "power",
    "chroma_weight",
    "saturation_gain",
    "ms_weight",
];

/// The columns of the L3: signed offsets in PQ codes.
const L3_FIELDS: [&str; 3] = ["min", "avg", "max"];

/// The code of a zero L3 offset.
const L3_ZERO: i32 = 2048;

/// The look a manifest carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestLook {
    /// The look's name as mkvdovi gives it (`auto`, `l3`, or `file:` and the first 12 hex digits
    /// of the look file's SHA-256), for the player's log. No RPU depends on it.
    pub name: String,
    /// The trims of each shot, parallel to [`PlaybackManifest::shots`]: what
    /// [`RpuBuilder::shot_with_trims`] takes with the shot's L1.
    pub shots: Vec<ShotTrims>,
}

/// The blocks a shot's trims carry: whether there is an L3, the L8 target display indices and
/// the L2 targets, in order.
#[derive(Debug, PartialEq, Eq)]
struct Layout {
    l3: bool,
    l8: Vec<u8>,
    l2: Vec<u16>,
}

impl Layout {
    fn of(trims: &ShotTrims) -> Self {
        Self {
            l3: trims.l3.is_some(),
            l8: trims
                .l8
                .iter()
                .map(|trim| trim.target_display_index)
                .collect(),
            l2: trims.l2.iter().map(|trim| trim.target_max_pq).collect(),
        }
    }

    fn is_empty(&self) -> bool {
        !self.l3 && self.l8.is_empty() && self.l2.is_empty()
    }
}

impl ManifestLook {
    /// The look's rules within `manifest`, whose `rpu` gave `builder`, after the shots passed
    /// theirs: one entry per shot and a name; measured L1 (`l1_policy` `measured`) and a CM v4.0
    /// RPU, as mkvdovi writes a look; trims on every shot, all with the same blocks; and every
    /// shot builds with [`RpuBuilder::shot_with_trims`], so a parsed manifest builds every shot.
    pub(super) fn validate(&self, manifest: &PlaybackManifest, builder: &RpuBuilder) -> Result<()> {
        if self.shots.len() != manifest.shots.len() {
            return fail(format!(
                "the look has {} shots, the manifest {}",
                self.shots.len(),
                manifest.shots.len()
            ));
        }
        check_look(&self.name, manifest.l1_policy, &manifest.rpu)?;
        let shots = manifest.shots.iter().zip(&self.shots);
        check_trims(self.shots.first(), 0, shots, Some(builder))
    }

    /// The `look` object. Only for a look that passed [`validate`](Self::validate).
    pub(super) fn to_json(&self) -> Value {
        json!({ "name": self.name, "shots": trims_json(&self.shots) })
    }

    /// Reads a `look` object for `shot_count` shots. Every column must have one entry per shot.
    pub(super) fn read(value: &Value, shot_count: usize) -> Result<Self> {
        let map = object(value, "look")?;
        only_keys(map, &["name", "shots"], "look")?;
        let name = str_at(map, "name", "look")?.to_owned();
        let shots = read_trims(field(map, "shots", "look")?, "look.shots", shot_count)?;
        Ok(Self { name, shots })
    }
}

/// The rules of a look's name and of the manifest that carries it.
pub(super) fn check_look(name: &str, l1_policy: L1Policy, rpu: &RpuParams) -> Result<()> {
    if name.is_empty() {
        return fail("look.name is empty");
    }
    if l1_policy == L1Policy::RpuBin {
        return fail("a look needs l1_policy measured; an imported RPU.bin carries none");
    }
    if rpu.cm_version() == CmVersion::V29 {
        return fail("a look needs a CM v4.0 rpu, and this one is CM v2.9");
    }
    Ok(())
}

/// The rules of the trims of consecutive `shots`, the first of which is shot `offset` of its
/// manifest: each carries the blocks of `first`, the trims of the manifest's shot 0, and builds
/// with `builder` when there is one.
pub(super) fn check_trims<'a>(
    first: Option<&ShotTrims>,
    offset: usize,
    shots: impl Iterator<Item = (&'a ManifestShot, &'a ShotTrims)>,
    builder: Option<&RpuBuilder>,
) -> Result<()> {
    let layout = first.map(Layout::of);
    if layout.as_ref().is_none_or(Layout::is_empty) {
        return fail("the look has no trims; a manifest without trims has no look");
    }
    for (position, (shot, trims)) in shots.enumerate() {
        let index = offset + position;
        if Some(Layout::of(trims)) != layout {
            return fail(format!(
                "look shot {index} carries other blocks than shot 0; every shot of a look \
                 carries the same L3, L8 targets and L2 targets"
            ));
        }
        if let Some(builder) = builder {
            builder.shot_with_trims(shot.l1, trims).map_err(|error| {
                Error::Manifest(format!("look shot {index} cannot be built: {error}"))
            })?;
        }
    }
    Ok(())
}

/// The columns of the trims of consecutive shots, which all have the first one's blocks
/// ([`check_trims`]).
pub(super) fn trims_json(shots: &[ShotTrims]) -> Value {
    let Some(first) = shots.first() else {
        return json!({ "l3": null, "l8": [], "l2": [] });
    };
    let l3 = first.l3.map(|_| {
        let column = |offset: fn(&L3Offsets) -> u16| -> Vec<i32> {
            shots
                .iter()
                .map(|trims| trims.l3.map_or(0, |l3| i32::from(offset(&l3)) - L3_ZERO))
                .collect()
        };
        json!({
            "min": column(|l3| l3.min_pq_offset),
            "avg": column(|l3| l3.avg_pq_offset),
            "max": column(|l3| l3.max_pq_offset),
        })
    });
    let l8: Vec<Value> = first
        .l8
        .iter()
        .enumerate()
        .map(|(position, target)| {
            let rows = shots.iter().map(|trims| l8_fields(&trims.l8[position]));
            columns(
                rows,
                "target_display_index",
                target.target_display_index.into(),
            )
        })
        .collect();
    let l2: Vec<Value> = first
        .l2
        .iter()
        .enumerate()
        .map(|(position, target)| {
            let rows = shots.iter().map(|trims| l2_fields(&trims.l2[position]));
            columns(rows, "target_max_pq", target.target_max_pq.into())
        })
        .collect();
    json!({ "l3": l3, "l8": l8, "l2": l2 })
}

/// Reads the trim columns at `path` for `shot_count` shots. Every column must have one entry per
/// shot.
pub(super) fn read_trims(value: &Value, path: &str, shot_count: usize) -> Result<Vec<ShotTrims>> {
    let columns = object(value, path)?;
    only_keys(columns, &["l3", "l8", "l2"], path)?;
    let mut shots = vec![ShotTrims::default(); shot_count];
    match field(columns, "l3", path)? {
        Value::Null => {}
        value => {
            let path = format!("{path}.l3");
            let l3 = object(value, &path)?;
            only_keys(l3, &L3_FIELDS, &path)?;
            let [min, avg, max] = L3_FIELDS.map(|key| column::<i16>(l3, key, &path, shot_count));
            let (min, avg, max) = (min?, avg?, max?);
            for (index, trims) in shots.iter_mut().enumerate() {
                let offsets = L3Offsets::from_signed(min[index], avg[index], max[index])
                    .map_err(|error| Error::Manifest(format!("{path}, shot {index}: {error}")))?;
                trims.l3 = Some(offsets);
            }
        }
    }
    for (position, entry) in array_at(columns, "l8", path)?.iter().enumerate() {
        let path = format!("{path}.l8[{position}]");
        let map = object(entry, &path)?;
        let target_display_index = uint_at(map, "target_display_index", &path)?;
        let (rows, ms_weight) = target_rows::<u16>(map, "target_display_index", &path, shot_count)?;
        for ((trims, row), ms_weight) in shots.iter_mut().zip(rows).zip(ms_weight) {
            trims.l8.push(L8Trim {
                target_display_index,
                trim_slope: row[0],
                trim_offset: row[1],
                trim_power: row[2],
                trim_chroma_weight: row[3],
                trim_saturation_gain: row[4],
                ms_weight,
            });
        }
    }
    for (position, entry) in array_at(columns, "l2", path)?.iter().enumerate() {
        let path = format!("{path}.l2[{position}]");
        let map = object(entry, &path)?;
        let target_max_pq = uint_at(map, "target_max_pq", &path)?;
        // An L2 `ms_weight` may be -1.
        let (rows, ms_weight) = target_rows::<i16>(map, "target_max_pq", &path, shot_count)?;
        for ((trims, row), ms_weight) in shots.iter_mut().zip(rows).zip(ms_weight) {
            trims.l2.push(L2Trim {
                target_max_pq,
                trim_slope: row[0],
                trim_offset: row[1],
                trim_power: row[2],
                trim_chroma_weight: row[3],
                trim_saturation_gain: row[4],
                ms_weight,
            });
        }
    }
    Ok(shots)
}

/// An L8 trim's fields in the order of [`TRIM_FIELDS`].
fn l8_fields(trim: &L8Trim) -> [i64; 6] {
    [
        trim.trim_slope,
        trim.trim_offset,
        trim.trim_power,
        trim.trim_chroma_weight,
        trim.trim_saturation_gain,
        trim.ms_weight,
    ]
    .map(i64::from)
}

/// An L2 trim's fields in the order of [`TRIM_FIELDS`].
fn l2_fields(trim: &L2Trim) -> [i64; 6] {
    [
        i64::from(trim.trim_slope),
        i64::from(trim.trim_offset),
        i64::from(trim.trim_power),
        i64::from(trim.trim_chroma_weight),
        i64::from(trim.trim_saturation_gain),
        i64::from(trim.ms_weight),
    ]
}

/// One target's object: its key, then a column per trim field from each shot's fields.
fn columns(rows: impl Iterator<Item = [i64; 6]>, key: &str, target: Value) -> Value {
    let rows: Vec<[i64; 6]> = rows.collect();
    let mut map: Map<String, Value> = TRIM_FIELDS
        .iter()
        .enumerate()
        .map(|(field, name)| {
            let column: Vec<i64> = rows.iter().map(|row| row[field]).collect();
            ((*name).to_owned(), json!(column))
        })
        .collect();
    map.insert(key.to_owned(), target);
    Value::Object(map)
}

/// The column `key` of `map`: one integer per shot, each fitting `T`.
fn column<T: TryFrom<i64>>(
    map: &Map<String, Value>,
    key: &str,
    path: &str,
    shot_count: usize,
) -> Result<Vec<T>> {
    let values = array_at(map, key, path)?;
    if values.len() != shot_count {
        return fail(format!(
            "{path}.{key} has {} entries for {shot_count} shots",
            values.len()
        ));
    }
    ints(values, &format!("{path}.{key}"))
}

/// One target's trim columns as rows per shot: the first five fields as `u16`, and `ms_weight` as
/// `M`. Refuses a key other than `target_key` and the trim fields.
fn target_rows<M: TryFrom<i64>>(
    map: &Map<String, Value>,
    target_key: &str,
    path: &str,
    shot_count: usize,
) -> Result<(Vec<[u16; 5]>, Vec<M>)> {
    let known: Vec<&str> = std::iter::once(target_key).chain(TRIM_FIELDS).collect();
    only_keys(map, &known, path)?;
    let mut fields = Vec::with_capacity(5);
    for key in &TRIM_FIELDS[..5] {
        fields.push(column::<u16>(map, key, path, shot_count)?);
    }
    let rows = (0..shot_count)
        .map(|shot| std::array::from_fn(|field| fields[field][shot]))
        .collect();
    Ok((rows, column::<M>(map, TRIM_FIELDS[5], path, shot_count)?))
}

#[cfg(test)]
mod tests;
