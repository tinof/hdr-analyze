use std::path::PathBuf;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Parser, ValueEnum};
use dovi84_composer::Composer;

/// Version string advertising compiled-in optional backends; mkvdovi probes
/// `--version` for "+cuda" to decide whether GPU analysis is available.
#[cfg(feature = "cuda")]
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (+cuda)");
#[cfg(not(feature = "cuda"))]
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum PeakEstimator {
    /// Use the highest measured peak-domain pixel.
    #[default]
    Max,
    /// Use the configured high percentile of peak-domain pixels.
    Percentile,
    /// Apply the grain-adaptive extreme-value correction.
    Robust,
    /// The SMPTE ST 2094-10 reduced pixel set (§6.1.2): the highest max-RGB of non-overlapping
    /// 2x2 block means, averaged in linear light, anchored at the crop's top-left. PQ input,
    /// max-rgb peak domain and --downscale 1 only.
    #[value(name = "st2094-10")]
    ReducedSet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum PeakDomain {
    /// Maximum of the decoded BT.2020 R', G', and B' PQ signals.
    MaxRgb,
    /// Y' (luma) PQ signal.
    Luma,
}

/// Transfer function to analyze with.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum TransferOverride {
    /// Detect from the stream and the first decoded frame.
    #[default]
    Auto,
    /// Treat the input as PQ (SMPTE ST 2084).
    Pq,
    /// Treat the input as HLG (ARIB STD-B67) and measure through the Dolby Vision 8.4 decode.
    Hlg,
}

// --- Command Line Interface ---
#[derive(Parser)]
#[command(name = "hdr_analyzer_mvp")]
#[command(version = VERSION)]
#[command(about = "HDR10 to Dolby Vision converter - Phase 1 MVP")]
// mkvdovi reads this line (`ANALYZER_FRAME_PEAK_CAPABILITY`, and `au-table-v1` for the AU table of
// `crate::au_table`): keep the names; a new version of either gets a new token.
// `l1-sidecar-luminance`: the sidecar v9 light levels of `crate::l1_sidecar` (PQ only).
// `light-measurement-v1`: `--light` (`crate::light`).
#[command(
    after_help = "Capabilities: l1-sidecar-frame-peak, au-table-v1, l1-sidecar-luminance, light-measurement-v1"
)]
pub struct Cli {
    /// Path to the input video file (positional)
    #[arg(value_name = "INPUT")]
    pub input_positional: Option<String>,

    /// Path to the input video file (flag-based alternative to positional)
    #[arg(short = 'i', long = "input", value_name = "PATH")]
    pub input_flag: Option<String>,

    /// Path for the output .bin measurement file (optional - auto-generates from input filename if not provided)
    #[arg(short, long)]
    pub output: Option<String>,

    /// DEPRECATED: Optimizer is enabled by default. Use --disable-optimizer to turn off.
    #[arg(long, hide = true)]
    pub enable_optimizer: bool,

    /// (Optional) Enable GPU hardware acceleration.
    /// Examples: "cuda" (for NVIDIA), "vaapi" (for Linux/AMD/Intel), "videotoolbox" (for macOS).
    #[arg(long)]
    pub hwaccel: Option<String>,

    /// Fail instead of falling back to the CPU: with --hwaccel cuda, a missing GPU, software
    /// decode, CPU analysis (also the one --pre-denoise median3 needs) or a CUDA error in the
    /// middle of the run ends the run with an error, and no measurements are written.
    #[arg(long)]
    pub require_gpu: bool,

    /// Transfer function: auto (detect), pq or hlg. Overrides detection for inputs whose tags
    /// the linked FFmpeg cannot see (e.g. HLG signalled only in the MKV colour element).
    #[arg(long, value_enum, default_value_t = TransferOverride::Auto)]
    pub transfer: TransferOverride,

