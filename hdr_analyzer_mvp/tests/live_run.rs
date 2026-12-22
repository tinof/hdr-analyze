//! `--live-log` and `--read-url` on real Matroska files (ROADMAP P15.7).
//!
//! The oracle for the live log is the sidecar and the AU table of the same run, which the offline
//! path writes after the last frame; both must also equal those of a run without the two flags.
//! Skipped (with a message) when ffmpeg with libx265 or mkvmerge is missing; CI installs both.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use assert_cmd::prelude::*;
use serde_json::{json, Value};

#[path = "support/range_server.rs"]
mod range_server;
use range_server::{Behaviour, RangeServer, TOKEN};

#[allow(deprecated)]
fn analyzer_cmd() -> Command {
    Command::cargo_bin("hdr_analyzer_mvp").expect("Failed to find hdr_analyzer_mvp binary")
}

fn missing_prerequisite() -> Option<String> {
    for (tool, arg) in [("ffmpeg", "-version"), ("mkvmerge", "--version")] {
        if Command::new(tool).arg(arg).output().is_err() {
            return Some(format!("{tool} not found in PATH"));
        }
    }
    let encoders = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .ok()?;
    if !String::from_utf8_lossy(&encoders.stdout).contains("libx265") {
        return Some("ffmpeg has no libx265 encoder".into());
    }
    None
}

macro_rules! require_tools {
    () => {
        if let Some(reason) = missing_prerequisite() {
            eprintln!("Skipping live run test: {reason}");
            return;
        }
    };
}

