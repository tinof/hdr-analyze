use std::fmt;
use std::ptr;

use anyhow::{anyhow, Context, Result};
use ffmpeg_next as ffmpeg;
use ffmpeg_next::{
    codec, format, frame, media, software,
    util::{chroma, color, mathematics::rescale},
    Rescale,
};

use crate::analysis::hlg::ChromaSiting;
use crate::crop::{
    detect_crop, is_frame_usable_for_crop, vote_crop_candidates, CropVote, CROP_EDGE_TOLERANCE,
};
use crate::media_source::MediaSource;

const MAX_DECODED_FRAMES_PER_PROBE: usize = 120;

/// Video transfer function reported by FFmpeg metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferFunction {
    Pq,
    Hlg,
    /// No transfer tag (or a reserved value): analyzed as PQ with a notice.
    Unknown,
    /// A tagged non-HDR transfer (BT.709, BT.2020 10/12-bit SDR gamma, sRGB, ...). The analyzer
    /// refuses these: ITU-T H.273 BT2020_10/BT2020_12 share the BT.709 curve, not SMPTE ST 2084.
    Unsupported(&'static str),
}

impl fmt::Display for TransferFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransferFunction::Pq => write!(f, "PQ (SMPTE 2084)"),
            TransferFunction::Hlg => write!(f, "HLG (ARIB STD-B67)"),
            TransferFunction::Unknown => write!(f, "Unspecified"),
            TransferFunction::Unsupported(name) => write!(f, "{name} (not an HDR transfer)"),
        }
    }
}

impl From<color::TransferCharacteristic> for TransferFunction {
    fn from(value: color::TransferCharacteristic) -> Self {
        use color::TransferCharacteristic::*;
        match value {
            SMPTE2084 => TransferFunction::Pq,
            ARIB_STD_B67 => TransferFunction::Hlg,
            Unspecified | Reserved | Reserved0 => TransferFunction::Unknown,
            other => TransferFunction::Unsupported(other.name().unwrap_or("unknown")),
        }
    }
}

/// Basic metadata about the input video stream needed by the analyzer pipeline.
#[derive(Clone, Copy, Debug)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub total_frames: Option<u32>,
    pub transfer_function: TransferFunction,
    /// Signalled sample range. The analyzer assumes limited (MPEG) range.
    pub color_range: color::Range,
    /// Signalled YCbCr matrix. The analyzer assumes BT.2020 non-constant luminance.
    pub color_space: color::Space,
    /// Signalled position of the 4:2:0 chroma samples (`resolve_chroma_location`).
    pub chroma_location: chroma::Location,
}

fn spread_probe_timestamps(start: i64, duration: i64, count: u32) -> Vec<i64> {
    if count == 0 || duration <= 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![start.saturating_add(duration / 2)];
    }

    let intervals = i128::from(count - 1);
    (0..count)
        .map(|index| {
            let numerator = 15 * intervals + 70 * i128::from(index);
            let offset = i128::from(duration) * numerator / (100 * intervals);
            start.saturating_add(offset as i64)
        })
        .collect()
}

