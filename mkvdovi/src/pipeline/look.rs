//! `--look` in a conversion (docs/LOOK.md, ROADMAP WS4.3): which look a file gets, settled per
//! file before the resume fingerprint and any temp work, and its plan for the settled shots.

use std::path::{Path, PathBuf};

use dovi_rpu_builder::{nits_to_pq_code, ExtraShots, MAX_TRIM_TARGETS};

use super::analyzer::analyzer_executable;
use super::measure::Measured;
use crate::cli::{Args, CmVersion, LookChoice};
use crate::external;
use crate::look::record::{self, Record};
use crate::look::{self, Look, LookSource, SceneInput, ShotPlan};
use crate::metadata::HdrFormat;
use crate::progress;
use crate::verify::LookExpectation;

/// What the analyzer's `--help` names when its L1 sidecar records light levels (sidecar v9). A
/// capability, not a version. `hdr_analyzer_mvp/src/cli.rs` prints it.
const ANALYZER_LUMINANCE_CAPABILITY: &str = "l1-sidecar-luminance";

/// The look a file gets.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct LookSetting {
    /// `None`: no look, because of `--look off`, the default under `--cm-version v29` or
    /// `--legacy-madvr-l1`, or an input the look does not apply to.
    pub(super) look: Option<Look>,
    /// `--look` named a look (not `off`).
    pub(super) explicit: bool,
    /// The input is one the look applies to ([`in_scope`]).
    pub(super) in_scope: bool,
}

impl LookSetting {
    /// Whether this run needs the measurements' light levels (sidecar v9).
    pub(super) fn needs_light(&self) -> bool {
        self.look.as_ref().is_some_and(Look::needs_light)
    }

    /// The resume fingerprint's token: ` look=<name>`, none without a look.
    pub(super) fn resume_token(&self) -> Option<String> {
        self.look
            .as_ref()
            .map(|look| format!(" look={}", look.name()))
    }
}

/// Whether the analyzer `--help` names the sidecar v9 light levels; false when it cannot be run.
pub(super) fn analyzer_records_light() -> bool {
    external::analyzer_lists_option(&analyzer_executable(), ANALYZER_LUMINANCE_CAPABILITY)
}

/// Inputs whose Profile 8.1 RPU mkvdovi generates from measured shots: HDR10, and HDR10+ (the
/// hybrid, or HDR10 analysis of a file without dynamic metadata). Keyed on the detected type: a
/// Dolby Vision input rebuilt under `--mdfix` ends as HDR10 with measurements, but is not one.
/// An HDR10+ input whose L1 stays on the HDR10+ metadata gets no look at configuration time.
pub(super) fn in_scope(hdr_type: HdrFormat) -> bool {
    matches!(
        hdr_type,
        HdrFormat::Hdr10Unsupported | HdrFormat::Hdr10WithMeasurements | HdrFormat::Hdr10Plus
    )
}