fn run_tool(command: &mut Command) {
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("failed to start {command:?}: {error}"));
    assert!(
        output.status.success(),
        "{command:?} failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The luma level of each shot and its first frame. 40 and 46 are closer than the minimum scene
/// length of 12, and 100 and 118 than one of 24.
const SHOTS: [(u32, u32); 7] = [
    (0, 150),
    (40, 300),
    (46, 700),
    (100, 250),
    (118, 600),
    (150, 180),
    (186, 500),
];
const FRAMES: u32 = 240;

fn luma(size: &str, extra: &str) -> String {
    let levels: Vec<String> = SHOTS
        .iter()
        .enumerate()
        .map(|(index, &(first, level))| {
            let next = SHOTS.get(index + 1).map_or(FRAMES, |shot| shot.0);
            format!("{level}*between(N\\,{first}\\,{})", next - 1)
        })
        .collect();
    format!(
        "nullsrc=s={size}:r=24,format=yuv420p10le,geq=lum='{extra}({}+mod(X*3+N*7\\,40)+random(1)*60)':cb='512':cr='512'",
        levels.join("+")
    )
}

/// A muxed 10-bit HEVC clip with B-frames.
fn clip(dir: &Path, name: &str, source: &str, frames: u32, transfer: &str, gop: &str) -> PathBuf {
    let raw = dir.join(format!("{name}.hevc"));
    run_tool(
        Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(source)
            .args(["-frames:v", &frames.to_string(), "-c:v", "libx265"])
            .args(["-preset", "ultrafast", "-crf", "12", "-x265-params"])
            .arg(format!(
                "log-level=error:{gop}:bframes=3:b-adapt=0:scenecut=0:colorprim=bt2020:\
                 transfer={transfer}:colormatrix=bt2020nc:range=limited:repeat-headers=1"
            ))
            .args(["-pix_fmt", "yuv420p10le", "-f", "hevc", "-y"])
            .arg(&raw),
    );
    let out = dir.join(format!("{name}.mkv"));
    run_tool(
        Command::new("mkvmerge")
            .arg("-q")
            .arg("-o")
            .arg(&out)
            .arg(&raw),
    );
    out
}

const GOP: &str = "keyint=24:min-keyint=24";

fn pq_clip(dir: &Path) -> PathBuf {
    clip(dir, "pq", &luma("128x72", ""), FRAMES, "smpte2084", GOP)
}

/// The outputs of one run, in a directory of their own.
struct Run {
    dir: PathBuf,
    output: Output,
}

impl Run {
    fn bytes(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }
    fn json(&self, name: &str) -> Value {
        serde_json::from_slice(&self.bytes(name)).unwrap()
    }
    fn log(&self) -> Vec<Value> {
        read_log(&self.dir.join(LOG))
    }
    fn text(&self) -> String {
        [&self.output.stdout[..], &self.output.stderr[..]]
            .map(|text| String::from_utf8_lossy(text).into_owned())
            .concat()
    }
    /// The measurements and the table are those of `other`, byte for byte.
    fn assert_same_outputs(&self, other: &Run) {
        assert!(self.output.status.success(), "{}", self.text());
        for name in OUTPUTS {
            assert!(self.bytes(name) == other.bytes(name), "{name} differs");
        }
    }
    fn assert_no_outputs(&self) {
        assert!(!self.output.status.success(), "{}", self.text());
        for name in OUTPUTS {
            assert!(!self.dir.join(name).exists(), "{name}: {}", self.text());
        }
    }
}

const OUTPUTS: [&str; 3] = ["m.bin", "m.bin.l1.json", "m.bin.au.json"];
const LOG: &str = "live.jsonl";

/// Complete lines only, as a reader of a growing log takes them.
fn read_log(path: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

const PROXIES: [&str; 4] = ["http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"];

fn command(input: &Path, name: &str, flags: &[&str]) -> (PathBuf, Command) {
    let dir = input.with_extension(name);
    std::fs::create_dir_all(&dir).unwrap();
    let mut command = analyzer_cmd();
    command.arg(input).arg("-o").arg(dir.join("m.bin"));
    command.args(flags);
    // The client must not need these.
    for proxy in PROXIES {
        command.env(proxy, "http://127.0.0.1:9");
    }
    (dir, command)
}

fn analyze(input: &Path, name: &str, flags: &[&str]) -> Run {
    let (dir, mut command) = command(input, name, flags);
    let output = command.output().unwrap();
    Run { dir, output }
}

/// The same run without and with the live log.
fn with_and_without_log(input: &Path, name: &str, flags: &[&str]) -> (Run, Run) {
    let flags = [flags, &["--au-table"]].concat();
    let plain = analyze(input, &format!("{name}-plain"), &flags);
    let log = input.with_extension(format!("{name}-live")).join(LOG);
    let live = [&flags[..], &["--live-log", log.to_str().unwrap()]].concat();
    let live = analyze(input, &format!("{name}-live"), &live);
    live.assert_same_outputs(&plain);
    (plain, live)
}

/// Everything the log says, against the sidecar and the table of the run. Returns the first frame
/// of every shot.
fn assert_log_matches(run: &Run) -> Vec<u64> {
    let (log, sidecar, table) = (
        run.log(),
        run.json("m.bin.l1.json"),
        run.json("m.bin.au.json"),
    );
    let of = |kind: &str| -> Vec<Value> {
        let records = log.iter().filter(|record| record["record"] == kind);
        records.cloned().collect()
    };

    // The start record: the first line, and all of the two files that is fixed by then.
    let start = &log[0];
    assert_eq!(start["record"], "start");
    assert_eq!(start["format"], "hdr-analyze.live-log");
    assert_eq!(start["version"], 1);
    for key in [
        "analyzer_version",
        "source",
        "track",
        "leading_skipped",
        "scene",
    ] {
        assert_eq!(start[key], table[key], "{key}");
    }
    assert_eq!(start["au_table_version"], table["version"]);
    let mut head = sidecar.clone();
    for total in ["scenes", "frames", "light_level"] {
        head.as_object_mut().unwrap().remove(total);
    }
    head["source"]
        .as_object_mut()
        .unwrap()
        .remove("stream_frames");
    assert_eq!(start["sidecar"], head);

    // The rows, joined, are the table's.
    let mut rows = json!({"count": 0, "pts_first": null, "pts_delta": [], "size": [], "non_picture": [], "irap_crc32": []});
    let mut last_pts = 0;
    for aus in of("aus") {
        assert_eq!(aus["start"], rows["count"]);
        let first = aus["pts_first"].as_i64().unwrap();
        if rows["count"] == 0 {
            rows["pts_first"] = json!(first);
        } else {
            rows["pts_delta"]
                .as_array_mut()
                .unwrap()
                .push(json!(first - last_pts));
        }
        let deltas = aus["pts_delta"].as_array().unwrap();
        last_pts = first
            + deltas
                .iter()
                .map(|delta| delta.as_i64().unwrap())
                .sum::<i64>();
        assert_eq!(aus["count"], aus["size"].as_array().unwrap().len());
        rows["count"] = json!(rows["count"].as_u64().unwrap() + aus["count"].as_u64().unwrap());
        for key in ["pts_delta", "size", "non_picture", "irap_crc32"] {
            let more = aus[key].as_array().unwrap().clone();
            rows[key].as_array_mut().unwrap().extend(more);
        }
    }
    assert_eq!(rows, table["aus"]);

    // The shots are the sidecar's scenes, with their part of the per-frame light levels.
    let shots = of("shot");
    let scenes: Vec<&Value> = shots.iter().map(|shot| &shot["scene"]).collect();
    assert_eq!(json!(scenes), sidecar["scenes"]);
    let light: Vec<Value> = shots
        .iter()
        .filter_map(|shot| shot.get("luminance_nits"))
        .flat_map(|light| light.as_array().unwrap().clone())
        .collect();
    match sidecar["frames"].get("luminance_nits") {
        Some(expected) => assert_eq!(json!(light), *expected),
        None => assert!(light.is_empty()),
    }

    // Every picture up to a shot's end is there before the shot.
    let leading = table["leading_skipped"].as_u64().unwrap();
    let mut known = 0;
    for record in &log {
        match record["record"].as_str().unwrap() {
            "aus" => known += record["count"].as_u64().unwrap(),
            "shot" => assert!(known > record["scene"]["end"].as_u64().unwrap() + leading),
            _ => {}
        }
    }

    let end = log.last().unwrap();
    assert_eq!(end["record"], "end");
    assert_eq!(end["aus"], table["aus"]["count"]);
    assert_eq!(end["stream_frames"], sidecar["source"]["stream_frames"]);
    assert_eq!(end["shots"], shots.len());
    assert_eq!(end["sidecar_sha256"], table["sidecar_sha256"]);
    assert_eq!(of("start").len() + of("end").len() + of("stopped").len(), 2);
    let starts = shots.iter().map(|shot| shot["scene"]["start"].as_u64());
    starts.map(Option::unwrap).collect()
}

#[test]
fn live_shots_are_the_scenes_of_the_sidecar() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let pq = pq_clip(dir.path());
    let hlg = clip(
        dir.path(),
        "hlg",
        &luma("128x72", ""),
        FRAMES,
        "arib-std-b67",
        GOP,
    );
    for (input, transfer) in [(&pq, "PQ (SMPTE 2084)"), (&hlg, "HLG (ARIB STD-B67)")] {
        let (_, run) = with_and_without_log(input, "min12", &["--no-crop"]);
        let starts = assert_log_matches(&run);
        assert_eq!(starts[2..], [100, 118, 150, 186], "{transfer}: {starts:?}");
        assert!([40, 46].contains(&starts[1]), "{transfer}: {starts:?}");
        let source = &run.log()[0]["sidecar"]["source"];
        assert_eq!(source["transfer_function"], transfer);

        let long = ["--no-crop", "--min-scene-length", "24"];
        let (_, run) = with_and_without_log(input, "min24", &long);
        let longer = assert_log_matches(&run);
        assert!(longer.len() == starts.len() - 1, "{transfer}: {longer:?}");
    }
}

#[test]
fn leading_pictures_keep_their_place_in_the_log() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    // The source of tests/au_table.rs that gives x265 RASL pictures.
    let step = "nullsrc=s=256x144:r=24,format=yuv420p10le,\
                geq=lum='if(lt(N\\,60)\\,200\\,700)+mod(X+N\\,32)':cb='512':cr='512'";
    let gop = "keyint=24:min-keyint=24:open-gop=1";
    let full = clip(dir.path(), "full", step, 120, "smpte2084", gop);
    let cut = dir.path().join("cut.mkv");
    run_tool(
        Command::new("mkvmerge")
            .args(["-q", "--split", "parts:00:00:01-00:00:10", "-o"])
            .arg(&cut)
            .arg(&full),
    );
    let (_, run) = with_and_without_log(&cut, "open", &["--no-crop"]);
    assert!(assert_log_matches(&run).len() >= 2);
    assert!(run.log()[0]["leading_skipped"].as_u64().unwrap() > 0);
}

