//! The matcher on a live manifest: it answers as on the finished one, or `Pending`.

use std::slice::Iter;

use super::super::super::{AuMatcher, AuVerdict, PlaybackManifest, RejectReason};
use super::*;

fn feed(matcher: &mut AuMatcher, au: usize) -> AuVerdict {
    matcher.next(pts(au), &data(au), false)
}

fn reason(verdict: &AuVerdict) -> Option<RejectReason> {
    match verdict {
        AuVerdict::Rejected(rejection) => Some(rejection.reason),
        _ => None,
    }
}

/// A player that gets a title in chunks. Every verdict is compared with the verdict table of
/// `docs/LIVE_MANIFEST.md`, worked out by counting the AUs of the fixture. That table never rejects
/// an AU of the title, so neither may the matcher.
struct Player<'a> {
    title: &'a PlaybackManifest,
    matcher: AuMatcher,
    arriving: Iter<'a, LiveChunk>,
    rows: usize,
    covered_to: u64,
    waits_for_irap: bool,
}

impl<'a> Player<'a> {
    /// A player before the first chunk; `empty` is a matcher that holds only the header.
    fn new(title: &'a PlaybackManifest, empty: &AuMatcher, chunks: &'a [LiveChunk]) -> Self {
        Self {
            title,
            matcher: empty.clone(),
            arriving: chunks.iter(),
            rows: 0,
            covered_to: 0,
            waits_for_irap: true,
        }
    }

    fn expected(&self, au: usize) -> AuVerdict {
        if au >= self.rows {
            return AuVerdict::Pending;
        }
        if self.waits_for_irap && STREAM[au].0 != Irap {
            return AuVerdict::Fallback;
        }
        match rank(au) {
            Some(rank) if rank >= self.covered_to => AuVerdict::Pending,
            _ => injected(self.title, au),
        }
    }

    fn next(&mut self, au: usize) -> AuVerdict {
        let expected = self.expected(au);
        let verdict = feed(&mut self.matcher, au);
        assert_eq!(
            verdict, expected,
            "AU {au} with {} rows, covered to {}",
            self.rows, self.covered_to
        );
        if verdict == AuVerdict::Pending {
            assert_eq!(feed(&mut self.matcher, au), AuVerdict::Pending, "again");
        } else if STREAM[au].0 == Irap {
            self.waits_for_irap = false;
        }
        verdict
    }

    /// Appends the next chunk; false when there is none.
    fn receive(&mut self) -> bool {
        let Some(chunk) = self.arriving.next() else {
            return false;
        };
        self.matcher.append(chunk).unwrap();
        self.rows += chunk.aus.pts.len();
        self.covered_to = chunk.covered_to;
        true
    }

    /// Takes a chunk whenever the matcher says `Pending`, and only then.
    fn wait_for(&mut self, au: usize) -> AuVerdict {
        loop {
            match self.next(au) {
                AuVerdict::Pending => assert!(self.receive(), "AU {au} of a complete manifest"),
                verdict => return verdict,
            }
        }
    }

    /// Goes on without waiting.
    fn next_or_skip(&mut self, au: usize) {
        if self.next(au) == AuVerdict::Pending {
            self.skip();
        }
    }

    fn skip(&mut self) {
        self.matcher.skip_pending();
        self.waits_for_irap = true;
    }

    fn seek(&mut self) {
        self.matcher.reset();
        self.waits_for_irap = true;
    }
}

fn empty(title: &PlaybackManifest) -> AuMatcher {
    AuMatcher::from_live(LiveManifest::new(header(title)).unwrap())
}

/// From every AU as the start: the verdicts of version 1, whose own answers are checked too.
#[test]
fn every_split_gives_the_verdicts_of_the_finished_manifest() {
    for title in &titles() {
        let empty = empty(title);
        let finished = AuMatcher::new(title).unwrap();
        for from in 0..AUS {
            let mut finished = finished.clone();
            let verdicts: Vec<AuVerdict> = (from..AUS).map(|au| feed(&mut finished, au)).collect();
            assert_eq!(verdicts, expected(title, from), "finished, from {from}");
        }
        // Every start for the title without a look, whose chunks are quick to append.
        let every_start: Vec<usize> = (0..AUS).collect();
        let starts = match title.look {
            None => &every_start[..],
            Some(_) => &[0, 8],
        };
        let in_two = cuts_in_two()
            .into_iter()
            .map(|cuts| (cuts.to_vec(), starts));
        let in_many = [0, 1, 4].map(cuts_in_many).concat().into_iter();
        let cuts = in_two.chain(in_many.map(|cuts| (cuts, &[0, 11][..])));
        for (cuts, starts) in cuts {
            let chunks = chunks(title, &cuts);
            for &from in starts {
                let mut player = Player::new(title, &empty, &chunks);
                let verdicts: Vec<AuVerdict> = (from..AUS).map(|au| player.wait_for(au)).collect();
                assert_eq!(verdicts, expected(title, from), "{cuts:?} from {from}");
            }
        }
    }
}

