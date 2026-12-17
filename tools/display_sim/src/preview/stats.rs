//! Per-frame statistics of displayed luminance over the active area, before any SDR encoding
//! (docs/DISPLAY_PREVIEW_PLAN.md section 4), and the temporal steps of candidate minus
//! reference mean luminance.
//!
//! Percentiles use the nearest rank: the `p`-th is the `ceil(p n)`-th smallest of `n` values.
//! A pixel is at black when its displayed luminance lies within 0.1 % of the panel black or
//! below, and at peak when within 0.1 % of the panel peak or above. Chroma is
//! max(R, G, B) - min(R, G, B) of the displayed linear BT.2020 channels in nits, 0 for a grey:
//! a saturation change keeps luminance and shows there.

use crate::curves::Display;
use crate::preview::open::MappedFrame;

/// Relative tolerance of "at black" and "at peak".
pub const AT_LIMIT: f64 = 1e-3;

/// One variant on one panel for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStats {
    pub mean: f64,
    pub p01: f64,
    pub p50: f64,
    pub p99: f64,
    pub peak: f64,
    pub black_share: f64,
    pub peak_share: f64,
    /// Share of active pixels with a displayed BT.2020 channel above the panel peak.
    pub over_peak_share: f64,
    /// Share of active pixels the SDR transform clips.
    pub sdr_clip_share: f64,
    /// Mean chroma of the active pixels, nits.
    pub chroma: f64,
}

/// The `p`-th nearest-rank percentile (`0 < p <= 1`); reorders `values`.
pub fn nearest_rank(values: &mut [f64], p: f64) -> f64 {
    let n = values.len();
    let rank = ((p * n as f64).ceil() as usize).clamp(1, n);
    *values.select_nth_unstable_by(rank - 1, f64::total_cmp).1
}

impl FrameStats {
    /// Statistics of a mapped frame; reorders its active values.
    pub fn of(mapped: &mut MappedFrame, display: &Display) -> Self {
        let values = &mut mapped.active_y;
        let n = values.len() as f64;
        let mean = values.iter().sum::<f64>() / n;
        let peak = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let black_limit = display.panel_black_nits * (1.0 + AT_LIMIT);
        let peak_limit = display.panel_peak_nits * (1.0 - AT_LIMIT);
        let share = |count: usize| count as f64 / n;
        let black = values.iter().filter(|&&y| y <= black_limit).count();
        let at_peak = values.iter().filter(|&&y| y >= peak_limit).count();
        Self {
            mean,
            p01: nearest_rank(values, 0.01),
            p50: nearest_rank(values, 0.5),
            p99: nearest_rank(values, 0.99),
            peak,
            black_share: share(black),
            peak_share: share(at_peak),
            over_peak_share: mapped.over_peak as f64 / n,
            sdr_clip_share: mapped.sdr_clipped as f64 / n,
            chroma: mapped.chroma_sum / n,
        }
    }
}

/// Candidate minus reference, in nits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deltas {
    pub mean: f64,
    pub p01: f64,
    pub p50: f64,
    pub p99: f64,
    pub peak: f64,
    pub chroma: f64,
}

impl Deltas {
    pub fn between(candidate: &FrameStats, reference: &FrameStats) -> Self {
        Self {
            mean: candidate.mean - reference.mean,
            p01: candidate.p01 - reference.p01,
            p50: candidate.p50 - reference.p50,
            p99: candidate.p99 - reference.p99,
            peak: candidate.peak - reference.peak,
            chroma: candidate.chroma - reference.chroma,
        }
    }
}

/// Where a frame stands in its window of selected frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    /// The first selected frame.
    First,
    /// The previous selected frame is not the stream frame before this one.
    Gap,
    /// The previous stream frame is selected but lies in another shot.
    Cut,
    /// Continues the window: the step is reported.
    Continues,
}

impl Boundary {
    pub fn name(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Gap => "gap",
            Self::Cut => "cut",
            Self::Continues => "continues",
        }
    }
}

/// The change of candidate minus reference mean luminance between adjacent frames of one shot,
/// reset at shot boundaries and gaps.
#[derive(Clone, Debug, Default)]
pub struct Temporal {
    previous: Option<(u64, usize, f64)>,
}

