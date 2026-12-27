//! The decode workers of `--light`.
//!
//! Every worker has its own single-threaded decoder, so the pictures of a job depend on the job
//! alone. Results come back in any order and name their picture by its pts; the caller puts them
//! in place.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender};
use std::sync::{mpsc, Arc, Mutex};

use anyhow::{Context, Result};
use ffmpeg_next::{codec, ffi, format, frame, packet::Mut, threading, Error, Packet};

use super::measure::{measure_picture, PictureLight};
use super::nal::{split, PPS, VPS};
use crate::crop::CropRect;
use crate::leading_pictures::{hevc_framing, LeadingPictureScan, NalFraming};
use crate::media_source::MediaSource;

/// Jobs that may wait for a worker. A waiting keyframe holds its packet, so the queue bounds the
/// memory of a run.
const JOBS_PER_WORKER: usize = 2;

pub enum Job {
    /// A keyframe on its own, from the packet the first pass read.
    Keyframe {
        packet: Packet,
        sets: Option<Arc<[u8]>>,
    },
    Range(DecodeRange),
}

/// Pictures that follow each other on screen, read again from the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeRange {
    /// Container position of the first packet.
    pub position: i64,
    /// pts of the packets to feed, in decode order. The first one is a keyframe, the last one
    /// holds the last wanted picture.
    pub packets: Vec<i64>,
    /// pts of the pictures to measure.
    pub wanted: Vec<i64>,
    /// Parameter sets the decoder needs first (`StreamOrder::changed_sets`).
    pub sets: Option<Arc<[u8]>>,
}

/// The measured pictures of one job.
#[derive(Debug, Default)]
pub struct Measured {
    pub pictures: Vec<(i64, PictureLight)>,
    /// Pictures the decoder output for it, wanted or not.
    pub decoded: u64,
}

/// The file and the settings all workers share.
pub struct Source<'a> {
    pub media: &'a MediaSource,
    pub stream: usize,
    pub parameters: codec::Parameters,
    pub crop: CropRect,
    pub min_percentile: f64,
}

/// The caller's side of the workers.
pub struct Pool<'a> {
    jobs: SyncSender<Job>,
    results: Receiver<Result<Measured>>,
    unfinished: usize,
    stop: &'a AtomicBool,
}

impl Pool<'_> {
    /// Waits while the queue is full.
    pub fn submit(&mut self, job: Job) -> Result<()> {
        self.unfinished += 1;
        self.jobs
            .send(job)
            .map_err(|_| anyhow::anyhow!("the decode workers stopped"))
    }

    /// A finished job, if there is one. With `wait` it blocks for the next one and returns `None`
    /// only when no job is left.
    pub fn finished(&mut self, wait: bool) -> Result<Option<Measured>> {
        let result = if wait && self.unfinished > 0 {
            self.results.recv().ok()
        } else {
            self.results.try_recv().ok()
        };
        self.unfinished -= usize::from(result.is_some());
        result.transpose()
    }
}

impl Drop for Pool<'_> {
    /// Work that is still queued when the caller leaves has no reader any more.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Runs `body` with `workers` decode threads and joins them.
pub fn with_workers<T>(
    source: &Source<'_>,
    workers: usize,
    body: impl FnOnce(&mut Pool<'_>) -> Result<T>,
) -> Result<T> {
    let (jobs, queue) = mpsc::sync_channel(workers * JOBS_PER_WORKER);
    let queue = Mutex::new(queue);
    let (sender, results) = mpsc::channel();
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let worker = Worker {
                media: source.media,
                stream: source.stream,
                parameters: source.parameters.clone(),
                crop: source.crop,
                min_percentile: source.min_percentile,
                stop: &stop,
                reader: None,
            };
            let (queue, sender) = (&queue, sender.clone());
            scope.spawn(move || worker.run(queue, &sender));
        }
        // Only the workers may keep the result channel open.
        drop(sender);
        body(&mut Pool {
            jobs,
            results,
            unfinished: 0,
            stop: &stop,
        })
    })
}

