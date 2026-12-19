use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{bail, Result};
use colored::Colorize;
use dovi84_composer::Composer;

use crate::cli::{Args, CmVersion, DoviInject, Hdr10PlusL1, PeakEstimatorChoice};
use crate::metadata::{self, HdrFormat};
use crate::progress;
use crate::resume;
use crate::verify::dv_record;

mod analyzer;
mod config;
mod deliver;
mod dovi_steps;
mod estimator;
mod hdr10plus;
mod hdr10plus_coverage;
mod hybrid;
mod look;
mod manifest;
mod mdfix_notice;
mod measure;
mod measure_policy;
mod rpu_count;
mod source_checks;
mod temp_dir;
mod timing;

pub use self::analyzer::{analyzer_executable, resolve_auto_settings};
use self::config::{prepare_configuration, Configured};
use self::deliver::{inject_base_layer, mux_output};
pub use self::dovi_steps::DOVI_TOOL_MKV_INPUT_MIN;
use self::dovi_steps::{convert_mel_fast_path, generate_rpu};
pub use self::manifest::{
    manifest_file, Outcome as ManifestOutcome, FINAL_REFUSAL_EXIT as MANIFEST_FINAL_REFUSAL_EXIT,
};
use self::measure::{
    abort_unsupported, acquire_measurements, analyzer_records_frame_peak, report_detection,
    resolve_hdr10plus_mode, total_steps_for, Hdr10PlusMode,
};
pub use self::measure_policy::{gpu_refusal, MeasurementsRequired};
use self::temp_dir::{locate_temp_dir, prepare_temp_dir, settle_leftover_temp_dir};
use self::timing::Delivery;

/// Error for Profile 7 FEL inputs. The BL+EL compositor and its re-encode were removed; FEL is
/// refused until a design that keeps the base layer bit-exact exists (docs/FEL_PLAN.md).
pub(crate) const FEL_UNSUPPORTED_MESSAGE: &str = "Profile 7 FEL input is not supported: the BL+EL compositor was removed because it did not match the Dolby Vision reconstruction specification. A no-re-encode FEL design is planned (docs/FEL_PLAN.md).";

/// Refuse formats mkvdovi detects but cannot convert. Called before any temp-directory work,
/// so a refused input leaves no artifacts behind and an old temp directory stays untouched.
/// A Dolby Vision input is also refused when its Profile 8 configuration record names a base
/// layer that mkvdovi does not deliver (compatibility ID 0 or 2, ROADMAP P6.3); an unreadable or
/// missing record lets it through, as before.
fn reject_unsupported_input(hdr_type: HdrFormat, input_file: &str) -> Result<()> {
    if hdr_type == HdrFormat::DolbyVisionFel {
        bail!(FEL_UNSUPPORTED_MESSAGE);
    }
    // The record describes the base layer whatever the RPU routed to (a Profile 8 record over a
    // Profile 7 MEL RPU converts on the MEL path), so both Dolby Vision paths are checked.
    if matches!(
        hdr_type,
        HdrFormat::DolbyVisionP8 | HdrFormat::DolbyVisionMel
    ) {
        if let dv_record::Probe::Record(record) = dv_record::probe_input(Path::new(input_file)) {
            // Only an ID 2 needs the stream's own transfer, so other inputs skip that probe.
            let hlg =
                record.compatibility_id() == Some(2) && metadata::has_hlg_transfer(input_file);
            if let Some(refusal) = dv_record::profile8_compatibility_refusal(&record, hlg) {
                bail!(refusal);
            }
        }
    }
    Ok(())
}

