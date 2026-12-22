//! Which picture is shown when, proven without decoding the file.
//!
//! The AU table and the sidecar number the pictures by their pts. A full run checks that against
//! the frames the decoder outputs. `--light` decodes only some pictures, so it checks the rule a
//! decoder follows instead: inside a coded video sequence pictures are output in the order of
//! their picture order count, and sequences follow each other. Everything that would make a
//! decoder drop a picture or start over differently is refused.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::Result;
use ffmpeg_next::{codec, ffi, packet::Ref, Packet};

use super::nal::{hvcc_units, split, Nal, ParameterSets};
use crate::leading_pictures::{hevc_framing, LeadingPictureScan, NalFraming};

/// Slice types a decoder knows: TRAIL_N to RASL_R, and BLA_W_LP to CRA (H.265 table 7-1). It
/// skips the reserved ones.
const PLAIN: std::ops::RangeInclusive<u8> = 0..=9;
const KEYFRAME: std::ops::RangeInclusive<u8> = 16..=21;
const BLA: std::ops::RangeInclusive<u8> = 16..=18;
const IDR: std::ops::RangeInclusive<u8> = 19..=20;
const END_OF_SEQUENCE: std::ops::RangeInclusive<u8> = 36..=37;
const FIRST_NON_VCL: u8 = 32;
const RPU: u8 = 62;

/// A stream that loses pictures in every decoder; a full measurement refuses it too.
#[derive(Debug)]
pub struct LosesPictures(pub String);

impl std::fmt::Display for LosesPictures {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for LosesPictures {}

/// One picture as the stream describes it.
#[derive(Debug)]
pub struct CodedPicture<'a> {
    pub keyframe: bool,
    /// A leading picture of the first keyframe that no decoder outputs.
    pub skipped: bool,
    /// The Dolby Vision RPU NAL units in its access unit.
    pub rpus: Vec<&'a [u8]>,
}

/// Follows the video packets in decode order.
pub struct StreamOrder {
    length_size: usize,
    parser: PocParser,
    leading: LeadingPictureScan,
    /// The parameter sets of the container's codec record, which every decoder starts with.
    container_sets: ParameterSets,
    sets: ParameterSets,
    /// `sets` as bytes when they differ from `container_sets`.
    changed_sets: Option<Arc<[u8]>>,
    end_of_sequence: bool,
    pictures: u64,
    /// The current sequence: picture order count to pts, and whether the picture is skipped.
    sequence: BTreeMap<i32, (i64, bool)>,
    /// The highest pts of the sequences before it.
    previous_end: Option<i64>,
    /// pts of the pictures a decoder outputs, in its order, up to the current sequence.
    output: Vec<i64>,
}

impl StreamOrder {
    pub fn new(parameters: &codec::Parameters) -> Result<Self> {
        let record = crate::ffmpeg_io::codec_extradata(parameters);
        let framing = hevc_framing(&record);
        let NalFraming::LengthPrefixed(length_size) = framing else {
            anyhow::bail!("its video track has no hvcC record");
        };
        let mut container_sets = ParameterSets::default();
        for unit in hvcc_units(&record)? {
            container_sets.insert(&unit)?;
        }
        Ok(Self {
            length_size,
            parser: PocParser::new(parameters)?,
            leading: LeadingPictureScan::new(framing),
            sets: container_sets.clone(),
            container_sets,
            changed_sets: None,
            end_of_sequence: false,
            pictures: 0,
            sequence: BTreeMap::new(),
            previous_end: None,
            output: Vec::new(),
        })
    }

