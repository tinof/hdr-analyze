//! The decision rule of `--light`: is a studio shot known well enough from its keyframes?
//!
//! A keyframe costs one decoded picture; every other picture costs its whole group of pictures.
//! The studio's per-frame L4 anchor follows the brightness of the picture, so the keyframes of a
//! shot plus the L4 of all its frames estimate the shot's mean max-RGB. What that mean is for is
//! the lift of the look (mkvdovi `look::avg_target`), so a shot counts as uncertain when the
//! estimate's error could move the lift by more than [`MAX_LIFT_SPREAD`] codes; then every picture
//! of the shot is decoded.
//!
//! Shots are decided in order and only from keyframes already read, so the same rule can run
//! while the file is still being read, and a later shot never changes an earlier decision.
//! The numbers follow the prototype that was scored on the development cuts
//! (ROADMAP WS4.26); all PQ values here are 12-bit codes.

use std::ops::Range;

/// Until this many keyframes are read, every shot is decoded in full.
const WARM_UP_KEYFRAMES: usize = 20;
/// The slope of brightness on L4 is only fitted when the L4 of the keyframes covers more than
/// this many codes; below it is 1.
const MIN_ANCHOR_RANGE: f64 = 30.0;
const SLOPE_LIMITS: (f64, f64) = (0.5, 2.0);
/// The typical scatter comes from at least this many residuals; with fewer it is assumed to be
/// [`ASSUMED_SCATTER`] codes.
const MIN_RESIDUALS: usize = 6;
const ASSUMED_SCATTER: f64 = 60.0;
/// The typical scatter is never taken to be smaller than this. A film can open on a still picture
/// with many keyframes and no scatter at all, and one keyframe of the next shot must not pass for
/// certain because of it: this much error alone moves a lift that follows the mean by 25 codes.
const MIN_SCATTER: f64 = 25.0;
/// The typical scatter counts as this many extra keyframes in every shot's own scatter, so two
/// keyframes that agree by chance do not make a shot certain.
const PRIOR_WEIGHT: f64 = 2.0;
/// L4 places the frames between the keyframes, and it is only trusted to do that near them. A shot
/// is decoded in full when L4 moves the mean of the keyframes by more than the first limit, or
/// puts a frame further than the second one above the brightest or below the darkest keyframe.
/// The lift can be flat around a wrong estimate, so [`MAX_LIFT_SPREAD`] does not see this case.
const MAX_ANCHOR_CORRECTION: f64 = 40.0;
const MAX_ANCHOR_OVERREACH: f64 = 150.0;
/// Points at which the lift is read across the uncertain range of the mean.
const LIFT_SAMPLES: u32 = 9;
/// A shot is uncertain when the lift differs by more than this over that range.
const MAX_LIFT_SPREAD: f64 = 20.0;
/// The look reads the light level of a shot's middle picture (docs/LOOK.md) and follows it in the
/// dark: `auto` between 6 and 30 nits, and a look file may move those limits. The middle picture is
/// decoded when the nearest keyframe lies in this range, which leaves room on both sides. L4 cannot
/// say it: on the first whole film the light level was up to 2 times off where L4 was the same.
const LOOK_NITS: Range<f64> = 1.0..100.0;

/// Outside that range it is decoded when its L4 differs from the keyframe's by more than this many
/// codes, so it may lie inside.
const MAX_MIDDLE_DIFFERENCE: f64 = 60.0;

/// The highest 12-bit code.
const WHITE: f64 = 4095.0;

/// A measured keyframe of a shot.
#[derive(Clone, Copy, Debug)]
pub struct KeyframeLight {
    /// Position in the shot (0 = its first frame in presentation order).
    pub frame: usize,
    /// Mean max-RGB PQ in 12-bit codes, not rounded.
    pub mean_code: f64,
    /// Mean light level in nits.
    pub nits: f64,
}

