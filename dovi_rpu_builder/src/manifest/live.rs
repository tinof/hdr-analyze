//! The live manifest (`docs/LIVE_MANIFEST.md`, ROADMAP P15.6): the playback manifest of a file
//! whose analysis still runs. A producer writes one [`LiveHeader`], then numbered [`LiveChunk`]s of
//! AU rows and final shots. A [`LiveManifest`] appends them to one growing table, and an
//! [`AuMatcher`](super::AuMatcher) made from it answers `Pending` for what no chunk says yet.
//!
//! A complete live manifest says what the [`PlaybackManifest`] of the same run says
//! ([`LiveManifest::matches_playback`]), apart from the light levels its header calls provisional.
//! What both have is read, checked and written by the same code.
//!
//! **Chunk rule.** Once a chunk is applied, the table holds every picture below its `covered_to`. A
//! picture's presentation index is the rank of its pts, so without this rule a B-frame of a later
//! chunk would move the index of a picture that is already in use.
//!
//! [`PlaybackManifest`]: super::PlaybackManifest

mod compare;
mod document;

use std::ops::Range;

pub use self::document::{
    LiveChunk, LiveHeader, LiveProducer, ProvisionalField, LIVE_CHUNK_FORMAT, LIVE_MANIFEST_FORMAT,
    LIVE_VERSION,
};
use super::json::{check_rising, fail};
use super::look::check_trims;
use super::parts::{check_composer, check_leading_skipped};
use super::table::{AuTable, Part};
use super::{Aus, Coverage, ManifestShot, NO_TRIMS};
use crate::builder::RpuBuilder;
use crate::composer::HlgComposer;
use crate::error::{Error, Result};
use crate::trims::ShotTrims;

/// A header with the chunks appended so far.
#[derive(Debug, Clone)]
pub struct LiveManifest {
    header: LiveHeader,
    builder: RpuBuilder,
    table: AuTable,
    /// Parallel to the table's shots with a look, else empty.
    trims: Vec<ShotTrims>,
    next_chunk: u64,
}

/// What [`LiveManifest::append`] added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Append {
    /// The decode indices of the new AU rows.
    pub aus: Range<u64>,
    /// The new shots, as indices into [`LiveManifest::shots`].
    pub shots: Range<usize>,
    /// The new [`LiveManifest::covered_to`].
    pub covered_to: u64,
    /// This was the last chunk.
    pub complete: bool,
}

impl LiveManifest {
    /// A live manifest without a chunk. Validates the header, whose fields are public.
    pub fn new(header: LiveHeader) -> Result<Self> {
        Ok(Self {
            builder: header.builder()?,
            header,
            table: AuTable::default(),
            trims: Vec::new(),
            next_chunk: 0,
        })
    }

    /// Adds the next chunk, or refuses it and stays exactly as it was. A chunk that is already held
    /// is [`Error::LiveChunkHeld`], which a caller that gets chunks twice can ignore: the first one
    /// stays, and the two are not compared. A chunk after a missing one is [`Error::LiveChunkGap`].
    /// Every other refusal is [`Error::Manifest`].
    ///
    /// The cost follows the chunk and the pictures held above the old `covered_to`, not the table.
    pub fn append(&mut self, chunk: &LiveChunk) -> Result<Append> {
        if chunk.lookup_key != self.header.source.lookup_key {
            return fail("the chunk's lookup_key is not the header's: it belongs to another file");
        }
        let (index, next) = (chunk.index, self.next_chunk);
        if index < next {
            return Err(Error::LiveChunkHeld { index, next });
        }
        if self.is_complete() {
            return fail(format!("chunk {index} comes after the last chunk"));
        }
        if index > next {
            return Err(Error::LiveChunkGap { index, next });
        }
        chunk.validate()?;
        let (rows, shots) = (self.table.len() as u64, self.shots().len());
        if chunk.start != rows {
            return fail(format!(
                "aus.start is {}, and the chunks so far hold {rows} AUs",
                chunk.start
            ));
        }
        self.check_look(chunk)?;
        if chunk.last {
            let pictures = self.table.aus().picture_count() + chunk.aus.picture_count();
            check_leading_skipped(self.header.leading_skipped, pictures)?;
        }
        self.table.append(Part {
            aus: &chunk.aus,
            shots: &chunk.shots,
            covered_to: chunk.covered_to,
            coverage: vec![Coverage {
                start: 0,
                end: chunk.covered_to,
                class: self.header.class,
            }],
            last: chunk.last,
        })?;
        self.trims.extend(chunk.trims.iter().flatten().cloned());
        self.next_chunk += 1;
        Ok(Append {
            aus: rows..self.table.len() as u64,
            shots: shots..self.shots().len(),
            covered_to: self.covered_to(),
            complete: self.is_complete(),
        })
    }

    /// Trims exactly when the header has a look, with the blocks of the manifest's first shot, that
    /// build.
    fn check_look(&self, chunk: &LiveChunk) -> Result<()> {
        match (&self.header.look, &chunk.trims) {
            (None, None) => Ok(()),
            (None, Some(_)) => fail("the chunk has a look, and the header has none"),
            (Some(_), None) => fail("the chunk has no look, and the header has one"),
            (Some(_), Some(trims)) => {
                let first = self.trims.first().or(trims.first());
                let shots = chunk.shots.iter().zip(trims);
                check_trims(first, self.trims.len(), shots, Some(&self.builder))
            }
        }
    }

