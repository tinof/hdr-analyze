//! `mkvdovi manifest`: the playback manifest of an HDR10 or HLG MKV (ROADMAP P15.3,
//! `docs/PLAYBACK_MANIFEST.md`). It measures the input with the AU table (or reuses a pair the
//! analyzer wrote for this file), settles the RPU parameters and the look with the conversion's
//! own phases (ROADMAP WS4.8), and writes `<stem>.dvmanifest.json`. With `--rpu` it takes the
//! shots and parameters from an imported `RPU.bin` instead (`import`, P15.4), without a look. A
//! labelled Dolby Vision Profile 8.1 or Profile 7 file with CM v2.9 RPUs gets the manifest of its
//! HDR10 base layer, look included (`dolby_vision`, WS4.9). It never creates a temp directory,
//! muxes, converts or deletes: the only files it writes are the measurements, the analyzer log,
//! the manifest and the look's record, none of which may be the input.

mod au_table;
mod build;
mod dolby_vision;
mod identity;
mod import;
#[cfg(test)]
mod tests;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use dovi84_composer::Composer;
use dovi_rpu_builder::manifest::PlaybackManifest;

pub(super) use self::au_table::au_table_path;
use self::au_table::{Pair, AU_TABLE_CAPABILITY};
use self::identity::{is_matroska, is_same_file, FileIdentity};
use super::analyzer::{
    analysis_sampling, analyzer_executable, measurements_path_in, print_sidecar_advisories,
    report_reused_sidecar, resolve_auto_settings, run_hdr_analyzer_at,
};
use super::config::settle_configuration;
use super::look::{self, LookSetting};
use super::measure::{fresh_analysis_args, Hdr10PlusMode, Measured};
use super::measure_policy;
use crate::cli::{Args, HwAccel, ManifestArgs};
use crate::external;
use crate::metadata::{self, HdrFormat, L1Sidecar};
use crate::progress;

/// Where one manifest run reads and writes.
#[derive(Debug)]
pub(super) struct Paths {
    pub(super) work_dir: PathBuf,
    pub(super) measurements: PathBuf,
    pub(super) sidecar: PathBuf,
    pub(super) au_table: PathBuf,
    /// The analyzer's temp files for the sidecar and the AU table.
    sidecar_tmp: PathBuf,
    au_table_tmp: PathBuf,
    pub(super) log: PathBuf,
    pub(super) out: PathBuf,
    pub(super) out_tmp: PathBuf,
    /// The look's record and its temp file, when the manifest carries a look
    /// ([`with_record`](Self::with_record)).
    pub(super) record: Option<[PathBuf; 2]>,
}

impl Paths {
    pub(super) fn new(input_file: &str, work_dir: Option<&Path>, out: Option<&Path>) -> Self {
        let input = Path::new(input_file);
        let work_dir = work_dir.map_or_else(
            || match input.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
                _ => PathBuf::from("."),
            },
            Path::to_path_buf,
        );
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        let measurements = measurements_path_in(&work_dir, input_file);
        let out = out.map_or_else(
            || work_dir.join(format!("{stem}.dvmanifest.json")),
            Path::to_path_buf,
        );
        let out_tmp = with_tmp_suffix(&out);
        let sidecar = metadata::l1_sidecar_path(&measurements);
        let au_table = au_table_path(&measurements);
        Self {
            sidecar_tmp: with_tmp_suffix(&sidecar),
            au_table_tmp: with_tmp_suffix(&au_table),
            sidecar,
            au_table,
            log: work_dir.join(format!("{stem}.manifest-analyzer.log")),
            measurements,
            out,
            out_tmp,
            work_dir,
            record: None,
        }
    }

    /// The paths with the look's record and its temp file (`pipeline::look::record_paths` of
    /// the manifest), which a manifest with a look writes after the manifest.
    pub(super) fn with_record(mut self, record: [PathBuf; 2]) -> Self {
        self.record = Some(record);
        self
    }

    /// Every path this run writes. The analyzer also writes the sidecar and the AU table, each
    /// through a `.tmp` file it creates with truncation (`hdr_analyzer_mvp` `l1_sidecar.rs`,
    /// `au_table.rs`).
    fn written(&self) -> Vec<&Path> {
        let mut written: Vec<&Path> = vec![
            &self.measurements,
            &self.sidecar,
            &self.sidecar_tmp,
            &self.au_table,
            &self.au_table_tmp,
            &self.log,
            &self.out,
            &self.out_tmp,
        ];
        written.extend(self.record.iter().flatten().map(PathBuf::as_path));
        written
    }

    /// The paths of an `RPU.bin` import: the AU table is `<stem>.rpu-import.au.json` (the
    /// analyzer's `-o` is `<stem>.rpu-import`, which `--au-table-only` never writes), so a
    /// measured pair's `.au.json` in the same directory is never replaced.
    pub(super) fn for_rpu_import(
        input_file: &str,
        work_dir: Option<&Path>,
        out: Option<&Path>,
    ) -> Self {
        let mut paths = Self::new(input_file, work_dir, out);
        let stem = Path::new(input_file)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        paths.measurements = paths.work_dir.join(format!("{stem}.rpu-import"));
        paths.sidecar = metadata::l1_sidecar_path(&paths.measurements);
        paths.sidecar_tmp = with_tmp_suffix(&paths.sidecar);
        paths.au_table = au_table_path(&paths.measurements);
        paths.au_table_tmp = with_tmp_suffix(&paths.au_table);
        paths
    }

    /// The first written path that is `file` (the input, or an imported `RPU.bin`) under any
    /// name.
    pub(super) fn aliasing(&self, file: &Path) -> Option<&Path> {
        self.written()
            .into_iter()
            .find(|path| is_same_file(path, file))
    }
}

