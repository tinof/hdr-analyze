//! The source through FFmpeg (docs/DISPLAY_PREVIEW_PLAN.md, "Build decisions", decoder):
//! `ffmpeg-next` 9 demuxes the video packets in decode order with their bytes and decodes
//! `yuv420p10le` frames with their pts in software, without swscale or filters. libavcodec's
//! HEVC decoder applies no tone mapping and no dynamic metadata; frame side data is ignored.
//! The pixels leave here as packed 10-bit planes for `convert`.

use std::path::Path;

use anyhow::{bail, ensure, Context, Result};
use ffmpeg_next::util::error::EAGAIN;
use ffmpeg_next::{codec, color, decoder, format, frame, media, Error, Packet};

use crate::preview::identity::sha256_hex;

/// The track as the manifest's `check_track` compares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackIdentity {
    pub codec_private_sha256: String,
    pub width: u32,
    pub height: u32,
    pub time_base: (i32, i32),
}

/// An opened source: one Matroska HEVC video track.
pub struct SourceFile {
    input: format::context::Input,
    stream: usize,
    parameters: codec::Parameters,
    pub track: TrackIdentity,
}

/// FFmpeg's versions, for the run record.
pub fn versions() -> serde_json::Value {
    let split = |version: u32| {
        format!(
            "{}.{}.{}",
            version >> 16,
            (version >> 8) & 0xff,
            version & 0xff
        )
    };
    // SAFETY: av_version_info returns a static NUL-terminated string.
    let info = unsafe { std::ffi::CStr::from_ptr(ffmpeg_next::ffi::av_version_info()) };
    serde_json::json!({
        "version_info": info.to_string_lossy(),
        "libavcodec": split(codec::version()),
        "libavformat": split(format::version()),
        "libavutil": split(ffmpeg_next::util::version()),
    })
}

fn extradata(parameters: &codec::Parameters) -> Vec<u8> {
    // SAFETY: parameters wraps a live AVCodecParameters; extradata points to extradata_size
    // readable bytes whenever it is non-null.
    unsafe {
        let raw = parameters.as_ptr();
        let size = usize::try_from((*raw).extradata_size).unwrap_or(0);
        if (*raw).extradata.is_null() || size == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts((*raw).extradata, size).to_vec()
        }
    }
}

/// Inspect NAL headers only. Type 62 (UNSPEC62) carries Dolby Vision RPUs.
/// Refuse ambiguous type 62 data rather than presenting it as plain HDR10.
fn check_hdr10_packet(mut data: &[u8], prefix: usize) -> Result<()> {
    let check = |header: u8| {
        ensure!(
            (header >> 1) & 63 != 62,
            "HEVC type 62 (possible Dolby Vision RPU): use the original HDR10 source"
        );
        Ok(())
    };
    if prefix == 0 {
        for window in data.windows(4) {
            if window[..3] == [0, 0, 1] {
                check(window[3])?;
            }
        }
        return Ok(());
    }
    while !data.is_empty() {
        let (size, payload) = data
            .split_at_checked(prefix)
            .context("truncated HEVC NAL length")?;
        let len = size.iter().fold(0usize, |n, &b| (n << 8) | usize::from(b));
        ensure!(
            len >= 2 && len <= payload.len(),
            "invalid HEVC NAL length {len}"
        );
        check(payload[0])?;
        data = &payload[len..];
    }
    Ok(())
}

