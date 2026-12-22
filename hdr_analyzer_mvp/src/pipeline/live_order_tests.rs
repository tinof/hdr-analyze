use super::*;
use crate::au_table::{AuRecorder, AuSource, AuTrack, SceneSettings};
use crate::leading_pictures::NalFraming;

const CRA: u8 = 21;
const RASL_R: u8 = 9;
const TRAIL_R: u8 = 1;
const EOS: u8 = 36;

pub(crate) fn recorder() -> AuRecorder {
    AuRecorder::from_parts(
        NalFraming::LengthPrefixed(4),
        AuSource {
            file_name: "film.mkv".into(),
            size_bytes: 1,
            head_sha256: String::new(),
            tail_sha256: String::new(),
        },
        AuTrack {
            container: "matroska".into(),
            codec: "hevc".into(),
            width: 64,
            height: 64,
            codec_private_sha256: String::new(),
            time_base: [1, 1000],
        },
    )
}

/// Feeds one packet with a single NAL unit of `kind`.
pub(crate) fn feed(recorder: &mut AuRecorder, position: usize, kind: u8, pts: i64) {
    let packet = [0, 0, 0, 3, kind << 1, 1, 0x80];
    recorder.observe_packet(Some(pts), position as i64, &packet);
}

fn scene() -> SceneSettings {
    SceneSettings {
        detector: "global".into(),
        metric: "hist".into(),
        threshold: 3.0,
        min_length: 12,
    }
}

/// Runs the live check over `packets` (decode order), with the decoder output `delay` packets
/// behind, and the whole-film check of [`AuRecorder::finish`] over the same data. Returns the
/// number of frames the live check passed before its error, and both verdicts.
fn both_checks(
    packets: &[(u8, i64)],
    outputs: &[Option<i64>],
    delay: usize,
) -> (u64, Result<(), String>, Result<(), String>) {
    let mut recorder = recorder();
    let mut order = PictureOrder::default();
    let mut waiting = outputs.iter();
    let mut live = Ok(());
    for (index, &(kind, pts)) in packets.iter().enumerate() {
        feed(&mut recorder, index, kind, pts);
        if live.is_ok() {
            if index >= delay {
                waiting.by_ref().take(1).for_each(|&pts| order.output(pts));
            }
            live = order.advance(&recorder.recorded().unwrap(), false);
        }
    }
    if live.is_ok() {
        waiting.for_each(|&pts| order.output(pts));
        live = order.advance(&recorder.recorded().unwrap(), true);
    }
    recorder.set_output_pts(outputs.to_vec());
    let whole = recorder
        .finish(None, scene())
        .map(|_| ())
        .map_err(|error| error.to_string());
    (order.matched, live, whole)
}

/// CRA, one RASL picture, then groups of P and two B pictures; an end-of-sequence packet between.
const PACKETS: [(u8, i64); 9] = [
    (CRA, 40),
    (RASL_R, 20),
    (TRAIL_R, 160),
    (TRAIL_R, 80),
    (TRAIL_R, 120),
    (EOS, 161),
    (TRAIL_R, 280),
    (TRAIL_R, 200),
    (TRAIL_R, 240),
];
const OUTPUTS: [i64; 7] = [40, 80, 120, 160, 200, 240, 280];

#[test]
fn a_film_in_pts_order_passes_with_its_leading_pictures_and_other_packets() {
    let outputs = OUTPUTS.map(Some);
    // From 3 on, every picture is read before it is output.
    for delay in 3..PACKETS.len() {
        let (matched, live, whole) = both_checks(&PACKETS, &outputs, delay);
        assert_eq!((live, whole), (Ok(()), Ok(())), "delay {delay}");
        assert_eq!(matched, 7);
    }
}

