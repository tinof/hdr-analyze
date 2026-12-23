//! A loopback server for one file, for the `--read-url` tests. It answers range requests like the
//! server that serves a file while it downloads, and fails on demand. Included by path from
//! `tests/live_run.rs` and `src/media_source_tests.rs`.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Part of every address the tests use. It must not show up in any message.
pub const TOKEN: &str = "s3cret-token";

#[derive(Clone, Default)]
pub struct Behaviour {
    /// Every response that reaches this byte ends there. One that starts behind it is complete.
    pub cut_at: Option<usize>,
    /// Every response that reaches this byte waits there for [`RangeServer::release`].
    pub hold_at: Option<usize>,
    /// Bytes per write, and the pause after each.
    pub pace: Option<(usize, Duration)>,
    /// The requests, counted from 1, that end before the response head.
    pub dropped: Option<std::ops::RangeInclusive<usize>>,
    /// The request, counted from 1, that gets no answer until [`RangeServer::release`].
    pub unanswered: Option<usize>,
    /// Sent in place of every response head.
    pub head: Option<String>,
}

struct Shared {
    data: Vec<u8>,
    behaviour: Behaviour,
    /// Start of every request, in order.
    requests: Mutex<Vec<usize>>,
    released: Mutex<bool>,
    release: Condvar,
    held: Mutex<bool>,
    reached: Condvar,
}

pub struct RangeServer {
    pub port: u16,
    shared: Arc<Shared>,
}

impl RangeServer {
    pub fn start(data: Vec<u8>, behaviour: Behaviour) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Shared {
            data,
            behaviour,
            requests: Mutex::default(),
            released: Mutex::new(false),
            release: Condvar::new(),
            held: Mutex::new(false),
            reached: Condvar::new(),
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
            "http://127.0.0.1:{}/{TOKEN}/film.mkv?key={TOKEN}",
            self.port
        )
    }

    pub fn requests(&self) -> Vec<usize> {
        self.shared.requests.lock().unwrap().clone()
    }

    /// Returns once a response has sent every byte before `hold_at` and waits there.
    #[allow(dead_code)] // not every file that includes this one holds a response
    pub fn wait_until_held(&self) {
        let held = self.shared.held.lock().unwrap();
        drop(self.shared.reached.wait_while(held, |held| !*held).unwrap());
    }

    pub fn release(&self) {
        *self.shared.released.lock().unwrap() = true;
        self.shared.release.notify_all();
    }
}

impl Shared {
    fn answer(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let mut head = BufReader::new(stream.try_clone()?);
        let mut request = String::new();
        while !request.ends_with("\r\n\r\n") {
            if head.read_line(&mut request)? == 0 {
                return Ok(());
            }
        }
        assert!(
            request.starts_with(&format!("GET /{TOKEN}/film.mkv?key={TOKEN} HTTP/1.1\r\n")),
            "{request}"
        );
        let start: usize = request
            .lines()
            .find_map(|line| line.strip_prefix("Range: bytes=")?.strip_suffix('-'))
            .and_then(|start| start.parse().ok())
            .expect("a range to the end of the file");
        let number = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(start);
            requests.len()
        };
        let Behaviour {
            cut_at,
            hold_at,
            pace,
            dropped,
            unanswered,
            head,
        } = &self.behaviour;
        if *unanswered == Some(number) {
            let released = self.released.lock().unwrap();
            let wait = |released: &mut bool| !*released;
            drop(self.release.wait_while(released, wait).unwrap());
        }
        if dropped
            .as_ref()
            .is_some_and(|range| range.contains(&number))
        {
            return Ok(());
        }
        let size = self.data.len();
        stream.write_all(
            head.clone()
                .unwrap_or_else(|| {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: video/x-matroska\r\n\
                         content-range: bytes {start}-{}/{size}\r\nContent-Length: {}\r\n\r\n",
                        size - 1,
                        size - start
                    )
                })
                .as_bytes(),
        )?;
        let end = cut_at.filter(|&cut| start < cut).unwrap_or(size);
        let mut position = start;
        while position < end {
            if hold_at.is_some_and(|hold| position == hold) {
                *self.held.lock().unwrap() = true;
                self.reached.notify_all();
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
            stream.write_all(&self.data[position..next])?;
            position = next;
            if let Some((_, pause)) = pace {
                std::thread::sleep(*pause);
            }
        }
        Ok(())
    }
}
