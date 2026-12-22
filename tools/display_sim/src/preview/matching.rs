//! Binding each decoded picture to its manifest entry (docs/DISPLAY_PREVIEW_PLAN.md section 1).
//!
//! - [`PresentationMap`]: the presentation index of a picture is its pts rank among the
//!   manifest's pictures (docs/PLAYBACK_MANIFEST.md, "Presentation index"). The decoder outputs
//!   every picture except the first `leading_skipped` (the RASL pictures of the first IRAP), so
//!   decoded frame `d` is stream frame `d + leading_skipped` and must carry exactly the pts of
//!   that rank, in the track's time base. A rate multiplied by elapsed time is never used.
//! - [`PacketCheck`]: every packet of the file, in decode order, through
//!   [`AuMatcher`] (pts, size, IRAP CRC-32, order), with lacing ruled out from the container
//!   positions; every picture must get manifest L1 from the shot this map gives it.

use anyhow::{bail, ensure, Result};
use dovi_rpu_builder::manifest::{AuMatcher, AuVerdict, PlaybackManifest, QualityClass};

/// One picture's place: its decoded index, stream (presentation) index, pts and shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRef {
    pub decoded: u64,
    pub stream: u64,
    pub pts: i64,
    pub shot: usize,
}

/// The manifest's pictures in presentation order and its shot starts (stream indices).
#[derive(Clone, Debug)]
pub struct PresentationMap {
    /// Picture pts sorted, so index = stream index.
    pictures: Vec<i64>,
    leading: u64,
    shot_starts: Vec<u64>,
}

impl PresentationMap {
    /// `pts` and `non_picture` are the AU table in decode order.
    pub fn new(
        pts: &[i64],
        non_picture: &[u64],
        leading_skipped: u64,
        shot_starts: &[u64],
    ) -> Result<Self> {
        let mut pictures: Vec<i64> = pts
            .iter()
            .enumerate()
            .filter(|(index, _)| non_picture.binary_search(&(*index as u64)).is_err())
            .map(|(_, &pts)| pts)
            .collect();
        pictures.sort_unstable();
        if let Some(pair) = pictures.windows(2).find(|pair| pair[0] == pair[1]) {
            bail!(
                "two pictures have pts {}: the timestamps are ambiguous",
                pair[0]
            );
        }
        let count = pictures.len() as u64;
        ensure!(
            leading_skipped < count,
            "{leading_skipped} leading pictures leave none of the {count} pictures to decode"
        );
        ensure!(
            shot_starts.first() == Some(&0),
            "the first shot must start at stream frame 0"
        );
        ensure!(
            shot_starts.windows(2).all(|pair| pair[0] < pair[1]),
            "shot starts must rise"
        );
        ensure!(
            shot_starts.last().is_some_and(|&last| last < count),
            "a shot starts beyond the {count} pictures"
        );
        Ok(Self {
            pictures,
            leading: leading_skipped,
            shot_starts: shot_starts.to_vec(),
        })
    }

    /// Pictures in the stream, the leading ones included.
    pub fn pictures(&self) -> u64 {
        self.pictures.len() as u64
    }

    pub fn leading(&self) -> u64 {
        self.leading
    }

    /// Frames the decoder outputs.
    pub fn decoded_count(&self) -> u64 {
        self.pictures() - self.leading
    }

    /// The pts of stream frame `stream`.
    pub fn pts(&self, stream: u64) -> Option<i64> {
        self.pictures.get(usize::try_from(stream).ok()?).copied()
    }

    /// The stream index of a picture's pts.
    pub fn stream_index(&self, pts: i64) -> Option<u64> {
        self.pictures
            .binary_search(&pts)
            .ok()
            .map(|index| index as u64)
    }

    /// The shot of stream frame `stream`: the last one starting at or before it.
    pub fn shot_of(&self, stream: u64) -> usize {
        self.shot_starts
            .partition_point(|&start| start <= stream)
            .saturating_sub(1)
    }

    /// Stream frames `start .. end` of shot `shot`.
    pub fn shot_range(&self, shot: usize) -> (u64, u64) {
        let end = self
            .shot_starts
            .get(shot + 1)
            .copied()
            .unwrap_or(self.pictures());
        (self.shot_starts[shot], end)
    }

    pub fn shots(&self) -> usize {
        self.shot_starts.len()
    }