/// At each AU, also one that has its answer, the player goes on without it. The other chunks come
/// at once, a few AUs later or never.
#[test]
fn a_player_that_skips_at_any_au_joins_again_at_an_irap_and_is_never_rejected() {
    let title = &hlg();
    let empty = empty(title);
    let in_two = cuts_in_two().into_iter().map(|cuts| cuts.to_vec());
    let every_delay = in_two.map(|cuts| (cuts, &[0, 1, 6, AUS][..]));
    let in_many = cuts_in_many(0).into_iter().map(|cuts| (cuts, &[3][..]));
    for (cuts, delays) in every_delay.chain(in_many) {
        let chunks = chunks(title, &cuts);
        for (skipped, delay) in (0..AUS).flat_map(|au| delays.iter().map(move |later| (au, later)))
        {
            let chunks_come_after = skipped + 1 + delay;
            let mut player = Player::new(title, &empty, &chunks);
            for au in 0..skipped {
                player.wait_for(au);
            }
            player.next(skipped);
            player.skip();
            for au in skipped + 1..AUS {
                if au == chunks_come_after {
                    while player.receive() {}
                }
                player.next_or_skip(au);
            }
        }
    }
}

/// The same sequence written out by hand, for a title in three chunks.
#[test]
fn a_skip_at_the_edge_by_hand() {
    let title = &hdr10();
    // Chunk 0: shots 0 and 1, up to picture 11 (AUs 0 to 10). Chunk 1: shots 2 and 3, up to
    // picture 20 (AUs 11 to 20).
    let chunks = chunks(title, &[(2, 11), (4, 21)]);
    let mut matcher = AuMatcher::from_live(live(title, &chunks, 1));
    let inject = |shot: usize, scene_refresh| AuVerdict::Inject {
        l1: title.shots[shot].l1,
        scene_refresh,
        shot,
        class: QualityClass::Full,
    };
    let next = |matcher: &mut AuMatcher, aus: std::ops::Range<usize>| -> Vec<AuVerdict> {
        aus.map(|au| feed(matcher, au)).collect()
    };
    let first = next(&mut matcher, 0..11);
    assert_eq!(
        first[..3],
        [inject(0, false), inject(0, true), inject(0, false)]
    );
    // AU 6 is picture 5, the first of shot 1.
    assert_eq!(first[6], inject(1, true));
    assert_eq!(first[10], inject(1, false));
    // AU 11, a CRA, is in no chunk yet. The player goes on without it, and later AUs wait too.
    assert_eq!(next(&mut matcher, 11..12), [AuVerdict::Pending]);
    matcher.skip_pending();
    assert_eq!(next(&mut matcher, 12..13), [AuVerdict::Pending]);
    matcher.append(&chunks[1]).unwrap();
    // The table knows AUs 13 to 15 now, and none is an IRAP. AU 16 is one, in shot 3.
    assert_eq!(next(&mut matcher, 13..16), vec![AuVerdict::Fallback; 3]);
    assert_eq!(
        next(&mut matcher, 16..18),
        [inject(3, true), inject(3, false)]
    );
    // Back to the start, past the edge, and back again.
    matcher.reset();
    assert_eq!(
        next(&mut matcher, 0..2),
        [inject(0, false), inject(0, true)]
    );
    matcher.reset();
    assert_eq!(next(&mut matcher, 26..27), [AuVerdict::Pending]);
    matcher.reset();
    assert_eq!(next(&mut matcher, 11..12), [inject(2, false)]);
    assert_eq!(matcher.rejection(), None);
}

#[test]
fn a_seek_past_the_edge_and_back_is_never_rejected() {
    let title = &hlg();
    let empty = empty(title);
    let iraps: Vec<usize> = indices(Irap).map(|au| au as usize).collect();
    for cuts in cuts_in_many(0) {
        let chunks = chunks(title, &cuts);
        for from in 0..AUS {
            let mut player = Player::new(title, &empty, &chunks);
            for au in 0..from {
                player.wait_for(au);
            }
            for target in iraps.iter().rev().chain(&iraps) {
                player.seek();
                (*target..AUS.min(target + 6)).for_each(|au| player.next_or_skip(au));
            }
            // Then on from where it was, waiting again.
            player.seek();
            (from..AUS).for_each(|au| drop(player.wait_for(au)));
        }
    }
}

