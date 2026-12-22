//! The analyzer's live log (`--live-log`, version 1) as mkvdovi reads it: a cross-binary contract
//! with `hdr_analyzer_mvp/src/live_log.rs`, defined on each side with no crate link. Format:
//! `docs/FORMAT_COMPATIBILITY.md` "Live log".

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::super::au_table::{TableAus, TableSource, TableTrack};
use crate::metadata::L1SidecarScene;

pub(super) const LIVE_LOG_FORMAT: &str = "hdr-analyze.live-log";
pub(super) const LIVE_LOG_VERSION: u64 = 1;

/// One line of the log.
#[derive(Debug, Deserialize)]
#[serde(tag = "record", rename_all = "lowercase")]
pub(super) enum Record {
    Start(Box<Start>),
    Aus(Rows),
    Shot(Shot),
    /// The log is complete. Its totals are not read: the finished manifest checks all of it.
    End {},
    Stopped {
        reason: String,
    },
}

/// What is fixed before the first shot. The AU table's fields have its names and shapes.
#[derive(Debug, Deserialize)]
pub(super) struct Start {
    pub(super) format: String,
    pub(super) version: u64,
    pub(super) analyzer_version: String,
    pub(super) au_table_version: u64,
    pub(super) source: TableSource,
    pub(super) track: TableTrack,
    pub(super) leading_skipped: u64,
    pub(super) scene: Value,
    /// The L1 sidecar without `scenes`, `frames`, `light_level` and `source.stream_frames`.
    pub(super) sidecar: Value,
}

/// Rows of the AU table in decode order, from decode index `start`.
#[derive(Debug, Deserialize)]
pub(super) struct Rows {
    pub(super) start: u64,
    #[serde(flatten)]
    pub(super) rows: TableAus,
}

/// A final shot, in measured frames like the sidecar.
#[derive(Debug, Deserialize)]
pub(super) struct Shot {
    pub(super) index: u64,
    pub(super) scene: L1SidecarScene,
    /// The light level of each of its frames (PQ only).
    #[serde(default)]
    pub(super) luminance_nits: Vec<f64>,
}

/// A log that is still being written.
pub(super) struct LogReader {
    file: BufReader<File>,
    /// The line read so far, without its end.
    line: Vec<u8>,
}

impl LogReader {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            file: BufReader::new(File::open(path)?),
            line: Vec::new(),
        })
    }

    /// The next record, or `None` when no complete line is there yet. A line counts once its line
    /// break is there. One that does not parse is the end of the log, as an error.
    pub(super) fn next(&mut self) -> Result<Option<Record>, String> {
        loop {
            self.file
                .read_until(b'\n', &mut self.line)
                .map_err(|error| format!("the live log cannot be read ({error})"))?;
            if self.line.last() != Some(&b'\n') {
                return Ok(None);
            }
            let line = std::mem::take(&mut self.line);
            if !line.trim_ascii().is_empty() {
                return serde_json::from_slice(&line).map(Some).map_err(|error| {
                    format!("the live log has a line that does not parse ({error})")
                });
            }
        }
    }
}
