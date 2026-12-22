//! Unit tests for the L1 scoring, the frame alignment and the sidecar checks.

use super::alignment::{Alignment, RefL1};
use super::scoring::{aggregate_shots, parse_shotlist_text, MetricSummary};
use super::*;

#[test]
fn shotlist_builds_ranges_and_drops_sentinel() {
    let ranges = parse_shotlist_text("0\n10\n25\n40\n", 40).unwrap();
    assert_eq!(ranges, vec![0..10, 10..25, 25..40]);
}

#[test]
fn shotlist_last_shot_extends_to_frame_count_without_sentinel() {
    let ranges = parse_shotlist_text("0\n10\n25\n", 40).unwrap();
    assert_eq!(ranges, vec![0..10, 10..25, 25..40]);
}

#[test]
fn shotlist_rejects_non_increasing_starts() {
    let error = parse_shotlist_text("0\n10\n10\n", 40).unwrap_err();
    assert!(error.to_string().contains("strictly increasing"));
}

#[test]
fn shotlist_rejects_out_of_range_start() {
    let error = parse_shotlist_text("0\n50\n", 40).unwrap_err();
    assert!(error.to_string().contains("outside"));
}

#[test]
fn shotlist_rejects_nonzero_first_start() {
    let error = parse_shotlist_text("5\n10\n", 40).unwrap_err();
    assert!(error.to_string().contains("start at frame 0"));
}

#[test]
fn shotlist_rejects_empty_input() {
    assert!(parse_shotlist_text("\n\n", 40).is_err());
}

#[test]
fn aggregation_applies_min_max_mean_per_shot() {
    let series = [1.0, 5.0, 3.0, 8.0, 2.0, 4.0];
    let shots = vec![0..3, 3..6];
    assert_eq!(
        aggregate_shots(&series, &shots, ShotAggregate::Max),
        vec![5.0, 8.0]
    );
    assert_eq!(
        aggregate_shots(&series, &shots, ShotAggregate::Min),
        vec![1.0, 2.0]
    );
    assert_eq!(
        aggregate_shots(&series, &shots, ShotAggregate::Mean),
        vec![3.0, 14.0 / 3.0]
    );
}

#[test]
fn limits_pass_at_the_boundary_and_without_limits() {
    let summary = MetricSummary {
        bias: -0.5,
        max_error: 1.0,
    };
    assert!(limit_breaches("peak", summary, Some(0.5), Some(1.0)).is_empty());
    assert!(limit_breaches("peak", summary, None, None).is_empty());
}

#[test]
fn bias_limit_applies_to_the_absolute_value() {
    for bias in [0.6, -0.6] {
        let summary = MetricSummary {
            bias,
            max_error: 0.0,
        };
        let breaches = limit_breaches("minimum", summary, Some(0.5), Some(1.0));
        assert_eq!(breaches.len(), 1, "bias {bias}");
        assert!(breaches[0].starts_with("minimum: bias"));
    }
}

#[test]
fn error_limit_and_nan_are_breaches() {
    let summary = MetricSummary {
        bias: 0.0,
        max_error: 1.5,
    };
    let breaches = limit_breaches("max-RGB average", summary, Some(0.5), Some(1.0));
    assert_eq!(breaches.len(), 1);
    assert!(breaches[0].starts_with("max-RGB average: largest error"));

    let nan = MetricSummary {
        bias: f64::NAN,
        max_error: f64::NAN,
    };
    assert_eq!(limit_breaches("peak", nan, Some(0.5), Some(1.0)).len(), 2);
}

#[test]
fn scene_mismatches_counts_missed_and_extra_cuts() {
    assert_eq!(scene_mismatches(&[0, 24, 48], &[0, 25, 48]), (0, 0));
    assert_eq!(scene_mismatches(&[0, 24, 48], &[0, 48, 60]), (1, 1));
    assert_eq!(scene_mismatches(&[0, 24], &[0, 24, 30, 40]), (0, 2));
    // One reference cut cannot absorb two of ours, nor the other way round.
    assert_eq!(scene_mismatches(&[24], &[23, 25]), (0, 1));
    assert_eq!(scene_mismatches(&[23, 25], &[24]), (1, 0));
    assert_eq!(scene_mismatches(&[10, 11], &[11, 12]), (0, 0));
}

