//! Measuring on one machine and converting on another (ROADMAP E19.1, E19.2): `--measure-only`
//! writes the measurements and stops, `--require-measurements` converts with them or refuses, and
//! `--require-gpu` refuses a run that would measure on the CPU.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool is
//! missing, or when no current `hdr_analyzer_mvp` is built next to mkvdovi.

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/conversion.rs"]
mod conversion;

use self::conversion::{pq_source, profile8_source};
use self::playback::*;
use std::path::{Path, PathBuf};

const BIN: &str = "clip_measurements.bin";
const SIDECAR: &str = "clip_measurements.bin.l1.json";
const ANALYSIS_STEP: &str = "Processing frames with native pipeline";
const MDFIX_OUTPUT: &str = "clip.mdfix.DV.mkv";

/// mkvdovi on `clip.mkv` in `dir`, on the CPU: the exit status and the log.
fn mkvdovi(dir: &Path, flags: &[&str]) -> (Option<i32>, String) {
    let output = mkvdovi_cmd()
        .current_dir(dir)
        .arg(SOURCE)
        .args(["--keep-source", "--hwaccel", "none"])
        .args(flags)
        .output()
        .unwrap();
    (output.status.code(), log_of(&output))
}

/// A directory of its own holding a copy of `source` as `clip.mkv`.
fn copy_into(dir: &Path, name: &str, source: &Path) -> PathBuf {
    let work = dir.join(name);
    std::fs::create_dir(&work).unwrap();
    std::fs::copy(source, work.join(SOURCE)).unwrap();
    work
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Measures in one directory, converts in another that only received the measurements, and
/// compares the RPUs with a conversion that measured for itself.
fn check_split_conversion(source: &Path, dir: &Path, flags: &[&str], output: &str) {
    let with = |extra: &'static str| [flags, &[extra]].concat();

    let remote = copy_into(dir, "remote", source);
    let (status, log) = mkvdovi(&remote, &with("--measure-only"));
    assert_eq!(status, Some(0), "{log}");
    assert_eq!(file_names(&remote), [SOURCE, BIN, SIDECAR], "{log}");

    let local = copy_into(dir, "local", source);
    for name in [BIN, SIDECAR] {
        std::fs::copy(remote.join(name), local.join(name)).unwrap();
    }
    let (status, log) = mkvdovi(&local, &with("--require-measurements"));
    assert_eq!(status, Some(0), "{log}");
    assert!(!log.contains(ANALYSIS_STEP), "{log}");
    assert_eq!(
        std::fs::read(local.join(BIN)).unwrap(),
        std::fs::read(remote.join(BIN)).unwrap()
    );

    let whole = copy_into(dir, "whole", source);
    let (status, log) = mkvdovi(&whole, flags);
    assert_eq!(status, Some(0), "{log}");
    assert!(log.contains(ANALYSIS_STEP), "{log}");
    let rpus = rpu_per_access_unit(&local.join(output));
    assert_eq!(rpus.len(), 48);
    assert_eq!(rpus, rpu_per_access_unit(&whole.join(output)));
}

#[test]
fn measurements_made_elsewhere_give_the_rpus_of_a_whole_conversion() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let source = pq_source(dir.path(), &[]);
    check_split_conversion(&source, dir.path(), &[], OUTPUT);
}

#[test]
fn mdfix_converts_with_measurements_made_elsewhere() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let source = profile8_source(dir.path(), "V40");
    check_split_conversion(&source, dir.path(), &["--mdfix"], MDFIX_OUTPUT);
}

