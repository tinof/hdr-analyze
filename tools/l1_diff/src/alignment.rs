//! The reference CSV, and lining its rows, shots and cuts up with our decoded frames.

use anyhow::{bail, Context, Result};
use std::fs;
use std::ops::Range;
use std::path::PathBuf;

pub(super) struct RefL1 {
    /// 1-based line in the CSV, for error messages.
    pub(super) line: usize,
    pub(super) frame: usize,
    pub(super) min_pq: u16,
    /// Whole codes in Dolby Vision exports; `--export-reference` keeps three decimals.
    pub(super) max_pq: f64,
    pub(super) avg_pq: u16,
}

/// Which frames the reference's labels count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Coordinates {
    /// Stream pictures in presentation order, the leading pictures included.
    Stream,
    /// Our decoded frames, from 0 (references exported before stream labels).
    Decoded,
}

/// How the reference rows line up with our frames.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Alignment {
    /// Reference rows in front of our first frame (rows for undecodable leading pictures).
    pub(super) skip: usize,
    /// Subtract from a reference frame number to get our frame number.
    pub(super) offset: usize,
    pub(super) coordinates: Coordinates,
}

/// Line the reference rows up with our `decoded` frames after `leading` undecodable pictures.
/// Labels must count up by one. A reference in stream coordinates ends at the last stream
/// picture and starts at or before our first frame; one in decoded coordinates (only when
/// `leading > 0`; with no leading pictures both are the same) has one row per decoded frame,
/// labelled from 0. Any other layout is an error. `stream_recorded` says whether a v5 sidecar
/// was read, for the hint.
pub(super) fn align_reference(
    rows: &[RefL1],
    decoded: usize,
    leading: usize,
    stream_recorded: bool,
) -> Result<Alignment> {
    let Some(first) = rows.first() else {
        bail!("reference has no frames");
    };
    for pair in rows.windows(2) {
        if pair[1].frame != pair[0].frame + 1 {
            bail!(
                "reference CSV line {}: frame {} follows frame {}; frame labels must count up by one",
                pair[1].line,
                pair[1].frame,
                pair[0].frame
            );
        }
    }
    let first_label = first.frame;
    let end_label = first_label + rows.len();
    let stream = decoded + leading;
    if first_label <= leading && end_label == stream {
        return Ok(Alignment {
            skip: leading - first_label,
            offset: leading,
            coordinates: Coordinates::Stream,
        });
    }
    if leading > 0 && first_label == 0 && rows.len() == decoded {
        return Ok(Alignment {
            skip: 0,
            offset: 0,
            coordinates: Coordinates::Decoded,
        });
    }
    let mut message = format!(
        "frame count mismatch: ours {decoded} decoded + {leading} leading = {stream} stream \
         frames vs reference {} rows labelled {first_label}..={}",
        rows.len(),
        end_label - 1
    );
    if rows.len() > decoded && !stream_recorded {
        message.push_str(
            "; if the cut starts with undecodable leading pictures, analyze it with an \
             hdr_analyzer_mvp that writes sidecar v5, which records them",
        );
    }
    bail!(message)
}

/// Shift shot ranges from reference coordinates to our frames: subtract `offset` and clip at 0.
/// A shot that lies entirely in the leading pictures is dropped; the count is returned. The
/// input covers `0..decoded + offset` (`parse_shotlist_text`), so the result covers
/// `0..decoded` and keeps at least the last shot.
pub(super) fn to_decoded_ranges(
    ranges: &[Range<usize>],
    offset: usize,
) -> (Vec<Range<usize>>, usize) {
    let mut kept = Vec::with_capacity(ranges.len());
    let mut dropped = 0;
    for range in ranges {
        let start = range.start.saturating_sub(offset);
        let end = range.end.saturating_sub(offset);
        if end > start {
            kept.push(start..end);
        } else {
            dropped += 1;
        }
    }
    (kept, dropped)
}

/// Shift reference scene cuts to our frames. Cuts are in reference coordinates, which end at
/// `decoded + offset`: that value is the dovi_tool sentinel and is dropped, and a cut beyond it
/// is an error, so a list for another cut cannot pass by being filtered. 0 starts the first
/// scene and is not a cut. A cut at or before `offset` falls in the leading pictures or on our
/// first frame, where we cannot detect one: it is dropped and counted. The rest are returned
/// as our frame numbers, all in `1..decoded`.
pub(super) fn to_decoded_cuts(
    cuts: &[i64],
    offset: usize,
    decoded: usize,
) -> Result<(Vec<i64>, usize)> {
    let offset = offset as i64;
    let end = decoded as i64 + offset;
    let mut kept = Vec::with_capacity(cuts.len());
    let mut dropped = 0;
    for &cut in cuts {
        if cut < 0 || cut > end {
            bail!("scene cut {cut} is outside the reference's frames 0..={end}");
        }
        if cut == 0 || cut == end {
            continue;
        }
        if cut <= offset {
            dropped += 1;
        } else {
            kept.push(cut - offset);
        }
    }
    Ok((kept, dropped))
}

pub(super) fn parse_reference(path: &PathBuf) -> Result<Vec<RefL1>> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("reading reference CSV {}", path.display()))?;
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i == 0 && line.starts_with("frame") {
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split(',').collect();
        if cols.len() < 4 {
            bail!(
                "reference CSV line {} has {} columns, expected 4",
                i + 1,
                cols.len()
            );
        }
        rows.push(RefL1 {
            line: i + 1,
            frame: cols[0].trim().parse().context("frame column")?,
            min_pq: cols[1].trim().parse().context("min_pq column")?,
            max_pq: cols[2].trim().parse().context("max_pq column")?,
            avg_pq: cols[3].trim().parse().context("avg_pq column")?,
        });
    }
    Ok(rows)
}