fn rows(labels: std::ops::Range<usize>) -> Vec<RefL1> {
    labels
        .enumerate()
        .map(|(index, frame)| RefL1 {
            line: index + 2,
            frame,
            min_pq: 0,
            max_pq: 0.0,
            avg_pq: 0,
        })
        .collect()
}

fn sidecar(json: serde_json::Value) -> L1Sidecar {
    serde_json::from_value(json).unwrap()
}

fn sidecar_v(version: u32, decoded: usize, source: serde_json::Value) -> L1Sidecar {
    sidecar(serde_json::json!({
        "version": version,
        "min_percentile": 0.01,
        "source": source,
        "frames": {
            "min_pq_12bit": vec![0; decoded],
            "avg_luma_pq_12bit": vec![0; decoded],
            "avg_max_rgb_pq_12bit": vec![0; decoded],
        },
    }))
}

#[test]
fn report_names_the_sidecar_peak_estimator() {
    let mut json = serde_json::json!({
        "version": 6,
        "min_percentile": 0.01,
        "peak_estimator": "st2094-10",
        "frames": {
            "min_pq_12bit": [0],
            "avg_luma_pq_12bit": [0],
            "avg_max_rgb_pq_12bit": [0],
        },
    });
    assert_eq!(
        peak_estimator_line(&sidecar(json.clone())),
        "peak:      --peak-estimator st2094-10"
    );
    json.as_object_mut().unwrap().remove("peak_estimator");
    assert_eq!(
        peak_estimator_line(&sidecar(json)),
        "peak:      --peak-estimator not recorded"
    );
}

#[test]
fn leading_pictures_come_from_a_consistent_v5_sidecar() {
    let source = serde_json::json!({ "stream_frames": 12, "leading_skipped_frames": 2 });
    assert_eq!(
        leading_pictures(Some(&sidecar_v(5, 10, source)), 10).unwrap(),
        2
    );
    assert_eq!(leading_pictures(None, 10).unwrap(), 0);
    // Before version 5 nothing records them, even if a field is present.
    let source = serde_json::json!({ "stream_frames": 12, "leading_skipped_frames": 2 });
    assert_eq!(
        leading_pictures(Some(&sidecar_v(4, 10, source)), 10).unwrap(),
        0
    );
}

#[test]
fn leading_pictures_refuse_an_inconsistent_sidecar() {
    let error = leading_pictures(Some(&sidecar_v(5, 10, serde_json::json!({}))), 10)
        .unwrap_err()
        .to_string();
    assert!(error.contains("does not record"), "{error}");

    let source = serde_json::json!({ "stream_frames": 13, "leading_skipped_frames": 2 });
    let error = leading_pictures(Some(&sidecar_v(5, 10, source)), 10)
        .unwrap_err()
        .to_string();
    assert!(error.contains("does not describe"), "{error}");

    let source = serde_json::json!({ "stream_frames": 12, "leading_skipped_frames": 2 });
    let error = leading_pictures(Some(&sidecar_v(5, 10, source)), 9)
        .unwrap_err()
        .to_string();
    assert!(error.contains("sidecar frame count mismatch"), "{error}");

    assert!(leading_pictures(None, 0).is_err());
}

#[test]
fn a_stream_reference_skips_the_leading_pictures() {
    assert_eq!(
        align_reference(&rows(0..12), 10, 2, true).unwrap(),
        Alignment {
            skip: 2,
            offset: 2,
            coordinates: Coordinates::Stream
        }
    );
    // Our own export: one row per decoded frame, labelled with stream frames.
    assert_eq!(
        align_reference(&rows(2..12), 10, 2, true).unwrap(),
        Alignment {
            skip: 0,
            offset: 2,
            coordinates: Coordinates::Stream
        }
    );
}

