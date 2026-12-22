use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

use super::probe::video_tracks;
use super::{
    find_measurements_file, get_ffprobe_json, get_ffprobe_video_json, get_mediainfo_json,
    read_with_ffprobe, HdrFormat,
};
use crate::film::Film;
use crate::rpu_check::{self, RpuFormatKind};
use crate::rpu_guard;

pub fn check_hdr_format<'a>(film: impl Into<Film<'a>>) -> HdrFormat {
    let film = film.into();
    // 1. MediaInfo checks. Some HLG MKVs expose HLG only as
    // transfer_characteristics_Original while HDR_Format remains empty.
    let mut mi_hints = mediainfo_video_text(film, "%HDR_Format%/%HDR_Format_Compatibility%");

    if let Ok(json) = get_mediainfo_json(film) {
        append_mediainfo_video_hints(&json, &mut mi_hints);
    }

    // Check for Dolby Vision Profile 7 FEL (dual layer)
    // MediaInfo shows "dvhe.07" or "Dolby Vision, Version 1.0, Profile 7"
    let mi_dv_text = mediainfo_dolby_vision_fields(film);

    // Detect Dolby Vision before generic HDR10/PQ fallback.
    let mi_codec = mediainfo_video_text(film, "%CodecID%");
    let dv_probe = format!("{} / {} / {}", mi_hints, mi_dv_text, mi_codec).to_lowercase();

    hdr_format_from_probes(film, &mi_hints, &dv_probe)
}

/// What MediaInfo prints for `--Inform=Video;<template>`: the template once per video track, with
/// each `%Field%` filled in; empty when MediaInfo does not run. For an address it is filled from
/// the answer already there, so MediaInfo reads the film once.
fn mediainfo_video_text(film: Film<'_>, template: &str) -> String {
    if film.address().is_some() {
        return get_mediainfo_json(film).map_or_else(
            |_| String::new(),
            |json| {
                video_tracks(&json)
                    .map(|track| fill_template(template, track))
                    .collect()
            },
        );
    }
    match Command::new("mediainfo")
        .args([&format!("--Inform=Video;{template}"), film.path()])
        .output()
    {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(_) => String::new(),
    }
}

/// Whether FFmpeg is asked for the film's RPUs. Only HEVC has them here, and a copy of another codec
/// fails as a read through the address would.
fn may_have_rpus(film: Film<'_>) -> bool {
    film.address().is_none() || mediainfo_video_text(film, "%Format%").contains("HEVC")
}

/// `template` for one track of MediaInfo's JSON, as `--Inform` fills it: `%Field%` is the field's
/// text or nothing, and `\n` a line break.
pub(super) fn fill_template(template: &str, track: &Value) -> String {
    let parts = template.split('%').enumerate();
    let filled: String = parts
        .map(|(index, part)| match index % 2 {
            0 => part,
            _ => track.get(part).and_then(Value::as_str).unwrap_or_default(),
        })
        .collect();
    filled.replace("\\n", "\n")
}

/// The rest of [`check_hdr_format`], from what MediaInfo said: `mi_hints` (format and transfer) and
/// `dv_probe` (those hints with the Dolby Vision fields and the codec, lowercased). MediaInfo
/// versions differ in what they say about one file (26.12 names Dolby Vision in a raw stream, 26.01
/// does not), so tests pass both texts themselves.
pub(super) fn hdr_format_from_probes<'a>(
    film: impl Into<Film<'a>>,
    mi_hints: &str,
    dv_probe: &str,
) -> HdrFormat {
    let film = film.into();
    if dv_probe.contains("dvhe") || dv_probe.contains("dolby vision") {
        if dv_probe.contains("dvhe.08") || dv_probe.contains("profile 8") {
            let rpu = probe_rpu_kind(film, "the configuration record's Profile 8 is kept");
            let (format, warning) = route_profile8_record(rpu);
            if let Some(warning) = warning {
                crate::progress::print_warn(&warning);
            }
            return format;
        }

        if dv_probe.contains("dvhe.07") || dv_probe.contains("profile 7") {
            return probe_rpu_kind(film, "it is refused").unwrap_or(HdrFormat::DolbyVisionFel);
        }
    }

    if let Some(dv_format) = sniff_dolby_vision_rpu(film) {
        return dv_format;
    }

    let measurements = find_measurements_file(Path::new(film.path())).is_some();

    if let Some(format) = classify_hdr_hints(mi_hints, measurements) {
        return format;
    }

    // 2. Fallback to ffprobe when MediaInfo is missing or names no HDR format.
    ffprobe_hdr_format(film, measurements).unwrap_or(HdrFormat::Unsupported)
}

