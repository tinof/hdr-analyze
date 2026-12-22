use anyhow::Result;
// Native FFmpeg imports

mod crop;

mod analysis;
mod au_table;
mod cli;
mod ffmpeg_io;
mod l1_sidecar;
mod leading_pictures;
mod light;
mod live_log;
mod media_source;
mod optimizer;
mod pipeline;
mod pq_hist_dump;
mod writer;

use clap::Parser;
use cli::Cli;

use ffmpeg_io::get_native_video_info;
use media_source::MediaSource;
use pipeline::run;

fn main() -> Result<()> {
    let cli = Cli::parse();

    let input_path = match (&cli.input_positional, &cli.input_flag) {
        (Some(pos), None) => pos.clone(),
        (None, Some(flag)) => flag.clone(),
        (Some(_), Some(_)) => {
            return Err(anyhow::anyhow!(
                "Cannot specify input both as positional argument and via -i/--input flag"
            ));
        }
        (None, None) => {
            return Err(anyhow::anyhow!(
                "Input file required: provide as positional argument or via -i/--input flag"
            ));
        }
    };

    if let Some(threads) = cli.analysis_threads {
        if threads == 0 {
            return Err(anyhow::anyhow!("--analysis-threads must be at least 1"));
        }
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global()
            .map_err(|err| anyhow::anyhow!("Failed to configure Rayon thread pool: {err}"))?;
    }

    if !(0.0..=100.0).contains(&cli.min_percentile) {
        return Err(anyhow::anyhow!(
            "--min-percentile must be between 0 and 100"
        ));
    }

    if !(0.0..=100.0).contains(&cli.peak_percentile) {
        return Err(anyhow::anyhow!(
            "--peak-percentile must be between 0 and 100"
        ));
    }

    if cli.light {
        light::check_options(&cli)?;
    }

    println!(
        "HDR Analyzer MVP (Native Pipeline) - Starting analysis of: {}",
        input_path
    );

    let source = MediaSource::new(&input_path, cli.read_url.as_deref())?;
    let (mut video_info, input_context) = get_native_video_info(&source)?;
    let forced = match cli.transfer {
        cli::TransferOverride::Auto => None,
        cli::TransferOverride::Pq => Some(ffmpeg_io::TransferFunction::Pq),
        cli::TransferOverride::Hlg => Some(ffmpeg_io::TransferFunction::Hlg),
    };
    if let Some(forced) = forced {
        if forced != video_info.transfer_function {
            println!(
                "Transfer function forced by --transfer: {forced} (detected {}).",
                video_info.transfer_function
            );
        }
        video_info.transfer_function = forced;
    }
    println!(
        "Video resolution: {}x{}",
        video_info.width, video_info.height
    );
    if let Some(frames) = video_info.total_frames {
        println!("Total frames: {}", frames);
    }

    if cli.light {
        light::run(&cli, &video_info, &source, input_context)?;
    } else {
        run(&cli, &video_info, &source, input_context)?;
    }

    println!("Native analysis complete!");
    Ok(())
}
