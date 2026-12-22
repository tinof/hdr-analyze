//! The probes of a film that is read through an address (`crate::film`), without the analyzer. The
//! whole run is in `tests/manifest_address.rs`.

use std::process::Command;

use serde_json::{json, Value};

use super::format::fill_template;
use super::probe::without_frame_rate;
use super::*;
use crate::film::{Address, Film};
use crate::rpu_check;

#[path = "../../tests/support/film_server.rs"]
mod film_server;
use film_server::{counted_listener, playlists, Behaviour, FilmServer};

fn answer(tracks: &Value) -> Value {
    json!({"media": {"@ref": "film.mkv", "track": tracks}})
}

/// A film whose quick answer is there, so no MediaInfo runs. Nothing listens on port 9.
fn address(quick: Value) -> Address {
    let address = Address::parse("http://127.0.0.1:9/film.mkv").unwrap();
    address.quick_mediainfo.set(Some(quick)).unwrap();
    address
}

/// The values are what MediaInfo 26.01 gives a Profile 8.1 file in its JSON, and the texts what it
/// prints for the same file with `--Inform`.
#[test]
fn a_template_is_filled_from_the_json_as_mediainfo_fills_it() {
    let track = json!({
        "@type": "Video", "HDR_Format": "Dolby Vision / SMPTE ST 2086",
        "HDR_Format_Version": "1.0 / ", "HDR_Format_Profile": "dvhe.08 / ",
        "HDR_Format_Level": "06 / ", "HDR_Format_Compatibility": "HDR10 / HDR10",
        "CodecID": "V_MPEGH/ISO/HEVC",
    });
    for (template, text) in [
        (
            "%HDR_Format%/%HDR_Format_Compatibility%",
            "Dolby Vision / SMPTE ST 2086/HDR10 / HDR10",
        ),
        (
            "%HDR_Format%|%HDR_Format_Version%\\n",
            "Dolby Vision / SMPTE ST 2086|1.0 / \n",
        ),
        ("%CodecID%", "V_MPEGH/ISO/HEVC"),
        ("%Missing%/%CodecID%", "/V_MPEGH/ISO/HEVC"),
    ] {
        assert_eq!(fill_template(template, &track), text, "{template}");
    }
}

#[test]
fn the_quick_answer_has_no_frame_rate_and_keeps_the_rest() {
    let quick = without_frame_rate(answer(&json!([
        {"@type": "General", "FrameRate": "24.000", "FrameCount": "96"},
        {"@type": "Video", "FrameRate_Mode": "VFR", "FrameRate": "24.000", "FrameRate_Num": "24",
         "FrameRate_Den": "1", "FrameCount": "96", "MaxCLL": "1000"},
    ])));
    let expected = answer(&json!([
        {"@type": "General", "FrameCount": "96"},
        {"@type": "Video", "FrameCount": "96", "MaxCLL": "1000"},
    ]));
    assert_eq!(quick, expected);
}

/// The answer that is there serves every question, and the path is not asked: it does not exist.
#[test]
fn one_answer_serves_every_question_about_a_film_with_an_address() {
    let address = address(answer(&json!([
        {"@type": "Video", "Format": "HEVC", "HDR_Format": "Dolby Vision / SMPTE ST 2086",
         "HDR_Format_Version": "1.0", "FrameCount": "96", "MaxCLL": "812", "MaxFALL": "204",
         "MasteringDisplay_ColorPrimaries": "Display P3",
         "MasteringDisplay_Luminance": "min: 0.0050 cd/m2, max: 4000 cd/m2"},
    ])));
    let film = Film::new("/nonexistent/film.mkv", Some(&address));
    assert_eq!(get_frame_count(film), Some(96));
    assert!(mediainfo_reads_dolby_vision_record(film));
    assert_eq!(detect_source_primaries(film), 0);
    let stated = read_static_metadata(film);
    let values = ["max_cll", "max_fall", "max_dml", "min_dml"].map(|key| stated[key]);
    assert_eq!(values, [812.0, 204.0, 4000.0, 0.005]);
    assert_eq!(address.failure(), None);
}

