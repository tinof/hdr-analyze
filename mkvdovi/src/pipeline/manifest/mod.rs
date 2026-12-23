//! `mkvdovi manifest`: the playback manifest of an HDR10 or HLG MKV (ROADMAP P15.3,
//! `docs/PLAYBACK_MANIFEST.md`). It measures the input with the AU table (or reuses a pair the
//! analyzer wrote for this file), settles the RPU parameters and the look with the conversion's
//! own phases (ROADMAP WS4.8), and writes `<stem>.dvmanifest.json`. With `--rpu` it takes the
//! shots and parameters from an imported `RPU.bin` instead (`import`, P15.4), without a look. A
//! labelled Dolby Vision Profile 8.1 or Profile 7 file with CM v2.9 RPUs gets the manifest of its
//! HDR10 base layer, look included (`dolby_vision`, WS4.9). It never creates a temp directory,
//! muxes, converts or deletes: the only files it writes are the measurements, the analyzer log,
//! the manifest and the look's record, none of which may be the input. With `--live-dir` it also
//! writes the manifest in parts while the analysis runs, and the log they come from (`live`,
//! P15.8). With `--read-url` the film may still be arriving (`crate::film`). With `--light` a
//! Dolby Vision film is measured from its keyframes (WS4.27).

mod admission;
mod au_table;
mod build;
mod dolby_vision;
mod identity;
mod import;
mod live;
#[cfg(test)]
mod tests;

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use dovi84_composer::Composer;
use dovi_rpu_builder::manifest::PlaybackManifest;

use self::admission::{admit_input, confirm, missing_tool, Refusal, Wanted};
pub(super) use self::au_table::au_table_path;
use self::au_table::Pair;
use self::identity::{is_same_file, FileIdentity};
use self::live::{Chunks, Live};
use super::analyzer::{
    analysis_sampling, measurements_path_in, print_sidecar_advisories, report_reused_sidecar,
    resolve_auto_settings, run_hdr_analyzer_at,
};
use super::config::settle_configuration;
use super::look::{self, LookSetting};
use super::measure::{fresh_analysis_args, Hdr10PlusMode, Measured};
use super::measure_policy;
use crate::cli::{Args, HwAccel, ManifestArgs};
use crate::film::{Address, Film, READ_URL_RULE};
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
        let measurements = paths.work_dir.join(format!("{stem}.rpu-import"));
        paths.measure_at(measurements);
        paths
    }

    /// The paths of a light measurement, `<stem>_light.bin` with the analyzer's suffixes. No other
    /// run looks for that name, and a full measurement in the same directory stays.
    pub(super) fn for_light(input_file: &str, work_dir: Option<&Path>, out: Option<&Path>) -> Self {
        let mut paths = Self::new(input_file, work_dir, out);
        let stem = Path::new(input_file)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let measurements = paths.work_dir.join(format!("{stem}_light.bin"));
        paths.measure_at(measurements);
        paths
    }

    /// Moves the analyzer's `-o` and the files it names after it to `measurements`.
    fn measure_at(&mut self, measurements: PathBuf) {
        self.sidecar = metadata::l1_sidecar_path(&measurements);
        self.sidecar_tmp = with_tmp_suffix(&self.sidecar);
        self.au_table = au_table_path(&measurements);
        self.au_table_tmp = with_tmp_suffix(&self.au_table);
        self.measurements = measurements;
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
    if manifest_args.light && manifest_args.hwaccel == HwAccel::Cuda {
        progress::print_error("--light measures on the CPU; run it without --hwaccel cuda.");
        return Ok(Outcome::Refused);
    }
    resolve_auto_settings(&mut args);
    if let Some(refusal) = measure_policy::gpu_refusal(&args) {
        progress::print_error(&refusal);
        return Ok(Outcome::Refused);
    }

    let address = match manifest_args.read_url.as_deref() {
        None => None,
        Some(url) => match Address::parse(url) {
            Some(address) => Some(address),
            None => {
                progress::print_error(&format!("{READ_URL_RULE}."));
                return Ok(Outcome::Refused);
            }
        },
    };
    let film = Film::new(&manifest_args.input, address.as_ref());
    let wanted = Wanted {
        rpu_import: manifest_args.rpu.is_some(),
        live: manifest_args.live_dir.is_some(),
        light: manifest_args.light,
    };
    if let Some(dir) = &manifest_args.live_dir {
        if let Err(refusal) = live::check(dir, &args) {
            return Ok(refused(refusal, None));
        }
    }
    let admitted = match admit_input(film, &args, wanted)? {
        Ok(admitted) => admitted,
        Err(refusal) => return Ok(refused(refusal, None)),
    };
    // The conversion's look phase, before any file is written: an explicit look this analyzer
    // cannot measure for is refused here. HLG gets no look, and an import has none (clap refuses
    // `--look` with `--rpu`).
    let look = if wanted.rpu_import {
        LookSetting::default()
    } else {
        match look::settle(&args, admitted.hdr_type, look::analyzer_records_light) {
            Ok(look) => look,
            Err(refusal) => {
                progress::print_error(&refusal);
                return Ok(Outcome::Refused);
            }
        }
    };
    // The player adds only the look to a Dolby Vision file's own RPUs (WS4.9).
    if admitted.dolby_vision && look.look.is_none() {
        progress::print_error(&dolby_vision::no_look_refusal(&args, wanted.rpu_import));
        return Ok(Outcome::Final);
    }
    let paths = match settle_paths(manifest_args, &look) {
        Ok(paths) => paths,
        Err(refusal) => return Ok(refused(refusal, None)),
    };
    fs::create_dir_all(&paths.work_dir).with_context(|| {
        format!(
            "cannot create the work directory {}",
            paths.work_dir.display()
        )
    })?;

    let input = Path::new(film.path());
    let identity =
        FileIdentity::of(input).with_context(|| format!("cannot read {}", input.display()))?;
    if let Some(rpu_file) = &manifest_args.rpu {
        let written = import::manifest_from_rpu(import::Request {
            film,
            rpu_file,
            args: &args,
            hlg_composer: admitted.hlg_composer,
            paths: &paths,
            identity,
        })?;
        return Ok(written.unwrap_or_else(|refusal| refused(refusal, None)));
    }
    let request = Measure {
        film,
        args: &args,
        wanted,
        hdr_type: admitted.hdr_type,
        hlg_composer: admitted.hlg_composer,
        look: &look,
        paths: &paths,
        identity,
    };
    let Some(dir) = &manifest_args.live_dir else {
        return Ok(
            measured_manifest(request, None)?.unwrap_or_else(|refusal| refused(refusal, None))
        );
    };
    let mut live = match Live::start(dir, film.path(), &paths) {
        Ok(live) => live,
        Err(refusal) => return Ok(refused(refusal, None)),
    };
    // What `main` would print as the last line is printed here, before the live part's.
    let outcome = measured_manifest(request, live.usable())
        .unwrap_or_else(|error| Err(Refusal::new(format!("{error:#}"))));
    Ok(match outcome {
        Err(refusal) => refused(refusal, Some(&live)),
        Ok(outcome) => {
            live.report();
            outcome
        }
    })
}