/// MediaInfo's HDR format, profile and level of the video track (`dvhe.08`, "Dolby Vision, Version
/// 1.0, Profile 7"); empty when MediaInfo does not run. MediaInfo takes them from the track's
/// configuration record and, since 26.12, from the RPUs of a stream without one.
fn mediainfo_dolby_vision_fields(film: Film<'_>) -> String {
    mediainfo_video_text(film, "%HDR_Format%/%HDR_Format_Profile%/%HDR_Format_Level%")
}

/// True when MediaInfo reads a Dolby Vision configuration record for the first video track. `mkvdovi
/// manifest` asks when ffprobe reads none (ROADMAP WS4.9): an older ffprobe does not read it from
/// Matroska, while MediaInfo does.
pub fn mediainfo_reads_dolby_vision_record<'a>(film: impl Into<Film<'a>>) -> bool {
    states_dolby_vision_version(&mediainfo_video_text(
        film.into(),
        "%HDR_Format%|%HDR_Format_Version%\\n",
    ))
}

/// Whether the first line of `formats|versions` (one line per video track) gives Dolby Vision a
/// version. The first track is the one ffprobe is asked about. Only the configuration record
/// has one (`dv_version_major`.`dv_version_minor`). MediaInfo 26.12 also names Dolby Vision from the
/// RPUs alone, with every other field filled and the version empty. Both lists use the same order:
/// `Dolby Vision / SMPTE ST 2094 App 4| / 1` is HDR10+ version 1 and a Dolby Vision without one.
pub(super) fn states_dolby_vision_version(text: &str) -> bool {
    text.lines()
        .next()
        .and_then(|track| track.split_once('|'))
        .is_some_and(|(formats, versions)| {
            formats
                .split('/')
                .zip(versions.split('/'))
                .any(|(format, version)| {
                    format.to_lowercase().contains("dolby vision") && !version.trim().is_empty()
                })
        })
}

/// What a sample of a Dolby Vision input's RPUs says (`mkvdovi manifest`, ROADMAP WS4.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RpuSample {
    /// The first sampled RPU's `dovi_profile`.
    pub profile: u8,
    /// Some sampled RPU carries CM v4.0 metadata. The NuvioTV fork's `upgrade_cm_v40` applies the
    /// same test (`cmv40_metadata` present) to keep an RPU as it is.
    pub cm_v40: bool,
}

/// The RPU sample [`probe_rpu_kind`] reads (`rpu_check::extract_rpu_sample`), parsed through the
/// E15.1 guard. `None` when no RPU could be read or parsed.
pub fn sample_rpus<'a>(film: impl Into<Film<'a>>) -> Option<RpuSample> {
    let film = film.into();
    if !may_have_rpus(film) {
        return None;
    }
    let mut temp_dir = std::env::temp_dir();
    temp_dir.push(format!("mkvdovi_rpu_sample_{}", std::process::id()));
    fs::create_dir_all(&temp_dir).ok()?;
    let rpus = rpu_check::extract_rpu_sample(film, &temp_dir)
        .ok()
        .and_then(|rpu| rpu_guard::parse_source_rpu_file(&rpu).ok());
    let _ = fs::remove_dir_all(&temp_dir);
    let rpus = rpus?;
    Some(RpuSample {
        profile: rpus.first()?.dovi_profile,
        cm_v40: rpus.iter().any(|rpu| {
            rpu.vdr_dm_data
                .as_ref()
                .is_some_and(|dm| dm.cmv40_metadata.is_some())
        }),
    })
}

