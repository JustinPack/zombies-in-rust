//! Player-side application of one movement report. The public offline API
//! retains its strict one-cardinal contract. The internal stock host also
//! permits a paced walking window, checking every crossing before
//! a single commit. It never applies prediction flags or animation state.
//!
//! The decoder (`src/network.rs`) stays pure; this module is the handler
//! that applies **at most one** authoritative movement to the player of a
//! trusted, caller-supplied [`SessionId`]. No sockets, no outgoing
//! correction packets, no persistence, and no stock gameplay claims: the
//! tile-derivation contract below is this crate's, documented as such.
//!
//! Resolution rules (all checked before any mutation):
//!
//! 1. The session must exist and be `InWorld` (one local player per
//!    connection is the supported model: the reported slot must be `0`).
//! 2. The session must hold a binding to a **live** entity of kind
//!    `Player`, and that entity must be **exclusively** controlled — bound
//!    to exactly one live session ([`SessionServer::binding_count`]).
//! 3. Only the `Moving` prediction kind is supported (the `WALK` fixture's
//!    kind). Any other kind is refused without mutation.
//! 4. The requested tile is derived from the reported coordinates as
//!    **flooring** the reported coordinates — the convention of the
//!    read-only baseline's `src/server/active.rs` (`x.floor() as i32`,
//!    whose test moves (10767,10267,0) → (10768,10267,0) on the unchanged
//!    WALK body). Coordinates must be finite, and floor values must be
//!    `i32`-representable in f32 space **before** casting (f32 cannot
//!    represent `i32::MAX` exactly: it rounds up to 2^31). The reported
//!    `z` is **not** rounded: it must equal the authoritative floor
//!    exactly — compared in `f64`, the one representation exact for both
//!    an `f32` coordinate and an `i32` floor (an `f32` cast would collapse
//!    floors 16,777,216 and 16,777,217 into equality). Deltas are computed
//!    in `i64` so two valid `i32` coordinates can never overflow.
//! 5. Requested tile equal to the authoritative tile is a **no-op**. A
//!    displacement of exactly one cardinal neighbour on the same floor goes
//!    through [`World::step`] (the world owns passability and the stored
//!    position). Anything else — floor change, diagonal, multi-tile — is
//!    refused without mutation.
//!
//! The reported position is **never assigned** to the entity, and a report
//! never becomes a standing simulation intent: this module has no
//! `Simulation` access and calls `World::step` at most once.
//!
//! [`apply_movement_report_bytes`] is the thin production entry point from
//! raw body bytes: it decodes (the decoder stays pure) and then applies.
//! Transport framing remains out of scope.
//!
//! Inbound application frames are `[0x86][type: u16 BE][body]`; types 13
//! (`PlayerUpdateReliable`) and 14 (`PlayerUpdateUnreliable`) are the two
//! movement types the baseline's `Active::handle` accepts.

//! A blocked edge (closed-edge refusal from `World::step`) returns an
//! **owner-addressed correction** — [`MovementCorrection`] — addressed to
//! the reporting session only, encoding the **authoritative tile center**
//! at the authoritative tile (never the reported position), with the
//! bound player's **server-selected online ID** (this crate's `NetworkId`,
//! checked into the stock signed-short range with `i16::try_from` — never
//! an unchecked narrowing cast, never local slot 0, never the session ID).
//! Unrepresentable IDs or tile centers are refused
//! (`CorrectionUnrepresentable`) rather than emitting misleading bytes.
//! The offline cardinal fixture is ground-only for corrections. The stock
//! listener uses the third TeleportPacket float for the verified surface
//! height, including stairs and upper or lower floors.
//! Everything is in-memory: no sockets, transport queue, rate limiter, or
//! persistence. The 17-byte frame layout mirrors the stock writer proven by
//! the read-only baseline's ID-17 fixture
//! (`src/server/active.rs:112`, inline `#[cfg(test)]` test
//! `movement_correction_matches_stock_writer_and_is_rate_limited`):
//! header `[0x86, 0x00, 0xDF]`, online-id short BE, then the center's three
//! big-endian f32s. This is offline frame evidence, not client delivery.

use crate::network::{DecodeError, PlayerMovementBody, PredictionKind, decode_player_movement};
use crate::session::{SessionId, SessionServer};
use crate::world::{Direction, EntityHandle, EntityKind, StepBlock, StepError, WALK_CHUNKS, WALK_RADIUS, World, walk_bit};