/// The look of a file of `hdr_type`, or the refusal of a look file that cannot be used or an
/// explicit look the analyzer cannot measure for. Settled before the fingerprint, which carries its token, and before any temp
/// work. The scope is checked before the analyzer is probed and before a look file is read.
/// `analyzer_capable` runs only for a look that needs light levels.
pub(super) fn settle(
    args: &Args,
    hdr_type: HdrFormat,
    analyzer_capable: impl FnOnce() -> bool,
) -> Result<LookSetting, String> {
    let explicit = args
        .look
        .as_ref()
        .is_some_and(|look| *look != LookChoice::Off);
    let scope = in_scope(hdr_type);
    let none = LookSetting {
        look: None,
        explicit,
        in_scope: scope,
    };
    if args.look == Some(LookChoice::Off) {
        return Ok(none);
    }
    if !scope {
        if explicit {
            progress::print_info(
                "--look applies to HDR10 and HDR10+ inputs, whose Profile 8.1 RPU mkvdovi generates from measurements; this input gets no look.",
            );
        }
        return Ok(none);
    }
    // `Args::flag_conflict` refused an explicit look with either flag before any file.
    if args.look.is_none() {
        if let Some(reason) = default_off_reason(args) {
            progress::print_info(&format!("No look: {reason}."));
            return Ok(none);
        }
    }
    let mut look = match &args.look {
        Some(LookChoice::L3) => Look::L3,
        Some(LookChoice::File(path)) => match look::file::load(path) {
            Ok(loaded) => Look::Graded {
                params: loaded.params,
                source: LookSource::File {
                    sha256: loaded.sha256,
                },
            },
            // Never a fallback: a conversion deletes its source, so the look could not be made
            // again from the output (docs/LOOK.md, WS4.10).
            Err(reason) => {
                return Err(format!(
                    "The look file '{}' {reason}. Nothing was converted: fix the file, run the look advisor again, or pass --look auto.",
                    path.display()
                ));
            }
        },
        _ => Look::auto(),
    };
    if look.needs_light() && !analyzer_capable() {
        if explicit {
            return Err(format!(
                "--look {} needs an hdr_analyzer_mvp that records light levels, and this analyzer's --help does not name {ANALYZER_LUMINANCE_CAPABILITY}; update it, or convert with --look l3 or --look off.",
                args.look.as_ref().map_or("auto", choice_name)
            ));
        }
        progress::print_warn(&format!(
            "This hdr_analyzer_mvp records no light levels (its --help does not name {ANALYZER_LUMINANCE_CAPABILITY}), so the default look uses l3: L3 only, no L8 or L2 trims. Update the analyzer for the full look."
        ));
        look = Look::L3;
    }
    if let Look::Graded { .. } = look {
        if let Some(refusal) = l2_target_refusal(args) {
            if explicit {
                return Err(refusal);
            }
            progress::print_warn(&format!(
                "{refusal} The default look uses l3: L3 only, no L8 or L2 trims."
            ));
            look = Look::L3;
        }
    }
    Ok(LookSetting {
        look: Some(look),
        explicit,
        in_scope: scope,
    })
}

/// How `--look` names an explicit choice in messages.
fn choice_name(choice: &LookChoice) -> &'static str {
    match choice {
        LookChoice::Auto => "auto",
        LookChoice::L3 => "l3",
        LookChoice::Off => "off",
        LookChoice::File(_) => "<look file>",
    }
}

/// Why the default look is off for every file of this run: it writes CM v4.0 levels on the
/// measured L1 sidecar.
fn default_off_reason(args: &Args) -> Option<&'static str> {
    if args.cm_version == CmVersion::V29 {
        Some("the default look writes CM v4.0 levels, which a --cm-version v29 RPU does not carry")
    } else if args.legacy_madvr_l1 {
        Some("the default look needs the measured L1 sidecar, which --legacy-madvr-l1 replaces")
    } else {
        None
    }
}

/// A graded look adds L2 trims at 100 and 600 nits to the `--trim-targets`; an RPU carries at
/// most [`MAX_TRIM_TARGETS`] distinct L2 targets (counted by PQ code, as the builder counts
/// them). The refusal names both flags.
fn l2_target_refusal(args: &Args) -> Option<String> {
    // Validated in main before any file is processed.
    let targets = args.trim_targets_nits().unwrap_or_default();
    let mut codes: Vec<u16> = targets
        .iter()
        .map(|&nits| nits_to_pq_code(nits) as u16)
        .chain(look::graded_l2_codes())
        .collect();
    codes.sort_unstable();
    codes.dedup();
    (codes.len() > MAX_TRIM_TARGETS).then(|| {
        format!(
            "--trim-targets {} and the look's L2 trims at 100 and 600 nits give {} L2 targets, more than the {MAX_TRIM_TARGETS} an RPU carries; give fewer --trim-targets, or convert with --look l3 or --look off.",
            args.trim_targets,
            codes.len()
        )
    })
}

/// The look a file's RPU carries, for `--verify` and the record.
pub(super) struct AppliedLook {
    /// The `extra.json` shots with their planned trims.
    pub(super) shots: ExtraShots,
    pub(super) record: Record,
}

