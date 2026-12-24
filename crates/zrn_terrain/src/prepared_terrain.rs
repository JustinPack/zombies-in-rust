//! Complete in-memory bootstrap for a prepared `PZCHNK02` terrain patch.
//!
//! A caller supplies one patch **body** — starting at the `PZCHNK02` magic
//! and ending after the last chunk record, **excluding** the separate
//! 32-byte SHA-256 trailer — plus the expected 32-byte world fingerprint,
//! and receives a fresh [`World`] with the patch's ground terrain installed
//! and the fixed prepared spawn available. No header parsing, chunk
//! indexing, or mask application is left to the caller.
//!
//! Provenance (read-only baseline `src/server/terrain.rs`, lines 43–115):
//!
//! - the body length plus the 32-byte trailer must lie in `96..=192 MiB`
//!   (the baseline's file limit);
//! - bytes `0..8` are the `PZCHNK02` magic (the `PZCHNK01` variant is out
//!   of scope here);
//! - bytes `8..40` are the embedded world fingerprint, compared against
//!   the independently supplied expected value;
//! - bytes `40..64` are six big-endian i32s — the fixed spawn
//!   `(10770, 10271, 0)`, then the patch origin `(left, top)` in chunk
//!   units and the odd patch side (`49..=129`), with the origin pinned to the
//!   baseline's formulas `left = spawn.x / 8 - side / 2`,
//!   `top = spawn.y / 8 - side / 2`;
//! - records start at offset 64: exactly one record per patch coordinate,
//!   in **any** order, parsed by [`parse_chunk_record`] with the baseline's
//!   per-record limits; coordinates are absolute chunk coordinates and the
//!   patch-relative index must fall in `0..side`;
//! - the body must be consumed **exactly**: no trailing bytes.
//!
//! # Integrity boundary
//!
//! Matching the world fingerprint identifies the patch; it does **not**
//! verify the terrain body's checksum (the trailer is excluded from this
//! input by construction). There is no disk-loading path here, no hash
//! substitute, and no new dependency. Decompression, per-chunk CRC
//! verification, transport, and client launches remain out of scope.
//!
//! # All-or-nothing
//!
//! The bootstrap is a **cold-start** operation, not a live terrain
//! replacement: every check and every record parse runs against the input
//! slice only, and the single [`World::import_chunk_walk_mask`] call per
//! record runs against a **private** fresh `World` that is returned only
//! after all side² masks import cleanly. Any refusal — including a bad
//! final record or mask — returns [`BootstrapError`] without exposing a
//! partially initialized world. Tile presence and outgoing edges are the
//! mask importer's sole authority; the bootstrap never declares tiles or
//! edges itself.

use crate::chunk_record::{ChunkRecordError, parse_chunk_record};
use crate::world::{MaskImportError, World};

/// The stock extended terrain magic.
pub const MAGIC: [u8; 8] = *b"PZCHNK02";
/// The world fingerprint length (bytes `8..40` of the body).
pub const FINGERPRINT_LEN: usize = 32;
/// Magic + fingerprint + six header i32s.
pub const HEADER_LEN: usize = 64;
/// The separate SHA-256 trailer that follows the body in a stock file.
/// This input excludes it; the file-limit check accounts for it.
pub const TRAILER_LEN: usize = 32;
/// The baseline's 192 MiB file limit (`src/server/terrain.rs`).
pub const FILE_LIMIT: usize = 192 << 20;
/// Baseline patch side in chunks (49×49 = 2,401 records).
pub const PATCH_SIDE: i32 = 49;
/// Keep resident simulation masks bounded even for expanded exports.
pub const MAX_PATCH_SIDE: i32 = 129;
pub fn patch_count(side: i32) -> Result<usize, BootstrapError> {
    if !(PATCH_SIDE..=MAX_PATCH_SIDE).contains(&side) || side % 2 == 0 {
        return Err(BootstrapError::PatchSizeMismatch { found: side });
    }
    Ok((side * side) as usize)
}
/// The number of chunk records in the baseline patch.
pub const PATCH_CHUNKS: usize = (PATCH_SIDE as usize) * (PATCH_SIDE as usize);
/// The fixed prepared spawn tile, pinned by the baseline reader.
pub const PREPARED_SPAWN: (i32, i32, i32) = (10770, 10271, 0);

