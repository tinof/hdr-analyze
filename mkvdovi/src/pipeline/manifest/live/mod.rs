//! `mkvdovi manifest --live-dir` (ROADMAP P15.8, `docs/LIVE_MANIFEST.md`): the manifest in parts
//! while the analyzer still measures. A thread follows the analyzer's live log and writes
//! `header.json`, then `chunk-NNNNNN.json` as shots become final. When the version 1 manifest is
//! built, the parts must say the same; only then does the last chunk follow.
//!
//! The live part never fails the run: whatever goes wrong here ends it with a warning, without a
//! last chunk, and the version 1 manifest is written as without the flag.

mod chunks;
mod header;
mod log;
#[cfg(test)]
mod tests;

use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use dovi_rpu_builder::manifest::PlaybackManifest;

pub(super) use self::chunks::Chunks;
pub(super) use self::header::Settings;
use self::log::{LogReader, Record};
use super::admission::Refusal;
use super::identity::is_same_file;
use super::{rename_into_place, write_through_temp, Paths};
use crate::cli::Args;
use crate::pipeline::analyzer::analysis_sampling;
use crate::progress;

const HEADER: &str = "header.json";

/// How often the thread looks for new lines in the log.
const POLL: Duration = Duration::from_millis(50);

/// The live part of one run.
pub(super) struct Live {
    dir: PathBuf,
    /// The analyzer's live log of this run.
    log: PathBuf,
    /// Chunk files written.
    written: u64,
    /// The last of them is the film's last chunk.
    finished: bool,
    /// The header's temp file. While it is there no other run takes the directory.
    claim: Option<File>,
    /// The directory and the log can be written.
    usable: bool,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.give_up_claim();
    }
}

/// What must hold before any analysis: the analyzer gives a live log with these settings, and
/// `dir` is empty or new, so it never holds chunks of two runs.
pub(super) fn check(dir: &Path, args: &Args) -> Result<(), Refusal> {
    let (_, sample_rate) = analysis_sampling(args.analysis_quality);
    if sample_rate != 1 {
        return Err(Refusal::new(
            "--live-dir needs every frame measured, and --analysis-quality fast skips frames; use accurate or balanced.",
        ));
    }
    match fs::read_dir(dir).map(|mut entries| entries.next().is_none()) {
        Ok(true) => Ok(()),
        Ok(false) => Err(Refusal::new(format!(
            "The --live-dir directory {} is not empty; each run needs an empty or a new one.",
            dir.display()
        ))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Refusal::new(format!(
            "The --live-dir directory {} cannot be used ({error}).",
            dir.display()
        ))),
    }
}

