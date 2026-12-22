//! The chunks of a live manifest from the analyzer's records. Which shots and rows a chunk holds
//! depends on their content and order only, never on when or in which portions they arrive, so
//! every run on a film writes the same chunks (`docs/LIVE_MANIFEST.md` "`mkvdovi manifest`").

use std::ops::Range;

use dovi_rpu_builder::manifest::{Aus, LiveChunk, LiveHeader, LiveManifest, PlaybackManifest};
use dovi_rpu_builder::{ExtraShot, ShotTrims};
use serde_json::Value;

use super::super::build::manifest_shots;
use super::log::{Rows, Shot};
use crate::look::{self, Look, SceneInput, WEIGHT_NEIGHBOURS};
use crate::metadata::{self, L1Sidecar, L1SidecarFrames};

/// A chunk closes with the first shot that brings it to this many pictures: 10 s at 24 fps.
const CHUNK_PICTURES: u64 = 240;

/// The live manifest so far, as a player reads it, and the records no chunk holds yet.
pub struct Chunks {
    /// The header and every chunk made so far.
    manifest: LiveManifest,
    look: Option<Look>,
    /// Every AU row so far.
    table: Aus,
    /// The start record's sidecar with every shot so far, for the conversion's own functions.
    sidecar: L1Sidecar,
    /// The log has said that every shot and row is there.
    complete: bool,
}

impl Chunks {
    /// `text`: the header as it is written. `sidecar`: the start record's, without scenes.
    pub(super) fn new(
        header: &str,
        look: Option<Look>,
        mut sidecar: L1Sidecar,
    ) -> Result<Self, String> {
        sidecar.frames = Some(L1SidecarFrames::default());
        Ok(Self {
            manifest: LiveHeader::parse(header)
                .and_then(LiveManifest::new)
                .map_err(|error| error.to_string())?,
            look,
            table: Aus::default(),
            sidecar,
            complete: false,
        })
    }

    pub(super) fn add_rows(&mut self, rows: Rows) -> Result<(), String> {
        let held = self.table.pts.len() as u64;
        if rows.start != held {
            return Err(format!(
                "the live log's rows start at {}, after {held} rows",
                rows.start
            ));
        }
        self.table.pts.extend(rows.rows.pts());
        self.table.size.extend(rows.rows.size);
        self.table.non_picture.extend(rows.rows.non_picture);
        self.table.irap_crc32.extend(rows.rows.irap_crc32);
        Ok(())
    }

    pub(super) fn add_shot(&mut self, shot: Shot) -> Result<(), String> {
        let held = self.sidecar.scenes.len() as u64;
        let start = self.sidecar.frame_count();
        if (shot.index, shot.scene.start) != (held, start) || shot.scene.end < start {
            return Err(format!(
                "the live log has shot {} from frame {}, not shot {held} from frame {start}",
                shot.index, shot.scene.start
            ));
        }
        if let Some(frames) = &mut self.sidecar.frames {
            frames.luminance_nits.extend(shot.luminance_nits);
        }
        self.sidecar.scenes.push(shot.scene);
        Ok(())
    }

    /// The log is complete.
    pub(super) fn complete(&mut self) {
        self.complete = true;
    }

    /// Whether [`last`](Self::last) can follow.
    pub(super) fn is_complete(&self) -> bool {
        self.complete
    }

    /// The next chunk that is not the last one, as JSON, once nothing can change it.
    pub(super) fn next(&mut self) -> Result<Option<String>, String> {
        let shots = metadata::sidecar_shots(&self.sidecar).shots;
        let first = self.manifest.shots().len();
        let from = self.manifest.covered_to();
        let Some(closing) =
            (first..shots.len()).find(|&shot| end_of(&shots[shot]) - from >= CHUNK_PICTURES)
        else {
            return Ok(None);
        };
        // The film's last shot goes into the last chunk, however long it is. It is not the last one
        // when the table has a picture behind it.
        if self.table.picture_count() <= end_of(&shots[closing]) {
            return Ok(None);
        }
        // A graded look takes the light levels of the shots around each shot.
        let graded = self.look.as_ref().is_some_and(Look::needs_light);
        if graded && !self.complete && closing + WEIGHT_NEIGHBOURS >= shots.len() {
            return Ok(None);
        }
        self.cut(&shots, first..closing + 1, false).map(Some)
    }

    /// The last chunk, as JSON: every shot and row that is left. Only what `playback`, the finished
    /// manifest of this run, says too: `Err` names the first difference.
    pub(super) fn last(&mut self, playback: &PlaybackManifest) -> Result<String, String> {
        let shots = metadata::sidecar_shots(&self.sidecar).shots;
        let chunk = self.cut(&shots, self.manifest.shots().len()..shots.len(), true)?;
        self.manifest
            .matches_playback(playback)
            .map_err(|error| error.to_string())?;
        Ok(chunk)
    }

    /// The chunk of the shots in `range`, appended to the own manifest from the text to write.
    fn cut(
        &mut self,
        shots: &[ExtraShot],
        range: Range<usize>,
        last: bool,
    ) -> Result<String, String> {
        let end = range.end;
        let covered_to = shots[..end].last().map_or(0, end_of);
        let trims = self.trims(range.clone())?;
        let chunk = self.manifest.cut_chunk(
            &self.table,
            manifest_shots(&shots[range]),
            covered_to,
            trims,
            last,
        );
        let written = chunk
            .and_then(|chunk| chunk.to_json())
            .map(|json: Value| json.to_string());
        let written = written.map_err(|error| error.to_string())?;
        LiveChunk::parse(&written)
            .and_then(|chunk| self.manifest.append(&chunk))
            .map_err(|error| error.to_string())?;
        Ok(written)
    }

    /// The look's trims of the shots in `range`, whose neighbours are all there.
    fn trims(&self, range: Range<usize>) -> Result<Option<Vec<ShotTrims>>, String> {
        let Some(look) = &self.look else {
            return Ok(None);
        };
        let mut plans = look::plan(&SceneInput::from_sidecar(&self.sidecar), look)?;
        Ok(Some(plans.drain(range).map(|plan| plan.trims).collect()))
    }
}

/// One past the last picture of `shot`.
fn end_of(shot: &ExtraShot) -> u64 {
    shot.start + shot.duration
}

#[cfg(test)]
#[path = "chunks_tests.rs"]
mod tests;
