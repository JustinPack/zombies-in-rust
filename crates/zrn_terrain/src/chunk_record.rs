//! Pure parser for one `PZCHNK02` terrain chunk record.
//!
//! This is **record parsing**, not whole-file integrity verification: it
//! consumes exactly one record starting at its `wx` field (never the file
//! header), skips the compressed payload and object-state bytes under
//! checked bounds, and returns the borrowed 64-byte ground-floor walk mask
//! plus the unconsumed remainder. It performs no terrain mutation, no
//! decompression, and no file I/O — applying the mask is
//! [`crate::world::World::import_chunk_walk_mask`]'s job.
//!
//! Record layout (read-only baseline provenance: `tools/TerrainBake.java`
//! writes it, `src/server/terrain.rs` reads it), all integers big-endian:
//!
//! | offset | field        | width            |
//! |--------|--------------|------------------|
//! | 0      | `wx`         | i32 (4)          |
//! | 4      | `wy`         | i32 (4)          |
//! | 8      | raw extent   | u32 (4)          |
//! | 12     | crc          | u32 (4)          |
//! | 16     | `n` comp len | u32 (4)          |
//! | 20     | payload      | `n` bytes        |
//! | 20+n   | state len    | u32 (4)          |
//! | 24+n   | state        | `state_len` bytes|
//! | …      | walk mask    | 64 bytes         |
//!
//! Length limits mirror the baseline reader (`src/server/terrain.rs`): the
//! raw extent is `16..=2<<20`, the compressed length `n` is `6..=2<<20` and
//! must fit the remainder, and the object-state length is at most `512<<10`
//! with `state_len + 64` bytes required to be present.

/// Fixed header length: `wx, wy, raw, crc, n` — five big-endian u32/i32.
pub const HEADER_LEN: usize = 20;
/// The ground-floor walk grid is one byte per tile, 8×8.
pub const WALK_MASK_LEN: usize = 64;

/// Baseline length limits (inclusive), from `src/server/terrain.rs`.
pub const MIN_RAW_LEN: u32 = 16;
pub const MAX_RAW_LEN: u32 = 2 << 20;
pub const MIN_COMPRESSED_LEN: u32 = 6;
pub const MAX_COMPRESSED_LEN: u32 = 2 << 20;
pub const MAX_STATE_LEN: u32 = 512 << 10;

/// Why a chunk record was refused. Every variant leaves the caller's terrain
/// untouched: the parser is pure and never mutates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkRecordError {
    /// The input ends before the header, compressed payload, state-length
    /// field, object state, or walk mask is fully present.
    Truncated,
    /// The raw extent is outside the baseline's `16..=2<<20`.
    RawLengthOutOfRange { raw: u32 },
    /// The compressed length `n` is outside the baseline's `6..=2<<20`.
    CompressedLengthOutOfRange { compressed: u32 },
    /// The object-state length exceeds the baseline's `512<<10`.
    StateLengthOutOfRange { state_len: u32 },
}

impl core::fmt::Display for ChunkRecordError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ChunkRecordError::Truncated => write!(f, "chunk record truncated"),
            ChunkRecordError::RawLengthOutOfRange { raw } => {
                write!(f, "raw extent {raw} outside {MIN_RAW_LEN}..={MAX_RAW_LEN}")
            }
            ChunkRecordError::CompressedLengthOutOfRange { compressed } => {
                write!(
                    f,
                    "compressed length {compressed} outside {MIN_COMPRESSED_LEN}..={MAX_COMPRESSED_LEN}"
                )
            }
            ChunkRecordError::StateLengthOutOfRange { state_len } => {
                write!(f, "object-state length {state_len} exceeds {MAX_STATE_LEN}")
            }
        }
    }
}

impl core::error::Error for ChunkRecordError {}

