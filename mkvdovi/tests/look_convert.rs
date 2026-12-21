//! The one command that analyzes, advises and converts (`scripts/look-advisor/convert-with-look.py`,
//! ROADMAP WS4.10) with the real mkvdovi and advisor and a `claude` shim (`support/advisor.rs`):
//! the conversion carries the advised look; a failed advisor stops the run without a terminal and
//! asks on one; nothing is paid for when the title cannot be converted with a look.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no current `hdr_analyzer_mvp` is built next to mkvdovi. A missing python3
//! fails.

#![cfg(unix)]

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/advisor.rs"]
mod advisor;

use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::json;

use self::advisor::*;
use self::playback::*;

const ADVISED: &str = "clip.advised.json";
const RECORD: &str = "clip.DV.look.json";
const MKVDOVI: &str = env!("CARGO_BIN_EXE_mkvdovi");
/// Runs argv[2:] on a pseudo-terminal, answers its questions with the comma-separated argv[1] and
/// prints what it wrote; its exit status is the command's.
const ON_A_TERMINAL: &str = r#"
import os, pty, sys
answers = sys.argv[1].split(",")
pid, terminal = pty.fork()
if pid == 0:
    os.execv(sys.argv[2], sys.argv[2:])
log, asked = b"", 0
while True:
    try:
        data = os.read(terminal, 4096)
    except OSError:
        break
    if not data:
        break
    log += data
    while log.count(b"[s]top? ") > asked:
        os.write(terminal, answers[asked].encode() + b"\n")
        asked += 1
sys.stdout.buffer.write(log)
sys.stdout.flush()
sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]))
"#;

/// The PQ clip of `one_shot_title` without its sidecar, in `dir`, and a PATH with the claude shim
/// (which replies `answer()`) ahead of the test's own.
fn title(dir: &Path) -> String {
    let shims = one_shot_title(dir);
    std::fs::remove_file(dir.join(SIDECAR)).unwrap();
    format!("{shims}:{}", std::env::var("PATH").unwrap())
}

/// The command on `clip.mkv` in `dir`, on a terminal that gives `answers` or without one.
fn convert_with_look(dir: &Path, path: &str, answers: Option<&str>, args: &[&str]) -> Output {
    let python = which("python3");
    let mut command = Command::new(&python);
    if let Some(answers) = answers {
        command.args(["-c", ON_A_TERMINAL, answers]).arg(&python);
    }
    command
        .arg(script().with_file_name("convert-with-look.py"))
        .args([SOURCE, "--mkvdovi", MKVDOVI])
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// A claude that ran out of its budget: one failed call, never repeated.
fn no_budget(dir: &Path) {
    let mut budget = envelope(&answer());
    budget["subtype"] = json!("error_max_budget_usd");
    reply(dir, &budget.to_string(), 0);
}

#[test]
fn one_command_converts_with_the_advised_look() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    let output = convert_with_look(dir, &path, None, &["--", "--hwaccel", "none"]);
    let log = log_of(&output);
    assert_eq!(status_of(&output), 0, "{log}");
    assert_eq!(calls(dir), 3);
    let look = std::fs::read(dir.join(ADVISED)).unwrap();
    let name = format!("file:{}", &sha256(&look)[..12]);
    assert_eq!(read_json(&dir.join(RECORD))["look"], name);
    assert!(dir.join(OUTPUT).is_file());
    assert!(!dir.join(SOURCE).exists(), "mkvdovi's own source rule");
    // The conversion took the measurements of the first step.
    assert_eq!(
        log.matches("Using existing measurements file.").count(),
        1,
        "{log}"
    );
}

#[test]
fn a_failed_advisor_stops_the_run_without_a_terminal() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    no_budget(dir);
    let output = convert_with_look(dir, &path, None, &["--", "--hwaccel", "none"]);
    let log = log_of(&output);
    assert_eq!(status_of(&output), 1, "{log}");
    assert!(
        log.contains("claude's run ended as error_max_budget_usd"),
        "{log}"
    );
    assert!(log.contains("stopped: the look advisor failed"), "{log}");
    assert!(!log.contains("[s]top?"), "{log}");
    assert_eq!(calls(dir), 1);
    assert!(dir.join(SOURCE).is_file() && dir.join(SIDECAR).is_file());
    assert!(!dir.join(OUTPUT).exists() && !dir.join(ADVISED).exists());
}