/// HDR format of the first video stream from ffprobe's transfer tags: HLG when
/// [`ffprobe_indicates_hlg`], else what [`classify_hdr_hints`] makes of its stream-level
/// `color_transfer`. Only that stream counts: the conversion extracts `0:v:0`.
pub(super) fn ffprobe_hdr_format<'a>(
    film: impl Into<Film<'a>>,
    measurements: bool,
) -> Option<HdrFormat> {
    let film = film.into();
    let json = get_ffprobe_json(film).ok();
    if ffprobe_indicates_hlg(film, json.as_ref()) {
        return Some(HdrFormat::Hlg);
    }
    classify_hdr_hints(first_video_transfer(json.as_ref()?)?, measurements)
}

/// True when ffprobe reports HLG for the first video stream: its stream-level `color_transfer`
/// in `json`, or else its first decoded frame's ([`first_frame_color_transfer`]). The stream
/// level usually carries the HEVC VUI value (e.g. `bt2020-10` or `bt709` in broadcast HLG), so it
/// misses HLG signalled only through the alternative transfer characteristics SEI, which FFmpeg
/// applies to decoded frames. Whether ffprobe also shows the SEI value at stream level depends on
/// the file and container.
pub(super) fn ffprobe_indicates_hlg<'a>(film: impl Into<Film<'a>>, json: Option<&Value>) -> bool {
    json.and_then(first_video_transfer)
        .is_some_and(hints_indicate_hlg)
        || first_frame_color_transfer(film).is_some_and(|transfer| hints_indicate_hlg(&transfer))
}

/// Stream-level `color_transfer` of the first video stream (ffmpeg's `v:0`) in ffprobe
/// `-show_streams` JSON.
pub(super) fn first_video_transfer(json: &Value) -> Option<&str> {
    json.get("streams")?
        .as_array()?
        .iter()
        .find(|stream| stream.get("codec_type").and_then(Value::as_str) == Some("video"))?
        .get("color_transfer")?
        .as_str()
}

pub(super) fn append_mediainfo_video_hints(json: &Value, hints: &mut String) {
    let Some(tracks) = json
        .get("media")
        .and_then(|m| m.get("track"))
        .and_then(|t| t.as_array())
    else {
        return;
    };

    for track in tracks {
        if track.get("@type").and_then(|s| s.as_str()) != Some("Video") {
            continue;
        }

        let Some(fields) = track.as_object() else {
            continue;
        };

        for (key, value) in fields {
            let key_lower = key.to_ascii_lowercase();
            if !(key_lower.contains("hdr") || key_lower.contains("transfer_characteristics")) {
                continue;
            }

            if let Some(value) = value.as_str() {
                hints.push('\n');
                hints.push_str(value);
            }
        }
    }
}

/// True when MediaInfo/ffprobe transfer hints name HLG (ARIB STD-B67).
pub(super) fn hints_indicate_hlg(hints: &str) -> bool {
    let hints = hints.to_uppercase();
    hints.contains("HLG") || hints.contains("ARIB")
}

/// True when the input's video track uses (or declares compatibility with) the HLG transfer,
/// e.g. the base layer of a Dolby Vision Profile 8.4 file. MediaInfo first, ffprobe fallback.
/// Transfer tag of the first decoded video frame as ffprobe reports it. It reflects the HEVC
/// VUI plus the alternative transfer characteristics SEI, not the MKV colour element.
pub fn first_frame_color_transfer<'a>(film: impl Into<Film<'a>>) -> Option<String> {
    let mut command = Command::new("ffprobe");
    command.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-read_intervals",
        "%+#1",
        "-show_entries",
        "frame=color_transfer",
        "-of",
        "default=nw=1:nk=1",
    ]);
    read_with_ffprobe(film.into(), &mut command)
        .ok()?
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// True for an HLG input whose HEVC bitstream does not signal HLG itself, neither in the VUI nor
/// through the alternative transfer SEI (for example HLG tagged only in the MKV colour element).
/// mkvmerge derives the Dolby Vision compatibility ID from the bitstream, so such a stream needs
/// its VUI rewritten to keep ID 4 (HLG). Returns false when ffprobe is unavailable.
pub fn hlg_bitstream_lacks_transfer(input_file: &str) -> bool {
    first_frame_color_transfer(input_file).is_some_and(|transfer| transfer != "arib-std-b67")
}

