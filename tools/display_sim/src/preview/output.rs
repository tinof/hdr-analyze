//! The output directory. A run writes into `<out>.partial-<pid>` beside it and renames that to
//! `<out>` only once every check has passed, so a failed run leaves no report that looks
//! finished: on an error the partial directory is removed. Every file written is hashed for
//! `run.json`.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};

use crate::preview::identity::{file_sha256, sha256_hex};

pub struct Output {
    target: PathBuf,
    partial: PathBuf,
    /// SHA-256 of each file, by path relative to the output directory.
    hashes: BTreeMap<String, String>,
    /// Files written through a writer; hashed when the run finishes.
    streamed: Vec<String>,
}

impl Output {
    /// Refuses an existing `out`; creates the partial directory.
    pub fn create(out: &Path) -> Result<Self> {
        ensure!(
            !out.exists(),
            "--out {} exists; choose a new directory",
            out.display()
        );
        let name = out
            .file_name()
            .with_context(|| format!("--out {} names no directory", out.display()))?;
        let mut partial_name = name.to_os_string();
        partial_name.push(format!(".partial-{}", std::process::id()));
        let partial = out.with_file_name(partial_name);
        std::fs::create_dir_all(&partial)
            .with_context(|| format!("creating {}", partial.display()))?;
        Ok(Self {
            target: out.to_path_buf(),
            partial,
            hashes: BTreeMap::new(),
            streamed: Vec::new(),
        })
    }

    fn path(&self, relative: &str) -> Result<PathBuf> {
        let path = self.partial.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        Ok(path)
    }

    /// Writes a whole file.
    pub fn write(&mut self, relative: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path(relative)?;
        std::fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
        self.hashes.insert(relative.to_owned(), sha256_hex(bytes));
        Ok(())
    }

    /// A buffered writer for a file written row by row.
    pub fn writer(&mut self, relative: &str) -> Result<BufWriter<File>> {
        let path = self.path(relative)?;
        let file = File::create(&path).with_context(|| format!("creating {}", path.display()))?;
        self.streamed.push(relative.to_owned());
        Ok(BufWriter::new(file))
    }

    /// The hashes of every file so far, the streamed ones read back.
    pub fn hashes(&mut self) -> Result<&BTreeMap<String, String>> {
        for relative in std::mem::take(&mut self.streamed) {
            let digest = file_sha256(&self.partial.join(&relative))?;
            self.hashes.insert(relative, digest);
        }
        Ok(&self.hashes)
    }

    /// Moves the finished directory into place.
    pub fn finish(self) -> Result<PathBuf> {
        ensure!(
            !self.target.exists(),
            "--out {} appeared during the run",
            self.target.display()
        );
        std::fs::rename(&self.partial, &self.target).with_context(|| {
            format!(
                "moving {} to {}",
                self.partial.display(),
                self.target.display()
            )
        })?;
        Ok(self.target)
    }

    /// Removes the partial directory after a failure.
    pub fn abandon(self) {
        if let Err(error) = std::fs::remove_dir_all(&self.partial) {
            eprintln!(
                "display_preview: could not remove the partial output {}: {error}",
                self.partial.display()
            );
        }
    }
}

/// Writes one CSV line, cells joined by commas.
pub fn csv_line(out: &mut impl Write, cells: &[String]) -> Result<()> {
    writeln!(out, "{}", cells.join(",")).context("writing a CSV line")
}