impl SourceFile {
    /// Opens the file and refuses anything but one HEVC video track in Matroska.
    pub fn open(path: &Path) -> Result<Self> {
        ffmpeg_next::init().context("initializing FFmpeg")?;
        ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Error);
        let input = format::input(path)
            .with_context(|| format!("opening the source {} with FFmpeg", path.display()))?;
        let container = input.format().name().to_owned();
        ensure!(
            container.split(',').any(|name| name == "matroska"),
            "the source is '{container}', not Matroska"
        );
        let videos: Vec<usize> = input
            .streams()
            .filter(|stream| {
                stream.parameters().medium() == media::Type::Video
                    && !stream
                        .disposition()
                        .contains(format::stream::Disposition::ATTACHED_PIC)
            })
            .map(|stream| stream.index())
            .collect();
        let [stream] = videos[..] else {
            bail!(
                "the source has {} video tracks; a playback manifest covers files with exactly one",
                videos.len()
            );
        };
        let video = input.stream(stream).context("the video stream")?;
        ensure!(
            !video
                .side_data()
                .any(|data| data.kind() == codec::packet::side_data::Type::DOVI_CONF),
            "Dolby Vision configuration on the video track: use the original HDR10 source"
        );
        let parameters = video.parameters();
        ensure!(
            parameters.id() == codec::Id::HEVC,
            "the source's video track is {:?}, not HEVC",
            parameters.id()
        );
        // SAFETY: parameters wraps a live AVCodecParameters; width and height are plain fields.
        let (width, height) = unsafe {
            let raw = parameters.as_ptr();
            ((*raw).width, (*raw).height)
        };
        let time_base = video.time_base();
        let track = TrackIdentity {
            codec_private_sha256: sha256_hex(&extradata(&parameters)),
            width: u32::try_from(width).context("negative width")?,
            height: u32::try_from(height).context("negative height")?,
            time_base: (time_base.numerator(), time_base.denominator()),
        };
        Ok(Self {
            input,
            stream,
            parameters,
            track,
        })
    }

    /// The next video packet, or `None` at the end; a read error stops the run (FFmpeg's packet
    /// iterator would skip a corrupt packet or end early).
    fn next_packet(&mut self) -> Result<Option<Packet>> {
        loop {
            let mut packet = Packet::empty();
            match packet.read(&mut self.input) {
                Ok(()) if packet.stream() == self.stream => return Ok(Some(packet)),
                Ok(()) => {}
                Err(Error::Eof) => return Ok(None),
                Err(error) => bail!("reading the source's packets: {error}"),
            }
        }
    }

    /// Every video packet in decode order: its pts, container position and bytes.
    pub fn each_packet(
        &mut self,
        mut each: impl FnMut(Option<i64>, i64, &[u8]) -> Result<()>,
    ) -> Result<()> {
        // Match the analyzer's leading_pictures::hevc_framing. A missing DV
        // configuration record does not exclude RPUs later in the stream.
        let config = extradata(&self.parameters);
        let prefix = if config.len() >= 23 && config[0] == 1 {
            usize::from(config[21] & 3) + 1
        } else {
            0 // Annex B
        };
        while let Some(packet) = self.next_packet()? {
            let data = packet.data().unwrap_or_default();
            check_hdr10_packet(data, prefix)
                .with_context(|| format!("video packet at byte {}", packet.position()))?;
            each(packet.pts(), packet.position() as i64, data)?;
        }
        Ok(())
    }

    /// Decodes in presentation order, from the start, until `each` returns false or the stream
    /// ends; returns the frames decoded and whether the stream was decoded to its end.
    pub fn each_frame(
        mut self,
        mut each: impl FnMut(&frame::Video) -> Result<bool>,
    ) -> Result<(u64, bool)> {
        let mut context = codec::context::Context::from_parameters(self.parameters.clone())
            .context("creating the HEVC decoder context")?;
        // SAFETY: context owns a live AVCodecContext; thread_count is a plain integer field.
        unsafe { (*context.as_mut_ptr()).thread_count = 0 };
        let mut decoder = context
            .decoder()
            .video()
            .context("opening the HEVC decoder")?;
        let mut frame = frame::Video::empty();
        let mut decoded = 0;
        while let Some(packet) = self.next_packet()? {
            decoder
                .send_packet(&packet)
                .context("sending a packet to the decoder")?;
            if !drain(&mut decoder, &mut frame, &mut decoded, &mut each)? {
                return Ok((decoded, false));
            }
        }
        decoder.send_eof().context("flushing the decoder")?;
        let complete = drain(&mut decoder, &mut frame, &mut decoded, &mut each)?;
        Ok((decoded, complete))
    }
}

