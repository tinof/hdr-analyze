use super::super::rpu::StudioData;
use super::*;

/// Pictures in presentation order from `(pts, packet, keyframe)`.
fn pictures(rows: &[(i64, usize, bool)]) -> Vec<Picture> {
    rows.iter()
        .map(|&(pts, packet, keyframe)| Picture {
            pts,
            packet,
            keyframe,
            studio: StudioData {
                l1: [0, 1000, 3000],
                anchor: 1000,
                starts_shot: false,
            },
        })
        .collect()
}

fn entry(pts: i64, packet: usize) -> EntryPoint {
    EntryPoint {
        pts,
        packet,
        position: 100 * packet as i64,
        sets: None,
    }
}

/// An open GOP of four: `K0 P4 B2 | K8 B6 | P12 B10 ...` in decode order; each keyframe after the
/// first has one leading picture, which is shown before it.
fn open_gop() -> (Vec<Picture>, Vec<EntryPoint>, Vec<i64>) {
    let packets = vec![0, 4, 2, 8, 6, 12, 10, 16, 14, 20, 18];
    let rows: Vec<(i64, usize, bool)> = (0..=10)
        .map(|index| {
            let pts = 2 * index;
            let packet = packets.iter().position(|&packet| packet == pts).unwrap();
            (pts, packet, pts % 8 == 0)
        })
        .collect();
    let entries = vec![entry(0, 0), entry(8, 3), entry(16, 7)];
    (pictures(&rows), entries, packets)
}

#[test]
fn a_leading_picture_decodes_from_the_keyframe_before_its_own() {
    let (shot, entries, packets) = open_gop();
    let at = |pts: i64| {
        let ranges = decode_ranges(&shot, |picture| picture.pts == pts, &entries, &packets);
        assert_eq!(ranges.len(), 1);
        ranges[0].clone()
    };
    let leading = at(6);
    assert_eq!((leading.position, leading.packets.len()), (0, 5));
    assert_eq!(leading.packets, [0, 4, 2, 8, 6]);
    assert_eq!(leading.wanted, [6]);
    let trailing = at(10);
    assert_eq!(trailing.position, 300);
    assert_eq!(trailing.packets, [8, 6, 12, 10]);
    // Pictures before the first keyframe on screen (RADL) start with it.
    let radl = pictures(&[(-2, 1, false), (0, 0, true)]);
    let ranges = decode_ranges(&radl, |p| !p.keyframe, &[entry(0, 0)], &[0, -2]);
    assert_eq!(ranges[0].packets, [0, -2]);
}

/// Frames in decode order, a keyframe every 24.
fn long_shot(frames: usize) -> (Vec<Picture>, Vec<EntryPoint>, Vec<i64>) {
    let rows: Vec<(i64, usize, bool)> = (0..frames)
        .map(|frame| (frame as i64, frame, frame % 24 == 0))
        .collect();
    let entries = (0..frames)
        .step_by(24)
        .map(|frame| entry(frame as i64, frame))
        .collect();
    (
        pictures(&rows),
        entries,
        (0..frames as i64).collect::<Vec<i64>>(),
    )
}

#[test]
fn a_long_shot_is_split_at_keyframes_and_every_wanted_picture_is_in_one_part() {
    let (shot, entries, packets) = long_shot(110);
    let parts = decode_ranges(&shot, |picture| !picture.keyframe, &entries, &packets);
    let firsts: Vec<i64> = parts.iter().map(|part| part.packets[0]).collect();
    assert_eq!(firsts, [0, 48, 96]);
    let wanted: Vec<i64> = parts.iter().flat_map(|part| part.wanted.clone()).collect();
    let expected: Vec<i64> = (0..110).filter(|pts| pts % 24 != 0).collect();
    assert_eq!(wanted, expected);

    // 48 pictures are one part, and a part with nothing to decode is none.
    let (shot, entries, packets) = long_shot(48);
    assert_eq!(decode_ranges(&shot, |_| true, &entries, &packets).len(), 1);
    assert!(decode_ranges(&shot, |_| false, &entries, &packets).is_empty());
}

