//! `mkvdovi manifest --read-url` (ROADMAP P15.8) end to end: what the tools are asked, what a read
//! that fails does, and what is refused. A run through the address must write the bytes of a run on
//! the finished file.
//!
//! Skipped (with a message) when ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool
//! is missing, or when no `hdr_analyzer_mvp` that writes the AU table (`au-table-v1`) is built
//! next to the test's mkvdovi binary (`cargo build -p hdr_analyzer_mvp`).

#[macro_use]
#[path = "support/playback.rs"]
mod playback;
#[path = "support/conversion.rs"]
mod conversion;
#[path = "support/film_server.rs"]
mod film_server;
#[path = "support/live_parts.rs"]
mod live_parts;
#[path = "support/live_run.rs"]
mod live_run;

use std::path::{Path, PathBuf};
use std::process::Command;

use self::film_server::{counted_listener, playlists, Behaviour, FilmServer, TOKEN};
use self::live_run::*;
use self::playback::*;

/// Half a film must never look like a whole one, whichever tool meets the end first.
#[test]
fn a_connection_that_ends_midway_gives_no_manifest_and_no_last_chunk() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let bytes = std::fs::read(noisy_film(dir)).unwrap();
    for (name, cut) in [("late", bytes.len() * 19 / 20), ("early", 700)] {
        let server = FilmServer::start(
            bytes.clone(),
            Behaviour {
                cut_at: Some(cut),
                analyzer_only: name == "late",
                ..Behaviour::default()
            },
        );
        let run = run_live(dir, name, &["--read-url", &server.url()]);
        run.assert_no_manifest(1);
        run.assert_no_token();
        if name == "early" {
            let reason = format!(
                "could not read the film through http://127.0.0.1:{}",
                server.port
            );
            assert!(run.last_line().contains(&reason), "{}", run.text());
            assert!(!run.live.exists() && !run.work.exists());
            continue;
        }
        let parts = run.parts();
        assert!(parts.contains_key("chunk-000000.json"), "{}", run.text());
        run.assert_no_last_chunk();
        assert!(
            run.last_line().ends_with("without the last one."),
            "{}",
            run.text()
        );
    }
}

/// Every request that fails ends the run, whoever made it, and never as a final answer about the
/// film: FFmpeg and MediaInfo go on after a failed read, some with status 0. The CM v4.0 film has a
/// final refusal of its own, which must not follow from half an answer.
#[test]
fn no_failed_request_passes_for_an_answer() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dirs = ["pq", "V40"].map(|name| dir.path().join(name));
    dirs.iter()
        .for_each(|dir| std::fs::create_dir(dir).unwrap());
    short_film(&dirs[0]);
    conversion::profile8_source(&dirs[1], "V40");
    // For the first: MediaInfo twice, the sniff, ffprobe, and the analyzer's first frame, crop
    // probes and pass. A tool that seeks early can need one request more or less.
    for (dir, status, least) in [(&dirs[0], 0, 6), (&dirs[1], 65, 3)] {
        let bytes = std::fs::read(dir.join(SOURCE)).unwrap();
        let server = FilmServer::start(bytes.clone(), Behaviour::default());
        let whole = run_manifest(dir, "whole", &["--read-url", &server.url()]);
        assert_eq!(whole.output.status.code(), Some(status), "{}", whole.text());
        let requests = server.requests().len();
        for kind in ["dropped", "refused"] {
            let mut checked = 0;
            for number in 1..=requests {
                let failing = |failure: &str| (kind == failure).then_some(number);
                let behaviour = Behaviour {
                    dropped: failing("dropped"),
                    refused: failing("refused"),
                    ..Behaviour::default()
                };
                let server = FilmServer::start(bytes.clone(), behaviour);
                let name = format!("{kind}-{number}");
                let run = run_manifest(dir, &name, &["--read-url", &server.url()]);
                if server.requests().len() < number {
                    assert_eq!(run.output.status.code(), Some(status), "{}", run.text());
                    continue;
                }
                checked += 1;
                run.assert_no_manifest(1);
                run.assert_no_token();
                let text = run.text();
                let address = format!("http://127.0.0.1:{}", server.port);
                assert!(text.contains(&address), "{name}: {text}");
            }
            assert!(checked >= least, "{kind}: {checked}");
        }
    }
}