#[test]
fn the_answers_contradict_each_other_only_where_a_manifest_would_change() {
    let film = |extra: Value| {
        let mut track = json!({
            "@type": "Video", "HDR_Format": "SMPTE ST 2086", "HDR_Format_Compatibility": "HDR10",
            "transfer_characteristics": "PQ", "colour_range": "Limited",
            "colour_primaries": "BT.2020", "MasteringDisplay_ColorPrimaries": "Display P3",
            "MasteringDisplay_Luminance": "min: 0.0001 cd/m2, max: 1000 cd/m2",
            "MaxCLL": "1000", "MaxFALL": "400",
        });
        for (key, value) in extra.as_object().unwrap() {
            track[key] = value.clone();
        }
        answer(&json!([{"@type": "General"}, track]))
    };
    let quick = film(json!({}));
    for (extra, expected) in [
        (
            json!({"HDR_Format": "SMPTE ST 2086 / SMPTE ST 2094 App 4"}),
            "HDR format: HDR10 at first, HDR10+ in full",
        ),
        (
            json!({"HDR_Format": "Dolby Vision / SMPTE ST 2086", "HDR_Format_Profile": "dvhe.08"}),
            "Dolby Vision: none at first, Profile 8 in full",
        ),
        // MediaInfo 26.12 names it from the RPUs alone.
        (
            json!({"HDR_Format": "Dolby Vision / SMPTE ST 2086"}),
            "Dolby Vision: none at first, another profile in full",
        ),
        // The HDR format still rests on the compatibility field.
        (
            json!({"transfer_characteristics": "BT.709"}),
            "transfer: PQ at first, BT.709 in full",
        ),
        (
            json!({"transfer_characteristics_Original": "BT.709"}),
            "transfer: PQ at first, PQ (originally BT.709) in full",
        ),
        (
            json!({"MasteringDisplay_Luminance": "min: 0.0001 cd/m2, max: 4000 cd/m2"}),
            "mastering peak: 1000 nits at first, 4000 nits in full",
        ),
        (
            json!({"MasteringDisplay_Luminance": "min: 0.0050 cd/m2, max: 1000 cd/m2"}),
            "mastering minimum: 0.0001 nits at first, 0.005 nits in full",
        ),
        (
            json!({"MaxCLL": "0"}),
            "MaxCLL: 1000 nits at first, none in full",
        ),
        (
            json!({"MaxFALL": "401"}),
            "MaxFALL: 400 nits at first, 401 nits in full",
        ),
    ] {
        let found = contradictions(&quick, &film(extra.clone()));
        assert_eq!(found, [expected], "{extra}");
    }
    let hlg = json!({"HDR_Format": "", "HDR_Format_Compatibility": "",
                     "transfer_characteristics": "HLG"});
    let expected = [
        "HDR format: HDR10 at first, HLG in full",
        "transfer: PQ at first, HLG in full",
    ];
    assert_eq!(contradictions(&quick, &film(hlg)), expected);
    let found = contradictions(
        &quick,
        &film(json!({"MasteringDisplay_ColorPrimaries": "BT.2020"})),
    );
    let expected = [
        "mastering primaries: Display P3 at first, BT.2020 in full",
        "L9 primaries: 0 at first, 2 in full",
    ];
    assert_eq!(found, expected);
    let found = contradictions(&quick, &film(json!({"colour_range": "Full"})));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[1].starts_with("range for PQ: accepted at first, PQ input is tagged full range"));

    // What the two answers differ in without a consequence.
    for extra in [
        json!({"FrameRate_Mode": "CFR", "BitRate": "1"}),
        json!({"MaxCLL": "1000 cd/m2", "MaxCLL_Source": "Stream"}),
        json!({"colour_range_Source": "Container / Stream"}),
        json!({"transfer_characteristics_Source": "Container / Stream"}),
    ] {
        let found = contradictions(&quick, &film(extra.clone()));
        assert!(found.is_empty(), "{extra}: {found:?}");
    }
}

/// The film comes from outside. Behind its address, a playlist makes FFmpeg open what it names
/// unless only the Matroska demuxer may read it: without the restrictions of `film.rs`, FFmpeg
/// 9.0.2 connects for the DASH body.
#[test]
fn ffmpeg_and_ffprobe_open_nothing_that_the_film_names() {
    for tool in ["ffmpeg", "ffprobe"] {
        if Command::new(tool).arg("-version").output().is_err() {
            eprintln!("Skipping address test: {tool} not found in PATH");
            return;
        }
    }
    let (port, connections) = counted_listener();
    let dir = tempfile::tempdir().unwrap();
    for (name, body) in playlists(port) {
        let server = FilmServer::start(body.into_bytes(), Behaviour::default());
        let probes: [(&str, fn(Film<'_>, &std::path::Path) -> bool); 5] = [
            ("streams", |film, _| get_ffprobe_json(film).is_ok()),
            ("video", |film, _| get_ffprobe_video_json(film).is_ok()),
            ("frame", |film, _| {
                first_frame_color_transfer(film).is_some()
            }),
            ("first RPUs", |film, dir| {
                rpu_check::try_extract_first_rpus(film, &dir.join("a.bin"), 60)
            }),
            ("RPU sample", |film, dir| {
                rpu_check::extract_rpu_sample(film, dir).is_ok()
            }),
        ];
        for (probe, answers) in probes {
            let address = Address::parse(&server.url()).unwrap();
            let film = Film::new("film.mkv", Some(&address));
            assert!(!answers(film, dir.path()), "{name}, {probe}");
            assert!(address.failure().is_some(), "{name}, {probe}");
            assert_eq!(*connections.lock().unwrap(), 0, "{name}, {probe}");
        }
        assert!(server.requests().len() >= 5, "{name}");
    }
}

/// The address is on this machine, and a redirect must not lead a tool to another host. 127.0.0.2
/// stands for one: it is none of the names an address may have.
#[cfg(target_os = "linux")]
#[test]
fn no_tool_follows_a_redirect_to_another_host() {
    for tool in ["ffmpeg", "ffprobe", "mediainfo"] {
        if Command::new(tool).arg("--version").output().is_err() {
            eprintln!("Skipping address test: {tool} not found in PATH");
            return;
        }
    }
    let (port, connections) = film_server::counted_listener_on("127.0.0.2");
    let dir = tempfile::tempdir().unwrap();
    let probes: [(&str, fn(Film<'_>, &std::path::Path) -> bool); 3] = [
        ("mediainfo", |film, _| quick_mediainfo_json(film).is_ok()),
        ("ffprobe", |film, _| get_ffprobe_video_json(film).is_ok()),
        ("ffmpeg", |film, dir| {
            rpu_check::try_extract_first_rpus(film, &dir.join("a.bin"), 60)
        }),
    ];
    for (tool, probe) in probes {
        let moved_to = Some(format!("http://127.0.0.2:{port}/film.mkv"));
        let server = FilmServer::start(
            Vec::new(),
            Behaviour {
                moved_to,
                ..Behaviour::default()
            },
        );
        let address = Address::parse(&server.url()).unwrap();
        assert!(
            !probe(Film::new("film.mkv", Some(&address)), dir.path()),
            "{tool}"
        );
        assert!(address.failure().is_some(), "{tool}");
        assert!(!server.requests().is_empty(), "{tool} asked nothing");
        assert_eq!(
            *connections.lock().unwrap(),
            0,
            "{tool} went to another host"
        );
    }
}