/// The header and two chunks: shots 0 to 2, so pictures 0 to 14, with AUs 0 to 20. AU 11 is the last
/// covered picture. AU 16, an IDR, and the AUs after it are rows without a final shot.
fn incomplete() -> AuMatcher {
    let title = hdr10();
    let chunks = chunks(&title, &[(1, 6), (3, 21)]);
    AuMatcher::from_live(live(&title, &chunks, 2))
}

/// At AU `au` of a continuous read.
fn incomplete_at(au: usize) -> AuMatcher {
    let mut matcher = incomplete();
    for au in 0..au {
        assert_eq!(reason(&feed(&mut matcher, au)), None);
    }
    matcher
}

#[test]
fn a_mismatch_rejects_while_the_manifest_is_incomplete() {
    let with = |mut matcher: AuMatcher, pts: i64, data: &[u8], laced| {
        let verdict = matcher.next(pts, data, laced);
        // Sticky: a chunk, a skip and a seek change nothing.
        let last = &chunks(&hdr10(), &[(1, 6), (3, 21)])[2];
        matcher.append(last).unwrap();
        matcher.skip_pending();
        matcher.reset();
        assert_eq!(feed(&mut matcher, 0), verdict);
        assert_eq!(matcher.rejection().map(|it| it.reason), reason(&verdict));
        reason(&verdict)
    };
    let longer = [data(0), vec![0]].concat();
    let other_bytes = vec![0; data(0).len()];
    // The first IRAP, in the finished part.
    assert_eq!(
        with(incomplete(), pts(0), &longer, false),
        Some(RejectReason::Size)
    );
    assert_eq!(
        with(incomplete(), pts(0), &other_bytes, false),
        Some(RejectReason::Crc)
    );
    assert_eq!(
        with(incomplete(), pts(0), &data(0), true),
        Some(RejectReason::Laced)
    );
    // A picture that is no IRAP, while waiting for one and in a continuous read.
    assert_eq!(
        with(incomplete(), pts(3), &[0], false),
        Some(RejectReason::Size)
    );
    assert_eq!(
        with(incomplete_at(3), pts(3), &[0], false),
        Some(RejectReason::Size)
    );

    // Rows above the finished part are checked before they are `Pending`. The matcher still waits for
    // an IRAP then: it takes a known AU that does not come next.
    let mut matcher = incomplete();
    assert_eq!(feed(&mut matcher, 16), AuVerdict::Pending);
    assert_eq!(feed(&mut matcher, 13), AuVerdict::Fallback);
    assert_eq!(feed(&mut incomplete_at(16), 16), AuVerdict::Pending);
    for matcher in [incomplete(), incomplete_at(16)] {
        let size = with(matcher.clone(), pts(16), &[0; 3], false);
        assert_eq!(size, Some(RejectReason::Size));
        let bytes = vec![0; data(16).len()];
        assert_eq!(
            with(matcher, pts(16), &bytes, false),
            Some(RejectReason::Crc)
        );
    }
    let laced = with(incomplete_at(16), pts(16), &data(16), true);
    assert_eq!(laced, Some(RejectReason::Laced));

    // A continuous read must meet the table's next row.
    assert_eq!(
        with(incomplete_at(3), pts(4), &data(4), false),
        Some(RejectReason::Order)
    );
    let unknown = with(incomplete_at(3), pts(3) + 1, &data(3), false);
    assert_eq!(unknown, Some(RejectReason::UnknownPts));
}

/// While waiting for an IRAP, a pts that no row has is a mismatch up to the last covered picture,
/// where every picture is known, and `Pending` after it.
#[test]
fn an_unknown_pts_is_pending_only_above_the_finished_part() {
    // Below it only a packet without a picture can be missing, which gets the fallback.
    let last_covered = pts(11);
    assert_eq!(rank(11), Some(14));
    let next = |mut matcher: AuMatcher, pts: i64| matcher.next(pts, &[0], false);
    for unknown in [i64::MIN, pts(1) - 1, last_covered - 1] {
        assert_eq!(
            next(incomplete(), unknown),
            AuVerdict::Fallback,
            "{unknown}"
        );
    }
    for unknown in [last_covered + 1, i64::MAX] {
        assert_eq!(next(incomplete(), unknown), AuVerdict::Pending, "{unknown}");
    }
    // Before the first chunk nothing is finished.
    assert_eq!(next(empty(&hdr10()), i64::MIN), AuVerdict::Pending);
    // A continuous read past the rows waits, whatever the pts is.
    let title = hdr10();
    let mut matcher = AuMatcher::from_live(live(&title, &chunks(&title, &[(1, 6)]), 1));
    let known: Vec<AuVerdict> = (0..3).map(|au| feed(&mut matcher, au)).collect();
    assert!(known
        .iter()
        .all(|it| matches!(it, AuVerdict::Inject { .. })));
    assert_eq!(feed(&mut matcher, 3), AuVerdict::Pending);
}

