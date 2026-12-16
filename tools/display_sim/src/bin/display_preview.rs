//! display_preview (docs/DISPLAY_PREVIEW_PLAN.md): the review package for comparing looks on the
//! decoded pictures of one HDR10 MKV and its playback manifests. Everything lives in
//! `display_sim::preview`.

use anyhow::Result;
use clap::Parser;
use display_sim::preview::{self, cli::Args};

fn main() -> Result<()> {
    let command: Vec<String> = std::env::args().collect();
    let args = Args::parse();
    preview::run(&args, &command)
}
