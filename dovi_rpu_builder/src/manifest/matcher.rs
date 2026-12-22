//! [`AuMatcher`]: checks each AU a player reads against the manifest's AU table and says which L1
//! it carries. The player feeds AUs in decode order, as its extractor reads them, and calls
//! [`AuMatcher::reset`] at every seek or flush.
//!
//! - After a start or reset the matcher waits for an IRAP picture: AUs before it get
//!   [`AuVerdict::Fallback`] (Media3 drops them after a seek anyway), but their pts and size are
//!   still checked. The first IRAP must match by
//!   pts, size and CRC-32; from there every AU must be the table's next one.
//! - A picture whose presentation index lies in a coverage range gets the L1 of its shot, with
//!   `scene_refresh` on the shot's first picture only (mkvdovi parity). Other pictures and
//!   non-picture packets get the fallback, and are still checked.
//! - Any mismatch rejects the manifest for the rest of the playback; the rejection is sticky
//!   across resets.
//!
//! A matcher made from a [`LiveManifest`] owns it and takes its chunks
//! ([`AuMatcher::append`]). What the chunks do not say yet is [`AuVerdict::Pending`]: an AU past the
//! table, or a picture whose shot is not final. It changes nothing in the matcher, so the player can
//! ask again for the same AU after a chunk, or go on without it ([`AuMatcher::skip_pending`]).

use super::crc32::crc32;
use super::json::fail;
use super::live::{Append, LiveChunk, LiveManifest};
use super::table::{AuTable, Place};
use super::{PlaybackManifest, QualityClass};
use crate::builder::L1;
use crate::error::Result;

/// Why the matcher rejected the manifest. [`code`](Self::code) is stable across releases, for
/// callers across FFI; a new reason takes the next number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    /// The AU's pts is not in the table.
    UnknownPts,
    /// The AU's size differs from the table's.
    Size,
    /// The IRAP picture's CRC-32 differs from the table's.
    Crc,
    /// A continuous read reached an AU that is not the table's next one.
    Order,
    /// The AU came from a laced block, which the table does not describe.
    Laced,
    /// A continuous read went past the table's last AU.
    PastEnd,
}

impl RejectReason {
    pub fn code(self) -> i32 {
        match self {
            RejectReason::UnknownPts => 1,
            RejectReason::Size => 2,
            RejectReason::Crc => 3,
            RejectReason::Order => 4,
            RejectReason::Laced => 5,
            RejectReason::PastEnd => 6,
        }
    }
}

/// What the table says about an AU's pts.
enum Found {
    /// The AU's decode index.
    Row(usize),
    /// Nothing yet: a later chunk can name it.
    Later,
    /// No picture of this title has it; a packet without a picture may.
    NoPicture,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    pub reason: RejectReason,
    /// The table's decode index the AU was checked against, when there is one.
    pub decode_index: Option<u64>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuVerdict {
    /// Write this L1 into the AU's RPU.
    Inject {
        l1: L1,
        scene_refresh: bool,
        /// Index into the manifest's shots; [`PlaybackManifest::shot_trims`] or
        /// [`LiveManifest::shot_trims`] gives its trims.
        shot: usize,
        class: QualityClass,
    },
    /// Use the player's own RPU: waiting for an IRAP, a non-picture packet, or not covered.
    Fallback,
    /// The live manifest has no answer for this AU yet: ask again for the same AU after
    /// [`AuMatcher::append`], or call [`AuMatcher::skip_pending`] and use the player's own RPU. Never
    /// returned for a [`PlaybackManifest`] or a complete [`LiveManifest`].
    Pending,
    /// The manifest does not describe this stream.
    Rejected(Rejection),
}

#[derive(Debug, Clone)]
enum State {
    AwaitingIrap,
    Continuous { next: usize },
    Rejected(Rejection),
}

/// Where the matcher's table lives. A live one stays inside its manifest, which alone can extend
/// it, so table, shots and trims cannot drift apart.
#[derive(Debug, Clone)]
enum Tables {
    Finished(AuTable),
    Live(Box<LiveManifest>),
}

#[derive(Debug, Clone)]
pub struct AuMatcher {
    tables: Tables,
    state: State,
}

impl AuMatcher {
    /// Validates the manifest first ([`PlaybackManifest::validate`]): its fields are public, so a
    /// manifest built by hand reaches here without the parser's checks.
    pub fn new(manifest: &PlaybackManifest) -> Result<Self> {
        manifest.validate()?;
        Ok(Self {
            tables: Tables::Finished(AuTable::of_playback(manifest)?),
            state: State::AwaitingIrap,
        })
    }

