//! The files of a `--light` run: the version 10 sidecar and the AU table bound to it.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::au_table::{au_table_path, hex_sha256, write_au_table, AuTable};
use crate::l1_sidecar::{sidecar_path, temp_path, L1Sidecar};

pub struct Written {
    pub sidecar: PathBuf,
    pub table: PathBuf,
}

/// The sidecar's bytes and their digest, which the AU table carries.
pub fn serialize(sidecar: &L1Sidecar) -> Result<(Vec<u8>, String)> {
    let bytes = serde_json::to_vec_pretty(sidecar).context("cannot serialize the L1 sidecar")?;
    let digest = hex_sha256(&bytes);
    Ok((bytes, digest))
}

/// Writes both files or neither. The sidecar goes last: a sidecar without its table would look
/// like a finished measurement.
pub fn write(output: &Path, sidecar: &[u8], table: &AuTable) -> Result<Written> {
    let written = Written {
        sidecar: sidecar_path(output),
        table: au_table_path(output),
    };
    let temp = temp_path(&written.sidecar);
    let result = remove_if_present(&temp)
        .and_then(|_| remove_if_present(&temp_path(&written.table)))
        .and_then(|_| {
            File::create_new(&temp)
                .and_then(|mut file| file.write_all(sidecar))
                .with_context(|| format!("cannot write {}", temp.display()))
        })
        .and_then(|()| write_au_table(&written.table, table))
        .and_then(|()| {
            std::fs::rename(&temp, &written.sidecar)
                .with_context(|| format!("cannot write {}", written.sidecar.display()))
        });
    if let Err(error) = result {
        for left in [&temp, &written.table, &temp_path(&written.table)] {
            // Most of them do not exist; the error to report is the first one.
            std::fs::remove_file(left).ok();
        }
        return Err(error);
    }
    Ok(written)
}

/// Writing to a name follows a link that is already there; removing the name first does not.
pub fn remove_if_present(path: &Path) -> Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("cannot remove {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::au_table::{AuRecorder, AuSource, AuTrack, SceneSettings};
    use crate::leading_pictures::NalFraming;

    fn table() -> AuTable {
        let mut recorder = AuRecorder::from_parts(
            NalFraming::LengthPrefixed(4),
            AuSource {
                file_name: "in.mkv".into(),
                size_bytes: 1,
                head_sha256: String::new(),
                tail_sha256: String::new(),
            },
            AuTrack {
                container: "matroska".into(),
                codec: "hevc".into(),
                width: 2,
                height: 2,
                codec_private_sha256: String::new(),
                time_base: [1, 1000],
            },
        );
        recorder.observe_packet(Some(0), 100, &[0, 0, 0, 3, 19 << 1, 1, 0x80]);
        recorder.set_output_pts(vec![Some(0)]);
        let settings = SceneSettings {
            detector: "studio".into(),
            metric: String::new(),
            threshold: 0.0,
            min_length: 0,
        };
        recorder.finish(None, settings).unwrap()
    }

    fn names(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn both_files_are_written_without_temporary_ones() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("m.bin");
        write(&output, b"{}", &table()).unwrap();
        assert_eq!(names(directory.path()), ["m.bin.au.json", "m.bin.l1.json"]);
    }

    /// A link left under a temporary name must not become the way into another file.
    #[cfg(unix)]
    #[test]
    fn a_link_under_a_temporary_name_is_replaced_and_not_followed() {
        for link in ["m.bin.l1.json.tmp", "m.bin.au.json.tmp"] {
            let directory = tempfile::tempdir().unwrap();
            let other = directory.path().join("other");
            std::fs::write(&other, b"keep").unwrap();
            std::os::unix::fs::symlink(&other, directory.path().join(link)).unwrap();
            let output = directory.path().join("m.bin");
            let written = write(&output, b"{}", &table()).unwrap();
            assert_eq!(std::fs::read(&other).unwrap(), b"keep", "{link}");
            for path in [&written.sidecar, &written.table] {
                assert!(!path.is_symlink(), "{link}");
            }
            assert_eq!(
                names(directory.path()),
                ["m.bin.au.json", "m.bin.l1.json", "other"]
            );
        }
    }

    /// A directory in the place of one of the files makes its rename fail.
    #[test]
    fn a_failed_write_leaves_neither_file() {
        for blocked in ["m.bin.l1.json", "m.bin.au.json"] {
            let directory = tempfile::tempdir().unwrap();
            std::fs::create_dir(directory.path().join(blocked)).unwrap();
            let output = directory.path().join("m.bin");
            assert!(write(&output, b"{}", &table()).is_err());
            assert_eq!(names(directory.path()), [blocked]);
        }
    }
}