pub const WALK_STEP_MS: u64 = 120;

#[derive(Clone, Copy)]
pub enum MovementPolicy {
    Cardinal,
    Stock {
        elapsed_ms: u64,
        sill: Option<SillStep>,
        received: [Option<(i32, i32)>; WALK_CHUNKS],
        excluded: u128,
    },
}

/// One server-resolved, timed crossing for the current movement sample only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SillStep {
    pub z: i32,
    pub from: (i32, i32),
    pub to: (i32, i32),
}

/// Why a movement report was refused. Every refusal happens before any
/// mutation: the world, the session, and every entity stay exactly as they
/// were. (`PartialEq` only: the coordinate variants carry `f32`.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MovementRefusal {
    /// The caller-supplied session ID is unknown or was terminated.
    UnknownSession,
    /// The session exists but is not `InWorld`.
    SessionNotInWorld,
    /// The reported local slot is not `0`; one local player per connection
    /// is the supported model.
    WrongLocalSlot { reported: i16 },
    /// The session holds no entity binding.
    MissingBinding,
    /// The bound entity does not resolve (despawned or never issued).
    EntityNotLive,
    /// The bound entity is not of kind `Player`.
    BindingNotPlayer,
    /// The bound entity is controlled by more than one live session.
    AmbiguousBinding,
    /// The prediction kind is not `Moving` (only the `WALK` fixture's kind
    /// is supported).
    UnsupportedKind { tag: u8 },
    /// A reported coordinate is NaN or infinite.
    NonFiniteCoordinate { field: &'static str, value: f32 },
    /// A reported coordinate is finite but not `i32`-representable.
    CoordinateNotRepresentable { field: &'static str, value: f32 },
    /// The reported z does not equal the authoritative floor exactly
    /// (z is never rounded).
    FloorMismatch { from_z: i32, reported_z: f32 },
    /// The displacement is not exactly one cardinal neighbour.
    DisplacementNotSingleCardinal {
        from: (i32, i32, i32),
        requested: (i32, i32, i32),
    },
    /// The bound player is **downed**: a normal movement report cannot
    /// move them. The condition is transient world state; another live,
    /// non-downed player standing on their tile recovers them during a
    /// simulation tick, after which normal reports are accepted again.
    Downed { tile: (i32, i32, i32) },
    /// `World::step` refused the move for a reason other than a closed
    /// edge (closed edges return [`MovementOutcome::Blocked`] with an
    /// owner-addressed correction instead).
    Step(StepError),
    /// A blocked edge could not be encoded as a stock correction frame:
    /// the server-selected online ID does not fit the stock signed short,
    /// or the authoritative tile center is not exactly representable. No
    /// correction bytes are emitted; the player stays put.
    CorrectionUnrepresentable {
        online_id: u32,
        tile: (i32, i32, i32),
    },
    /// The blocked edge is on a floor the stock ground-floor correction
    /// writer has no evidence for. Refused explicitly rather than encoding
    /// a different destination; the player stays put and no frame is
    /// produced.
    CorrectionFloorUnsupported { floor: i32, tile: (i32, i32, i32) },
}

/// Why the bytes-to-movement entry point returned an error: either the
/// body did not decode, or decoding succeeded and the report was refused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReportError {
    Decode(DecodeError),
    Movement(MovementRefusal),
}

impl From<DecodeError> for ReportError {
    fn from(err: DecodeError) -> Self {
        ReportError::Decode(err)
    }
}

impl From<MovementRefusal> for ReportError {
    fn from(err: MovementRefusal) -> Self {
        ReportError::Movement(err)
    }
}

/// Apply one movement report from **raw body bytes**: decode, then apply.
///
/// Thin production entry point for callers holding bytes (the decoder
/// itself stays pure and is callable on its own). The trusted `SessionId`
/// is supplied by the caller; framing, dispatch, and sockets are out of
/// scope. At most one step is ever attempted, and only after every refusal
/// check has passed.
pub fn apply_movement_report_bytes(
    world: &mut World,
    sessions: &SessionServer,
    sid: SessionId,
    body_bytes: &[u8],
) -> Result<MovementOutcome, ReportError> {
    let body = decode_player_movement(body_bytes)?;
    apply_movement_report(world, sessions, sid, &body).map_err(ReportError::Movement)
}

