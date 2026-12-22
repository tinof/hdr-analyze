//! Error statistics per frame or per shot, the limit checks, and the shot list they use.

use anyhow::{bail, Context, Result};
use std::fs;
use std::ops::Range;
use std::path::Path;

const ST2084_Y_MAX: f64 = 10000.0;
const ST2084_M1: f64 = 2610.0 / 16384.0;
const ST2084_M2: f64 = (2523.0 / 4096.0) * 128.0;
const ST2084_C1: f64 = 3424.0 / 4096.0;
const ST2084_C2: f64 = (2413.0 / 4096.0) * 32.0;
const ST2084_C3: f64 = (2392.0 / 4096.0) * 32.0;

fn pq_to_nits(pq: f64) -> f64 {
    if pq <= 0.0 {
        return 0.0;
    }
    let y = ((pq.powf(1.0 / ST2084_M2) - ST2084_C1).max(0.0)
        / (ST2084_C2 - ST2084_C3 * pq.powf(1.0 / ST2084_M2)))
    .powf(1.0 / ST2084_M1);
    y * ST2084_Y_MAX
}

/// Signed bias and largest absolute error of one scored metric, in 12-bit PQ codes.
#[derive(Clone, Copy, Debug)]
pub(super) struct MetricSummary {
    pub(super) bias: f64,
    pub(super) max_error: f64,
}

/// Describe every limit the metric breaks. A missing limit is not checked.
pub(super) fn limit_breaches(
    name: &str,
    summary: MetricSummary,
    max_bias: Option<f64>,
    max_error: Option<f64>,
) -> Vec<String> {
    let mut breaches = Vec::new();
    if let Some(limit) = max_bias {
        if summary.bias.abs() > limit || summary.bias.is_nan() {
            breaches.push(format!(
                "{name}: bias {:+.2} codes exceeds the limit of ±{limit}",
                summary.bias
            ));
        }
    }
    if let Some(limit) = max_error {
        if summary.max_error > limit || summary.max_error.is_nan() {
            breaches.push(format!(
                "{name}: largest error {:.2} codes exceeds the limit of {limit}",
                summary.max_error
            ));
        }
    }
    breaches
}

/// Count cuts with no partner within ±1 frame: (reference cuts we miss, cuts only we have).
/// A cut is the partner of at most one cut on the other side.
pub(super) fn scene_mismatches(reference: &[i64], ours: &[i64]) -> (usize, usize) {
    let mut reference = reference.to_vec();
    let mut ours = ours.to_vec();
    reference.sort_unstable();
    ours.sort_unstable();

    // Both lists are sorted, so pairing the earliest compatible cuts is a maximum matching.
    let (mut r, mut o, mut matched) = (0, 0, 0);
    while r < reference.len() && o < ours.len() {
        if (reference[r] - ours[o]).abs() <= 1 {
            matched += 1;
            r += 1;
            o += 1;
        } else if reference[r] < ours[o] {
            r += 1;
        } else {
            o += 1;
        }
    }
    (reference.len() - matched, ours.len() - matched)
}

struct Stats {
    mean: f64,
    median: f64,
    p95: f64,
    max: f64,
}

/// How a per-frame series collapses to one value per shot.
#[derive(Clone, Copy)]
pub(super) enum ShotAggregate {
    Min,
    Max,
    Mean,
}

/// Parse shotlist text into per-shot frame ranges covering `frame_count` frames.
///
/// Lines are 0-based shot-start frames, strictly increasing, starting at 0; a trailing
/// line equal to `frame_count` (dovi_tool scene-export sentinel) is accepted and dropped.
pub(super) fn parse_shotlist_text(text: &str, frame_count: usize) -> Result<Vec<Range<usize>>> {
    let mut starts = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let start: usize = line
            .parse()
            .with_context(|| format!("shotlist line {}: expected a frame number", i + 1))?;
        starts.push(start);
    }
    if starts.last() == Some(&frame_count) {
        starts.pop();
    }
    if starts.is_empty() {
        bail!("shotlist contains no shot starts");
    }
    if starts[0] != 0 {
        bail!(
            "shotlist must start at frame 0 (first start is {})",
            starts[0]
        );
    }
    for pair in starts.windows(2) {
        if pair[1] <= pair[0] {
            bail!(
                "shotlist starts must be strictly increasing ({} followed by {})",
                pair[0],
                pair[1]
            );
        }
    }
    let last = starts[starts.len() - 1];
    if last >= frame_count {
        bail!("shotlist start {last} is outside the {frame_count}-frame sequence");
    }
    let mut ranges = Vec::with_capacity(starts.len());
    for (index, &start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(frame_count);
        ranges.push(start..end);
    }
    Ok(ranges)
}

