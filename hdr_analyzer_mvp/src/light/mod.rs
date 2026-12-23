//! `--light`: measure a CM v2.9 Dolby Vision file on its studio's shot list, mostly from the
//! keyframes (ROADMAP WS4.26, `docs/FORMAT_COMPATIBILITY.md`).
//!
//! The Dolby Vision metadata of a graded film already says where the shots are (`scene_refresh_flag`)
//! and how the brightness moves inside them (L4). One pass over the packets reads that for every
//! picture and decodes only the keyframes; a shot whose estimate is not good enough is decoded in
//! full (`estimate`). Everything the pass cannot prove is refused, with nothing written.

use std::path::Path;

use anyhow::{Context, Result};
use ffmpeg_next::format;
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};

use crate::analysis::hlg::PQ_MAPPING;
use crate::au_table::{
    au_table_path, measured_video_stream, remove_stale_au_table, AuRecorder, SceneSettings,
};
use crate::cli::{Cli, PeakDomain, PeakEstimator, TransferOverride};
use crate::crop::CropRect;
use crate::ffmpeg_io::{probe_crop, TransferFunction, VideoInfo};
use crate::l1_sidecar::{
    sidecar_path, temp_path, AnalysisMetadata, CropMetadata, L1Sidecar, SourceMetadata,
    CROP_SPACE_FULL, L1_SIDECAR_LIGHT_VERSION, LIGHT_SAMPLING,
};
use crate::media_source::MediaSource;
use crate::pipeline::{default_output_path, warn_about_signal};
use crate::pq_hist_dump::check_dump_path;

#[cfg(test)]
mod clip_fixtures;
mod decode;
mod estimate;
mod live;
mod measure;
mod nal;
mod order;
mod output;
mod pass;
mod rpu;
mod shots;

use self::decode::{with_workers, Source};
use self::live::LiveShots;
use self::order::{LosesPictures, StreamOrder};
use self::pass::{Finished, Measurements, Pass};

/// `--light` cannot measure the file. A full measurement can, unless no decoder outputs all of
/// its pictures.
fn refusal(reason: anyhow::Error) -> anyhow::Error {
    let advice = if reason.is::<LosesPictures>() {
        ""
    } else {
        ". A full measurement (without --light) still works"
    };
    anyhow::anyhow!("--light cannot measure this file: {reason:#}{advice}")
}

/// Refuses options that ask for something the light measurement does not do. They would change
/// nothing without a word, or change what its values mean.
pub fn check_options(cli: &Cli) -> Result<()> {
    let combined = [
        (cli.hwaccel.is_some(), "--hwaccel"),
        (cli.require_gpu, "--require-gpu"),
        (cli.downscale != 1, "--downscale"),
        (cli.sample_rate > 1, "--sample-rate"),
        (cli.no_crop, "--no-crop"),
        (cli.crop_probes == 0, "--crop-probes 0"),
        (cli.pre_denoise != "off", "--pre-denoise"),
        (
            cli.peak_domain == Some(PeakDomain::Luma),
            "--peak-domain luma",
        ),
        (cli.peak_source.is_some(), "--peak-source"),
        (cli.peak_estimator != PeakEstimator::Max, "--peak-estimator"),
        (cli.transfer == TransferOverride::Hlg, "--transfer hlg"),
        (cli.au_table_only, "--au-table-only"),
        (cli.dump_frame_stats.is_some(), "--dump-frame-stats"),
        (cli.dump_pq_hist.is_some(), "--dump-pq-hist"),
    ];
    match combined.iter().find(|(given, _)| *given) {
        Some((_, option)) => anyhow::bail!(
            "--light measures PQ on the CPU at full resolution and cannot be combined with {option}"
        ),
        None => Ok(()),
    }
}

/// Measures the input and writes the sidecar and the AU table, or fails with one line and leaves
/// no file.
pub fn run(
    cli: &Cli,
    video_info: &VideoInfo,
    media: &MediaSource,
    input: format::context::Input,
) -> Result<()> {
    // One line, whatever the error's chain of causes.
    measure(cli, video_info, media, input).map_err(|error| anyhow::anyhow!("{error:#}"))
}