    /// A matcher over a live manifest, with the chunks it holds. It takes the next ones through
    /// [`append`](Self::append).
    pub fn from_live(manifest: LiveManifest) -> Self {
        Self {
            tables: Tables::Live(Box::new(manifest)),
            state: State::AwaitingIrap,
        }
    }

    /// The live manifest the matcher was made from, with every chunk appended since; `None` for a
    /// playback manifest.
    pub fn live(&self) -> Option<&LiveManifest> {
        match &self.tables {
            Tables::Finished(_) => None,
            Tables::Live(manifest) => Some(manifest),
        }
    }

    /// [`LiveManifest::append`] on the matcher's manifest, at any point of the playback. A refused
    /// chunk changes nothing, and a rejection stays. A playback manifest takes no chunk.
    pub fn append(&mut self, chunk: &LiveChunk) -> Result<Append> {
        match &mut self.tables {
            Tables::Finished(_) => fail("a playback manifest takes no live chunk"),
            Tables::Live(manifest) => manifest.append(chunk),
        }
    }

    /// After a seek or a flush: wait for the next IRAP picture again. A rejection stays.
    pub fn reset(&mut self) {
        if !matches!(self.state, State::Rejected(_)) {
            self.state = State::AwaitingIrap;
        }
    }

    /// The player goes on without the answer to a [`AuVerdict::Pending`] AU and feeds the AU after
    /// it next. The matcher then waits for an IRAP picture as after [`reset`](Self::reset), so it
    /// joins again at the next one that lies in final shots. A rejection stays.
    pub fn skip_pending(&mut self) {
        self.reset();
    }

    pub fn rejection(&self) -> Option<&Rejection> {
        match &self.state {
            State::Rejected(rejection) => Some(rejection),
            _ => None,
        }
    }

    /// The verdict for the next AU in decode order: its pts in the track's ticks, its bytes as
    /// the container stores them (header stripping undone), and whether it came from a laced
    /// block.
    pub fn next(&mut self, pts: i64, data: &[u8], laced: bool) -> AuVerdict {
        match self.judge(pts, data, laced) {
            Ok((verdict, next)) => {
                if let Some(next) = next {
                    self.state = State::Continuous { next };
                }
                verdict
            }
            Err(rejection) => {
                self.state = State::Rejected(rejection.clone());
                AuVerdict::Rejected(rejection)
            }
        }
    }

    fn table(&self) -> &AuTable {
        match &self.tables {
            Tables::Finished(table) => table,
            Tables::Live(manifest) => manifest.table(),
        }
    }

    /// The verdict, and the decode index a continuous read goes on with when this AU moves the
    /// matcher.
    fn judge(
        &self,
        pts: i64,
        data: &[u8],
        laced: bool,
    ) -> Result<(AuVerdict, Option<usize>), Rejection> {
        if let State::Rejected(rejection) = &self.state {
            return Err(rejection.clone());
        }
        if laced {
            return Err(Rejection {
                reason: RejectReason::Laced,
                decode_index: None,
                detail: format!("AU at pts {pts} is laced"),
            });
        }
        let index = match self.locate(pts)? {
            Found::Row(index) => index,
            Found::Later => return Ok((AuVerdict::Pending, None)),
            Found::NoPicture => return Ok((AuVerdict::Fallback, None)),
        };
        // Every AU's size is checked, also the ones before the IRAP a seek waits for.
        self.check_bytes(index, data)?;
        if matches!(self.state, State::AwaitingIrap) && self.table().irap_crc(index).is_none() {
            return Ok((AuVerdict::Fallback, None));
        }
        Ok(match self.verdict(index) {
            AuVerdict::Pending => (AuVerdict::Pending, None),
            verdict => (verdict, Some(index + 1)),
        })
    }