/// Why a prepared patch was refused. Every variant leaves the caller
/// without any world: the bootstrap mutates nothing observable before it
/// succeeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootstrapError {
    /// The body length plus the 32-byte trailer falls outside the
    /// baseline's `96..=192 MiB` file window.
    FileLimit {
        /// The file size this body would imply (body + trailer).
        file_len: usize,
    },
    /// Bytes `0..8` are not the `PZCHNK02` magic.
    BadMagic,
    /// The embedded world fingerprint differs from the expected value.
    FingerprintMismatch,
    /// The header spawn differs from the fixed `(10770, 10271, 0)`.
    SpawnMismatch {
        /// The spawn decoded from the header.
        found: (i32, i32, i32),
    },
    /// The patch side is even or outside the supported range.
    PatchSizeMismatch {
        /// The side decoded from the header.
        found: i32,
    },
    /// The header patch origin violates the baseline's pinning formulas.
    PatchOriginMismatch {
        /// The left chunk coordinate decoded from the header.
        left: i32,
        /// The top chunk coordinate decoded from the header.
        top: i32,
        /// The expected left, from `spawn.x / 8 - side / 2`.
        expected_left: i32,
        /// The expected top, from `spawn.y / 8 - side / 2`.
        expected_top: i32,
    },
    /// A chunk record was refused by the record parser, at a byte offset
    /// into the body.
    Record {
        /// The byte offset of the refused record within the body.
        offset: usize,
        /// The parser's refusal.
        source: ChunkRecordError,
    },
    /// A record's absolute chunk coordinate lies outside the patch ring.
    ChunkCoordinateOutsidePatch {
        /// The absolute chunk x from the record.
        wx: i32,
        /// The absolute chunk y from the record.
        wy: i32,
    },
    /// Two records claim the same patch coordinate.
    DuplicateChunk {
        /// The absolute chunk x claimed twice.
        wx: i32,
        /// The absolute chunk y claimed twice.
        wy: i32,
    },
    /// The body was consumed but some patch coordinate has no record.
    MissingChunk {
        /// The first missing patch coordinate (x, scan order).
        wx: i32,
        /// The first missing patch coordinate (y, scan order).
        wy: i32,
    },
    /// The world mask importer refused a record's walk mask. The chunk is
    /// the record's absolute coordinate.
    Mask {
        /// The absolute chunk x whose mask was refused.
        chunk_x: i32,
        /// The absolute chunk y whose mask was refused.
        chunk_y: i32,
        /// The importer's refusal.
        source: MaskImportError,
    },
}

impl core::fmt::Display for BootstrapError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            BootstrapError::FileLimit { file_len } => {
                write!(
                    f,
                    "body implies file size {file_len} outside 96..={FILE_LIMIT}"
                )
            }
            BootstrapError::BadMagic => write!(f, "body does not start with the PZCHNK02 magic"),
            BootstrapError::FingerprintMismatch => {
                write!(f, "world fingerprint does not match the expected value")
            }
            BootstrapError::SpawnMismatch { found } => {
                write!(
                    f,
                    "header spawn {found:?} != prepared spawn {PREPARED_SPAWN:?}"
                )
            }
            BootstrapError::PatchSizeMismatch { found } => {
                write!(
                    f,
                    "header patch side {found} must be odd in {PATCH_SIDE}..={MAX_PATCH_SIDE}"
                )
            }
            BootstrapError::PatchOriginMismatch {
                left,
                top,
                expected_left,
                expected_top,
            } => write!(
                f,
                "header patch origin ({left}, {top}) != pinned ({expected_left}, {expected_top})"
            ),
            BootstrapError::Record { offset, source } => {
                write!(f, "chunk record at offset {offset}: {source}")
            }
            BootstrapError::ChunkCoordinateOutsidePatch { wx, wy } => {
                write!(f, "chunk ({wx}, {wy}) lies outside the patch ring")
            }
            BootstrapError::DuplicateChunk { wx, wy } => {
                write!(f, "chunk ({wx}, {wy}) appears in more than one record")
            }
            BootstrapError::MissingChunk { wx, wy } => {
                write!(f, "patch coordinate ({wx}, {wy}) has no record")
            }
            BootstrapError::Mask {
                chunk_x,
                chunk_y,
                source,
            } => write!(f, "walk mask for chunk ({chunk_x}, {chunk_y}): {source}"),
        }
    }
}

impl core::error::Error for BootstrapError {}

/// A freshly bootstrapped world: the prepared terrain installed, plus the
/// fixed spawn available for callers.
impl core::fmt::Debug for PreparedWorld {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PreparedWorld")
            .field("spawn", &self.spawn)
            .field("world", &"<installed terrain; see World queries>")
            .finish()
    }
}

pub struct PreparedWorld {
    /// The world with the patch's ground terrain installed. Ground-floor
    /// only; tile presence and outgoing edges come solely from the mask
    /// importer.
    pub world: World,
    /// The fixed prepared spawn tile `(10770, 10271, 0)`, validated from
    /// the header.
    pub spawn: (i32, i32, i32),
}