/// Every frame the decoder has ready; false when `each` asked to stop.
fn drain(
    decoder: &mut decoder::Video,
    frame: &mut frame::Video,
    decoded: &mut u64,
    each: &mut impl FnMut(&frame::Video) -> Result<bool>,
) -> Result<bool> {
    loop {
        match decoder.receive_frame(frame) {
            Ok(()) => {
                *decoded += 1;
                if !each(frame)? {
                    return Ok(false);
                }
            }
            Err(Error::Other { errno }) if errno == EAGAIN => return Ok(true),
            Err(Error::Eof) => return Ok(true),
            Err(error) => bail!("decoding frame {}: {error}", *decoded),
        }
    }
}

/// The colour description of a decoded frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColourTags {
    pub range: color::Range,
    pub matrix: color::Space,
    pub transfer: color::TransferCharacteristic,
    pub primaries: color::Primaries,
    pub chroma: ffmpeg_next::util::chroma::Location,
}

impl ColourTags {
    pub fn of(frame: &frame::Video) -> Self {
        Self {
            range: frame.color_range(),
            matrix: frame.color_space(),
            transfer: frame.color_transfer_characteristic(),
            primaries: frame.color_primaries(),
            chroma: frame.chroma_location(),
        }
    }

    /// Version 1 covers limited-range BT.2020 NCL PQ with left (or unspecified) chroma siting.
    /// An unspecified range, matrix, transfer or primaries reads as that and is reported.
    pub fn check(&self) -> Result<Vec<String>> {
        use ffmpeg_next::util::chroma::Location;
        let mut notes = Vec::new();
        let mut unspecified = |what: &str, assumed: &str| {
            notes.push(format!(
                "the source does not state its {what}; read as {assumed}"
            ));
        };
        match self.range {
            color::Range::MPEG => {}
            color::Range::Unspecified => unspecified("range", "limited"),
            color::Range::JPEG => {
                bail!("the source is full range; display_preview reads limited-range video only")
            }
        }
        match self.matrix {
            color::Space::BT2020NCL => {}
            color::Space::Unspecified => unspecified("matrix", "BT.2020 non-constant luminance"),
            other => bail!("the source's matrix is {other:?}, not BT.2020 non-constant luminance"),
        }
        match self.transfer {
            color::TransferCharacteristic::SMPTE2084 => {}
            color::TransferCharacteristic::Unspecified => {
                unspecified("transfer", "PQ (SMPTE ST 2084)")
            }
            other => bail!("the source's transfer is {other:?}, not PQ (SMPTE ST 2084)"),
        }
        match self.primaries {
            color::Primaries::BT2020 => {}
            color::Primaries::Unspecified => unspecified("primaries", "BT.2020"),
            other => bail!("the source's primaries are {other:?}, not BT.2020"),
        }
        match self.chroma {
            Location::Left | Location::Unspecified => {}
            other => bail!(
                "the source's chroma siting is {other:?}; display_preview upsamples left-sited (type 0) chroma only"
            ),
        }
        Ok(notes)
    }
}

/// The three planes of a `yuv420p10le` frame, packed (luma, then Cb, then Cr).
#[derive(Clone, Debug, Default)]
pub struct PackedPlanes {
    pub width: usize,
    pub height: usize,
    pub y: Vec<u16>,
    pub cb: Vec<u16>,
    pub cr: Vec<u16>,
}

fn plane(frame: &frame::Video, index: usize, width: usize, height: usize) -> Vec<u16> {
    let stride = frame.stride(index);
    let data = frame.data(index);
    let mut out = Vec::with_capacity(width * height);
    for row in 0..height {
        let line = &data[row * stride..row * stride + 2 * width];
        out.extend(
            line.as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair)),
        );
    }
    out
}

