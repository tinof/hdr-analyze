//! `--live-log` for the L1 analysis: follows the frame loop and writes each shot to the live log
//! once it is final. A shot is final when its end is a cut that no later frame can change
//! (`analysis::live_cuts`) and its frames are the pictures the AU table will give them
//! (`live_order`). Whatever ends the log early leaves the analysis as it is.

use std::path::Path;

use anyhow::Result;
use madvr_parse::{MadVRFrame, MadVRScene};

use super::au_pass::scene_settings;
use super::live_order::PictureOrder;
use super::provenance::RunSettings;
use super::scenes::applied_peak_source_for;
use super::StreamFrames;
use crate::analysis::live_cuts::FinalCuts;
use crate::au_table::{AuRecorder, AuTable, Aus, RecordedAus, AU_TABLE_VERSION};
use crate::cli::{Cli, PeakDomain};
use crate::crop::CropRect;
use crate::l1_sidecar::{build_scene_metadata, rounded_luminance, FrameL1Measurement};
use crate::live_log::{
    sidecar_head, LiveAus, LiveEnd, LiveLog, LiveShot, LiveStart, LIVE_LOG_FORMAT, LIVE_LOG_VERSION,
};

/// Refuses the options that change a shot after the frame loop. Everything else that runs there
/// (the histogram EMA with a direct peak, the optimizer, the target smoother, the header options)
/// changes only the `.bin`.
pub(super) fn check_live_options(cli: &Cli, peak_domain: PeakDomain) -> Result<()> {
    if cli.sample_rate > 1 {
        anyhow::bail!(
            "--live-log needs --sample-rate 1: a skipped frame has no measurement of its own"
        );
    }
    let peak_source = applied_peak_source_for(cli, peak_domain);
    if peak_source != "max" {
        anyhow::bail!(
            "--live-log needs the direct peak: the histogram smoothing pass takes the {peak_source} peak of each frame after the last one is measured. Use --peak-source max, or --hist-bin-ema-beta 0 without --hist-temporal-median"
        );
    }
    Ok(())
}

/// What the frame loop knows with each frame the decoder outputs.
pub(super) struct LiveFrame {
    pub(super) pts: Option<i64>,
    /// Whether the GPU measured it.
    pub(super) gpu: bool,
    /// The crop as the sidecar will record it, once it is committed.
    pub(super) crop: Option<CropRect>,
}

pub(super) struct LiveShots<'a> {
    log: LiveLog,
    settings: RunSettings<'a>,
    order: PictureOrder,
    cuts: FinalCuts,
    /// Final cuts whose shots wait for the `start` record.
    waiting: Vec<u32>,
    started: bool,
    gpu: Option<bool>,
    /// AU rows written.
    rows: usize,
    /// First frame of the next shot.
    shot_start: u32,
    shots: u64,
}

impl<'a> LiveShots<'a> {
    pub(super) fn create(path: &Path, settings: RunSettings<'a>) -> Result<Self> {
        let cli = settings.cli;
        Ok(Self {
            log: LiveLog::create(path)?,
            settings,
            order: PictureOrder::default(),
            cuts: FinalCuts::new(cli.scene_threshold, cli.min_scene_length),
            waiting: Vec::new(),
            started: false,
            gpu: None,
            rows: 0,
            shot_start: 0,
            shots: 0,
        })
    }

    /// Takes the frame just measured, the last of `frames`. The histograms are unsmoothed here, as
    /// the scene detector reads them after the loop.
    pub(super) fn observe_frame(
        &mut self,
        recorder: &AuRecorder,
        frames: &[MadVRFrame],
        measurements: &[FrameL1Measurement],
        frame: LiveFrame,
    ) {
        if !self.log.is_open() {
            return;
        }
        if *self.gpu.get_or_insert(frame.gpu) != frame.gpu {
            self.log
                .stop("CUDA analysis failed, and the CPU measures the rest");
            return;
        }
        self.order.output(frame.pts);
        self.advance(recorder, frames, measurements, frame.crop, false);
    }

    /// Writes the last shots, once the whole stream is measured and accounted for.
    pub(super) fn finish_stream(
        &mut self,
        recorder: &AuRecorder,
        frames: &[MadVRFrame],
        measurements: &[FrameL1Measurement],
        crop: CropRect,
    ) {
        self.advance(recorder, frames, measurements, Some(crop), true);
    }

