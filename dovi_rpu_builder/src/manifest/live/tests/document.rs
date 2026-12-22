//! The two JSON documents: round trips, and what parsers and writers refuse.

use serde_json::{json, Value};

use super::super::super::json::no_unknown_keys;
use super::super::super::PlaybackManifest;
use super::super::ProvisionalField;
use super::*;

/// The chunk with every column: shots 3 and 4 with a look, and AUs 15 to 29.
fn chunk() -> LiveChunk {
    chunks(&hdr10(), &[(3, 15), (5, 30)]).swap_remove(1)
}

fn refused<T: std::fmt::Debug>(
    valid: &Value,
    parse: fn(&Value) -> crate::Result<T>,
    edit: impl FnOnce(&mut Value),
    needle: &str,
) {
    let mut json = valid.clone();
    edit(&mut json);
    let error = parse(&json).unwrap_err();
    assert_eq!(error.code(), 8, "{error}");
    let message = error.to_string();
    assert!(message.contains(needle), "'{needle}' not in: {message}");
}

fn refused_header(edit: impl FnOnce(&mut Value), needle: &str) {
    let valid = header(&cm29_film()).to_json().unwrap();
    refused(&valid, LiveHeader::from_value, edit, needle);
}

fn refused_chunk(edit: impl FnOnce(&mut Value), needle: &str) {
    refused(
        &chunk().to_json().unwrap(),
        LiveChunk::from_value,
        edit,
        needle,
    );
}

#[test]
fn headers_and_chunks_round_trip() {
    for title in &titles() {
        let mut header = header(title);
        header.provisional = vec![
            ProvisionalField::MaxContentLightLevel,
            ProvisionalField::MaxFrameAverageLightLevel,
        ];
        let text = header.to_json().unwrap().to_string();
        assert_eq!(LiveHeader::parse(&text).unwrap(), header);
        for cuts in cuts_in_many(3) {
            for chunk in chunks(title, &cuts) {
                let text = chunk.to_json().unwrap().to_string();
                assert_eq!(LiveChunk::parse(&text).unwrap(), chunk);
            }
        }
    }
    let error = LiveHeader::parse("{").unwrap_err().to_string();
    assert!(error.contains("not JSON"), "{error}");
    let error = LiveChunk::parse("[]").unwrap_err().to_string();
    assert!(error.contains("chunk is not an object"), "{error}");
}

/// The common objects are the playback manifest's, value for value.
#[test]
fn the_documents_have_the_shapes_of_version_1() {
    let title = hdr10();
    let finished = title.to_json().unwrap();
    let live = header(&title).to_json().unwrap();
    for key in [
        "source",
        "track",
        "analysis",
        "rpu",
        "leading_skipped",
        "l1_policy",
    ] {
        assert_eq!(live[key], finished[key], "{key}");
    }
    assert_eq!(live["format"], "hdr-analyze.live-manifest");
    assert_eq!(live["version"], 1);
    assert_eq!(
        (&live["class"], &live["provisional"]),
        (&json!("full"), &json!([]))
    );
    assert_eq!(live["look"], json!({ "name": "auto" }));
    assert!(header(&hlg()).to_json().unwrap().get("look").is_none());

    let whole = chunks(&title, &[])[0].to_json().unwrap();
    assert_eq!(whole["format"], "hdr-analyze.live-chunk");
    assert_eq!((&whole["version"], &whole["index"]), (&json!(1), &json!(0)));
    assert_eq!(whole["lookup_key"], finished["source"]["lookup_key"]);
    assert_eq!(
        (&whole["covered_to"], &whole["last"]),
        (&json!(31), &json!(true))
    );
    assert_eq!(whole["shots"], finished["shots"]);
    assert_eq!(whole["look"], finished["look"]["shots"]);
    let mut aus = whole["aus"].clone();
    assert_eq!(aus.as_object_mut().unwrap().remove("start"), Some(json!(0)));
    assert_eq!(aus, finished["aus"]);

    // Absolute indices, and a chunk without a row.
    let part = chunk().to_json().unwrap();
    assert_eq!(
        (&part["aus"]["start"], &part["aus"]["count"]),
        (&json!(15), &json!(15))
    );
    assert_eq!(part["aus"]["pts_first"], json!(pts(15)));
    assert_eq!(part["aus"]["non_picture"], json!([15, 21]));
    assert_eq!(part["aus"]["irap_crc32"][1][0], 26);
    assert_eq!(part["shots"]["start"], json!([15, 20]));
    let empty = chunks(&hlg(), &[(6, 33)])[1].to_json().unwrap();
    assert_eq!(
        empty["aus"],
        json!({"start": 33, "count": 0, "pts_first": null, "pts_delta": [], "size": [],
               "non_picture": [], "irap_crc32": []})
    );
    assert!(empty.get("look").is_none());
}

