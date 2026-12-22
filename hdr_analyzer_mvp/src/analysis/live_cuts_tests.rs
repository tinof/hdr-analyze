use super::*;
use crate::analysis::scene::{scene_series, select_scene_cuts};

/// SplitMix64: the seeds of a failure repeat on every host.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }
    fn unit(&mut self) -> f64 {
        self.below(1 << 30) as f64 / f64::from(1 << 30)
    }
}

/// The definition, written without the function under test: strongest first over the whole film,
/// the earlier frame of two equal ones, none before `min` and none closer than `min` to a taken one.
fn whole_film_choice(candidates: &[(f64, u32)], min: u32) -> Vec<u32> {
    let mut left = candidates.to_vec();
    let mut taken: Vec<u32> = Vec::new();
    while !left.is_empty() {
        let mut best = 0;
        for (index, candidate) in left.iter().enumerate() {
            if candidate.0 > left[best].0
                || (candidate.0 == left[best].0 && candidate.1 < left[best].1)
            {
                best = index;
            }
        }
        let (_, frame) = left.remove(best);
        if frame >= min && taken.iter().all(|&cut| cut.abs_diff(frame) >= min) {
            taken.push(frame);
        }
    }
    taken.sort_unstable();
    taken
}

/// Runs the chain selector over a film of `frames` frames. Returns the cuts and, for each, the
/// frame that made it final (`frames` for the end of the film).
fn select_live(candidates: &[(f64, u32)], frames: u32, min: u32) -> (Vec<u32>, Vec<u32>) {
    let mut selector = ChainSelector {
        min_scene_length: min,
        chain: Vec::new(),
    };
    let (mut cuts, mut final_at) = (Vec::new(), Vec::new());
    for frame in 0..frames {
        let strength = candidates
            .iter()
            .find(|candidate| candidate.1 == frame)
            .map(|candidate| candidate.0);
        selector.judge(frame, strength, &mut cuts);
        final_at.resize(cuts.len(), frame);
    }
    selector.close(&mut cuts);
    final_at.resize(cuts.len(), frames);
    (cuts, final_at)
}

#[test]
fn chains_are_decided_as_on_the_whole_film() {
    let frames = 200;
    // (candidates as (strength, frame), minimum length, the cuts, the frame that settles each)
    type Case<'a> = (&'a str, &'a [(f64, u32)], u32, &'a [u32], &'a [u32]);
    let cases: [Case<'_>; 12] = [
        ("one candidate", &[(5.0, 40)], 12, &[40], &[51]),
        (
            "weak before strong",
            &[(5.0, 40), (9.0, 46)],
            12,
            &[46],
            &[57],
        ),
        (
            "strong before weak",
            &[(9.0, 40), (5.0, 46)],
            12,
            &[40],
            &[57],
        ),
        (
            "equal strength keeps the earlier",
            &[(5.0, 40), (5.0, 46)],
            12,
            &[40],
            &[57],
        ),
        // 48 loses to 40, so it does not stand in the way of the weaker 56.
        (
            "a blocked candidate blocks nobody",
            &[(9.0, 40), (5.0, 48), (3.0, 56)],
            12,
            &[40, 56],
            &[67, 67],
        ),
        (
            "a rising chain",
            &[(1.0, 40), (2.0, 48), (3.0, 56), (4.0, 64), (5.0, 72)],
            12,
            &[40, 56, 72],
            &[83, 83, 83],
        ),
        (
            "a falling chain",
            &[(5.0, 40), (4.0, 48), (3.0, 56), (2.0, 64), (1.0, 72)],
            12,
            &[40, 56, 72],
            &[83, 83, 83],
        ),
        // Exactly at the distance two candidates are independent, one frame closer they are not.
        (
            "exactly at the distance",
            &[(5.0, 40), (9.0, 52)],
            12,
            &[40, 52],
            &[51, 63],
        ),
        (
            "one frame closer",
            &[(5.0, 40), (9.0, 51)],
            12,
            &[51],
            &[62],
        ),
        // None before the minimum length, and one that is out blocks nobody.
        (
            "at the start",
            &[(9.0, 11), (5.0, 12), (4.0, 24)],
            12,
            &[12, 24],
            &[23, 35],
        ),
        (
            "in the last frames",
            &[(5.0, 190), (9.0, 199)],
            12,
            &[199],
            &[200],
        ),
        ("no minimum", &[(5.0, 1), (9.0, 2)], 0, &[1, 2], &[1, 2]),
    ];
    for (name, candidates, min, cuts, final_at) in cases {
        assert_eq!(whole_film_choice(candidates, min), cuts, "{name}: offline");
        let live = select_live(candidates, frames, min);
        assert_eq!(live, (cuts.to_vec(), final_at.to_vec()), "{name}: live");
    }
}