/// What applying a movement report did.
/// (`PartialEq` only: the blocked variant carries f32 center coordinates.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MovementOutcome {
    /// The requested tile equals the authoritative tile: no-op, no
    /// mutation, no step.
    NoOp { tile: (i32, i32, i32) },
    /// Exactly one `World::step` committed.
    Moved {
        from: (i32, i32, i32),
        to: (i32, i32, i32),
    },
    /// The step was blocked by a closed edge. The correction is addressed
    /// to the **reporting session only** and encodes the authoritative
    /// tile center at the authoritative tile — never the reported
    /// position. The player stays at the authoritative tile.
    Blocked {
        authoritative: (i32, i32, i32),
        reason: StepBlock,
        correction: MovementCorrection,
    },
}

/// Stock correction frame header: `[0x86, 0x00, 0xDF]`.
pub const CORRECTION_HEADER: [u8; 3] = [0x86, 0x00, 0xDF];

/// The stock application frame is 17 bytes: 3 header + 2 online-id short +
/// 3 big-endian f32 center coordinates.
pub const CORRECTION_FRAME_LEN: usize = 17;

/// An owner-addressed movement correction, entirely in memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementCorrection {
    /// The reporting session — the only recipient. Routing/delivery is out
    /// of scope (no sockets, no transport queue, no rate limiter).
    pub to: SessionId,
    /// The bound player's server-selected online ID, checked into the
    /// stock signed-short range (never an unchecked narrowing cast).
    pub online_id: i16,
    /// The authoritative tile center: `(tile.x + 0.5, tile.y + 0.5, 0.0)`
    /// — the stock writer's ground-floor teleport destination.
    pub center: (f32, f32, f32),
    /// The stock-layout application frame (see [`encode_correction_frame`]).
    pub frame: [u8; CORRECTION_FRAME_LEN],
}

/// Encode the stock movement-correction application frame: header
/// `[0x86, 0x00, 0xDF]`, online-id short (big-endian), then the center's
/// three big-endian f32 coordinates — the layout the read-only baseline's
/// ID-17 fixture proves against the stock writer.
pub fn encode_correction_frame(
    online_id: i16,
    center: (f32, f32, f32),
) -> [u8; CORRECTION_FRAME_LEN] {
    let mut frame = [0u8; CORRECTION_FRAME_LEN];
    frame[0..3].copy_from_slice(&CORRECTION_HEADER);
    frame[3..5].copy_from_slice(&online_id.to_be_bytes());
    frame[5..9].copy_from_slice(&center.0.to_be_bytes());
    frame[9..13].copy_from_slice(&center.1.to_be_bytes());
    frame[13..17].copy_from_slice(&center.2.to_be_bytes());
    frame
}

/// The stock writer's destination: `(x + 0.5, y + 0.5, 0.0)` for the
/// authoritative tile. Returns `None` when a coordinate's center is not
/// exactly representable in f32 (checked in f64) — callers must refuse
/// rather than emit misleading bytes.
///
/// This helper returns a ground center. The cardinal handler refuses other
/// floors; the stock handler substitutes the terrain-derived standing height.
pub fn tile_center(tile: (i32, i32, i32)) -> Option<(f32, f32, f32)> {
    let cx = tile.0 as f64 + 0.5;
    let cy = tile.1 as f64 + 0.5;
    let fx = cx as f32;
    let fy = cy as f32;
    if f64::from(fx) != cx || f64::from(fy) != cy {
        return None;
    }
    Some((fx, fy, 0.0))
}

/// Apply one decoded movement report to the player of `sid`.
///
/// The caller supplies the trusted `SessionId` (transport/session
/// dispatch is out of scope here). At most one step is ever attempted, and
/// only after every refusal check has passed.
pub fn apply_movement_report(
    world: &mut World,
    sessions: &SessionServer,
    sid: SessionId,
    body: &PlayerMovementBody,
) -> Result<MovementOutcome, MovementRefusal> {
    apply_report(world, sessions, sid, body, MovementPolicy::Cardinal)
}

