//! Offline decoding of the stock 42.22.2 player-movement packet body.
//!
//! This module is a pure function over bytes: no `World`, no
//! `SessionServer`, no transport, no session dispatch, and no movement
//! application. Field order and value semantics are cross-checked against
//! the read-only baseline's `src/server/active/movement.rs`, the translated
//! `Prediction` / `PlayerVariables` parsers, and the `PlayerUpdateOracle`
//! fixtures (complete bodies from the 42.22.2 server JAR).
//!
//! Body layout (fixture evidence: WALK 34 bytes, PATH 52 bytes — complete
//! bodies from the 42.22.2 server JAR; other prediction tags have structural
//! coverage only, not independent writer fixtures):
//!
//! 1. `short`  reported player slot — **connection-local input**. It is not
//!    a session ID, not a world handle, and not authorization to move; any
//!    use of it is a caller decision this module deliberately does not make.
//! 2. prediction: `byte` kind (stock tags 0..=12; tag 2 = PathFind carries
//!    two extra floats), `float` x, y, z, direction, moveDirection, speed,
//!    `byte` distance (i8). For kind != 2 the pathfind fields mirror x/y
//!    (stock default); `position` and `predictionTimeRemaining` are derived
//!    exactly as the stock parser derives them.
//! 3. `short`  flags — decoded and reported, **never applied** here.
//! 4. player variables: `byte` count (stock holds at most two; only 0..=2
//!    supported), then per entry: `byte` variable-id ordinal (stock has 14)
//!    + `float` value.
//! 5. `byte`   disconnected — stock `getBoolean` semantics: any nonzero
//!    byte is true.
//! 6. `short`  hit-vehicle id.
//! 7. the body must end exactly: trailing bytes are an error.
//!
//! Unsupported shapes are rejected explicitly with no partial result:
//! kind tags above the stock maximum, variable counts above two, variable
//! ordinals above the stock maximum, truncation, and trailing bytes.

/// A reported player slot: connection-local input only. Not a session ID,
/// not a world handle, and not authorization to move anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerSlot(pub i16);

/// Stock prediction kind tags (`zombie.network.constants.PredictionTypes`,
/// 42.22.2). Tags above `ClimbDownLadder` are unsupported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionKind {
    Static,
    Moving,
    PathFind,
    Collide,
    Climb,
    Lunge,
    LungeHalf,
    Walk,
    WalkHalf,
    ClimbRope,
    ClimbDownRope,
    ClimbLadder,
    ClimbDownLadder,
}

impl PredictionKind {
    /// The stock tag maximum is `ClimbDownLadder` (12).
    pub fn from_tag(tag: u8) -> Option<Self> {
        Some(match tag {
            0 => Self::Static,
            1 => Self::Moving,
            2 => Self::PathFind,
            3 => Self::Collide,
            4 => Self::Climb,
            5 => Self::Lunge,
            6 => Self::LungeHalf,
            7 => Self::Walk,
            8 => Self::WalkHalf,
            9 => Self::ClimbRope,
            10 => Self::ClimbDownRope,
            11 => Self::ClimbLadder,
            12 => Self::ClimbDownLadder,
            _ => return None,
        })
    }

    pub fn tag(self) -> u8 {
        self as u8
    }
}

/// Stock player-variable ids (`PlayerVariables$NetworkPlayerVariableIDs`,
/// 42.22.2). Ordinals above `ShoveAimY` (13) are unsupported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerVariableId {
    IdleSpeed,
    WalkInjury,
    WalkSpeed,
    DeltaX,
    DeltaY,
    AttackVariationX,
    AttackVariationY,
    TargetDist,
    AutoShootVarX,
    AutoShootVarY,
    RecoilVarX,
    RecoilVarY,
    ShoveAimX,
    ShoveAimY,
}

impl PlayerVariableId {
    pub fn from_ordinal(ordinal: u8) -> Option<Self> {
        Some(match ordinal {
            0 => Self::IdleSpeed,
            1 => Self::WalkInjury,
            2 => Self::WalkSpeed,
            3 => Self::DeltaX,
            4 => Self::DeltaY,
            5 => Self::AttackVariationX,
            6 => Self::AttackVariationY,
            7 => Self::TargetDist,
            8 => Self::AutoShootVarX,
            9 => Self::AutoShootVarY,
            10 => Self::RecoilVarX,
            11 => Self::RecoilVarY,
            12 => Self::ShoveAimX,
            13 => Self::ShoveAimY,
            _ => return None,
        })
    }

    pub fn ordinal(self) -> u8 {
        self as u8
    }
}

/// One decoded player variable entry: id + float value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerVariable {
    pub id: PlayerVariableId,
    pub value: f32,
}

/// The decoded prediction fields, including the stock-derived values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PredictionFields {
    pub kind: PredictionKind,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub direction: f32,
    pub move_direction: f32,
    pub speed: f32,
    pub distance: i8,
    /// Wire fields only for kind `PathFind`; for every other kind the stock
    /// parser mirrors x/y into these.
    pub path_find_x: f32,
    pub path_find_y: f32,
}

impl PredictionFields {
    /// Stock `Prediction.DISTANCE_SCALE`.
    pub const DISTANCE_SCALE: f32 = 8.0;

