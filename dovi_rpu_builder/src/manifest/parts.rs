//! What the playback manifest and the live manifest share: the rules of their common objects, and
//! the writers of those objects. The readers are in the parent module.

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use super::json::{check_digest, check_rising, fail, str_at, u64_at};
use super::{Aus, ManifestShot, Source, Track};
use crate::composer::HlgComposer;
use crate::error::{Error, Result};
use crate::params::{Profile, RpuParams};

impl Aus {
    /// The rules within these rows, of which the first is the table's decode index `start`.
    pub(super) fn check_rows(&self, start: u64) -> Result<()> {
        if self.size.len() != self.pts.len() {
            return fail("aus.size and the pts differ in length");
        }
        let Some(end) = start.checked_add(self.pts.len() as u64) else {
            return fail("aus.start is out of range");
        };
        check_rising(&self.non_picture, start..end, "aus.non_picture")?;
        let irap: Vec<u64> = self.irap_crc32.iter().map(|entry| entry.0).collect();
        check_rising(&irap, start..end, "aus.irap_crc32")?;
        if let Some(index) = irap
            .iter()
            .find(|index| self.non_picture.binary_search(index).is_ok())
        {
            return fail(format!("aus.irap_crc32 names non-picture AU {index}"));
        }
        let mut seen = HashSet::with_capacity(self.pts.len());
        if let Some(pts) = self.pts.iter().find(|pts| !seen.insert(**pts)) {
            return fail(format!("two AUs have pts {pts}"));
        }
        Ok(())
    }

    /// `(pts, decode index)` of the pictures among these rows, of which the first is the table's
    /// decode index `start`.
    pub(super) fn pictures(&self, start: usize) -> impl Iterator<Item = (i64, usize)> + '_ {
        let rows = self.pts.iter().enumerate();
        rows.map(move |(row, &pts)| (pts, start + row))
            .filter(|(_, index)| self.non_picture.binary_search(&(*index as u64)).is_err())
    }
}

pub(super) fn parse_json(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|error| Error::Manifest(format!("not JSON: {error}")))
}

pub(super) fn check_format(
    root: &Map<String, Value>,
    path: &str,
    format: &str,
    version: u64,
) -> Result<()> {
    let found = str_at(root, "format", path)?;
    if found != format {
        return fail(format!("format '{found}' is not {format}"));
    }
    let found = u64_at(root, "version", path)?;
    if found != version {
        return fail(format!("version {found} is not {version}"));
    }
    Ok(())
}

pub(super) fn check_track_kind(container: &str, codec: &str) -> Result<()> {
    if (container, codec) != ("matroska", "hevc") {
        return fail(format!(
            "track is {container}/{codec}; version 1 covers matroska/hevc"
        ));
    }
    Ok(())
}

pub(super) fn check_source_and_track_digests(source: &Source, track: &Track) -> Result<()> {
    for (digest, path) in [
        (&source.head_sha256, "source.head_sha256"),
        (&source.tail_sha256, "source.tail_sha256"),
        (&source.lookup_key, "source.lookup_key"),
        (&track.codec_private_sha256, "track.codec_private_sha256"),
    ] {
        check_digest(digest, path)?;
    }
    Ok(())
}

pub(super) fn check_time_base(track: &Track) -> Result<()> {
    if track.time_base.0 <= 0 || track.time_base.1 <= 0 {
        return fail("track.time_base is not positive");
    }
    Ok(())
}

pub(super) fn check_leading_skipped(leading_skipped: u64, pictures: u64) -> Result<()> {
    if leading_skipped > pictures {
        return fail("leading_skipped is above the picture count");
    }
    Ok(())
}