/// `path` with `.tmp` appended, the temp name of a write through a rename.
fn with_tmp_suffix(path: &Path) -> PathBuf {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    PathBuf::from(temp)
}

/// How `mkvdovi manifest` ended; `main` turns it into the exit status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The manifest is written: exit status 0.
    Written,
    /// Refused, with the reason printed: exit status 1. Another run may succeed (a tool, the
    /// analyzer, a flag, a remux).
    Refused,
    /// Refused for what the file is, with one reason line printed last: exit status
    /// [`FINAL_REFUSAL_EXIT`]. Asking again for the same file gives the same answer (WS4.9).
    Final,
}

impl From<bool> for Outcome {
    fn from(written: bool) -> Self {
        if written {
            Self::Written
        } else {
            Self::Refused
        }
    }
}

/// The exit status of a final refusal: 65, `EX_DATAERR` of BSD's sysexits. The subtitles add-on's
/// worker reads it as a final answer; its GPU guard takes 3 and 75.
pub const FINAL_REFUSAL_EXIT: i32 = 65;

/// Runs `mkvdovi manifest`. Every outcome but [`Outcome::Written`] has printed its reason.
pub fn manifest_file(manifest_args: &ManifestArgs) -> Result<Outcome> {
    progress::set_verbose(manifest_args.verbose);
    progress::set_quiet(manifest_args.quiet);
    let mut args = manifest_args.conversion_args();
    // As `main` checks them for a conversion, before any file is touched.
    match args.trim_targets_nits() {
        Ok(trims) if !trims.is_empty() => {}
        Ok(_) => anyhow::bail!("--trim-targets cannot be empty"),
        Err(_) => anyhow::bail!("--trim-targets must be a comma-separated list of integers."),
    }
    // An explicit look under --cm-version v29, as `main` refuses it for a conversion.
    if let Some(conflict) = args.flag_conflict() {
        anyhow::bail!(conflict);
    }
    if let Some(missing) = missing_tool() {
        progress::print_error(&missing);
        return Ok(Outcome::Refused);
    }
    resolve_auto_settings(&mut args);
    if let Some(refusal) = measure_policy::gpu_refusal(&args) {
        progress::print_error(&refusal);
        return Ok(Outcome::Refused);
    }

    let input_file = manifest_args.input.as_str();
    let input = Path::new(input_file);
    let Admitted {
        hdr_type,
        hlg_composer,
        dolby_vision,
    } = match admit_input(input_file, &args, manifest_args.rpu.is_some())? {
        Ok(admitted) => admitted,
        Err(outcome) => return Ok(outcome),
    };
    let rpu_file = manifest_args.rpu.as_deref();
    // The conversion's look phase, before any file is written: an explicit look this analyzer
    // cannot measure for is refused here. HLG gets no look, and an import has none (clap refuses
    // `--look` with `--rpu`).
    let look = match rpu_file {
        Some(_) => LookSetting::default(),
        None => match look::settle(&args, hdr_type, look::analyzer_records_light) {
            Ok(look) => look,
            Err(refusal) => {
                progress::print_error(&refusal);
                return Ok(Outcome::Refused);
            }
        },
    };
    // The player adds only the look to a Dolby Vision file's own RPUs (WS4.9).
    if dolby_vision && look.look.is_none() {
        progress::print_error(&dolby_vision::no_look_refusal(&args, rpu_file.is_some()));
        return Ok(Outcome::Final);
    }
    let paths = match rpu_file {
        Some(_) => Paths::for_rpu_import(
            input_file,
            manifest_args.work_dir.as_deref(),
            manifest_args.out.as_deref(),
        ),
        None => Paths::new(
            input_file,
            manifest_args.work_dir.as_deref(),
            manifest_args.out.as_deref(),
        ),
    };
    let paths = if look.look.is_some() {
        let record = look::record_paths(&paths.out);
        paths.with_record(record)
    } else {
        paths
    };
    if let Some(alias) = paths.aliasing(input) {
        progress::print_error(&format!(
            "'{}' is the input file; choose another --out or --work-dir.",
            alias.display()
        ));
        return Ok(Outcome::Refused);
    }
    if let Some(rpu_file) = rpu_file {
        if !rpu_file.is_file() {
            progress::print_error(&format!("RPU file not found: {}", rpu_file.display()));
            return Ok(Outcome::Refused);
        }
        if is_same_file(rpu_file, input) {
            progress::print_error("The --rpu file is the input file.");
            return Ok(Outcome::Refused);
        }
        if let Some(alias) = paths.aliasing(rpu_file) {
            progress::print_error(&format!(
                "'{}' is the --rpu file, which this run would overwrite; choose another --out or --work-dir.",
                alias.display()
            ));
            return Ok(Outcome::Refused);
        }
    }
    fs::create_dir_all(&paths.work_dir).with_context(|| {
        format!(
            "cannot create the work directory {}",
            paths.work_dir.display()
        )
    })?;

    let identity =
        FileIdentity::of(input).with_context(|| format!("cannot read {}", input.display()))?;
    if let Some(rpu_file) = rpu_file {
        return import::manifest_from_rpu(import::Request {
            input_file,
            rpu_file,
            args: &args,
            hlg_composer,
            paths: &paths,
            identity,
        })
        .map(Outcome::from);
    }
    measured_manifest(Measure {
        input_file,
        args: &args,
        hdr_type,
        hlg_composer,
        look: &look,
        paths: &paths,
        identity,
    })
    .map(Outcome::from)
}

