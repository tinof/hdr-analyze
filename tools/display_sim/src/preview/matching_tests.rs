//! The pts matching as a pure function (plan "Build decisions", tests): reordered B-frames,
//! variable durations, two leading RASL pictures and a cut. The expected stream indices are
//! the pts ranks, worked out by hand for each table.

use dovi_rpu_builder::manifest::crc32;
use dovi_rpu_builder::L1;

use super::*;
use crate::preview::manifest_fixtures::{manifest, simple, Au};

const L1_A: L1 = L1 {
    min_pq: 10,
    avg_pq: 2000,
    max_pq: 3000,
};
const L1_B: L1 = L1 {
    min_pq: 5,
    avg_pq: 300,
    max_pq: 1500,
};

/// Decode order of the fixture's first GOP (`aus.pts_delta` 167, -84, -41, 83, 208, -83, -42,
/// 84 from pts 0), as x265 writes B-frames; the decoder outputs them sorted.
const B_FRAMES: [i64; 9] = [0, 167, 83, 42, 125, 333, 250, 208, 292];

#[test]
fn reordered_b_frames_map_to_their_pts_rank() {
    let map = PresentationMap::new(&B_FRAMES, &[], 0, &[0]).unwrap();
    let output = [0, 42, 83, 125, 167, 208, 250, 292, 333];
    for (decoded, &pts) in output.iter().enumerate() {
        let frame = map.check(decoded as u64, Some(pts)).unwrap();
        assert_eq!(
            (frame.stream, frame.pts, frame.shot),
            (decoded as u64, pts, 0)
        );
    }
    map.finish(9).unwrap();
    // Decode order is not presentation order: decoded frame 1 must be pts 42, not 167.
    let error = map.check(1, Some(167)).unwrap_err().to_string();
    assert!(
        error.contains("pts 167") && error.contains("pts 42"),
        "{error}"
    );
}

/// Durations of 40, 50, 10 and 75 ticks: identity comes from the pts, not a rate.
#[test]
fn variable_durations_keep_the_pts_rank() {
    let pts = [0, 40, 90, 100, 175];
    let map = PresentationMap::new(&pts, &[], 0, &[0, 3]).unwrap();
    let frames: Vec<FrameRef> = pts
        .iter()
        .enumerate()
        .map(|(decoded, &pts)| map.check(decoded as u64, Some(pts)).unwrap())
        .collect();
    assert_eq!(
        frames.iter().map(|frame| frame.shot).collect::<Vec<_>>(),
        [0, 0, 0, 1, 1]
    );
    // A constant 24 fps clock (41.7 ticks) would put pts 100 at frame 2; the rank says 3.
    assert_eq!(frames[3].stream, 3);
    assert!(map.check(2, Some(83)).is_err());
}

/// An open-GOP cut: the CRA (pts 100) comes first in decode order, then its two RASL pictures
/// (pts 20 and 60), which the decoder never outputs. Decoded frame 0 is stream frame 2; the
/// shot starting at stream frame 3 starts at decoded frame 1.
#[test]
fn two_leading_rasl_pictures_are_removed_once() {
    let decode_order = [100, 20, 60, 180, 140, 220];
    let map = PresentationMap::new(&decode_order, &[], 2, &[0, 3]).unwrap();
    assert_eq!((map.pictures(), map.decoded_count()), (6, 4));
    let output = [100, 140, 180, 220];
    let frames: Vec<FrameRef> = output
        .iter()
        .enumerate()
        .map(|(decoded, &pts)| map.check(decoded as u64, Some(pts)).unwrap())
        .collect();
    assert_eq!(
        frames
            .iter()
            .map(|frame| (frame.stream, frame.shot))
            .collect::<Vec<_>>(),
        [(2, 0), (3, 1), (4, 1), (5, 1)]
    );
    map.finish(4).unwrap();
    // Not removing them would put a RASL pts first; removing them twice would skip pts 100.
    assert!(map.check(0, Some(20)).is_err());
    assert!(map.check(0, Some(140)).is_err());
    // The stream has no fifth decodable frame.
    assert!(map.check(4, Some(260)).is_err());
    assert!(map.finish(3).is_err());
}

/// A cut between stream frames 3 and 4 with B-frames around it; a packet without a picture
/// (an end-of-sequence AU, decode index 2) takes no rank.
#[test]
fn a_cut_and_a_non_picture_packet() {
    let decode_order = [0, 125, 400, 42, 83, 167, 250, 208];
    let map = PresentationMap::new(&decode_order, &[2], 0, &[0, 4]).unwrap();
    assert_eq!(map.pictures(), 7);
    assert_eq!(map.stream_index(400), None);
    let sorted = [0, 42, 83, 125, 167, 208, 250];
    let shots: Vec<usize> = sorted
        .iter()
        .enumerate()
        .map(|(decoded, &pts)| map.check(decoded as u64, Some(pts)).unwrap().shot)
        .collect();
    assert_eq!(shots, [0, 0, 0, 0, 1, 1, 1]);
    assert_eq!((map.shot_range(0), map.shot_range(1)), ((0, 4), (4, 7)));
}