pub fn has_hlg_transfer(input_file: &str) -> bool {
    let mut hints = String::new();
    if let Ok(json) = get_mediainfo_json(input_file) {
        append_mediainfo_video_hints(&json, &mut hints);
    }
    if hints_indicate_hlg(&hints) {
        return true;
    }
    let json = get_ffprobe_json(input_file).ok();
    ffprobe_indicates_hlg(input_file, json.as_ref())
}

/// A colour field a Dolby Vision Profile 8.4 RPU fixes for its HLG base layer: the RPU's
/// `ycc_to_rgb` is limited-range BT.2020 non-constant-luminance, and the base layer is copied
/// bit-exact, so an input tagged otherwise decodes wrong on every Dolby Vision display. The
/// Profile 8.1 RPU of a PQ input has the same limited-range `ycc_to_rgb`, so `Range` also serves
/// the PQ check ([`pq_range_contract`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ColourField {
    Range,
    Matrix,
    Primaries,
}

impl ColourField {
    const ALL: [ColourField; 3] = [
        ColourField::Range,
        ColourField::Matrix,
        ColourField::Primaries,
    ];

    fn label(self) -> &'static str {
        match self {
            ColourField::Range => "range",
            ColourField::Matrix => "matrix",
            ColourField::Primaries => "primaries",
        }
    }

    /// What Profile 8.4 requires, and what an untagged field is assumed to be.
    fn requirement(self) -> &'static str {
        match self {
            ColourField::Range => "limited range",
            ColourField::Matrix => "BT.2020 non-constant-luminance matrix",
            ColourField::Primaries => "BT.2020 primaries",
        }
    }

    /// MediaInfo keys: the effective value (container or stream) and, when the two differ, the
    /// stream's own value.
    fn mediainfo_keys(self) -> [&'static str; 2] {
        match self {
            ColourField::Range => ["colour_range", "colour_range_Original"],
            ColourField::Matrix => ["matrix_coefficients", "matrix_coefficients_Original"],
            ColourField::Primaries => ["colour_primaries", "colour_primaries_Original"],
        }
    }

    fn ffprobe_key(self) -> &'static str {
        match self {
            ColourField::Range => "color_range",
            ColourField::Matrix => "color_space",
            ColourField::Primaries => "color_primaries",
        }
    }

    /// `Some(true)` for a value Profile 8.4 can describe, `Some(false)` for any other named value
    /// (including ones this list does not know, so they are shown rather than let through), and
    /// `None` for an untagged one. Accepts MediaInfo and ffprobe spellings.
    pub(super) fn conforms(self, value: &str) -> Option<bool> {
        let value = value.trim().to_ascii_lowercase();
        if matches!(value.as_str(), "" | "unknown" | "unspecified") {
            return None;
        }
        let accepted: &[&str] = match self {
            ColourField::Range => &["limited", "tv", "mpeg"],
            ColourField::Matrix => &["bt.2020 non-constant", "bt2020nc", "bt2020_ncl"],
            ColourField::Primaries => &["bt.2020", "bt2020"],
        };
        Some(accepted.contains(&value.as_str()))
    }
}

/// First track (MediaInfo) or stream (ffprobe) whose type field names video.
fn first_video_entry<'a>(
    json: &'a Value,
    list: &[&str],
    type_key: &str,
    video: &str,
) -> Option<&'a Value> {
    let mut entries = json;
    for key in list {
        entries = entries.get(key)?;
    }
    entries
        .as_array()?
        .iter()
        .find(|entry| entry.get(type_key).and_then(Value::as_str) == Some(video))
}

