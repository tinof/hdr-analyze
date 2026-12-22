//! One fixture for the live format's tests: a stream of 33 AUs with B-frames, two packets without
//! a picture and an open-GOP start, in 7 shots, as three kinds of title. Ranks, shots and row
//! counts are worked out here by counting, never with the crate's table.

mod append;
mod compare;
mod cut;
mod document;
mod matching;

use super::super::tests::{manifest, p81_manifest};
use super::super::{
    crc32, AuVerdict, Aus, Coverage, L1Policy, ManifestLook, ManifestShot, PlaybackManifest,
    QualityClass,
};
use super::{LiveChunk, LiveHeader, LiveManifest, LiveProducer};
use crate::builder::L1;
use crate::composer::HlgComposer;
use crate::params::{nits_to_pq_code, CmMetadata, CmVersion, Level5, Level6, Profile};
use crate::trims::{L2Trim, L3Offsets, L8Trim, ShotTrims};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Irap,
    Picture,
    /// No picture, as an end-of-sequence packet.
    Other,
}
use Kind::{Irap, Other, Picture};

/// Decode order: each AU's kind and its place in pts order. AU 0 is a CRA whose leading pictures
/// (AUs 1 and 2) come before it in pts order.
const STREAM: [(Kind, i64); 33] = [
    (Irap, 2),
    (Picture, 0),
    (Picture, 1),
    (Picture, 6),
    (Picture, 4),
    (Picture, 3),
    (Picture, 5),
    (Picture, 10),
    (Picture, 8),
    (Picture, 7),
    (Picture, 9),
    (Irap, 14),
    (Picture, 12),
    (Picture, 11),
    (Picture, 13),
    (Other, 15),
    (Irap, 16),
    (Picture, 20),
    (Picture, 18),
    (Picture, 17),
    (Picture, 19),
    (Other, 21),
    (Picture, 25),
    (Picture, 23),
    (Picture, 22),
    (Picture, 24),
    (Irap, 29),
    (Picture, 27),
    (Picture, 26),
    (Picture, 28),
    (Picture, 30),
    (Picture, 32),
    (Picture, 31),
];

/// Presentation starts of the shots. The last shot is the picture of AU 31 alone, which decodes
/// before AU 32 of the shot before it: when that shot is final, no row is left.
const STARTS: [u64; 7] = [0, 5, 11, 15, 20, 27, 30];

const AUS: usize = STREAM.len();
const PICTURES: u64 = 31;

/// Rising with the place and unique, with uneven steps.
fn pts(au: usize) -> i64 {
    let place = STREAM[au].1;
    83 + 41 * place + place % 3
}

fn data(au: usize) -> Vec<u8> {
    vec![au as u8 + 1; 3 + au * 7 % 11]
}

/// The presentation index of a picture: how many pictures have an earlier place.
fn rank(au: usize) -> Option<u64> {
    let (kind, place) = STREAM[au];
    let earlier = STREAM
        .iter()
        .filter(|(kind, other)| *kind != Other && *other < place);
    (kind != Other).then(|| earlier.count() as u64)
}

/// The fewest rows that hold every picture below `covered_to`.
fn rows_for(covered_to: u64) -> usize {
    (0..=AUS)
        .find(|&rows| (rows..AUS).all(|au| rank(au).is_none_or(|rank| rank >= covered_to)))
        .unwrap()
}

/// What a matcher must answer for this AU once its shot is known and a continuous read got there.
fn injected(m: &PlaybackManifest, au: usize) -> AuVerdict {
    let Some(rank) = rank(au) else {
        return AuVerdict::Fallback;
    };
    let shot = STARTS.iter().rposition(|start| *start <= rank).unwrap();
    AuVerdict::Inject {
        l1: m.shots[shot].l1,
        scene_refresh: STARTS[shot] == rank,
        shot,
        class: m.coverage[0].class,
    }
}