/// What [`measured_manifest`] works from: the admitted input and its settled look.
struct Measure<'a> {
    input_file: &'a str,
    args: &'a Args,
    hdr_type: HdrFormat,
    hlg_composer: Option<Composer>,
    look: &'a LookSetting,
    paths: &'a Paths,
    identity: FileIdentity,
}

/// The manifest of measured shots: the measurement pair, the conversion's configuration and look
/// phases on its shots, the manifest, and the look's record. `Ok(false)`: refused, printed.
fn measured_manifest(request: Measure<'_>) -> Result<bool> {
    let Measure {
        input_file,
        args,
        hdr_type,
        hlg_composer,
        look,
        paths,
        identity,
    } = request;
    let Some((mut measured, pair)) = acquire_pair(
        input_file,
        args,
        hdr_type,
        hlg_composer,
        look.needs_light(),
        paths,
        &identity,
    )?
    else {
        return Ok(false);
    };
    let Some(settled) =
        settle_configuration(input_file, args, hlg_composer, &mut measured, None, None)
    else {
        return Ok(false);
    };
    let sidecar = measured
        .l1_sidecar
        .as_ref()
        .context("the configuration settled without the measured L1 sidecar")?;
    if let Err(reason) = pair.check_sidecar(sidecar) {
        progress::print_error(&format!(
            "The measurements and the AU table do not describe the same stream: {reason}."
        ));
        return Ok(false);
    }
    // As `prepare_configuration` does for `extra.json`: the look phase on the sidecar's shots, so
    // the manifest carries the conversion's trims and falls back as the conversion does.
    let mut shots = metadata::sidecar_shots(sidecar);
    let applied = match look::apply(look, &measured, Some(&mut shots)) {
        Ok(applied) => applied,
        Err(refusal) => {
            progress::print_error(&refusal);
            return Ok(false);
        }
    };

    let trims = args.trim_targets_nits().unwrap_or_default();
    let manifest = build::manifest(&build::Inputs {
        file_name: Path::new(input_file)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        identity,
        pair: &pair,
        sidecar,
        settled: &settled,
        trim_targets: &trims,
        hlg_composer,
        shots,
        look: applied
            .as_ref()
            .and(look.look.as_ref())
            .map(crate::look::Look::name),
    })?;
    write_manifest(&manifest, paths)?;
    let class = manifest
        .coverage
        .first()
        .map_or("none", |range| quality_name(range.class));
    progress::print_info(&format!(
        "Manifest written: {} ({} shots over {} pictures, coverage {class}, look {}, lookup key {}).",
        paths.out.display(),
        manifest.shots.len(),
        manifest.aus.picture_count(),
        manifest.look.as_ref().map_or("off", |look| look.name.as_str()),
        manifest.source.lookup_key
    ));
    if let Some(mut applied) = applied {
        applied.record = applied.record.for_manifest();
        look::write_record(&paths.out, &applied);
    }
    Ok(true)
}