    /// Decoded frame `decoded`, with the pts the decoder gave it, as the manifest places it.
    pub fn check(&self, decoded: u64, pts: Option<i64>) -> Result<FrameRef> {
        let stream = decoded + self.leading;
        let Some(expected) = self.pts(stream) else {
            bail!(
                "the decoder output more than the {} frames the manifest describes ({} pictures, {} leading pictures skipped)",
                self.decoded_count(),
                self.pictures(),
                self.leading
            );
        };
        let Some(pts) = pts else {
            bail!("decoded frame {decoded} has no pts, so it cannot be matched to the manifest");
        };
        ensure!(
            pts == expected,
            "decoded frame {decoded} has pts {pts}, but the manifest's presentation order puts pts \
             {expected} at stream frame {stream} ({} leading pictures skipped): the file is not \
             the one the manifest describes, or its timestamps changed",
            self.leading
        );
        Ok(FrameRef {
            decoded,
            stream,
            pts,
            shot: self.shot_of(stream),
        })
    }

    /// Every frame up to `decoded` was output: refuses a count other than the manifest's when
    /// the whole stream was decoded.
    pub fn finish(&self, decoded: u64) -> Result<()> {
        ensure!(
            decoded == self.decoded_count(),
            "the decoder output {decoded} frames; the manifest describes {} ({} pictures, {} leading pictures skipped)",
            self.decoded_count(),
            self.pictures(),
            self.leading
        );
        Ok(())
    }
}

/// What one verified packet tells the frame map: its decode index and, for a picture, its
/// stream index and the coverage class of its L1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketRow {
    pub decode_index: u64,
    pub picture: Option<(u64, QualityClass)>,
}

/// The pass over every packet in decode order.
pub struct PacketCheck<'a> {
    matcher: AuMatcher,
    map: &'a PresentationMap,
    non_picture: &'a [u64],
    count: u64,
    expected: u64,
    last_position: Option<i64>,
}

impl<'a> PacketCheck<'a> {
    pub fn new(manifest: &'a PlaybackManifest, map: &'a PresentationMap) -> Result<Self> {
        Ok(Self {
            matcher: AuMatcher::new(manifest)?,
            map,
            non_picture: &manifest.aus.non_picture,
            count: 0,
            expected: manifest.aus.pts.len() as u64,
            last_position: None,
        })
    }

    /// The next packet: its pts, its container position (-1 when unknown) and its bytes.
    pub fn next(&mut self, pts: Option<i64>, position: i64, data: &[u8]) -> Result<PacketRow> {
        let index = self.count;
        let Some(pts) = pts else {
            bail!("video packet {index} has no pts; the manifest cannot describe this file");
        };
        ensure!(
            position >= 0,
            "video packet {index} has no container position, so laced blocks cannot be ruled out"
        );
        // FFmpeg gives every lace of a block the block's position.
        let laced = self.last_position.is_some_and(|last| position <= last);
        self.last_position = Some(position);
        self.count += 1;
        let picture = match self.matcher.next(pts, data, laced) {
            AuVerdict::Rejected(rejection) => bail!(
                "the manifest does not describe this file (AU matcher, reason {}): {}",
                rejection.reason.code(),
                rejection.detail
            ),
            AuVerdict::Fallback if self.non_picture.binary_search(&index).is_ok() => None,
            AuVerdict::Fallback => bail!(
                "video packet {index} (pts {pts}) is a picture without manifest L1: it lies outside \
                 the coverage or before the first IRAP picture"
            ),
            AuVerdict::Pending => {
                bail!("video packet {index} has no answer yet; only a live manifest gives that")
            }
            AuVerdict::Inject { shot, class, .. } => {
                let stream = self.map.stream_index(pts).expect("the matcher found the pts");
                let mapped = self.map.shot_of(stream);
                ensure!(
                    shot == mapped,
                    "packet {index} (stream frame {stream}) is in shot {shot} for the matcher and \
                     {mapped} for the presentation map"
                );
                Some((stream, class))
            }
        };
        Ok(PacketRow {
            decode_index: index,
            picture,
        })
    }

    /// After the last packet: the file held exactly the manifest's AUs.
    pub fn finish(&self) -> Result<()> {
        ensure!(
            self.count == self.expected,
            "the file has {} video packets; the manifest's AU table has {}: the file is \
             truncated or not the one the manifest describes",
            self.count,
            self.expected
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;