    /// Where the table has this AU.
    fn locate(&self, pts: i64) -> Result<Found, Rejection> {
        let table = self.table();
        let State::Continuous { next } = self.state else {
            return match table.find(pts) {
                Some(index) => Ok(Found::Row(index)),
                None if table.is_complete() => Err(Rejection {
                    reason: RejectReason::UnknownPts,
                    decode_index: None,
                    detail: format!("pts {pts} is not in the AU table"),
                }),
                // Every picture up to the covered pts is in the table, but a packet without one can
                // still come in a later chunk. It gets the fallback in any case. In another file
                // this could be a picture: the first IRAP the table knows tells, as after any seek.
                None if table.is_covered(pts) => Ok(Found::NoPicture),
                None => Ok(Found::Later),
            };
        };
        let Some(&expected) = table.aus().pts.get(next) else {
            if !table.is_complete() {
                // No later chunk repeats a pts, so a known one is out of order already.
                return match table.find(pts) {
                    None => Ok(Found::Later),
                    Some(index) => Err(Rejection {
                        reason: RejectReason::Order,
                        decode_index: Some(next as u64),
                        detail: format!("pts {pts} is AU {index}, and AU {next} comes next"),
                    }),
                };
            }
            return Err(Rejection {
                reason: RejectReason::PastEnd,
                decode_index: None,
                detail: format!("pts {pts} comes after the table's last AU"),
            });
        };
        if expected != pts {
            return Err(Rejection {
                reason: match table.find(pts) {
                    Some(_) => RejectReason::Order,
                    None => RejectReason::UnknownPts,
                },
                decode_index: Some(next as u64),
                detail: format!("pts {pts}, the table's next AU has pts {expected}"),
            });
        }
        Ok(Found::Row(next))
    }

    /// Size, and the CRC-32 of an IRAP picture.
    fn check_bytes(&self, index: usize, data: &[u8]) -> Result<(), Rejection> {
        let table = self.table();
        let expected = table.aus().size[index];
        if u32::try_from(data.len()).ok() != Some(expected) {
            return Err(Rejection {
                reason: RejectReason::Size,
                decode_index: Some(index as u64),
                detail: format!("AU {index} has {} bytes, the table {expected}", data.len()),
            });
        }
        if let Some(crc) = table.irap_crc(index) {
            let actual = crc32(data);
            if actual != crc {
                return Err(Rejection {
                    reason: RejectReason::Crc,
                    decode_index: Some(index as u64),
                    detail: format!("IRAP AU {index} has CRC-32 {actual:08x}, the table {crc:08x}"),
                });
            }
        }
        Ok(())
    }

    fn verdict(&self, index: usize) -> AuVerdict {
        let table = self.table();
        let presentation = match table.place(index) {
            Place::NoPicture => return AuVerdict::Fallback,
            Place::Open => return AuVerdict::Pending,
            Place::At(presentation) => presentation,
        };
        let Some(range) = table
            .coverage()
            .iter()
            .find(|range| range.start <= presentation && presentation < range.end)
        else {
            return AuVerdict::Fallback;
        };
        // Shots start at 0 and rise (the table's parts are checked), so one starts at or before
        // any index.
        let shots = table.shots();
        let shot = shots
            .partition_point(|shot| shot.start <= presentation)
            .saturating_sub(1);
        AuVerdict::Inject {
            l1: shots[shot].l1,
            scene_refresh: shots[shot].start == presentation,
            shot,
            class: range.class,
        }
    }
}