fn quality_name(class: dovi_rpu_builder::manifest::QualityClass) -> &'static str {
    match class {
        dovi_rpu_builder::manifest::QualityClass::Full => "full",
        dovi_rpu_builder::manifest::QualityClass::Approximate => "approximate",
    }
}

/// Why the tools a manifest needs are not all there. MediaInfo and `dovi_tool` take part in the
/// format detection: without them a Dolby Vision or HDR10+ input could pass as plain HDR10, and a
/// manifest for it would describe the wrong stream. `dovi_tool` also reads a Dolby Vision file's
/// RPUs for their CM version.
fn missing_tool() -> Option<String> {
    for tool in ["mediainfo", "dovi_tool"] {
        if external::find_tool(tool).is_none() {
            return Some(format!(
                "mkvdovi manifest needs '{tool}' in PATH to tell Dolby Vision and HDR10+ inputs from HDR10 and HLG."
            ));
        }
    }
    None
}

/// What [`admit_input`] admitted.
struct Admitted {
    /// The format the manifest measures: a Dolby Vision file's is its HDR10 base layer's.
    hdr_type: HdrFormat,
    /// The HLG composer, `None` for PQ.
    hlg_composer: Option<Composer>,
    /// A Dolby Vision file (`dolby_vision`, WS4.9), whose manifest must carry a look.
    dolby_vision: bool,
}

/// The checks before any analysis or file write: Matroska, a format the manifest covers, the
/// colour contracts the conversion applies, and an analyzer that writes the AU table. `Err`: the
/// refusal, printed.
fn admit_input(
    input_file: &str,
    args: &Args,
    rpu_import: bool,
) -> Result<Result<Admitted, Outcome>> {
    let input = Path::new(input_file);
    if !input.is_file() {
        progress::print_error(&format!("Input file not found: {input_file}"));
        return Ok(Err(Outcome::Refused));
    }
    if !is_matroska(input).with_context(|| format!("cannot read {input_file}"))? {
        progress::print_error(
            "The playback manifest covers Matroska input only (version 1); this file is not Matroska.",
        );
        return Ok(Err(Outcome::Refused));
    }
    let detected = metadata::check_hdr_format(input_file);
    let (hdr_type, dolby_vision) = match detected {
        HdrFormat::Hlg | HdrFormat::Hdr10Unsupported | HdrFormat::Hdr10WithMeasurements => {
            (detected, false)
        }
        other => match dolby_vision::admit(input_file, other) {
            // The base layer is HDR10, measured on the container as `--mdfix` measures it.
            dolby_vision::Verdict::Admitted => (HdrFormat::Hdr10WithMeasurements, true),
            dolby_vision::Verdict::Refused(outcome, reason) => {
                progress::print_error(&reason);
                return Ok(Err(outcome));
            }
            dolby_vision::Verdict::NotDolbyVision => {
                progress::print_error(&format!(
                    "The playback manifest covers HDR10, HLG and Dolby Vision Profile 8.1 and 7 input; this file is {}.{}",
                    other.name(),
                    refusal_hint(other)
                ));
                return Ok(Err(Outcome::Refused));
            }
        },
    };
    // Flags that leave a Dolby Vision file's manifest without a look are final whatever the
    // analyzer can do, so they are refused before its capabilities are asked.
    if dolby_vision && dolby_vision::flags_leave_no_look(args, rpu_import) {
        progress::print_error(&dolby_vision::no_look_refusal(args, rpu_import));
        return Ok(Err(Outcome::Final));
    }
    let hlg_composer = (hdr_type == HdrFormat::Hlg).then_some(args.hlg_composer);
    if hlg_composer.is_some() {
        match metadata::check_hlg_colour_contract(input_file) {
            Ok(warnings) => warnings
                .iter()
                .for_each(|warning| progress::print_warn(warning)),
            Err(refusal) => {
                progress::print_error(&refusal);
                return Ok(Err(Outcome::Refused));
            }
        }
    } else if let Err(refusal) = metadata::check_pq_range_contract(input_file) {
        progress::print_error(&refusal);
        return Ok(Err(Outcome::Refused));
    }
    if !external::analyzer_lists_option(&analyzer_executable(), AU_TABLE_CAPABILITY) {
        progress::print_error(&format!(
            "mkvdovi manifest needs an hdr_analyzer_mvp that writes the AU table ({AU_TABLE_CAPABILITY}), and this analyzer's --help does not name it; rebuild or update hdr_analyzer_mvp."
        ));
        return Ok(Err(Outcome::Refused));
    }
    Ok(Ok(Admitted {
        hdr_type,
        hlg_composer,
        dolby_vision,
    }))
}