fn apply_report(
    world: &mut World,
    sessions: &SessionServer,
    sid: SessionId,
    body: &PlayerMovementBody,
    policy: MovementPolicy,
) -> Result<MovementOutcome, MovementRefusal> {
    // 1. Session state.
    match sessions.state_of(sid) {
        None => return Err(MovementRefusal::UnknownSession),
        Some(crate::session::SessionState::InWorld) => {}
        Some(_) => return Err(MovementRefusal::SessionNotInWorld),
    }

    // 2. One local player per connection: reported slot 0 only.
    if body.reported_slot.0 != 0 {
        return Err(MovementRefusal::WrongLocalSlot {
            reported: body.reported_slot.0,
        });
    }

    // 3. A live, exclusively controlled Player binding.
    let entity = sessions
        .entity_of(sid)
        .ok_or(MovementRefusal::MissingBinding)?;
    let record = world
        .resolve(entity)
        .ok_or(MovementRefusal::EntityNotLive)?;
    if record.kind != EntityKind::Player {
        return Err(MovementRefusal::BindingNotPlayer);
    }
    if sessions.binding_count(entity) != 1 {
        return Err(MovementRefusal::AmbiguousBinding);
    }

    // 3b. A downed player cannot walk away through a normal report: the
    //     refusal carries the authoritative tile and mutates nothing.
    if world.is_downed(entity) {
        return Err(MovementRefusal::Downed { tile: record.tile });
    }

    // 4. The interactive/offline policy only accepts the WALK fixture's kind.
    if matches!(policy, MovementPolicy::Cardinal) && body.prediction.kind != PredictionKind::Moving
    {
        return Err(MovementRefusal::UnsupportedKind {
            tag: body.prediction.kind.tag(),
        });
    }

    // 5. Derive the requested tile from finite, representable coordinates.
    //    x/y floor (the baseline active.rs convention); only a compiled
    //    stair flight can authorize a change in apparent or physical height.
    let p = &body.prediction;
    for (field, value) in [("x", p.x), ("y", p.y), ("z", p.z)] {
        if !value.is_finite() {
            return Err(MovementRefusal::NonFiniteCoordinate { field, value });
        }
    }
    let from = record.tile;
    if let MovementPolicy::Stock {
        elapsed_ms,
        sill,
        received,
        excluded,
    } = policy
    {
        // The stock report is a position sample, not an instruction to
        // climb, teleport or set animation state. Bound floats before casts.
        let sample = [p.x, p.y, p.z];
        let limit = f64::from(WALK_RADIUS) + 0.5;
        if (f64::from(p.z) - f64::from(from.2)).abs() > 2.0
            || (f64::from(p.x) - f64::from(from.0) - 0.5).abs() > limit
            || (f64::from(p.y) - f64::from(from.1) - 0.5).abs() > limit
        {
            return blocked(world, entity, sid, from, policy, StepBlock::HeightMismatch { tile: from });
        }
        let dx = i64::from(to_tile("x", p.x)?) - i64::from(from.0);
        let dy = i64::from(to_tile("y", p.y)?) - i64::from(from.1);
        let distance = dx.unsigned_abs().max(dy.unsigned_abs());
        if distance > WALK_RADIUS as u64 {
            return blocked(world, entity, sid, from, policy, StepBlock::InvalidDistance {
                dx: dx as i32,
                dy: dy as i32,
            });
        }
        if distance == 0 && !world.matches_height(from, sample) {
            return blocked(world, entity, sid, from, policy, StepBlock::HeightMismatch { tile: from });
        }
        if distance == 0 || elapsed_ms < WALK_STEP_MS * distance {
            return Ok(MovementOutcome::NoOp { tile: from });
        }
        let mut reason = None;
        let step = match sill {
            Some(s)
                if p.z == s.z as f32
                    && from == (s.from.0, s.from.1, s.z)
                    && (dx, dy)
                        == (
                            i64::from(s.to.0) - i64::from(from.0),
                            i64::from(s.to.1) - i64::from(from.1),
                        ) =>
            {
                if excluded & walk_bit(dx as i32, dy as i32) != 0 {
                    reason = Some(StepBlock::Excluded {
                        at: from,
                        delta: (dx as i32, dy as i32),
                    });
                    None
                } else {
                    let r = world.step_sill(entity, s.from, s.to, s.z);
                    if r.is_none() { reason = Some(StepBlock::SillBlocked { at: from }); }
                    r
                }
            }
            _ => match world.step_window_detailed(
                entity, dx as i32, dy as i32, sample, &received, excluded,
            ) {
                Ok(target) => Some(target),
                Err(block) => {
                    reason = Some(block);
                    None
                }
            },
        };
        return match step {
            Some(target) => Ok(MovementOutcome::Moved {
                from,
                to: target.tile,
            }),
            None => blocked(world, entity, sid, from, policy, reason.unwrap_or(StepBlock::HeightMismatch { tile: from })),
        };
    }
    // Exact floor equality in f64 — the one representation exact for both
    // an f32 wire coordinate and an i32 authoritative floor. Comparing via
    // `from.2 as f32` would collapse floors 16,777,216 and 16,777,217.
    if f64::from(p.z) != f64::from(from.2) {
        return Err(MovementRefusal::FloorMismatch {
            from_z: from.2,
            reported_z: p.z,
        });
    }
    let requested = (to_tile("x", p.x)?, to_tile("y", p.y)?, from.2);

    // 6. Same tile: no-op. One cardinal neighbour on the same floor: step.
    //    Deltas are computed in i64: two valid i32 coordinates can never
    //    overflow the subtraction.
    if requested == from {
        return Ok(MovementOutcome::NoOp { tile: from });
    }
    let dx = requested.0 as i64 - from.0 as i64;
    let dy = requested.1 as i64 - from.1 as i64;
    let direction = match (dx, dy) {
        (1, 0) => Direction::East,
        (-1, 0) => Direction::West,
        (0, 1) => Direction::South,
        (0, -1) => Direction::North,
        _ => return Err(MovementRefusal::DisplacementNotSingleCardinal { from, requested }),
    };

    // 7. The world owns the step: passability, stored position, refusal
    //    with the authoritative tile. The reported position is never
    //    assigned directly. A closed edge returns the owner-addressed
    //    correction; the player stays put.
    match world.step(entity, direction) {
        Ok(record) => Ok(MovementOutcome::Moved {
            from,
            to: record.tile,
        }),
        Err(StepError::ClosedEdge { authoritative }) => {
            blocked(
                world,
                entity,
                sid,
                authoritative,
                policy,
                StepBlock::ClosedEdge { from: authoritative, dir: direction },
            )
        }
        Err(other) => Err(MovementRefusal::Step(other)),
    }
}