impl Temporal {
    /// The boundary of stream frame `stream` in shot `shot` and, when it continues the window,
    /// the step of `delta_mean` from the previous frame.
    pub fn step(&mut self, stream: u64, shot: usize, delta_mean: f64) -> (Boundary, Option<f64>) {
        let result = match self.previous {
            None => (Boundary::First, None),
            Some((previous, _, _)) if previous + 1 != stream => (Boundary::Gap, None),
            Some((_, previous_shot, _)) if previous_shot != shot => (Boundary::Cut, None),
            Some((_, _, previous_delta)) => {
                (Boundary::Continues, Some(delta_mean - previous_delta))
            }
        };
        self.previous = Some((stream, shot, delta_mean));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> Display {
        Display {
            source_black_nits: 0.005,
            panel_black_nits: 0.005,
            panel_peak_nits: 100.0,
        }
    }

    /// 100 values 1..=100: the nearest-rank p01 is the 1st (1), p50 the 50th (50), p99 the
    /// 99th (99).
    #[test]
    fn percentiles_use_the_nearest_rank() {
        let mut values: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        assert_eq!(nearest_rank(&mut values, 0.01), 1.0);
        assert_eq!(nearest_rank(&mut values, 0.5), 50.0);
        assert_eq!(nearest_rank(&mut values, 0.99), 99.0);
        let mut one = vec![7.0];
        assert_eq!(nearest_rank(&mut one, 0.01), 7.0);
        assert_eq!(nearest_rank(&mut one, 0.99), 7.0);
    }

    /// Four pixels: black (0.005), just inside the black tolerance (0.005004), mid (50) and
    /// peak (99.95, within 0.1 % of 100); one is over the peak and two clip in SDR.
    #[test]
    fn shares_count_black_peak_and_clips() {
        let mut mapped = MappedFrame {
            active_y: vec![0.005, 0.005_004, 50.0, 99.95],
            over_peak: 1,
            sdr_clipped: 2,
            chroma_sum: 6.0,
            ..MappedFrame::default()
        };
        let stats = FrameStats::of(&mut mapped, &display());
        assert_eq!(stats.chroma, 1.5);
        assert_eq!(stats.mean, (0.005 + 0.005_004 + 50.0 + 99.95) / 4.0);
        assert_eq!((stats.p01, stats.p50, stats.p99), (0.005, 0.005_004, 99.95));
        assert_eq!(stats.peak, 99.95);
        assert_eq!((stats.black_share, stats.peak_share), (0.5, 0.25));
        assert_eq!((stats.over_peak_share, stats.sdr_clip_share), (0.25, 0.5));
        // Just outside both tolerances.
        let mut outside = MappedFrame {
            active_y: vec![0.005_006, 99.89],
            ..MappedFrame::default()
        };
        let stats = FrameStats::of(&mut outside, &display());
        assert_eq!((stats.black_share, stats.peak_share), (0.0, 0.0));
    }

    /// A static picture whose candidate differs by a pulse in one shot: the steps inside each
    /// shot are 0 and the cut is marked, not stepped. A moving fade under a constant offset
    /// steps 0; under a curve whose offset grows with the level (as a tone curve's does), the
    /// motion alone steps, which is why motion can mimic pumping.
    #[test]
    fn steps_reset_at_cuts_and_gaps() {
        let mut temporal = Temporal::default();
        // Shot 0: frames 0..=2 offset 0; shot 1: frames 3..=4 offset -5 (the pulse).
        let steps: Vec<(Boundary, Option<f64>)> = [
            (0, 0, 0.0),
            (1, 0, 0.0),
            (2, 0, 0.0),
            (3, 1, -5.0),
            (4, 1, -5.0),
        ]
        .iter()
        .map(|&(stream, shot, delta)| temporal.step(stream, shot, delta))
        .collect();
        assert_eq!(
            steps,
            [
                (Boundary::First, None),
                (Boundary::Continues, Some(0.0)),
                (Boundary::Continues, Some(0.0)),
                (Boundary::Cut, None),
                (Boundary::Continues, Some(0.0)),
            ]
        );
        // A gap: frame 7 follows frame 4.
        assert_eq!(temporal.step(7, 1, -5.0), (Boundary::Gap, None));
        // A fade: the reference rises 10, 20, 30 nits and the candidate shows 90 % of it.
        let mut fade = Temporal::default();
        let deltas: Vec<Option<f64>> = [10.0, 20.0, 30.0]
            .iter()
            .enumerate()
            .map(|(stream, &reference)| fade.step(stream as u64, 0, 0.9 * reference - reference).1)
            .collect();
        assert_eq!(deltas[0], None);
        assert!(
            (deltas[1].unwrap() + 1.0).abs() < 1e-12 && (deltas[2].unwrap() + 1.0).abs() < 1e-12
        );
    }
}