fn refusal_hint(format: HdrFormat) -> &'static str {
    match format {
        HdrFormat::Hdr10Plus => " The player has its own HDR10+ path.",
        _ => "",
    }
}

/// A measurement pair for the input: the one in the work directory when it is valid for this
/// input and these settings, else a fresh analysis with the AU table. `needs_light`: the look
/// reads the light levels of sidecar v9, so an older pair is analyzed again. `None`: refused,
/// printed.
fn acquire_pair(
    input_file: &str,
    args: &Args,
    hdr_type: HdrFormat,
    hlg_composer: Option<Composer>,
    needs_light: bool,
    paths: &Paths,
    identity: &FileIdentity,
) -> Result<Option<(Measured, Pair)>> {
    let mut measured = Measured {
        hdr_type,
        measurements_file: Some(paths.measurements.clone()),
        hdr10plus_json: None,
        bl_source_file: PathBuf::from(input_file),
        l1_sidecar: None,
        hdr10plus_mode: Hdr10PlusMode::Metadata,
        needs_light,
    };
    if let Some((sidecar, pair)) =
        reusable_pair(input_file, args, hlg_composer, needs_light, paths, identity)
    {
        // `settle_configuration` loads a sidecar only when none is set.
        measured.l1_sidecar = Some(sidecar);
        return Ok(Some((measured, pair)));
    }

    let Some(mut extra_args) = fresh_analysis_args(args, hdr_type == HdrFormat::Hlg, hlg_composer)
    else {
        return Ok(None);
    };
    extra_args.push("--au-table".to_owned());
    progress::print_info(&format!(
        "Measuring {} with the AU table into {}...",
        input_file,
        paths.work_dir.display()
    ));
    let analyzed = run_hdr_analyzer_at(
        input_file,
        &paths.measurements,
        &paths.log,
        &extra_args,
        args,
    )?;
    if !analyzed || !paths.au_table.exists() {
        progress::print_error(&format!(
            "The analysis wrote no AU table (log: {}). Its messages above say why.",
            paths.log.display()
        ));
        return Ok(None);
    }
    let pair = match Pair::read(&paths.au_table, &paths.sidecar).and_then(|pair| {
        pair.check_source(Path::new(input_file), identity)
            .map(|()| pair)
    }) {
        Ok(pair) => pair,
        Err(reason) => {
            progress::print_error(&format!(
                "The analyzer's AU table cannot be used: {reason}."
            ));
            return Ok(None);
        }
    };
    Ok(Some((measured, pair)))
}

