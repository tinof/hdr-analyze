//! The live log (`--live-log`, version 1): the measurements of a run as JSON lines, each written
//! once it is final, so a reader can use the first shots while the rest is still being measured.
//! `docs/FORMAT_COMPATIBILITY.md` "Live log" is the format.
//!
//! This module only writes records. It takes them as finished values and knows nothing of the
//! frame loop, so every measurement mode can write the same log; `pipeline::live` decides what is
//! final. The log never fails the run: a write error ends the log, not the analysis.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::au_table::{AuSource, AuTrack, Aus, RecordedAus, SceneSettings, AU_TABLE_VERSION};
use crate::l1_sidecar::{L1Sidecar, SceneL1Metadata};

pub const LIVE_LOG_FORMAT: &str = "hdr-analyze.live-log";
pub const LIVE_LOG_VERSION: u32 = 1;

/// What is fixed before the first shot. The AU table's fields keep its names and shapes.
#[derive(Debug, Serialize)]
pub struct LiveStart {
    pub format: &'static str,
    pub version: u32,
    pub analyzer_version: String,
    pub au_table_version: u32,
    pub source: AuSource,
    pub track: AuTrack,
    pub leading_skipped: u64,
    pub scene: SceneSettings,
    /// The sidecar without what the end of the film decides ([`sidecar_head`]).
    pub sidecar: serde_json::Value,
}

/// Rows of the AU table, in decode order. The indices are those of the whole table.
#[derive(Debug, Serialize)]
pub struct LiveAus {
    /// Decode index of the first row, equal to the number of rows before it.
    pub start: u64,
    #[serde(flatten)]
    pub rows: Aus,
}

impl LiveStart {
    /// The record once the leading pictures are counted. `sidecar` is one without measurements.
    pub fn new(
        recorded: &RecordedAus<'_>,
        scene: SceneSettings,
        sidecar: &L1Sidecar,
    ) -> Result<Self> {
        Ok(Self {
            format: LIVE_LOG_FORMAT,
            version: LIVE_LOG_VERSION,
            analyzer_version: crate::cli::VERSION.to_owned(),
            au_table_version: AU_TABLE_VERSION,
            source: recorded.source.clone(),
            track: recorded.track.clone(),
            leading_skipped: recorded.leading.skipped(),
            scene,
            sidecar: sidecar_head(sidecar)?,
        })
    }
}

impl LiveAus {
    /// The recorded rows from decode index `start` on; `None` when there is none.
    pub fn from_recorded(recorded: &RecordedAus<'_>, start: usize) -> Option<Self> {
        let pts = &recorded.pts[start..];
        let &pts_first = pts.first()?;
        let from = start as u64;
        let non_picture = recorded.non_picture.partition_point(|&index| index < from);
        let irap = recorded
            .irap_crc32
            .partition_point(|&(index, _)| index < from);
        Some(Self {
            start: from,
            rows: Aus {
                count: pts.len() as u64,
                pts_first,
                pts_delta: pts
                    .windows(2)
                    .map(|pair| pair[1].wrapping_sub(pair[0]))
                    .collect(),
                size: recorded.size[start..].to_vec(),
                non_picture: recorded.non_picture[non_picture..].to_vec(),
                irap_crc32: recorded.irap_crc32[irap..].to_vec(),
            },
        })
    }
}

/// One final shot, in measured frames like the sidecar.
#[derive(Debug, Serialize)]
pub struct LiveShot {
    pub index: u64,
    /// The sidecar's entry of this scene.
    pub scene: SceneL1Metadata,
    /// The sidecar's `frames.luminance_nits` from `scene.start` to `scene.end` (PQ only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub luminance_nits: Vec<f64>,
}

/// The last record of a complete log, written after the sidecar and the AU table.
#[derive(Debug, Serialize)]
pub struct LiveEnd {
    pub aus: u64,
    /// The sidecar's `source.stream_frames`.
    pub stream_frames: u64,
    pub shots: u64,
    pub sidecar_sha256: String,
}

#[derive(Serialize)]
#[serde(tag = "record", rename_all = "lowercase")]
enum Record<'a> {
    Start(&'a LiveStart),
    Aus(&'a LiveAus),
    Shot(&'a LiveShot),
    End(&'a LiveEnd),
    Stopped { reason: &'a str },
}

/// The sidecar's fields that are fixed once the crop and the leading pictures are known. `sidecar`
/// is one without measurements; its scenes, frames and picture count are left out.
pub fn sidecar_head(sidecar: &L1Sidecar) -> Result<serde_json::Value> {
    let mut head = serde_json::to_value(sidecar)?;
    if let Some(fields) = head.as_object_mut() {
        for total in ["scenes", "frames", "light_level"] {
            fields.remove(total);
        }
    }
    if let Some(source) = head["source"].as_object_mut() {
        source.remove("stream_frames");
    }
    Ok(head)
}

/// Writes the log. It ends with `end` or `stopped`; a log without either was cut off.
#[derive(Debug)]
pub struct LiveLog {
    path: PathBuf,
    /// `None` once the last record is written.
    file: Option<File>,
}

impl LiveLog {
    /// Creates the log, or empties the one of an earlier run.
    pub fn create(path: &Path) -> Result<Self> {
        let file = File::create(path)
            .with_context(|| format!("Failed to create live log {}", path.display()))?;
        Ok(Self {
            path: path.to_owned(),
            file: Some(file),
        })
    }

    /// Whether the log still takes records.
    pub fn is_open(&self) -> bool {
        self.file.is_some()
    }

    pub fn start(&mut self, start: &LiveStart) {
        self.write(&Record::Start(start));
    }

    pub fn aus(&mut self, aus: &LiveAus) {
        self.write(&Record::Aus(aus));
    }

    pub fn shot(&mut self, shot: &LiveShot) {
        self.write(&Record::Shot(shot));
    }

    /// Completes the log.
    pub fn end(&mut self, end: &LiveEnd) {
        self.write(&Record::End(end));
        if self.file.take().is_some() {
            println!("Wrote live log: {}", self.path.display());
        }
    }

    /// Ends the log early.
    pub fn stop(&mut self, reason: &str) {
        if self.is_open() {
            eprintln!(
                "Live log {} stopped: {reason}. The analysis goes on.",
                self.path.display()
            );
            self.write(&Record::Stopped { reason });
            self.file = None;
        }
    }

    /// One record is one write, so a reader sees whole lines.
    fn write(&mut self, record: &Record<'_>) {
        let Some(file) = &mut self.file else {
            return;
        };
        let written = serde_json::to_string(record)
            .map_err(std::io::Error::from)
            .and_then(|line| file.write_all(format!("{line}\n").as_bytes()));
        if let Err(error) = written {
            eprintln!(
                "Live log {} stopped: {error}. The analysis goes on.",
                self.path.display()
            );
            // The failed write may have left part of a line, so the last record starts a new one.
            let reason = format!("the log could not be written: {error}");
            if let Ok(line) = serde_json::to_string(&Record::Stopped { reason: &reason }) {
                let _ = file.write_all(format!("\n{line}\n").as_bytes());
            }
            self.file = None;
        }
    }
}

impl Drop for LiveLog {
    /// A run that fails ends its log too.
    fn drop(&mut self) {
        if self.is_open() {
            self.write(&Record::Stopped {
                reason: "the run failed",
            });
        }
    }
}

#[cfg(test)]
#[path = "live_log_tests.rs"]
mod tests;