    /// Dolby Vision Profile 8.4 composer HLG is measured through; must match the composer the
    /// RPU carries. bt2100 (default): fitted to the BT.2100 1000-nit HLG-to-PQ conversion,
    /// neutrals kept neutral; preset: the dolby_vision crate's Profile 8.4 preset (what dovi_tool
    /// writes). Accepted and ignored for PQ input. The chroma is decoded at chroma resolution
    /// and upsampled bilinearly; the sidecar names the measurement dovi84-bt2100-v1-spec420
    /// (bt2100) or dovi84-v3 (preset), and mkvdovi looks for these names in this help.
    #[arg(
        long,
        value_name = "COMPOSER",
        default_value = Composer::Bt2100V1.cli_name(),
        value_parser = PossibleValuesParser::new(Composer::ALL.map(Composer::cli_name))
            .map(|name| Composer::from_cli_name(&name).expect("a listed composer name")),
    )]
    pub hlg_composer: Composer,

    /// madVR measurement file version to write (5 or 6). Default: 5
    #[arg(long, default_value_t = 5)]
    pub madvr_version: u8,

    /// Smallest histogram distance (0-200) that can be a scene cut. A cut must also stand out
    /// from the local frame-to-frame level, so grain and motion do not need a higher value.
    #[arg(long, default_value_t = 3.0)]
    pub scene_threshold: f64,

    /// Scene detection metric: 'hist' (histogram distance) or 'hybrid' (prototype; histogram fused with flow)
    #[arg(long, default_value = "hist")]
    pub scene_metric: String,

    /// Minimum scene length in frames. Of two cuts closer than this the stronger one is kept.
    #[arg(long, default_value_t = 12)]
    pub min_scene_length: u32,

    /// Ignored. Accepted so existing command lines keep working; the detector no longer
    /// averages the scene-change metric.
    #[arg(long, default_value_t = 5, hide = true)]
    pub scene_smoothing: u32,

    /// Optional override for header.target_peak_nits (used for v6). If omitted, defaults to computed maxCLL.
    #[arg(long)]
    pub target_peak_nits: Option<u32>,

    /// Downscale factor for analysis (1=full, 2=half, 4=quarter). Speeds up CPU analysis only:
    /// the CPU resizes the frame, CUDA samples every Nth pixel, so above 1 the two backends
    /// measure differently. Small highlights can be missed above 1.
    #[arg(long, default_value_t = 1)]
    pub downscale: u32,

    /// Disable active-area crop detection (analyze full frame). Useful for diagnostics/validation.
    #[arg(long)]
    pub no_crop: bool,

    /// Number of seek-based active-area probes (0 uses in-stream fallback detection).
    #[arg(long, default_value_t = 7)]
    pub crop_probes: u32,

    /// Disable dynamic optimizer (enabled by default).
    #[arg(long)]
    pub disable_optimizer: bool,

    /// Override the number of Rayon analysis threads (defaults to logical cores).
    #[arg(long)]
    pub analysis_threads: Option<usize>,

    /// Emit per-stage throughput metrics once processing completes.
    #[arg(long)]
    pub profile_performance: bool,

    /// Optimizer profile: conservative, balanced, or aggressive (default: balanced)
    #[arg(long, default_value = "balanced")]
    pub optimizer_profile: String,

    /// Peak brightness source: max (direct max), histogram99 (99th percentile), histogram999 (99.9th percentile)
    /// Default: max in max-rgb domain; in luma, histogram99 for balanced/aggressive and max for conservative.
    /// Applied by the histogram smoothing pass: with --hist-bin-ema-beta 0 and --hist-temporal-median 0 the peak stays direct
    #[arg(long)]
    pub peak_source: Option<String>,

    /// Domain used by direct peak measurement: max-rgb or luma.
    /// Defaults to max-rgb. For HLG, max-rgb is measured on the full Dolby Vision 8.4 decode
    /// (luma curve + chroma MMR + RPU matrix); luma uses the 8.4 luma curve alone.
    #[arg(long, value_enum)]
    pub peak_domain: Option<PeakDomain>,

    /// Peak-domain estimator. Distinct from --peak-source, which selects from the luma histogram.
    #[arg(long, value_enum, default_value = "max")]
    pub peak_estimator: PeakEstimator,

    /// High percentile used when --peak-estimator percentile is selected.
    #[arg(long, default_value_t = 99.99)]
    pub peak_percentile: f64,

    /// Write per-frame peak-estimator diagnostics as CSV.
    #[arg(long, value_name = "PATH")]
    pub dump_frame_stats: Option<PathBuf>,

    /// Write every measured frame's 4096-bin PQ histogram of the peak domain (pixel counts,
    /// `pqhist` v1, 16 KiB per frame) for tools/display_sim. At `--downscale 1` CPU and CUDA
    /// write the same bytes; above 1 the backends sample differently.
    #[arg(long, value_name = "PATH", conflicts_with = "au_table_only")]
    pub dump_pq_hist: Option<PathBuf>,

    /// EMA smoothing beta for histogram bins (0.0-1.0). Lower = more smoothing. 0 disables. Default: 0.1
    #[arg(long, default_value_t = 0.1)]
    pub hist_bin_ema_beta: f64,

    /// Temporal median filter window for histograms (in frames). 0 disables. Default: 0 (off)
    #[arg(long, default_value_t = 0)]
    pub hist_temporal_median: usize,

    /// Pre-analysis Y-plane denoising: median3 (a 3x3 median of the luma plane, CPU only) or off
    #[arg(long, default_value = "off", value_parser = ["off", "median3"])]
    pub pre_denoise: String,

    /// Low percentile used for the noise-rejected active-area minimum (percent). 0 uses the absolute minimum.
    #[arg(long, default_value_t = 0.1)]
    pub min_percentile: f64,

    /// Target_nits smoother type: off or ema (default: ema)
    #[arg(long, default_value = "ema")]
    pub target_smoother: String,

    /// Use bidirectional (forward+backward) EMA smoothing when target_smoother=ema
    #[arg(long, default_value_t = true)]
    pub smoother_bidirectional: bool,

    /// EMA alpha for target_nits smoothing (0.0-1.0). Lower = more smoothing. Default: 0.2
    #[arg(long, default_value_t = 0.2)]
    pub smoother_alpha: f64,

    /// Header MaxCLL source: max (direct max), histogram99 (99th percentile), histogram999 (99.9th percentile)
    /// Only affects header.maxcll; per-frame peaks use --peak-source.
    #[arg(long)]
    pub header_peak_source: Option<String>,

    /// Frame sample rate: analyze every Nth frame (1=all frames, 2=every other, 3=every third, etc.)
    /// Higher values speed up CPU analysis; CUDA analysis is limited by decoding, which still
    /// reads every frame. Skipped frames inherit measurements from the previous analyzed frame,
    /// so peaks on skipped frames are missed and scene cuts fall on the sampling grid.
    #[arg(long, default_value_t = 1)]
    pub sample_rate: u32,

    /// Also write <output>.au.json: every video packet in decode order (pts, size, CRC-32 of
    /// IRAP pictures) with the source and track identity and the SHA-256 of the sidecar, for the
    /// playback manifest. Matroska with one HEVC video track; laced video, a packet without a
    /// pts and two video packets with one pts are refused (the measurements are still written).
    #[arg(long)]
    pub au_table: bool,

    /// Write only the AU table: decode every frame to check presentation order, measure
    /// nothing, write no .bin and no sidecar.
    #[arg(long, conflicts_with = "au_table")]
    pub au_table_only: bool,

    /// Read the input's bytes from this loopback address instead of its path, for a file that is
    /// still arriving: http://127.0.0.1:PORT/... (or localhost, [::1]), a server that answers range
    /// requests with 206 and holds a read back until its bytes are there. INPUT still names the
    /// file: its name, its size and the hashes of its first and last MiB come from the path. Only
    /// Matroska files are read this way. A read that fails ends the run with an error. Messages
    /// show only the address's host and port.
    #[arg(long, value_name = "URL")]
    pub read_url: Option<String>,

    /// Write each shot to PATH as soon as it is final: JSON lines with the sidecar's scene entries
    /// and the AU table's rows (docs/FORMAT_COMPATIBILITY.md). The other outputs do not change.
    /// Needs --au-table. Refused with the two options that change shots after the last frame:
    /// --sample-rate above 1, and a histogram peak source (--peak-source histogram99 or
    /// histogram999) while the histogram smoothing pass runs. --peak-domain luma uses histogram99
    /// by default, except with --optimizer-profile conservative, which uses max.
    // The conflict is not redundant: clap waives `requires` when --au-table-only rules it out.
    #[arg(
        long,
        value_name = "PATH",
        requires = "au_table",
        conflicts_with = "au_table_only"
    )]
    pub live_log: Option<PathBuf>,

    /// Measure a Dolby Vision file that a studio graded (CM v2.9 with L1 and L4) on the studio's
    /// own shot list: decode the keyframes, and every picture only of the shots that the
    /// keyframes do not describe well enough. Writes the sidecar (version 10) and the AU table
    /// and no .bin, so the scene, histogram and optimizer options have no effect. CPU and PQ
    /// only; --analysis-threads sets the decode threads (default: all cores but one). A file it
    /// cannot measure this way is refused with the reason, and nothing is written.
    #[arg(long)]
    pub light: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `--pre-denoise` takes only the values the analysis implements (ROADMAP E9.1); `nlmeans`
    /// and any other name used to be accepted and silently did nothing.
    #[test]
    fn pre_denoise_accepts_only_off_and_median3() {
        let parse = |extra: &[&str]| {
            Cli::try_parse_from(["hdr_analyzer_mvp", "-i", "in.mkv"].iter().chain(extra))
                .map(|cli| cli.pre_denoise)
        };
        assert_eq!(parse(&[]).unwrap(), "off");
        assert_eq!(parse(&["--pre-denoise", "off"]).unwrap(), "off");
        assert_eq!(parse(&["--pre-denoise", "median3"]).unwrap(), "median3");
        for rejected in ["nlmeans", "median", "MEDIAN3", ""] {
            let error = parse(&["--pre-denoise", rejected]).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::InvalidValue,
                "{rejected}"
            );
        }
    }
}
