//! `display_preview`'s command line (docs/DISPLAY_PREVIEW_PLAN.md, "Reproduce the first
//! comparison"), and the frame selection: inclusive presentation (stream) indices.

use std::path::PathBuf;

use anyhow::{bail, ensure, Context, Result};
use clap::{Parser, ValueEnum};

use crate::curves::Curve;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Mode {
    /// The open-curve control: libplacebo's curve from the written L1 only.
    Open,
    /// The experimental trim preview (`proxy-v1`): the curve from L1 plus L3, then a gamma and
    /// saturation proxy of the panel's L8.
    Proxy,
    /// The open control and the trim preview side by side.
    Both,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Proxy => "proxy",
            Self::Both => "both",
        }
    }

    /// Whether the run renders the open control.
    pub fn open(self) -> bool {
        matches!(self, Self::Open | Self::Both)
    }

    /// Whether the run renders the experimental trim preview.
    pub fn proxy(self) -> bool {
        matches!(self, Self::Proxy | Self::Both)
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "display_preview",
    version,
    about = "Review package for comparing looks: decoded pictures of one HDR10 MKV through the \
             open display curves of its playback manifests (Open curve · L1 only) and an \
             experimental trim preview (proxy-v1); Dolby display response unknown"
)]
pub struct Args {
    /// The HDR10 MKV the manifests describe (checked by size, head and tail digests, track and
    /// every packet).
    #[arg(long, value_name = "MKV")]
    pub source: PathBuf,
    /// The reference playback manifest (`mkvdovi manifest`, usually `--look off`).
    #[arg(long, value_name = "JSON")]
    pub reference: PathBuf,
    /// A candidate manifest of the same source and measurements with another look; repeat for
    /// more.
    #[arg(long = "candidate", value_name = "JSON", required = true)]
    pub candidates: Vec<PathBuf>,
    /// The look name each candidate must carry (`off`, `l3`, `auto`, `file:<12 hex digits>`),
    /// once per candidate in order; a mismatch stops before decoding.
    #[arg(long = "expect-look", value_name = "NAME")]
    pub expect_looks: Vec<String>,
    /// Display peaks in nits.
    #[arg(long, value_delimiter = ',', default_value = "100,600,1000")]
    pub panels: Vec<f64>,
    /// Frames to evaluate: inclusive presentation indices (stream frames, leading pictures
    /// included), such as 0-35 or 0-11,24-35.
    #[arg(long, value_name = "RANGES")]
    pub frames: String,
    /// Frames for target frames, sheets and difference images (stream indices inside
    /// --frames). Default: the middle frame of each shot's part of --frames.
    #[arg(long, value_delimiter = ',', value_name = "FRAMES")]
    pub samples: Option<Vec<u64>>,
    /// `open`: the curve from the written L1 only. `proxy`: the experimental trim preview
    /// (proxy-v1, our visualisation hypothesis, not Dolby behaviour). `both`: the two side by
    /// side.
    #[arg(long, value_enum, default_value = "open")]
    pub mode: Mode,
    /// Also write a blind viewer folder (`blind/viewer/`): the trim preview of each variant
    /// under a random letter, the key and every identifying name outside it (proxy or both).
    #[arg(long)]
    pub blind: bool,
    /// The seed of the blind letters, so a run is repeatable (default: a random seed); the key
    /// records it.
    #[arg(long, value_name = "SEED", requires = "blind")]
    pub blind_seed: Option<u64>,
    /// The open curve (libplacebo 7.387.0).
    #[arg(long, value_enum, default_value = "spline")]
    pub curve: Curve,
    /// Source black in nits, as display_sim's (the curve reads no L1 min).
    #[arg(long, default_value_t = 0.005)]
    pub source_black: f64,
    /// Display black in nits.
    #[arg(long, default_value_t = 0.005)]
    pub panel_black: f64,
    /// Output directory, created by the run; it must not exist.
    #[arg(long, value_name = "DIR")]
    pub out: PathBuf,
}

/// Inclusive ranges of stream frames, sorted and merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    ranges: Vec<(u64, u64)>,
}

impl Selection {
    pub fn parse(text: &str) -> Result<Self> {
        let mut ranges = Vec::new();
        for part in text.split(',').map(str::trim) {
            let number = |value: &str| -> Result<u64> {
                value
                    .trim()
                    .parse()
                    .with_context(|| format!("--frames: '{value}' is not a frame number"))
            };
            let (start, end) = match part.split_once('-') {
                Some((start, end)) => (number(start)?, number(end)?),
                None => (number(part)?, number(part)?),
            };
            ensure!(start <= end, "--frames: the range {part} runs backwards");
            ranges.push((start, end));
        }
        ranges.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
        for (start, end) in ranges {
            match merged.last_mut() {
                Some(last) if start <= last.1.saturating_add(1) => last.1 = last.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        Ok(Self { ranges: merged })
    }

    pub fn contains(&self, stream: u64) -> bool {
        let index = self.ranges.partition_point(|&(start, _)| start <= stream);
        index > 0 && stream <= self.ranges[index - 1].1
    }

    pub fn first(&self) -> u64 {
        self.ranges[0].0
    }

    pub fn last(&self) -> u64 {
        self.ranges[self.ranges.len() - 1].1
    }

    pub fn ranges(&self) -> &[(u64, u64)] {
        &self.ranges
    }

    /// Selected frames in `start .. end`.
    pub fn within(&self, start: u64, end: u64) -> impl Iterator<Item = u64> + '_ {
        self.ranges
            .iter()
            .flat_map(move |&(first, last)| first.max(start)..(last + 1).min(end))
    }

    /// Refuses frames the decoder does not output (leading pictures) or the stream lacks.
    pub fn check_bounds(&self, leading: u64, pictures: u64) -> Result<()> {
        if self.first() < leading {
            bail!(
                "--frames starts at stream frame {}, but the first {leading} pictures are leading \
                 pictures the decoder never outputs; start at {leading}",
                self.first()
            );
        }
        ensure!(
            self.last() < pictures,
            "--frames ends at stream frame {}, but the stream has {pictures} pictures (0 to {})",
            self.last(),
            pictures - 1
        );
        Ok(())
    }

    /// `0-35,40` style.
    pub fn describe(&self) -> String {
        self.ranges
            .iter()
            .map(|&(start, end)| {
                if start == end {
                    start.to_string()
                } else {
                    format!("{start}-{end}")
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_are_inclusive_sorted_and_merged() {
        let selection = Selection::parse("24-35, 0-11,12,40").unwrap();
        assert_eq!(selection.ranges(), [(0, 12), (24, 35), (40, 40)]);
        assert_eq!(selection.describe(), "0-12,24-35,40");
        assert!(selection.contains(0) && selection.contains(12) && selection.contains(35));
        assert!(!selection.contains(13) && !selection.contains(36) && !selection.contains(41));
        assert_eq!((selection.first(), selection.last()), (0, 40));
        assert_eq!(
            selection.within(10, 26).collect::<Vec<_>>(),
            [10, 11, 12, 24, 25]
        );
        assert!(Selection::parse("5-3").is_err());
        assert!(Selection::parse("a-3").is_err());
        assert!(Selection::parse("").is_err());
    }

    #[test]
    fn selections_stay_inside_the_decoded_pictures() {
        let selection = Selection::parse("2-35").unwrap();
        selection.check_bounds(2, 36).unwrap();
        assert!(selection
            .check_bounds(3, 36)
            .unwrap_err()
            .to_string()
            .contains("leading"));
        assert!(selection.check_bounds(0, 35).is_err());
    }
}
