//! A loopback server for one film, for the `mkvdovi manifest --read-url` tests. It answers
//! MediaInfo, FFmpeg and the analyzer as the server of a film that is still downloading does, and
//! fails on demand. Included by path from `tests/live_manifest.rs`,
//! `tests/manifest_address.rs` and `src/metadata/address_tests.rs`.
//! The analyzer's own tests have a stricter one (`hdr_analyzer_mvp/tests/support/range_server.rs`),
//! which refuses MediaInfo's request without a range.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Part of every address the tests use. It must not show up in any message or log.
pub const TOKEN: &str = "s3cret-token";

#[derive(Clone, Default)]
pub struct Behaviour {
    /// Every response that reaches this byte ends there, short of its stated length.
    pub cut_at: Option<usize>,
    /// Every response that reaches this byte waits there for [`FilmServer::release`].
    pub hold_at: Option<usize>,
    /// Cut and hold only the analyzer's responses. MediaInfo and FFmpeg read a film as small as a
    /// test's to its end, where they stop early in a real one.
    pub analyzer_only: bool,
    /// Bytes per write, and the pause after each.
    pub pace: Option<(usize, Duration)>,
    /// The request, counted from 1, that gets no answer.
    pub dropped: Option<usize>,
    /// The request, counted from 1, that gets the answer 503.
    pub refused: Option<usize>,
    /// Every request is sent on to this address.
    pub moved_to: Option<String>,
}

struct Shared {
    film: Vec<u8>,
    behaviour: Behaviour,
    /// The first byte of every request, in order.
    requests: Mutex<Vec<usize>>,
    released: Mutex<bool>,
    release: Condvar,
}

pub struct FilmServer {
    pub port: u16,
    shared: Arc<Shared>,
}

impl FilmServer {
    pub fn start(film: Vec<u8>, behaviour: Behaviour) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Shared {
            film,
            behaviour,
            requests: Mutex::default(),
            released: Mutex::new(false),
            release: Condvar::new(),
        });
        let accepted = Arc::clone(&shared);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = Arc::clone(&accepted);
                // A client that goes away ends its thread with an error.
                std::thread::spawn(move || shared.answer(stream));
            }
        });
        Self { port, shared }
    }

    pub fn url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/{TOKEN}/clip.mkv?key={TOKEN}",
            self.port
        )
    }

    pub fn requests(&self) -> Vec<usize> {
        self.shared.requests.lock().unwrap().clone()
    }

    /// Lets every response pass `hold_at`, as when the rest of the film has arrived.
    pub fn release(&self) {
        *self.shared.released.lock().unwrap() = true;
        self.shared.release.notify_all();
    }
}

impl Shared {
    fn answer(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut request = String::new();
        while !request.ends_with("\r\n\r\n") {
            if reader.read_line(&mut request)? == 0 {
                return Ok(());
            }
        }
        let size = self.film.len();
        let range = request.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("range")
                .then(|| value.trim().strip_prefix("bytes="))?
        });
        let (start, end) = match range.and_then(|range| range.split_once('-')) {
            Some((first, last)) => (
                first.parse().unwrap(),
                last.parse().map_or(size, |last: usize| last + 1),
            ),
            None => (0, size),
        };
        let number = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(start);
            requests.len()
        };
        if self.behaviour.dropped == Some(number) {
            return Ok(());
        }
        if let Some(target) = &self.behaviour.moved_to {
            return stream.write_all(
                format!("HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\n\r\n")
                    .as_bytes(),
            );
        }
        if self.behaviour.refused == Some(number) {
            return stream
                .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n");
        }
        if start >= size {
            return stream.write_all(
                format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n")
                    .as_bytes(),
            );
        }
        let status = match range {
            Some(_) => format!(
                "206 Partial Content\r\nContent-Range: bytes {start}-{}/{size}",
                end - 1
            ),
            None => "200 OK".to_owned(),
        };
        stream.write_all(
            format!(
                "HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nContent-Type: video/x-matroska\r\nContent-Length: {}\r\n\r\n",
                end - start
            )
            .as_bytes(),
        )?;
        // The analyzer's reader sends no `Accept`, and the clients of the other two do.
        let analyzer = !request.to_ascii_lowercase().contains("\r\naccept:");
        self.send(&mut stream, start, end, analyzer)
    }

    fn send(
        &self,
        stream: &mut TcpStream,
        start: usize,
        end: usize,
        analyzer: bool,
    ) -> std::io::Result<()> {
        let Behaviour {
            cut_at,
            hold_at,
            analyzer_only,
            pace,
            ..
        } = self.behaviour;
        let meant = analyzer || !analyzer_only;
        let (cut_at, hold_at) = (cut_at.filter(|_| meant), hold_at.filter(|_| meant));
        let end = cut_at.filter(|&cut| start < cut).unwrap_or(end).min(end);
        let mut position = start;
        while position < end {
            if hold_at == Some(position) {
                let released = self.released.lock().unwrap();
                drop(
                    self.release
                        .wait_while(released, |released| !*released)
                        .unwrap(),
                );
            }
            let mut next = end.min(position + pace.map_or(1 << 16, |(bytes, _)| bytes));
            if let Some(hold) = hold_at.filter(|&hold| position < hold) {
                next = next.min(hold);
            }
            stream.write_all(&self.film[position..next])?;
            position = next;
            if let Some((_, pause)) = pace {
                std::thread::sleep(pause);
            }
        }
        Ok(())
    }
}

/// Counts the connections to a port that a playlist names.
pub fn counted_listener() -> (u16, Arc<Mutex<usize>>) {
    counted_listener_on("127.0.0.1")
}

pub fn counted_listener_on(host: &str) -> (u16, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind((host, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&count);
    std::thread::spawn(move || {
        for _connection in listener.incoming().flatten() {
            *counted.lock().unwrap() += 1;
        }
    });
    (port, count)
}

/// Files that make FFmpeg open an address on `port` when it picks the format by content (the
/// bodies of `hdr_analyzer_mvp/tests/live_run.rs`), by name.
pub fn playlists(port: u16) -> Vec<(&'static str, String)> {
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
    vec![("hls", hls), ("dash", dash), ("concat", concat)]
}
