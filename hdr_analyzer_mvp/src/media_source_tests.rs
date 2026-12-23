use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;

#[path = "../tests/support/range_server.rs"]
mod range_server;
use range_server::{Behaviour, RangeServer, TOKEN};

/// Bytes without a short period, so a wrong offset shows.
fn film(size: usize) -> Vec<u8> {
    (0..size as u32)
        .map(|index| (index.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect()
}

fn reader(server: &RangeServer, size: usize) -> LoopbackReader {
    LoopbackReader {
        url: LoopbackUrl::parse(&server.url()).unwrap(),
        size: size as u64,
        position: 0,
        body: None,
        failure: ReadFailure::default(),
        stopped: Arc::default(),
    }
}

#[test]
fn only_loopback_addresses_are_accepted() {
    for (url, shown) in [
        ("http://127.0.0.1:8099/a/b.mkv?c=d", "http://127.0.0.1:8099"),
        ("http://localhost:1/", "http://localhost:1"),
        ("http://[::1]:65535/x", "http://[::1]:65535"),
    ] {
        assert_eq!(LoopbackUrl::parse(url).unwrap().to_string(), shown);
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
        assert!(LoopbackUrl::parse(url).is_none(), "{url}");
        let error = MediaSource::new("film.mkv", Some(url)).err().unwrap();
        let error = format!("{error:#}");
        assert!(error.contains("--read-url takes only"), "{error}");
        assert!(!error.contains("example.com"), "{error}");
    }
}

#[test]
fn reads_and_seeks_give_the_files_bytes() {
    let data = film(300_000);
    let server = RangeServer::start(data.clone(), Behaviour::default());
    // Two readers of one source, each at its own place.
    let mut readers = [reader(&server, data.len()), reader(&server, data.len())];
    let steps = [
        SeekFrom::Start(0),
        SeekFrom::Start(123_456),
        SeekFrom::Current(-456),
        SeekFrom::End(-10),
        SeekFrom::Start(299_999),
        SeekFrom::End(0),
        SeekFrom::Start(1),
    ];
    for (index, step) in steps.into_iter().enumerate() {
        for (offset, reader) in readers.iter_mut().enumerate() {
            let position = reader.seek(step).unwrap() as usize;
            let mut buffer = vec![0; 40_000 >> offset];
            let mut filled = 0;
            while filled < buffer.len() {
                match reader.read(&mut buffer[filled..]).unwrap() {
                    0 => break,
                    count => filled += count,
                }
            }
            let end = data.len().min(position + buffer.len());
            assert_eq!(filled, end - position, "step {index}");
            assert!(buffer[..filled] == data[position..end], "step {index}");
        }
    }
    // Past the end is the end, and before the start is refused, as with a file.
    assert_eq!(readers[0].seek(SeekFrom::Start(300_001)).unwrap(), 300_001);
    assert_eq!(readers[0].read(&mut [0; 4]).unwrap(), 0);
    assert!(readers[0].seek(SeekFrom::End(-300_001)).is_err());
    assert!(readers[0].failure.get().is_none());
}

#[test]
fn a_run_of_reads_is_one_request() {
    let data = film(100_000);
    let pace = Some((7_000, Duration::from_millis(1)));
    let server = RangeServer::start(
        data.clone(),
        Behaviour {
            pace,
            ..Behaviour::default()
        },
    );
    let mut reader = reader(&server, data.len());
    let mut first = vec![0; 30_000];
    reader.read_exact(&mut first).unwrap();
    // How FFmpeg asks for the size.
    assert_eq!(reader.seek(SeekFrom::End(0)).unwrap(), 100_000);
    reader.seek(SeekFrom::Start(30_000)).unwrap();
    let mut rest = Vec::new();
    reader.read_to_end(&mut rest).unwrap();
    assert!([first, rest].concat() == data);
    assert_eq!(server.requests(), [0]);
}

#[test]
fn a_read_that_fails_is_kept_and_nothing_more_is_fetched() {
    let data = film(100_000);
    let size = data.len();
    let head = |text: &str| Behaviour {
        head: Some(text.replace('\n', "\r\n")),
        ..Behaviour::default()
    };
    let cases = [
        (
            Behaviour {
                cut_at: Some(60_000),
                ..Behaviour::default()
            },
            60_000,
            "the connection ended early",
        ),
        (
            Behaviour {
                dropped: Some(1..=1),
                ..Behaviour::default()
            },
            0,
            "the connection ended in the response head",
        ),
        // A server that ignores the range, a redirect, and a file of another size.
        (
            head("HTTP/1.1 200 OK\nContent-Length: 100000\n\n"),
            0,
            "status 200, not 206",
        ),
        (
            head("HTTP/1.1 302 Found\nLocation: http://example.com/\n\n"),
            0,
            "status 302, not 206",
        ),
        (
            head("HTTP/1.1 206 Partial Content\nContent-Range: bytes 0-99998/99999\n\n"),
            0,
            "the range 'bytes 0-99998/99999', not 'bytes 0-99999/100000'",
        ),
        (
            head(&format!(
                "HTTP/1.1 206 Partial Content\nContent-Range: bytes /{TOKEN}/film.mkv\n\n"
            )),
            0,
            "the range '?', not",
        ),
        (
            head("HTTP/1.1 206 Partial Content\n\n"),
            0,
            "the range '', not",
        ),
        (
            head("HTTP/1.1 206 Partial Content\nContent-Range: bytes 0-99999/100000\nTransfer-Encoding: chunked\n\n"),
            0,
            "transfer encoding",
        ),
    ];
    for (behaviour, good, reason) in cases {
        let server = RangeServer::start(data.clone(), behaviour);
        let mut reader = reader(&server, size);
        let mut read = Vec::new();
        reader.read_to_end(&mut read).unwrap_err();
        assert!(read == data[..good], "{reason}: {} bytes", read.len());
        let failure = reader.failure.get().unwrap().clone();
        let place = format!("{} failed at byte {good} of {size}: ", server.port);
        assert!(
            failure.contains(&place) && failure.contains(reason),
            "{failure}"
        );
        assert!(
            !failure.contains(TOKEN) && !failure.contains("example.com"),
            "{failure}"
        );

        // The next request would succeed, but the demuxer must not get its bytes.
        reader.seek(SeekFrom::Start(70_000)).unwrap();
        assert!(reader.read(&mut [0; 16]).is_err());
        assert_eq!(server.requests(), [0]);
    }
}

#[test]
fn a_read_waits_for_bytes_that_have_not_arrived() {
    let data = film(100_000);
    let server = RangeServer::start(
        data.clone(),
        Behaviour {
            hold_at: Some(50_000),
            ..Behaviour::default()
        },
    );
    let mut reader = reader(&server, data.len());
    let mut first = vec![0; 50_000];
    reader.read_exact(&mut first).unwrap();
    server.wait_until_held();
    // No byte after the first 50,000 is sent before `released` is set.
    let released = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&released);
    let (sender, receiver) = std::sync::mpsc::channel();
    let waiting = std::thread::spawn(move || {
        sender.send(()).unwrap();
        let mut rest = vec![0; 1];
        reader.read_exact(&mut rest).unwrap();
        assert!(seen.load(Ordering::SeqCst), "the read did not wait");
        reader.read_to_end(&mut rest).unwrap();
        rest
    });
    receiver.recv().unwrap(); // the reader is about to read
    released.store(true, Ordering::SeqCst);
    server.release();
    let rest = waiting.join().unwrap();
    assert!([first, rest].concat() == data);
}

/// Bytes that keep coming, however slowly, must not keep the reads of a failed run alive.
#[test]
fn a_failed_run_ends_a_read_whose_bytes_come_slowly() {
    let data = film(100_000);
    let pace = Some((1, Duration::from_millis(20))); // over half an hour for all of it
    let server = RangeServer::start(
        data.clone(),
        Behaviour {
            pace,
            ..Behaviour::default()
        },
    );
    let mut reader = reader(&server, data.len());
    let stopped = Arc::clone(&reader.stopped);
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let first = reader.read_exact(&mut [0; 1]);
        sender.send(first).unwrap();
        let _ = sender.send(reader.read_exact(&mut vec![0; 90_000]));
    });
    receiver.recv().unwrap().unwrap();
    stopped.store(true, Ordering::Release);
    let ended = receiver.recv_timeout(Duration::from_secs(30));
    let error = ended.expect("the read goes on").unwrap_err();
    assert!(error.to_string().contains("the run has ended"), "{error}");
}