fn light(code: f64, nits: f64) -> PictureLight {
    PictureLight {
        min_pq: code / 4095.0 / 10.0,
        avg_luma_pq: code / 4095.0 / 2.0,
        avg_max_rgb_pq: code / 4095.0,
        max_rgb_pq: code / 4095.0 * 2.0,
        luminance_nits: nits,
    }
}

/// Six frames with keyframes at 0 and 4; frame 2 is as near to one as to the other.
#[test]
fn an_estimated_shot_keeps_the_estimate_and_fills_its_frames_with_the_nearest() {
    let shot = Shot {
        start: 30,
        pictures: pictures(&[
            (0, 0, true),
            (1, 1, false),
            (2, 2, false),
            (3, 3, false),
            (4, 4, true),
            (5, 5, false),
        ]),
    };
    let mut measured = HashMap::from([(0, light(1000.0, 8.0)), (4, light(1300.0, 11.0))]);
    let estimated = Decision::Estimated {
        mean_code: 1100.0,
        decode_middle: false,
    };
    let codes = |shot: &FinalShot| -> Vec<u16> {
        let frames = shot.frames.iter();
        frames
            .map(|frame| pq_to_12bit(frame.avg_max_rgb_pq))
            .collect()
    };
    let finished = final_shot(&shot, &estimated, &measured);
    assert_eq!(codes(&finished), [1000, 1000, 1000, 1300, 1300, 1300]);
    let scene = &finished.scene;
    assert_eq!((scene.start, scene.end), (30, 35));
    // The estimate, not the 1150 of the frames; the rest is what the frames say.
    assert_eq!(scene.avg_max_rgb_pq_12bit, 1100);
    assert_eq!(scene.avg_luma_pq_12bit, 575);
    assert_eq!((scene.min_pq_12bit, scene.max_pq_12bit), (100, 2600));
    assert_eq!(scene.mean_luminance_nits, Some(9.5));

    // The middle frame (30 + 35) / 2 is frame 2 of the shot; decoded, it stands for itself.
    measured.insert(2, light(1500.0, 20.0));
    let finished = final_shot(&shot, &estimated, &measured);
    assert_eq!(codes(&finished), [1000, 1000, 1500, 1500, 1300, 1300]);
    assert_eq!(finished.scene.avg_max_rgb_pq_12bit, 1100);
}

#[test]
fn a_fully_decoded_shot_has_the_mean_of_its_frames() {
    let shot = Shot {
        start: 0,
        pictures: pictures(&[(0, 0, true), (1, 1, false), (2, 2, false)]),
    };
    let measured = HashMap::from([
        (0, light(1000.0, 8.0)),
        (1, light(1001.0, 9.0)),
        (2, light(1003.0, 13.0)),
    ]);
    let finished = final_shot(&shot, &Decision::Full, &measured);
    // 3004 / 3 = 1001.33.
    assert_eq!(finished.scene.avg_max_rgb_pq_12bit, 1001);
    assert_eq!(finished.scene.mean_luminance_nits, Some(10.0));
}

#[test]
fn a_shot_waits_until_all_its_keyframes_are_measured() {
    let shot = pictures(&[(0, 0, true), (1, 1, false), (2, 2, true)]);
    let mut measured = HashMap::from([(0, light(1000.0, 8.0))]);
    assert!(keyframe_lights(&shot, &measured).is_none());
    measured.insert(2, light(2047.5, 90.0));
    let keyframes = keyframe_lights(&shot, &measured).unwrap();
    assert_eq!(keyframes.len(), 2);
    assert_eq!((keyframes[1].frame, keyframes[1].nits), (2, 90.0));
    // In codes and not rounded.
    assert!((keyframes[1].mean_code - 2047.5).abs() < 1e-9);
    // No keyframe at all is an answer, not a wait.
    assert_eq!(keyframe_lights(&shot[1..2], &measured).unwrap().len(), 0);
}
