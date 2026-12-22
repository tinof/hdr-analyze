//! The parts of a live manifest put together in JSON, without the code that wrote them, for a
//! comparison with the finished manifest. Included by path from `tests/live_manifest.rs` and
//! `src/pipeline/manifest/live/chunks_tests.rs`.

use serde_json::{json, Value};

/// Appends `more`'s array to `all`'s, or every array inside two objects or lists of objects.
fn extend(all: &mut Value, more: &Value) {
    match (all, more) {
        (Value::Array(all), Value::Array(more)) if more.iter().any(Value::is_object) => {
            assert_eq!(all.len(), more.len());
            all.iter_mut()
                .zip(more)
                .for_each(|(all, more)| extend(all, more));
        }
        (Value::Array(all), Value::Array(more)) => all.extend(more.iter().cloned()),
        (Value::Object(all), Value::Object(more)) => {
            assert_eq!(all.len(), more.len());
            for (key, all) in all {
                extend(all, &more[key]);
            }
        }
        // A target's index or peak, the same in every chunk.
        (all, more) => assert_eq!(all, more),
    }
}

fn numbers(value: &Value) -> Vec<i64> {
    let numbers = value.as_array().unwrap().iter();
    numbers.map(|number| number.as_i64().unwrap()).collect()
}

/// The header and all chunks, joined, are `finished`, the version 1 manifest of the same run: every
/// key but the sidecar's version and digest and the light levels the header calls provisional.
pub fn assert_parts_are(header: &Value, chunks: &[Value], finished: &Value) {
    assert_eq!(header["format"], "hdr-analyze.live-manifest");
    assert_eq!(header["version"], 1);

    let mut pts: Vec<i64> = Vec::new();
    let mut rows = json!({"size": [], "non_picture": [], "irap_crc32": []});
    let mut shots = json!({"start": [], "min": [], "avg": [], "max": []});
    let mut look = Value::Null;
    let mut covered_to = json!(0);
    for (index, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk["format"], "hdr-analyze.live-chunk");
        assert_eq!(chunk["version"], 1);
        assert_eq!(chunk["index"], index);
        assert_eq!(chunk["lookup_key"], header["source"]["lookup_key"]);
        assert_eq!(chunk["last"], index + 1 == chunks.len());
        let aus = &chunk["aus"];
        assert_eq!(aus["start"], pts.len());
        if let Some(first) = aus["pts_first"].as_i64() {
            pts.push(first);
            for delta in numbers(&aus["pts_delta"]) {
                pts.push(pts.last().unwrap() + delta);
            }
        }
        assert_eq!(
            aus["count"].as_u64().unwrap() + aus["start"].as_u64().unwrap(),
            pts.len() as u64
        );
        for key in ["size", "non_picture", "irap_crc32"] {
            extend(&mut rows[key], &aus[key]);
        }
        assert_eq!(chunk["shots"]["start"][0], covered_to);
        extend(&mut shots, &chunk["shots"]);
        covered_to = chunk["covered_to"].clone();
        match (&mut look, chunk.get("look")) {
            (Value::Null, Some(first)) if index == 0 => look = first.clone(),
            (Value::Null, None) => {}
            (look, more) => extend(look, more.unwrap()),
        }
    }

    let mut joined = json!({
        "format": "hdr-analyze.playback-manifest",
        "version": 1,
        "coverage": [{"start": 0, "end": covered_to, "class": header["class"]}],
        "shots": shots,
        "aus": {
            "count": pts.len(),
            "pts_first": pts[0],
            "pts_delta": pts.windows(2).map(|pair| pair[1] - pair[0]).collect::<Vec<_>>(),
            "size": rows["size"],
            "non_picture": rows["non_picture"],
            "irap_crc32": rows["irap_crc32"],
        },
    });
    for key in [
        "producer",
        "source",
        "track",
        "analysis",
        "rpu",
        "l1_policy",
        "leading_skipped",
    ] {
        joined[key] = header[key].clone();
    }
    for key in ["sidecar_version", "sidecar_sha256"] {
        joined["producer"][key] = finished["producer"][key].clone();
    }
    for field in header["provisional"].as_array().unwrap() {
        let field = field.as_str().unwrap();
        joined["rpu"]["level6"][field] = finished["rpu"]["level6"][field].clone();
    }
    if let Some(name) = header.get("look") {
        joined["look"] = json!({"name": name["name"], "shots": look});
    }
    let keys =
        |value: &Value| -> Vec<String> { value.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(keys(&joined), keys(finished));
    for key in keys(finished) {
        assert_eq!(joined[&key], finished[&key], "{key}");
    }
}