/// What is known about a shot before any other picture of it is decoded.
#[derive(Debug)]
pub struct ShotFacts<'a> {
    /// The L4 anchor of every frame, in presentation order; never empty.
    pub anchors: &'a [u16],
    /// The studio's L1 average, `None` when it changes inside the shot. Its lift then changes from
    /// picture to picture, and an estimate cannot be tested against it.
    pub studio_avg: Option<u16>,
    /// In presentation order.
    pub keyframes: &'a [KeyframeLight],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Decision {
    /// Decode every picture of the shot.
    Full,
    /// The keyframes are enough for the shot's mean.
    Estimated {
        mean_code: f64,
        /// The middle frame must still be decoded, for the shot's light value.
        decode_middle: bool,
    },
}

/// The frame a shot's light value belongs to (`(start + end) / 2` of its first and last frame).
pub fn middle_frame(frames: usize) -> usize {
    (frames - 1) / 2
}

/// Position in `sorted` of the entry nearest to `frame`; a tie goes to the earlier one.
pub fn nearest(sorted: &[usize], frame: usize) -> usize {
    let after = sorted.partition_point(|&entry| entry < frame);
    if after == 0 {
        return 0;
    }
    if after == sorted.len() || frame - sorted[after - 1] <= sorted[after] - frame {
        return after - 1;
    }
    after
}

/// Decides the shots of one file, in order.
#[derive(Debug, Default)]
pub struct Estimator {
    /// `(L4 anchor, mean code)` of every keyframe read so far.
    keyframes: Vec<(f64, f64)>,
    /// The keyframes of each decided shot that has at least two.
    shots: Vec<Range<usize>>,
}

impl Estimator {
    pub fn decide(&mut self, shot: &ShotFacts<'_>) -> Decision {
        let first = self.keyframes.len();
        self.keyframes.extend(
            shot.keyframes
                .iter()
                .map(|key| (f64::from(shot.anchors[key.frame]), key.mean_code)),
        );
        let decision = self.estimate(shot, first);
        if shot.keyframes.len() > 1 {
            self.shots.push(first..self.keyframes.len());
        }
        decision
    }

    fn estimate(&self, shot: &ShotFacts<'_>, first: usize) -> Decision {
        let Some(studio_avg) = shot.studio_avg else {
            return Decision::Full;
        };
        if shot.keyframes.is_empty() || self.keyframes.len() < WARM_UP_KEYFRAMES {
            return Decision::Full;
        }
        let slope = slope(&self.keyframes);
        let residuals = residuals(&self.keyframes[first..], slope);
        let frames = shot.anchors.len();
        let positions: Vec<usize> = shot.keyframes.iter().map(|key| key.frame).collect();
        // Each keyframe stands for the frames nearest to it.
        let represented = |values: &[f64]| {
            let sum: f64 = (0..frames)
                .map(|frame| values[nearest(&positions, frame)])
                .sum();
            sum / frames as f64
        };
        let mean_anchor = mean(shot.anchors.iter().map(|&anchor| f64::from(anchor)));
        let mean_code = slope * mean_anchor + represented(&residuals);

        let key_anchors: Vec<f64> = positions
            .iter()
            .map(|&frame| f64::from(shot.anchors[frame]))
            .collect();
        let correction = slope * (mean_anchor - represented(&key_anchors)).abs();
        if correction > MAX_ANCHOR_CORRECTION
            || slope * overreach(shot.anchors, &key_anchors) > MAX_ANCHOR_OVERREACH
        {
            return Decision::Full;
        }

        let count = residuals.len() as f64;
        let variance = (squared_deviations(&residuals) + PRIOR_WEIGHT * self.typical_square(slope))
            / (count - 1.0 + PRIOR_WEIGHT);
        let error = (variance / count).sqrt();
        if lift_spread(mean_code, error, studio_avg) > MAX_LIFT_SPREAD {
            return Decision::Full;
        }

        let middle = middle_frame(frames);
        let key = shot.keyframes[nearest(&positions, middle)];
        let difference = f64::from(shot.anchors[middle].abs_diff(shot.anchors[key.frame]));
        Decision::Estimated {
            // L4 can fall further than a picture that is already black, and the estimate then ends
            // below 0. The lift is read inside the limits too, so this moves no decision.
            mean_code: mean_code.clamp(0.0, WHITE),
            decode_middle: key.frame != middle
                && (LOOK_NITS.contains(&key.nits) || slope * difference > MAX_MIDDLE_DIFFERENCE),
        }
    }