#[test]
fn a_complete_live_manifest_ends_as_the_finished_one() {
    let title = &hdr10();
    let whole = chunks(title, &[]);
    let complete = AuMatcher::from_live(live(title, &whole, 1));
    let mut matcher = complete.clone();
    for (au, expected) in expected(title, 0).into_iter().enumerate() {
        assert_eq!(feed(&mut matcher, au), expected);
    }
    let past_end = matcher.next(i64::MAX, &[0], false);
    assert_eq!(reason(&past_end), Some(RejectReason::PastEnd));
    for unknown in [i64::MIN, pts(31) + 1, i64::MAX] {
        let verdict = complete.clone().next(unknown, &[0], false);
        assert_eq!(reason(&verdict), Some(RejectReason::UnknownPts));
    }
}

/// An AU without a picture may lie below the covered pts and still come in a later chunk. A
/// continuous read waits for it. After a skip or a seek it gets the fallback, as version 1 gives it,
/// and the matcher joins again at the next IRAP.
#[test]
fn a_late_packet_without_a_picture_never_rejects() {
    let mut title = hlg();
    title.aus.pts[15] = pts(14) + 1;
    let whole = PlaybackManifest::parse(&title.to_json().unwrap().to_string()).unwrap();
    let late = |matcher: &mut AuMatcher| matcher.next(pts(14) + 1, &data(15), false);
    let chunks = chunks(&whole, &[(3, 15)]);
    let mut matcher = AuMatcher::from_live(live(&whole, &chunks, 1));
    for au in 0..15 {
        assert!(matches!(feed(&mut matcher, au), AuVerdict::Inject { .. }));
    }
    let mut skipping = matcher.clone();
    assert_eq!(late(&mut matcher), AuVerdict::Pending);
    matcher.append(&chunks[1]).unwrap();
    assert_eq!(late(&mut matcher), AuVerdict::Fallback);
    assert_eq!(feed(&mut matcher, 16), injected(&whole, 16));

    let mut seeking = skipping.clone();
    skipping.skip_pending();
    seeking.reset();
    for mut matcher in [skipping, seeking] {
        assert_eq!(late(&mut matcher), AuVerdict::Fallback);
        matcher.append(&chunks[1]).unwrap();
        let after: Vec<AuVerdict> = (16..33).map(|au| feed(&mut matcher, au)).collect();
        assert!(after
            .iter()
            .any(|it| matches!(it, AuVerdict::Inject { .. })));
        assert_eq!(matcher.rejection(), None);
    }
}

/// The last AU of the table again, before the chunk with the next one: version 1 calls it out of
/// order, and a skip must not hide it.
#[test]
fn an_au_the_table_has_is_out_of_order_at_the_end_of_the_rows() {
    let title = hlg();
    let whole = PlaybackManifest::parse(&title.to_json().unwrap().to_string()).unwrap();
    let chunks = chunks(&whole, &[(3, 15)]);
    let mut matcher = AuMatcher::from_live(live(&whole, &chunks, 1));
    let mut finished = AuMatcher::new(&whole).unwrap();
    for au in 0..15 {
        assert_eq!(feed(&mut matcher, au), feed(&mut finished, au));
    }
    let verdict = feed(&mut matcher, 14);
    assert_eq!(reason(&verdict), Some(RejectReason::Order));
    assert_eq!(reason(&feed(&mut finished, 14)), Some(RejectReason::Order));
}

#[test]
fn the_matcher_owns_its_live_manifest_and_a_finished_one_takes_no_chunk() {
    let title = &hdr10();
    let chunks = chunks(title, &[(2, 11)]);
    let mut matcher = empty(title);
    assert_eq!(matcher.live().unwrap().covered_to(), 0);
    let added = matcher.append(&chunks[0]).unwrap();
    assert_eq!((added.aus, added.shots), (0..11, 0..2));
    assert_eq!((added.covered_to, added.complete), (11, false));
    let error = matcher.append(&chunks[0]).unwrap_err();
    assert_eq!(error.code(), 9);
    let added = matcher.append(&chunks[1]).unwrap();
    assert_eq!((added.aus, added.shots), (11..33, 2..7));
    assert_eq!((added.covered_to, added.complete), (31, true));
    // The trims of a verdict's shot are the look's.
    let AuVerdict::Inject { shot, .. } = feed(&mut matcher, 0) else {
        panic!("AU 0 is in shot 0");
    };
    assert_eq!(matcher.live().unwrap().shot_trims(shot), Some(&trims(0)));

    let mut finished = AuMatcher::new(title).unwrap();
    assert!(finished.live().is_none());
    let error = finished.append(&chunks[0]).unwrap_err().to_string();
    assert!(error.contains("takes no live chunk"), "{error}");
    assert_eq!(feed(&mut finished, 0), injected(title, 0));
}