/// Probe crop candidates in a separate seekable input context.
///
/// The returned rectangle uses the same YUV420P10LE/downscaled geometry as the main analysis pass,
/// so it can be committed before that pass contributes any measurements. The caller checks
/// `source` afterwards: a failed read only shows here as fewer candidates.
pub fn probe_crop(source: &MediaSource, probe_count: u32, downscale: u32) -> Result<CropVote> {
    let mut input_context = source
        .open()
        .context("failed to open an independent crop probe input")?;
    let video_stream = input_context
        .streams()
        .best(media::Type::Video)
        .context("no video stream found for crop probing")?;

    let stream_index = video_stream.index();
    let time_base = video_stream.time_base();
    let stream_start = match video_stream.start_time() {
        ffmpeg::ffi::AV_NOPTS_VALUE => 0,
        start => start,
    };
    let stream_duration = video_stream.duration();
    let mut decoder_context = codec::context::Context::from_parameters(video_stream.parameters())
        .context("failed to create crop probe decoder context")?;
    // Each probe decodes from the preceding keyframe; with long GOPs that is hundreds of 4K
    // frames, and libavcodec defaults to a single thread.
    set_automatic_thread_count(&mut decoder_context);

    let duration = if stream_duration != ffmpeg::ffi::AV_NOPTS_VALUE && stream_duration > 0 {
        stream_duration
    } else {
        let container_duration = input_context.duration();
        if container_duration <= 0 {
            return Err(anyhow!("input duration is unavailable"));
        }
        container_duration.rescale(rescale::TIME_BASE, time_base)
    };

    let targets = spread_probe_timestamps(stream_start, duration, probe_count);
    if targets.is_empty() {
        return Err(anyhow!("no crop probe timestamps could be generated"));
    }

    let mut decoder = decoder_context
        .decoder()
        .video()
        .context("failed to open crop probe decoder")?;
    let target_w = if downscale > 1 {
        (decoder.width() / downscale).max(2) & !1
    } else {
        decoder.width()
    };
    let target_h = if downscale > 1 {
        (decoder.height() / downscale).max(2) & !1
    } else {
        decoder.height()
    };
    let need_scaler = decoder.format() != format::Pixel::YUV420P10LE || downscale > 1;
    let mut scaler = if need_scaler {
        Some(
            software::scaling::Context::get(
                decoder.format(),
                decoder.width(),
                decoder.height(),
                format::Pixel::YUV420P10LE,
                target_w,
                target_h,
                software::scaling::Flags::FAST_BILINEAR,
            )
            .context("failed to create crop probe scaling context")?,
        )
    } else {
        None
    };

    let mut candidates = Vec::with_capacity(targets.len());
    let mut seek_failures = 0usize;

    for target in targets {
        let seek_timestamp = target.rescale(time_base, rescale::TIME_BASE);
        if input_context
            .seek(seek_timestamp, ..seek_timestamp)
            .is_err()
        {
            seek_failures += 1;
            continue;
        }
        decoder.flush();

        let mut decoded_frame = frame::Video::empty();
        let mut scaled_frame = frame::Video::empty();
        let mut decoded_after_target = 0usize;
        let mut candidate = None;

        {
            // Returns true once this probe is finished: a usable frame, or the frame limit.
            let mut consider = |decoded: &frame::Video| -> Result<bool> {
                if decoded
                    .timestamp()
                    .is_some_and(|timestamp| timestamp < target)
                {
                    return Ok(false);
                }

                decoded_after_target += 1;
                let analysis_frame = if let Some(ref mut scaler) = scaler {
                    scaler
                        .run(decoded, &mut scaled_frame)
                        .context("failed to scale crop probe frame")?;
                    &scaled_frame
                } else {
                    decoded
                };

                if is_frame_usable_for_crop(analysis_frame) {
                    candidate = Some(detect_crop(analysis_frame));
                    return Ok(true);
                }
                Ok(decoded_after_target >= MAX_DECODED_FRAMES_PER_PROBE)
            };

            let mut finished = false;
            'packets: for (stream, packet) in input_context.packets() {
                if stream.index() != stream_index {
                    continue;
                }

                decoder
                    .send_packet(&packet)
                    .context("failed to send crop probe packet to decoder")?;

                while decoder.receive_frame(&mut decoded_frame).is_ok() {
                    if consider(&decoded_frame)? {
                        finished = true;
                        break 'packets;
                    }
                }
            }

            // End of file: the decoder still holds its last frames (reordering delay, and more
            // with frame threading) until it is drained. The next probe's flush resets it.
            if !finished && decoder.send_eof().is_ok() {
                while decoder.receive_frame(&mut decoded_frame).is_ok() {
                    if consider(&decoded_frame)? {
                        break;
                    }
                }
            }
        }

        if let Some(candidate) = candidate {
            candidates.push(candidate);
        }
    }

    vote_crop_candidates(&candidates, CROP_EDGE_TOLERANCE).ok_or_else(|| {
        anyhow!(
            "crop probing found no usable frames ({} seek failures)",
            seek_failures
        )
    })
}

