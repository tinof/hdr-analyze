//! Where FFmpeg reads the input: the file, or with `--read-url` a loopback address that serves the
//! same file, which may still be arriving. The file's name, size and hashes always come from the
//! path.
//!
//! A read that fails must fail the run. FFmpeg does not guarantee that: ffmpeg-next's `packets()`
//! ends at any read error as it does at the end of the file, and the Matroska demuxer goes on
//! after a request that failed inside a seek, without its index or with other packets. Half a film
//! would then get measurements and an AU table that look complete. So the bytes come from the
//! small range reader below, not from FFmpeg's HTTP client. It keeps the first failure, and
//! [`MediaSource::next_packet`] and [`MediaSource::check`] report it whatever FFmpeg made of it.
//! It follows no redirect and no proxy setting, so nothing leaves the machine.
//!
//! The bytes come from outside and FFmpeg picks the format by content, so a playlist under the
//! film's name (DASH, SDP) would make it open the addresses and files the playlist names. FFmpeg
//! limits that for a file it opens itself, and not at all for a reader. [`RESTRICTIONS`] do.
//!
//! Every [`MediaSource::open`] has a connection of its own, and any number may be open at once.

use std::ffi::{c_char, CStr};
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use ffmpeg_next::format::context::{Input, StreamIo};
use ffmpeg_next::{format, Dictionary, Error, Packet};

/// FFmpeg's buffer over the reader, and so the size of one read from the connection.
const BUFFER_BYTES: usize = 256 << 10;
/// The longest response head the reader accepts.
const MAX_HEAD_BYTES: u64 = 16 << 10;

/// What FFmpeg may do with the bytes behind an address, as the options of `avformat_open_input`.
/// The format is compared with the demuxer's name (`matroska,webm`) before that demuxer reads
/// anything. No protocol has the name `none`, so nothing else can be opened either way.
const RESTRICTIONS: [(&str, &str); 2] = [
    ("format_whitelist", "matroska"),
    ("protocol_whitelist", "none"),
];

/// How often a read that waits for its bytes looks whether the run has ended.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// The first read that failed, shared by every reader of a run.
type ReadFailure = Arc<OnceLock<String>>;

pub struct MediaSource {
    path: String,
    url: Option<LoopbackUrl>,
    /// Size of the file at `path`; the address must serve the same number of bytes.
    size: u64,
    failure: ReadFailure,
    stopped: Arc<AtomicBool>,
}

impl MediaSource {
    /// Refuses a `read_url` that is not a loopback address, without repeating it.
    pub fn new(path: &str, read_url: Option<&str>) -> Result<Self> {
        let mut source = Self {
            path: path.to_owned(),
            url: None,
            size: 0,
            failure: ReadFailure::default(),
            stopped: Arc::default(),
        };
        if let Some(read_url) = read_url {
            let url = LoopbackUrl::parse(read_url).context(
                "--read-url takes only http://127.0.0.1:PORT/..., http://localhost:PORT/... or http://[::1]:PORT/...",
            )?;
            source.size = std::fs::metadata(path)
                .with_context(|| format!("--read-url: failed to read the size of {path}"))?
                .len();
            println!("Reading the input through {url}");
            source.url = Some(url);
        }
        Ok(source)
    }

    /// Opens the input for FFmpeg.
    pub fn open(&self) -> Result<Input> {
        let Some(url) = &self.url else {
            return Ok(format::input(&self.path)?);
        };
        let reader = LoopbackReader {
            url: url.clone(),
            size: self.size,
            position: 0,
            body: None,
            failure: Arc::clone(&self.failure),
            stopped: Arc::clone(&self.stopped),
        };
        let io = StreamIo::from_read_seek_with_capacity(reader, BUFFER_BYTES)?;
        let mut options = Dictionary::new();
        for (name, value) in RESTRICTIONS {
            options.set(name, value);
        }
        // FFmpeg detects the format with the path's extension, as without the flag; it opens only
        // the reader.
        let input = format::input_from_stream(io, Some(&self.path), Some(options));
        self.check()?;
        let input = input.context(
            "--read-url reads only Matroska files, and FFmpeg could not open this as one",
        )?;
        if !is_restricted(&input) {
            anyhow::bail!("--read-url: this FFmpeg does not take the options that restrict it");
        }
        Ok(input)
    }

