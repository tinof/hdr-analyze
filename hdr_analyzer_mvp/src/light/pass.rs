//! The one pass of `--light` over the file.
//!
//! The packets are read in decode order. Keyframes go to the workers as they pass; a shot is
//! decided when it is complete and its keyframes are measured, and leaves the pass when the
//! pictures its decision asked for are measured. Both happen in shot order and depend only on
//! values, never on which worker was first.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use ffmpeg_next::{format, Packet};

use super::decode::{next_packet, DecodeRange, Job, Measured, Pool};
use super::estimate::{middle_frame, nearest, Decision, Estimator, KeyframeLight, ShotFacts};
use super::live::LiveShots;
use super::measure::PictureLight;
use super::order::StreamOrder;
use super::shots::{Picture, Shot, ShotList};
use super::{refusal, rpu};
use crate::au_table::AuRecorder;
use crate::l1_sidecar::{pq_to_12bit, round_millinits, FrameL1Metadata, SceneL1Metadata};
use crate::media_source::MediaSource;

/// A shot that is decoded in full is split at the first keyframe after this many pictures, so
/// that several workers share a long one. The split follows the stream, not the worker count.
const PART_PICTURES: usize = 48;
/// Packets read ahead of the pass.
const READ_AHEAD: usize = 64;
/// How long finished measurements can wait while no packet comes.
const COLLECT_EVERY: Duration = Duration::from_millis(50);

/// A shot whose values will not change any more.
#[derive(Debug)]
pub struct FinalShot {
    pub scene: SceneL1Metadata,
    /// One entry per frame: the frame's own measurement, or its nearest measured frame's.
    pub frames: Vec<PictureLight>,
}

/// What the pass measured, in presentation order.
#[derive(Debug)]
pub struct Measurements {
    pub scenes: Vec<SceneL1Metadata>,
    pub frames: FrameL1Metadata,
}

impl Measurements {
    pub fn new() -> Self {
        Self {
            scenes: Vec::new(),
            frames: FrameL1Metadata {
                min_pq_12bit: Vec::new(),
                avg_luma_pq_12bit: Vec::new(),
                avg_max_rgb_pq_12bit: Vec::new(),
                max_pq_12bit: Vec::new(),
                luminance_nits: Vec::new(),
            },
        }
    }

    /// The one place every shot leaves the measurement through, in order.
    fn push(&mut self, shot: FinalShot) {
        for frame in &shot.frames {
            let series = &mut self.frames;
            series.min_pq_12bit.push(pq_to_12bit(frame.min_pq));
            series
                .avg_luma_pq_12bit
                .push(pq_to_12bit(frame.avg_luma_pq));
            series
                .avg_max_rgb_pq_12bit
                .push(pq_to_12bit(frame.avg_max_rgb_pq));
            series.max_pq_12bit.push(pq_to_12bit(frame.max_rgb_pq));
            series
                .luminance_nits
                .push(round_millinits(frame.luminance_nits));
        }
        self.scenes.push(shot.scene);
    }
}

/// How much of the file the pass decoded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effort {
    pub keyframes: u64,
    /// Pictures that came out of a decoder; a keyframe that starts a range counts again.
    pub decoded: u64,
    pub full_shots: u64,
    pub middle_pictures: u64,
}

/// Where a decoder can start.
#[derive(Clone, Debug)]
struct EntryPoint {
    pts: i64,
    packet: usize,
    position: i64,
    sets: Option<Arc<[u8]>>,
}

struct WaitingShot {
    shot: Shot,
    /// With the pts it waits for, once it is decided.
    decision: Option<(Decision, Vec<i64>)>,
}

pub struct Pass<'p, 'w> {
    pool: &'p mut Pool<'w>,
    recorder: AuRecorder,
    order: StreamOrder,
    shots: ShotList,
    estimator: Estimator,
    /// pts of every video packet, in decode order.
    packets: Vec<i64>,
    /// In decode order, which is also their order on screen.
    entries: Vec<EntryPoint>,
    waiting: VecDeque<WaitingShot>,
    measured: HashMap<i64, PictureLight>,
    measurements: Measurements,
    effort: Effort,
    live: Option<&'p mut LiveShots>,
}

/// The pass at the end of the file.
pub struct Finished {
    pub measurements: Measurements,
    pub effort: Effort,
    pub order: StreamOrder,
    pub recorder: AuRecorder,
}

impl<'p, 'w> Pass<'p, 'w> {
    /// `live` gets each shot once it is final.
    pub fn new(
        pool: &'p mut Pool<'w>,
        recorder: AuRecorder,
        order: StreamOrder,
        live: Option<&'p mut LiveShots>,
    ) -> Self {
        Self {
            pool,
            recorder,
            order,
            shots: ShotList::default(),
            estimator: Estimator::default(),
            packets: Vec::new(),
            entries: Vec::new(),
            waiting: VecDeque::new(),
            measured: HashMap::new(),
            measurements: Measurements::new(),
            effort: Effort::default(),
            live,
        }
    }