fn blocked(
    world: &World,
    entity: EntityHandle,
    sid: SessionId,
    authoritative: (i32, i32, i32),
    policy: MovementPolicy,
    reason: StepBlock,
) -> Result<MovementOutcome, MovementRefusal> {
    // The bound player's server-selected online ID: this crate's
    // NetworkId (wire-visible, server-chosen, dies with the
    // entity). Checked into the stock signed-short range — no
    // unchecked narrowing cast.
    let network = world
        .network_id_of(entity)
        .map_err(|_| MovementRefusal::EntityNotLive)?;
    let unrepresentable = || MovementRefusal::CorrectionUnrepresentable {
        online_id: network.0,
        tile: authoritative,
    };
    let online_id = i16::try_from(network.0).map_err(|_| unrepresentable())?;
    let mut center = tile_center(authoritative).ok_or_else(unrepresentable)?;
    if matches!(policy, MovementPolicy::Stock { .. }) && (-32..=31).contains(&authoritative.2) {
        center.2 = world.standing_z(authoritative);
    } else if authoritative.2 != 0 {
        return Err(MovementRefusal::CorrectionFloorUnsupported {
            floor: authoritative.2,
            tile: authoritative,
        });
    }
    Ok(MovementOutcome::Blocked {
        authoritative,
        reason,
        correction: MovementCorrection {
            to: sid,
            online_id,
            center,
            frame: encode_correction_frame(online_id, center),
        },
    })
}

// --- Application-frame handling (offline; not RakNet delivery) -------------

/// Inbound application frames start with the marker byte `0x86`, followed
/// by a **big-endian 16-bit frame type**; the movement body follows the
/// three-byte header. (Protocol correction per review: type 13 is
/// `PlayerUpdateReliable` and 14 is `PlayerUpdateUnreliable` — they do not
/// mean WALK and PATH.)
pub const MOVEMENT_FRAME_MARKER: u8 = 0x86;

/// Header length: marker byte + big-endian u16 type.
pub const MOVEMENT_FRAME_HEADER_LEN: usize = 3;