    /// An error when any read through the address has failed so far.
    pub fn check(&self) -> Result<()> {
        match self.failure.get() {
            Some(reason) => anyhow::bail!("{reason}"),
            None => Ok(()),
        }
    }

    /// Ends every read that still waits for its bytes, and each later one: the run has failed.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    /// The next packet of `input`, or `None` at the end of the file. Every other end is an error.
    pub fn next_packet(&self, input: &mut Input) -> Result<Option<Packet>> {
        loop {
            let mut packet = Packet::empty();
            let read = packet.read(input);
            // First: the demuxer may have gone on after the failure, or taken it for the end.
            self.check()?;
            match read {
                Ok(()) => return Ok(Some(packet)),
                Err(Error::Eof) => return Ok(None),
                // One damaged packet, which the demuxer has left behind (as `packets()` does).
                Err(Error::InvalidData) => {}
                Err(error) => return Err(error).context("Reading the input failed before its end"),
            }
        }
    }
}

/// Whether FFmpeg took every one of [`RESTRICTIONS`]: it ignores an option that it does not know.
fn is_restricted(input: &Input) -> bool {
    // SAFETY: `input` owns a live AVFormatContext. Both fields are null or strings that it owns,
    // and they are only read while it is borrowed.
    let taken = unsafe {
        let context = &*input.as_ptr();
        [context.format_whitelist, context.protocol_whitelist].map(|field: *mut c_char| {
            (!field.is_null()).then(|| CStr::from_ptr(field).to_bytes().to_vec())
        })
    };
    taken == RESTRICTIONS.map(|(_, value)| Some(value.as_bytes().to_vec()))
}

/// `http://127.0.0.1:PORT/...`. Shown as host and port only: the path can hold a secret token.
#[derive(Clone)]
struct LoopbackUrl {
    host: &'static str,
    port: u16,
    target: String,
}

impl LoopbackUrl {
    fn parse(url: &str) -> Option<Self> {
        let rest = url.strip_prefix("http://")?;
        let (authority, target) = rest.split_at(rest.find('/')?);
        let (host, port) = authority.rsplit_once(':')?;
        let host = ["127.0.0.1", "localhost", "[::1]"]
            .into_iter()
            .find(|loopback| *loopback == host)?;
        // `u16::from_str` would take a leading `+`.
        if !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let port = port.parse().ok().filter(|&port| port != 0)?;
        // No space or line break may end the request line early.
        target
            .bytes()
            .all(|byte| byte.is_ascii_graphic())
            .then(|| Self {
                host,
                port,
                target: target.to_owned(),
            })
    }

    fn connect(&self) -> io::Result<TcpStream> {
        let host = self.host.trim_matches(['[', ']']);
        let addresses: Vec<SocketAddr> = (host, self.port)
            .to_socket_addrs()?
            .filter(|address| address.ip().is_loopback())
            .collect();
        TcpStream::connect(&addresses[..])
    }
}

impl fmt::Display for LoopbackUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "http://{}:{}", self.host, self.port)
    }
}

/// A connection whose reads end when the run does.
struct Connection {
    stream: TcpStream,
    stopped: Arc<AtomicBool>,
}

impl Read for Connection {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            // Before every read: one that gets its bytes slowly never runs into the time limit.
            if self.stopped.load(Ordering::Acquire) {
                return Err(io::Error::other("the run has ended"));
            }
            match self.stream.read(buffer) {
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                read => return read,
            }
        }
    }
}

/// The file behind the address, as a stream that can seek: one request per run of reads, from the
/// position to the end. It waits as long as the server holds a read back, without a timeout, or
/// until the run has failed ([`MediaSource::stop`]).
struct LoopbackReader {
    url: LoopbackUrl,
    size: u64,
    position: u64,
    /// The open response and the byte it continues at. A seek leaves it alone: FFmpeg asks for the
    /// size by seeking to the end and back, which must not cost a request.
    body: Option<(u64, BufReader<Connection>)>,
    failure: ReadFailure,
    stopped: Arc<AtomicBool>,
}

