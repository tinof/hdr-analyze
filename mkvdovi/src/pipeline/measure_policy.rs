//! Where a run may measure (ROADMAP E19.1, E19.2): `--require-gpu` refuses every fallback to the
//! CPU, `--require-measurements` refuses to measure at all, and `--measure-only` stops once the
//! input is measured. Together they let one machine measure a file and another convert it.

use std::fs;
use std::path::Path;

use anyhow::Result;
use dovi84_composer::Composer;

use crate::cli::{Args, HwAccel};
use crate::external;
use crate::metadata::{self, HdrFormat};
use crate::progress;

use super::analyzer::analyzer_executable;
use super::config::load_fresh_sidecar;
use super::measure::{find_reusable_measurements, Measured};

/// The analyzer option `--require-gpu` needs; an analyzer whose `--help` lacks it would fall back.
const REQUIRE_GPU_OPTION: &str = "--require-gpu";

/// A run under `--require-measurements` that would have to analyze the input. Typed, so that the
/// process can exit with its own status.
#[derive(Debug, thiserror::Error)]
#[error("--require-measurements: no usable measurements beside '{0}', and this run may not analyze it (any measurements found were refused above)")]
pub struct MeasurementsRequired(String);

/// Why `--require-gpu` cannot hold on this host, with `--hwaccel` already resolved.
pub fn gpu_refusal(args: &Args) -> Option<String> {
    gpu_refusal_with(args, || {
        external::analyzer_lists_option(&analyzer_executable(), REQUIRE_GPU_OPTION)
    })
}

/// `analyzer_knows` runs only when the GPU is in use, because it starts a process.
pub(super) fn gpu_refusal_with(
    args: &Args,
    analyzer_knows: impl FnOnce() -> bool,
) -> Option<String> {
    if !args.require_gpu {
        return None;
    }
    if args.hwaccel != HwAccel::Cuda {
        return Some(
            "--require-gpu: no NVIDIA GPU is in use (none was detected, or --hwaccel is not cuda)."
                .to_owned(),
        );
    }
    (!analyzer_knows()).then(|| {
        format!(
            "--require-gpu needs an hdr_analyzer_mvp whose --help names {REQUIRE_GPU_OPTION}; update hdr_analyzer_mvp."
        )
    })
}

/// Whether the measurements themselves decide what this run can use, and not what the local
/// analyzer's `--help` names. Under `--require-measurements` that analyzer never runs, and under
/// `--measure-only` its output is read back, so an analyzer that is missing or old must not
/// quietly turn the hybrid or the look off. The sidecar checks refuse what does not fit.
pub(super) fn sidecar_decides(args: &Args) -> bool {
    args.require_measurements || args.measure_only
}

/// Whether an existing output ends the run. `--measure-only` writes none, so it measures anyway;
/// as a check (with `--require-measurements`) it answers for the conversion, which would stop.
pub(super) fn output_ends_run(args: &Args) -> bool {
    !args.measure_only || args.require_measurements
}

/// Passes a failed measurement phase on. A `--require-measurements` refusal removes the temp dir
/// this run created, which can hold a full-size HEVC copy of an HDR10+ input.
pub(super) fn after_refusal(
    error: anyhow::Error,
    temp_dir: &Path,
    resuming: bool,
) -> anyhow::Error {
    if error.is::<MeasurementsRequired>() {
        drop_temp_dir(temp_dir, resuming);
    }
    error
}

/// Called before every fresh analysis: an error under `--require-measurements`.
pub(super) fn allow_analysis(input_file: &str, args: &Args) -> Result<()> {
    if args.require_measurements {
        return Err(MeasurementsRequired(input_file.to_owned()).into());
    }
    Ok(())
}

/// Whether a failed analysis must fail the run. The default HDR10+ mode otherwise goes on with the
/// HDR10+ metadata alone, which would hide a lost GPU and report an unmeasured file as measured.
pub(super) fn analysis_must_succeed(args: &Args) -> bool {
    args.require_gpu || args.measure_only
}

/// `--mdfix` measures afresh, except under `--require-measurements`: then the measurements beside
/// the input must be usable. True when they are.
pub(super) fn reuse_for_mdfix(
    input_file: &str,
    args: &Args,
    measured: &mut Measured,
) -> Result<bool> {
    if !args.require_measurements {
        return Ok(false);
    }
    if !find_reusable_measurements(
        Path::new(input_file),
        input_file,
        args,
        None,
        false,
        measured.needs_light,
        &mut measured.measurements_file,
        &mut measured.l1_sidecar,
    ) {
        allow_analysis(input_file, args)?;
    }
    progress::print_info("Using existing measurements file.");
    Ok(true)
}

/// Ends a `--measure-only` run on an input whose conversion measures nothing.
pub(super) fn finish_unmeasured(temp_dir: &Path, resuming: bool, reason: &str) -> bool {
    progress::print_info(&format!(
        "Nothing to measure: {reason}. The source is kept."
    ));
    drop_temp_dir(temp_dir, resuming);
    true
}