/// Without crop probes the crop comes from the first frame that is bright enough.
#[test]
fn a_black_opening_delays_the_log_until_the_crop_is_known() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    // Black up to frame 99, then a picture with bars above and below.
    let mask = "64+between(Y\\,16\\,79)*gte(N\\,100)*";
    let source = luma("160x96", mask);
    let input = clip(dir.path(), "black", &source, 170, "smpte2084", GOP);
    let (_, run) = with_and_without_log(&input, "crop", &["--crop-probes", "0"]);
    assert_log_matches(&run);
    let crop = &run.log()[0]["sidecar"]["crop"];
    assert!(crop["height"].as_u64().unwrap() < 96, "{crop}");
    // The rows up to the first bright frame went out together.
    assert!(run.log()[1]["count"].as_u64().unwrap() >= 100);
}

#[test]
fn a_log_that_cannot_be_written_leaves_the_run_alone() {
    require_tools!();
    if !Path::new("/dev/full").exists() {
        // Linux has it; elsewhere src/live_log_tests.rs covers the rest of the writer.
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let input = pq_clip(dir.path());
    let flags = ["--no-crop", "--au-table"];
    let plain = analyze(&input, "plain", &flags);
    let full = [&flags[..], &["--live-log", "/dev/full"]].concat();
    let full = analyze(&input, "full", &full);
    full.assert_same_outputs(&plain);
    assert!(full.text().contains("The analysis goes on"));
}

#[test]
fn a_refused_run_touches_nothing() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let input = pq_clip(dir.path());
    let film = std::fs::read(&input).unwrap();
    let log = input.with_extension("refused").join(LOG);
    let (log, own) = (log.to_str().unwrap(), input.to_str().unwrap());
    let sidecar = input.with_extension("refused").join("m.bin.l1.json");
    for (flags, reason) in [
        (&["--live-log", log][..], "--au-table"),
        (
            &["--au-table", "--live-log", log, "--sample-rate", "2"],
            "--sample-rate 1",
        ),
        (
            &["--au-table", "--live-log", log, "--peak-domain", "luma"],
            "the histogram99 peak",
        ),
        (&["--au-table", "--live-log", own], "--live-log"),
        (
            &["--au-table", "--live-log", sidecar.to_str().unwrap()],
            "is the L1 sidecar",
        ),
        (
            &["--read-url", "http://example.com:80/s3cret-token"],
            "--read-url takes only",
        ),
    ] {
        let run = analyze(&input, "refused", flags);
        run.assert_no_outputs();
        let text = run.text();
        assert!(text.contains(reason), "{flags:?}: {text}");
        assert!(
            !text.contains(TOKEN) && !text.contains("example.com"),
            "{text}"
        );
        assert!(!Path::new(log).exists(), "{flags:?}");
    }
    assert!(std::fs::read(&input).unwrap() == film);
}