/// Plans the look over the settled `shots` (the `extra.json` shots of `measured`'s sidecar) and
/// writes each shot's trims into them. `None` for a file without a look, or one whose L1 is not
/// from measured shots (the HDR10+ metadata path), which it reports. `Err`: the
/// plan failed.
pub(super) fn apply(
    setting: &LookSetting,
    measured: &Measured,
    shots: Option<&mut ExtraShots>,
) -> Result<Option<AppliedLook>, String> {
    let Some(look) = &setting.look else {
        return Ok(None);
    };
    let (Some(sidecar), Some(shots)) = (measured.l1_sidecar.as_ref(), shots) else {
        progress::print_info(
            "No look: L1 comes from the HDR10+ metadata, not from measured shots.",
        );
        return Ok(None);
    };
    let inputs = SceneInput::from_sidecar(sidecar);
    let plans = look::plan(&inputs, look)
        .map_err(|reason| format!("The look cannot be planned: {reason}."))?;
    if plans.len() != shots.shots.len() {
        return Err(format!(
            "The look cannot be planned: {} shots for {} scenes.",
            shots.shots.len(),
            plans.len()
        ));
    }
    for (shot, plan) in shots.shots.iter_mut().zip(&plans) {
        shot.trims = plan.trims.clone();
    }
    report(look, &plans);
    Ok(Some(AppliedLook {
        record: Record::new(look, shots, &plans, &inputs, sidecar),
        shots: shots.clone(),
    }))
}

/// `$MKVDOVI_RECORD_DIR` when it is set and not empty.
fn record_dir() -> Option<PathBuf> {
    std::env::var_os(record::RECORD_DIR_ENV)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// The files [`write_record`] writes for `output_file`: the record and the temporary file it is
/// staged in.
pub(super) fn record_paths(output_file: &Path) -> [PathBuf; 2] {
    let path = record::path_for(output_file, record_dir().as_deref());
    let staged = record::staged_path(&path);
    [path, staged]
}

/// Writes the record of an applied look after a successful conversion (docs/LOOK.md):
/// `<output stem>.look.json` beside the output, or into `$MKVDOVI_RECORD_DIR`, created when
/// missing. A failure only warns: the conversion is complete. `mkvdovi manifest` writes it beside
/// the manifest.
pub(super) fn write_record(output_file: &Path, applied: &AppliedLook) {
    let dir = record_dir();
    let path = record::path_for(output_file, dir.as_deref());
    let written = dir
        .as_deref()
        .map_or(Ok(()), |dir| {
            std::fs::create_dir_all(dir).map_err(|error| error.to_string())
        })
        .and_then(|()| record::write(&applied.record, &path));
    match written {
        Ok(()) => progress::print_info(&format!("Look record: {}", path.display())),
        Err(error) => progress::print_warn(&format!(
            "The look record could not be written to '{}' ({error}); the conversion itself is complete.",
            path.display()
        )),
    }
}

/// What `--verify` checks of the look: the planned trims when one was applied; no look on a CM
/// v4.0 RPU built from the measured shots of an HDR10 or HDR10+ input without one (`--look
/// off`); nothing for every other RPU (CM v2.9, HLG, Dolby Vision, L1 from HDR10+ metadata).
pub(super) fn expectation<'a>(
    setting: &LookSetting,
    applied: Option<&'a AppliedLook>,
    measured: &Measured,
    cm_version: CmVersion,
) -> LookExpectation<'a> {
    match applied {
        Some(applied) => LookExpectation::Planned(&applied.shots),
        None if setting.in_scope
            && cm_version == CmVersion::V40
            && measured.l1_sidecar.is_some()
            && measured.hdr_type != HdrFormat::Hdr10Plus =>
        {
            LookExpectation::Off
        }
        None => LookExpectation::NotApplicable,
    }
}