    /// Takes the next video packet. `None` when it holds no picture; an error is the reason why
    /// the order of the pictures cannot be proven.
    pub fn observe<'a>(
        &mut self,
        pts: i64,
        packet: &'a Packet,
    ) -> Result<Option<CodedPicture<'a>>> {
        let data = packet.data().unwrap_or_default();
        let units = split(data, self.length_size)?;
        let Some(first_slice) = self.read_units(&units)? else {
            return Ok(None);
        };
        let kind = first_slice.kind;
        let skipped_before = self.leading.skipped();
        self.leading.observe_packet(data);
        let picture = CodedPicture {
            keyframe: KEYFRAME.contains(&kind),
            skipped: self.leading.skipped() > skipped_before,
            rpus: units
                .iter()
                .filter(|unit| unit.kind == RPU)
                .map(|unit| unit.data)
                .collect(),
        };
        let count = self.parser.picture_order_count(packet)?;
        self.place(count, pts, &picture)?;
        self.pictures += 1;
        Ok(Some(picture))
    }

    /// Checks the units of a packet in their order and returns its first slice.
    fn read_units<'a, 'b>(&mut self, units: &'b [Nal<'a>]) -> Result<Option<&'b Nal<'a>>> {
        let mut first_slice = None;
        let mut pictures = 0;
        let mut sets_changed = false;
        for unit in units {
            if END_OF_SEQUENCE.contains(&unit.kind) {
                self.end_of_sequence = true;
            } else if unit.kind < FIRST_NON_VCL && unit.layer == 0 {
                pictures += u32::from(unit.leading_bits().0);
                if first_slice.is_none() {
                    first_slice = Some(unit);
                    self.check_first_slice(unit)?;
                }
            } else {
                sets_changed |= self.sets.insert(unit)?;
            }
        }
        if sets_changed {
            self.changed_sets = (self.sets != self.container_sets)
                .then(|| self.sets.to_bytes(self.length_size).into());
        }
        match (first_slice, pictures) {
            (None, _) if sets_changed => {
                // The parser must know them for the next picture.
                let sets = self.sets.to_bytes(self.length_size);
                self.parser.parse(&Packet::copy(&sets))?;
                Ok(None)
            }
            (None, _) | (Some(_), 1) => Ok(first_slice),
            (Some(_), pictures) => {
                anyhow::bail!("a video packet starts {pictures} pictures instead of one")
            }
        }
    }

    /// Refuses a picture that makes a decoder drop pictures, and starts a new sequence at an IDR.
    fn check_first_slice(&mut self, slice: &Nal<'_>) -> Result<()> {
        let (kind, index) = (slice.kind, self.pictures);
        let after_end = std::mem::take(&mut self.end_of_sequence);
        if !PLAIN.contains(&kind) && !KEYFRAME.contains(&kind) {
            let reason = format!("picture {index} has the reserved slice type {kind}");
            anyhow::bail!(LosesPictures(reason));
        }
        if index == 0 {
            if !KEYFRAME.contains(&kind) {
                let reason = "the video does not start with a keyframe".to_owned();
                anyhow::bail!(LosesPictures(reason));
            }
            return Ok(());
        }
        if BLA.contains(&kind) {
            anyhow::bail!("picture {index} is a splice point (BLA picture)");
        }
        if after_end && !IDR.contains(&kind) {
            anyhow::bail!(
                "picture {index} follows the end of a sequence but does not start a new one (no IDR picture)"
            );
        }
        if KEYFRAME.contains(&kind) && slice.leading_bits().1 {
            anyhow::bail!("picture {index} tells the decoder to drop the pictures it still holds");
        }
        if IDR.contains(&kind) {
            self.close_sequence();
        }
        Ok(())
    }

    fn close_sequence(&mut self) {
        let sequence = std::mem::take(&mut self.sequence);
        let last = sequence.values().next_back().map(|&(pts, _)| pts);
        self.previous_end = self.previous_end.max(last);
        self.output.extend(
            sequence
                .into_values()
                .filter(|&(_, skipped)| !skipped)
                .map(|(pts, _)| pts),
        );
    }

    /// Puts a picture in its place in the sequence. With every neighbour in order, the whole
    /// sequence is.
    fn place(&mut self, count: i32, pts: i64, picture: &CodedPicture<'_>) -> Result<()> {
        let index = self.pictures;
        if self.previous_end.is_some_and(|end| pts <= end) {
            anyhow::bail!(
                "picture {index} (pts {pts}) starts a new sequence but is shown before the end of the previous one"
            );
        }
        if self.sequence.contains_key(&count) {
            anyhow::bail!("picture {index} repeats picture order count {count}");
        }
        let before = self.sequence.range(..count).next_back();
        let after = self.sequence.range(count..).next();
        if before.is_some_and(|(_, &(other, _))| other >= pts)
            || after.is_some_and(|(_, &(other, _))| other <= pts)
        {
            anyhow::bail!(
                "the timestamp of picture {index} (pts {pts}) contradicts its picture order count {count}"
            );
        }
        // Decoding can only start at a keyframe when everything before it in the stream is also
        // shown before it (H.265 §7.4.2.2).
        if picture.keyframe && after.is_some() {
            anyhow::bail!("picture {index} is a keyframe but is shown before an earlier picture");
        }
        self.sequence.insert(count, (pts, picture.skipped));
        Ok(())
    }

    /// What a decoder that starts at the latest keyframe needs before it, when the codec record
    /// does not say it.
    pub fn changed_sets(&self) -> Option<Arc<[u8]>> {
        self.changed_sets.clone()
    }

    /// Coded pictures so far.
    pub fn pictures(&self) -> u64 {
        self.pictures
    }

    /// Leading pictures of the first keyframe that no decoder outputs.
    pub fn leading_skipped(&self) -> u64 {
        self.leading.skipped()
    }

    /// At the end of the stream: the pts of every frame a decoder outputs, in its order.
    pub fn into_output(mut self) -> Vec<i64> {
        self.close_sequence();
        self.output
    }
}

