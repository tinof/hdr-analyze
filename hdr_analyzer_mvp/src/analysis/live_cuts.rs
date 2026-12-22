//! Scene cuts while the film is still being measured (`--live-log`): each cut is given out once no
//! later frame can change it, and all of them together are what [`select_scene_cuts`] chooses from
//! the whole film. The per-frame values and the selection are the functions of [`super::scene`].
//!
//! [`select_scene_cuts`]: super::scene::select_scene_cuts

use super::scene::{
    accept_strongest_first, candidate_strength, frame_baseline, frame_diff, frame_score,
    LOOKAHEAD_FRAMES,
};

/// Decides candidates chain by chain. A chain is a run of candidates, each closer than
/// `min_scene_length` to the one before it.
///
/// Why this is the offline choice: a candidate is only ever blocked by an accepted cut closer than
/// `min_scene_length`. Candidates of two chains are at least that far apart, so no chain blocks
/// another. Taking the whole film's candidates strongest first therefore accepts, inside a chain,
/// exactly what taking the chain's own candidates strongest first accepts. The rule that no cut
/// lies before `min_scene_length` looks at one candidate alone.
#[derive(Debug)]
struct ChainSelector {
    min_scene_length: u32,
    /// `(strength, frame)` of the open chain's candidates, in frame order.
    chain: Vec<(f64, u32)>,
}

impl ChainSelector {
    /// Takes the next frame, with its strength when it is a candidate, and appends the cuts that
    /// are final now. The chain is complete once the frames up to `min_scene_length - 1` after its
    /// last candidate are known: a candidate behind them starts another chain.
    fn judge(&mut self, frame: u32, strength: Option<f64>, cuts: &mut Vec<u32>) {
        if let Some(strength) = strength {
            self.chain.push((strength, frame));
        }
        if self
            .chain
            .last()
            .is_some_and(|&(_, last)| frame + 1 - last >= self.min_scene_length)
        {
            self.close(cuts);
        }
    }

    /// Decides the open chain: no candidate can join it any more.
    fn close(&mut self, cuts: &mut Vec<u32>) {
        let chain = std::mem::take(&mut self.chain);
        cuts.extend(accept_strongest_first(chain, self.min_scene_length));
    }
}

/// The final cuts of a film whose every frame is analyzed (`--sample-rate 1`), frame by frame.
#[derive(Debug)]
pub struct FinalCuts {
    threshold: f64,
    selector: ChainSelector,
    /// `SceneSeries::diff` of the frames seen so far.
    diff: Vec<f64>,
    /// Frames whose score and baseline are final and judged.
    judged: usize,
    neighbours: Vec<f64>,
}

impl FinalCuts {
    pub fn new(threshold: f64, min_scene_length: u32) -> Self {
        Self {
            threshold,
            selector: ChainSelector {
                min_scene_length,
                chain: Vec::new(),
            },
            diff: Vec::new(),
            judged: 0,
            neighbours: Vec::new(),
        }
    }

    /// The cuts that became final with the first `count` frames, in order. `histogram(i)` is the
    /// unsmoothed luminance histogram of frame `i < count`. `ended` says that `count` is the whole
    /// film: every remaining cut is final then. The work is proportional to the new frames.
    pub fn advance<'h>(
        &mut self,
        count: usize,
        ended: bool,
        histogram: impl Fn(usize) -> &'h [f64],
    ) -> Vec<u32> {
        let mut cuts = Vec::new();
        let Some(last) = count.checked_sub(1) else {
            return cuts;
        };
        for index in self.diff.len()..count {
            self.diff.push(frame_diff(index, &histogram));
        }
        // A frame is judged when every frame it reads is there. Only at the end of the film do the
        // windows stop at `last`, as they do offline.
        let known = if ended {
            count
        } else {
            count.saturating_sub(LOOKAHEAD_FRAMES)
        };
        for index in self.judged..known {
            // The first frame has no previous one, so it is no candidate.
            let strength = (index > 0)
                .then(|| {
                    let score = frame_score(index, last, self.diff[index], &histogram);
                    let baseline = frame_baseline(index, last, &self.diff, &mut self.neighbours);
                    candidate_strength(score, baseline, self.threshold)
                })
                .flatten();
            self.selector.judge(index as u32, strength, &mut cuts);
        }
        self.judged = self.judged.max(known);
        if ended {
            self.selector.close(&mut cuts);
        }
        cuts
    }
}

#[cfg(test)]
#[path = "live_cuts_tests.rs"]
mod tests;
