//! [`LiveManifest::matches_playback`]: equal, or the first difference by name.

use serde_json::json;

use super::super::super::PQ_MAPPING;
use super::super::ProvisionalField;
use super::*;

fn complete(title: &PlaybackManifest) -> LiveManifest {
    let chunks = chunks(title, &[(2, 13), (5, 30)]);
    live(title, &chunks, chunks.len())
}

/// Changes the finished manifest only, and expects a refusal that says `needle`.
fn differs(title: &PlaybackManifest, edit: impl FnOnce(&mut PlaybackManifest), needle: &str) {
    let mut finished = title.clone();
    edit(&mut finished);
    let error = complete(title).matches_playback(&finished).unwrap_err();
    assert_eq!(error.code(), 8);
    let message = error.to_string();
    let whole = format!("the finished manifest differs: {needle}");
    assert!(message.contains(&whole), "'{whole}' not in: {message}");
}

#[test]
fn a_complete_live_manifest_equals_the_finished_one_and_an_incomplete_one_does_not() {
    for title in &titles() {
        complete(title).matches_playback(title).unwrap();
        for cuts in cuts_in_many(2) {
            let chunks = chunks(title, &cuts);
            let live = live(title, &chunks, chunks.len());
            live.matches_playback(title).unwrap();
        }
        let chunks = chunks(title, &[(2, 13)]);
        let error = live(title, &chunks, 1).matches_playback(title).unwrap_err();
        assert!(error.to_string().contains("not complete"), "{error}");
    }
    // The digests and the sidecar version are the finished manifest's alone.
    let mut finished = hlg();
    finished.producer.sidecar_version = Some(9);
    finished.producer.sidecar_sha256 = Some("0".repeat(64));
    complete(&hlg()).matches_playback(&finished).unwrap();
}

#[test]
fn each_difference_is_named() {
    let hlg = &hlg();
    differs(
        hlg,
        |m| m.producer.analyzer_version = "0.9.0+cuda".into(),
        r#"producer.analyzer_version is "0.9.0+cuda", and "0.8.0" in the live manifest"#,
    );
    differs(
        hlg,
        |m| m.source.size_bytes += 1,
        "source.size_bytes is 1001, and 1000",
    );
    differs(
        hlg,
        |m| m.source.lookup_key = "0".repeat(64),
        "source.lookup_key is",
    );
    differs(
        hlg,
        |m| m.track.width = 1920,
        "track.width is 1920, and 3840",
    );
    differs(
        hlg,
        |m| m.track.time_base.1 = 90,
        "track.time_base[1] is 90, and 1000",
    );
    differs(
        hlg,
        |m| m.leading_skipped = 0,
        "leading_skipped is 0, and 2",
    );
    differs(
        hlg,
        |m| drop(m.analysis.insert("downscale".into(), json!(2))),
        "analysis.downscale is 2, and 1",
    );
    differs(
        hlg,
        |m| drop(m.analysis.insert("crop".into(), json!([0, 0]))),
        "analysis.crop is not in the live manifest",
    );
    differs(
        hlg,
        |m| drop(m.analysis.remove("downscale")),
        "analysis.downscale is only in the live manifest",
    );
    // The last pts changes only the last delta.
    differs(hlg, |m| m.aus.pts[32] += 1, "aus.pts_delta[31] is");
    differs(hlg, |m| m.aus.size[20] += 1, "aus.size[20] is");
    differs(
        hlg,
        |m| m.aus.irap_crc32[1].1 = 7,
        "aus.irap_crc32[1][1] is 7",
    );
    differs(
        hlg,
        |m| m.shots[6].l1.avg_pq += 1,
        "shots.avg[6] is 1601, and 1600",
    );
    differs(
        hlg,
        |m| m.shots.truncate(6),
        "shots.avg has 6 entries, and 7 in the live manifest",
    );
    differs(
        hlg,
        |m| m.coverage[0].class = QualityClass::Approximate,
        r#"coverage[0].class is "approximate", and "full" in the live manifest"#,
    );
    differs(
        hlg,
        |m| m.coverage[0].start = 5,
        "coverage[0].start is 5, and 0 in the live manifest",
    );
    differs(
        hlg,
        |m| {
            m.producer.sidecar_version = None;
            m.producer.sidecar_sha256 = None;
            m.producer.rpu_bin_sha256 = Some("0".repeat(64));
            m.l1_policy = L1Policy::RpuBin;
        },
        r#"l1_policy is "rpu-bin", and "measured" in the live manifest"#,
    );

    let hdr10 = &hdr10();
    differs(
        hdr10,
        |m| m.look = None,
        "look is only in the live manifest",
    );
    differs(
        hdr10,
        |m| m.look.as_mut().unwrap().name = "l3".into(),
        r#"look.name is "l3", and "auto""#,
    );
    differs(
        hdr10,
        |m| m.look.as_mut().unwrap().shots[4].l2[0].trim_slope = 9,
        "look.shots.l2[0].slope[4] is 9, and 1704",
    );
    differs(
        hdr10,
        |m| m.rpu.level5 = Some(Level5::default()),
        "rpu.level5 is {",
    );
    assert_eq!(hdr10.analysis["luminance_mapping"], PQ_MAPPING);
    // A finished manifest that version 1 refuses is no reference.
    let mut invalid = hdr10.clone();
    invalid.shots.clear();
    let error = complete(hdr10).matches_playback(&invalid).unwrap_err();
    assert!(error.to_string().contains("shots is empty"), "{error}");
}

#[test]
fn light_levels_may_differ_only_when_the_header_calls_them_provisional() {
    let title = &hdr10();
    let max_cll: fn(&mut PlaybackManifest) = |m| m.rpu.level6.max_content_light_level = 812;
    let max_fall: fn(&mut PlaybackManifest) = |m| m.rpu.level6.max_frame_average_light_level = 97;
    let mastering: fn(&mut PlaybackManifest) =
        |m| m.rpu.level6.max_display_mastering_luminance = 4000;
    let matches = |provisional: &[ProvisionalField], edit: fn(&mut PlaybackManifest)| {
        let mut header = header(title);
        header.provisional = provisional.to_vec();
        let mut live = LiveManifest::new(header).unwrap();
        live.append(&chunks(title, &[])[0]).unwrap();
        let mut finished = title.clone();
        edit(&mut finished);
        live.matches_playback(&finished)
            .map_err(|error| error.to_string())
    };
    use ProvisionalField::{MaxContentLightLevel, MaxFrameAverageLightLevel};
    let both = [MaxContentLightLevel, MaxFrameAverageLightLevel];
    for (field, edit) in both.into_iter().zip([max_cll, max_fall]) {
        let other = both.into_iter().find(|other| *other != field).unwrap();
        assert_eq!(matches(&[field], edit), Ok(()));
        assert_eq!(matches(&both, edit), Ok(()));
        for provisional in [&[][..], &[other]] {
            let error = matches(provisional, edit).unwrap_err();
            let path = format!("differs: rpu.level6.{} is", field.name());
            assert!(error.contains(&path), "{error}");
        }
    }
    let error = matches(&both, mastering).unwrap_err();
    assert!(
        error.contains("rpu.level6.max_display_mastering_luminance"),
        "{error}"
    );
}