/// With the crop probes: they and the first-frame check have connections of their own.
#[test]
fn a_run_through_the_address_gives_the_same_files() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let source = luma("160x96", "64+between(Y\\,16\\,79)*");
    let input = clip(dir.path(), "bars", &source, FRAMES, "smpte2084", GOP);
    let film = std::fs::read(&input).unwrap();
    let (plain, live) = with_and_without_log(&input, "path", &[]);
    let slow = Some((film.len() / 40, Duration::from_millis(5)));
    for (name, pace) in [("fast", None), ("slow", slow)] {
        let server = RangeServer::start(
            film.clone(),
            Behaviour {
                pace,
                ..Behaviour::default()
            },
        );
        let log = input.with_extension(name).join(LOG);
        let url = server.url();
        let flags = ["--au-table", "--read-url", &url, "--live-log"];
        let flags = [&flags[..], &[log.to_str().unwrap()]].concat();
        let run = analyze(&input, name, &flags);
        run.assert_same_outputs(&plain);
        assert_log_matches(&run);
        let shots = |run: &Run| -> Vec<Value> {
            let shots = run
                .log()
                .into_iter()
                .filter(|line| line["record"] == "shot");
            shots.collect()
        };
        assert_eq!(shots(&run), shots(&live));
        // Everything was read through the address: three openings at least, and far reads.
        let requests = server.requests();
        assert!(requests.iter().filter(|&&start| start == 0).count() >= 3);
        assert!(requests.iter().any(|&start| start > film.len() / 2));
        assert!(run
            .text()
            .contains(&format!("http://127.0.0.1:{}", server.port)));
        assert!(!run.text().contains(TOKEN), "{}", run.text());

        // Any request that fails ends the run, also one that FFmpeg would hide: without its
        // answer a crop probe would look elsewhere, and the crop could differ.
        let failing = if pace.is_none() { requests.len() } else { 0 };
        for failed in 1..=failing {
            let server = RangeServer::start(
                film.clone(),
                Behaviour {
                    dropped: Some(failed..=failed),
                    ..Behaviour::default()
                },
            );
            let run = analyze(&input, "dropped", &["--read-url", &server.url()]);
            run.assert_no_outputs();
            assert_eq!(server.requests().len(), failed, "nothing follows a failure");
            assert!(
                run.text()
                    .contains("the connection ended in the response head"),
                "{}",
                run.text()
            );
        }

        let only = analyze(&input, "only", &["--au-table-only", "--read-url", &url]);
        assert!(only.output.status.success(), "{}", only.text());
        let (table, full) = (only.json("m.bin.au.json"), plain.json("m.bin.au.json"));
        assert_eq!(table["aus"], full["aus"]);
        assert_eq!(table["source"], full["source"]);
    }
}