/// Ends a `--measure-only` run: reads the measurements back as the conversion will, so a run that
/// succeeds here is one the conversion can reuse. False: the reason was printed.
pub(super) fn finish_measured(
    input_file: &str,
    temp_dir: &Path,
    resuming: bool,
    args: &Args,
    hlg_composer: Option<Composer>,
    measured: &mut Measured,
) -> bool {
    if measured.hdr_type == HdrFormat::Hdr10Plus {
        return finish_unmeasured(
            temp_dir,
            resuming,
            "this conversion takes its L1 from the HDR10+ metadata",
        );
    }
    // New measurements pass the checks of a conversion that has just analyzed, with its warnings
    // and its removal of unusable files, and then those of one that finds them.
    let hybrid = measured.hdr10plus_mode.is_hybrid();
    if measured.l1_sidecar.is_none()
        && !(load_fresh_sidecar(args, hlg_composer, measured)
            && measured.hdr10plus_mode.is_hybrid() == hybrid
            && find_reusable_measurements(
                Path::new(input_file),
                input_file,
                args,
                hlg_composer,
                hybrid,
                measured.needs_light,
                &mut measured.measurements_file,
                &mut measured.l1_sidecar,
            ))
    {
        progress::print_error("The new measurements cannot be used by a conversion (see above).");
        return false;
    }
    if let Some(measurements) = &measured.measurements_file {
        progress::print_info(&format!(
            "Measured: '{}' and '{}'. The source is kept.",
            measurements.display(),
            metadata::l1_sidecar_path(measurements).display()
        ));
    }
    drop_temp_dir(temp_dir, resuming);
    true
}

/// Removes the temp dir this run created. A resumed one belongs to an interrupted conversion.
fn drop_temp_dir(temp_dir: &Path, resuming: bool) {
    if !resuming {
        let _ = fs::remove_dir_all(temp_dir);
    }
}

/// The analyzer version of reused measurements when it is not mkvdovi's own. The ` (+cuda)` mark
/// of a GPU build is no difference: both builds measure the same.
pub(super) fn foreign_analyzer_version(sidecar: &metadata::L1Sidecar) -> Option<&str> {
    let version = sidecar.analyzer_version.as_deref()?;
    let plain = version.strip_suffix(" (+cuda)").unwrap_or(version);
    (plain != env!("CARGO_PKG_VERSION")).then_some(version)
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    fn args(flags: &[&str]) -> Args {
        Args::try_parse_from(["mkvdovi"].iter().chain(flags)).expect("flags must parse")
    }

    #[test]
    fn require_gpu_needs_cuda_and_an_analyzer_that_knows_it() {
        let no_probe = || -> bool { panic!("the analyzer is probed only for a CUDA run") };
        assert_eq!(
            gpu_refusal_with(&args(&["--hwaccel", "cuda"]), no_probe),
            None
        );
        let cpu = gpu_refusal_with(&args(&["--require-gpu", "--hwaccel", "none"]), no_probe);
        assert!(cpu.unwrap().contains("no NVIDIA GPU is in use"));
        let cuda = args(&["--require-gpu", "--hwaccel", "cuda"]);
        assert_eq!(gpu_refusal_with(&cuda, || true), None);
        let old = gpu_refusal_with(&cuda, || false).unwrap();
        assert!(old.contains("whose --help names --require-gpu"), "{old}");
    }

    #[test]
    fn a_run_that_only_measures_or_only_converts_goes_by_the_sidecar() {
        for (flags, sidecar, output_ends) in [
            (&[][..], false, true),
            (&["--require-gpu"], false, true),
            (&["--require-measurements"], true, true),
            (&["--measure-only"], true, false),
            (&["--measure-only", "--require-measurements"], true, true),
        ] {
            assert_eq!(sidecar_decides(&args(flags)), sidecar, "{flags:?}");
            assert_eq!(output_ends_run(&args(flags)), output_ends, "{flags:?}");
        }
    }

    #[test]
    fn only_require_measurements_forbids_an_analysis() {
        assert!(allow_analysis("a.mkv", &args(&["--require-gpu"])).is_ok());
        let error = allow_analysis("a.mkv", &args(&["--require-measurements"])).unwrap_err();
        assert!(error.is::<MeasurementsRequired>());
    }

    #[test]
    fn only_another_analyzer_version_is_foreign() {
        let version_of = |version: Option<&str>| {
            let sidecar: metadata::L1Sidecar = serde_json::from_value(serde_json::json!({
                "version": 9,
                "analyzer_version": version,
                "scenes": [],
                "source": {"file_name": "a.mkv", "size_bytes": 1, "width": 2, "height": 2,
                           "transfer_function": "PQ (SMPTE 2084)"},
            }))
            .unwrap();
            foreign_analyzer_version(&sidecar).map(str::to_owned)
        };
        let own = env!("CARGO_PKG_VERSION");
        assert_eq!(version_of(Some(own)), None);
        assert_eq!(version_of(Some(&format!("{own} (+cuda)"))), None);
        assert_eq!(version_of(None), None);
        assert_eq!(
            version_of(Some("0.1.0 (+cuda)")).as_deref(),
            Some("0.1.0 (+cuda)")
        );
    }
}