/// Inputs whose Profile 8.1 RPU mkvdovi generates from its own measurements or HDR10+ metadata:
/// HDR10, HDR10+, and Dolby Vision repaired with --mdfix. The MEL fast path keeps the authored
/// RPU, and HLG has its own contract.
fn needs_pq_range_check(hdr_type: HdrFormat, mdfix: bool) -> bool {
    match hdr_type {
        HdrFormat::Hdr10Unsupported | HdrFormat::Hdr10WithMeasurements | HdrFormat::Hdr10Plus => {
            true
        }
        HdrFormat::DolbyVisionMel | HdrFormat::DolbyVisionP8 => mdfix,
        HdrFormat::Hlg | HdrFormat::DolbyVisionFel | HdrFormat::Unsupported => false,
    }
}

/// Why `--hdr10plus-l1 hybrid` cannot run with the resolved analysis quality: the piece averages
/// need every frame measured, and `fast` analyzes every third frame.
fn hybrid_sampling_refusal(args: &Args) -> Option<String> {
    let (_, sample_rate) = analyzer::analysis_sampling(args.analysis_quality);
    (sample_rate != 1).then(|| {
        format!(
            "--hdr10plus-l1 hybrid needs every frame analyzed, but --analysis-quality {} analyzes one frame in {sample_rate}; use balanced or accurate, or convert with --hdr10plus-l1 hdr10plus.",
            format!("{:?}", args.analysis_quality).to_lowercase()
        )
    })
}

/// Whether `--hdr10plus-l1 hybrid` was given for an input it does not apply to. Never true for
/// the default, which says nothing about other inputs.
fn hybrid_flag_ignored(args: &Args, hdr_type: HdrFormat) -> bool {
    args.hdr10plus_l1 == Some(Hdr10PlusL1::Hybrid) && hdr_type != HdrFormat::Hdr10Plus
}