/// FFmpeg's HEVC parser, used for the picture order count of one access unit at a time.
struct PocParser {
    parser: *mut ffi::AVCodecParserContext,
    context: codec::context::Context,
}

impl PocParser {
    /// The parser leaves its count alone when it cannot read a slice header; no picture has this
    /// value (H.265 §8.3.1 allows it, but only after 2^31 pictures of one sequence).
    const UNREAD: i32 = i32::MIN;

    fn new(parameters: &codec::Parameters) -> Result<Self> {
        let context = codec::context::Context::from_parameters(parameters.clone())?;
        // SAFETY: a plain constructor; the result is checked before it is used and freed in `drop`.
        let parser = unsafe { ffi::av_parser_init(ffi::AVCodecID::AV_CODEC_ID_HEVC as _) };
        if parser.is_null() {
            anyhow::bail!("this FFmpeg has no HEVC parser");
        }
        // SAFETY: `parser` is a live parser context; Matroska packets are whole access units.
        unsafe { (*parser).flags |= ffi::PARSER_FLAG_COMPLETE_FRAMES as i32 };
        Ok(Self { parser, context })
    }

    fn picture_order_count(&mut self, packet: &Packet) -> Result<i32> {
        self.parse(packet)?;
        // SAFETY: `parser` is a live parser context.
        match unsafe { (*self.parser).output_picture_number } {
            Self::UNREAD => anyhow::bail!("a picture order count could not be read"),
            count => Ok(count),
        }
    }

    fn parse(&mut self, packet: &Packet) -> Result<()> {
        let size = i32::try_from(packet.size())?;
        let (mut output, mut output_size) = (std::ptr::null_mut(), 0);
        // SAFETY: both contexts are live. FFmpeg allocated the packet's `size` bytes with the
        // padding its parsers read into; they outlive the call, and the output is not used.
        unsafe {
            (*self.parser).output_picture_number = Self::UNREAD;
            ffi::av_parser_parse2(
                self.parser,
                self.context.as_mut_ptr(),
                &mut output,
                &mut output_size,
                (*packet.as_ptr()).data,
                size,
                0,
                0,
                0,
            );
        }
        Ok(())
    }
}

impl Drop for PocParser {
    fn drop(&mut self) {
        // SAFETY: created by `av_parser_init` and freed once.
        unsafe { ffi::av_parser_close(self.parser) };
    }
}

#[cfg(test)]
mod tests;