    /// Reads the file to its end. `progress` gets the number of finished frames. The packets come
    /// from a thread of their own: a film that is still arriving can hold a read back for long, and
    /// the shots that are measured by then must not wait for it.
    pub fn run(
        mut self,
        media: &MediaSource,
        input: &mut format::context::Input,
        stream: usize,
        progress: impl Fn(usize),
    ) -> Result<Finished> {
        std::thread::scope(|scope| -> Result<()> {
            let (sender, packets) = mpsc::sync_channel(READ_AHEAD);
            scope.spawn(move || loop {
                let next = next_packet(media, input, stream);
                let more = matches!(next, Ok(Some(_)));
                // The pass has stopped when nobody takes it.
                if sender.send(next).is_err() || !more {
                    return;
                }
            });
            // The scope waits for the thread, which may be waiting for bytes that never come.
            self.read_all(packets, &progress)
                .inspect_err(|_| media.stop())
        })?;
        self.take_shots(true)?;
        while let Some(next) = self.waiting.front() {
            let start = next.shot.start;
            if !self.collect(true)? {
                anyhow::bail!("the shot at frame {start} was not measured");
            }
            progress(self.measurements.frames.min_pq_12bit.len());
        }
        if let Some(live) = self.live {
            live.write_rows(&self.recorder);
        }
        Ok(Finished {
            measurements: self.measurements,
            effort: self.effort,
            order: self.order,
            recorder: self.recorder,
        })
    }

    /// Takes the packets until the file ends.
    fn read_all(
        &mut self,
        packets: mpsc::Receiver<Result<Option<Packet>>>,
        progress: impl Fn(usize),
    ) -> Result<()> {
        loop {
            match packets.recv_timeout(COLLECT_EVERY) {
                Ok(next) => match next? {
                    Some(packet) => self.read(packet)?,
                    None => return Ok(()),
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    anyhow::bail!("reading the file stopped before its end")
                }
            }
            self.collect(false)?;
            progress(self.measurements.frames.min_pq_12bit.len());
        }
    }

    fn read(&mut self, packet: Packet) -> Result<()> {
        let position = packet.position() as i64;
        let data = packet.data().unwrap_or_default();
        self.recorder.observe_packet(packet.pts(), position, data);
        if let Some(reason) = self.recorder.refusal() {
            return Err(refusal(anyhow::anyhow!("{reason}")));
        }
        let pts = packet.pts().context("a video packet has no pts")?;
        let index = self.packets.len();
        self.packets.push(pts);
        let number = self.order.pictures();
        let Some(coded) = self.order.observe(pts, &packet).map_err(refusal)? else {
            return Ok(());
        };
        let studio = rpu::read(&coded.rpus)
            .map_err(|error| refusal(anyhow::anyhow!("picture {number} of the video {error}")))?;
        let keyframe = coded.keyframe;
        if !coded.skipped {
            self.shots
                .push(Picture {
                    pts,
                    packet: index,
                    keyframe,
                    studio,
                })
                .map_err(refusal)?;
        }
        if keyframe {
            let sets = self.order.changed_sets();
            self.entries.push(EntryPoint {
                pts,
                packet: index,
                position,
                sets: sets.clone(),
            });
            self.effort.keyframes += 1;
            self.pool.submit(Job::Keyframe { packet, sets })?;
        }
        if let Some(live) = &mut self.live {
            live.packet_recorded(&self.recorder);
        }
        self.take_shots(false)
    }

    /// Moves the shots that are complete to the waiting ones.
    fn take_shots(&mut self, end: bool) -> Result<()> {
        let mut new = false;
        while let Some(shot) = self.shots.next_complete(end).map_err(refusal)? {
            self.waiting.push_back(WaitingShot {
                shot,
                decision: None,
            });
            new = true;
        }
        if new {
            self.advance()?;
        }
        Ok(())
    }

    /// Takes the results that are there, and with `wait` at least one while a job runs. Returns
    /// whether there was one.
    fn collect(&mut self, wait: bool) -> Result<bool> {
        let mut new = false;
        while let Some(Measured { pictures, decoded }) = self.pool.finished(wait && !new)? {
            self.effort.decoded += decoded;
            self.measured.extend(pictures);
            new = true;
        }
        if new {
            self.advance()?;
        }
        Ok(new)
    }