#[test]
fn require_measurements_refuses_to_analyze_with_its_own_status() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let source = pq_source(dir.path(), &[]);
    let work = copy_into(dir.path(), "work", &source);

    let (status, log) = mkvdovi(&work, &["--require-measurements"]);
    assert_eq!(status, Some(66), "{log}");
    assert!(!log.contains(ANALYSIS_STEP), "{log}");
    assert_eq!(file_names(&work), [SOURCE], "{log}");

    // Measurements of another file: the reason is named, and they stay as they were.
    let (status, log) = mkvdovi(&work, &["--measure-only"]);
    assert_eq!(status, Some(0), "{log}");
    let mut sidecar = read_json(&work.join(SIDECAR));
    let mut older = sidecar.clone();
    older["analyzer_version"] = "0.1.0 (+cuda)".into();
    std::fs::write(work.join(SIDECAR), serde_json::to_vec(&older).unwrap()).unwrap();
    let (status, log) = mkvdovi(&work, &["--require-measurements", "--measure-only"]);
    assert_eq!(status, Some(0), "{log}");
    assert!(
        log.contains("were made by hdr_analyzer_mvp 0.1.0 (+cuda)"),
        "{log}"
    );
    let size = sidecar["source"]["size_bytes"]
        .as_u64()
        .expect("the sidecar records the size of its source");
    sidecar["source"]["size_bytes"] = (size + 1).into();
    let edited = serde_json::to_vec(&sidecar).unwrap();
    std::fs::write(work.join(SIDECAR), &edited).unwrap();
    let (status, log) = mkvdovi(&work, &["--require-measurements"]);
    assert_eq!(status, Some(66), "{log}");
    assert!(log.contains("cannot be reused ("), "{log}");
    assert!(!log.contains(ANALYSIS_STEP), "{log}");
    assert_eq!(std::fs::read(work.join(SIDECAR)).unwrap(), edited);
    assert_eq!(file_names(&work), [SOURCE, BIN, SIDECAR], "{log}");

    // The reason is what the refusal is for, so --quiet keeps it.
    let (status, log) = mkvdovi(&work, &["--require-measurements", "--quiet"]);
    assert_eq!(status, Some(66), "{log}");
    assert!(log.contains("cannot be reused ("), "{log}");
}

#[test]
fn measure_only_measures_although_the_converted_file_exists() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let source = pq_source(dir.path(), &[]);
    let work = copy_into(dir.path(), "work", &source);
    std::fs::write(work.join(OUTPUT), b"an earlier conversion").unwrap();

    // As a check it answers for the conversion, which would stop at the existing file.
    let (status, log) = mkvdovi(&work, &["--measure-only", "--require-measurements"]);
    assert_eq!(status, Some(0), "{log}");
    assert!(log.contains("already exists"), "{log}");
    assert!(!work.join(BIN).exists());

    let (status, log) = mkvdovi(&work, &["--measure-only"]);
    assert_eq!(status, Some(0), "{log}");
    assert_eq!(file_names(&work), [OUTPUT, SOURCE, BIN, SIDECAR], "{log}");
    assert_eq!(
        std::fs::read(work.join(OUTPUT)).unwrap(),
        b"an earlier conversion"
    );
}

/// A convert-only host needs no analyzer, or may hold an old one: the sidecar decides, and the
/// RPUs, look included, are those of a whole conversion.
#[cfg(unix)]
#[test]
fn require_measurements_does_not_depend_on_the_local_analyzer() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let old_dir = dir.path().join("old");
    let old = mkvdovi_with_stand_in_analyzer(&old_dir, "Usage: hdr_analyzer_mvp");
    let source = pq_source(dir.path(), &[]);
    let estimator = ["--peak-estimator", "st2094-10"];
    let whole = copy_into(dir.path(), "whole", &source);
    let (status, log) = mkvdovi(&whole, &estimator);
    assert_eq!(status, Some(0), "{log}");

    let work = copy_into(dir.path(), "work", &source);
    for name in [BIN, SIDECAR] {
        std::fs::copy(whole.join(name), work.join(name)).unwrap();
    }
    let output = std::process::Command::new(&old)
        .env_remove("MKVDOVI_RECORD_DIR")
        .current_dir(&work)
        .arg(SOURCE)
        .args([
            "--keep-source",
            "--hwaccel",
            "none",
            "--require-measurements",
        ])
        .args(estimator)
        .output()
        .unwrap();
    let log = log_of(&output);
    assert_eq!(output.status.code(), Some(0), "{log}");
    assert!(!old_dir.join("calls").exists(), "the analyzer ran:\n{log}");
    assert_eq!(
        rpu_per_access_unit(&work.join(OUTPUT)),
        rpu_per_access_unit(&whole.join(OUTPUT))
    );
}

#[test]
fn require_gpu_refuses_a_run_on_the_cpu_before_any_work() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let source = pq_source(dir.path(), &[]);
    let work = copy_into(dir.path(), "work", &source);

    let (status, log) = mkvdovi(&work, &["--require-gpu"]);
    assert_eq!(status, Some(1), "{log}");
    assert!(
        log.contains("--require-gpu: no NVIDIA GPU is in use"),
        "{log}"
    );
    assert_eq!(file_names(&work), [SOURCE]);
}