/// One parsed chunk record: the decoded chunk coordinates, the borrowed
/// 64-byte ground-floor walk mask, and the unconsumed remainder (the next
/// record, if any).
#[derive(Clone, Copy, Debug)]
pub struct ChunkRecord<'a> {
    /// Chunk x coordinate (world units / 8), decoded big-endian.
    pub wx: i32,
    /// Chunk y coordinate (world units / 8), decoded big-endian.
    pub wy: i32,
    /// Stock download metadata and opaque bytes, never decompressed here.
    pub raw_len: u32,
    pub crc: u32,
    pub compressed: &'a [u8],
    pub object_state: &'a [u8],
    /// The 64-byte walk mask, borrowed from the input (no copy).
    pub walk_mask: &'a [u8; WALK_MASK_LEN],
    /// Everything after this record — the next record, or empty.
    pub rest: &'a [u8],
}

/// Parse exactly one `PZCHNK02` chunk record from `input`, which must start
/// at the record's `wx` field.
///
/// Returns the decoded coordinates, the borrowed walk mask, and the
/// unconsumed remainder. Enforces the baseline length limits and skips the
/// compressed payload and object state under checked bounds; any shortfall or
/// out-of-range length is refused with [`ChunkRecordError`] and mutates
/// nothing.
pub fn parse_chunk_record(input: &[u8]) -> Result<ChunkRecord<'_>, ChunkRecordError> {
    // Header: wx, wy, raw, crc, n (five big-endian 32-bit fields).
    let head: [u8; HEADER_LEN] = input
        .get(..HEADER_LEN)
        .ok_or(ChunkRecordError::Truncated)?
        .try_into()
        .expect("HEADER_LEN bytes checked above");
    let wx = i32::from_be_bytes(head[0..4].try_into().expect("4 bytes"));
    let wy = i32::from_be_bytes(head[4..8].try_into().expect("4 bytes"));
    let raw = u32::from_be_bytes(head[8..12].try_into().expect("4 bytes"));
    let crc = u32::from_be_bytes(head[12..16].try_into().expect("4 bytes"));
    let n = u32::from_be_bytes(head[16..20].try_into().expect("4 bytes"));

    // Baseline length limits, checked before any skipping.
    if !(MIN_RAW_LEN..=MAX_RAW_LEN).contains(&raw) {
        return Err(ChunkRecordError::RawLengthOutOfRange { raw });
    }
    if !(MIN_COMPRESSED_LEN..=MAX_COMPRESSED_LEN).contains(&n) {
        return Err(ChunkRecordError::CompressedLengthOutOfRange { compressed: n });
    }

    // Skip the compressed payload under a checked bound.
    let after_header = &input[HEADER_LEN..];
    let compressed = after_header
        .get(..n as usize)
        .ok_or(ChunkRecordError::Truncated)?;
    let after_payload = &after_header[n as usize..];

    // Object-state length (4 bytes), then the state and the walk mask.
    let state_len_field: [u8; 4] = after_payload
        .get(..4)
        .ok_or(ChunkRecordError::Truncated)?
        .try_into()
        .expect("4 bytes");
    let state_len = u32::from_be_bytes(state_len_field);
    if state_len > MAX_STATE_LEN {
        return Err(ChunkRecordError::StateLengthOutOfRange { state_len });
    }

    // The state bytes and the 64-byte mask must both be present (checked
    // together, as the baseline does).
    let after_state_len = &after_payload[4..];
    let state_and_mask = after_state_len
        .get(..state_len as usize + WALK_MASK_LEN)
        .ok_or(ChunkRecordError::Truncated)?;
    let walk_mask: &[u8; WALK_MASK_LEN] = state_and_mask
        .get(state_len as usize..state_len as usize + WALK_MASK_LEN)
        .and_then(|m| m.try_into().ok())
        .expect("state_len + 64 bytes checked above");

    Ok(ChunkRecord {
        wx,
        wy,
        raw_len: raw,
        crc,
        compressed,
        object_state: &state_and_mask[..state_len as usize],
        walk_mask,
        rest: &after_state_len[state_len as usize + WALK_MASK_LEN..],
    })
}