#[expect(clippy::too_many_lines, reason = "E13.12: split by phase")]
pub fn convert_file(input_file: &str, args: &Args) -> Result<bool> {
    let input_path = Path::new(input_file);
    if !input_path.exists() {
        progress::print_warn(&format!("Input file not found: {}", input_file));
        return Ok(false);
    }

    // Output filename: name.DV.mkv. A repair of an existing `name.DV.mkv` gets a distinct,
    // deterministic name so the source and rebuilt candidate can coexist for A/B testing.
    let stem = input_path.file_stem().unwrap().to_string_lossy();
    let dir = input_path.parent().unwrap_or(Path::new("."));
    let output_file = output_path_for(input_path, args.mdfix);

    let resume_enabled = !args.no_resume;
    let temp_dir_name = format!("mkvdovi_temp_{}", stem);
    let temp_dir = locate_temp_dir(dir, &temp_dir_name, &stem, resume_enabled);

    // With no leftover temp dir, an existing output means the file is already converted. This is
    // checked before format detection so that a finished batch is skipped without probing.
    let output_ends_run = measure_policy::output_ends_run(args);
    if output_ends_run && output_file.exists() && !(resume_enabled && temp_dir.exists()) {
        warn_output_exists(&output_file);
        return Ok(true);
    }

    // Detect the format before the temp directory is created, resumed or discarded: an input
    // that is refused (Profile 7 FEL, also under --mdfix) must not cause any temp work.
    let detected_hdr_type = metadata::check_hdr_format(input_file);
    reject_unsupported_input(detected_hdr_type, input_file)?;

    // HLG becomes Profile 8.4 with the base layer copied unchanged, so a stream tagged with
    // colorimetry the RPU cannot describe is refused here, before any temp work or extraction
    // (the hevc_metadata filter in the base-layer step writes a BT.2020 NCL matrix tag).
    let hlg_composer = (detected_hdr_type == HdrFormat::Hlg).then_some(args.hlg_composer);
    let colour_warnings = if hlg_composer.is_some() {
        match metadata::check_hlg_colour_contract(input_file) {
            Ok(warnings) => warnings,
            Err(refusal) => {
                progress::print_error(&refusal);
                return Ok(false);
            }
        }
    } else {
        Vec::new()
    };
    // A --peak-estimator the analysis cannot apply is refused here too, before the fingerprint
    // (its token would discard a resumable temp dir) and before any temp work (ROADMAP WS1.7).
    if let Some(refusal) = estimator::preflight_refusal(args, hlg_composer.is_some()) {
        progress::print_error(&refusal);
        return Ok(false);
    }
    // A PQ input whose Profile 8.1 RPU is generated here is refused when tagged full range, at
    // the same point: the analyzer interprets samples as limited range, the RPU's `ycc_to_rgb`
    // is limited range, and the base layer is copied unchanged. A Profile 8 input with an HLG
    // base layer is left to the 8.4 --mdfix refusal in `acquire_measurements`.
    if needs_pq_range_check(detected_hdr_type, args.mdfix)
        && !(detected_hdr_type == HdrFormat::DolbyVisionP8
            && metadata::has_hlg_transfer(input_file))
    {
        if let Err(refusal) = metadata::check_pq_range_contract(input_file) {
            progress::print_error(&refusal);
            return Ok(false);
        }
    }
    let sidecar_decides = measure_policy::sidecar_decides(args);
    // Settled here, before the fingerprint: a metadata temp dir must not carry the hybrid token.
    // Refused per file, so the other files of a batch run.
    let (hdr10plus_mode, hdr10plus_notice) = if detected_hdr_type == HdrFormat::Hdr10Plus {
        match resolve_hdr10plus_mode(args, || sidecar_decides || analyzer_records_frame_peak()) {
            Ok(resolved) => resolved,
            Err(refusal) => {
                progress::print_error(&refusal);
                return Ok(false);
            }
        }
    } else {
        (Hdr10PlusMode::Metadata, None)
    };
    // The look (ROADMAP WS4.3) too: its token is part of the fingerprint, and an explicit look
    // that this analyzer cannot measure for is refused before any temp work.
    let look = match look::settle(args, detected_hdr_type, || {
        sidecar_decides || look::analyzer_records_light()
    }) {
        Ok(look) => look,
        Err(refusal) => {
            progress::print_error(&refusal);
            return Ok(false);
        }
    };
    let custom_composer = hlg_composer.filter(|&composer| composer != Composer::Preset);

    let fingerprint = resume::Fingerprint::for_input(
        input_path,
        resume_settings(
            args,
            hlg_composer,
            hdr10plus_mode.is_hybrid(),
            look.resume_token().as_deref(),
        ),
    )
    .ok();
    let (temp_dir, resuming) = settle_leftover_temp_dir(
        temp_dir,
        dir.join(&temp_dir_name),
        resume_enabled,
        fingerprint.as_ref(),
        custom_composer,
        args.hlg_composer,
    );

    if output_ends_run && output_file.exists() && !resuming {
        warn_output_exists(&output_file);
        return Ok(true);
    }

    // --- File header ---
    let display_name = input_path.file_name().unwrap_or_default().to_string_lossy();
    if !progress::is_quiet() {
        eprintln!(
            "\n{}",
            format!("━━━ Processing: {} ━━━", display_name)
                .cyan()
                .bold()
        );
    }

    let file_start = Instant::now();

    // Create (or reset) the temp directory.
    prepare_temp_dir(&temp_dir, resuming, fingerprint.as_ref())?;

    // --- Step 1: Detect HDR format ---
    let original_hdr_type = detected_hdr_type;
    let detection = report_detection(
        input_file,
        &temp_dir,
        detected_hdr_type,
        &colour_warnings,
        custom_composer,
        args.mdfix,
    );

    if abort_unsupported(detected_hdr_type, &temp_dir) {
        return Ok(false);
    }
    if hybrid_flag_ignored(args, detected_hdr_type) {
        progress::print_info("--hdr10plus-l1 hybrid applies only to HDR10+ inputs; ignored.");
    }

    if detected_hdr_type == HdrFormat::DolbyVisionMel && !args.mdfix {
        if args.measure_only {
            return Ok(measure_policy::finish_unmeasured(
                &temp_dir,
                resuming,
                "a Profile 7 MEL conversion keeps the authored metadata",
            ));
        }
        return convert_mel_fast_path(
            input_file,
            &temp_dir,
            &output_file,
            args,
            resume_enabled,
            original_hdr_type,
            file_start,
        );
    }

    // Compute total steps based on the detected format
    let mut total_steps = total_steps_for(detected_hdr_type);

    let mut current_step: u8 = 1; // Step 1 (detect) already done

    let Some(mut measured) = acquire_measurements(
        input_file,
        &temp_dir,
        args,
        resume_enabled,
        hlg_composer,
        detected_hdr_type,
        hdr10plus_mode,
        look.needs_light(),
        hdr10plus_notice.as_deref(),
        detection.authored.as_ref(),
        &mut total_steps,
        &mut current_step,
    )
    .map_err(|error| measure_policy::after_refusal(error, &temp_dir, resuming))?
    else {
        return Ok(false);
    };
    if args.measure_only {
        return Ok(measure_policy::finish_measured(
            input_file,
            &temp_dir,
            resuming,
            args,
            hlg_composer,
            &mut measured,
        ));
    }

    // --- Configuration step ---
    current_step += 1;
    progress::print_step(
        current_step,
        total_steps,
        "Preparing Dolby Vision configuration...",
    );

    let Some(Configured {
        source_range,
        look: applied_look,
    }) = prepare_configuration(
        input_file,
        &temp_dir,
        args,
        resume_enabled,
        hlg_composer,
        &look,
        &mut measured,
        detection.level5,
        detection.level6.as_ref(),
    )?
    else {
        return Ok(false);
    };

    // --- Generate RPU ---
    current_step += 1;
    progress::print_step(current_step, total_steps, "Generating Dolby Vision RPU...");
    let rpu_path = generate_rpu(
        measured.hdr_type,
        &temp_dir,
        args.peak_source,
        measured.hdr10plus_json.as_deref(),
        measured.measurements_file.as_deref(),
        measured.l1_sidecar.is_some(),
        custom_composer,
        resume_enabled,
    )?;

    if rpu_path.is_none() {
        return Ok(false);
    }
    let rpu_path = rpu_path.unwrap();

    // --- Base layer and RPU injection (two steps) ---
    let Some(bl_rpu_hevc) = inject_base_layer(
        input_file,
        &measured,
        &rpu_path,
        &temp_dir,
        resume_enabled,
        args,
        (&mut current_step, total_steps),
    )?
    else {
        return Ok(false);
    };

    // --- Mux ---
    current_step += 1;
    progress::print_step(current_step, total_steps, "Muxing final MKV...");
    let delivery = timing::deliver(
        input_file,
        &bl_rpu_hevc,
        &output_file,
        &temp_dir,
        resume_enabled,
        &mut |timing| {
            mux_output(
                input_file,
                &bl_rpu_hevc,
                &output_file,
                &temp_dir,
                resume_enabled,
                args,
                timing,
            )
        },
    )?;
    if delivery == Delivery::Failed
        || !rpu_count::check(&output_file, &temp_dir, &bl_rpu_hevc, delivery, args)
    {
        return Ok(false);
    }

    // --- Optional verification ---
    if args.verify {
        progress::print_info("Running post-mux verification (--verify)...");
        let measurements_file_path = measured.measurements_file.clone();
        let expected_cm = Some(expected_cm_version(args.cm_version));
        let ok = crate::verify::verify_post_mux_with_options(
            input_file,
            &output_file,
            measurements_file_path.as_deref(),
            &temp_dir,
            expected_cm,
            hlg_composer,
            Some(crate::verify::DeliveryExpectation {
                // dovi_tool takes L1 from the HDR10+ metadata when it is given, never the shots.
                // Under the hybrid the type is HDR10 with measurements by now, and the sidecar
                // holds the hybrid pieces.
                l1_sidecar: measured
                    .l1_sidecar
                    .as_ref()
                    .filter(|_| measured.hdr_type != HdrFormat::Hdr10Plus),
                source_range,
                look: look::expectation(&look, applied_look.as_ref(), &measured, args.cm_version),
            }),
        );
        if !ok {
            progress::print_error("Inconsistencies detected during verification.");
            return Ok(false);
        }
        progress::print_info("Verification passed.");
    }
    // Before the temp dir and the source go: a record that fails to write only warns.
    if let Some(applied) = &applied_look {
        look::write_record(&output_file, applied);
    }

    finish_success(
        input_file,
        &output_file,
        &temp_dir,
        args,
        original_hdr_type,
        file_start,
        matches!(delivery, Delivery::Checked { .. }),
    );
    Ok(true)
}