#[test]
fn unknown_keys_are_refused_at_every_depth() {
    for path in [
        "",
        "/producer",
        "/source",
        "/track",
        "/rpu",
        "/rpu/cm",
        "/rpu/level5",
        "/rpu/level6",
        "/look",
    ] {
        let name = format!("header{}.extra is not a known key", path.replace('/', "."));
        refused_header(
            |json| json.pointer_mut(path).unwrap()["extra"] = json!(1),
            &name,
        );
    }
    for path in [
        "",
        "/aus",
        "/shots",
        "/look",
        "/look/l3",
        "/look/l8/0",
        "/look/l2/0",
    ] {
        // The trim columns have their own check, which names the path inside `look`.
        let known = path.replace("/0", "[0]").replace('/', ".");
        let name = match known.strip_prefix(".look") {
            Some(rest) => format!("look{rest}.extra is not a known key"),
            None => format!("chunk{known}.extra is not a known key"),
        };
        refused_chunk(
            |json| json.pointer_mut(path).unwrap()["extra"] = json!(1),
            &name,
        );
    }
    // The digests of a finished manifest are no key of a live one.
    refused_header(
        |json| json["producer"]["sidecar_sha256"] = Value::Null,
        "header.producer.sidecar_sha256 is not a known key",
    );
    // A key that belongs to another CM version.
    refused(
        &header(&v29()).to_json().unwrap(),
        LiveHeader::from_value,
        |json| json["rpu"]["cm"]["content_type"] = json!(1),
        "header.rpu.cm.content_type is not a known key",
    );
    // Objects inside an array too: today only the trims have any, and they have their own check.
    let (read, written) = (json!({"a": [{"b": 1, "c": 2}]}), json!({"a": [{"b": 1}]}));
    let error = no_unknown_keys(&read, &written, "header").unwrap_err();
    assert!(error.to_string().contains("header.a.c is not a known key"));
    // `analysis` is free-form.
    let mut json = header(&hlg()).to_json().unwrap();
    json["analysis"]["scene"] = json!({ "detector": "global" });
    let parsed = LiveHeader::from_value(&json).unwrap();
    assert_eq!(parsed.analysis["scene"]["detector"], "global");
}

/// CM v2.9 metadata, which carries no look.
fn v29() -> PlaybackManifest {
    let mut title = hlg();
    title.rpu.cm = CmMetadata::V29;
    title
}

#[test]
fn another_format_or_version_is_refused() {
    refused_header(
        |json| json["format"] = json!("hdr-analyze.live-chunk"),
        "format 'hdr-analyze.live-chunk' is not",
    );
    refused_header(|json| json["version"] = json!(2), "version 2 is not 1");
    refused_chunk(
        |json| json["format"] = json!("hdr-analyze.playback-manifest"),
        "is not hdr-analyze.live-chunk",
    );
    refused_chunk(|json| json["version"] = json!(0), "version 0 is not 1");
    let live = header(&hlg()).to_json().unwrap();
    assert!(PlaybackManifest::from_value(&live).is_err());
}

#[test]
fn header_rules() {
    refused_header(
        |json| json["l1_policy"] = json!("rpu-bin"),
        "l1_policy 'rpu-bin' is not measured",
    );
    refused_header(
        |json| json["class"] = json!("exact"),
        "header.class 'exact'",
    );
    refused_header(
        |json| json["track"]["codec"] = json!("avc"),
        "matroska/hevc",
    );
    refused_header(
        |json| json["track"]["time_base"] = json!([0, 1]),
        "time_base is not positive",
    );
    refused_header(
        |json| json["source"]["lookup_key"] = json!("ab"),
        "source.lookup_key is not a SHA-256",
    );
    refused_header(
        |json| json["analysis"]["luminance_mapping"] = json!("hlg"),
        "does not fit the rpu",
    );
    refused_header(
        |json| json["rpu"]["level6"]["max_content_light_level"] = json!(10_001),
        "rpu cannot be built",
    );
    refused_header(|json| json["look"] = Value::Null, "look is not an object");
    refused_header(|json| json["look"] = json!({}), "look.name is missing");
    refused_header(
        |json| json["look"]["name"] = json!(""),
        "look.name is empty",
    );
    refused_header(
        |json| json["rpu"]["cm"] = json!({ "version": "V29" }),
        "a look needs a CM v4.0 rpu",
    );
    let provisional = |names: Value, needle: &str| {
        refused_header(|json| json["provisional"] = names, needle);
    };
    let (max_cll, max_fall) = ("max_content_light_level", "max_frame_average_light_level");
    provisional(json!([max_fall, max_cll]), "provisional is not sorted");
    provisional(json!([max_cll, max_cll]), "names a field twice");
    provisional(
        json!(["max_display_mastering_luminance"]),
        "provisional names \"max_display",
    );
    provisional(json!([6]), "provisional names 6");
    provisional(Value::Null, "header.provisional is not an array");
    let keys: Vec<String> = header(&hlg())
        .to_json()
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys.len(), 11);
    for key in keys {
        let missing = format!("header.{key} is missing");
        refused_header(
            |json| drop(json.as_object_mut().unwrap().remove(&key)),
            &missing,
        );
    }
}

