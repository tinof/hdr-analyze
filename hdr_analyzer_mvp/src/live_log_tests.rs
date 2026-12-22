use super::*;
use crate::au_table::AU_TABLE_VERSION;

fn start() -> LiveStart {
    LiveStart {
        format: LIVE_LOG_FORMAT,
        version: LIVE_LOG_VERSION,
        analyzer_version: "1.2.3".into(),
        au_table_version: AU_TABLE_VERSION,
        source: AuSource {
            file_name: "film.mkv".into(),
            size_bytes: 9,
            head_sha256: "aa".into(),
            tail_sha256: "bb".into(),
        },
        track: AuTrack {
            container: "matroska".into(),
            codec: "hevc".into(),
            width: 3840,
            height: 2160,
            codec_private_sha256: "cc".into(),
            time_base: [1, 1000],
        },
        leading_skipped: 2,
        scene: SceneSettings {
            detector: "global".into(),
            metric: "hist".into(),
            threshold: 3.0,
            min_length: 12,
        },
        sidecar: serde_json::json!({"version": 9}),
    }
}

fn aus() -> LiveAus {
    LiveAus {
        start: 5,
        rows: Aus {
            count: 3,
            pts_first: 208,
            pts_delta: vec![125, -83],
            size: vec![700, 80, 90],
            non_picture: vec![6],
            irap_crc32: vec![(5, 4_000_000_000)],
        },
    }
}

fn shot(luminance_nits: Vec<f64>) -> LiveShot {
    LiveShot {
        index: 1,
        scene: SceneL1Metadata {
            start: 4,
            end: 6,
            min_pq_12bit: 1,
            avg_luma_pq_12bit: 2,
            avg_max_rgb_pq_12bit: 3,
            max_pq_12bit: 4,
            mean_luminance_nits: (!luminance_nits.is_empty()).then_some(16.735),
        },
        luminance_nits,
    }
}

/// The documented lines (docs/FORMAT_COMPATIBILITY.md "Live log").
#[test]
fn every_record_is_one_line_in_the_documented_form() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.jsonl");
    std::fs::write(&path, "an earlier run\n").unwrap();
    let mut log = LiveLog::create(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    let expected = [
        r#"{"record":"start","format":"hdr-analyze.live-log","version":1,"analyzer_version":"1.2.3","au_table_version":1,"source":{"file_name":"film.mkv","size_bytes":9,"head_sha256":"aa","tail_sha256":"bb"},"track":{"container":"matroska","codec":"hevc","width":3840,"height":2160,"codec_private_sha256":"cc","time_base":[1,1000]},"leading_skipped":2,"scene":{"detector":"global","metric":"hist","threshold":3.0,"min_length":12},"sidecar":{"version":9}}"#,
        r#"{"record":"aus","start":5,"count":3,"pts_first":208,"pts_delta":[125,-83],"size":[700,80,90],"non_picture":[6],"irap_crc32":[[5,4000000000]]}"#,
        r#"{"record":"shot","index":1,"scene":{"start":4,"end":6,"min_pq_12bit":1,"avg_luma_pq_12bit":2,"avg_max_rgb_pq_12bit":3,"max_pq_12bit":4,"mean_luminance_nits":16.735},"luminance_nits":[16.7,16.8,16.705]}"#,
        r#"{"record":"shot","index":1,"scene":{"start":4,"end":6,"min_pq_12bit":1,"avg_luma_pq_12bit":2,"avg_max_rgb_pq_12bit":3,"max_pq_12bit":4}}"#,
        r#"{"record":"end","aus":8,"stream_frames":7,"shots":2,"sidecar_sha256":"dd"}"#,
    ];
    // Each record is in the file when its call returns.
    let written = || std::fs::read_to_string(&path).unwrap();
    let lines = |count: usize| {
        expected[..count]
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    log.start(&start());
    assert_eq!(written(), lines(1));
    log.aus(&aus());
    assert_eq!(written(), lines(2));
    log.shot(&shot(vec![16.7, 16.8, 16.705]));
    log.shot(&shot(Vec::new()));
    assert_eq!(written(), lines(4));
    log.end(&LiveEnd {
        aus: 8,
        stream_frames: 7,
        shots: 2,
        sidecar_sha256: "dd".into(),
    });
    assert!(!log.is_open());
    // Nothing follows the last record.
    log.aus(&aus());
    log.stop("too late");
    drop(log);
    assert_eq!(written(), lines(5));
}

#[test]
fn a_log_that_stops_says_why_and_takes_no_more_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.jsonl");
    let mut log = LiveLog::create(&path).unwrap();
    log.stop("CUDA \"failed\"");
    log.shot(&shot(Vec::new()));
    log.stop("again");
    drop(log);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\"record\":\"stopped\",\"reason\":\"CUDA \\\"failed\\\"\"}\n"
    );

    // A run that fails drops the log without a last record.
    drop(LiveLog::create(&path).unwrap());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\"record\":\"stopped\",\"reason\":\"the run failed\"}\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_write_error_ends_the_log_only() {
    // Every write to /dev/full fails with "no space left on device".
    let mut log = LiveLog::create(Path::new("/dev/full")).unwrap();
    log.aus(&aus());
    assert!(!log.is_open());
    log.shot(&shot(Vec::new()));
}