/// Settings that change the artifacts a temp directory holds. Part of the resume fingerprint.
///
/// The removed `--hlg-peak-nits` flag left no token: the fingerprint also records the mkvdovi
/// version, so v0.4.0 temp dirs are discarded anyway. Fingerprint-less legacy HLG temp dirs are
/// discarded separately by `resume::is_legacy_hlg_dir`.
///
/// `hlg_composer` is `Some` for HLG inputs. The composer changes `RPU.bin` but not `extra.json`, so
/// the fingerprint must carry it. It is appended only when it is not the preset: a fingerprint is
/// compared as a whole, so an unconditional token would discard every temp dir left by an earlier
/// build of this version, and the composer is irrelevant for other inputs. The token is the
/// sidecar mapping name, so a decode change (dovi84-bt2100-v1 to -spec420) discards bt2100 temp
/// dirs too; preset temp dirs rely on the `extra.json` comparison, which withdraws the RPU when
/// the re-analyzed L1 differs (the RPU's composer is unchanged).
///
/// `hdr10plus_hybrid` is true for an HDR10+ input resolved to the hybrid, by default or by the
/// flag; its token is appended for the same reason, so other inputs keep their fingerprints. It
/// changes the artifacts (an analyzer run, a different `extra.json`), and a temp dir of the other
/// mode is discarded instead of resumed. A fallback after this point keeps the token; there the
/// `extra.json` comparison withdraws the RPU.
///
/// ` dovi_inject=external` is appended only under `--dovi-inject external` (ROADMAP E20.1), so the
/// default fingerprint is the one earlier builds wrote. Both paths write the same `BL_RPU.hevc`,
/// but the escape hatch must not reuse what the in-process injector wrote: a temp dir of the
/// other path is discarded, and the injection runs again.
///
/// `look_token` ([`look::LookSetting::resume_token`], ` look=auto`, ` look=l3` or
/// ` look=file:<hash>`) is appended when the file gets a look (ROADMAP WS4.3), settled from the
/// request and the analyzer before this point: a later change of path (an HDR10+ input without
/// dynamic metadata measured as HDR10) keeps it. `--look off` and inputs the look does not apply
/// to keep the fingerprint earlier builds wrote, so their temp dirs resume.
fn resume_settings(
    args: &Args,
    hlg_composer: Option<Composer>,
    hdr10plus_hybrid: bool,
    look_token: Option<&str>,
) -> String {
    let mut settings = format!(
        "hwaccel={:?} analysis_quality={:?} optimizer={:?} boost={} boost_experimental={} cm={:?} content_type={:?} reference_mode={} source_primaries={:?} trim_targets={} peak_source={:?} mdfix={} legacy_madvr_l1={}",
        args.hwaccel,
        args.analysis_quality,
        args.optimizer_profile,
        args.boost,
        args.boost_experimental,
        args.cm_version,
        args.content_type,
        args.reference_mode,
        args.source_primaries,
        args.trim_targets,
        args.peak_source,
        args.mdfix,
        args.legacy_madvr_l1,
    );
    if let Some(composer) = hlg_composer.filter(|&composer| composer != Composer::Preset) {
        settings.push_str(&format!(" hlg_composer={}", composer.luminance_mapping()));
    }
    if hdr10plus_hybrid {
        settings.push_str(" hdr10plus_l1=hybrid");
    }
    if args.dovi_inject == DoviInject::External {
        settings.push_str(" dovi_inject=external");
    }
    // Only a non-default estimator adds a token (ROADMAP WS1.7): the default fingerprint stays.
    if args.peak_estimator != PeakEstimatorChoice::Max {
        settings.push_str(&format!(
            " peak_estimator={}",
            args.peak_estimator.analyzer_name()
        ));
    }
    if let Some(token) = look_token {
        settings.push_str(token);
    }
    settings
}