    /// Decides and finishes what can be decided and finished, both in shot order.
    fn advance(&mut self) -> Result<()> {
        for waiting in &mut self.waiting {
            if waiting.decision.is_some() {
                continue;
            }
            let pictures = &waiting.shot.pictures;
            let Some(keyframes) = keyframe_lights(pictures, &self.measured) else {
                break;
            };
            let anchors: Vec<u16> = pictures.iter().map(|p| p.studio.anchor).collect();
            let decision = self.estimator.decide(&ShotFacts {
                anchors: &anchors,
                studio_avg: waiting.shot.studio_avg(),
                keyframes: &keyframes,
            });
            let ranges = match decision {
                Decision::Full => {
                    self.effort.full_shots += 1;
                    let missing = |picture: &Picture| !self.measured.contains_key(&picture.pts);
                    decode_ranges(pictures, missing, &self.entries, &self.packets)
                }
                Decision::Estimated {
                    decode_middle: true,
                    ..
                } => {
                    self.effort.middle_pictures += 1;
                    let middle = &pictures[middle_frame(pictures.len())..][..1];
                    decode_ranges(middle, |_| true, &self.entries, &self.packets)
                }
                Decision::Estimated { .. } => Vec::new(),
            };
            let wanted = ranges.iter().flat_map(|r| r.wanted.clone()).collect();
            waiting.decision = Some((decision, wanted));
            for range in ranges {
                self.pool.submit(Job::Range(range))?;
            }
        }
        while let Some(WaitingShot { shot, decision }) = self.waiting.front() {
            let Some((decision, wanted)) = decision else {
                break;
            };
            if !wanted.iter().all(|pts| self.measured.contains_key(pts)) {
                break;
            }
            let finished = final_shot(shot, decision, &self.measured);
            for picture in &shot.pictures {
                self.measured.remove(&picture.pts);
            }
            if let Some(live) = &mut self.live {
                live.shot(&self.recorder, &finished);
            }
            self.measurements.push(finished);
            self.waiting.pop_front();
        }
        Ok(())
    }
}

/// The measured keyframes of a shot, or `None` while one is missing.
fn keyframe_lights(
    pictures: &[Picture],
    measured: &HashMap<i64, PictureLight>,
) -> Option<Vec<KeyframeLight>> {
    pictures
        .iter()
        .enumerate()
        .filter(|(_, picture)| picture.keyframe)
        .map(|(frame, picture)| {
            measured.get(&picture.pts).map(|light| KeyframeLight {
                frame,
                mean_code: light.avg_max_rgb_pq * 4095.0,
                nits: light.luminance_nits,
            })
        })
        .collect()
}

/// The decode jobs for the `wanted` ones of `pictures`, which follow each other on screen.
///
/// The leading pictures of a keyframe are shown before it, so they belong to the part before it.
/// A part starts to decode at the last keyframe shown at or before its first wanted picture:
/// earlier for leading pictures, whose references lie before their own keyframe.
fn decode_ranges(
    pictures: &[Picture],
    wanted: impl Fn(&Picture) -> bool,
    entries: &[EntryPoint],
    packets: &[i64],
) -> Vec<DecodeRange> {
    let mut parts: Vec<Vec<Picture>> = Vec::new();
    for &picture in pictures {
        match parts.last_mut() {
            Some(part) if !(picture.keyframe && part.len() >= PART_PICTURES) => part.push(picture),
            _ => parts.push(vec![picture]),
        }
    }
    parts
        .into_iter()
        .filter_map(|mut part| {
            part.retain(|picture| wanted(picture));
            let first = part.first()?;
            let last = part.iter().map(|picture| picture.packet).max()?;
            // The leading pictures of the first keyframe have no keyframe before them.
            let entry = entries.partition_point(|entry| entry.pts <= first.pts);
            let entry = &entries[entry.saturating_sub(1)];
            Some(DecodeRange {
                position: entry.position,
                packets: packets[entry.packet..=last].to_vec(),
                wanted: part.iter().map(|picture| picture.pts).collect(),
                sets: entry.sets.clone(),
            })
        })
        .collect()
}

fn final_shot(
    shot: &Shot,
    decision: &Decision,
    measured: &HashMap<i64, PictureLight>,
) -> FinalShot {
    let (positions, lights): (Vec<usize>, Vec<PictureLight>) = shot
        .pictures
        .iter()
        .enumerate()
        .filter_map(|(frame, picture)| Some((frame, *measured.get(&picture.pts)?)))
        .unzip();
    let frames: Vec<PictureLight> = (0..shot.pictures.len())
        .map(|frame| lights[nearest(&positions, frame)])
        .collect();
    let mean = |value: fn(&PictureLight) -> f64| {
        frames.iter().map(value).sum::<f64>() / frames.len() as f64
    };
    let start = shot.start as u32;
    let scene = SceneL1Metadata {
        start,
        end: start + frames.len() as u32 - 1,
        min_pq_12bit: pq_to_12bit(frames.iter().map(|frame| frame.min_pq).fold(1.0, f64::min)),
        avg_luma_pq_12bit: pq_to_12bit(mean(|frame| frame.avg_luma_pq)),
        avg_max_rgb_pq_12bit: pq_to_12bit(match decision {
            Decision::Full => mean(|frame| frame.avg_max_rgb_pq),
            // Not the mean of the frames: that would lose what L4 says about the pictures
            // between the keyframes.
            Decision::Estimated { mean_code, .. } => mean_code / 4095.0,
        }),
        max_pq_12bit: pq_to_12bit(
            frames
                .iter()
                .map(|frame| frame.max_rgb_pq)
                .fold(0.0, f64::max),
        ),
        mean_luminance_nits: Some(round_millinits(mean(|frame| frame.luminance_nits))),
    };
    FinalShot { scene, frames }
}

#[cfg(test)]
mod tests;