/// Native video information extraction using ffmpeg-next.
///
/// This function replaces the external ffprobe process with native FFmpeg library calls
/// to extract essential video metadata needed for analysis.
///
/// # Arguments
/// * `source` - The input video file
///
/// # Returns
/// `Result<(VideoInfo, format::context::Input)>` - (video metadata, input_context)
pub fn get_native_video_info(source: &MediaSource) -> Result<(VideoInfo, format::context::Input)> {
    // Initialize FFmpeg
    ffmpeg::init().context("Failed to initialize FFmpeg")?;
    // Silence per-NAL decoder chatter (e.g. "Skipping NAL unit 63" for every DV RPU NAL,
    // logged at INFO) that would otherwise flood stderr and tear the progress bar.
    ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Warning);

    // Open input file
    let input_context = source.open().context("Failed to open input video file")?;

    // Find the best video stream
    let video_stream = input_context
        .streams()
        .best(media::Type::Video)
        .context("No video stream found in input file")?;

    let decoder_context = codec::context::Context::from_parameters(video_stream.parameters())
        .context("Failed to create decoder context")?;
    // SAFETY: decoder_context is valid and as_ptr() returns a non-null pointer.
    // We only read the color_trc field which is a simple integer value.
    // The pointer dereference is safe because Context guarantees the underlying
    // AVCodecContext is valid for the lifetime of the Context object.
    let stream_transfer =
        unsafe { color::TransferCharacteristic::from((*decoder_context.as_ptr()).color_trc) };
    let frame_tags = first_frame_tags(source);
    source.check()?;
    let transfer_characteristic =
        resolve_transfer(stream_transfer, frame_tags.map(|(transfer, _)| transfer));
    if transfer_characteristic != stream_transfer {
        println!(
            "Transfer tag: stream reports {}, decoded frames report {} (alternative-transfer SEI or container colour tag); using {}.",
            stream_transfer.name().unwrap_or("unspecified"),
            transfer_characteristic.name().unwrap_or("unspecified"),
            transfer_characteristic.name().unwrap_or("unspecified"),
        );
    }
    let decoder = decoder_context
        .decoder()
        .video()
        .context("Failed to create video decoder")?;
    let width = decoder.width();
    let height = decoder.height();
    let color_range = decoder.color_range();
    let color_space = decoder.color_space();
    let chroma_location = resolve_chroma_location(
        decoder.chroma_location(),
        frame_tags.map(|(_, location)| location),
    );

    // Try multiple methods to estimate frame count
    let frame_count = {
        // Method 1: Try to get nb_frames directly from the stream
        let nb_frames = video_stream.frames();
        if nb_frames > 0 {
            Some(nb_frames as u32)
        } else {
            // Method 2: Calculate from stream duration and frame rate
            let stream_duration = video_stream.duration();
            if stream_duration != ffmpeg::ffi::AV_NOPTS_VALUE && stream_duration > 0 {
                let time_base = video_stream.time_base();
                let avg_frame_rate = video_stream.avg_frame_rate();

                if avg_frame_rate.numerator() > 0 && avg_frame_rate.denominator() > 0 {
                    let duration_seconds = (stream_duration as f64) * f64::from(time_base);
                    let fps =
                        avg_frame_rate.numerator() as f64 / avg_frame_rate.denominator() as f64;
                    Some((duration_seconds * fps) as u32)
                } else {
                    None
                }
            } else {
                // Method 3: Calculate from container duration and frame rate
                let container_duration = input_context.duration();
                if container_duration > 0 {
                    let avg_frame_rate = video_stream.avg_frame_rate();
                    if avg_frame_rate.numerator() > 0 && avg_frame_rate.denominator() > 0 {
                        // Duration is in AV_TIME_BASE units (microseconds)
                        let duration_seconds = container_duration as f64 / 1_000_000.0;
                        let fps =
                            avg_frame_rate.numerator() as f64 / avg_frame_rate.denominator() as f64;
                        Some((duration_seconds * fps) as u32)
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        }
    };

    let transfer_function = TransferFunction::from(transfer_characteristic);
    let transfer_label = transfer_characteristic
        .name()
        .unwrap_or("unspecified")
        .to_string();

    println!("Native video info: {}x{}", width, height);
    if let Some(frames) = frame_count {
        println!("Estimated frames: {}", frames);
    }
    println!(
        "Transfer function: {} ({})",
        transfer_label, transfer_function
    );
    let info = VideoInfo {
        width,
        height,
        total_frames: frame_count,
        transfer_function,
        color_range,
        color_space,
        chroma_location,
    };

    Ok((info, input_context))
}

/// Transfer characteristic and chroma location of the first decoded frame, from a short
/// separate decode.
///
/// FFmpeg's HEVC decoder applies the alternative transfer characteristics SEI (broadcast HLG
/// often signals BT.2020 in the VUI and HLG in that SEI) and keeps a container colour tag when
/// the VUI carries none. The stream-level tag misses both, so the frame-level value is preferred.
fn first_frame_tags(
    source: &MediaSource,
) -> Option<(color::TransferCharacteristic, chroma::Location)> {
    let mut input = source.open().ok()?;
    let stream = input.streams().best(media::Type::Video)?;
    let index = stream.index();
    let mut decoder = codec::context::Context::from_parameters(stream.parameters())
        .ok()?
        .decoder()
        .video()
        .ok()?;
    let mut decoded = frame::Video::empty();
    for (packet_stream, packet) in input.packets() {
        if packet_stream.index() != index || decoder.send_packet(&packet).is_err() {
            continue;
        }
        if decoder.receive_frame(&mut decoded).is_ok() {
            return Some((
                decoded.color_transfer_characteristic(),
                decoded.chroma_location(),
            ));
        }
    }
    decoder.send_eof().ok()?;
    decoder.receive_frame(&mut decoded).ok()?;
    Some((
        decoded.color_transfer_characteristic(),
        decoded.chroma_location(),
    ))
}

/// Pick the chroma location: a decoded frame's specified value (the HEVC VUI, which the decoder
/// applies) wins, then the stream's (container or probed codec parameters).
fn resolve_chroma_location(
    stream: chroma::Location,
    frame: Option<chroma::Location>,
) -> chroma::Location {
    match frame {
        Some(frame) if frame != chroma::Location::Unspecified => frame,
        _ => stream,
    }
}

/// The upsampling position the HLG decode uses for a signalled chroma location, and whether the
/// analyzer models that location. Unspecified means type 0 (left), the H.265 default; a location
/// it does not model (centre, top, bottom) is decoded as left.
pub fn chroma_siting(location: chroma::Location) -> (ChromaSiting, bool) {
    match location {
        chroma::Location::Unspecified | chroma::Location::Left => (ChromaSiting::Left, true),
        chroma::Location::TopLeft => (ChromaSiting::TopLeft, true),
        chroma::Location::Center
        | chroma::Location::Top
        | chroma::Location::BottomLeft
        | chroma::Location::Bottom => (ChromaSiting::Left, false),
    }
}

/// Pick the transfer to analyze with: a decoded frame's PQ/HLG tag wins, then the stream's
/// PQ/HLG tag, then the stream tag as-is (so non-HDR input is still refused).
fn resolve_transfer(
    stream: color::TransferCharacteristic,
    frame: Option<color::TransferCharacteristic>,
) -> color::TransferCharacteristic {
    let is_hdr = |transfer: color::TransferCharacteristic| {
        matches!(
            TransferFunction::from(transfer),
            TransferFunction::Pq | TransferFunction::Hlg
        )
    };
    match frame {
        Some(frame) if is_hdr(frame) => frame,
        _ => stream,
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use ffmpeg_next as ffmpeg;

    use ffmpeg_next::util::color::TransferCharacteristic;

    use ffmpeg_next::util::chroma::Location;

    use super::{
        chroma_siting, resolve_chroma_location, resolve_transfer, select_cuda_format,
        spread_probe_timestamps, TransferFunction,
    };
    use crate::analysis::hlg::ChromaSiting;

    #[test]
    fn frame_chroma_location_overrides_the_stream_and_maps_to_a_siting() {
        assert_eq!(
            resolve_chroma_location(Location::Left, Some(Location::TopLeft)),
            Location::TopLeft
        );
        // An unspecified frame value keeps the stream's.
        assert_eq!(
            resolve_chroma_location(Location::TopLeft, Some(Location::Unspecified)),
            Location::TopLeft
        );
        assert_eq!(
            resolve_chroma_location(Location::Unspecified, None),
            Location::Unspecified
        );
        assert_eq!(
            chroma_siting(Location::Unspecified),
            (ChromaSiting::Left, true)
        );
        assert_eq!(chroma_siting(Location::Left), (ChromaSiting::Left, true));
        assert_eq!(
            chroma_siting(Location::TopLeft),
            (ChromaSiting::TopLeft, true)
        );
        assert_eq!(chroma_siting(Location::Center), (ChromaSiting::Left, false));
    }

    #[test]
    fn frame_level_hdr_transfer_overrides_the_stream_tag() {
        use TransferCharacteristic::*;
        // Broadcast HLG: VUI says BT.2020 10-bit, the alternative-transfer SEI says HLG.
        assert_eq!(
            resolve_transfer(BT2020_10, Some(ARIB_STD_B67)),
            ARIB_STD_B67
        );
        // Container-only colour tag: the stream reads unspecified, frames carry HLG.
        assert_eq!(
            resolve_transfer(Unspecified, Some(ARIB_STD_B67)),
            ARIB_STD_B67
        );
        // A non-HDR frame tag never overrides the stream tag.
        assert_eq!(resolve_transfer(SMPTE2084, Some(Unspecified)), SMPTE2084);
        assert_eq!(resolve_transfer(BT709, Some(BT709)), BT709);
        assert_eq!(resolve_transfer(BT2020_10, None), BT2020_10);
    }

    #[test]
    fn transfer_mapping_accepts_only_hdr_curves() {
        assert_eq!(
            TransferFunction::from(TransferCharacteristic::SMPTE2084),
            TransferFunction::Pq
        );
        assert_eq!(
            TransferFunction::from(TransferCharacteristic::ARIB_STD_B67),
            TransferFunction::Hlg
        );
        assert_eq!(
            TransferFunction::from(TransferCharacteristic::Unspecified),
            TransferFunction::Unknown
        );
        assert!(matches!(
            TransferFunction::from(TransferCharacteristic::BT2020_10),
            TransferFunction::Unsupported(_)
        ));
        assert!(matches!(
            TransferFunction::from(TransferCharacteristic::BT2020_12),
            TransferFunction::Unsupported(_)
        ));
        assert!(matches!(
            TransferFunction::from(TransferCharacteristic::BT709),
            TransferFunction::Unsupported(_)
        ));
    }

    #[test]
    fn probe_timestamps_span_the_middle_seventy_percent() {
        assert_eq!(
            spread_probe_timestamps(1_000, 10_000, 7),
            vec![2_500, 3_666, 4_833, 6_000, 7_166, 8_333, 9_500]
        );
    }

    #[test]
    fn one_probe_targets_the_midpoint() {
        assert_eq!(spread_probe_timestamps(200, 1_000, 1), vec![700]);
    }

    #[test]
    fn cuda_format_callback_selects_cuda_when_offered() {
        let formats = [
            ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_P010LE,
            ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_CUDA,
            ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_NONE,
        ];
        let selected = unsafe { select_cuda_format(ptr::null_mut(), formats.as_ptr()) };
        assert_eq!(selected, ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_CUDA);
    }

    #[test]
    fn only_a_host_frame_of_the_hwdevice_decoder_is_a_software_decode() {
        assert!(!super::decoded_in_software(
            "hevc",
            ffmpeg::format::Pixel::CUDA
        ));
        assert!(super::decoded_in_software(
            "hevc",
            ffmpeg::format::Pixel::YUV420P10LE
        ));
        assert!(!super::decoded_in_software(
            "hevc_cuvid",
            ffmpeg::format::Pixel::P010LE
        ));
    }

    #[test]
    fn cuda_format_callback_uses_software_fallback_when_cuda_is_missing() {
        let formats = [
            ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_YUV420P10LE,
            ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_NONE,
        ];
        let selected = unsafe { select_cuda_format(ptr::null_mut(), formats.as_ptr()) };
        assert_eq!(selected, ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_YUV420P10LE);
    }
}

/// Set up hardware-accelerated decoder based on the specified acceleration type.
///
/// # Arguments
/// * `parameters` - Stream codec parameters copied into each attempted decoder
/// * `hwaccel` - Hardware acceleration type ("cuda", "vaapi", "videotoolbox")
/// * `require_gpu` - Return an error instead of the software decoder (`--require-gpu`)
///
/// # Returns
/// `Result<codec::decoder::Video>` - Configured hardware decoder
pub fn setup_hardware_decoder(
    parameters: &codec::Parameters,
    hwaccel: &str,
    require_gpu: bool,
) -> Result<codec::decoder::Video> {
    match hwaccel {
        "cuda" => match open_cuda_hwdevice_decoder(parameters) {
            Ok(decoder) => {
                println!("CUDA NVDEC active through FFmpeg AVHWDeviceContext");
                Ok(decoder)
            }
            Err(hwdevice_error) => {
                eprintln!(
                    "CUDA hwdevice decoder unavailable ({hwdevice_error:#}); trying hevc_cuvid"
                );
                match open_cuvid_decoder(parameters) {
                    Ok(decoder) => {
                        println!("CUDA decode active through hevc_cuvid fallback");
                        Ok(decoder)
                    }
                    Err(cuvid_error) if require_gpu => {
                        Err(cuvid_error.context("--require-gpu: no NVDEC decoder could be opened"))
                    }
                    Err(cuvid_error) => {
                        eprintln!(
                            "hevc_cuvid unavailable ({cuvid_error:#}); falling back to software decode"
                        );
                        open_software_decoder(parameters)
                    }
                }
            }
        },
        other if require_gpu => Err(anyhow::anyhow!(
            "--require-gpu: --hwaccel {other} decodes in software; only cuda decodes on the GPU"
        )),
        "vaapi" | "videotoolbox" => {
            // For VAAPI and VideoToolbox, we'll use software decoding for now
            // as hardware acceleration setup is more complex and requires device contexts
            println!(
                "Hardware acceleration {} requested, using software decoder for now",
                hwaccel
            );
            open_software_decoder(parameters)
        }
        _ => {
            println!(
                "Unknown hardware acceleration type '{}', using software decoder",
                hwaccel
            );
            open_software_decoder(parameters)
        }
    }
}

/// Whether `frame` came from a decoder that fell back to software: the CUDA hwdevice decoder
/// hands out CUDA frames, unless FFmpeg negotiated a software format because NVDEC does not
/// support the stream ([`select_cuda_format`]). `hevc_cuvid` decodes on the GPU into host frames.
fn decoded_in_software(decoder_name: &str, frame: format::Pixel) -> bool {
    frame != format::Pixel::CUDA && !decoder_name.ends_with("_cuvid")
}

/// `--require-gpu` on a decoded frame: an error when FFmpeg decoded it in software, which an opened
/// decoder does not rule out ([`decoded_in_software`]).
pub fn refuse_software_frame(decoder_name: &str, frame: &frame::Video) -> Result<()> {
    if decoded_in_software(decoder_name, frame.format()) {
        return Err(anyhow::anyhow!(
            "--require-gpu: NVDEC does not decode this stream; FFmpeg decoded it in software ({:?})",
            frame.format()
        ));
    }
    Ok(())
}

/// The name of the codec behind an opened decoder, empty when it has none.
pub fn decoder_name(decoder: &codec::decoder::Video) -> String {
    let codec = decoder.codec();
    codec.map_or_else(String::new, |codec| codec.name().to_owned())
}

/// Codec extradata of a stream (`hvcC` for HEVC in MKV/MP4), empty when there is none.
pub fn codec_extradata(parameters: &codec::Parameters) -> Vec<u8> {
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

pub fn open_software_decoder(parameters: &codec::Parameters) -> Result<codec::decoder::Video> {
    let mut context = codec::context::Context::from_parameters(parameters.clone())
        .context("Failed to create software decoder context")?;
    set_automatic_thread_count(&mut context);
    context
        .decoder()
        .video()
        .context("Failed to create software decoder")
}

fn set_automatic_thread_count(context: &mut codec::context::Context) {
    // SAFETY: context owns a live AVCodecContext and thread_count is a plain integer field.
    unsafe {
        (*context.as_mut_ptr()).thread_count = 0;
    }
}

/// `AV_CUDA_USE_PRIMARY_CONTEXT` from hwcontext_cuda.h (public API, value stable since
/// FFmpeg 4.4). Defined here because ffmpeg-sys binds that header only when the CUDA
/// headers are present at build time.
const AV_CUDA_USE_PRIMARY_CONTEXT: i32 = 1;

unsafe extern "C" fn select_cuda_format(
    _context: *mut ffmpeg::ffi::AVCodecContext,
    formats: *const ffmpeg::ffi::AVPixelFormat,
) -> ffmpeg::ffi::AVPixelFormat {
    if formats.is_null() {
        return ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_NONE;
    }

    // Preserve FFmpeg's first software choice so decode can continue if a device
    // reinitialization causes CUDA to disappear from a later negotiation.
    let fallback = unsafe { *formats };
    let mut current = formats;
    loop {
        // SAFETY: FFmpeg guarantees a valid AV_PIX_FMT_NONE-terminated array for get_format.
        let pixel_format = unsafe { *current };
        if pixel_format == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_NONE {
            return fallback;
        }
        if pixel_format == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_CUDA {
            return pixel_format;
        }
        // SAFETY: the list is terminated by AV_PIX_FMT_NONE, checked above.
        current = unsafe { current.add(1) };
    }
}

fn open_cuda_hwdevice_decoder(parameters: &codec::Parameters) -> Result<codec::decoder::Video> {
    let decoder = codec::decoder::find(parameters.id())
        .context("No decoder is registered for the input codec")?;
    let supports_cuda = unsafe {
        let mut index = 0;
        let mut found = false;
        loop {
            let config = ffmpeg::ffi::avcodec_get_hw_config(decoder.as_ptr(), index);
            if config.is_null() {
                break;
            }
            let config = &*config;
            let uses_device_context =
                config.methods & ffmpeg::ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32 != 0;
            if uses_device_context
                && config.device_type == ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA
                && config.pix_fmt == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_CUDA
            {
                found = true;
                break;
            }
            index += 1;
        }
        found
    };
    if !supports_cuda {
        return Err(anyhow::anyhow!(
            "decoder '{}' does not advertise CUDA hwdevice support",
            decoder.name()
        ));
    }

    let mut context = codec::context::Context::new_with_codec(decoder);
    context
        .set_parameters(parameters.clone())
        .context("Failed to copy codec parameters into CUDA decoder")?;
    set_automatic_thread_count(&mut context);

    unsafe {
        let codec_context = context.as_mut_ptr();
        (*codec_context).get_format = Some(select_cuda_format);

        // Share the device's primary context with the CUDA analyzer, so decoded surfaces
        // can be analyzed in place (`GpuAnalyzer::analyze_device`). The analyzer is created
        // first and sets the primary-context flags FFmpeg requires for this.
        let mut device_context = ptr::null_mut();
        let status = ffmpeg::ffi::av_hwdevice_ctx_create(
            &mut device_context,
            ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
            ptr::null(),
            ptr::null_mut(),
            AV_CUDA_USE_PRIMARY_CONTEXT,
        );
        if status < 0 || device_context.is_null() {
            if !device_context.is_null() {
                ffmpeg::ffi::av_buffer_unref(&mut device_context);
            }
            return Err(anyhow::anyhow!(
                "av_hwdevice_ctx_create(CUDA) failed with FFmpeg error {status}"
            ));
        }

        let decoder_reference = ffmpeg::ffi::av_buffer_ref(device_context);
        ffmpeg::ffi::av_buffer_unref(&mut device_context);
        if decoder_reference.is_null() {
            return Err(anyhow::anyhow!(
                "failed to retain the CUDA AVHWDeviceContext"
            ));
        }
        (*codec_context).hw_device_ctx = decoder_reference;
    }

    context
        .decoder()
        .video()
        .context("Failed to open CUDA hwdevice decoder")
}

fn open_cuvid_decoder(parameters: &codec::Parameters) -> Result<codec::decoder::Video> {
    let cuda_decoder =
        codec::decoder::find_by_name("hevc_cuvid").context("FFmpeg does not provide hevc_cuvid")?;
    let mut context = codec::context::Context::new_with_codec(cuda_decoder);
    context
        .set_parameters(parameters.clone())
        .context("Failed to copy codec parameters into hevc_cuvid")?;
    set_automatic_thread_count(&mut context);
    context
        .decoder()
        .video()
        .context("Failed to open hevc_cuvid")
}

/// Download an AV_PIX_FMT_CUDA frame to system memory (typically as P010LE).
pub fn transfer_hardware_frame(source: &frame::Video) -> Result<frame::Video> {
    if source.format() != format::Pixel::CUDA {
        return Err(anyhow::anyhow!(
            "hardware transfer requires an AV_PIX_FMT_CUDA frame"
        ));
    }

    let mut destination = frame::Video::empty();
    let status = unsafe {
        ffmpeg::ffi::av_hwframe_transfer_data(destination.as_mut_ptr(), source.as_ptr(), 0)
    };
    if status < 0 {
        return Err(anyhow::anyhow!(
            "av_hwframe_transfer_data failed with FFmpeg error {status}"
        ));
    }
    Ok(destination)
}