fn measure(
    cli: &Cli,
    video_info: &VideoInfo,
    media: &MediaSource,
    mut input: format::context::Input,
) -> Result<()> {
    let input_path = cli
        .input_positional
        .as_deref()
        .or(cli.input_flag.as_deref())
        .context("input path is required")?;
    let output = match &cli.output {
        Some(path) => path.clone(),
        None => default_output_path(input_path)?,
    };
    let output = Path::new(&output);
    // Its readers take the sidecar and the .bin of one name for one measurement.
    if output.exists() {
        anyhow::bail!(
            "--light writes no .bin, and {} of another measurement is in the way. Remove it or choose another output path",
            output.display()
        );
    }
    let (sidecar, table) = (sidecar_path(output), au_table_path(output));
    check_paths(cli, Path::new(input_path), output, &sidecar, &table)?;
    // Before the film can be refused, so that no result of an earlier run stands for it. The
    // sidecar first: without its table it would look finished.
    if output::remove_if_present(&sidecar)? {
        println!(
            "Removed the sidecar of an earlier run: {}",
            sidecar.display()
        );
    }
    remove_stale_au_table(&table)?;
    check_transfer(video_info.transfer_function)?;
    warn_about_signal(video_info);
    let recorder = AuRecorder::new(Path::new(input_path), &input).map_err(refusal)?;
    let stream = measured_video_stream(&input)?;
    let (stream, parameters) = (stream.index(), stream.parameters());
    let order = StreamOrder::new(&parameters).map_err(refusal)?;
    let crop = probe_active_area(media, cli.crop_probes)?;
    let source = Source {
        media,
        stream,
        parameters,
        crop,
        min_percentile: cli.min_percentile,
    };
    let workers = cli.analysis_threads.unwrap_or_else(default_workers);
    println!("Light measurement: keyframes and uncertain shots, {workers} decode thread(s)...");

    let mut live = match &cli.live_log {
        Some(path) => {
            let empty = Measurements::new();
            let unmeasured = self::sidecar(cli, video_info, input_path, crop, (0, 0), empty)?;
            Some(LiveShots::create(path, unmeasured)?)
        }
        None => None,
    };
    let bar = progress_bar(video_info.total_frames);
    let finished = with_workers(&source, workers, |pool| {
        let pass = Pass::new(pool, recorder, order, live.as_mut());
        let progress = |frames| bar.set_position(frames as u64);
        // The workers are joined next, and one may be waiting for bytes that never come.
        pass.run(media, &mut input, stream, progress)
            .inspect_err(|_| media.stop())
    })?;
    bar.finish_and_clear();
    write_files(cli, video_info, input_path, output, crop, finished, live)
}

/// Refuses an input that is one of the files this run removes or writes (FFmpeg opens a film by its
/// content, whatever its name is), and a live log that is the input or another file of the run.
fn check_paths(cli: &Cli, input: &Path, output: &Path, sidecar: &Path, table: &Path) -> Result<()> {
    let (sidecar_temp, table_temp) = (temp_path(sidecar), temp_path(table));
    let mut others = vec![
        ("L1 sidecar of this run", sidecar),
        ("AU table of this run", table),
        ("temp file of the L1 sidecar", sidecar_temp.as_path()),
        ("temp file of the AU table", table_temp.as_path()),
    ];
    check_dump_path("The input", input, &others)?;
    if let Some(log) = &cli.live_log {
        // `output` itself is never written, but its readers would take a log there for it.
        others.extend([("input", input), ("measurement file", output)]);
        check_dump_path("--live-log", log, &others)?;
    }
    Ok(())
}

fn write_files(
    cli: &Cli,
    video_info: &VideoInfo,
    input_path: &str,
    output: &Path,
    crop: CropRect,
    finished: Finished,
    live: Option<LiveShots>,
) -> Result<()> {
    let Finished {
        measurements,
        effort,
        order,
        mut recorder,
    } = finished;
    let (pictures, leading_skipped) = (order.pictures(), order.leading_skipped());
    let shots = measurements.scenes.len();
    let counts = (pictures, leading_skipped);
    let sidecar = sidecar(cli, video_info, input_path, crop, counts, measurements)?;
    let (bytes, digest) = output::serialize(&sidecar)?;
    recorder.set_output_pts(order.into_output().into_iter().map(Some).collect());
    let table = recorder
        .finish(Some(digest), studio_scenes())
        .map_err(refusal)?;
    let written = output::write(output, &bytes, &table)?;
    println!(
        "Light measurement: {shots} studio shots, {} decoded in full; {} of {pictures} pictures decoded ({} keyframes, {} middle pictures)",
        effort.full_shots, effort.decoded, effort.keyframes, effort.middle_pictures
    );
    println!(
        "Wrote L1 measurement sidecar: {}",
        written.sidecar.display()
    );
    println!(
        "Wrote AU table: {} ({} access units)",
        written.table.display(),
        table.aus.count
    );
    if let Some(mut live) = live {
        live.end(&table, pictures);
    }
    Ok(())
}