/// The two inbound movement frame types handled by the baseline's
/// `Active::handle` (`[0x86, 0, 13 | 14, body @ ..]`): PlayerUpdateReliable
/// and PlayerUpdateUnreliable.
pub const PLAYER_UPDATE_RELIABLE: u16 = 13;
pub const PLAYER_UPDATE_UNRELIABLE: u16 = 14;

/// The correction frame type (0x00DF): **outbound only**. An inbound frame
/// with this type is rejected without movement or reply.
pub const CORRECTION_FRAME_TYPE: u16 = 0x00DF;

/// Why an application frame was rejected before (or during) delegation to
/// the bytes handler.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameError {
    /// The frame is shorter than the three-byte header or its prefix is
    /// not `[0x86, 0x00]`.
    MalformedHeader,
    /// A complete, big-endian 16-bit frame type other than the two inbound
    /// movement types (13/14) and the outbound-only correction type
    /// (0x00DF) — including types with a nonzero high byte, which are
    /// unsupported rather than malformed.
    UnsupportedFrameType { frame_type: u16 },
    /// An inbound correction frame (type 223): corrections are outbound
    /// only; no movement, no reply.
    InboundCorrection,
    /// The body was delegated exactly once to the bytes handler and was
    /// refused there (decode or movement).
    Report(ReportError),
}

/// One complete movement application frame in, at most one owner-addressed
/// frame out — entirely in memory.
///
/// Accepts only the two inbound movement frame types the baseline's
/// `Active::handle` handles (13 and 14) with the `[0x86, 0x00]` prefix, and
/// delegates the body **exactly once** to [`apply_movement_report_bytes`]
/// with the caller's trusted [`SessionId`]. Malformed headers, unknown
/// frame types, and inbound correction frames are rejected without
/// movement or reply. This is application-frame handling — not RakNet
/// delivery and not client behavior; no sockets, outbox, or rate limiter.
pub fn apply_movement_frame(
    world: &mut World,
    sessions: &SessionServer,
    sid: SessionId,
    frame: &[u8],
) -> Result<MovementOutcome, FrameError> {
    apply_frame(world, sessions, sid, frame, MovementPolicy::Cardinal)
}

pub fn apply_frame(
    world: &mut World,
    sessions: &SessionServer,
    sid: SessionId,
    frame: &[u8],
    policy: MovementPolicy,
) -> Result<MovementOutcome, FrameError> {
    if frame.len() < MOVEMENT_FRAME_HEADER_LEN || frame[0] != MOVEMENT_FRAME_MARKER {
        return Err(FrameError::MalformedHeader);
    }
    // Marker 0x86 followed by a big-endian 16-bit type. A complete but
    // unknown type (including a nonzero high byte) is unsupported, not a
    // malformed header; only an incomplete header or a wrong marker is
    // malformed.
    let frame_type = u16::from_be_bytes([frame[1], frame[2]]);
    if frame_type == CORRECTION_FRAME_TYPE {
        return Err(FrameError::InboundCorrection);
    }
    if frame_type != PLAYER_UPDATE_RELIABLE && frame_type != PLAYER_UPDATE_UNRELIABLE {
        return Err(FrameError::UnsupportedFrameType { frame_type });
    }
    let body = decode_player_movement(&frame[3..])
        .map_err(|e| FrameError::Report(ReportError::Decode(e)))?;
    apply_report(world, sessions, sid, &body, policy)
        .map_err(|e| FrameError::Report(ReportError::Movement(e)))
}

// f32 cannot represent i32::MAX exactly: `i32::MAX as f32` rounds UP to
// 2^31. Representability is therefore checked in f32 space against the
// exact powers of two: a floored value is castable iff it lies in
// [-2^31, 2^31). Every integer-valued f32 in that range fits i32 exactly.
const F32_I32_MIN: f32 = -2147483648.0; // -(2^31), exact in f32
const F32_I32_MAX_EXCLUSIVE: f32 = 2147483648.0; // 2^31, exact in f32

/// Floor a coordinate to its tile component, refusing values whose floor is
/// not `i32`-representable **before** any cast (no saturation, no overflow).
fn to_tile(field: &'static str, value: f32) -> Result<i32, MovementRefusal> {
    let floored = value.floor();
    if floored < F32_I32_MIN || floored >= F32_I32_MAX_EXCLUSIVE {
        return Err(MovementRefusal::CoordinateNotRepresentable { field, value });
    }
    Ok(floored as i32)
}
