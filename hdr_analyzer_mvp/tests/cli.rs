use assert_cmd::prelude::*;
use predicates::prelude::*;
use std::process::Command;

#[allow(deprecated)]
fn analyzer_cmd() -> Command {
    Command::cargo_bin("hdr_analyzer_mvp").expect("Failed to find hdr_analyzer_mvp binary")
}

#[test]
fn test_help_flag() {
    analyzer_cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("HDR"))
        .stdout(predicate::str::contains("--crop-probes"))
        .stdout(predicate::str::contains("--peak-estimator"))
        .stdout(predicate::str::contains("--peak-percentile"))
        .stdout(predicate::str::contains("--dump-frame-stats"))
        .stdout(predicate::str::contains("--dump-pq-hist"))
        .stdout(predicate::str::contains("--hlg-composer"))
        // mkvdovi probes the help for the mapping names (its analyzer contract).
        .stdout(predicate::str::contains(
            dovi84_composer::Composer::Preset.luminance_mapping(),
        ))
        .stdout(predicate::str::contains(
            dovi84_composer::Composer::Bt2100V1.luminance_mapping(),
        ))
        .stdout(predicate::str::contains("bt2100"))
        // mkvdovi probes these capability tokens before it relies on the outputs they name.
        .stdout(predicate::str::contains("l1-sidecar-frame-peak"))
        .stdout(predicate::str::contains("au-table-v1"))
        .stdout(predicate::str::contains("--require-gpu"))
        .stdout(predicate::str::contains("l1-sidecar-luminance"))
        .stdout(predicate::str::contains("light-measurement-v1"))
        .stdout(predicate::str::contains("--light"))
        .stdout(predicate::str::contains("--au-table-only"));
}

#[test]
fn test_dump_pq_hist_conflicts_with_au_table_only() {
    analyzer_cmd()
        .args([
            "--dump-pq-hist",
            "out.pqhist",
            "--au-table-only",
            "input.mkv",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with"))
        .stderr(predicate::str::contains("--au-table-only"));
}

#[test]
fn test_unknown_hlg_composer_is_rejected() {
    analyzer_cmd()
        .args(["--hlg-composer", "bt2020", "input.mkv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("possible values: preset, bt2100"));
}

#[test]
fn test_version_flag() {
    analyzer_cmd().arg("--version").assert().success();
}

#[test]
fn test_missing_input_shows_error() {
    analyzer_cmd()
        .assert()
        .failure()
        .stderr(predicate::str::contains("required"));
}

#[test]
fn test_nonexistent_input_file() {
    analyzer_cmd()
        .arg("nonexistent_video.mkv")
        .assert()
        .failure();
}

#[test]
fn test_invalid_madvr_version() {
    analyzer_cmd()
        .arg("--madvr-version")
        .arg("99")
        .arg("input.mkv")
        .assert()
        .failure();
}

#[test]
fn test_invalid_downscale_value() {
    analyzer_cmd()
        .arg("--downscale")
        .arg("8")
        .arg("input.mkv")
        .assert()
        .failure();
}

#[test]
fn test_invalid_min_percentile() {
    analyzer_cmd()
        .args(["--min-percentile", "100.1", "input.mkv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "--min-percentile must be between 0 and 100",
        ));
}

#[test]
fn test_invalid_peak_percentile() {
    analyzer_cmd()
        .args(["--peak-percentile", "100.1", "input.mkv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "--peak-percentile must be between 0 and 100",
        ));
}

#[test]
fn test_invalid_peak_estimator() {
    analyzer_cmd()
        .args(["--peak-estimator", "unknown", "input.mkv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid value"));
}