    /// Stock-derived `position = [x, y, z]`.
    pub fn position(&self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    /// Stock-derived `predictionTimeRemaining`:
    /// `distance / (speed * DISTANCE_SCALE)` when `distance > 0`, else 0.0.
    /// (As in stock, a positive distance with zero speed yields infinity.)
    pub fn prediction_time_remaining(&self) -> f32 {
        if self.distance > 0 {
            self.distance as f32 / (self.speed * Self::DISTANCE_SCALE)
        } else {
            0.0
        }
    }
}

/// A fully decoded stock 42.22.2 player-movement packet body.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerMovementBody {
    /// Connection-local reported slot; see [`PlayerSlot`].
    pub reported_slot: PlayerSlot,
    pub prediction: PredictionFields,
    /// Decoded and reported, never applied by this module.
    pub flags: i16,
    /// Zero, one, or two entries (stock maximum).
    pub variables: Vec<PlayerVariable>,
    pub disconnected: bool,
    pub hit_vehicle_id: i16,
}

/// Why a body was rejected. Decoding is all-or-nothing: an error never
/// yields a partial result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The body ended before the named field.
    Truncated {
        field: &'static str,
        needed: usize,
        available: usize,
    },
    /// The body ended after all fields: data past the declared layout.
    TrailingBytes { count: usize },
    /// A prediction kind tag above the stock maximum (12).
    UnsupportedKind { tag: u8 },
    /// A player-variable count above the stock maximum (2).
    UnsupportedVariableCount { count: u8 },
    /// A player-variable ordinal above the stock maximum (13).
    UnsupportedVariableId { ordinal: u8 },
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Truncated {
                field,
                needed,
                available,
            } => write!(
                f,
                "truncated before {field}: needed {needed} byte(s), {available} available"
            ),
            DecodeError::TrailingBytes { count } => {
                write!(f, "{count} trailing byte(s) past the declared layout")
            }
            DecodeError::UnsupportedKind { tag } => {
                write!(f, "unsupported prediction kind tag {tag}")
            }
            DecodeError::UnsupportedVariableCount { count } => {
                write!(f, "unsupported player-variable count {count}")
            }
            DecodeError::UnsupportedVariableId { ordinal } => {
                write!(f, "unsupported player-variable ordinal {ordinal}")
            }
        }
    }
}

impl std::error::Error for DecodeError {}

/// The maximum number of player variables stock holds per body (two).
pub const MAX_VARIABLES: u8 = 2;

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, n: usize, field: &'static str) -> Result<&'a [u8], DecodeError> {
        if self.remaining() < n {
            return Err(DecodeError::Truncated {
                field,
                needed: n,
                available: self.remaining(),
            });
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn byte(&mut self, field: &'static str) -> Result<u8, DecodeError> {
        Ok(self.take(1, field)?[0])
    }

    fn signed_byte(&mut self, field: &'static str) -> Result<i8, DecodeError> {
        Ok(self.byte(field)? as i8)
    }

    /// Stock `getShort`: big-endian, signed.
    fn short(&mut self, field: &'static str) -> Result<i16, DecodeError> {
        let b = self.take(2, field)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    /// Stock `getFloat`: big-endian IEEE-754 bits.
    fn float(&mut self, field: &'static str) -> Result<f32, DecodeError> {
        let b = self.take(4, field)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Stock `getBoolean`: any nonzero byte is true.
    fn boolean(&mut self, field: &'static str) -> Result<bool, DecodeError> {
        Ok(self.byte(field)? != 0)
    }
}

/// Decode a stock 42.22.2 player-movement packet body (the bytes after
/// transport framing; framing is out of scope).
///
/// Pure and side-effect free: no `World`, no session, no dispatch. Every
/// rejection is explicit and no partial result is returned.
pub fn decode_player_movement(body: &[u8]) -> Result<PlayerMovementBody, DecodeError> {
    let mut r = Reader::new(body);

    // 1. Reported player slot: connection-local input, nothing more.
    let reported_slot = PlayerSlot(r.short("player slot")?);

    // 2. Prediction.
    let kind_tag = r.byte("prediction kind")?;
    let kind =
        PredictionKind::from_tag(kind_tag).ok_or(DecodeError::UnsupportedKind { tag: kind_tag })?;
    let x = r.float("prediction x")?;
    let y = r.float("prediction y")?;
    let z = r.float("prediction z")?;
    let direction = r.float("prediction direction")?;
    let move_direction = r.float("prediction moveDirection")?;
    let speed = r.float("prediction speed")?;
    let distance = r.signed_byte("prediction distance")?;
    // Stock: only kind PathFind (2) carries the two extra floats; every
    // other kind mirrors x/y into the pathfind fields.
    let (path_find_x, path_find_y) = if kind == PredictionKind::PathFind {
        (
            r.float("prediction pathFindX")?,
            r.float("prediction pathFindY")?,
        )
    } else {
        (x, y)
    };
    let prediction = PredictionFields {
        kind,
        x,
        y,
        z,
        direction,
        move_direction,
        speed,
        distance,
        path_find_x,
        path_find_y,
    };

    // 3. Flags: decoded and reported, never applied here.
    let flags = r.short("flags")?;

    // 4. Player variables: count, then count entries of (id, value).
    let count = r.byte("variable count")?;
    if count > MAX_VARIABLES {
        return Err(DecodeError::UnsupportedVariableCount { count });
    }
    let mut variables = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let ordinal = r.byte("variable id")?;
        let id = PlayerVariableId::from_ordinal(ordinal)
            .ok_or(DecodeError::UnsupportedVariableId { ordinal })?;
        let value = r.float("variable value")?;
        variables.push(PlayerVariable { id, value });
    }

    // 5-6. Disconnected flag and hit-vehicle id.
    let disconnected = r.boolean("disconnected")?;
    let hit_vehicle_id = r.short("hit vehicle id")?;

    // 7. Exact end: no trailing bytes.
    if r.remaining() > 0 {
        return Err(DecodeError::TrailingBytes {
            count: r.remaining(),
        });
    }

    Ok(PlayerMovementBody {
        reported_slot,
        prediction,
        flags,
        variables,
        disconnected,
        hit_vehicle_id,
    })
}