/// Bootstrap one prepared `PZCHNK02` patch body into a fresh [`World`].
///
/// `body` starts at the magic and ends after the last chunk record — it
/// excludes the 32-byte SHA-256 trailer. `expected_fingerprint` is the
/// 32-byte world fingerprint supplied independently of the body. See the
/// module docs for the check order and the integrity boundary.
pub fn bootstrap_prepared_world(
    body: &[u8],
    expected_fingerprint: &[u8; FINGERPRINT_LEN],
) -> Result<PreparedWorld, BootstrapError> {
    // --- Phase 0: the baseline's file window, accounting for the trailer.
    let file_len = body
        .len()
        .checked_add(TRAILER_LEN)
        .ok_or(BootstrapError::FileLimit {
            file_len: usize::MAX,
        })?;
    if !(96..=FILE_LIMIT).contains(&file_len) {
        return Err(BootstrapError::FileLimit { file_len });
    }

    // --- Phase 1: the fixed header. No mutation anywhere yet.
    if body.len() < HEADER_LEN || body[..8] != MAGIC {
        return Err(BootstrapError::BadMagic);
    }
    if &body[8..8 + FINGERPRINT_LEN] != expected_fingerprint {
        return Err(BootstrapError::FingerprintMismatch);
    }
    let header = &body[40..64];
    let be = |at: usize| i32::from_be_bytes(header[at..at + 4].try_into().expect("64-byte header"));
    let spawn = (be(0), be(4), be(8));
    let (left, top, side) = (be(12), be(16), be(20));
    if spawn != PREPARED_SPAWN {
        return Err(BootstrapError::SpawnMismatch { found: spawn });
    }
    let count = patch_count(side)?;
    let expected_left = spawn.0 / 8 - side / 2;
    let expected_top = spawn.1 / 8 - side / 2;
    if left != expected_left || top != expected_top {
        return Err(BootstrapError::PatchOriginMismatch {
            left,
            top,
            expected_left,
            expected_top,
        });
    }

    // --- Phase 2: scan every record, purely. Any order is accepted; the
    // patch-relative coordinate must fall inside the ring, no coordinate
    // may repeat, and the body must be consumed exactly.
    let mut seen = vec![false; count];
    // Collected in record order: (walk mask, absolute chunk x, absolute
    // chunk y).
    let mut masks: Vec<(&[u8; 64], i32, i32)> = Vec::with_capacity(count);
    let mut pos = HEADER_LEN;
    while pos < body.len() {
        let record = parse_chunk_record(&body[pos..]).map_err(|source| BootstrapError::Record {
            offset: pos,
            source,
        })?;
        // The baseline subtracts the origin; the relative index must lie
        // in 0..side (i64 arithmetic mirrors the baseline's overflow-safe
        // comparison).
        let rx = i64::from(record.wx) - i64::from(left);
        let ry = i64::from(record.wy) - i64::from(top);
        if !(0..i64::from(side)).contains(&rx) || !(0..i64::from(side)).contains(&ry) {
            return Err(BootstrapError::ChunkCoordinateOutsidePatch {
                wx: record.wx,
                wy: record.wy,
            });
        }
        let index = (ry * i64::from(side) + rx) as usize;
        if seen[index] {
            return Err(BootstrapError::DuplicateChunk {
                wx: record.wx,
                wy: record.wy,
            });
        }
        seen[index] = true;
        masks.push((record.walk_mask, record.wx, record.wy));
        pos = body.len() - record.rest.len();
    }
    if masks.len() != count {
        // Some coordinate was never claimed; report the first missing one
        // in scan order.
        let (wx, wy) = seen
            .iter()
            .position(|s| !*s)
            .map(|i| ((i % side as usize) as i32, (i / side as usize) as i32))
            .and_then(|(rx, ry)| Some((rx.checked_add(left)?, ry.checked_add(top)?)))
            .expect("fewer records than patch coordinates implies a gap");
        return Err(BootstrapError::MissingChunk { wx, wy });
    }

    // --- Phase 3: install terrain into a PRIVATE fresh world. The mask
    // importer is the sole authority for tile presence and outgoing
    // edges; a refusal here discards the world and returns an error — no
    // partially initialized world is ever observable.
    let mut world = World::new();
    for (mask, chunk_x, chunk_y) in &masks {
        world
            .import_chunk_walk_mask(*chunk_x, *chunk_y, *mask)
            .map_err(|source| BootstrapError::Mask {
                chunk_x: *chunk_x,
                chunk_y: *chunk_y,
                source,
            })?;
    }

    Ok(PreparedWorld {
        world,
        spawn: PREPARED_SPAWN,
    })
}