/// Prints the refusal and, once the live part has started, its report: the report is the last line
/// but for a final refusal, whose reason is.
fn refused(refusal: Refusal, live: Option<&Live>) -> Outcome {
    let report = || live.into_iter().for_each(Live::report);
    let is_final = refusal.outcome == Outcome::Final;
    if is_final {
        report();
    }
    if !refusal.reason.is_empty() {
        progress::print_error(&refusal.reason);
    }
    if !is_final {
        report();
    }
    refusal.outcome
}

/// The paths of this run, none of which may be the input or an imported `RPU.bin`.
fn settle_paths(manifest_args: &ManifestArgs, look: &LookSetting) -> Result<Paths, Refusal> {
    let input_file = manifest_args.input.as_str();
    let input = Path::new(input_file);
    let (work_dir, out) = (
        manifest_args.work_dir.as_deref(),
        manifest_args.out.as_deref(),
    );
    let mut paths = match &manifest_args.rpu {
        Some(_) => Paths::for_rpu_import(input_file, work_dir, out),
        None if manifest_args.light => Paths::for_light(input_file, work_dir, out),
        None => Paths::new(input_file, work_dir, out),
    };
    if look.look.is_some() {
        let record = look::record_paths(&paths.out);
        paths = paths.with_record(record);
    }
    if let Some(alias) = paths.aliasing(input) {
        return Err(Refusal::new(format!(
            "'{}' is the input file; choose another --out or --work-dir.",
            alias.display()
        )));
    }
    if let Some(rpu_file) = &manifest_args.rpu {
        if !rpu_file.is_file() {
            return Err(Refusal::new(format!(
                "RPU file not found: {}",
                rpu_file.display()
            )));
        }
        if is_same_file(rpu_file, input) {
            return Err(Refusal::new("The --rpu file is the input file."));
        }
        if let Some(alias) = paths.aliasing(rpu_file) {
            return Err(Refusal::new(format!(
                "'{}' is the --rpu file, which this run would overwrite; choose another --out or --work-dir.",
                alias.display()
            )));
        }
    }
    Ok(paths)
}

/// What [`measured_manifest`] works from: the admitted input and its settled look.
struct Measure<'a> {
    film: Film<'a>,
    args: &'a Args,
    wanted: Wanted,
    hdr_type: HdrFormat,
    hlg_composer: Option<Composer>,
    look: &'a LookSetting,
    paths: &'a Paths,
    identity: FileIdentity,
}