/// The answers of a finished manifest to AUs `from..` after a start or a seek.
fn expected(m: &PlaybackManifest, from: usize) -> Vec<AuVerdict> {
    let joins = (from..AUS).find(|&au| STREAM[au].0 == Irap).unwrap_or(AUS);
    (from..AUS)
        .map(|au| match au < joins {
            true => AuVerdict::Fallback,
            false => injected(m, au),
        })
        .collect()
}

fn with_stream(mut m: PlaybackManifest, class: QualityClass) -> PlaybackManifest {
    m.aus = Aus {
        pts: (0..AUS).map(pts).collect(),
        size: (0..AUS).map(|au| data(au).len() as u32).collect(),
        non_picture: indices(Other).collect(),
        irap_crc32: indices(Irap)
            .map(|au| (au, crc32(&data(au as usize))))
            .collect(),
    };
    m.leading_skipped = 2;
    let shots = STARTS.iter().zip(0..);
    m.shots = shots
        .map(|(&start, shot)| ManifestShot {
            start,
            l1: L1::new(3 * shot, 1000 + 100 * shot, 3000 + 50 * shot),
        })
        .collect();
    m.coverage = vec![Coverage {
        start: 0,
        end: PICTURES,
        class,
    }];
    m
}

fn indices(kind: Kind) -> impl Iterator<Item = u64> {
    (0..AUS as u64).filter(move |&au| STREAM[au as usize].0 == kind)
}

/// Trims that differ from shot to shot, in the blocks mkvdovi's `auto` writes.
fn trims(shot: i16) -> ShotTrims {
    let code = 1700 + shot as u16;
    ShotTrims {
        l3: Some(L3Offsets::from_signed(-12 * shot, 138 + shot, 2 * shot).unwrap()),
        l8: vec![
            L8Trim {
                trim_power: code,
                ..L8Trim::neutral(1)
            },
            L8Trim {
                trim_saturation_gain: code,
                ..L8Trim::neutral(27)
            },
        ],
        l2: vec![L2Trim {
            trim_slope: code,
            ms_weight: -1,
            ..L2Trim::neutral(nits_to_pq_code(100) as u16)
        }],
    }
}

/// HLG to 8.4, without a look.
fn hlg() -> PlaybackManifest {
    with_stream(manifest(), QualityClass::Full)
}

/// HDR10 to 8.1 with mkvdovi's default look.
fn hdr10() -> PlaybackManifest {
    let mut m = with_stream(p81_manifest(), QualityClass::Full);
    m.look = Some(ManifestLook {
        name: "auto".into(),
        shots: (0..7).map(trims).collect(),
    });
    m
}

/// The HDR10 base layer of a Dolby Vision CM v2.9 film: an 8.1 `rpu` of CM v4.0 with a look, not
/// measured at mkvdovi's defaults, so its class is `approximate`.
fn cm29_film() -> PlaybackManifest {
    let mut m = with_stream(p81_manifest(), QualityClass::Approximate);
    m.source.file_name = "film.mkv".into();
    m.rpu.profile = Profile::P81 {
        source_range: Some((7, 3696)),
    };
    m.rpu.level6 = Level6::from_nits(0.005, 4000.0, 1200.0, 300.0);
    m.rpu.level5 = Some(Level5 {
        left: 0,
        right: 0,
        top: 276,
        bottom: 276,
    });
    let mut shots: Vec<ShotTrims> = (0..7).map(trims).collect();
    shots.iter_mut().for_each(|trims| trims.l2.clear());
    m.look = Some(ManifestLook {
        name: "file:0123456789ab".into(),
        shots,
    });
    assert_eq!(m.rpu.cm_version(), CmVersion::V40);
    m
}

fn titles() -> [PlaybackManifest; 3] {
    let titles = [hlg(), hdr10(), cm29_film()];
    titles.iter().for_each(|m| m.validate().unwrap());
    assert!(titles.iter().all(|m| m.l1_policy == L1Policy::Measured));
    titles
}