    /// The next chunk of a producer: `shots` with their `trims` became final, and the last one ends
    /// at picture `covered_to`. `table` is the producer's own AU table from decode index 0, with at
    /// least every picture below `covered_to`; its rows beyond that change nothing, so chunks
    /// do not depend on how far a decoder had read. Append the chunk here before asking for the
    /// next one.
    ///
    /// The chunk holds the shortest run of the remaining rows after which the chunk rule holds: up
    /// to the highest decode index among the pictures below `covered_to`. The `last` chunk takes all
    /// remaining rows.
    pub fn cut_chunk(
        &self,
        table: &Aus,
        shots: Vec<ManifestShot>,
        covered_to: u64,
        trims: Option<Vec<ShotTrims>>,
        last: bool,
    ) -> Result<LiveChunk> {
        let start = self.table.len();
        let count = table.pts.len();
        if table.size.len() != count || count < start {
            return fail(format!(
                "the producer's table has {count} pts and {} sizes, and the chunks so far hold \
                 {start} AUs",
                table.size.len()
            ));
        }
        // The rows are found by binary search, which an unsorted list answers wrongly.
        let irap: Vec<u64> = table.irap_crc32.iter().map(|entry| entry.0).collect();
        check_rising(&table.non_picture, 0..count as u64, "aus.non_picture")?;
        check_rising(&irap, 0..count as u64, "aus.irap_crc32")?;
        let end = if last {
            count
        } else {
            self.shortest_end(table, covered_to)?
        };
        let chunk = LiveChunk {
            lookup_key: self.header.source.lookup_key.clone(),
            index: self.next_chunk,
            start: start as u64,
            aus: rows(table, start..end),
            shots,
            covered_to,
            trims,
            last,
        };
        chunk.validate()?;
        Ok(chunk)
    }

    /// One past the highest decode index among the pictures below `covered_to`, at least the rows
    /// already held.
    fn shortest_end(&self, table: &Aus, covered_to: u64) -> Result<usize> {
        let start = self.table.len();
        let mut pictures: Vec<(i64, usize)> = self.table.open().to_vec();
        pictures.extend(rows(table, start..table.pts.len()).pictures(start));
        let covered = covered_to.saturating_sub(self.covered_to());
        if covered > pictures.len() as u64 {
            return fail(format!(
                "covered_to is {covered_to}, and the producer's table has only {} pictures",
                self.covered_to() + pictures.len() as u64
            ));
        }
        let covered = covered as usize;
        if covered > 0 {
            // The pictures below `covered_to` first, in any order.
            pictures.select_nth_unstable(covered - 1);
        }
        let ends = pictures[..covered].iter().map(|(_, index)| index + 1);
        Ok(ends.max().unwrap_or(start).max(start))
    }

    pub fn header(&self) -> &LiveHeader {
        &self.header
    }

    /// The presentation index below which every picture is final: in the table and in a shot.
    pub fn covered_to(&self) -> u64 {
        self.table.covered_to()
    }

    /// The index of the chunk [`append`](Self::append) takes next.
    pub fn next_chunk(&self) -> u64 {
        self.next_chunk
    }

    /// Whether the last chunk is appended.
    pub fn is_complete(&self) -> bool {
        self.table.is_complete()
    }

    /// The final shots so far.
    pub fn shots(&self) -> &[ManifestShot] {
        self.table.shots()
    }

    /// As [`PlaybackManifest::shot_trims`]: the trims of shot `shot`, empty without a look, and
    /// `None` past the last final shot.
    ///
    /// [`PlaybackManifest::shot_trims`]: super::PlaybackManifest::shot_trims
    pub fn shot_trims(&self, shot: usize) -> Option<&ShotTrims> {
        match self.header.look {
            Some(_) => self.trims.get(shot),
            None => (shot < self.shots().len()).then_some(&NO_TRIMS),
        }
    }

    /// As [`PlaybackManifest::check_source`](super::PlaybackManifest::check_source).
    pub fn check_source(
        &self,
        size_bytes: u64,
        head_sha256: &str,
        tail_sha256: &str,
    ) -> Result<()> {
        let source = &self.header.source;
        source.check(size_bytes, head_sha256, tail_sha256)
    }

    /// As [`PlaybackManifest::check_track`](super::PlaybackManifest::check_track).
    pub fn check_track(
        &self,
        codec_private_sha256: &str,
        width: u32,
        height: u32,
        time_base: (i32, i32),
    ) -> Result<()> {
        let track = &self.header.track;
        track.check(codec_private_sha256, width, height, time_base)
    }

    /// As [`PlaybackManifest::check_composer`](super::PlaybackManifest::check_composer).
    pub fn check_composer(&self, expected: HlgComposer) -> Result<()> {
        check_composer(&self.header.rpu, expected)
    }

    pub(super) fn table(&self) -> &AuTable {
        &self.table
    }
}

/// The rows of `table` at these decode indices, which lie within its pts and sizes. Its two index
/// lists rise.
fn rows(table: &Aus, decode: Range<usize>) -> Aus {
    fn within<T: Clone>(sorted: &[T], range: &Range<usize>, index: fn(&T) -> u64) -> Vec<T> {
        let start = sorted.partition_point(|entry| index(entry) < range.start as u64);
        let end = sorted.partition_point(|entry| index(entry) < range.end as u64);
        sorted[start..end].to_vec()
    }
    Aus {
        pts: table.pts[decode.clone()].to_vec(),
        size: table.size[decode.clone()].to_vec(),
        non_picture: within(&table.non_picture, &decode, |&index| index),
        irap_crc32: within(&table.irap_crc32, &decode, |entry| entry.0),
    }
}

#[cfg(test)]
mod tests;