/// The manifest of measured shots: the measurement pair, the conversion's configuration and look
/// phases on its shots, the manifest, and the look's record. With `live`, the live manifest is
/// written during the measurement, and its last chunk after the manifest.
fn measured_manifest(
    request: Measure<'_>,
    mut live: Option<&mut Live>,
) -> Result<Result<Outcome, Refusal>> {
    let Measure {
        film,
        args,
        hlg_composer,
        look,
        paths,
        ..
    } = request;
    let Some(Acquired {
        mut measured,
        pair,
        chunks,
    }) = acquire_pair(&request, live.as_deref_mut())?
    else {
        return Ok(Err(Refusal::printed()));
    };
    // The analyzer has read the film to its end, so it is complete. (For a pair that was reused, the
    // address holds MediaInfo back until it is.)
    if let Some(refusal) = confirm(film, args, request.wanted)? {
        return Ok(Err(refusal));
    }
    let Some(settled) = settle_configuration(film, args, hlg_composer, &mut measured, None, None)
    else {
        return Ok(Err(Refusal::printed()));
    };
    let sidecar = measured
        .l1_sidecar
        .as_ref()
        .context("the configuration settled without the measured L1 sidecar")?;
    if let Err(reason) = pair.check_sidecar(sidecar) {
        return Ok(Err(Refusal::new(format!(
            "The measurements and the AU table do not describe the same stream: {reason}."
        ))));
    }
    // As `prepare_configuration` does for `extra.json`: the look phase on the sidecar's shots, so
    // the manifest carries the conversion's trims and falls back as the conversion does.
    let mut shots = metadata::sidecar_shots(sidecar);
    let applied = match look::apply(look, &measured, Some(&mut shots)) {
        Ok(applied) => applied,
        Err(refusal) => return Ok(Err(Refusal::new(refusal))),
    };

    let trims = args.trim_targets_nits().unwrap_or_default();
    let manifest = build::manifest(&build::Inputs {
        file_name: build::file_name(film.path()),
        identity: request.identity,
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
    let last_chunk = match (&live, chunks) {
        (Some(live), Some(chunks)) => live.last_chunk(chunks, &manifest),
        _ => None,
    };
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
    if let (Some(live), Some(chunk)) = (live, last_chunk) {
        live.write_last(&chunk);
    }
    if let Some(mut applied) = applied {
        applied.record = applied.record.for_manifest();
        look::write_record(&paths.out, &applied);
    }
    Ok(Ok(Outcome::Written))
}

fn quality_name(class: dovi_rpu_builder::manifest::QualityClass) -> &'static str {
    match class {
        dovi_rpu_builder::manifest::QualityClass::Full => "full",
        dovi_rpu_builder::manifest::QualityClass::Approximate => "approximate",
    }
}

/// A film before its measurement. An HDR10+ film never gets this far, so its mode is unused.
fn unmeasured(
    film: Film<'_>,
    hdr_type: HdrFormat,
    measurements_file: Option<PathBuf>,
    needs_light: bool,
) -> Measured {
    Measured {
        hdr_type,
        measurements_file,
        hdr10plus_json: None,
        bl_source_file: PathBuf::from(film.path()),
        l1_sidecar: None,
        hdr10plus_mode: Hdr10PlusMode::Metadata,
        needs_light,
    }
}

/// What [`acquire_pair`] returns.
struct Acquired {
    measured: Measured,
    pair: Pair,
    /// The live manifest up to its last chunk, when `--live-dir` got that far.
    chunks: Option<Chunks>,
}

/// A measurement pair for the input: the one in the work directory when it is valid for this
/// input and these settings, else a fresh analysis with the AU table. The look can read the light
/// levels of sidecar v9, so an older pair is then analyzed again. With `live` the analysis is
/// always a fresh one, and the live manifest is written during it. `None`: refused, printed.
fn acquire_pair(request: &Measure<'_>, live: Option<&mut Live>) -> Result<Option<Acquired>> {
    let Measure {
        film,
        args,
        hdr_type,
        hlg_composer,
        look,
        paths,
        ref identity,
        ..
    } = *request;
    let needs_light = look.needs_light();
    let mut measured = unmeasured(
        film,
        hdr_type,
        Some(paths.measurements.clone()),
        needs_light,
    );
    if live.is_none() {
        if let Some((sidecar, pair)) =
            reusable_pair(film, args, hlg_composer, needs_light, paths, identity)
        {
            // `settle_configuration` loads a sidecar only when none is set.
            measured.l1_sidecar = Some(sidecar);
            return Ok(Some(Acquired {
                measured,
                pair,
                chunks: None,
            }));
        }
    }

    let input_file = film.path();
    let mut extra_args = if args.light {
        // Its measurement has no optimizer, transfer or estimator to choose.
        Vec::new()
    } else {
        match fresh_analysis_args(args, hdr_type == HdrFormat::Hlg, hlg_composer) {
            Some(extra_args) => extra_args,
            None => return Ok(None),
        }
    };
    extra_args.push("--au-table".to_owned());
    if let Some(address) = film.address() {
        extra_args.extend(["--read-url".to_owned(), address.url().to_owned()]);
    }
    if let Some(live) = &live {
        extra_args.extend(live.analyzer_args());
    }
    progress::print_info(&format!(
        "Measuring {} with the AU table into {}...",
        input_file,
        paths.work_dir.display()
    ));
    let analyze = || {
        run_hdr_analyzer_at(
            input_file,
            &paths.measurements,
            &paths.log,
            &extra_args,
            args,
        )
    };
    let (analyzed, chunks) = match live {
        None => (analyze(), None),
        Some(live) => {
            let settings = live::Settings {
                film,
                args,
                hdr_type,
                hlg_composer,
                look: look.look.as_ref(),
                identity: *identity,
            };
            live.during(&settings, analyze)
        }
    };
    if !analyzed? || !paths.au_table.exists() {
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
    Ok(Some(Acquired {
        measured,
        pair,
        chunks,
    }))
}

/// The work directory's pair, when every check passes: the sidecar is valid for this input and
/// composer, records light levels when the look needs them, and was sampled exactly as these
/// settings sample, and the AU table is bound to it and describes the input as it is now. Each
/// failure says why and leads to a fresh analysis.
fn reusable_pair(
    film: Film<'_>,
    args: &Args,
    hlg_composer: Option<Composer>,
    needs_light: bool,
    paths: &Paths,
    identity: &FileIdentity,
) -> Option<(L1Sidecar, Pair)> {
    // A light measurement has no `.bin`.
    let measured = args.light || paths.measurements.exists();
    if !(measured && paths.sidecar.exists() && paths.au_table.exists()) {
        if !args.light && paths.measurements.exists() {
            // For example a conversion's measurements: they are measured again, with the table.
            progress::print_info(&format!(
                "'{}' has no AU table; analyzing again to write one (it replaces these measurements).",
                paths.measurements.display()
            ));
        }
        return None;
    }
    match checked_pair(film, args, hlg_composer, needs_light, paths, identity) {
        Ok((sidecar, pair, advisories)) => {
            // The file whose removal ends the reuse, which the advice names.
            let measured = if args.light {
                &paths.sidecar
            } else {
                &paths.measurements
            };
            report_reused_sidecar(&sidecar, measured, args);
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
    film: Film<'_>,
    args: &Args,
    hlg_composer: Option<Composer>,
    needs_light: bool,
    paths: &Paths,
    identity: &FileIdentity,
) -> Result<(L1Sidecar, Pair, Vec<String>), String> {
    let input = Path::new(film.path());
    let expect = metadata::SidecarExpectation::for_input(input, metadata::get_frame_count(film))
        .with_hlg_composer(hlg_composer)
        .with_nvdec_route(args.hwaccel == HwAccel::Cuda)
        .with_luminance(needs_light)
        .with_light(args.light);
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

/// Serializes, parses the text back with the player's parser, and replaces `paths.out`.
fn write_manifest(manifest: &PlaybackManifest, paths: &Paths) -> Result<()> {
    let value = manifest
        .to_json()
        .map_err(|error| anyhow::anyhow!("the manifest cannot be written: {error}"))?;
    let text = serde_json::to_string(&value)?;
    PlaybackManifest::parse(&text)
        .map_err(|error| anyhow::anyhow!("the written manifest does not parse back: {error}"))?;
    write_through_temp(&paths.out, &paths.out_tmp, &text)
}

/// Writes `text` to `temp`, created for this run only, and renames it to `path`, so `path` is never
/// there half written. An existing temp file is refused, never removed.
fn write_through_temp(path: &Path, temp: &Path, text: &str) -> Result<()> {
    // An existing temp file may belong to another run writing the same file; removing it would
    // let that run rename this one's file, or its own unwritten one, into place.
    let file = match OpenOptions::new().write(true).create_new(true).open(temp) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => anyhow::bail!(
            "{} exists: another `mkvdovi manifest` is writing {}, or an earlier run stopped; \
             remove it when no run is writing",
            temp.display(),
            path.display()
        ),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot create {}", temp.display()))
        }
    };
    rename_into_place(file, temp, path, text)
}

/// Writes `text` to `file`, which is `temp`, and gives it the name `path`.
fn rename_into_place(mut file: File, temp: &Path, path: &Path, text: &str) -> Result<()> {
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, path).with_context(|| format!("cannot write {}", path.display()))
}