fn header(m: &PlaybackManifest) -> LiveHeader {
    LiveHeader {
        producer: LiveProducer {
            mkvdovi_version: m.producer.mkvdovi_version.clone(),
            analyzer_version: m.producer.analyzer_version.clone(),
            au_table_version: m.producer.au_table_version,
            rpu_builder_version: m.producer.rpu_builder_version.clone(),
        },
        source: m.source.clone(),
        track: m.track.clone(),
        leading_skipped: m.leading_skipped,
        analysis: m.analysis.clone(),
        rpu: m.rpu.clone(),
        class: m.coverage[0].class,
        look: m.look.as_ref().map(|look| look.name.clone()),
        provisional: Vec::new(),
    }
}

/// The title in chunks. Each cut ends a chunk after that many shots and rows; the last chunk takes
/// the rest.
fn chunks(m: &PlaybackManifest, cuts: &[(usize, usize)]) -> Vec<LiveChunk> {
    let ends = [cuts, &[(STARTS.len(), AUS)]].concat();
    let mut from = (0, 0);
    let mut chunks = Vec::new();
    for (index, &(shots, rows)) in ends.iter().enumerate() {
        let decode = from.1 as u64..rows as u64;
        chunks.push(LiveChunk {
            lookup_key: m.source.lookup_key.clone(),
            index: index as u64,
            start: decode.start,
            aus: Aus {
                pts: m.aus.pts[from.1..rows].to_vec(),
                size: m.aus.size[from.1..rows].to_vec(),
                non_picture: indices(Other).filter(|au| decode.contains(au)).collect(),
                irap_crc32: m
                    .aus
                    .irap_crc32
                    .iter()
                    .filter(|entry| decode.contains(&entry.0))
                    .copied()
                    .collect(),
            },
            shots: m.shots[from.0..shots].to_vec(),
            covered_to: STARTS.get(shots).copied().unwrap_or(PICTURES),
            trims: m
                .look
                .as_ref()
                .map(|look| look.shots[from.0..shots].to_vec()),
            last: index == cuts.len(),
        });
        from = (shots, rows);
    }
    chunks
}

/// Every cut in two: each border between shots with each row count that the chunk rule allows.
fn cuts_in_two() -> Vec<[(usize, usize); 1]> {
    (1..STARTS.len())
        .flat_map(|shots| (rows_for(STARTS[shots])..=AUS).map(move |rows| [(shots, rows)]))
        .collect()
}

/// Every set of borders, each cut at the fewest rows plus `extra`.
fn cuts_in_many(extra: usize) -> Vec<Vec<(usize, usize)>> {
    (0..1 << (STARTS.len() - 1))
        .map(|set: usize| {
            (1..STARTS.len())
                .filter(|shots| set & (1 << (shots - 1)) != 0)
                .map(|shots| (shots, (rows_for(STARTS[shots]) + extra).min(AUS)))
                .collect()
        })
        .collect()
}

/// A live manifest that holds the first `held` of these chunks.
fn live(m: &PlaybackManifest, chunks: &[LiveChunk], held: usize) -> LiveManifest {
    let mut live = LiveManifest::new(header(m)).unwrap();
    for chunk in &chunks[..held] {
        live.append(chunk).unwrap();
    }
    live
}

/// The fixture is what its documentation says.
#[test]
fn the_fixture_has_what_the_tests_need() {
    let ranks: Vec<u64> = (0..AUS).filter_map(rank).collect();
    assert_eq!(ranks.len() as u64, PICTURES);
    assert_eq!(ranks[..7], [2, 0, 1, 6, 4, 3, 5]);
    assert_eq!((rank(15), rank(16), rank(31)), (None, Some(15), Some(30)));
    let rows: Vec<usize> = STARTS.map(rows_for).to_vec();
    assert_eq!(rows, [0, 6, 11, 15, 21, 30, 33]);
    assert_eq!(cuts_in_two().len(), 88);
    assert_eq!(cuts_in_many(0).len(), 64);
}