/// The work directory's pair, when every check passes: the sidecar is valid for this input and
/// composer, records light levels when the look needs them, and was sampled exactly as these
/// settings sample, and the AU table is bound to it and describes the input as it is now. Each
/// failure says why and leads to a fresh analysis.
fn reusable_pair(
    input_file: &str,
    args: &Args,
    hlg_composer: Option<Composer>,
    needs_light: bool,
    paths: &Paths,
    identity: &FileIdentity,
) -> Option<(L1Sidecar, Pair)> {
    if !(paths.measurements.exists() && paths.sidecar.exists() && paths.au_table.exists()) {
        if paths.measurements.exists() {
            // For example a conversion's measurements: they are measured again, with the table.
            progress::print_info(&format!(
                "'{}' has no AU table; analyzing again to write one (it replaces these measurements).",
                paths.measurements.display()
            ));
        }
        return None;
    }
    match checked_pair(input_file, args, hlg_composer, needs_light, paths, identity) {
        Ok((sidecar, pair, advisories)) => {
            report_reused_sidecar(&sidecar, &paths.measurements, args);
            print_sidecar_advisories(&advisories);
            progress::print_info(&format!(
                "Reusing the measurements and AU table in {}.",
                paths.work_dir.display()
            ));
            Some((sidecar, pair))
        }
        Err(reason) => {
            progress::print_warn(&format!(
                "The measurements in {} cannot be reused ({reason}); re-analyzing.",
                paths.work_dir.display()
            ));
            None
        }
    }
}

/// The checks of [`reusable_pair`] on files that exist: the pair and the sidecar's advisories, or
/// why the pair cannot be reused.
fn checked_pair(
    input_file: &str,
    args: &Args,
    hlg_composer: Option<Composer>,
    needs_light: bool,
    paths: &Paths,
    identity: &FileIdentity,
) -> Result<(L1Sidecar, Pair, Vec<String>), String> {
    let input = Path::new(input_file);
    let expect =
        metadata::SidecarExpectation::for_input(input, metadata::get_frame_count(input_file))
            .with_hlg_composer(hlg_composer)
            .with_nvdec_route(args.hwaccel == HwAccel::Cuda)
            .with_luminance(needs_light);
    let (sidecar, advisories) = metadata::load_l1_sidecar(&paths.measurements, &expect)
        .map_err(|error| error.to_string())?;
    check_sampling(&sidecar, args)?;
    let pair = Pair::read(&paths.au_table, &paths.sidecar)?;
    pair.check_source(input, identity)?;
    pair.check_sidecar(&sidecar)?;
    Ok((sidecar, pair, advisories))
}

/// The pair was sampled exactly as `--analysis-quality` samples: the manifest then describes what
/// was asked for, coarser or finer.
fn check_sampling(sidecar: &L1Sidecar, args: &Args) -> Result<(), String> {
    let wanted = analysis_sampling(args.analysis_quality);
    let used = sidecar
        .analysis
        .as_ref()
        .map(|analysis| (analysis.downscale, analysis.sample_rate));
    if used != Some(wanted) {
        return Err(match used {
            Some((downscale, sample_rate)) => format!(
                "analyzed at downscale {downscale} / sample-rate {sample_rate}, not {} / {}",
                wanted.0, wanted.1
            ),
            None => "the sidecar does not record its sampling".to_owned(),
        });
    }
    Ok(())
}

/// Serializes, parses the text back with the player's parser, and replaces `paths.out` through a
/// temp file created for this run only; an existing temp file is refused, never removed.
fn write_manifest(manifest: &PlaybackManifest, paths: &Paths) -> Result<()> {
    let value = manifest
        .to_json()
        .map_err(|error| anyhow::anyhow!("the manifest cannot be written: {error}"))?;
    let text = serde_json::to_string(&value)?;
    PlaybackManifest::parse(&text)
        .map_err(|error| anyhow::anyhow!("the written manifest does not parse back: {error}"))?;
    // An existing temp file may belong to another run writing the same `--out`; removing it would
    // let that run rename this one's file, or its own unwritten one, into place.
    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&paths.out_tmp)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => anyhow::bail!(
            "{} exists: another `mkvdovi manifest` is writing {}, or an earlier run stopped; \
             remove it when no run is writing",
            paths.out_tmp.display(),
            paths.out.display()
        ),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot create {}", paths.out_tmp.display()))
        }
    };
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&paths.out_tmp, &paths.out)
        .with_context(|| format!("cannot write {}", paths.out.display()))?;
    Ok(())
}