/// A copy of mkvdovi in `dir` with a stand-in analyzer beside it, which prints `help` for `--help`,
/// writes the arguments of any analysis to `<dir>/calls` and fails. No GPU is needed to see what a
/// GPU run asks for.
#[cfg(unix)]
fn mkvdovi_with_stand_in_analyzer(dir: &Path, help: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    std::fs::create_dir(dir).unwrap();
    let mkvdovi = dir.join("mkvdovi");
    #[allow(deprecated)]
    std::fs::copy(assert_cmd::cargo::cargo_bin("mkvdovi"), &mkvdovi).unwrap();
    let analyzer = dir.join("hdr_analyzer_mvp");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n\
         --help) echo '{help}' ;;\n\
         --version) echo 'hdr_analyzer_mvp 0.0.0 (+cuda)' ;;\n\
         *) echo \"$@\" >> '{}'; exit 1 ;;\n\
         esac\n",
        dir.join("calls").display()
    );
    std::fs::write(&analyzer, script).unwrap();
    std::fs::set_permissions(&analyzer, std::fs::Permissions::from_mode(0o755)).unwrap();
    mkvdovi
}

#[cfg(unix)]
#[test]
fn require_gpu_reaches_the_analyzer_and_its_failure_fails_the_run() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    // Written before the slow clip synthesis, so that no test's fork holds these files open for
    // writing when they are executed.
    let old_dir = dir.path().join("old");
    let new_dir = dir.path().join("new");
    let old = mkvdovi_with_stand_in_analyzer(&old_dir, "l1-sidecar-luminance");
    let new = mkvdovi_with_stand_in_analyzer(&new_dir, "l1-sidecar-luminance --require-gpu");
    let source = pq_source(dir.path(), &[]);
    let work = copy_into(dir.path(), "work", &source);
    let convert = |mkvdovi: &Path| {
        let output = std::process::Command::new(mkvdovi)
            .env_remove("MKVDOVI_RECORD_DIR")
            .current_dir(&work)
            .arg(SOURCE)
            .args(["--keep-source", "--hwaccel", "cuda", "--require-gpu"])
            .output()
            .unwrap();
        (output.status.code(), log_of(&output))
    };

    let (status, log) = convert(&old);
    assert_eq!(status, Some(1), "{log}");
    assert!(log.contains("whose --help names --require-gpu"), "{log}");
    assert!(!old_dir.join("calls").exists(), "{log}");

    let (status, log) = convert(&new);
    assert_eq!(status, Some(1), "{log}");
    let calls = std::fs::read_to_string(new_dir.join("calls")).expect("the analyzer ran");
    assert!(calls.contains("--hwaccel cuda --require-gpu"), "{calls}");
    assert!(!work.join(OUTPUT).exists() && work.join(SOURCE).exists());
}

/// `mkvdovi manifest` takes the flag too, for the measuring pass.
#[cfg(unix)]
#[test]
fn require_gpu_reaches_the_analyzer_of_a_manifest() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let tools = dir.path().join("tools");
    let help = "l1-sidecar-luminance au-table-v1 --require-gpu";
    let mkvdovi = mkvdovi_with_stand_in_analyzer(&tools, help);
    let source = pq_source(dir.path(), &[]);
    let work = copy_into(dir.path(), "work", &source);
    let manifest = |hwaccel: &str| {
        let output = std::process::Command::new(&mkvdovi)
            .current_dir(&work)
            .args(["manifest", SOURCE, "--require-gpu", "--hwaccel", hwaccel])
            .output()
            .unwrap();
        (output.status.code(), log_of(&output))
    };

    let (status, log) = manifest("none");
    assert_eq!(status, Some(1), "{log}");
    assert!(log.contains("no NVIDIA GPU is in use"), "{log}");
    assert_eq!(file_names(&work), [SOURCE]);

    let (status, log) = manifest("cuda");
    assert_eq!(status, Some(1), "{log}");
    let calls = std::fs::read_to_string(tools.join("calls")).expect("the analyzer ran");
    assert!(calls.contains("--require-gpu"), "{calls}");
}