#[test]
fn a_failed_advisor_asks_on_a_terminal() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    let flags = ["--", "--hwaccel", "none", "--keep-source"];

    no_budget(dir);
    let output = convert_with_look(dir, &path, Some("s"), &flags);
    assert_eq!(status_of(&output), 1, "{}", log_of(&output));
    assert_eq!(calls(dir), 1);
    assert!(!dir.join(OUTPUT).exists());

    // An unknown answer asks again; then a second try, which fails too, and auto.
    no_budget(dir);
    let output = convert_with_look(dir, &path, Some("x,t,a"), &flags);
    let log = log_of(&output);
    assert_eq!(status_of(&output), 0, "{log}");
    assert_eq!(log.matches("[s]top?").count(), 3, "{log}");
    assert_eq!(calls(dir), 2);
    assert_eq!(read_json(&dir.join(RECORD))["look"], "auto");

    // A second try that works converts with its look.
    std::fs::remove_file(dir.join(OUTPUT)).unwrap();
    no_budget(dir);
    let budget = std::fs::read_to_string(dir.join("reply")).unwrap();
    let good = (envelope(&answer()).to_string(), 0);
    replies(dir, &[(budget, 0), good.clone(), good.clone(), good]);
    let output = convert_with_look(dir, &path, Some("t"), &flags);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert_eq!(calls(dir), 4);
    let look = std::fs::read(dir.join(ADVISED)).unwrap();
    let name = format!("file:{}", &sha256(&look)[..12]);
    assert_eq!(read_json(&dir.join(RECORD))["look"], name);
}

/// Each of these ends the run before the advisor is paid.
#[test]
fn a_title_that_cannot_take_a_look_is_refused_before_the_advisor() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    let refused = |args: &[&str], status: i32, expected: &str| {
        let output = convert_with_look(dir, &path, None, args);
        let log = log_of(&output);
        assert_eq!(status_of(&output), status, "{args:?}: {log}");
        assert!(log.contains(expected), "{args:?}: no '{expected}' in {log}");
        assert_eq!(calls(dir), 0, "{args:?}");
        assert!(dir.join(SOURCE).is_file());
    };
    refused(&["--", "--look", "l3"], 2, "--look is set by this script");
    refused(&["--", "--look=l3"], 2, "--look=l3 is set by this script");
    refused(
        &["--", "--measure-only"],
        2,
        "--measure-only is set by this script",
    );
    refused(
        &["--", "--cm-version", "v29"],
        1,
        "the analysis failed (status 1); nothing was converted.",
    );
    refused(
        &["--", "--mdfix"],
        2,
        "a Dolby Vision file, which gets no look",
    );
    refused(
        &["--", "--hdr10plus-l1=hdr10plus"],
        2,
        "--hdr10plus-l1 hdr10plus measures nothing",
    );
    refused(
        &["--out", "none/look.json"],
        2,
        "the folder of --out none does not exist",
    );
    refused(&["--out", "bin"], 2, "bin is a folder");
    let note = dir.join("clip.advised.advice.json");
    std::fs::write(&note, "old").unwrap();
    refused(&[], 2, "clip.advised.advice.json exists; pass --overwrite");
    std::fs::remove_file(&note).unwrap();
    std::fs::write(dir.join(ADVISED), "mine").unwrap();
    refused(&[], 2, "clip.advised.json exists; convert with it");
    assert_eq!(std::fs::read(dir.join(ADVISED)).unwrap(), b"mine");
    std::fs::remove_file(dir.join(ADVISED)).unwrap();
    std::fs::write(dir.join(OUTPUT), "converted").unwrap();
    refused(&[], 2, "clip.DV.mkv exists; the title is already converted");
    // An interrupted run's output and temp folder: neither is touched.
    let leftover = dir.join("mkvdovi_temp_clip");
    std::fs::create_dir(&leftover).unwrap();
    refused(
        &[],
        2,
        "clip.DV.mkv may be the unfinished output of an interrupted run",
    );
    assert!(leftover.is_dir());
}