/// What every source says about one colour field.
#[derive(Debug, PartialEq, Eq)]
enum FieldVerdict {
    /// At least one source names a conforming value and none names another.
    Conforming,
    /// No source names a value.
    Untagged,
    /// Some source names a non-conforming value: `"<label>: <source> = <value>, …"`, listing
    /// every source of the field, so conflicting tags are reported, not resolved.
    Refused(String),
}

/// Resolve `field` from the MediaInfo video track (effective and `_Original` values), the ffprobe
/// video stream and, when given, the first decoded ffprobe video frame. The frame carries the
/// stream's own tag where the stream entry shows a container override.
fn resolve_colour_field(
    field: ColourField,
    mediainfo_video: Option<&Value>,
    ffprobe_video: Option<&Value>,
    ffprobe_frame: Option<&Value>,
) -> FieldVerdict {
    let mut observed: Vec<(String, String)> = Vec::new();
    for key in field.mediainfo_keys() {
        if let Some(value) = mediainfo_video.and_then(|track| track.get(key)?.as_str()) {
            observed.push((format!("MediaInfo {key}"), value.to_owned()));
        }
    }
    let key = field.ffprobe_key();
    if let Some(value) = ffprobe_video.and_then(|stream| stream.get(key)?.as_str()) {
        observed.push((format!("ffprobe {key}"), value.to_owned()));
    }
    if let Some(value) = ffprobe_frame.and_then(|frame| frame.get(key)?.as_str()) {
        observed.push((format!("ffprobe frame {key}"), value.to_owned()));
    }

    let verdicts: Vec<Option<bool>> = observed
        .iter()
        .map(|(_, value)| field.conforms(value))
        .collect();
    if verdicts.contains(&Some(false)) {
        let listing: Vec<String> = observed
            .iter()
            .map(|(source, value)| format!("{source} = {value}"))
            .collect();
        FieldVerdict::Refused(format!("{}: {}", field.label(), listing.join(", ")))
    } else if verdicts.contains(&Some(true)) {
        FieldVerdict::Conforming
    } else {
        FieldVerdict::Untagged
    }
}

/// The HLG input contract of Profile 8.4 (docs/HLG_COMPOSER.md section 11), from MediaInfo JSON
/// (`--Output=JSON`) and ffprobe JSON (`-show_streams`). Each field is resolved on its own from
/// every source, so a partial MediaInfo result does not keep ffprobe from filling the rest. Any
/// source naming a non-conforming value refuses, and the error lists every source and value of
/// that field, so conflicting tags are reported, not resolved. Untagged fields are accepted under
/// the Profile 8.4 assumption; the `Ok` value holds the warning that says so.
pub(super) fn hlg_colour_contract(
    mediainfo: Option<&Value>,
    ffprobe: Option<&Value>,
) -> Result<Vec<String>, String> {
    let mediainfo_video =
        mediainfo.and_then(|json| first_video_entry(json, &["media", "track"], "@type", "Video"));
    let ffprobe_video =
        ffprobe.and_then(|json| first_video_entry(json, &["streams"], "codec_type", "video"));

    let mut refusals = Vec::new();
    let mut untagged = Vec::new();
    for field in ColourField::ALL {
        match resolve_colour_field(field, mediainfo_video, ffprobe_video, None) {
            FieldVerdict::Conforming => {}
            FieldVerdict::Untagged => untagged.push(field),
            FieldVerdict::Refused(listing) => refusals.push(listing),
        }
    }

    let requirements: Vec<&str> = ColourField::ALL
        .iter()
        .map(|field| field.requirement())
        .collect();
    if !refusals.is_empty() {
        return Err(format!(
            "HLG input is tagged with colorimetry a Dolby Vision Profile 8.4 RPU cannot describe ({}; the base layer is copied unchanged). {}.",
            requirements.join(", "),
            refusals.join("; ")
        ));
    }
    if untagged.is_empty() {
        return Ok(Vec::new());
    }
    let labels: Vec<&str> = untagged.iter().map(|field| field.label()).collect();
    let assumed: Vec<&str> = untagged.iter().map(|field| field.requirement()).collect();
    Ok(vec![format!(
        "HLG input does not tag its colour {}; assuming {}, the only colorimetry a Profile 8.4 RPU describes. Check the source if it looks wrong.",
        labels.join(", "),
        assumed.join(", ")
    )])
}