#[test]
fn every_break_of_the_rule_is_found_when_it_shows() {
    let outputs = OUTPUTS.map(Some);
    let changed = |index: usize, packet: (u8, i64)| {
        let mut packets = PACKETS;
        packets[index] = packet;
        packets
    };
    let output = |index: usize, pts: Option<i64>| {
        let mut outputs = outputs;
        outputs[index] = pts;
        outputs
    };
    // (packets, outputs, what the live check says, the frames it passed before)
    type Case<'a> = (&'a [(u8, i64)], &'a [Option<i64>], &'a str, u64);
    let cases: [Case<'_>; 7] = [
        (
            &changed(8, (TRAIL_R, 100)),
            &outputs,
            "the picture with pts 100 came after pts 160 was output",
            4,
        ),
        (
            &changed(8, (TRAIL_R, 80)),
            &outputs,
            "two video packets have the same pts 80",
            4,
        ),
        (
            &changed(5, (EOS, 120)),
            &outputs,
            "two video packets have the same pts 120",
            1,
        ),
        (
            &PACKETS,
            &output(1, Some(120)),
            "output frame 1 has pts 120, but pts order says 80",
            1,
        ),
        (&PACKETS, &output(2, None), "output frame 2 has no pts", 2),
        (
            &PACKETS,
            &outputs[..6],
            "the decoder did not output the picture with pts 280",
            6,
        ),
        (
            &PACKETS,
            &[&outputs[..], &[Some(320)]].concat(),
            "output frame 7 has pts 320, which no picture has",
            7,
        ),
    ];
    for (packets, outputs, reason, passed) in cases {
        let (matched, live, whole) = both_checks(packets, outputs, 4);
        let live = live.unwrap_err();
        assert!(live.contains(reason), "{live}");
        assert_eq!(matched, passed, "{reason}");
        whole.unwrap_err();
    }
}

/// A picture nothing has settled yet is not judged: a stream whose first frame comes out before
/// the picture after it is read.
#[test]
fn outputs_wait_for_the_count_of_leading_pictures() {
    let mut recorder = recorder();
    let mut order = PictureOrder::default();
    feed(&mut recorder, 0, CRA, 40);
    order.output(Some(40));
    order.advance(&recorder.recorded().unwrap(), false).unwrap();
    assert_eq!(order.matched, 0);
    feed(&mut recorder, 1, RASL_R, 20);
    order.advance(&recorder.recorded().unwrap(), false).unwrap();
    assert_eq!(order.matched, 0);
    feed(&mut recorder, 2, TRAIL_R, 80);
    order.advance(&recorder.recorded().unwrap(), false).unwrap();
    assert_eq!(order.matched, 1);
}

#[test]
fn random_damage_gets_the_whole_film_verdict() {
    let mut state = 7u64;
    let mut random = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % bound
    };
    let (mut passed, mut failed) = (0, 0);
    for round in 0..4000 {
        // Groups of a P picture and B pictures before it in output order.
        let mut packets = vec![(CRA, 1000)];
        for leading in 0..random(3) as i64 {
            packets.push((RASL_R, 900 + 10 * leading));
        }
        let mut pts = 1000;
        for _ in 0..2 + random(6) {
            let group = 1 + random(4) as i64;
            packets.push((TRAIL_R, pts + 40 * group));
            packets.extend((1..group).map(|b| (TRAIL_R, pts + 40 * b)));
            pts += 40 * group;
        }
        let leading = packets.iter().filter(|packet| packet.0 == RASL_R).count();
        let mut outputs: Vec<Option<i64>> = {
            let mut sorted: Vec<i64> = packets.iter().map(|packet| packet.1).collect();
            sorted.sort_unstable();
            sorted[leading..].iter().copied().map(Some).collect()
        };
        match random(4) {
            0 => {
                let index = random(packets.len());
                packets[index].1 += 40 * (random(9) as i64 - 4) + random(2) as i64;
            }
            1 => {
                let (a, b) = (random(outputs.len()), random(outputs.len()));
                outputs.swap(a, b);
            }
            _ => {}
        }
        // At least the group's P and first B are read before the frame before them comes out.
        let (_, live, whole) = both_checks(&packets, &outputs, 5);
        assert_eq!(
            live.is_ok(),
            whole.is_ok(),
            "round {round}: {live:?} against {whole:?}\n{packets:?}\n{outputs:?}"
        );
        *(if whole.is_ok() {
            &mut passed
        } else {
            &mut failed
        }) += 1;
    }
    assert!(passed > 1000 && failed > 1000, "{passed} {failed}");
}