/// The advisor's options reach it, and it reads the measurements mkvdovi accepted, whatever their
/// name; `--overwrite` replaces an old look.
#[test]
fn the_options_and_the_accepted_measurements_reach_the_advisor() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    let measured = mkvdovi_cmd()
        .current_dir(dir)
        .args([SOURCE, "--measure-only", "--hwaccel", "none"])
        .output()
        .unwrap();
    assert!(measured.status.success(), "{}", log_of(&measured));
    for end in ["", ".l1.json"] {
        std::fs::rename(
            dir.join(format!("clip_measurements.bin{end}")),
            dir.join(format!("clip.measurements{end}")),
        )
        .unwrap();
    }
    std::fs::write(dir.join("other.json"), "old").unwrap();
    let args = [
        "--out",
        "other.json",
        "--overwrite",
        "--model",
        "some-model",
        "--effort",
        "high",
        "--",
        "--hwaccel",
        "none",
    ];
    let output = convert_with_look(dir, &path, None, &args);
    let log = log_of(&output);
    assert_eq!(status_of(&output), 0, "{log}");
    assert!(!dir.join(SIDECAR).exists(), "the title was measured again");
    let argv = std::fs::read_to_string(dir.join("claude.argv")).unwrap();
    assert!(
        argv.contains("--model\nsome-model\n--effort\nhigh\n"),
        "{argv}"
    );
    let look = std::fs::read(dir.join("other.json")).unwrap();
    let name = format!("file:{}", &sha256(&look)[..12]);
    assert_eq!(read_json(&dir.join(RECORD))["look"], name);
}

/// A failed conversion passes its status on and says how to run it again with the paid look.
#[test]
fn a_failed_conversion_passes_its_status_on_and_keeps_the_look() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let fake = dir.join("mkvdovi");
    executable(
        &fake,
        "#!/bin/sh\ncase \"$*\" in *--measure-only*) exit 0 ;; esac\nexit 7\n",
    );
    let fake = fake.to_str().unwrap();
    let output = convert_with_look(dir, &path, None, &["--mkvdovi", fake, "--", "--verify"]);
    let log = log_of(&output);
    assert_eq!(status_of(&output), 7, "{log}");
    let again = format!("To run it again: {fake} clip.mkv --verify --look clip.advised.json");
    assert!(log.contains(&again), "{log}");
    assert!(dir.join(ADVISED).is_file());
}

/// Review F1: a second `--` or another file would make mkvdovi convert during the analysis, with
/// its default look, and delete the source.
#[test]
fn a_stray_argument_never_reaches_mkvdovi_as_a_file() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    std::fs::copy(dir.join(SOURCE), dir.join("other.mkv")).unwrap();
    for flags in [
        &["--", "--"][..],
        &["--", "other.mkv"],
        &["--", "--hwaccel", "none", "other.mkv"],
        // Joined to the flag before it, which takes no value: mkvdovi refuses it.
        &["--", "--keep-source", "other.mkv"],
        &["--", "--verify", "inspect"],
    ] {
        let output = convert_with_look(dir, &path, None, flags);
        assert_eq!(status_of(&output), 2, "{flags:?}: {}", log_of(&output));
        assert_eq!(calls(dir), 0, "{flags:?}");
        for name in [SOURCE, "other.mkv"] {
            assert!(dir.join(name).is_file(), "{flags:?}: {name} is gone");
        }
        assert!(!dir.join(OUTPUT).exists(), "{flags:?}");
        assert!(!dir.join("other.DV.mkv").exists(), "{flags:?}");
    }
}

/// Review F2: only `a` or `auto` converts with auto. `again` tries again, `abort` asks again.
#[test]
fn an_answer_that_only_starts_like_auto_never_converts() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    no_budget(dir);
    let flags = ["--", "--hwaccel", "none"];
    let output = convert_with_look(dir, &path, Some("abort,again,stop"), &flags);
    let log = log_of(&output);
    assert_eq!(status_of(&output), 1, "{log}");
    assert_eq!(log.matches("[s]top?").count(), 3, "{log}");
    assert_eq!(calls(dir), 2, "{log}");
    assert!(dir.join(SOURCE).is_file() && !dir.join(OUTPUT).exists());
}

/// A stand-in mkvdovi that writes each run's arguments, one per line and `--` between runs, to
/// `<dir>/mkvdovi.argv` and succeeds; its path.
fn recorder(dir: &Path) -> String {
    let fake = dir.join("mkvdovi");
    let log = dir.join("mkvdovi.argv");
    executable(
        &fake,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" -- >> '{}'\n",
            log.display()
        ),
    );
    fake.display().to_string()
}

/// The arguments of each run of [`recorder`].
fn recorded(dir: &Path) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(dir.join("mkvdovi.argv")).unwrap_or_default();
    text.split("--\n")
        .filter(|run| !run.is_empty())
        .map(|run| run.lines().map(str::to_owned).collect())
        .collect()
}