/// Check an HLG input against the Profile 8.4 input contract before any extraction (see
/// [`hlg_colour_contract`]). One MediaInfo and one ffprobe call; a tool that fails contributes
/// nothing, and fields no source tags are accepted with a warning.
pub fn check_hlg_colour_contract<'a>(film: impl Into<Film<'a>>) -> Result<Vec<String>, String> {
    let film = film.into();
    let mediainfo = get_mediainfo_json(film).ok();
    let ffprobe = get_ffprobe_json(film).ok();
    hlg_colour_contract(mediainfo.as_ref(), ffprobe.as_ref())
}

/// The range contract of a PQ input whose Profile 8.1 RPU mkvdovi generates, from MediaInfo JSON
/// and ffprobe JSON with streams and frames (as [`get_ffprobe_video_json`] reads it). The analyzer
/// interprets samples as limited range, and the RPU's `ycc_to_rgb` is limited range while the base
/// layer is copied unchanged, so any source naming full range refuses. The first decoded frame
/// counts as a source: an MKV can override a full-range stream as limited in the container, and
/// ffprobe's stream entry then shows only the override. An untagged range is accepted silently:
/// HDR10 is limited range, and that is what the analyzer assumes.
pub(super) fn pq_range_contract(
    mediainfo: Option<&Value>,
    ffprobe: Option<&Value>,
) -> Result<(), String> {
    let mediainfo_video =
        mediainfo.and_then(|json| first_video_entry(json, &["media", "track"], "@type", "Video"));
    let ffprobe_video =
        ffprobe.and_then(|json| first_video_entry(json, &["streams"], "codec_type", "video"));
    let ffprobe_frame =
        ffprobe.and_then(|json| first_video_entry(json, &["frames"], "media_type", "video"));
    match resolve_colour_field(
        ColourField::Range,
        mediainfo_video,
        ffprobe_video,
        ffprobe_frame,
    ) {
        FieldVerdict::Refused(listing) => Err(format!(
            "PQ input is tagged full range, but the analyzer and the Dolby Vision Profile 8.1 RPU assume limited range (the base layer is copied unchanged). {listing}."
        )),
        FieldVerdict::Conforming | FieldVerdict::Untagged => Ok(()),
    }
}

/// Check a PQ input against the Profile 8.1 range contract before any extraction (see
/// [`pq_range_contract`]). One MediaInfo and one video-only ffprobe call, so the decoded frame is
/// a video frame whatever track comes first; a tool that fails contributes nothing.
pub fn check_pq_range_contract<'a>(film: impl Into<Film<'a>>) -> Result<(), String> {
    let film = film.into();
    let mediainfo = get_mediainfo_json(film).ok();
    let ffprobe = get_ffprobe_video_json(film).ok();
    pq_range_contract(mediainfo.as_ref(), ffprobe.as_ref())
}

pub(super) fn classify_hdr_hints(hints: &str, measurements: bool) -> Option<HdrFormat> {
    let hints = hints.to_uppercase();

    if hints.contains("SMPTE ST 2094 APP 4") || hints.contains("HDR10+") {
        return Some(HdrFormat::Hdr10Plus);
    }
    if hints_indicate_hlg(&hints) {
        return Some(HdrFormat::Hlg);
    }
    if hints.contains("HDR10")
        || hints.contains("PQ")
        || hints.contains("ST 2084")
        || hints.contains("SMPTE2084")
    {
        return Some(if measurements {
            HdrFormat::Hdr10WithMeasurements
        } else {
            HdrFormat::Hdr10Unsupported
        });
    }

    None
}

