//! The check that a finished live log (`--live-log`, ROADMAP P15.7) says what the sidecar and the AU
//! table of the same run say. `tests/live_run.rs` and `tests/cuda_parity.rs` include it.

use serde_json::{json, Value};

/// For each picture in presentation order: how many rows of the table hold it and all before it.
fn rows_up_to_each_picture(aus: &Value) -> Vec<u64> {
    let mut pts = aus["pts_first"].as_i64().unwrap();
    let mut pictures = vec![(pts, 0)];
    for (delta, row) in aus["pts_delta"].as_array().unwrap().iter().zip(1u64..) {
        pts += delta.as_i64().unwrap();
        pictures.push((pts, row));
    }
    let packets = aus["non_picture"].as_array().unwrap();
    pictures.retain(|(_, row)| !packets.contains(&json!(row)));
    pictures.sort_unstable();
    let rows = pictures.iter().scan(0, |most, (_, row)| {
        *most = (row + 1).max(*most);
        Some(*most)
    });
    rows.collect()
}

/// Everything the log says, against the sidecar and the table of the run. Returns the first frame
/// of every shot.
pub fn assert_log_matches(log: &[Value], sidecar: &Value, table: &Value) -> Vec<u64> {
    let of = |kind: &str| -> Vec<Value> {
        let records = log.iter().filter(|record| record["record"] == kind);
        records.cloned().collect()
    };

    // The start record: the first line, and all of the two files that is fixed by then.
    let start = &log[0];
    assert_eq!(start["record"], "start");
    assert_eq!(start["format"], "hdr-analyze.live-log");
    assert_eq!(start["version"], 1);
    for key in [
        "analyzer_version",
        "source",
        "track",
        "leading_skipped",
        "scene",
    ] {
        assert_eq!(start[key], table[key], "{key}");
    }
    assert_eq!(start["au_table_version"], table["version"]);
    let mut head = sidecar.clone();
    for total in ["scenes", "frames", "light_level"] {
        head.as_object_mut().unwrap().remove(total);
    }
    head["source"]
        .as_object_mut()
        .unwrap()
        .remove("stream_frames");
    assert_eq!(start["sidecar"], head);

    // The rows, joined, are the table's.
    let mut rows = json!({"count": 0, "pts_first": null, "pts_delta": [], "size": [], "non_picture": [], "irap_crc32": []});
    let mut last_pts = 0;
    for aus in of("aus") {
        assert_eq!(aus["start"], rows["count"]);
        let first = aus["pts_first"].as_i64().unwrap();
        if rows["count"] == 0 {
            rows["pts_first"] = json!(first);
        } else {
            rows["pts_delta"]
                .as_array_mut()
                .unwrap()
                .push(json!(first - last_pts));
        }
        let deltas = aus["pts_delta"].as_array().unwrap();
        last_pts = first
            + deltas
                .iter()
                .map(|delta| delta.as_i64().unwrap())
                .sum::<i64>();
        assert_eq!(aus["count"], aus["size"].as_array().unwrap().len());
        rows["count"] = json!(rows["count"].as_u64().unwrap() + aus["count"].as_u64().unwrap());
        for key in ["pts_delta", "size", "non_picture", "irap_crc32"] {
            let more = aus[key].as_array().unwrap().clone();
            rows[key].as_array_mut().unwrap().extend(more);
        }
    }
    assert_eq!(rows, table["aus"]);

    // The shots are the sidecar's scenes, with their part of the per-frame light levels.
    let shots = of("shot");
    let scenes: Vec<&Value> = shots.iter().map(|shot| &shot["scene"]).collect();
    assert_eq!(json!(scenes), sidecar["scenes"]);
    let light: Vec<Value> = shots
        .iter()
        .filter_map(|shot| shot.get("luminance_nits"))
        .flat_map(|light| light.as_array().unwrap().clone())
        .collect();
    match sidecar["frames"].get("luminance_nits") {
        Some(expected) => assert_eq!(json!(light), *expected),
        None => assert!(light.is_empty()),
    }

    // Every picture up to a shot's end is there before the shot: its row, wherever it decodes.
    let leading = table["leading_skipped"].as_u64().unwrap();
    let needed = rows_up_to_each_picture(&table["aus"]);
    let mut known = 0;
    for record in log {
        match record["record"].as_str().unwrap() {
            "aus" => known += record["count"].as_u64().unwrap(),
            "shot" => {
                let last = record["scene"]["end"].as_u64().unwrap() + leading;
                assert!(known >= needed[last as usize], "{known} rows: {record}");
            }
            _ => {}
        }
    }

    let end = log.last().unwrap();
    assert_eq!(end["record"], "end");
    assert_eq!(end["aus"], table["aus"]["count"]);
    assert_eq!(end["stream_frames"], sidecar["source"]["stream_frames"]);
    assert_eq!(end["shots"], shots.len());
    assert_eq!(end["sidecar_sha256"], table["sidecar_sha256"]);
    assert_eq!(of("start").len() + of("end").len() + of("stopped").len(), 2);
    let starts = shots.iter().map(|shot| shot["scene"]["start"].as_u64());
    starts.map(Option::unwrap).collect()
}