/// The info lines of an applied look: what it writes, and the shots whose L3 reached its limit.
fn report(look: &Look, plans: &[ShotPlan]) {
    let shots = plans.len();
    let l3 = format!(
        "an L3 on each of the {shots} shots carries the measured L1 past the generator's limits, with the average raised to max(avg, {} + {} × avg)",
        look::AVG_OFFSET,
        look::AVG_SLOPE
    );
    match look {
        Look::L3 => progress::print_info(&format!("Look l3: {l3}.")),
        Look::Graded { .. } => {
            let count = |weight: f64| {
                plans
                    .iter()
                    .filter(|plan| plan.dark_weight == Some(weight))
                    .count()
            };
            let (dark, bright) = (count(1.0), count(0.0));
            progress::print_info(&format!(
                "Look {}: {l3}; L8 and L2 trims at 100 and 600 nits, dark weight 1 in {dark} shots, 0 in {bright}, between in {}.",
                look.name(),
                shots - dark - bright
            ));
        }
    }
    let limited = plans.iter().filter(|plan| plan.l3_limited).count();
    if limited > 0 {
        progress::print_warn(&format!(
            "The L3 offsets of {limited} shot(s) reach their limit (-2048..2047); those shots carry the nearest value."
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use clap::Parser;

    use super::*;
    use crate::metadata;

    const ALL_FORMATS: [HdrFormat; 8] = [
        HdrFormat::Hdr10Unsupported,
        HdrFormat::Hdr10WithMeasurements,
        HdrFormat::Hdr10Plus,
        HdrFormat::Hlg,
        HdrFormat::DolbyVisionMel,
        HdrFormat::DolbyVisionFel,
        HdrFormat::DolbyVisionP8,
        HdrFormat::Unsupported,
    ];

    fn args(flags: &[&str]) -> Args {
        Args::try_parse_from(["mkvdovi"].iter().chain(flags)).expect("flags must parse")
    }

    /// `settle` with an analyzer that is `capable`; the result and whether it was probed.
    fn settled(
        flags: &[&str],
        hdr_type: HdrFormat,
        capable: bool,
    ) -> (Result<LookSetting, String>, bool) {
        let probed = Cell::new(false);
        let result = settle(&args(flags), hdr_type, || {
            probed.set(true);
            capable
        });
        (result, probed.get())
    }

    fn look_of(flags: &[&str], hdr_type: HdrFormat, capable: bool) -> Option<Look> {
        settled(flags, hdr_type, capable).0.unwrap().look
    }

    #[test]
    fn the_look_applies_to_hdr10_and_hdr10plus_inputs_only() {
        for format in ALL_FORMATS {
            let scope = matches!(
                format,
                HdrFormat::Hdr10Unsupported
                    | HdrFormat::Hdr10WithMeasurements
                    | HdrFormat::Hdr10Plus
            );
            assert_eq!(in_scope(format), scope, "{format:?}");
            for flags in [
                &[][..],
                &["--look", "auto"],
                &["--look", "l3"],
                &["--mdfix"],
            ] {
                let (result, probed) = settled(flags, format, true);
                let setting = result.unwrap();
                assert_eq!(setting.look.is_some(), scope, "{format:?} {flags:?}");
                assert_eq!(setting.in_scope, scope, "{format:?}");
                // Out of scope: no probe and no look file read.
                assert!(scope || !probed, "{format:?} {flags:?}");
            }
        }
        // An out-of-scope input never reads the look file, so a missing one is no refusal.
        let setting = settled(&["--look", "/nonexistent/look.json"], HdrFormat::Hlg, true).0;
        assert_eq!(setting.unwrap().look, None);
    }

    #[test]
    fn the_default_and_explicit_auto_are_the_built_in_look() {
        for flags in [&[][..], &["--look", "auto"]] {
            let setting = settled(flags, HdrFormat::Hdr10Unsupported, true).0.unwrap();
            assert_eq!(setting.look, Some(Look::auto()), "{flags:?}");
            assert_eq!(setting.explicit, !flags.is_empty());
            assert!(setting.needs_light());
            assert_eq!(setting.resume_token().as_deref(), Some(" look=auto"));
        }
        let l3 = settled(&["--look", "l3"], HdrFormat::Hdr10Plus, true);
        assert!(
            !l3.1,
            "l3 needs no light levels, so the analyzer is not probed"
        );
        let l3 = l3.0.unwrap();
        assert_eq!(l3.look, Some(Look::L3));
        assert!(!l3.needs_light());
        assert_eq!(l3.resume_token().as_deref(), Some(" look=l3"));
    }

    #[test]
    fn off_has_no_look_and_no_token() {
        let (setting, probed) = settled(&["--look", "off"], HdrFormat::Hdr10Unsupported, true);
        let setting = setting.unwrap();
        assert_eq!(
            (setting.look.clone(), setting.explicit, probed),
            (None, false, false)
        );
        assert_eq!(setting.resume_token(), None);
        assert!(!setting.needs_light());
    }

    #[test]
    fn the_default_is_off_under_cm_v29_and_legacy_madvr_l1() {
        for flags in [&["--cm-version", "v29"][..], &["--legacy-madvr-l1"]] {
            let (setting, probed) = settled(flags, HdrFormat::Hdr10Unsupported, true);
            let setting = setting.unwrap();
            assert_eq!(setting.look, None, "{flags:?}");
            assert_eq!(setting.resume_token(), None, "{flags:?}");
            assert!(!probed, "{flags:?}");
        }
        assert_eq!(
            default_off_reason(&args(&["--cm-version", "v29"])),
            Some("the default look writes CM v4.0 levels, which a --cm-version v29 RPU does not carry")
        );
        assert_eq!(default_off_reason(&args(&[])), None);
    }

    #[test]
    fn an_analyzer_without_light_levels_turns_the_default_into_l3_and_refuses_an_explicit_look() {
        assert_eq!(
            look_of(&[], HdrFormat::Hdr10Unsupported, false),
            Some(Look::L3)
        );
        let token = settled(&[], HdrFormat::Hdr10Unsupported, false).0.unwrap();
        assert_eq!(token.resume_token().as_deref(), Some(" look=l3"));
        assert!(!token.needs_light());

        let refusal = settled(&["--look", "auto"], HdrFormat::Hdr10Unsupported, false)
            .0
            .unwrap_err();
        assert!(
            refusal.contains("--look auto") && refusal.contains("l1-sidecar-luminance"),
            "{refusal}"
        );
        // Not the hybrid's refusal, which tests/hdr10plus_hybrid.rs looks for.
        assert!(
            !refusal.contains("rebuild or update hdr_analyzer_mvp"),
            "{refusal}"
        );

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("look.json");
        std::fs::write(&file, AUTO_FILE).unwrap();
        let file_flag = ["--look", file.to_str().unwrap()];
        let refusal = settled(&file_flag, HdrFormat::Hdr10Plus, false)
            .0
            .unwrap_err();
        assert!(refusal.contains("--look <look file>"), "{refusal}");
        // An l3 look runs with any analyzer.
        assert_eq!(
            look_of(&["--look", "l3"], HdrFormat::Hdr10Unsupported, false),
            Some(Look::L3)
        );
    }

    const AUTO_FILE: &str = r#"{"version": 1,
      "dark_weight": {"full_at_nits": 6, "none_at_nits": 30},
      "target_100": {"gamma": {"bright": 0.10, "dark": 0.18}, "saturation": {"bright": 0.06, "dark": 0.06}},
      "target_600": {"gamma": {"bright": 0.0, "dark": 0.10}, "saturation": {"bright": 0.06, "dark": 0.08}}}"#;

    #[test]
    fn a_look_file_gives_its_controls_and_a_token_from_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("look.json");
        std::fs::write(&path, AUTO_FILE).unwrap();
        let setting = settled(
            &["--look", path.to_str().unwrap()],
            HdrFormat::Hdr10Unsupported,
            true,
        )
        .0
        .unwrap();
        let Some(Look::Graded {
            params,
            source: LookSource::File { sha256 },
        }) = &setting.look
        else {
            panic!("a graded look from the file: {setting:?}");
        };
        assert_eq!(params.target_600.saturation.dark, 0.08);
        assert_eq!(sha256.len(), 12);
        assert_eq!(setting.resume_token(), Some(format!(" look=file:{sha256}")));
        // Other bytes, another token.
        std::fs::write(&path, AUTO_FILE.replace("0.08", "0.04")).unwrap();
        let other = settled(
            &["--look", path.to_str().unwrap()],
            HdrFormat::Hdr10Unsupported,
            true,
        )
        .0
        .unwrap();
        assert_ne!(other.resume_token(), setting.resume_token());
    }

    #[test]
    fn an_unusable_look_file_is_refused_before_the_analyzer_is_probed() {
        let dir = tempfile::tempdir().unwrap();
        let invalid = dir.path().join("invalid.json");
        std::fs::write(
            &invalid,
            AUTO_FILE.replace("\"version\": 1", "\"version\": 2"),
        )
        .unwrap();
        let missing = dir.path().join("missing.json");
        for (path, reason) in [
            (invalid, "has version 2, and this mkvdovi reads version 1"),
            (missing, "cannot be read ("),
        ] {
            let flags = ["--look", path.to_str().unwrap()];
            let (result, probed) = settled(&flags, HdrFormat::Hdr10Unsupported, true);
            let refusal = result.unwrap_err();
            let expected = format!("The look file '{}' {reason}", path.display());
            assert!(refusal.starts_with(&expected), "{refusal}");
            assert!(!probed, "{path:?}");
        }
    }

    #[test]
    fn the_fingerprint_carries_the_settled_look() {
        let fingerprint = |flags: &[&str], hdr_type: HdrFormat, capable: bool| {
            let args = args(flags);
            let setting = settle(&args, hdr_type, || capable).unwrap();
            super::super::resume_settings(&args, None, false, setting.resume_token().as_deref())
        };
        let earlier = super::super::resume_settings(&args(&[]), None, false, None);
        assert!(!earlier.contains("look"), "{earlier}");
        for (flags, hdr_type, capable, token) in [
            (&[][..], HdrFormat::Hdr10Unsupported, true, " look=auto"),
            (
                &["--look", "auto"],
                HdrFormat::Hdr10Plus,
                true,
                " look=auto",
            ),
            (&[], HdrFormat::Hdr10Plus, false, " look=l3"),
            (
                &["--look", "l3"],
                HdrFormat::Hdr10WithMeasurements,
                true,
                " look=l3",
            ),
            // Off, and inputs without a look, keep the earlier fingerprint.
            (&["--look", "off"], HdrFormat::Hdr10Unsupported, true, ""),
            (&[], HdrFormat::Hlg, true, ""),
            (&["--look", "auto"], HdrFormat::DolbyVisionP8, true, ""),
            (
                &["--cm-version", "v29"],
                HdrFormat::Hdr10Unsupported,
                true,
                " cm=V29",
            ),
        ] {
            let expected = if token == " cm=V29" {
                earlier.replace(" cm=V40", " cm=V29")
            } else {
                format!("{earlier}{token}")
            };
            assert_eq!(
                fingerprint(flags, hdr_type, capable),
                expected,
                "{flags:?} {hdr_type:?}"
            );
        }
    }

    /// A PQ sidecar v9 of two scenes over four measured frames after `leading` undecodable
    /// pictures, with these frame light levels.
    fn sidecar_v9(leading: u64, light: [f64; 4]) -> metadata::L1Sidecar {
        let scene = |start, end, (min, avg, max)| metadata::L1SidecarScene {
            start,
            end,
            min_pq_12bit: min,
            avg_luma_pq_12bit: avg,
            avg_max_rgb_pq_12bit: avg,
            max_pq_12bit: max,
            mean_luminance_nits: Some((light[start as usize] + light[end as usize]) / 2.0),
        };
        metadata::L1Sidecar {
            version: 9,
            scenes: vec![scene(0, 1, (1, 520, 2400)), scene(2, 3, (30, 1500, 3000))],
            source: Some(metadata::L1SidecarSource {
                file_name: "clip.mkv".into(),
                size_bytes: 1,
                width: 1920,
                height: 1080,
                transfer_function: None,
                stream_frames: Some(4 + leading),
                leading_skipped_frames: Some(leading),
            }),
            frames: Some(metadata::L1SidecarFrames {
                min_pq_12bit: vec![1, 1, 30, 30],
                avg_max_rgb_pq_12bit: vec![520; 4],
                max_pq_12bit: vec![2400, 2400, 3000, 3000],
                luminance_nits: light.to_vec(),
            }),
            ..Default::default()
        }
    }

    fn measured_with(sidecar: metadata::L1Sidecar) -> Measured {
        Measured {
            hdr_type: HdrFormat::Hdr10WithMeasurements,
            measurements_file: None,
            hdr10plus_json: None,
            bl_source_file: "clip.mkv".into(),
            l1_sidecar: Some(sidecar),
            hdr10plus_mode: super::super::measure::Hdr10PlusMode::Metadata,
            needs_light: true,
        }
    }

    fn with_look(look: Look) -> LookSetting {
        LookSetting {
            look: Some(look),
            explicit: false,
            in_scope: true,
        }
    }

    #[test]
    fn the_planned_trims_go_into_the_shots_in_stream_frames() {
        // Two leading pictures: stream frames 0-3 and 4-5. The light levels are measured frames:
        // the middle frames are 0 (5 nits) and 2 (200 nits), and both shots take their
        // geometric mean, sqrt(1000) = 31.6 nits, above 30: dark weight 0.
        let measured = measured_with(sidecar_v9(2, [5.0, 6.0, 200.0, 300.0]));
        let mut shots = metadata::sidecar_shots(measured.l1_sidecar.as_ref().unwrap());
        apply(&with_look(Look::auto()), &measured, Some(&mut shots)).unwrap();
        assert_eq!(
            shots
                .shots
                .iter()
                .map(|shot| (shot.start, shot.duration))
                .collect::<Vec<_>>(),
            [(0, 4), (4, 2)]
        );
        // docs/LOOK.md at weight 0: the 100-nit target's gamma +0.10 (power 1853) and saturation
        // +0.06 (2171); the 600-nit target's gamma 0 (2048) and saturation +0.06.
        let first = &shots.shots[0].trims;
        let codes: Vec<_> = first
            .l8
            .iter()
            .map(|t| (t.target_display_index, t.trim_power, t.trim_saturation_gain))
            .collect();
        assert_eq!(codes, [(1, 1853, 2171), (27, 2048, 2171)]);
        let l2: Vec<_> = first
            .l2
            .iter()
            .map(|t| (t.target_max_pq, t.trim_saturation_gain))
            .collect();
        assert_eq!(l2, [(2081, 2171), (2851, 2171)]);
        // L3: measured 1/520/2400, written 1/819/2400; the average target is
        // round(595 + 0.51 × 520) = 860, so +41.
        let l3 = first.l3.unwrap();
        assert_eq!(
            (l3.min_pq_offset, l3.avg_pq_offset, l3.max_pq_offset),
            (2048, 2048 + 41, 2048)
        );
        // Second shot: measured 30/1500/3000, written 12/1500/3000; 1500 is above the
        // crossing, so only the minimum moves: +18.
        let l3 = shots.shots[1].trims.l3.unwrap();
        assert_eq!(
            (l3.min_pq_offset, l3.avg_pq_offset, l3.max_pq_offset),
            (2048 + 18, 2048, 2048)
        );
    }

    #[test]
    fn extra_json_without_a_look_keeps_the_earlier_bytes_and_a_look_adds_its_blocks() {
        let dir = tempfile::tempdir().unwrap();
        let measured = measured_with(sidecar_v9(0, [5.0, 6.0, 200.0, 300.0]));
        let sidecar = measured.l1_sidecar.as_ref().unwrap();
        let static_meta = std::collections::HashMap::from([
            ("min_dml".to_string(), 0.005),
            ("max_dml".to_string(), 1000.0),
            ("max_cll".to_string(), 1000.0),
            ("max_fall".to_string(), 400.0),
        ]);
        let cm = metadata::CmV40Config {
            source_primary_index: 0,
            content_type: 1,
            reference_mode: false,
        };
        let targets = [100, 600, 1000];
        let earlier = dir.path().join("earlier.json");
        metadata::generate_extra_json(
            &earlier,
            "8.1",
            &static_meta,
            &targets,
            Some(&cm),
            None,
            Some(sidecar),
        )
        .unwrap();
        let params =
            metadata::rpu_params("8.1", &static_meta, &targets, Some(&cm), None, true).unwrap();
        let write = |setting: &LookSetting| {
            let mut shots = metadata::sidecar_shots(sidecar);
            apply(setting, &measured, Some(&mut shots)).unwrap();
            let path = dir.path().join("extra.json");
            metadata::write_extra_json(&path, &params, Some(&shots)).unwrap();
            std::fs::read(&path).unwrap()
        };
        // Off, and an input without a look: the bytes earlier versions wrote.
        let earlier = std::fs::read(&earlier).unwrap();
        assert_eq!(write(&LookSetting::default()), earlier);
        // auto: each shot carries its L3, two L8 and two L2 after its L1.
        let graded: serde_json::Value =
            serde_json::from_slice(&write(&with_look(Look::auto()))).unwrap();
        for shot in graded["shots"].as_array().unwrap() {
            let levels: Vec<&str> = shot["metadata_blocks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|block| block.as_object().unwrap().keys().next().unwrap().as_str())
                .collect();
            assert_eq!(
                levels,
                ["Level1", "Level2", "Level2", "Level3", "Level8", "Level8"]
            );
        }
        // l3: the L3 alone.
        let l3: serde_json::Value = serde_json::from_slice(&write(&with_look(Look::L3))).unwrap();
        for shot in l3["shots"].as_array().unwrap() {
            assert_eq!(
                shot["metadata_blocks"].as_array().unwrap().len(),
                2,
                "{shot}"
            );
            assert!(shot["metadata_blocks"][1].get("Level3").is_some(), "{shot}");
        }
    }

    #[test]
    fn verify_checks_the_plan_or_no_look_on_measured_cm_v40_rpus_only() {
        let measured = measured_with(sidecar_v9(0, [5.0, 6.0, 200.0, 300.0]));
        let mut shots = metadata::sidecar_shots(measured.l1_sidecar.as_ref().unwrap());
        let setting = with_look(Look::L3);
        let applied = apply(&setting, &measured, Some(&mut shots)).unwrap();
        let applied = applied.expect("a look on measured shots");
        assert!(matches!(
            expectation(&setting, Some(&applied), &measured, CmVersion::V40),
            LookExpectation::Planned(planned) if *planned == shots
        ));
        // No look on an HDR10 or HDR10+ input: none may be written.
        let off = LookSetting {
            in_scope: true,
            ..LookSetting::default()
        };
        let check = |setting: &LookSetting, measured: &Measured, cm| match expectation(
            setting, None, measured, cm,
        ) {
            LookExpectation::NotApplicable => "not applicable",
            LookExpectation::Off => "off",
            LookExpectation::Planned(_) => "planned",
        };
        assert_eq!(check(&off, &measured, CmVersion::V40), "off");
        assert_eq!(check(&off, &measured, CmVersion::V29), "not applicable");
        // HLG and Dolby Vision inputs, and L1 from the HDR10+ metadata, are not checked.
        assert_eq!(
            check(&LookSetting::default(), &measured, CmVersion::V40),
            "not applicable"
        );
        let mut metadata_path = measured_with(sidecar_v9(0, [5.0; 4]));
        metadata_path.l1_sidecar = None;
        metadata_path.hdr_type = HdrFormat::Hdr10Plus;
        assert_eq!(
            check(&off, &metadata_path, CmVersion::V40),
            "not applicable"
        );
        // An explicit look on that path writes none and gets none checked.
        let explicit = LookSetting {
            explicit: true,
            ..with_look(Look::auto())
        };
        let mut shots = None;
        assert!(apply(&explicit, &metadata_path, shots.as_mut())
            .unwrap()
            .is_none());
        assert_eq!(
            check(&explicit, &metadata_path, CmVersion::V40),
            "not applicable"
        );
    }

    #[test]
    fn a_graded_look_refuses_more_than_eight_l2_targets_with_the_trim_targets() {
        // 100 and 600 are among the user's targets: 8 distinct codes in all.
        let eight = [
            "--trim-targets",
            "100,200,300,400,500,600,700,800",
            "--look",
            "auto",
        ];
        assert!(settled(&eight, HdrFormat::Hdr10Unsupported, true).0.is_ok());
        // Seven others plus the look's two: 9.
        let nine = ["--trim-targets", "200,300,400,500,700,800,900"];
        let explicit_nine = [nine[0], nine[1], "--look", "auto"];
        let refusal = settled(&explicit_nine, HdrFormat::Hdr10Unsupported, true)
            .0
            .unwrap_err();
        assert!(
            refusal.contains("--trim-targets 200,300,400,500,700,800,900")
                && refusal.contains("9 L2 targets")
                && refusal.contains("--look l3"),
            "{refusal}"
        );
        // l3 and off write no L2.
        for look in ["l3", "off"] {
            let flags = [nine[0], nine[1], "--look", look];
            assert!(
                settled(&flags, HdrFormat::Hdr10Unsupported, true).0.is_ok(),
                "{look}"
            );
        }
        // The default that fell back to l3 writes none either.
        assert_eq!(
            look_of(&nine, HdrFormat::Hdr10Unsupported, false),
            Some(Look::L3)
        );
        // With a capable analyzer the default degrades to l3 instead of refusing the file, as it
        // does for an analyzer without light levels; only an explicit look refuses.
        assert_eq!(
            look_of(&nine, HdrFormat::Hdr10Unsupported, true),
            Some(Look::L3)
        );
        assert_eq!(
            look_of(&eight[..2], HdrFormat::Hdr10Unsupported, true),
            Some(Look::auto())
        );
        // Targets with one PQ code count once, as the builder counts them.
        assert!(settled(
            &["--trim-targets", "10000,10001,10002,200,300,400,500"],
            HdrFormat::Hdr10Unsupported,
            true
        )
        .0
        .is_ok());
    }
}