/// The most important case: half a film must never look like a whole one.
#[test]
fn a_connection_that_ends_short_fails_the_run() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let input = pq_clip(dir.path());
    let film = std::fs::read(&input).unwrap();
    // What the first 60 % alone would give: a table that looks complete.
    let part = dir.path().join("part.mkv");
    std::fs::write(&part, &film[..film.len() * 3 / 5]).unwrap();
    let short = analyze(&part, "part", &["--no-crop", "--au-table"]);
    assert!(short.output.status.success(), "{}", short.text());
    let count = short.json("m.bin.au.json")["aus"]["count"].as_u64();
    assert!((60..200).contains(&count.unwrap()), "{count:?}");

    let log = input.with_extension("cut").join(LOG);
    let log = log.to_str().unwrap();
    let live = ["--no-crop", "--au-table", "--live-log", log];
    for (flags, behaviour) in [
        (
            &live[..],
            Behaviour {
                cut_at: Some(film.len() * 3 / 5),
                ..Behaviour::default()
            },
        ),
        (
            &["--no-crop", "--au-table-only"],
            Behaviour {
                cut_at: Some(film.len() * 3 / 5),
                ..Behaviour::default()
            },
        ),
        // One byte short.
        (
            &live[..],
            Behaviour {
                cut_at: Some(film.len() - 1),
                ..Behaviour::default()
            },
        ),
    ] {
        let server = RangeServer::start(film.clone(), behaviour);
        let url = server.url();
        let run = analyze(&input, "cut", &[flags, &["--read-url", &url]].concat());
        run.assert_no_outputs();
        let text = run.text();
        assert!(
            text.contains("Reading the input through http://127.0.0.1:")
                && text.contains(" failed at byte "),
            "{text}"
        );
        assert!(!text.contains(TOKEN), "{text}");
        if flags.contains(&"--live-log") && Path::new(log).exists() {
            // What the log gave out before stays true, and it does not end as a whole one.
            let lines = read_log(Path::new(log));
            assert_eq!(lines.last().unwrap()["record"], "stopped", "{lines:?}");
            std::fs::remove_file(log).unwrap();
        }
    }
}

#[test]
fn an_address_that_serves_another_file_is_refused() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let input = pq_clip(dir.path());
    let mut film = std::fs::read(&input).unwrap();
    film.push(0);
    let server = RangeServer::start(film, Behaviour::default());
    let run = analyze(&input, "other", &["--no-crop", "--read-url", &server.url()]);
    run.assert_no_outputs();
    assert!(run.text().contains("the server answered with the range"));
}