/// Review F3: both mkvdovi runs ask for the HDR10+ hybrid by name, so a title that cannot take it
/// (`--analysis-quality fast`) stops at the analysis (`hdr10plus_hybrid.rs`) and does not convert
/// from its HDR10+ metadata, without the paid look.
#[test]
fn both_runs_ask_for_the_hdr10plus_hybrid() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let fake = recorder(dir);
    let output = convert_with_look(dir, &path, None, &["--mkvdovi", &fake]);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    let runs = recorded(dir);
    assert_eq!(runs.len(), 2);
    for run in &runs {
        let at = run.iter().position(|arg| arg == "--hdr10plus-l1");
        assert_eq!(run[at.expect("no --hdr10plus-l1") + 1], "hybrid", "{run:?}");
    }
}

/// Review F4: the look comes from the measurements the conversion uses. A sidecar without its
/// measurements file is passed over as mkvdovi does; with two measurements of the title, of which
/// mkvdovi rejects the coarser one, the run stops before the advisor is paid.
#[test]
fn the_advisor_never_reads_measurements_mkvdovi_passed_over() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    let measured = mkvdovi_cmd()
        .current_dir(dir)
        .args([SOURCE, "--measure-only", "--hwaccel", "none"])
        .output()
        .unwrap();
    assert!(measured.status.success(), "{}", log_of(&measured));
    for end in ["", ".l1.json"] {
        std::fs::rename(
            dir.join(format!("clip_measurements.bin{end}")),
            dir.join(format!("clip.measurements{end}")),
        )
        .unwrap();
    }
    // Coarser measurements under the name mkvdovi tries first.
    let mut coarse = read_json(&dir.join("clip.measurements.l1.json"));
    coarse["analysis"]["downscale"] = json!(2);
    write_sidecar(dir, &coarse);
    let bin = dir.join("clip_measurements.bin");
    std::fs::copy(dir.join("clip.measurements"), &bin).unwrap();
    let flags = ["--", "--hwaccel", "none"];
    let output = convert_with_look(dir, &path, None, &flags);
    let log = log_of(&output);
    assert_eq!(status_of(&output), 1, "{log}");
    assert!(log.contains("several measurements of this title"), "{log}");
    assert_eq!(calls(dir), 0);
    assert!(dir.join(SOURCE).is_file());

    // The orphan sidecar skips frames: the advisor would refuse it.
    std::fs::remove_file(&bin).unwrap();
    coarse["analysis"]["sample_rate"] = json!(3);
    write_sidecar(dir, &coarse);
    let output = convert_with_look(dir, &path, None, &flags);
    assert_eq!(status_of(&output), 0, "{}", log_of(&output));
    assert_eq!(calls(dir), 3);
}

/// Review F5: a look file called `off`, `auto` or `l3` is passed as a path, not as that mode.
#[test]
fn a_look_file_named_like_a_mode_is_passed_as_a_file() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = one_shot_title(dir);
    let fake = recorder(dir);
    for out in ["off", "./auto", "l3"] {
        let _ = std::fs::remove_file(dir.join("mkvdovi.argv"));
        let args = ["--mkvdovi", &fake, "--out", out];
        let output = convert_with_look(dir, &path, None, &args);
        assert_eq!(status_of(&output), 0, "{out}: {}", log_of(&output));
        let run = recorded(dir).pop().unwrap();
        let at = run.iter().position(|arg| arg == "--look").unwrap();
        let name = out.trim_start_matches("./");
        assert_eq!(run[at + 1], format!("./{name}"), "{run:?}");
        assert!(dir.join(name).is_file());
    }
}

/// Review F6: a look file in the place of the output would pass as the converted title, and one in
/// the place of the record would be replaced by it.
#[test]
fn an_out_in_the_place_of_a_conversion_file_is_refused() {
    require_tools!();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = title(dir);
    let source = std::fs::read(dir.join(SOURCE)).unwrap();
    for out in [
        OUTPUT,
        RECORD,
        SOURCE,
        "clip_measurements.bin",
        "bin/../clip.DV.mkv",
    ] {
        let args = ["--out", out, "--overwrite", "--", "--hwaccel", "none"];
        let output = convert_with_look(dir, &path, None, &args);
        let log = log_of(&output);
        assert_eq!(status_of(&output), 2, "{out}: {log}");
        assert!(log.contains("a file of the conversion itself"), "{log}");
        assert_eq!(calls(dir), 0, "{out}");
        assert!(!dir.join(OUTPUT).exists(), "{out}");
        assert_eq!(std::fs::read(dir.join(SOURCE)).unwrap(), source);
    }
}