/// Shots that cover the pictures `first..end`: the first starts at `first`, and each has L1 codes.
pub(super) fn check_shots(shots: &[ManifestShot], first: u64, end: u64) -> Result<()> {
    if shots.is_empty() {
        return fail("shots is empty");
    }
    if shots[0].start != first {
        return fail(format!("the first shot does not start at {first}"));
    }
    for (index, pair) in shots.windows(2).enumerate() {
        if pair[1].start <= pair[0].start {
            return fail(format!(
                "shot {} does not start after shot {index}",
                index + 1
            ));
        }
    }
    if let Some(last) = shots.last().filter(|shot| shot.start >= end) {
        return fail(format!(
            "a shot starts at {}, not below {end} pictures",
            last.start
        ));
    }
    if let Some(shot) = shots.iter().find(|shot| {
        let l1 = shot.l1;
        l1.min_pq > 4095 || l1.avg_pq > 4095 || l1.max_pq > 4095
    }) {
        return fail(format!("the shot at {} has an L1 above 4095", shot.start));
    }
    Ok(())
}

pub(super) fn check_composer(rpu: &RpuParams, expected: HlgComposer) -> Result<()> {
    match rpu.profile {
        Profile::P84 { composer } if composer == expected => Ok(()),
        Profile::P84 { composer } => fail(format!(
            "the manifest's composer is {composer:?}, the player writes {expected:?}"
        )),
        Profile::P81 { .. } => fail("the manifest is profile 8.1, not 8.4"),
    }
}

impl Source {
    /// The file the player opened: its size and both chunk digests.
    pub(super) fn check(
        &self,
        size_bytes: u64,
        head_sha256: &str,
        tail_sha256: &str,
    ) -> Result<()> {
        if size_bytes != self.size_bytes {
            return fail(format!(
                "source size {size_bytes} is not {}",
                self.size_bytes
            ));
        }
        if head_sha256 != self.head_sha256 || tail_sha256 != self.tail_sha256 {
            return fail("source chunk digests differ");
        }
        Ok(())
    }
}

impl Track {
    /// The track the player opened.
    pub(super) fn check(
        &self,
        codec_private_sha256: &str,
        width: u32,
        height: u32,
        time_base: (i32, i32),
    ) -> Result<()> {
        if codec_private_sha256 != self.codec_private_sha256 {
            return fail("the CodecPrivate digest differs");
        }
        if (width, height) != (self.width, self.height) {
            return fail(format!(
                "the track is {width}x{height}, the manifest {}x{}",
                self.width, self.height
            ));
        }
        if time_base != self.time_base {
            return fail(format!(
                "the time base is {}/{}, the manifest {}/{}",
                time_base.0, time_base.1, self.time_base.0, self.time_base.1
            ));
        }
        Ok(())
    }
}

pub(super) fn source_json(source: &Source) -> Value {
    json!({
        "file_name": source.file_name,
        "size_bytes": source.size_bytes,
        "head_sha256": source.head_sha256,
        "tail_sha256": source.tail_sha256,
        "lookup_key": source.lookup_key,
    })
}

pub(super) fn track_json(track: &Track) -> Value {
    json!({
        "container": track.container,
        "codec": track.codec,
        "width": track.width,
        "height": track.height,
        "codec_private_sha256": track.codec_private_sha256,
        "time_base": [track.time_base.0, track.time_base.1],
    })
}

/// `pts_first` is null when there is no row.
pub(super) fn aus_json(aus: &Aus) -> Value {
    let pts_delta: Vec<i64> = aus
        .pts
        .windows(2)
        .map(|pair| pair[1].wrapping_sub(pair[0]))
        .collect();
    json!({
        "count": aus.pts.len(),
        "pts_first": aus.pts.first(),
        "pts_delta": pts_delta,
        "size": aus.size,
        "non_picture": aus.non_picture,
        "irap_crc32": aus.irap_crc32.iter().map(|&(k, crc)| json!([k, crc])).collect::<Vec<_>>(),
    })
}

pub(super) fn shots_json(shots: &[ManifestShot]) -> Value {
    json!({
        "start": shots.iter().map(|shot| shot.start).collect::<Vec<_>>(),
        "min": shots.iter().map(|shot| shot.l1.min_pq).collect::<Vec<_>>(),
        "avg": shots.iter().map(|shot| shot.l1.avg_pq).collect::<Vec<_>>(),
        "max": shots.iter().map(|shot| shot.l1.max_pq).collect::<Vec<_>>(),
    })
}