/// The film comes from outside, and FFmpeg picks the format by content. A playlist under the name
/// of a film must not make it open what the playlist names. Without the reader's whitelists FFmpeg
/// connects for the DASH body and waits on a socket for the SDP one.
#[test]
fn a_playlist_behind_the_address_opens_nothing() {
    let nested = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = nested.local_addr().unwrap().port();
    let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = std::sync::Arc::clone(&connections);
    std::thread::spawn(move || {
        for _connection in nested.incoming().flatten() {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    let hls = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:10\n#EXTINF:10.0,\n\
         http://127.0.0.1:{port}/a.ts\n#EXT-X-ENDLIST\n"
    );
    let dash = format!(
        "<?xml version=\"1.0\"?>\n<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" \
         profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\" type=\"static\" \
         mediaPresentationDuration=\"PT10S\" minBufferTime=\"PT2S\"><Period><AdaptationSet \
         mimeType=\"video/mp4\"><Representation id=\"1\" bandwidth=\"1000\" codecs=\"hvc1\" \
         width=\"64\" height=\"64\"><BaseURL>http://127.0.0.1:{port}/v.mp4</BaseURL>\
         <SegmentBase indexRange=\"0-100\"><Initialization range=\"0-100\"/></SegmentBase>\
         </Representation></AdaptationSet></Period></MPD>\n"
    );
    let concat = format!("ffconcat version 1.0\nfile http://127.0.0.1:{port}/a.mkv\n");
    let sdp = "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\ns=x\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\n\
               m=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n";
    // A container FFmpeg reads without opening anything else: only Matroska is allowed.
    let mut wav = b"RIFF\x24\x10\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\0\x10\0\0".to_vec();
    wav.resize(44 + 4096, 128);

    let dir = tempfile::tempdir().unwrap();
    for (name, body) in [
        ("dash", dash.into_bytes()),
        ("sdp", sdp.into()),
        ("hls", hls.into_bytes()),
        ("concat", concat.into_bytes()),
        ("wav", wav),
    ] {
        let input = dir.path().join(format!("{name}.mkv"));
        std::fs::write(&input, &body).unwrap();
        let server = RangeServer::start(body, Behaviour::default());
        let (run_dir, mut command) = command(&input, name, &["--read-url", &server.url()]);
        // A proxy would take the connection that this test counts.
        for proxy in PROXIES {
            command.env_remove(proxy);
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > Duration::from_secs(60) {
                child.kill().unwrap();
                panic!("{name}: the run waits for something the body names");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let run = Run {
            output: child.wait_with_output().unwrap(),
            dir: run_dir,
        };
        let opened = connections.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(opened, 0, "{name}: {}", run.text());
        run.assert_no_outputs();
        let text = run.text();
        assert!(
            text.contains("--read-url reads only Matroska files"),
            "{name}: {text}"
        );
    }
}

/// The purpose of both flags: shots of a file whose rest has not arrived yet.
#[test]
fn final_shots_come_out_while_the_file_is_still_arriving() {
    require_tools!();
    let dir = tempfile::tempdir().unwrap();
    let input = pq_clip(dir.path());
    let film = std::fs::read(&input).unwrap();
    let plain = analyze(&input, "plain", &["--no-crop", "--au-table"]);
    let server = RangeServer::start(
        film.clone(),
        Behaviour {
            hold_at: Some(film.len() * 4 / 5),
            ..Behaviour::default()
        },
    );
    let log = input.with_extension("held").join(LOG);
    let url = server.url();
    let flags = ["--no-crop", "--au-table", "--read-url", &url, "--live-log"];
    let flags = [&flags[..], &[log.to_str().unwrap()]].concat();
    let (run_dir, mut command) = command(&input, "held", &flags);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let shots = || {
        let shots = read_log(&log).into_iter();
        shots.filter(|line| line["record"] == "shot").count()
    };
    let started = Instant::now();
    while shots() < 3 {
        assert!(child.try_wait().unwrap().is_none(), "the run ended early");
        assert!(started.elapsed() < Duration::from_secs(300), "no shots yet");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!run_dir.join("m.bin").exists());
    server.release();
    let run = Run {
        output: child.wait_with_output().unwrap(),
        dir: run_dir,
    };
    run.assert_same_outputs(&plain);
    assert_log_matches(&run);
}