/// The CM version `--verify` requires of RPU frame 0 (like its L9/L11/L254 checks): the one
/// `--cm-version` asked for. `cm_version` is one key of the generator config, so it holds for
/// every frame.
pub(super) fn expected_cm_version(cm_version: CmVersion) -> &'static str {
    match cm_version {
        CmVersion::V40 => "V40",
        CmVersion::V29 => "V29",
    }
}

fn warn_output_exists(output_file: &Path) {
    progress::print_warn(&format!(
        "Output file '{}' already exists. Skipping.",
        output_file.display()
    ));
}

fn output_path_for(input_path: &Path, mdfix: bool) -> PathBuf {
    let stem = input_path.file_stem().unwrap().to_string_lossy();
    let dir = input_path.parent().unwrap_or(Path::new("."));
    if mdfix {
        let base = stem.strip_suffix(".DV").unwrap_or(&stem);
        dir.join(format!("{}.mdfix.DV.mkv", base))
    } else {
        dir.join(format!("{}.DV.mkv", stem))
    }
}

fn add_optimizer_args(args_vec: &mut Vec<String>, args: &Args) {
    args_vec.push("--optimizer-profile".to_string());
    args_vec.push(args.optimizer_profile.to_string());
}

/// Removes the temp dir and deletes a non-DV source, but only when `timing_checked`: the output's
/// video timing was checked against the source's (ROADMAP E7 gate (3)).
fn finish_success(
    input_file: &str,
    output_file: &Path,
    temp_dir: &Path,
    args: &Args,
    original_hdr_type: HdrFormat,
    started_at: Instant,
    timing_checked: bool,
) {
    let _ = fs::remove_dir_all(temp_dir);

    // Dolby Vision and metadata-repair inputs are preservation-first: keep the source unless the
    // user is converting a non-DV input without --keep-source.
    if should_keep_source(args, original_hdr_type) {
        if !args.keep_source {
            progress::print_info("Keeping source file (Dolby Vision/--mdfix safety default).");
        }
    } else if !timing_checked {
        progress::print_info("Keeping source file: the output's video timing was not checked.");
    } else {
        let display_name = Path::new(input_file)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        progress::print_info(&format!("Deleting source file: {}", display_name));
        if let Err(error) = fs::remove_file(input_file) {
            progress::print_warn(&format!("Failed to delete source file: {error}"));
        }
    }

    if !progress::is_quiet() {
        eprintln!(
            "\n{}",
            format!(
                "✓ Done: {} ({})",
                output_file.file_name().unwrap().to_string_lossy(),
                progress::format_duration_pub(started_at.elapsed())
            )
            .green()
            .bold()
        );
    }
}

fn should_keep_source(args: &Args, original_hdr_type: HdrFormat) -> bool {
    args.keep_source || args.mdfix || is_dolby_vision(original_hdr_type)
}

fn is_dolby_vision(hdr_type: HdrFormat) -> bool {
    matches!(
        hdr_type,
        HdrFormat::DolbyVisionMel | HdrFormat::DolbyVisionFel | HdrFormat::DolbyVisionP8
    )
}

#[cfg(test)]
mod tests;