impl LoopbackReader {
    fn read_body(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let (at, body) = match &mut self.body {
            Some(open) if open.0 == self.position => open,
            _ => {
                // The old connection closes first.
                self.body = None;
                let response = request(&self.url, self.position, self.size, &self.stopped)?;
                self.body.insert((self.position, response))
            }
        };
        let left = usize::try_from(self.size - self.position).unwrap_or(usize::MAX);
        let wanted = buffer.len().min(left);
        loop {
            match body.read(&mut buffer[..wanted]) {
                Ok(0) => return Err(invalid("the connection ended early".into())),
                Ok(count) => {
                    *at += count as u64;
                    self.position = *at;
                    return Ok(count);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}

impl Read for LoopbackReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        // Once a read has failed the run fails, so nothing more is fetched.
        if let Some(reason) = self.failure.get() {
            return Err(io::Error::other(reason.clone()));
        }
        if self.position >= self.size || buffer.is_empty() {
            return Ok(0);
        }
        self.read_body(buffer).inspect_err(|error| {
            let (url, position, size) = (&self.url, self.position, self.size);
            let _ = self.failure.set(format!(
                "Reading the input through {url} failed at byte {position} of {size}: {error}"
            ));
        })
    }
}

impl Seek for LoopbackReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(target) => Some(target),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.size.checked_add_signed(offset),
        }
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        self.position = target;
        Ok(target)
    }
}

/// Asks for the bytes from `position` to the end, and returns the response at its first body byte.
/// Anything but exactly that range of a file of `size` bytes is an error.
fn request(
    url: &LoopbackUrl,
    position: u64,
    size: u64,
    stopped: &Arc<AtomicBool>,
) -> io::Result<BufReader<Connection>> {
    let mut stream = url.connect()?;
    stream.set_read_timeout(Some(LOOK_EVERY))?;
    stream.write_all(
        format!(
            "GET {} HTTP/1.1\r\nHost: {}:{}\r\nRange: bytes={position}-\r\nConnection: close\r\n\r\n",
            url.target, url.host, url.port
        )
        .as_bytes(),
    )?;
    let mut response = BufReader::new(Connection {
        stream,
        stopped: Arc::clone(stopped),
    });

    let mut head = response.by_ref().take(MAX_HEAD_BYTES);
    let mut next_line = || -> io::Result<String> {
        let mut line = Vec::new();
        head.read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            return Err(invalid("the connection ended in the response head".into()));
        }
        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
    };
    let status = next_line()?;
    let status = status.split(' ').nth(1).unwrap_or_default();
    if status != "206" {
        // The digits only: a server may repeat the path in the text.
        let status: String = status.chars().filter(char::is_ascii_digit).collect();
        return Err(invalid(format!(
            "the server answered with status {status}, not 206"
        )));
    }
    let expected = format!("bytes {position}-{}/{size}", size - 1);
    let mut range = String::new();
    loop {
        let line = next_line()?;
        let Some((name, value)) = line.split_once(':') else {
            if line.is_empty() {
                break;
            }
            return Err(invalid("the response head is malformed".into()));
        };
        if name.eq_ignore_ascii_case("content-range") {
            range = value.trim().to_owned();
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(invalid("the response has a transfer encoding".into()));
        }
    }
    if range != expected {
        // Shown only when it is a range: a server may repeat the path here too.
        let numbers = range.strip_prefix("bytes ").unwrap_or(&range);
        let is_range = |byte: u8| byte.is_ascii_digit() || b"-/*".contains(&byte);
        if !numbers.bytes().all(is_range) {
            range = "?".to_owned();
        }
        return Err(invalid(format!(
            "the server answered with the range '{range}', not '{expected}'"
        )));
    }
    Ok(response)
}

fn invalid(reason: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

#[cfg(test)]
#[path = "media_source_tests.rs"]
mod tests;