/// A WAV file on a disk that fails at byte `fail_at`.
struct FailingDisk {
    file: io::Cursor<Vec<u8>>,
    fail_at: u64,
}

impl Read for FailingDisk {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.fail_at.saturating_sub(self.file.position()) as usize;
        if left == 0 {
            return Err(io::Error::other("bad sector"));
        }
        let wanted = buffer.len().min(left);
        self.file.read(&mut buffer[..wanted])
    }
}

impl Seek for FailingDisk {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// `packets()` ends without an error at a failed read, also for a file opened by its path.
#[test]
fn a_read_error_of_the_file_itself_is_not_its_end() {
    const SAMPLES: usize = 200_000;
    let chunk = |id: &[u8], length: usize| [id, &(length as u32).to_le_bytes()[..]].concat();
    let mut wav = [chunk(b"RIFF", SAMPLES + 36), b"WAVE".to_vec()].concat();
    wav.extend(chunk(b"fmt ", 16));
    // PCM, one channel, 8000 bytes per second, 8 bits.
    wav.extend([1, 0, 1, 0, 0x40, 0x1F, 0, 0, 0x40, 0x1F, 0, 0, 1, 0, 8, 0]);
    wav.extend(chunk(b"data", SAMPLES));
    wav.extend(film(SAMPLES));
    let read_all = |fail_at: usize| {
        let disk = FailingDisk {
            file: io::Cursor::new(wav.clone()),
            fail_at: fail_at as u64,
        };
        let io = StreamIo::from_read_seek(disk).unwrap();
        let mut input = format::input_from_stream(io, Some("film.wav"), None).unwrap();
        let source = MediaSource::new("film.wav", None).unwrap();
        let mut bytes = 0;
        loop {
            match source.next_packet(&mut input) {
                Ok(Some(packet)) => bytes += packet.size(),
                Ok(None) => return (bytes, None),
                Err(error) => return (bytes, Some(format!("{error:#}"))),
            }
        }
    };
    assert_eq!(read_all(usize::MAX), (SAMPLES, None));
    let (bytes, error) = read_all(120_000);
    assert!(bytes < SAMPLES, "{bytes}");
    let error = error.expect("the failed read must show");
    assert!(
        error.contains("Reading the input failed before its end"),
        "{error}"
    );
}