#[test]
fn random_candidates_are_decided_as_on_the_whole_film() {
    let (mut blocked, mut chained) = (0, 0);
    for seed in 0..3000 {
        let mut random = Random(seed);
        let min = [0, 1, 2, 12, 24][random.below(5) as usize];
        let frames = 1 + random.below(400) as u32;
        // From one candidate in 40 frames to one in 3; few strengths, so ties are common.
        let rarity = 3 + random.below(38);
        let candidates: Vec<(f64, u32)> = (1..frames)
            .filter_map(|frame| {
                (random.below(rarity) == 0).then(|| (1.0 + random.below(6) as f64, frame))
            })
            .collect();
        let expected = whole_film_choice(&candidates, min);
        let (cuts, _) = select_live(&candidates, frames, min);
        assert_eq!(cuts, expected, "seed {seed}, minimum {min}");
        blocked += candidates.len() - expected.len();
        chained += candidates
            .windows(3)
            .filter(|three| three[2].1 - three[1].1 < min && three[1].1 - three[0].1 < min)
            .count();
    }
    assert!(blocked > 10_000 && chained > 10_000, "{blocked} {chained}");
}

/// A film of random shots: grain, flashes, near and far cuts, and shots shorter than any minimum.
fn random_film(random: &mut Random, frames: usize) -> Vec<Vec<f64>> {
    let mut film: Vec<Vec<f64>> = Vec::new();
    while film.len() < frames {
        let length = match random.below(4) {
            0 => 1 + random.below(6),
            1 => 6 + random.below(10),
            _ => 12 + random.below(60),
        };
        let centre = random.below(60) as usize;
        let grain = random.unit() * 6.0;
        for _ in 0..length {
            let mut histogram = vec![0.0; 64];
            let moved = 10.0 + grain * random.unit();
            histogram[centre] = 100.0 - moved;
            histogram[centre + 1 + random.below(2) as usize] += moved;
            film.push(histogram);
        }
    }
    film.truncate(frames);
    film
}

#[test]
fn random_films_give_the_offline_cuts_at_every_length() {
    let mut cuts_seen = 0;
    for seed in 0..400 {
        let mut random = Random(seed ^ 0xF11A);
        let frames = random.below(500) as usize;
        let film = random_film(&mut random, frames);
        let min = [12, 24, 5][seed as usize % 3];
        let threshold = [3.0, 0.5][seed as usize % 2];
        let histograms: Vec<&[f64]> = film.iter().map(Vec::as_slice).collect();
        let indices: Vec<u32> = (0..film.len() as u32).collect();
        let offline = select_scene_cuts(&scene_series(&histograms), &indices, threshold, min);

        let mut live = FinalCuts::new(threshold, min);
        let mut cuts = Vec::new();
        let mut count = 0;
        while count < film.len() {
            // The caller asks after every frame, or after several at once.
            count = (count + 1 + (random.below(4) == 0) as usize * 7).min(film.len());
            let read = std::cell::Cell::new(0);
            cuts.extend(live.advance(count, false, |index| {
                assert!(index < count, "frame {index} is not there yet");
                read.set(read.get() + 1);
                film[index].as_slice()
            }));
            // Given out before the end, and never taken back.
            assert_eq!(cuts, offline[..cuts.len()], "seed {seed} after {count}");
            assert!(
                read.get() <= 8 * 60,
                "{} reads for a few frames",
                read.get()
            );
        }
        let early = cuts.len();
        cuts.extend(live.advance(film.len(), true, |index| film[index].as_slice()));
        assert_eq!(cuts, offline, "seed {seed}");
        // Only the last chain waits for the end.
        let open = film.len().saturating_sub(LOOKAHEAD_FRAMES + min as usize);
        let settled = offline.iter().filter(|&&cut| (cut as usize) < open).count();
        assert!(early + 8 >= settled, "seed {seed}: {early} of {settled}");
        cuts_seen += offline.len();
    }
    assert!(cuts_seen > 1000, "{cuts_seen}");
}

#[test]
fn a_cut_is_given_out_as_soon_as_nothing_can_change_it() {
    // A lone cut at 40: 11 more frames without a candidate, each judged 12 frames later.
    let film: Vec<Vec<f64>> = (0..120)
        .map(|frame| {
            let mut histogram = vec![0.0; 64];
            histogram[if frame < 40 { 10 } else { 50 }] = 90.0 + f64::from(frame % 2);
            histogram[5] = 10.0 - f64::from(frame % 2);
            histogram
        })
        .collect();
    for (min, needed) in [(12, 40 + 11 + 12 + 1), (24, 40 + 23 + 12 + 1)] {
        let mut live = FinalCuts::new(3.0, min);
        let first = (1..=film.len())
            .find(|&count| {
                let cuts = live.advance(count, false, |index| film[index].as_slice());
                assert!(cuts.is_empty() || cuts == [40]);
                !cuts.is_empty()
            })
            .unwrap();
        assert_eq!(first, needed, "minimum {min}");
    }
}

#[test]
fn an_empty_film_has_no_cut() {
    let mut live = FinalCuts::new(3.0, 12);
    assert!(live.advance(0, false, |_| unreachable!()).is_empty());
    assert!(live.advance(0, true, |_| unreachable!()).is_empty());
}
