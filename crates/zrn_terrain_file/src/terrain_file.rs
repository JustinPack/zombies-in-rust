//! Disk-loading path for a prepared `PZCHNK02` terrain file: one read, the
//! baseline's file window, and SHA-256 trailer verification using the
//! same `ring` provider as the world and starter pack readers;
//! the checksum covers exactly the same bytes passed to the bootstrap.
//!
//! This module does **not** parse terrain and does **not** verify the world
//! fingerprint — those remain the bootstrap's job
//! ([`bootstrap_prepared_world`](crate::prepared_terrain::bootstrap_prepared_world)),
//! and the two checks stay separate by construction:
//!
//! 1. here: the file length lies in the baseline's `96..=192 MiB` window,
//!    the file is read exactly once, and the trailing 32 bytes equal the
//!    SHA-256 of every preceding byte (`ring`,
//!    pinned by a published known-answer vector);
//! 2. there: the body's magic, embedded fingerprint versus the
//!    independently supplied expectation, header formulas, and every
//!    chunk record.
//!
//! The verified body is returned unchanged, so callers pass the exact
//! bytes that were checksummed to the existing bootstrap — no re-read, no
//! re-parse, no hash substitute.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::prepared_terrain::{FILE_LIMIT, TRAILER_LEN};
use ring::digest::{SHA256, digest};

fn sha256(data: &[u8]) -> [u8; 32] {
    digest(&SHA256, data)
        .as_ref()
        .try_into()
        .expect("SHA-256 has 32 bytes")
}

/// Why a disk load was refused. None of these expose terrain: a refusal
/// happens before any body is returned.
#[derive(Debug)]
pub enum TerrainFileError {
    /// The file could not be opened, sized, or read exactly.
    Io(std::io::Error),
    /// The file length falls outside the baseline's `96..=192 MiB` window
    /// (measured on disk, before any read).
    FileLimit { file_len: u64 },
    /// The trailing 32 bytes are not the SHA-256 of the preceding bytes.
    TrailerMismatch,
}

impl std::fmt::Display for TerrainFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "terrain file I/O: {e}"),
            Self::FileLimit { file_len } => write!(
                f,
                "terrain file length {file_len} outside the 96..={FILE_LIMIT} window"
            ),
            Self::TrailerMismatch => {
                f.write_str("terrain file trailer does not match the body's SHA-256")
            }
        }
    }
}

impl std::error::Error for TerrainFileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

/// Load and verify one prepared terrain file, returning the **body** —
/// every byte except the 32-byte SHA-256 trailer — for the existing
/// bootstrap.
///
/// The file is read exactly once (capped at `FILE_LIMIT + 1` bytes, exactly
/// the baseline's `Terrain::load` shape), so a file that grew between the
/// size check and the read is refused rather than truncated silently.
pub fn load_verified_body(path: &Path) -> Result<Vec<u8>, TerrainFileError> {
    open_verified(path).map(|(_, body)| body)
}

/// Keep the original read-only handle for authenticated chunk page faults.
pub fn open_verified(path: &Path) -> Result<(File, Vec<u8>), TerrainFileError> {
    let file = File::open(path).map_err(TerrainFileError::Io)?;
    let len = file.metadata().map_err(TerrainFileError::Io)?.len();
    if !(96..=FILE_LIMIT as u64).contains(&len) {
        return Err(TerrainFileError::FileLimit { file_len: len });
    }
    let mut bytes = Vec::with_capacity(len.min(FILE_LIMIT as u64) as usize);
    (&file)
        .take(FILE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(TerrainFileError::Io)?;
    if bytes.len() as u64 != len {
        return Err(TerrainFileError::Io(std::io::Error::other(
            "terrain file changed size during read",
        )));
    }

    let (body, trailer) = bytes.split_at(bytes.len() - TRAILER_LEN);
    if sha256(body) != trailer {
        return Err(TerrainFileError::TrailerMismatch);
    }
    bytes.truncate(bytes.len() - TRAILER_LEN);
    Ok((file, bytes))
}
