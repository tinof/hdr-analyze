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
        if let Some(parent) = partial
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        // `create_dir`, not `create_dir_all`: a leftover directory of a killed run with the same
        // pid would otherwise be reused, and its files would end up in the finished output.
        std::fs::create_dir(&partial).with_context(|| {
            format!(
                "creating {} (remove it if a killed run left it behind)",
                partial.display()
            )
        })?;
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

    /// Moves the finished directory into place. On failure the partial directory is removed, so
    /// no finished-looking report stays behind.
    pub fn finish(self) -> Result<PathBuf> {
        let moved = if self.target.exists() {
            Err(anyhow::anyhow!(
                "--out {} appeared during the run",
                self.target.display()
            ))
        } else {
            std::fs::rename(&self.partial, &self.target).with_context(|| {
                format!(
                    "moving {} to {}",
                    self.partial.display(),
                    self.target.display()
                )
            })
        };
        match moved {
            Ok(()) => Ok(self.target),
            Err(error) => {
                self.abandon();
                Err(error)
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn partial_of(out: &Path) -> PathBuf {
        let mut name = out.file_name().unwrap().to_os_string();
        name.push(format!(".partial-{}", std::process::id()));
        out.with_file_name(name)
    }

    #[test]
    fn a_leftover_partial_directory_is_refused_not_reused() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("review");
        let stale = partial_of(&out);
        std::fs::create_dir(&stale).unwrap();
        std::fs::write(stale.join("frames.csv"), b"stale").unwrap();
        let error = Output::create(&out)
            .err()
            .expect("a leftover partial must be refused");
        assert!(format!("{error:#}").contains("killed run"), "{error:#}");
        // The leftover stays untouched for the user to inspect.
        assert_eq!(std::fs::read(stale.join("frames.csv")).unwrap(), b"stale");
    }

    #[test]
    fn a_fresh_partial_directory_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("nested").join("review");
        let mut output = Output::create(&out).unwrap();
        output.write("run.json", b"{}").unwrap();
        assert_eq!(output.finish().unwrap(), out);
        assert_eq!(std::fs::read(out.join("run.json")).unwrap(), b"{}");
        assert!(!partial_of(&out).exists());
    }

    #[test]
    fn a_failed_finish_removes_the_partial_directory() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("review");
        let mut output = Output::create(&out).unwrap();
        output.write("run.json", b"{}").unwrap();
        // Another process creates --out while the run works.
        std::fs::create_dir(&out).unwrap();
        let error = output
            .finish()
            .expect_err("an --out that appeared must fail");
        assert!(
            format!("{error:#}").contains("appeared during the run"),
            "{error:#}"
        );
        assert!(
            !partial_of(&out).exists(),
            "the partial directory stayed behind"
        );
        assert!(std::fs::read_dir(&out).unwrap().next().is_none());
    }
}