#[test]
fn ambiguous_or_missing_timestamps_are_refused() {
    assert!(PresentationMap::new(&[0, 42, 42], &[], 0, &[0]).is_err());
    let map = PresentationMap::new(&[0, 42], &[], 0, &[0]).unwrap();
    assert!(map.check(0, None).is_err());
    assert!(PresentationMap::new(&[0, 42], &[], 2, &[0]).is_err());
    assert!(PresentationMap::new(&[0, 42], &[], 0, &[1]).is_err());
    assert!(PresentationMap::new(&[0, 42], &[], 0, &[0, 2]).is_err());
}

fn au(pts: i64, data: &[u8], irap: bool) -> Au {
    Au {
        pts,
        size: data.len() as u32,
        irap_crc: irap.then(|| crc32(data)),
    }
}

/// Packets in decode order through the AU matcher: B-frames, an IRAP CRC, a cut.
#[test]
fn every_packet_is_matched_in_decode_order() {
    let packets: [(i64, &[u8], bool); 5] = [
        (0, b"irap", true),
        (125, b"p", false),
        (42, b"b1", false),
        (83, b"b2x", false),
        (167, b"irap2", true),
    ];
    let aus: Vec<Au> = packets
        .iter()
        .map(|&(pts, data, irap)| au(pts, data, irap))
        .collect();
    let manifest = manifest(&aus, &[], 0, &[(0, L1_A), (3, L1_B)]);
    let map = PresentationMap::new(&manifest.aus.pts, &[], 0, &[0, 3]).unwrap();
    let mut check = PacketCheck::new(&manifest, &map).unwrap();
    let rows: Vec<PacketRow> = packets
        .iter()
        .enumerate()
        .map(|(position, &(pts, data, _))| check.next(Some(pts), position as i64, data).unwrap())
        .collect();
    check.finish().unwrap();
    let streams: Vec<u64> = rows.iter().map(|row| row.picture.unwrap().0).collect();
    assert_eq!(streams, [0, 3, 1, 2, 4]);
}

#[test]
fn a_packet_that_differs_from_the_table_is_refused() {
    let manifest = simple(3, &[(0, L1_A)]);
    let map = PresentationMap::new(&manifest.aus.pts, &[], 0, &[0]).unwrap();
    let run = |packets: &[(Option<i64>, i64, &[u8])]| -> Result<()> {
        let mut check = PacketCheck::new(&manifest, &map)?;
        for &(pts, position, data) in packets {
            check.next(pts, position, data)?;
        }
        check.finish()
    };
    run(&[(Some(0), 0, b""), (Some(42), 1, b""), (Some(84), 2, b"")]).unwrap();
    // A shifted timestamp, a wrong size, a laced block, no pts, a truncated file.
    let shifted = run(&[(Some(0), 0, b""), (Some(43), 1, b"")]).unwrap_err();
    assert!(shifted.to_string().contains("reason 1"), "{shifted:#}");
    let size = run(&[(Some(0), 0, b"x")]).unwrap_err();
    assert!(size.to_string().contains("reason 2"), "{size:#}");
    let laced = run(&[(Some(0), 5, b""), (Some(42), 5, b"")]).unwrap_err();
    assert!(laced.to_string().contains("reason 5"), "{laced:#}");
    assert!(run(&[(None, 0, b"")]).is_err());
    assert!(run(&[(Some(0), -1, b"")]).is_err());
    let truncated = run(&[(Some(0), 0, b""), (Some(42), 1, b"")]).unwrap_err();
    assert!(truncated.to_string().contains("truncated"), "{truncated:#}");
    // Out of order: the table's next AU is pts 42.
    let order = run(&[(Some(0), 0, b""), (Some(84), 1, b"")]).unwrap_err();
    assert!(order.to_string().contains("reason 4"), "{order:#}");
}

/// A picture outside the coverage gets no manifest L1, which display_preview refuses; a
/// non-picture packet passes.
#[test]
fn a_picture_without_manifest_l1_is_refused() {
    let mut manifest = simple(4, &[(0, L1_A), (2, L1_B)]);
    manifest.coverage[0].end = 2;
    let map = PresentationMap::new(&manifest.aus.pts, &[], 0, &[0, 2]).unwrap();
    let mut check = PacketCheck::new(&manifest, &map).unwrap();
    check.next(Some(0), 0, b"").unwrap();
    check.next(Some(42), 1, b"").unwrap();
    let error = check.next(Some(84), 2, b"").unwrap_err().to_string();
    assert!(error.contains("without manifest L1"), "{error}");

    let aus = [au(0, b"i", true), au(42, b"", false), au(84, b"p", false)];
    let manifest = crate::preview::manifest_fixtures::manifest(&aus, &[1], 0, &[(0, L1_A)]);
    let map = PresentationMap::new(&manifest.aus.pts, &[1], 0, &[0]).unwrap();
    let mut check = PacketCheck::new(&manifest, &map).unwrap();
    assert_eq!(check.next(Some(0), 0, b"i").unwrap().picture.unwrap().0, 0);
    assert_eq!(check.next(Some(42), 1, b"").unwrap().picture, None);
    assert_eq!(check.next(Some(84), 2, b"p").unwrap().picture.unwrap().0, 1);
    check.finish().unwrap();
}
