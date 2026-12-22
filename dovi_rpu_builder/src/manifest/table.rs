//! [`AuTable`]: what an [`AuMatcher`] checks AUs against, with the presentation index of each
//! picture and the shots. A playback manifest fills it in one part and a live manifest in many,
//! both through [`AuTable::append`], so there is one ranking and one set of rules.
//!
//! [`AuMatcher`]: super::AuMatcher

use std::collections::HashMap;

use super::json::fail;
use super::{Aus, Coverage, ManifestShot, PlaybackManifest};
use crate::error::Result;

/// A packet's place in presentation order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The packet has no picture.
    NoPicture,
    /// The picture's presentation index, which no later part can change.
    At(u64),
    /// A picture at or above `covered_to`: a picture of a later part can still come before it.
    Open,
}

#[derive(Debug, Clone, Default)]
pub(super) struct AuTable {
    aus: Aus,
    index_by_pts: HashMap<i64, usize>,
    /// Per decode index.
    places: Vec<Place>,
    /// `(pts, decode index)` of the [`Place::Open`] pictures, by pts.
    open: Vec<(i64, usize)>,
    shots: Vec<ManifestShot>,
    coverage: Vec<Coverage>,
    covered_to: u64,
    /// The pts of the picture at `covered_to - 1`.
    covered_pts: Option<i64>,
    complete: bool,
}

/// What [`AuTable::append`] adds: rows and shots that follow the table's, with their absolute
/// indices, whose own rules ([`Aus::check_rows`], [`check_shots`]) hold.
///
/// [`check_shots`]: super::parts::check_shots
pub(super) struct Part<'a> {
    pub(super) aus: &'a Aus,
    pub(super) shots: &'a [ManifestShot],
    /// One past the last picture of the last shot.
    pub(super) covered_to: u64,
    /// The coverage of the whole table with this part.
    pub(super) coverage: Vec<Coverage>,
    /// Nothing follows this part.
    pub(super) last: bool,
}

impl AuTable {
    /// The complete table of a manifest that passed [`PlaybackManifest::validate`].
    pub(super) fn of_playback(manifest: &PlaybackManifest) -> Result<Self> {
        let mut table = Self::default();
        table.append(Part {
            aus: &manifest.aus,
            shots: &manifest.shots,
            covered_to: manifest.aus.picture_count(),
            coverage: manifest.coverage.clone(),
            last: true,
        })?;
        Ok(table)
    }

    /// Adds a part, or refuses it and stays as it was. Afterwards the table holds every picture
    /// below `covered_to`. The cost follows the part and the pictures the table held above its old
    /// `covered_to`, not the table.
    pub(super) fn append(&mut self, part: Part<'_>) -> Result<()> {
        let covered_from = self.covered_to;
        if let Some(shot) = part.shots.first().filter(|shot| shot.start != covered_from) {
            return fail(format!(
                "the first new shot starts at {}, not at {covered_from}, where the shots so far end",
                shot.start
            ));
        }
        if let Some(pts) = part.aus.pts.iter().find(|pts| self.find(**pts).is_some()) {
            return fail(format!("two AUs have pts {pts}"));
        }
        let added: Vec<(i64, usize)> = part.aus.pictures(self.len()).collect();
        if let Some(covered) = self.covered_pts {
            if let Some((pts, index)) = added.iter().find(|(pts, _)| *pts <= covered) {
                return fail(format!(
                    "AU {index} is a picture with pts {pts}, and the chunks before it covered every \
                     picture up to pts {covered}"
                ));
            }
        }
        let mut pictures = self.open.clone();
        pictures.extend(added);
        pictures.sort_unstable();
        let held = covered_from + pictures.len() as u64;
        if part.covered_to > held {
            return fail(format!(
                "covered_to is {}, and the table has only {held} pictures",
                part.covered_to
            ));
        }
        if part.last && part.covered_to < held {
            return fail(format!(
                "the last chunk covers {} of {held} pictures",
                part.covered_to
            ));
        }

        // Nothing is refused from here on.
        let rows = part.aus.pts.iter().enumerate();
        self.index_by_pts
            .extend(rows.map(|(row, &pts)| (pts, self.aus.pts.len() + row)));
        self.aus.pts.extend_from_slice(&part.aus.pts);
        self.aus.size.extend_from_slice(&part.aus.size);
        self.aus
            .non_picture
            .extend_from_slice(&part.aus.non_picture);
        self.aus.irap_crc32.extend_from_slice(&part.aus.irap_crc32);
        self.shots.extend_from_slice(part.shots);
        self.coverage = part.coverage;
        self.places.resize(self.aus.pts.len(), Place::NoPicture);
        for (position, &(pts, index)) in pictures.iter().enumerate() {
            let presentation = covered_from + position as u64;
            self.places[index] = if presentation < part.covered_to {
                self.covered_pts = Some(pts);
                Place::At(presentation)
            } else {
                Place::Open
            };
        }
        pictures.retain(|&(_, index)| self.places[index] == Place::Open);
        self.open = pictures;
        self.covered_to = part.covered_to;
        self.complete = part.last;
        Ok(())
    }

    /// The number of AUs.
    pub(super) fn len(&self) -> usize {
        self.aus.pts.len()
    }

    pub(super) fn aus(&self) -> &Aus {
        &self.aus
    }

    pub(super) fn shots(&self) -> &[ManifestShot] {
        &self.shots
    }

    pub(super) fn coverage(&self) -> &[Coverage] {
        &self.coverage
    }

    /// Every picture below this presentation index is in the table, with its final place.
    pub(super) fn covered_to(&self) -> u64 {
        self.covered_to
    }

    /// `(pts, decode index)` of the pictures at or above `covered_to`, by pts.
    pub(super) fn open(&self) -> &[(i64, usize)] {
        &self.open
    }

    /// No part follows.
    pub(super) fn is_complete(&self) -> bool {
        self.complete
    }

    /// The decode index of the AU with this pts.
    pub(super) fn find(&self, pts: i64) -> Option<usize> {
        self.index_by_pts.get(&pts).copied()
    }

    /// Whether every picture with this pts or an earlier one is in the table.
    pub(super) fn is_covered(&self, pts: i64) -> bool {
        self.covered_pts.is_some_and(|covered| pts <= covered)
    }

    pub(super) fn place(&self, index: usize) -> Place {
        self.places[index]
    }

    /// The CRC-32 of the AU at `index` when it is an IRAP picture.
    pub(super) fn irap_crc(&self, index: usize) -> Option<u32> {
        let entries = &self.aus.irap_crc32;
        let position = entries.binary_search_by_key(&(index as u64), |entry| entry.0);
        position.ok().map(|position| entries[position].1)
    }
}
