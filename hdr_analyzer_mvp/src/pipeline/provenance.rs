//! What the L1 sidecar records about a run besides its measurements.

use std::path::Path;

use super::scenes::applied_peak_source_for;
use super::StreamFrames;
use crate::analysis::hlg::PQ_MAPPING;
use crate::cli::{Cli, PeakDomain};
use crate::crop::CropRect;
use crate::ffmpeg_io::{TransferFunction, VideoInfo};
use crate::l1_sidecar::{
    build_l1_sidecar, AnalysisMetadata, L1Sidecar, SidecarProvenance, SourceMetadata,
};

/// The settings of a run that are known before its first frame.
#[derive(Clone, Copy)]
pub(super) struct RunSettings<'a> {
    pub(super) cli: &'a Cli,
    pub(super) video_info: &'a VideoInfo,
    pub(super) input_path: &'a Path,
    pub(super) downscale: u32,
    pub(super) peak_domain: PeakDomain,
}

impl RunSettings<'_> {
    /// `gpu`: the GPU measured every frame.
    pub(super) fn provenance(&self, stream_frames: StreamFrames, gpu: bool) -> SidecarProvenance {
        let Self {
            cli,
            video_info,
            input_path,
            ..
        } = self;
        SidecarProvenance {
            source: SourceMetadata {
                file_name: input_path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                size_bytes: std::fs::metadata(input_path)
                    .map(|meta| meta.len())
                    .unwrap_or(0),
                width: video_info.width,
                height: video_info.height,
                transfer_function: video_info.transfer_function.to_string(),
                stream_frames: stream_frames.stream,
                leading_skipped_frames: stream_frames.leading_skipped,
            },
            analysis: AnalysisMetadata {
                downscale: self.downscale,
                sample_rate: cli.sample_rate.max(1),
                gpu,
                no_crop: cli.no_crop,
                luminance_mapping: match video_info.transfer_function {
                    TransferFunction::Hlg => cli.hlg_composer.luminance_mapping(),
                    _ => PQ_MAPPING,
                }
                .to_owned(),
                sampling: None,
            },
        }
    }

    /// The run's sidecar before any measurement; its picture count is 0.
    pub(super) fn unmeasured_sidecar(
        &self,
        crop: CropRect,
        gpu: bool,
        leading_skipped: u64,
    ) -> L1Sidecar {
        let stream_frames = StreamFrames {
            stream: 0,
            leading_skipped,
        };
        build_l1_sidecar(
            &[],
            &[],
            &[],
            self.cli.min_percentile,
            &self.cli.pre_denoise,
            self.peak_domain,
            self.cli.peak_estimator,
            applied_peak_source_for(self.cli, self.peak_domain),
            self.cli.peak_percentile,
            crop,
            &self.provenance(stream_frames, gpu),
        )
    }
}
