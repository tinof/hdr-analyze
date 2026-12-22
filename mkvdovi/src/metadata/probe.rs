use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::process::Command;

use crate::external;
use crate::film::Film;

/// MediaInfo's answer about `film`: the full one for a file. For an address it is the quick one,
/// asked for once, until [`complete_mediainfo_json`] has replaced it.
pub fn get_mediainfo_json<'a>(film: impl Into<Film<'a>>) -> Result<Value> {
    let film = film.into();
    let Some(address) = film.address() else {
        return run_mediainfo(film, &[]);
    };
    if let Some(full) = address.full_mediainfo.get() {
        return Ok(full.clone());
    }
    address
        .quick_mediainfo
        .get_or_init(|| quick_mediainfo_json(film).ok())
        .clone()
        .context("MediaInfo gave no answer")
}

/// MediaInfo's quick answer (`--ParseSpeed=0`). It stops after the headers and the first frames,
/// where the full one reads until every track has been seen, which can be gigabytes. HDR format,
/// transfer, mastering display, light levels, duration and frame count were the same in both for
/// the releases checked; the frame rate mode was not. So the answer has no frame rate fields, and
/// nothing can rest on them.
pub fn quick_mediainfo_json<'a>(film: impl Into<Film<'a>>) -> Result<Value> {
    run_mediainfo(film.into(), &["--ParseSpeed=0"]).map(without_frame_rate)
}

pub(super) fn without_frame_rate(mut json: Value) -> Value {
    let tracks = json
        .pointer_mut("/media/track")
        .and_then(Value::as_array_mut);
    for track in tracks.into_iter().flatten() {
        if let Some(fields) = track.as_object_mut() {
            fields.retain(|name, _| !name.starts_with("FrameRate"));
        }
    }
    json
}

/// Asks MediaInfo in full about a film that is complete by now, and lets its answer replace the
/// quick one. `None` for a film without an address, whose answers were full all along; otherwise the
/// quick answer and the full one.
pub fn complete_mediainfo_json(film: Film<'_>) -> Result<Option<(Value, Value)>> {
    let Some(address) = film.address() else {
        return Ok(None);
    };
    let quick = get_mediainfo_json(film)?;
    let full = run_mediainfo(film, &[])?;
    let full = address.full_mediainfo.get_or_init(|| full).clone();
    Ok(Some((quick, full)))
}

fn run_mediainfo(film: Film<'_>, options: &[&str]) -> Result<Value> {
    let mut cmd = Command::new("mediainfo");
    cmd.args(options).arg("--Output=JSON");
    let out = match film.address() {
        None => external::get_command_output(cmd.arg(film.path()))?,
        Some(address) => address.run(cmd.arg(address.url()))?,
    };
    let json = serde_json::from_str(&out).context("Failed to parse mediainfo JSON");
    answered(film, "mediainfo", json, |json| {
        first_video_track(json).is_some()
    })
}

/// `json`, the answer of `tool`. The film has a video track with frames, so an answer without what
/// was asked for of them (`has_video`) means that the tool could not read the film. Through an
/// address that is a failed read.
fn answered(
    film: Film<'_>,
    tool: &str,
    json: Result<Value>,
    has_video: impl FnOnce(&Value) -> bool,
) -> Result<Value> {
    match film.address() {
        Some(address) if !json.as_ref().is_ok_and(has_video) => bail!(address.fail(tool)),
        _ => json,
    }
}

/// The first video track of a MediaInfo answer.
pub(super) fn first_video_track(json: &Value) -> Option<&Value> {
    video_tracks(json).next()
}

/// The video tracks of a MediaInfo answer, in order.
pub(super) fn video_tracks(json: &Value) -> impl Iterator<Item = &Value> {
    json.pointer("/media/track")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|track| track.get("@type").and_then(Value::as_str) == Some("Video"))
}

pub fn get_ffprobe_json<'a>(film: impl Into<Film<'a>>) -> Result<Value> {
    run_ffprobe(film.into(), &["-show_format", "-show_streams"])
}

/// ffprobe JSON for the first video stream only: its stream entry and its first decoded frame.
/// Unlike [`get_ffprobe_json`], whose one-packet read can end on an audio packet, the frame is
/// always a video frame when the stream decodes.
pub fn get_ffprobe_video_json<'a>(film: impl Into<Film<'a>>) -> Result<Value> {
    let film = film.into();
    let json = run_ffprobe(film, &["-select_streams", "v:0", "-show_streams"]);
    answered(film, "ffprobe", json, |json| {
        let frames = json.get("frames").and_then(Value::as_array);
        frames.is_some_and(|frames| !frames.is_empty())
    })
}

/// ffprobe's JSON for what `show` asks for and the first decoded frame.
fn run_ffprobe(film: Film<'_>, show: &[&str]) -> Result<Value> {
    // Through an address ffprobe must say when a read fails; nothing else prints it.
    let level = film.address().map_or("quiet", |_| "error");
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-v", level, "-print_format", "json"]);
    cmd.args(show);
    cmd.args(["-show_frames", "-read_intervals", "%+#1"]);
    let out = read_with_ffprobe(film, &mut cmd)?;
    let json = serde_json::from_str(&out).context("Failed to parse ffprobe JSON");
    answered(film, "ffprobe", json, |json| {
        let streams = json.get("streams").and_then(Value::as_array);
        let mut kinds = streams
            .into_iter()
            .flatten()
            .map(|stream| &stream["codec_type"]);
        kinds.any(|kind| kind == "video")
    })
}

/// Runs an ffprobe command on `film` and returns what it printed.
pub(crate) fn read_with_ffprobe(film: Film<'_>, command: &mut Command) -> Result<String> {
    film.add_to_ffprobe(command);
    match film.address() {
        None => external::get_command_output(command),
        Some(address) => address.run(command),
    }
}

/// Video-track frame count reported by MediaInfo (`FrameCount` on the first Video track).
pub fn get_frame_count<'a>(film: impl Into<Film<'a>>) -> Option<u64> {
    let json = get_mediainfo_json(film).ok()?;
    video_track_frame_count(&json)
}

pub(super) fn video_track_frame_count(json: &Value) -> Option<u64> {
    json.pointer("/media/track")?
        .as_array()?
        .iter()
        .find(|track| track.get("@type").and_then(Value::as_str) == Some("Video"))
        .and_then(|track| track.get("FrameCount"))
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str()?.trim().parse::<u64>().ok())
        })
}

pub fn get_duration_from_mediainfo(input_file: &str) -> Option<f64> {
    if let Ok(json) = get_mediainfo_json(input_file) {
        if let Some(tracks) = json
            .get("media")
            .and_then(|m| m.get("track"))
            .and_then(|t| t.as_array())
        {
            for track in tracks {
                if track.get("@type").and_then(|s| s.as_str()) == Some("Video") {
                    // Duration
                    if let Some(val) = track.get("Duration") {
                        return parse_mediainfo_duration_seconds(val);
                    }
                }
            }
        }
    }
    None
}

pub(super) fn parse_mediainfo_duration_seconds(value: &Value) -> Option<f64> {
    let duration = value
        .as_f64()
        .or_else(|| value.as_str()?.parse::<f64>().ok())?;

    // MediaInfo JSON normally reports seconds. Older comments in this code
    // expected milliseconds, so keep a conservative fallback for obviously
    // millisecond-scale values.
    Some(if duration > 86_400.0 {
        duration / 1000.0
    } else {
        duration
    })
}