struct Worker<'a> {
    media: &'a MediaSource,
    stream: usize,
    parameters: codec::Parameters,
    crop: CropRect,
    min_percentile: f64,
    stop: &'a AtomicBool,
    /// Its own demuxer, opened for the first range.
    reader: Option<format::context::Input>,
}

impl Worker<'_> {
    fn run(mut self, queue: &Mutex<Receiver<Job>>, results: &Sender<Result<Measured>>) {
        loop {
            // The lock is held while waiting; the other workers then wait for the lock.
            let Ok(job) = queue.lock().expect("no worker panics here").recv() else {
                return;
            };
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            // A failed job does not end the worker: the caller may be waiting for room in the
            // queue, and it stops the run when it reads the error.
            if results.send(self.measure(job)).is_err() {
                return;
            }
        }
    }

    fn measure(&mut self, job: Job) -> Result<Measured> {
        match job {
            Job::Keyframe { packet, sets } => {
                let wanted = [packet.pts().context("a keyframe has no pts")?];
                let mut packet = Some(packet);
                self.decode(sets.as_deref(), &wanted, |_| Ok(packet.take()))
            }
            Job::Range(range) => {
                let mut reader = match self.reader.take() {
                    Some(reader) => reader,
                    None => self.media.open().context("cannot open the file again")?,
                };
                let mut fed = 0;
                let measured = self.decode(range.sets.as_deref(), &range.wanted, |worker| {
                    let Some(&pts) = range.packets.get(fed) else {
                        return Ok(None);
                    };
                    let packet = if fed == 0 {
                        worker.seek(&mut reader, pts, range.position)?
                    } else {
                        next_packet(worker.media, &mut reader, worker.stream)?
                    };
                    fed += 1;
                    match packet {
                        Some(packet) if packet.pts() == Some(pts) => Ok(Some(packet)),
                        _ => anyhow::bail!("the packet with pts {pts} was not found again"),
                    }
                })?;
                self.reader = Some(reader);
                Ok(measured)
            }
        }
    }

    /// Positions `reader` at the packet of a keyframe and reads it.
    fn seek(
        &self,
        reader: &mut format::context::Input,
        pts: i64,
        position: i64,
    ) -> Result<Option<Packet>> {
        let stream = i32::try_from(self.stream)?;
        // SAFETY: `reader` is a live demuxer; the call changes only its own state. `Input::seek`
        // takes microseconds, which a pts does not always convert to and back exactly.
        let status = unsafe {
            ffi::av_seek_frame(
                reader.as_mut_ptr(),
                stream,
                pts,
                ffi::AVSEEK_FLAG_BACKWARD as i32,
            )
        };
        // First: a failed read is the reason, whatever the seek made of it.
        self.media.check()?;
        if status < 0 {
            return Err(Error::from(status))
                .with_context(|| format!("cannot seek to the keyframe with pts {pts}"));
        }
        while let Some(packet) = next_packet(self.media, reader, self.stream)? {
            // An index that leads past the keyframe must not cost a read of the whole file.
            if packet.position() as i64 > position || packet.pts() == Some(pts) {
                return Ok(Some(packet));
            }
        }
        Ok(None)
    }

    /// Feeds the packets that `next` returns to a new decoder and measures the wanted pictures.
    ///
    /// Every picture that can be decoded is: one that nothing in its own temporal layer refers to
    /// can still be the reference of a higher layer.
    fn decode(
        &self,
        sets: Option<&[u8]>,
        wanted: &[i64],
        mut next: impl FnMut(&Self) -> Result<Option<Packet>>,
    ) -> Result<Measured> {
        let mut context = codec::context::Context::from_parameters(self.parameters.clone())
            .context("cannot create a decoder")?;
        context.set_threading(threading::Config::count(1));
        let mut decoder = context.decoder().video().context("cannot open a decoder")?;
        let mut measured = Measured::default();
        let mut sets = sets;
        let mut undecodable = UndecodableStart::new(&self.parameters);
        while let Some(packet) = next(self)? {
            if self.stop.load(Ordering::Relaxed) {
                anyhow::bail!("the run was stopped");
            }
            if undecodable.contains(&packet) {
                continue;
            }
            let packet = match sets.take() {
                Some(sets) => with_prefix(sets, &packet)?,
                None => packet,
            };
            decoder.send_packet(&packet).with_context(|| {
                format!("the picture with pts {:?} does not decode", packet.pts())
            })?;
            self.receive(&mut decoder, wanted, &mut measured)?;
        }
        decoder.send_eof().context("cannot drain the decoder")?;
        self.receive(&mut decoder, wanted, &mut measured)?;
        if measured.pictures.len() != wanted.len() {
            anyhow::bail!(
                "the decoder output {} of {} pictures from pts {:?} on",
                measured.pictures.len(),
                wanted.len(),
                wanted.first()
            );
        }
        Ok(measured)
    }

    fn receive(
        &self,
        decoder: &mut codec::decoder::Video,
        wanted: &[i64],
        measured: &mut Measured,
    ) -> Result<()> {
        let mut picture = frame::Video::empty();
        loop {
            match decoder.receive_frame(&mut picture) {
                Ok(()) => {}
                Err(Error::Eof) => return Ok(()),
                Err(Error::Other { errno }) if errno == ffmpeg_next::error::EAGAIN => return Ok(()),
                Err(error) => return Err(error).context("the decoder failed"),
            }
            measured.decoded += 1;
            // Also one nobody asked for: a wanted picture can refer to it.
            if picture.is_corrupt() || picture.has_decode_errors() {
                anyhow::bail!("the picture with pts {:?} is damaged", picture.pts());
            }
            if let Some(pts) = picture.pts().filter(|pts| wanted.contains(pts)) {
                let light = measure_picture(&picture, &self.crop, self.min_percentile)?;
                measured.pictures.push((pts, light));
            }
        }
    }
}