/// Copies the planes out of a decoded frame; refuses any format but `yuv420p10le`.
pub fn packed_planes(frame: &frame::Video) -> Result<PackedPlanes> {
    ensure!(
        frame.format() == format::Pixel::YUV420P10LE,
        "the decoder output {:?}; display_preview reads 10-bit 4:2:0 (yuv420p10le) only",
        frame.format()
    );
    let (width, height) = (frame.width() as usize, frame.height() as usize);
    let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
    Ok(PackedPlanes {
        width,
        height,
        y: plane(frame, 0, width, height),
        cb: plane(frame, 1, chroma_width, chroma_height),
        cr: plane(frame, 2, chroma_width, chroma_height),
    })
}

#[cfg(test)]
mod tests {
    use ffmpeg_next::util::chroma::Location;

    use super::*;

    const HDR10: ColourTags = ColourTags {
        range: color::Range::MPEG,
        matrix: color::Space::BT2020NCL,
        transfer: color::TransferCharacteristic::SMPTE2084,
        primaries: color::Primaries::BT2020,
        chroma: Location::Left,
    };

    #[test]
    fn limited_bt2020_pq_with_left_chroma_passes_silently() {
        assert!(HDR10.check().unwrap().is_empty());
        let unsited = ColourTags {
            chroma: Location::Unspecified,
            ..HDR10
        };
        assert!(unsited.check().unwrap().is_empty());
    }

    #[test]
    fn unstated_tags_pass_with_a_note_each() {
        let untagged = ColourTags {
            range: color::Range::Unspecified,
            matrix: color::Space::Unspecified,
            transfer: color::TransferCharacteristic::Unspecified,
            primaries: color::Primaries::Unspecified,
            chroma: Location::Unspecified,
        };
        let notes = untagged.check().unwrap();
        assert_eq!(notes.len(), 4, "{notes:?}");
        assert!(notes[0].contains("range") && notes[0].contains("limited"));
    }

    #[test]
    fn other_colour_descriptions_are_refused() {
        let refused = [
            ColourTags {
                range: color::Range::JPEG,
                ..HDR10
            },
            ColourTags {
                matrix: color::Space::BT2020CL,
                ..HDR10
            },
            ColourTags {
                matrix: color::Space::BT709,
                ..HDR10
            },
            ColourTags {
                transfer: color::TransferCharacteristic::ARIB_STD_B67,
                ..HDR10
            },
            ColourTags {
                primaries: color::Primaries::BT709,
                ..HDR10
            },
            ColourTags {
                chroma: Location::Center,
                ..HDR10
            },
            ColourTags {
                chroma: Location::TopLeft,
                ..HDR10
            },
        ];
        for tags in refused {
            assert!(tags.check().is_err(), "{tags:?}");
        }
    }
}

#[cfg(test)]
mod hdr10_tests {
    use super::*;

    #[test]
    fn reject_unlabelled_rpus_and_truncated_lengths() {
        check_hdr10_packet(&[0, 0, 1, 2, 1, 0x7c], 0).unwrap();
        assert!(check_hdr10_packet(&[0, 0, 0, 1, 0x7c, 1, 0x19], 0).is_err());
        let slice = [0, 3, 2, 1, 0x7c];
        check_hdr10_packet(&slice, 2).unwrap();
        assert!(check_hdr10_packet(&[&slice[..], &[0, 3, 0x7c, 1, 0x19]].concat(), 2).is_err());
        assert!(check_hdr10_packet(&[0, 0, 0, 3, 0x7c, 1, 0x19], 4).is_err());
        assert!(check_hdr10_packet(&[0, 5, 2, 1], 2).is_err());
        assert!(check_hdr10_packet(&[0], 2).is_err());
    }
}