/// Writes tools that log their arguments and then do what `scripts` says, and returns their
/// directory. `$REAL` is the tool itself.
#[cfg(unix)]
fn shims(dir: &Path, scripts: &[(&str, &str)]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for (tool, script) in scripts {
        let found = run(Command::new("which").arg(tool));
        let real = String::from_utf8_lossy(&found.stdout).trim().to_owned();
        let text = format!(
            "#!/bin/sh\nREAL='{real}'\nprintf '%s' '{tool}' >> \"$CALLS\"\n\
             for argument in \"$@\"; do printf ' %s' \"$argument\" >> \"$CALLS\"; done\n\
             echo >> \"$CALLS\"\n{script}\n"
        );
        std::fs::write(bin.join(tool), text).unwrap();
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(bin.join(tool), mode).unwrap();
    }
    bin
}

/// A run with `bin` first in `PATH`, and the tools' command lines.
#[cfg(unix)]
fn run_with(bin: &Path, dir: &Path, name: &str, flags: &[&str]) -> (Run, Vec<String>) {
    let calls = dir.join(format!("{name}.calls"));
    let path = std::env::var("PATH").unwrap();
    let output = command(dir, name, flags)
        .env("PATH", format!("{}:{path}", bin.display()))
        .env("CALLS", &calls)
        .output()
        .unwrap();
    let calls = std::fs::read_to_string(&calls).unwrap_or_default();
    // The temp directories carry the process number.
    let calls = calls
        .lines()
        .map(|call| {
            call.split(' ')
                .map(|argument| match argument.split_once("/mkvdovi_") {
                    Some((_, name)) => format!("TEMP/{}", name.rsplit('/').next().unwrap()),
                    None => argument.to_owned(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    (finished(dir, name, output), calls)
}

const RUN: &str = "exec \"$REAL\" \"$@\"";

/// Without the flags the tools get the calls of the versions before them, recorded from the
/// parent of this change; with an address MediaInfo is asked twice, and every reader gets the
/// address.
#[cfg(unix)]
#[test]
fn the_tools_get_the_earlier_calls_without_the_flags_and_the_address_with_them() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let bytes = std::fs::read(short_film(dir)).unwrap();
    let tools = ["mediainfo", "ffprobe", "ffmpeg", "dovi_tool"].map(|tool| (tool, RUN));
    let bin = shims(dir, &tools);
    let (run, calls) = run_with(&bin, dir, "path", &[]);
    assert!(run.output.status.success(), "{}", run.text());
    let expected = [
        "dovi_tool --version",
        "mediainfo --Inform=Video;%HDR_Format%/%HDR_Format_Compatibility% clip.mkv",
        "mediainfo --Output=JSON clip.mkv",
        "mediainfo --Inform=Video;%HDR_Format%/%HDR_Format_Profile%/%HDR_Format_Level% clip.mkv",
        "mediainfo --Inform=Video;%CodecID% clip.mkv",
        "dovi_tool extract-rpu -i clip.mkv -o TEMP/sniff_RPU.bin -l 60",
        "mediainfo --Output=JSON clip.mkv",
        "ffprobe -v quiet -print_format json -select_streams v:0 -show_streams -show_frames -read_intervals %+#1 clip.mkv",
        "mediainfo --Output=JSON clip.mkv",
        "mediainfo --Output=JSON clip.mkv",
    ];
    assert_eq!(calls, expected);

    let server = FilmServer::start(bytes, Behaviour::default());
    let url = server.url();
    let (run, calls) = run_with(&bin, dir, "address", &["--read-url", &url]);
    assert!(run.output.status.success(), "{}", run.text());
    let limits = "-f matroska -protocol_whitelist http,tcp";
    let expected = [
        "dovi_tool --version".to_owned(),
        format!("mediainfo --ParseSpeed=0 --Output=JSON {url}"),
        format!("ffmpeg -hide_banner -loglevel error {limits} -i {url} -map 0:v:0 -c:v copy -frames:v 60 -bsf:v hevc_mp4toannexb -f hevc -y TEMP/sniff_RPU.hevc"),
        "dovi_tool extract-rpu -i TEMP/sniff_RPU.hevc -o TEMP/sniff_RPU.bin -l 60".to_owned(),
        format!("ffprobe -v error -print_format json -select_streams v:0 -show_streams -show_frames -read_intervals %+#1 {limits} {url}"),
        format!("mediainfo --Output=JSON {url}"),
    ];
    assert_eq!(calls, expected);
    run.assert_no_token();
}

/// What only MediaInfo's full answer says: the film is refused as today's admission refuses it, or
/// else the difference is named. No manifest rests on the quick answer.
#[cfg(unix)]
#[test]
fn a_full_answer_that_contradicts_the_quick_one_gives_no_manifest() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let bytes = std::fs::read(short_film(dir)).unwrap();
    let failed = "\"$REAL\" \"$@\"; echo 'E: http://127.0.0.1, end of response' >&2";
    for (name, full, reason) in [
        (
            "failed",
            failed,
            "mediainfo could not read the film through",
        ),
        (
            "hdr10plus",
            r#""$REAL" "$@" | sed 's|"HDR_Format":"SMPTE ST 2086"|"HDR_Format":"SMPTE ST 2094 App 4 / SMPTE ST 2086"|'"#,
            "this file is HDR10+. The player has its own HDR10+ path.",
        ),
        (
            "light",
            // Older versions write "1000 cd/m2".
            r#""$REAL" "$@" | sed 's|"MaxCLL":"1000|"MaxCLL":"1200|'"#,
            "(MaxCLL: 1000 nits at first, 1200 nits in full), so it gets no manifest",
        ),
        (
            "same",
            r#""$REAL" "$@" | sed 's|"FrameRate_Mode":"CFR"|"FrameRate_Mode":"VFR"|'"#,
            "",
        ),
    ] {
        let script = format!("case \"$1\" in --ParseSpeed=0) {RUN};; *) {full};; esac");
        let bin = shims(dir, &[("mediainfo", &script)]);
        let server = FilmServer::start(bytes.clone(), Behaviour::default());
        let live = format!("{name}-live");
        let flags = ["--read-url", &server.url(), "--live-dir", &live];
        let (run, _) = run_with(&bin, dir, name, &flags);
        let text = run.text();
        if reason.is_empty() {
            assert_eq!(run.assert_live().1, [48]);
            continue;
        }
        run.assert_no_manifest(1);
        assert!(text.contains(reason), "{name}: {text}");
        assert!(
            text.contains("Wrote live log"),
            "after the analysis: {text}"
        );
        let line = format!("Live manifest: 0 chunks written to {live}, without the last one.");
        assert_eq!(run.last_line(), line);
        assert_eq!(run.parts().into_keys().collect::<Vec<_>>(), ["header.json"]);
    }
}

/// Everything that `--live-dir` or the address rules out ends the run before the analysis, with no
/// file written and, where no tool may see it, no request made.
#[test]
fn refusals_come_before_the_analysis() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let bytes = std::fs::read(short_film(dir)).unwrap();
    let refused = |name: &str, flags: &[&str], status: i32, reason: &str| {
        let run = run_manifest(dir, name, flags);
        run.assert_no_manifest(status);
        let text = run.text();
        assert!(text.contains(reason), "{flags:?}: {text}");
        assert!(!run.work.exists(), "{flags:?}: {text}");
        run
    };
    std::fs::create_dir(dir.join("used")).unwrap();
    std::fs::write(dir.join("used/chunk-000000.json"), "{}").unwrap();
    refused("a", &["--live-dir", "used"], 1, "is not empty");
    let fast = ["--live-dir", "new", "--analysis-quality", "fast"];
    refused("b", &fast, 1, "skips frames");
    // Neither directory is there yet, so no path can be looked up on the disk.
    let inside = run_manifest(
        dir,
        "e",
        &["--live-dir", "new/live", "--out", "new/live/m.json"],
    );
    inside.assert_no_manifest(1);
    assert!(inside.text().contains("also gets other files of this run"));
    let import = ["--live-dir", "new", "--rpu", "RPU.bin"];
    refused("c", &import, 2, "cannot be used with");
    let far = format!("http://192.0.2.1:80/{TOKEN}");
    let run = refused("d", &["--read-url", &far], 1, "--read-url takes only");
    assert!(!run.text().contains("192.0.2.1"), "{}", run.text());
    run.assert_no_token();
    assert!(!dir.join("new").exists());

    // Not Matroska: nothing may open it, because MediaInfo follows what some formats name.
    let (port, connections) = counted_listener();
    for (name, body) in playlists(port) {
        std::fs::write(dir.join(SOURCE), &body).unwrap();
        let server = FilmServer::start(body.into_bytes(), Behaviour::default());
        let flags = ["--read-url", &server.url()];
        refused(name, &flags, 1, "this file is not Matroska");
        assert!(server.requests().is_empty(), "{name}");
    }
    assert_eq!(*connections.lock().unwrap(), 0);
    std::fs::write(dir.join(SOURCE), bytes).unwrap();
}

/// An analyzer from before P15.7 writes the AU table and does not know the two options: the run is
/// refused before it writes anything, and each flag names the option it needs.
#[cfg(unix)]
#[test]
fn a_manifest_with_an_older_analyzer_refuses_read_url_and_live_dir() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let help = "au-table-v1 l1-sidecar-luminance";
    let analyzers = [
        ("old", help.to_owned()),
        ("reads", format!("{help} --read-url")),
        ("logs", format!("{help} --live-log")),
    ]
    .map(|(name, help)| {
        (
            name,
            conversion::mkvdovi_with_stand_in_analyzer(&dir.path().join(name), &help),
        )
    });
    let bytes = std::fs::read(short_film(dir.path())).unwrap();
    let server = FilmServer::start(bytes, Behaviour::default());
    let url = server.url();
    let read_url = ["--read-url", &url];
    let live_dir = ["--live-dir", "live"];
    for (name, mkvdovi) in &analyzers {
        for (flags, option) in [(read_url, "--read-url"), (live_dir, "--live-log")] {
            if (*name, option) == ("reads", "--read-url")
                || (*name, option) == ("logs", "--live-log")
            {
                continue;
            }
            let output = Command::new(mkvdovi)
                .current_dir(dir.path())
                .args([
                    "manifest",
                    SOURCE,
                    "--hwaccel",
                    "none",
                    "--work-dir",
                    "made",
                ])
                .args(flags)
                .output()
                .unwrap();
            let log = log_of(&output);
            assert_eq!(output.status.code(), Some(1), "{name}: {log}");
            let reason = format!(
                "{} needs an hdr_analyzer_mvp whose --help names {option};",
                flags[0]
            );
            assert!(log.contains(&reason), "{name}: {log}");
            assert!(!dir.path().join("made").exists() && !dir.path().join("live").exists());
            assert!(
                !dir.path().join(name).join("calls").exists(),
                "{name}: {log}"
            );
        }
    }
}

/// A Dolby Vision film and another codec through the address get what they get from the file.
/// `--live-dir` refuses Dolby Vision, unless the film has a final refusal of its own.
#[test]
fn dolby_vision_and_other_codecs_are_judged_through_the_address_as_from_the_file() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let film = |name: &str| dir.join(name).join(SOURCE);
    for cm_version in ["V29", "V40"] {
        std::fs::create_dir(dir.join(cm_version)).unwrap();
        conversion::profile8_source(&dir.join(cm_version), cm_version);
    }
    std::fs::create_dir(dir.join("avc")).unwrap();
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
        .args(["testsrc=s=64x64:r=24", "-frames:v", "24", "-c:v", "libx264"])
        .arg(film("avc")));
    for (name, status, reason) in [
        ("V29", 0, ""),
        ("V40", 65, "already carries CM v4.0 metadata"),
        ("avc", 1, "this file is Unsupported"),
    ] {
        let server = FilmServer::start(std::fs::read(film(name)).unwrap(), Behaviour::default());
        let dir = dir.join(name);
        let file = run_manifest(&dir, "file", &[]);
        let address = run_manifest(&dir, "address", &["--read-url", &server.url()]);
        assert_eq!(file.output.status.code(), Some(status), "{}", file.text());
        assert_eq!(
            address.output.status.code(),
            Some(status),
            "{}",
            address.text()
        );
        let live = run_live(&dir, "live", &["--read-url", &server.url()]);
        if status == 0 {
            assert!(file.manifest() == address.manifest(), "{name}");
            live.assert_live();
            assert!(file.manifest() == live.manifest(), "{name}");
        } else {
            assert_eq!(file.last_line(), address.last_line());
            live.assert_no_manifest(status);
            assert!(live.last_line().contains(reason), "{}", live.text());
            assert!(!live.live.exists() && !live.work.exists());
        }
    }
}

#[test]
fn an_rpu_import_reads_the_film_through_the_address() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let bytes = std::fs::read(short_film(dir)).unwrap();
    let rpu = dir.join("RPU.bin");
    run(Command::new("dovi_tool")
        .arg("extract-rpu")
        .arg("-i")
        .arg(convert(dir, LOOK_OFF))
        .arg("-o")
        .arg(&rpu));
    let file = run_manifest(dir, "file", &["--rpu", "RPU.bin"]);
    assert!(file.output.status.success(), "{}", file.text());
    let server = FilmServer::start(bytes, Behaviour::default());
    let flags = ["--rpu", "RPU.bin", "--read-url", &server.url()];
    let address = run_manifest(dir, "address", &flags);
    assert!(address.output.status.success(), "{}", address.text());
    assert!(address.manifest() == file.manifest());
    address.assert_no_token();
    // MediaInfo in full at the end, after the analyzer.
    assert_eq!(server.requests().last(), Some(&0));
}