#[test]
fn chunk_rules() {
    refused_chunk(
        |json| json["lookup_key"] = json!("ab"),
        "chunk.lookup_key is not a SHA-256",
    );
    refused_chunk(
        |json| json["aus"]["count"] = json!(14),
        "aus.pts_delta has 14 entries for 14 AUs",
    );
    refused_chunk(
        |json| json["aus"]["count"] = json!(0),
        "aus.pts_delta has 14 entries for 0 AUs",
    );
    refused_chunk(
        |json| json["aus"]["pts_first"] = Value::Null,
        "aus.pts_first is not an integer",
    );
    refused_chunk(
        |json| json["aus"]["size"] = json!([1]),
        "aus.size has 1 entries for 15 AUs",
    );
    refused_chunk(
        |json| json["aus"]["pts_delta"][3] = json!(0),
        "two AUs have pts",
    );
    refused_chunk(
        |json| json["shots"]["start"] = json!([15, 15]),
        "shot 1 does not start after shot 0",
    );
    refused_chunk(
        |json| json["shots"]["max"][1] = json!(4096),
        "has an L1 above 4095",
    );
    refused_chunk(
        |json| json["covered_to"] = json!(20),
        "a shot starts at 20, not below 20 pictures",
    );
    refused_chunk(
        |json| json["last"] = json!(1),
        "chunk.last is not a boolean",
    );
    refused_chunk(|json| json["look"] = Value::Null, "look is not an object");
    refused_chunk(
        |json| json["look"]["l3"]["avg"] = json!([0]),
        "look.l3.avg has 1 entries for 2 shots",
    );
    refused_chunk(
        |json| json["look"] = json!({ "l3": null, "l8": [], "l2": [] }),
        "the look has no trims",
    );
    // A chunk may have no row, but it always has a shot.
    let empty = chunks(&hlg(), &[(6, 33)])[1].to_json().unwrap();
    let refused_empty = |edit: fn(&mut Value), needle: &str| {
        refused(&empty, LiveChunk::from_value, edit, needle);
    };
    refused_empty(
        |json| json["aus"]["pts_first"] = json!(0),
        "aus.pts_first is not null for 0 AUs",
    );
    refused_empty(
        |json| json["shots"] = json!({ "start": [], "min": [], "avg": [], "max": [] }),
        "shots is empty",
    );
    for key in ["index", "lookup_key", "aus", "shots", "covered_to", "last"] {
        let missing = format!("chunk.{key} is missing");
        refused_chunk(
            |json| drop(json.as_object_mut().unwrap().remove(key)),
            &missing,
        );
    }
}

/// The fields are public, so a document built in code can break the rules without a parser.
#[test]
fn writers_and_the_reader_refuse_what_the_parsers_refuse() {
    let bad_header = |edit: fn(&mut LiveHeader), needle: &str| {
        let mut header = header(&cm29_film());
        edit(&mut header);
        for error in [
            header.to_json().unwrap_err(),
            LiveManifest::new(header).unwrap_err(),
        ] {
            assert!(
                error.to_string().contains(needle),
                "'{needle}' not in: {error}"
            );
        }
    };
    bad_header(
        |header| header.look = Some(String::new()),
        "look.name is empty",
    );
    bad_header(
        |header| header.rpu.cm = CmMetadata::V29,
        "a look needs a CM v4.0 rpu",
    );
    bad_header(
        |header| header.track.container = "mp4".into(),
        "matroska/hevc",
    );
    bad_header(
        |header| header.source.head_sha256.clear(),
        "source.head_sha256",
    );
    bad_header(
        |header| header.provisional = vec![ProvisionalField::MaxContentLightLevel; 2],
        "names a field twice",
    );
    let canary = Profile::P84 {
        composer: HlgComposer::canary(),
    };
    let mut header = header(&hlg());
    header.rpu.profile = canary;
    assert!(header.to_json().is_err());

    let bad_chunk = |edit: fn(&mut LiveChunk), needle: &str| {
        let mut chunk = chunk();
        edit(&mut chunk);
        let error = chunk.to_json().unwrap_err().to_string();
        assert!(error.contains(needle), "'{needle}' not in: {error}");
    };
    bad_chunk(|chunk| chunk.lookup_key.clear(), "chunk.lookup_key");
    bad_chunk(|chunk| chunk.aus.size.truncate(3), "differ in length");
    bad_chunk(|chunk| chunk.shots.clear(), "shots is empty");
    // Trims with other blocks have no columns.
    bad_chunk(
        |chunk| chunk.trims.as_mut().unwrap()[1].l8.clear(),
        "carries other blocks",
    );
}