    /// Mean square of what L4 leaves unexplained inside a shot, over the shots before this one,
    /// each about its own mean and corrected for its keyframe count.
    fn typical_square(&self, slope: f64) -> f64 {
        let mut count = 0;
        let mut sum = 0.0;
        for shot in &self.shots {
            let keyframes = shot.len() as f64;
            let residuals = residuals(&self.keyframes[shot.clone()], slope);
            count += residuals.len();
            sum += squared_deviations(&residuals) * keyframes / (keyframes - 1.0);
        }
        if count < MIN_RESIDUALS {
            ASSUMED_SCATTER * ASSUMED_SCATTER
        } else {
            (sum / count as f64).max(MIN_SCATTER * MIN_SCATTER)
        }
    }
}

/// How far the L4 of a shot goes above the highest or below the lowest L4 of its keyframes.
fn overreach(anchors: &[u16], key_anchors: &[f64]) -> f64 {
    let range = |values: &mut dyn Iterator<Item = f64>| {
        values.fold((f64::MAX, f64::MIN), |(low, high), value| {
            (low.min(value), high.max(value))
        })
    };
    let (lowest, highest) = range(&mut anchors.iter().map(|&anchor| f64::from(anchor)));
    let (key_lowest, key_highest) = range(&mut key_anchors.iter().copied());
    (highest - key_highest).max(key_lowest - lowest)
}

fn mean(values: impl ExactSizeIterator<Item = f64>) -> f64 {
    let count = values.len() as f64;
    values.sum::<f64>() / count
}

fn residuals(keyframes: &[(f64, f64)], slope: f64) -> Vec<f64> {
    keyframes
        .iter()
        .map(|(anchor, code)| code - slope * anchor)
        .collect()
}

fn squared_deviations(values: &[f64]) -> f64 {
    let mean = mean(values.iter().copied());
    values.iter().map(|value| (value - mean).powi(2)).sum()
}

/// Least-squares slope of the mean code on the L4 anchor.
fn slope(keyframes: &[(f64, f64)]) -> f64 {
    let (lowest, highest) = keyframes
        .iter()
        .fold((f64::MAX, f64::MIN), |(low, high), &(anchor, _)| {
            (low.min(anchor), high.max(anchor))
        });
    if highest - lowest <= MIN_ANCHOR_RANGE {
        return 1.0;
    }
    let mean_anchor = mean(keyframes.iter().map(|key| key.0));
    let mean_code = mean(keyframes.iter().map(|key| key.1));
    let (mut covariance, mut variance) = (0.0, 0.0);
    for (anchor, code) in keyframes {
        covariance += (anchor - mean_anchor) * (code - mean_code);
        variance += (anchor - mean_anchor).powi(2);
    }
    (covariance / variance).clamp(SLOPE_LIMITS.0, SLOPE_LIMITS.1)
}

/// The largest minus the smallest lift for a shot mean within `error` of `mean_code`.
fn lift_spread(mean_code: f64, error: f64, studio_avg: u16) -> f64 {
    let low = (mean_code - error).clamp(0.0, WHITE);
    let high = (mean_code + error).clamp(0.0, WHITE);
    let step = (high - low) / f64::from(LIFT_SAMPLES - 1);
    let (lowest, highest) =
        (0..LIFT_SAMPLES).fold((f64::MAX, f64::MIN), |(lowest, highest), index| {
            let lift = lift(low + f64::from(index) * step, studio_avg);
            (lowest.min(lift), highest.max(lift))
        });
    highest - lowest
}

/// How far the look raises a shot whose average is `mean_code`: to `max(avg, 595 + 0.51 avg)`
/// (mkvdovi `look::avg_target`), measured from the brighter of the shot's own average and the
/// studio's, within what an L3 offset can hold.
fn lift(mean_code: f64, studio_avg: u16) -> f64 {
    let average = mean_code.round_ties_even();
    let target = (595.0 + 0.51 * average).round_ties_even().max(average);
    (target - average)
        .min(target - f64::from(studio_avg))
        .clamp(0.0, 2047.0)
}

#[cfg(test)]
mod tests;
