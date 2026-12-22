//! The presentation-order rule of the AU table (`au_table::check_presentation_order`) while the
//! film is still being decoded: a picture's index is its pts rank among the pictures.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet, VecDeque};

use crate::au_table::RecordedAus;

/// Matches every output frame with the lowest pts among the pictures not output yet.
///
/// Why the ranks of the matched pictures are final: a decoder outputs a picture only once nothing
/// that it still has to decode comes before it. Where output order is pts order, which this check
/// and the full one at the end demand, a picture still to come therefore sorts above every frame
/// already output. A film that breaks this gets no AU table. Here its first picture below an output
/// frame is an error, before another shot is written.
#[derive(Debug, Default)]
pub(super) struct PictureOrder {
    /// Rows of the table taken in so far.
    rows: usize,
    /// The pts of every row, pictures or not.
    seen: HashSet<i64>,
    /// The pts of the pictures that are not output yet, lowest first.
    waiting: BinaryHeap<Reverse<i64>>,
    /// Output frames that wait for the count of leading pictures.
    outputs: VecDeque<Option<i64>>,
    leading_dropped: bool,
    matched: u64,
    /// The highest pts whose rank is final.
    last: Option<i64>,
}

impl PictureOrder {
    /// The decoder has output the next frame.
    pub(super) fn output(&mut self, pts: Option<i64>) {
        self.outputs.push_back(pts);
    }

    /// Takes in the new rows, then matches the output frames. `ended`: these are all the rows.
    pub(super) fn advance(
        &mut self,
        recorded: &RecordedAus<'_>,
        ended: bool,
    ) -> Result<(), String> {
        for (index, &pts) in recorded.pts.iter().enumerate().skip(self.rows) {
            if !self.seen.insert(pts) {
                return Err(format!("two video packets have the same pts {pts}"));
            }
            if recorded.non_picture.binary_search(&(index as u64)).is_ok() {
                continue;
            }
            if let Some(last) = self.last.filter(|&last| pts < last) {
                return Err(format!(
                    "the picture with pts {pts} came after pts {last} was output: presentation order is not pts order"
                ));
            }
            self.waiting.push(Reverse(pts));
        }
        self.rows = recorded.pts.len();

        if !(ended || recorded.leading.is_settled()) {
            return Ok(());
        }
        if !self.leading_dropped {
            // They come first in output order, and no decoder outputs them.
            for _ in 0..recorded.leading.skipped() {
                self.last = self.waiting.pop().map(|Reverse(pts)| pts);
            }
            self.leading_dropped = true;
        }
        while let Some(output) = self.outputs.pop_front() {
            let index = self.matched;
            let output = output.ok_or_else(|| format!("output frame {index} has no pts"))?;
            match self.waiting.pop() {
                Some(Reverse(expected)) if expected == output => {}
                Some(Reverse(expected)) => {
                    return Err(format!(
                        "output frame {index} has pts {output}, but pts order says {expected}: presentation order is not pts order"
                    ))
                }
                None => {
                    return Err(format!(
                        "output frame {index} has pts {output}, which no picture has"
                    ))
                }
            }
            self.last = Some(output);
            self.matched += 1;
        }
        match self.waiting.peek() {
            Some(Reverse(pts)) if ended => Err(format!(
                "the decoder did not output the picture with pts {pts}"
            )),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "live_order_tests.rs"]
pub(super) mod tests;