#[test]
fn without_leading_pictures_alignment_is_unchanged() {
    assert_eq!(
        align_reference(&rows(0..10), 10, 0, true).unwrap(),
        Alignment {
            skip: 0,
            offset: 0,
            coordinates: Coordinates::Stream
        }
    );
    assert!(align_reference(&rows(0..11), 10, 0, true).is_err());
    assert!(align_reference(&rows(0..9), 10, 0, true).is_err());
}

#[test]
fn decoded_labels_from_zero_keep_decoded_coordinates() {
    assert_eq!(
        align_reference(&rows(0..10), 10, 2, true).unwrap(),
        Alignment {
            skip: 0,
            offset: 0,
            coordinates: Coordinates::Decoded
        }
    );
}

#[test]
fn other_layouts_are_refused() {
    // One row too many, a stream reference that misses its last frame, a label start that
    // is neither 0 nor inside the leading pictures.
    for labels in [0..13, 0..11, 3..12, 1..11] {
        let error = align_reference(&rows(labels.clone()), 10, 2, true)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("frame count mismatch"),
            "{labels:?}: {error}"
        );
        assert!(!error.contains("sidecar v5"), "{labels:?}: {error}");
    }
    let error = align_reference(&rows(0..12), 10, 0, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("sidecar v5"), "{error}");
}

#[test]
fn labels_must_count_up_by_one() {
    let mut gap = rows(0..12);
    gap[5].frame = 6;
    let error = align_reference(&gap, 10, 2, true).unwrap_err().to_string();
    assert!(error.contains("line 7"), "{error}");

    let mut duplicate = rows(0..10);
    duplicate[3].frame = 2;
    assert!(align_reference(&duplicate, 10, 0, true).is_err());
}

#[test]
fn shots_move_to_our_frames() {
    // Joker-like: two leading pictures, the stream shot list starts at 0.
    let stream = parse_shotlist_text("0\n151\n301\n1448\n", 1448).unwrap();
    let (shots, dropped) = to_decoded_ranges(&stream, 2);
    assert_eq!(shots, vec![0..149, 149..299, 299..1446]);
    assert_eq!(dropped, 0);

    // A shot entirely in the leading pictures is dropped; the rest still covers 0..n.
    let stream = parse_shotlist_text("0\n2\n5\n", 12).unwrap();
    let (shots, dropped) = to_decoded_ranges(&stream, 2);
    assert_eq!(shots, vec![0..3, 3..10]);
    assert_eq!(dropped, 1);
    let stream = parse_shotlist_text("0\n1\n5\n", 12).unwrap();
    assert_eq!(to_decoded_ranges(&stream, 2), (vec![0..3, 3..10], 1));
}

#[test]
fn cuts_move_to_our_frames() {
    // Leading = 2, decoded = 10, stream end 12: L-1 and L are dropped, L+1 becomes 1, the
    // sentinel 12 is dropped.
    assert_eq!(
        to_decoded_cuts(&[0, 1, 2, 3, 7, 12], 2, 10).unwrap(),
        (vec![1, 5], 2)
    );
    assert_eq!(to_decoded_cuts(&[0, 4, 10], 0, 10).unwrap(), (vec![4], 0));
}

#[test]
fn cuts_beyond_the_reference_are_refused() {
    assert!(to_decoded_cuts(&[4, 13], 2, 10).is_err());
    assert!(to_decoded_cuts(&[4, 11], 0, 10).is_err());
    assert!(to_decoded_cuts(&[-1], 0, 10).is_err());
}

#[test]
fn aggregation_is_exact_for_per_shot_expanded_reference() {
    // A per-frame series expanded from per-shot XML is constant within each shot;
    // max and mean must both recover the original per-shot value exactly.
    let expanded = [7.0, 7.0, 7.0, 2.0, 2.0];
    let shots = vec![0..3, 3..5];
    assert_eq!(
        aggregate_shots(&expanded, &shots, ShotAggregate::Max),
        vec![7.0, 2.0]
    );
    assert_eq!(
        aggregate_shots(&expanded, &shots, ShotAggregate::Mean),
        vec![7.0, 2.0]
    );
}