/// `<work dir>/<input stem>.live-<n>.jsonl`, created empty under the first free number. The analyzer
/// empties it again when it starts. A run that it refuses leaves the file as it is, so an older log
/// under the same name would pass for this run's.
fn new_log(input: &str, work_dir: &Path) -> Result<PathBuf> {
    let stem = Path::new(input).file_stem().unwrap_or_default();
    let mut number = 1;
    loop {
        let path = work_dir.join(format!("{}.live-{number}.jsonl", stem.to_string_lossy()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(error) => {
                return Err(error).with_context(|| format!("cannot create {}", path.display()))
            }
        }
    }
}

/// Sets the flag when it goes out of scope, so the thread ends however the analysis does.
struct SetOnDrop<'a>(&'a AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

impl Live {
    /// Creates `dir` and the log's file, once [`check`] and the admission have passed, and takes
    /// `dir` for this run. When one of them cannot be written, the live part ends here, with a
    /// warning ([`usable`](Self::usable)).
    pub(super) fn start(dir: &Path, input: &str, paths: &Paths) -> Result<Self, Refusal> {
        // Any other file in it would keep a later run out, and its reader would find it.
        let outside = |path: &Path| {
            let parent = path.parent().filter(|dir| !dir.as_os_str().is_empty());
            !is_same_file(parent.unwrap_or(Path::new(".")), dir)
        };
        if is_same_file(&paths.work_dir, dir) || !paths.written().into_iter().all(outside) {
            return Err(Refusal::new(format!(
                "The --live-dir directory {} also gets other files of this run; choose another --live-dir, --work-dir or --out.",
                dir.display()
            )));
        }
        let mut live = Self {
            dir: dir.to_path_buf(),
            log: PathBuf::new(),
            written: 0,
            finished: false,
            claim: None,
            usable: false,
        };
        match live.take_directory(input, &paths.work_dir) {
            Ok(true) => live.usable = true,
            Ok(false) => {
                return Err(Refusal::new(format!(
                    "The --live-dir directory {} is not empty: another run took it; each run needs an empty or a new one.",
                    dir.display()
                )))
            }
            Err(error) => live.warn_ended(&format!("{error:#}")),
        }
        Ok(live)
    }

    /// Takes the directory for this run and makes its log. `false`: another run has it. Only one
    /// run can create the header's temp file, and one that comes later finds that run's parts.
    fn take_directory(&mut self, input: &str, work_dir: &Path) -> Result<bool> {
        let dir = self.dir.display().to_string();
        fs::create_dir_all(&self.dir)
            .with_context(|| format!("cannot create the --live-dir directory {dir}"))?;
        let claim = super::with_tmp_suffix(&self.dir.join(HEADER));
        match OpenOptions::new().write(true).create_new(true).open(&claim) {
            Ok(file) => self.claim = Some(file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(false),
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot write to the --live-dir directory {dir}"))
            }
        }
        let entries = fs::read_dir(&self.dir)
            .with_context(|| format!("cannot read the --live-dir directory {dir}"))?;
        if entries.count() != 1 {
            self.give_up_claim();
            return Ok(false);
        }
        self.log = new_log(input, work_dir)?;
        Ok(true)
    }

    /// Removes the header's temp file when no header was written.
    fn give_up_claim(&mut self) {
        if self.claim.take().is_some() {
            let _ = fs::remove_file(super::with_tmp_suffix(&self.dir.join(HEADER)));
        }
    }

    /// The live part, unless it could not start.
    pub(super) fn usable(&mut self) -> Option<&mut Self> {
        self.usable.then_some(self)
    }

    /// The analyzer's option that writes the log.
    pub(super) fn analyzer_args(&self) -> [String; 2] {
        [
            "--live-log".to_owned(),
            self.log.to_string_lossy().into_owned(),
        ]
    }

    /// Runs `analysis`, the analyzer, and writes the live manifest beside it. `None` in place of
    /// the chunks: the live part has ended, with a warning.
    pub(super) fn during<T>(
        &mut self,
        settings: &Settings<'_>,
        analysis: impl FnOnce() -> T,
    ) -> (T, Option<Chunks>) {
        let ended = AtomicBool::new(false);
        let outcome = std::thread::scope(|scope| {
            let follower = scope.spawn(|| match self.follow(settings, &ended) {
                Ok(chunks) => Some(chunks),
                Err(reason) => {
                    self.warn_ended(&reason);
                    None
                }
            });
            let result = {
                let _ended = SetOnDrop(&ended);
                analysis()
            };
            (result, follower.join().ok().flatten())
        });
        self.give_up_claim();
        outcome
    }

    /// Follows the log to its end and writes each file once nothing can change it. `ended`: the
    /// analyzer is gone, so what the log holds now is all of it.
    fn follow(&mut self, settings: &Settings<'_>, ended: &AtomicBool) -> Result<Chunks, String> {
        let mut log = LogReader::open(&self.log)
            .map_err(|error| format!("the live log cannot be read ({error})"))?;
        let mut chunks: Option<Chunks> = None;
        loop {
            // Before the read: a line written after it is not missed.
            let no_more = ended.load(Ordering::Acquire);
            let Some(record) = log.next()? else {
                if no_more {
                    return Err("the analyzer ended before its live log did".to_owned());
                }
                std::thread::sleep(POLL);
                continue;
            };
            let chunks = match (record, &mut chunks) {
                (Record::Stopped { reason }, _) => {
                    return Err(format!("the analyzer stopped its live log: {reason}"))
                }
                (Record::Start(start), chunks @ None) => {
                    let (header, sidecar) = header::from_start(&start, settings)?;
                    let started = Chunks::new(&header, settings.look.cloned(), sidecar)?;
                    self.write_header(&header)?;
                    chunks.insert(started)
                }
                (Record::Aus(rows), Some(chunks)) => {
                    chunks.add_rows(rows)?;
                    chunks
                }
                (Record::Shot(shot), Some(chunks)) => {
                    chunks.add_shot(shot)?;
                    chunks
                }
                (Record::End {}, Some(chunks)) => {
                    chunks.complete();
                    chunks
                }
                _ => return Err("the live log's records are out of order".to_owned()),
            };
            while let Some(chunk) = chunks.next()? {
                self.write_chunk(&chunk)?;
            }
            if chunks.is_complete() {
                break;
            }
        }
        chunks.ok_or_else(|| "the live log is empty".to_owned())
    }

    /// The last chunk for [`write_last`](Self::write_last), when the chunks say what `manifest`,
    /// the finished one, says. `None` with a warning when they do not.
    pub(super) fn last_chunk(
        &self,
        mut chunks: Chunks,
        manifest: &PlaybackManifest,
    ) -> Option<String> {
        match chunks.last(manifest) {
            Ok(chunk) => Some(chunk),
            Err(reason) => {
                progress::print_warn(&format!(
                    "The live manifest gets no last chunk, because it does not say what the finished manifest says: {reason}."
                ));
                None
            }
        }
    }

    /// Writes the last chunk, after the version 1 manifest.
    pub(super) fn write_last(&mut self, chunk: &str) {
        match self.write_chunk(chunk) {
            Ok(()) => self.finished = true,
            Err(reason) => self.warn_ended(&reason),
        }
    }

    fn write_chunk(&mut self, chunk: &str) -> Result<(), String> {
        self.write(&format!("chunk-{:06}.json", self.written), chunk)?;
        self.written += 1;
        Ok(())
    }

    /// The header, through the temp file this run took the directory with.
    fn write_header(&mut self, text: &str) -> Result<(), String> {
        let path = self.dir.join(HEADER);
        let claim = self.claim.take().ok_or("the header is there already")?;
        rename_into_place(claim, &super::with_tmp_suffix(&path), &path, text)
            .map_err(|error| format!("{error:#}"))
    }

    /// One file of the directory, complete from the moment its name is there.
    fn write(&self, name: &str, text: &str) -> Result<(), String> {
        let path = self.dir.join(name);
        write_through_temp(&path, &super::with_tmp_suffix(&path), text)
            .map_err(|error| format!("{error:#}"))
    }

    fn warn_ended(&self, reason: &str) {
        progress::print_warn(&format!(
            "The live manifest ends after {} chunks: {reason}. The run goes on.",
            self.written
        ));
    }

    /// The run's last line: how many chunks there are, and whether the last one is.
    pub(super) fn report(&self) {
        let (count, dir) = (self.written, self.dir.display());
        if self.finished {
            progress::print_info(&format!(
                "Live manifest: {count} chunks written to {dir}, the last one included."
            ));
        } else {
            progress::print_warn(&format!(
                "Live manifest: {count} chunks written to {dir}, without the last one."
            ));
        }
    }
}