    /// Completes the log, once the sidecar and the table are written.
    pub(super) fn end(&mut self, table: &AuTable, stream_frames: StreamFrames) {
        self.log.end(&LiveEnd {
            aus: table.aus.count,
            stream_frames: stream_frames.stream,
            shots: self.shots,
            sidecar_sha256: table.sidecar_sha256.clone().unwrap_or_default(),
        });
    }

    fn advance(
        &mut self,
        recorder: &AuRecorder,
        frames: &[MadVRFrame],
        measurements: &[FrameL1Measurement],
        crop: Option<CropRect>,
        ended: bool,
    ) {
        if self.log.is_open() {
            if let Err(reason) = self.try_advance(recorder, frames, measurements, crop, ended) {
                self.log.stop(&reason);
            }
        }
    }

    fn try_advance(
        &mut self,
        recorder: &AuRecorder,
        frames: &[MadVRFrame],
        measurements: &[FrameL1Measurement],
        crop: Option<CropRect>,
        ended: bool,
    ) -> Result<(), String> {
        let recorded = recorder.recorded()?;
        self.order.advance(&recorded, ended)?;
        let cuts = self.cuts.advance(frames.len(), ended, |index| {
            frames[index].lum_histogram.as_slice()
        });
        self.waiting.extend(cuts);
        if !self.started {
            let Some(crop) = crop.filter(|_| ended || recorded.leading.is_settled()) else {
                return Ok(());
            };
            self.write_start(&recorded, crop)?;
            self.started = true;
        }
        for cut in std::mem::take(&mut self.waiting) {
            self.write_shot(&recorded, frames, measurements, cut)?;
        }
        if ended {
            if !frames.is_empty() {
                self.write_shot(&recorded, frames, measurements, frames.len() as u32)?;
            }
            self.write_rows(&recorded);
        }
        Ok(())
    }

    fn write_start(&mut self, recorded: &RecordedAus<'_>, crop: CropRect) -> Result<(), String> {
        let leading_skipped = recorded.leading.skipped();
        let sidecar =
            self.settings
                .unmeasured_sidecar(crop, self.gpu.unwrap_or(false), leading_skipped);
        self.log.start(&LiveStart {
            format: LIVE_LOG_FORMAT,
            version: LIVE_LOG_VERSION,
            analyzer_version: crate::cli::VERSION.to_owned(),
            au_table_version: AU_TABLE_VERSION,
            source: recorded.source.clone(),
            track: recorded.track.clone(),
            leading_skipped,
            scene: scene_settings(self.settings.cli),
            sidecar: sidecar_head(&sidecar).map_err(|error| error.to_string())?,
        });
        Ok(())
    }

    /// The shot from the last one's end to the frame before `end`. The packets of its frames are
    /// among the recorded ones, because the decoder has output them.
    fn write_shot(
        &mut self,
        recorded: &RecordedAus<'_>,
        frames: &[MadVRFrame],
        measurements: &[FrameL1Measurement],
        end: u32,
    ) -> Result<(), String> {
        self.write_rows(recorded);
        let scene = MadVRScene {
            start: self.shot_start,
            end: end - 1,
            ..Default::default()
        };
        let metadata = build_scene_metadata(&scene, frames, measurements)
            .ok_or_else(|| format!("shot {} has no measurements", self.shots))?;
        let measured = &measurements[self.shot_start as usize..end as usize];
        self.log.shot(&LiveShot {
            index: self.shots,
            scene: metadata,
            luminance_nits: rounded_luminance(measured),
        });
        self.shot_start = end;
        self.shots += 1;
        Ok(())
    }

    /// Every recorded row that is not in the log yet.
    fn write_rows(&mut self, recorded: &RecordedAus<'_>) {
        let start = self.rows;
        let Some(&pts_first) = recorded.pts.get(start) else {
            return;
        };
        let pts = &recorded.pts[start..];
        let from = start as u64;
        let non_picture = recorded.non_picture.partition_point(|&index| index < from);
        let irap = recorded
            .irap_crc32
            .partition_point(|&(index, _)| index < from);
        self.log.aus(&LiveAus {
            start: from,
            rows: Aus {
                count: pts.len() as u64,
                pts_first,
                pts_delta: pts
                    .windows(2)
                    .map(|pair| pair[1].wrapping_sub(pair[0]))
                    .collect(),
                size: recorded.size[start..].to_vec(),
                non_picture: recorded.non_picture[non_picture..].to_vec(),
                irap_crc32: recorded.irap_crc32[irap..].to_vec(),
            },
        });
        self.rows = recorded.pts.len();
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