/// The format a sample of `film`'s RPU names; `None` when none could be read. An RPU the
/// E15.1 guard refuses is `None` too, after a warning that says what follows (`consequence`).
fn probe_rpu_kind(film: Film<'_>, consequence: &str) -> Option<HdrFormat> {
    let mut temp_dir = std::env::temp_dir();
    temp_dir.push(format!("mkvdovi_dv_probe_{}", std::process::id()));
    fs::create_dir_all(&temp_dir).ok()?;

    // An RPU the guard refuses falls back to the FEL refusal like any other failure, but the
    // user is told the real cause.
    let result = rpu_check::extract_rpu_sample(film, &temp_dir)
        .ok()
        .and_then(|rpu| classify_or_warn(&rpu, consequence).ok().flatten())
        .map(hdr_format_from_rpu);

    let _ = fs::remove_dir_all(&temp_dir);
    result
}

fn sniff_dolby_vision_rpu(film: Film<'_>) -> Option<HdrFormat> {
    if !may_have_rpus(film) {
        return None;
    }
    let mut temp_dir = std::env::temp_dir();
    temp_dir.push(format!("mkvdovi_dv_sniff_{}", std::process::id()));
    fs::create_dir_all(&temp_dir).ok()?;
    let rpu_path = temp_dir.join("sniff_RPU.bin");

    let result = if rpu_check::try_extract_first_rpus(film, &rpu_path, 60) {
        match classify_or_warn(&rpu_path, "it is refused") {
            Ok(kind) => kind.map(hdr_format_from_rpu),
            // The file carries Dolby Vision RPUs that mkvdovi cannot read: refuse it rather
            // than convert it as HDR10, which would replace the authored metadata.
            Err(()) => Some(HdrFormat::Unsupported),
        }
    } else {
        None
    };

    let _ = fs::remove_dir_all(&temp_dir);
    result
}

/// `classify_rpu_format`, with the E15.1 guard's refusal as `Err` after a warning that names
/// it; any other failure is `Ok(None)`, as before.
fn classify_or_warn(rpu_path: &Path, consequence: &str) -> Result<Option<RpuFormatKind>, ()> {
    match rpu_check::classify_rpu_format(rpu_path) {
        Ok(kind) => Ok(Some(kind)),
        Err(error) if rpu_guard::is_unparseable(&error) => {
            crate::progress::print_warn(&format!(
                "The source's Dolby Vision RPU cannot be parsed, so {consequence}: {error:#}"
            ));
            Err(())
        }
        Err(_) => Ok(None),
    }
}

/// The format of an input whose configuration record says Profile 8, from what its RPU says
/// (`rpu`: the sampled RPU's format, `None` when none could be read). The RPU decides, as for
/// Profile 7 (ROADMAP P6.3): a Profile 7 RPU goes the Profile 7 way (FEL is refused, MEL takes
/// the MEL path) and any other profile is unsupported, each with a warning that names both.
/// An unreadable RPU keeps the record's Profile 8, as before.
pub(super) fn route_profile8_record(rpu: Option<HdrFormat>) -> (HdrFormat, Option<String>) {
    match rpu {
        None | Some(HdrFormat::DolbyVisionP8) => (HdrFormat::DolbyVisionP8, None),
        Some(format) => (
            format,
            Some(format!(
                "The Dolby Vision configuration record says Profile 8, but the RPU is {}; the RPU decides.",
                match format {
                    HdrFormat::Unsupported => "another profile".to_owned(),
                    other => other.name().to_owned(),
                }
            )),
        ),
    }
}

fn hdr_format_from_rpu(kind: RpuFormatKind) -> HdrFormat {
    match kind {
        RpuFormatKind::Profile7Mel => HdrFormat::DolbyVisionMel,
        RpuFormatKind::Profile7Fel => HdrFormat::DolbyVisionFel,
        RpuFormatKind::Profile8 => HdrFormat::DolbyVisionP8,
        RpuFormatKind::OtherDolbyVision => HdrFormat::Unsupported,
    }
}
