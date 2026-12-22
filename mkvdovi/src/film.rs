//! A film and where its bytes are read: from its file, or with `mkvdovi manifest --read-url` from a
//! loopback address that serves the same file while it is still arriving (ROADMAP P15.8). On the
//! path, bytes that have not arrived read as zeros. So with an address every tool that reads the
//! film's content gets the address, and the path stands only for the name, the size and the first
//! and last MiB.
//!
//! A read through the address that fails must never pass for a fact about the film. MediaInfo and
//! FFmpeg both go on after one and can end with status 0 and half an answer, so [`Address::run`]
//! also reads what they print about it. The address keeps the first failure, and the manifest run
//! asks for it before it acts on an answer.
//!
//! The film comes from outside, and FFmpeg picks the format by content: a playlist under the film's
//! name would make it open the addresses the playlist names. [`RESTRICTIONS`] prevent that.
//! MediaInfo has no such options, so the caller checks first that the file is Matroska.

use std::process::{Command, Stdio};
use std::sync::OnceLock;

use anyhow::{bail, Result};
use serde_json::Value;

/// What a refused `--read-url` may be instead: the analyzer's rule (`hdr_analyzer_mvp`
/// `media_source.rs`, `LoopbackUrl`).
pub const READ_URL_RULE: &str = "--read-url takes only http://127.0.0.1:PORT/..., http://localhost:PORT/... or http://[::1]:PORT/...";

/// The input options of ffmpeg and ffprobe for an address: only the Matroska demuxer, and nothing
/// but the address's own connection.
const RESTRICTIONS: [&str; 4] = ["-f", "matroska", "-protocol_whitelist", "http,tcp"];

/// Proxy settings. The user's would send the reads of an address away from this machine, and FFmpeg
/// and MediaInfo follow a redirect to any host. So each gets [`NO_PROXY_THERE`], and only the
/// loopback names of [`Address::parse`] go without a proxy.
const PROXIES: [&str; 6] = [
    "http_proxy",
    "HTTP_PROXY",
    "https_proxy",
    "HTTPS_PROXY",
    "all_proxy",
    "ALL_PROXY",
];
/// Nothing can listen on port 0, so a connection through this proxy fails at once.
const NO_PROXY_THERE: &str = "http://127.0.0.1:0";
const DIRECT: &str = "127.0.0.1,localhost,::1,[::1]";

/// How the lines begin in which MediaInfo and FFmpeg report a read that failed.
const FAILED_READ: [&str; 3] = ["E: ", "[http @", "[tcp @"];

/// What FFmpeg's Matroska demuxer says when its bytes end too soon. It is the only sign of a request
/// that the server answered with an error.
const ENDED_EARLY: &str = "File ended prematurely";

/// A film's path and, when it is read through one, its address.
#[derive(Debug, Clone, Copy)]
pub struct Film<'a> {
    path: &'a str,
    address: Option<&'a Address>,
}

impl<'a> From<&'a str> for Film<'a> {
    /// The film in the file at `path`.
    fn from(path: &'a str) -> Self {
        Self {
            path,
            address: None,
        }
    }
}

impl<'a> Film<'a> {
    pub fn new(path: &'a str, address: Option<&'a Address>) -> Self {
        Self { path, address }
    }

    pub fn path(self) -> &'a str {
        self.path
    }

    pub fn address(self) -> Option<&'a Address> {
        self.address
    }

    /// Adds the film to an ffprobe command as its input.
    pub fn add_to_ffprobe(self, command: &mut Command) {
        match self.address {
            None => command.arg(self.path),
            Some(address) => command.args(RESTRICTIONS).arg(&address.url),
        };
    }

    /// Adds the film to an ffmpeg command as its next input.
    pub fn add_to_ffmpeg(self, command: &mut Command) {
        match self.address {
            None => command.arg("-i").arg(self.path),
            Some(address) => command.args(RESTRICTIONS).arg("-i").arg(&address.url),
        };
    }
}

/// A loopback address that serves the film, and what was learned through it.
#[derive(Debug)]
pub struct Address {
    url: String,
    /// The address as messages show it: host and port only, because the path can hold a secret.
    shown: String,
    /// MediaInfo's quick answer, asked for once; `None` when it could not be read.
    pub(crate) quick_mediainfo: OnceLock<Option<Value>>,
    /// MediaInfo's full answer, which replaces the quick one once the whole film is there.
    pub(crate) full_mediainfo: OnceLock<Value>,
    failure: OnceLock<String>,
}

impl Address {
    /// `None` when `url` is not a loopback address ([`READ_URL_RULE`]).
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.strip_prefix("http://")?;
        let (authority, target) = rest.split_at(rest.find('/')?);
        let (host, port) = authority.rsplit_once(':')?;
        if !["127.0.0.1", "localhost", "[::1]"].contains(&host) {
            return None;
        }
        // `u16::from_str` would take a leading `+`.
        if !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let port = port.parse::<u16>().ok().filter(|&port| port != 0)?;
        target
            .bytes()
            .all(|byte| byte.is_ascii_graphic())
            .then(|| Self {
                url: url.to_owned(),
                shown: format!("http://{host}:{port}"),
                quick_mediainfo: OnceLock::new(),
                full_mediainfo: OnceLock::new(),
                failure: OnceLock::new(),
            })
    }

    /// The whole address, for a tool's command line only.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Runs a tool that reads the address, and returns what it printed. A tool that does not start,
    /// fails or reports a failed read is recorded.
    pub fn run(&self, command: &mut Command) -> Result<String> {
        let tool = command.get_program().to_string_lossy().into_owned();
        for proxy in PROXIES {
            command.env(proxy, NO_PROXY_THERE);
        }
        for direct in ["no_proxy", "NO_PROXY"] {
            command.env(direct, DIRECT);
        }
        let output = match command.stdin(Stdio::null()).output() {
            Ok(output) => output,
            Err(error) => bail!(self.record(format!("{tool} could not be started ({error})"))),
        };
        let failed_read = String::from_utf8_lossy(&output.stderr).lines().any(|line| {
            line.contains(ENDED_EARLY) || FAILED_READ.iter().any(|start| line.starts_with(start))
        });
        match String::from_utf8(output.stdout) {
            Ok(text) if output.status.success() && !failed_read => Ok(text),
            _ => bail!(self.fail(&tool)),
        }
    }

    /// Records that `tool` could not read the film, and returns that as a message. The first
    /// failure stays.
    pub fn fail(&self, tool: &str) -> String {
        self.record(format!(
            "{tool} could not read the film through {}",
            self.shown
        ))
    }

    fn record(&self, reason: String) -> String {
        self.failure.get_or_init(|| reason.clone());
        reason
    }

    /// The first read that failed so far.
    pub fn failure(&self) -> Option<&str> {
        self.failure.get().map(String::as_str)
    }
}

/// `command` as a log names it: an address after `--read-url` only with its host and port.
pub fn command_line(command: &Command) -> String {
    let line = format!("{command:?}");
    let url = command
        .get_args()
        .skip_while(|argument| *argument != "--read-url")
        .nth(1);
    match url {
        Some(url) => {
            let address = url.to_str().and_then(Address::parse);
            let shown = address.map_or_else(|| "...".to_owned(), |address| address.shown);
            line.replace(&format!("{url:?}"), &format!("{shown:?}"))
        }
        None => line,
    }
}

#[cfg(test)]
mod tests;
