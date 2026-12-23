//! `--live-log` for the light measurement: a shot goes into the log once the pass has finished it
//! (`pass::Measurements::push`), which is final and in order. How many AU rows are there by then
//! depends on the decode threads; a reader must not care (`docs/LIVE_MANIFEST.md`).

use std::path::Path;

use anyhow::Result;

use super::pass::FinalShot;
use super::studio_scenes;
use crate::au_table::{AuRecorder, AuTable};
use crate::l1_sidecar::{round_millinits, L1Sidecar};
use crate::live_log::{LiveAus, LiveEnd, LiveLog, LiveShot, LiveStart};

pub struct LiveShots {
    log: LiveLog,
    /// The sidecar before any measurement. Its leading pictures are counted when the log starts.
    unmeasured: L1Sidecar,
    started: bool,
    /// AU rows written.
    rows: usize,
    shots: u64,
}

impl LiveShots {
    pub fn create(path: &Path, unmeasured: L1Sidecar) -> Result<Self> {
        Ok(Self {
            log: LiveLog::create(path)?,
            unmeasured,
            started: false,
            rows: 0,
            shots: 0,
        })
    }

    /// Starts the log as soon as the leading pictures at the start of the film are counted, which
    /// takes no measurement.
    pub fn packet_recorded(&mut self, recorder: &AuRecorder) {
        if self.started || !self.log.is_open() {
            return;
        }
        if recorder
            .recorded()
            .is_ok_and(|recorded| !recorded.leading.is_settled())
        {
            return;
        }
        if let Err(reason) = self.start(recorder) {
            self.log.stop(&reason);
        }
    }

    /// Writes the next shot and the rows recorded so far, those of its pictures among them.
    pub fn shot(&mut self, recorder: &AuRecorder, shot: &FinalShot) {
        if !self.log.is_open() {
            return;
        }
        // A film of leading pictures only: they are counted once its end is known.
        if !self.started {
            if let Err(reason) = self.start(recorder) {
                self.log.stop(&reason);
                return;
            }
        }
        self.write_rows(recorder);
        self.log.shot(&LiveShot {
            index: self.shots,
            scene: shot.scene.clone(),
            luminance_nits: shot
                .frames
                .iter()
                .map(|frame| round_millinits(frame.luminance_nits))
                .collect(),
        });
        self.shots += 1;
    }

    fn start(&mut self, recorder: &AuRecorder) -> Result<(), String> {
        let recorded = recorder.recorded()?;
        self.unmeasured.source.leading_skipped_frames = recorded.leading.skipped();
        let start = LiveStart::new(&recorded, studio_scenes(), &self.unmeasured)
            .map_err(|error| error.to_string())?;
        self.log.start(&start);
        self.started = true;
        Ok(())
    }

    /// Every recorded row that is not in the log yet.
    pub fn write_rows(&mut self, recorder: &AuRecorder) {
        match recorder.recorded() {
            Ok(recorded) => {
                if let Some(rows) = LiveAus::from_recorded(&recorded, self.rows) {
                    self.log.aus(&rows);
                    self.rows = recorded.pts.len();
                }
            }
            Err(reason) => self.log.stop(reason),
        }
    }

    /// Completes the log, once the sidecar and the table are written.
    pub fn end(&mut self, table: &AuTable, stream_frames: u64) {
        self.log.end(&LiveEnd {
            aus: table.aus.count,
            stream_frames,
            shots: self.shots,
            sidecar_sha256: table.sidecar_sha256.clone().unwrap_or_default(),
        });
    }
}