pub(super) fn parse_shotlist(path: &Path, frame_count: usize) -> Result<Vec<Range<usize>>> {
    let text =
        fs::read_to_string(path).with_context(|| format!("reading shotlist {}", path.display()))?;
    parse_shotlist_text(&text, frame_count)
        .with_context(|| format!("validating shotlist {}", path.display()))
}

pub(super) fn aggregate_shots(
    series: &[f64],
    shots: &[Range<usize>],
    mode: ShotAggregate,
) -> Vec<f64> {
    shots
        .iter()
        .map(|range| {
            let window = &series[range.clone()];
            match mode {
                ShotAggregate::Min => window.iter().copied().fold(f64::INFINITY, f64::min),
                ShotAggregate::Max => window.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                ShotAggregate::Mean => window.iter().sum::<f64>() / window.len() as f64,
            }
        })
        .collect()
}

/// Percentile/summary stats over signed deltas, computed on absolute values.
fn stats(deltas: &[f64]) -> Stats {
    let mut abs: Vec<f64> = deltas.iter().map(|d| d.abs()).collect();
    abs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = abs.len();
    let mean = abs.iter().sum::<f64>() / n as f64;
    let idx = |q: f64| abs[((n as f64 * q).floor() as usize).min(n - 1)];
    Stats {
        mean,
        median: idx(0.50),
        p95: idx(0.95),
        max: abs[n - 1],
    }
}

fn print_metric(name: &str, ref_codes: &[f64], our_codes: &[f64], unit: &str) -> MetricSummary {
    debug_assert_eq!(ref_codes.len(), our_codes.len(), "{name}: series lengths");
    let signed: Vec<f64> = ref_codes
        .iter()
        .zip(our_codes)
        .map(|(r, o)| o - r)
        .collect();
    let s = stats(&signed);
    let bias = signed.iter().sum::<f64>() / signed.len() as f64;
    // Worst-case nits difference evaluated at the actual code pair, not on the abstract delta.
    let worst_nits = ref_codes
        .iter()
        .zip(our_codes)
        .map(|(r, o)| (pq_to_nits(o / 4095.0) - pq_to_nits(r / 4095.0)).abs())
        .fold(0.0f64, f64::max);
    println!("\n{name} (12-bit PQ codes, ours - reference):");
    println!("  bias (signed mean): {bias:+.1}");
    println!(
        "  |error|: mean {:.1} / median {:.1} / p95 {:.1} / max {:.1}",
        s.mean, s.median, s.p95, s.max
    );
    println!("  worst per-{unit} difference in nits: {worst_nits:.1}");
    MetricSummary {
        bias,
        max_error: s.max,
    }
}

/// Score one metric, per-frame by default or per-shot when a shotlist is given.
pub(super) fn score(
    name: &str,
    ref_codes: &[f64],
    our_codes: &[f64],
    shots: Option<&[Range<usize>]>,
    mode: ShotAggregate,
) -> MetricSummary {
    match shots {
        Some(shots) => {
            let ref_shots = aggregate_shots(ref_codes, shots, mode);
            let our_shots = aggregate_shots(our_codes, shots, mode);
            print_metric(
                &format!("{name} — per-shot ({} shots)", shots.len()),
                &ref_shots,
                &our_shots,
                "shot",
            )
        }
        None => print_metric(name, ref_codes, our_codes, "frame"),
    }
}