/// The sidecar of a run with these measurements; `pictures` and `leading_skipped` count those of the
/// stream.
fn sidecar(
    cli: &Cli,
    video_info: &VideoInfo,
    input_path: &str,
    crop: CropRect,
    (pictures, leading_skipped): (u64, u64),
    measurements: Measurements,
) -> Result<L1Sidecar> {
    Ok(L1Sidecar {
        version: L1_SIDECAR_LIGHT_VERSION,
        analyzer_version: crate::cli::VERSION.to_owned(),
        source: SourceMetadata {
            file_name: Path::new(input_path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size_bytes: std::fs::metadata(input_path)?.len(),
            width: video_info.width,
            height: video_info.height,
            transfer_function: video_info.transfer_function.to_string(),
            stream_frames: pictures,
            leading_skipped_frames: leading_skipped,
        },
        analysis: AnalysisMetadata {
            downscale: 1,
            sample_rate: 1,
            gpu: false,
            no_crop: false,
            luminance_mapping: PQ_MAPPING.to_owned(),
            sampling: Some(LIGHT_SAMPLING.to_owned()),
        },
        crop_space: CROP_SPACE_FULL.to_owned(),
        min_percentile: cli.min_percentile,
        denoise_mode: cli.pre_denoise.clone(),
        peak_domain: "max-rgb".to_owned(),
        peak_estimator: "max".to_owned(),
        peak_source: "max".to_owned(),
        peak_percentile: cli.peak_percentile,
        crop: CropMetadata {
            x: crop.x,
            y: crop.y,
            width: crop.width,
            height: crop.height,
        },
        // MaxCLL and MaxFALL are maxima over every frame, and most frames were not decoded.
        light_level: None,
        scenes: measurements.scenes,
        frames: measurements.frames,
    })
}

/// The AU table's record of where the scenes come from: no detector ran.
fn studio_scenes() -> SceneSettings {
    SceneSettings {
        detector: "studio".to_owned(),
        metric: "scene-refresh-flag".to_owned(),
        threshold: 0.0,
        min_length: 1,
    }
}

fn check_transfer(transfer: TransferFunction) -> Result<()> {
    match transfer {
        TransferFunction::Pq => Ok(()),
        TransferFunction::Unknown => {
            println!("Transfer function unspecified; measuring it as PQ.");
            Ok(())
        }
        TransferFunction::Hlg => Err(refusal(anyhow::anyhow!("its transfer function is HLG"))),
        TransferFunction::Unsupported(name) => {
            anyhow::bail!("transfer characteristic '{name}' is not an HDR transfer; --light measures PQ (SMPTE 2084) only")
        }
    }
}

/// The crop is fixed before the first picture is measured. The full measurement can fall back to
/// the first frames it decodes; here those would depend on the workers.
fn probe_active_area(media: &MediaSource, probes: u32) -> Result<CropRect> {
    println!("Probing active video area at {probes} positions...");
    let vote = probe_crop(media, probes, 1);
    // A read that failed says nothing about the film.
    media.check()?;
    let rect = vote
        .map_err(|error| refusal(error.context("its active video area was not found")))?
        .rect;
    println!(
        "Committed active video area: {}x{} at offset ({}, {})",
        rect.width, rect.height, rect.x, rect.y
    );
    Ok(rect)
}

/// All cores but one: the pass itself reads, parses and hashes on the main thread.
fn default_workers() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| (cores.get() - 1).max(1))
}

fn progress_bar(frames: Option<u32>) -> ProgressBar {
    let bar = match frames {
        Some(frames) => ProgressBar::new(u64::from(frames)).with_style(
            ProgressStyle::with_template(
                "Measuring [{elapsed_precise}] [{bar:40.cyan/blue}] {percent}% ({pos}/{len}) ETA: {eta}",
            )
            .expect("a valid template")
            .progress_chars("=>-"),
        ),
        None => ProgressBar::new_spinner(),
    };
    bar.set_draw_target(ProgressDrawTarget::stderr_with_hz(4));
    bar
}

#[cfg(test)]
mod tests;
