use std::process::Command;

use super::{command_line, Address, Film};
use super::{DIRECT, PROXIES};

const URL: &str = "http://127.0.0.1:8099/s3cret/film.mkv?key=s3cret";

fn arguments(command: &Command) -> Vec<String> {
    command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

/// The table of the analyzer's own test (`hdr_analyzer_mvp/src/media_source_tests.rs`): both sides
/// must take and refuse the same addresses.
#[test]
fn only_loopback_addresses_are_accepted() {
    for (url, shown) in [
        ("http://127.0.0.1:8099/a/b.mkv?c=d", "http://127.0.0.1:8099"),
        ("http://localhost:1/", "http://localhost:1"),
        ("http://[::1]:65535/x", "http://[::1]:65535"),
    ] {
        let address = Address::parse(url).unwrap();
        assert_eq!((address.url(), address.shown.as_str()), (url, shown));
    }
    for url in [
        "https://127.0.0.1:8099/x",
        "file:///etc/passwd",
        "http://127.0.0.1/x",
        "http://127.0.0.1:/x",
        "http://127.0.0.1:0/x",
        "http://127.0.0.1:65536/x",
        "http://127.0.0.1:+80/x",
        "http://127.0.0.1:8099",
        "http://127.0.0.1:8099?x=/",
        "http://127.0.0.2:8099/x",
        "http://0.0.0.0:8099/x",
        "http://example.com:80/x",
        "http://localhost.example.com:80/x",
        "http://127.0.0.1:8099@example.com:80/x",
        "http://user@127.0.0.1:8099/x",
        "http://[::1:80/x",
        "http://::1:80/x",
        "http://127.0.0.1:8099/x y",
        "http://127.0.0.1:8099/x\r\nHost: example.com",
        "HTTP://127.0.0.1:8099/x",
    ] {
        assert!(Address::parse(url).is_none(), "{url}");
    }
}

/// Without an address the tools get the path alone, as they always did.
#[test]
fn the_tools_get_the_path_or_the_address_with_its_restrictions() {
    let mut command = Command::new("ffprobe");
    Film::from("film.mkv").add_to_ffprobe(&mut command);
    assert_eq!(arguments(&command), ["film.mkv"]);
    let mut command = Command::new("ffmpeg");
    Film::from("film.mkv").add_to_ffmpeg(&mut command);
    assert_eq!(arguments(&command), ["-i", "film.mkv"]);

    let address = Address::parse(URL).unwrap();
    let film = Film::new("film.mkv", Some(&address));
    let limits = ["-f", "matroska", "-protocol_whitelist", "http,tcp"];
    let mut command = Command::new("ffprobe");
    film.add_to_ffprobe(&mut command);
    assert_eq!(arguments(&command), [&limits[..], &[URL]].concat());
    let mut command = Command::new("ffmpeg");
    film.add_to_ffmpeg(&mut command);
    assert_eq!(arguments(&command), [&limits[..], &["-i", URL]].concat());
}

/// The lines are what MediaInfo 26.01 and FFmpeg 9.0.2 print when the connection ends in the middle
/// of a film. Both then exit with status 0 and an answer that looks whole.
#[cfg(unix)]
#[test]
fn a_tool_that_reports_a_failed_read_gives_no_answer_whatever_its_status() {
    let run = |script: &str| {
        let address = Address::parse(URL).unwrap();
        let answer = address.run(Command::new("sh").args(["-c", script]));
        (answer.ok(), address.failure().map(str::to_owned))
    };
    for script in [
        "echo answer; echo 'E: http://127.0.0.1:8099/s3cret/film.mkv, end of response with 12977 bytes missing' >&2",
        "echo answer; echo '[http @ 0xafd1] Stream ends prematurely at 9000, should be 21977' >&2",
        "echo answer; echo 'first'>&2; echo '[tcp @ 0xb5d7] Connection to tcp://127.0.0.1:9 failed' >&2",
        "echo answer; echo '[matroska,webm @ 0xc0de] File ended prematurely at pos. 297 (0x129)' >&2",
        "echo answer; echo '[in#0/matroska,webm @ 0xc0de] File ended prematurely' >&2",
        "echo answer; exit 1",
    ] {
        let failure = "sh could not read the film through http://127.0.0.1:8099";
        assert_eq!(run(script), (None, Some(failure.to_owned())), "{script}");
    }
    // What a decoder says about the film itself is no failed read.
    let said = "echo answer; echo '[hevc @ 0xafd1] Could not find ref with POC 4' >&2";
    assert_eq!(run(said), (Some("answer\n".to_owned()), None));
}

/// A probe that never ran proves nothing about the film either: without FFmpeg there is no check for
/// unlabelled Dolby Vision.
#[test]
fn a_tool_that_cannot_be_started_is_a_failure_too() {
    let address = Address::parse(URL).unwrap();
    assert!(address
        .run(&mut Command::new("/nonexistent/ffmpeg"))
        .is_err());
    let failure = address.failure().unwrap();
    assert!(
        failure.starts_with("/nonexistent/ffmpeg could not be started ("),
        "{failure}"
    );
}

#[cfg(unix)]
#[test]
fn no_proxy_setting_of_the_user_reaches_a_tool() {
    let address = Address::parse(URL).unwrap();
    let mut command = Command::new("sh");
    command.args(["-c", "env"]).env("KEPT", "yes");
    for proxy in PROXIES {
        command.env(proxy, "http://192.0.2.1:3128");
    }
    command.env("no_proxy", "").env("NO_PROXY", "192.0.2.2");
    let environment = address.run(&mut command).unwrap();
    assert!(environment.contains("KEPT=yes"));
    assert!(!environment.contains("192.0.2."), "{environment}");
    let direct = environment.lines().filter(|line| line.ends_with(DIRECT));
    assert_eq!(direct.count(), 2, "{environment}");
}

#[test]
fn the_first_failure_stays() {
    let address = Address::parse(URL).unwrap();
    assert_eq!(address.failure(), None);
    address.fail("mediainfo");
    address.fail("ffprobe");
    let first = "mediainfo could not read the film through http://127.0.0.1:8099";
    assert_eq!(address.failure(), Some(first));
}

#[test]
fn a_log_names_an_address_by_host_and_port_only() {
    let mut command = Command::new("hdr_analyzer_mvp");
    command.args(["a film.mkv", "-o", "out"]);
    assert_eq!(command_line(&command), format!("{command:?}"));

    command.args(["--read-url", URL, "--live-log", "x"]);
    assert_eq!(
        command_line(&command),
        r#""hdr_analyzer_mvp" "a film.mkv" "-o" "out" "--read-url" "http://127.0.0.1:8099" "--live-log" "x""#
    );
    // A quote in the address is escaped in the line.
    let mut command = Command::new("hdr_analyzer_mvp");
    command.args(["--read-url", "http://127.0.0.1:8099/s3\"cret"]);
    assert!(!command_line(&command).contains("cret"));
}
