//! The source file's identity as the playback manifest states it (docs/PLAYBACK_MANIFEST.md,
//! "AU table"): its size, the SHA-256 of its first and last MiB and the lookup key, SHA-256 of
//! (size as a big-endian u64, head digest, tail digest) over the 32 raw bytes of each digest.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

/// Bytes hashed at each end of the source.
pub const CHUNK_BYTES: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceIdentity {
    pub size_bytes: u64,
    pub head_sha256: String,
    pub tail_sha256: String,
    pub lookup_key: String,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("'{text}' is not a hex digest");
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).context("hex digit"))
        .collect()
}

/// SHA-256 of (size, big-endian ‖ raw head digest ‖ raw tail digest).
pub fn lookup_key(size_bytes: u64, head_sha256: &str, tail_sha256: &str) -> Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(size_bytes.to_be_bytes());
    hasher.update(unhex(head_sha256)?);
    hasher.update(unhex(tail_sha256)?);
    Ok(hex(&hasher.finalize()))
}

fn hash_range(file: &mut File, start: u64, length: u64) -> Result<String> {
    file.seek(SeekFrom::Start(start))?;
    let mut buffer = Vec::new();
    file.take(length).read_to_end(&mut buffer)?;
    if buffer.len() as u64 != length {
        bail!("short read: {} of {length} bytes", buffer.len());
    }
    Ok(sha256_hex(&buffer))
}

/// The identity read from the file itself.
pub fn source_identity(path: &Path) -> Result<SourceIdentity> {
    let mut file =
        File::open(path).with_context(|| format!("opening the source {}", path.display()))?;
    let size_bytes = file
        .metadata()
        .with_context(|| format!("reading the size of {}", path.display()))?
        .len();
    let head = size_bytes.min(CHUNK_BYTES);
    let tail_start = size_bytes.saturating_sub(CHUNK_BYTES);
    let head_sha256 = hash_range(&mut file, 0, head)
        .with_context(|| format!("hashing the start of {}", path.display()))?;
    let tail_sha256 = hash_range(&mut file, tail_start, size_bytes - tail_start)
        .with_context(|| format!("hashing the end of {}", path.display()))?;
    let lookup_key = lookup_key(size_bytes, &head_sha256, &tail_sha256)?;
    Ok(SourceIdentity {
        size_bytes,
        head_sha256,
        tail_sha256,
        lookup_key,
    })
}

/// SHA-256 of a whole file, read in chunks.
pub fn file_sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let read = file
            .read(&mut buffer)
            .with_context(|| format!("reading {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FIPS 180-2's SHA-256 test vector for "abc".
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn digests_match_the_fips_vector_and_hash_both_ends() {
        assert_eq!(sha256_hex(b"abc"), ABC);
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("small");
        std::fs::write(&small, b"abc").unwrap();
        let identity = source_identity(&small).unwrap();
        assert_eq!(
            (identity.size_bytes, identity.head_sha256.as_str()),
            (3, ABC)
        );
        assert_eq!(identity.tail_sha256, ABC);
        assert_eq!(file_sha256(&small).unwrap(), ABC);

        // Over 2 MiB the head and the tail are distinct ranges.
        let bytes: Vec<u8> = (0..(2 * CHUNK_BYTES + 5))
            .map(|i| (i % 251) as u8)
            .collect();
        let large = dir.path().join("large");
        std::fs::write(&large, &bytes).unwrap();
        let identity = source_identity(&large).unwrap();
        let chunk = CHUNK_BYTES as usize;
        assert_eq!(identity.head_sha256, sha256_hex(&bytes[..chunk]));
        assert_eq!(
            identity.tail_sha256,
            sha256_hex(&bytes[bytes.len() - chunk..])
        );
        assert_ne!(identity.head_sha256, identity.tail_sha256);
    }

    /// The key over 72 bytes, built here byte by byte.
    #[test]
    fn the_lookup_key_hashes_the_size_and_the_raw_digests() {
        let mut bytes = 3u64.to_be_bytes().to_vec();
        let raw: Vec<u8> = (0..32)
            .map(|i| u8::from_str_radix(&ABC[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        bytes.extend(&raw);
        bytes.extend(&raw);
        assert_eq!(bytes.len(), 72);
        assert_eq!(lookup_key(3, ABC, ABC).unwrap(), sha256_hex(&bytes));
        assert!(lookup_key(3, "xyz", ABC).is_err());
    }
}