/// The RASL pictures of the keyframe a decoder starts at. It drops them itself, but keeps their
/// Dolby Vision RPUs and warns about each on stderr.
struct UndecodableStart {
    framing: NalFraming,
    scan: LeadingPictureScan,
}

impl UndecodableStart {
    fn new(parameters: &codec::Parameters) -> Self {
        let framing = hevc_framing(&crate::ffmpeg_io::codec_extradata(parameters));
        Self {
            framing,
            scan: LeadingPictureScan::new(framing),
        }
    }

    /// False for one that carries parameter sets: the pictures after it may need them.
    fn contains(&mut self, packet: &Packet) -> bool {
        let data = packet.data().unwrap_or_default();
        let before = self.scan.skipped();
        self.scan.observe_packet(data);
        let NalFraming::LengthPrefixed(length_size) = self.framing else {
            return false;
        };
        self.scan.skipped() > before
            && split(data, length_size)
                .is_ok_and(|units| !units.iter().any(|unit| (VPS..=PPS).contains(&unit.kind)))
    }
}

/// The next packet of the video stream; `None` at the end of the file. A read error is an error,
/// because the pictures after it would be missing without a trace.
pub fn next_packet(
    media: &MediaSource,
    reader: &mut format::context::Input,
    stream: usize,
) -> Result<Option<Packet>> {
    loop {
        // A new one each time: FFmpeg writes over a packet without freeing what it holds.
        let mut packet = Packet::empty();
        let read = packet.read(reader);
        media.check()?;
        match read {
            Ok(()) if packet.stream() == stream => return Ok(Some(packet)),
            Ok(()) => {}
            Err(Error::Eof) => return Ok(None),
            Err(error) => return Err(error).context("cannot read the file"),
        }
    }
}

/// `packet` with parameter sets in front of its own NAL units.
fn with_prefix(sets: &[u8], packet: &Packet) -> Result<Packet> {
    let data = packet.data().unwrap_or_default();
    let mut joined = Packet::copy(&[sets, data].concat());
    // SAFETY: both packets are live; this copies the timestamps, flags and side data.
    let status = unsafe {
        ffi::av_packet_copy_props(
            joined.as_mut_ptr(),
            ffmpeg_next::packet::Ref::as_ptr(packet),
        )
    };
    if status < 0 {
        return Err(Error::from(status)).context("cannot copy a packet");
    }
    Ok(joined)
}

#[cfg(test)]
mod tests;
