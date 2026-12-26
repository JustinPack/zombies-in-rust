//! World-owned entity identity and the first authoritative spatial
//! operation. Foundation layer; nothing here claims stock-client movement
//! behavior — see `docs/HANDOFF.md` for what the fixtures do and do not
//! prove.
//!
//! One authority owns entity identity: the `World`. Callers receive typed,
//! generation-checked handles ([`EntityHandle`]) that resolve only while the
//! entity is live. Network IDs ([`NetworkId`]) and durable save IDs
//! ([`SaveId`]) are distinct opaque values bound to a handle by the world;
//! they are never interchangeable with handles, and a despawned entity's
//! bindings die with it. A recycled slot can never be reached through a
//! stale handle (slotmap generation check).
//!
//! This exercises a real boundary before any transport exists: the identity
//! rules the network, player, inventory and persistence subsystems must all
//! respect. It proves no gameplay behavior by itself.
//!
//! Spatial rule: `World` is the single authority for position and
//! passability. Terrain is floor-specific — tiles are keyed `(x, y, z)` —
//! and tile *existence* is separate from whether a particular cardinal
//! *edge* may be crossed: a step is decided by the source tile's
//! directional edge, mirroring the read-only baseline terrain adapter's
//! `walk(x, y, dir)` query (which returns a bool; returning the
//! authoritative tile on refusal is this crate's contract, not the
//! baseline's). An entity moves only through [`World::step`], which reads
//! the *stored* tile (never a caller-claimed position), checks world-owned
//! terrain, and either commits the move or refuses without mutation — a
//! closed-edge refusal carries the authoritative tile the entity still
//! occupies. The former public `resolve_mut` tile-write bypass was removed
//! so exactly one way to move an entity exists.

mod navigation;
mod stairs;
mod vehicles;
use slotmap::{SlotMap, new_key_type};
use std::collections::{HashMap, VecDeque};
use std::fmt;
pub use vehicles::VehicleShape;

new_key_type! {
    /// Internal, world-owned entity handle.
    ///
    /// Carries a generation, so it cannot resolve to a replacement entity that
    /// reuses the same slot. Not constructible from network or save IDs.
    pub struct EntityHandle;
}

/// Wire-visible identifier. An opaque integer chosen by the world at spawn.
///
/// Distinct from [`EntityHandle`] by type: there is no `From<NetworkId>` into
/// a handle, so a network ID can only reach an entity through an explicit,
/// checked binding ([`World::resolve_network`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NetworkId(pub u32);

/// Durable-save identifier. Opaque integer chosen by the world at spawn.
///
/// Distinct from [`EntityHandle`]: save IDs outlive sessions and are the only
/// values a future `persistence` module may treat as durable entity references.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SaveId(pub u64);

/// Kinds the identity foundation recognizes. Deliberately small; subsystems
/// narrow or replace this when they own real behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityKind {
    Player,
    Zombie,
    Item,
    Container,
    Unknown,
}

/// The authoritative record the world owns for a live entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityRecord {
    pub kind: EntityKind,
    /// Integer tile coordinates, mirroring the stock world's coordinate style.
    pub tile: (i32, i32, i32),
}

/// Cardinal directions for same-floor steps. Axis orientation is a fixture
/// choice of this project, not a stock-client coordinate claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    North,
    South,
    East,
    West,
}

impl Direction {
    /// (dx, dy) delta on the same floor; `z` never changes.
    pub fn delta(self) -> (i32, i32) {
        match self {
            Direction::North => (0, -1),
            Direction::South => (0, 1),
            Direction::East => (1, 0),
            Direction::West => (-1, 0),
        }
    }

    /// Edge index in the baseline's directional order:
    /// North=0, East=1, South=2, West=3.
    pub fn index(self) -> usize {
        match self {
            Direction::North => 0,
            Direction::East => 1,
            Direction::South => 2,
            Direction::West => 3,
        }
    }

    pub fn opposite(self) -> Direction {
        match self {
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::East => Direction::West,
            Direction::West => Direction::East,
        }
    }
}

/// Why a step was refused. Every variant leaves the entity untouched.
/// Returning the authoritative tile on a closed-edge refusal is **this
/// crate's contract**: the read-only baseline's `open_step`
/// (`src/server/terrain.rs`) returns a bool and checks the source tile's
/// directional edge; it does not return a position.
/// A host-installed handle to one gate. Gates are transient world
/// infrastructure: installed on the authoritative world, never
/// checkpointed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GateHandle(u64);

/// One mutable passage: a transient, host-installed gate between two
/// cardinally adjacent ground-floor tiles. Both endpoint orientations
/// identify the **same** gate (the pair is canonicalized on install). A
/// closed gate blocks crossing regardless of the baked mask; opening it
/// restores **only** what each source tile's original (install-time) mask
/// permitted for that directed crossing.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    handle: GateHandle,
    /// Canonical endpoints (`a <= b` lexicographically).
    a: (i32, i32, i32),
    b: (i32, i32, i32),
    /// The direction from `a` to `b`.
    dir: Direction,
    /// `a`'s ORIGINAL edge toward `b`, captured at install.
    restore_a: bool,
    /// `b`'s ORIGINAL edge toward `a`, captured at install.
    restore_b: bool,
    open: bool,
}

impl Gate {
    /// Whether the gate's install-time mask permits this directed
    /// crossing from `tile`.
    fn permits(&self, tile: (i32, i32, i32), dir: Direction) -> bool {
        if tile == self.a {
            dir == self.dir && self.restore_a
        } else if tile == self.b {
            dir == self.dir.opposite() && self.restore_b
        } else {
            false
        }
    }
}

/// A read-only view of a gate for observers and the application layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateView {
    pub handle: GateHandle,
    pub a: (i32, i32, i32),
    pub b: (i32, i32, i32),
    pub open: bool,
}

/// What a gate install produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateInstall {
    pub handle: GateHandle,
    /// `false` when the pair already had a gate: both orientations
    /// identify the same gate, and an existing gate is never reset.
    pub created: bool,
    /// Canonical endpoints (`a <= b` lexicographically).
    pub a: (i32, i32, i32),
    pub b: (i32, i32, i32),
}

/// What a retirement removed: the canonical endpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateRemoval {
    pub a: (i32, i32, i32),
    pub b: (i32, i32, i32),
}

/// Why a gate install or state change was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateError {
    /// The tiles are not cardinally adjacent on one floor.
    NotAdjacent,
    /// Gates are ground-floor infrastructure: both tiles must be on
    /// floor `0`.
    NotGroundFloor,
    /// An endpoint has no terrain: the gate needs two known tiles.
    TerrainNotKnown { tile: (i32, i32, i32) },
    /// Neither directed crossing is baked-open: an open gate could never
    /// restore a passage, so the gate is meaningless here.
    NoBakedPassage,
    /// The handle was never issued by this world, or was retired.
    UnknownGate(GateHandle),
    /// The handle space is exhausted: allocation fails rather than
    /// wrapping to a reused reference. Unreachable in any observable
    /// reality (2^64 gates); the refusal is explicit rather than silent.
    HandleExhausted,
}

/// The cardinal direction from `a` to `b`, when they are exactly one
/// cardinal step apart on one floor (overflow-safe).
fn direction_between(a: (i32, i32, i32), b: (i32, i32, i32)) -> Option<Direction> {
    for dir in [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ] {
        let (dx, dy) = dir.delta();
        if let (Some(nx), Some(ny)) = (a.0.checked_add(dx), a.1.checked_add(dy))
            && (nx, ny, a.2) == b
        {
            return Some(dir);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepError {
    /// The handle was never issued by this world, or is stale (slot recycled).
    NotLive,
    /// No terrain exists at the queried coordinate.
    NoTerrain { at: (i32, i32, i32) },
    /// The target coordinate would overflow `i32`; refused before mutation,
    /// mirroring the baseline's `checked_add` overflow discipline.
    Overflow,
    /// The source tile's directional edge for this step is closed. By the
    /// time this is reported, **both tiles exist on this floor** (missing
    /// terrain is refused earlier as [`StepError::NoTerrain`]); the field
    /// is the authoritative tile the entity still occupies — reporting it
    /// is this crate's contract, not the baseline's.
    ClosedEdge { authoritative: (i32, i32, i32) },
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StepError::NotLive => write!(f, "entity handle is not live"),
            StepError::NoTerrain { at } => write!(f, "no terrain at {at:?}"),
            StepError::Overflow => write!(f, "target coordinate overflows"),
            StepError::ClosedEdge { authoritative } => {
                write!(f, "closed edge; authoritative tile {authoritative:?}")
            }
        }
    }
}

/// Structured movement diagnostic. Preserves the exact blocked edge/policy
/// without relaxing diagonal (both cardinal paths) or stair checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepBlock {
    NotLive,
    NoTerrain { at: (i32, i32, i32) },
    Overflow,
    ClosedEdge { from: (i32, i32, i32), dir: Direction },
    ObstructedStair { from: (i32, i32, i32), to: (i32, i32, i32) },
    ClosedGate { from: (i32, i32, i32), dir: Direction },
    DiagonalPathsDiverge { at: (i32, i32, i32), delta: (i32, i32) },
    Excluded { at: (i32, i32, i32), delta: (i32, i32) },
    ChunkNotDelivered { at: (i32, i32, i32) },
    HeightMismatch { tile: (i32, i32, i32) },
    LongRouteStairs { at: (i32, i32, i32) },
    SillBlocked { at: (i32, i32, i32) },
    InvalidDistance { dx: i32, dy: i32 },
}
impl fmt::Display for StepBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
fn block_of(from: (i32, i32, i32), dir: Direction, err: StepError) -> StepBlock {
    match err {
        StepError::NotLive => StepBlock::NotLive,
        StepError::NoTerrain { at } => StepBlock::NoTerrain { at },
        StepError::Overflow => StepBlock::Overflow,
        StepError::ClosedEdge { .. } => StepBlock::ClosedEdge { from, dir },
    }
}

/// Synthetic tile ground truth for spatial steps. Tiles are keyed
/// `(x, y, z)` — terrain is floor-specific — and each tile stores four
/// cardinal *edge* states (existence is separate from crossing): a step
/// across an edge is decided by the source tile's edge, mirroring the
/// read-only baseline's `walk(x, y, dir)` query. This is fixture machinery,
/// not game assets; real terrain loading is a later world-subsystem task.
#[derive(Default)]
pub struct Terrain {
    tiles: HashMap<(i32, i32, i32), [bool; 4]>,
    ground: std::sync::Arc<navigation::Navigation>,
    staging: navigation::Staging,
    stairs: stairs::Stairs,
    vehicles: vehicles::Vehicles,
    obstructions: std::collections::HashSet<(Tile, Tile)>,
    folded: HashMap<(Tile, Tile), usize>,
    footprints: HashMap<(i32, i32), Vec<Tile>>,
    occupied: HashMap<Tile, usize>,
}

/// Read-only edge authority for the stock state decoder. Shares the world's
/// navigation cache; no second directory of permanently live fence tiles.
pub struct ClimbMap(std::sync::Arc<navigation::Navigation>);
impl ClimbMap {
    pub fn allows(&self, tile: Tile, west: bool, tall: bool) -> bool {
        self.0.climbable(tile, west, tall)
    }
}

/// Why a lookup failed. Keeps "never existed" distinguishable from "was live".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupError {
    /// The handle was never issued by this world, or is stale (slot recycled).
    NotLive,
    /// The identifier was never bound, or its entity was despawned.
    Unbound,
}

/// Why a spawn was refused. Allocation capacity is checked BEFORE any
/// mutation: no entity is inserted, no binding changes, no counter advances.
/// Every variant leaves the world exactly as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnError {
    /// The save-ID counter reached its limit; `u64::MAX` is never issued.
    SaveIdExhausted,
    /// The network-ID counter reached its limit; `u32::MAX` is never issued.
    NetworkIdExhausted,
}

/// Why a restore into this world was refused. Every variant leaves the
/// world untouched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// Save ID zero was never issued by a world; a stored zero is corrupt.
    InvalidSaveId,
    /// The restored save ID is `u64::MAX`, so the spawn watermark cannot
    /// advance past it. Refused explicitly: no wrap to zero, no silent reuse.
    SaveIdExhausted,
    /// The network-ID counter is at its limit; the restore would have to
    /// issue an ID above `u32::MAX`. Refused before any mutation.
    NetworkIdExhausted,
    /// A binding for this save ID already exists; restoring would overwrite
    /// it. Refused: a restore never clobbers an existing binding.
    BindingConflict,
}

/// Why a prepared-chunk walk-mask import was refused. Every variant leaves
/// the world's terrain exactly as it was: the chunk is validated in full
/// before a single tile is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskImportError {
    /// The mask is not exactly 64 bytes. The stock layout is fixed: one
    /// byte per tile, 8×8, row-major.
    InvalidLength { expected: usize, got: usize },
    /// A mask byte has a reserved high bit (bits 4..7) set. The stock
    /// format uses only the low four N/E/S/W direction bits; anything above
    /// is invalid native input. Refused before any mutation.
    ReservedHighBits { index: usize, byte: u8 },
    /// The chunk extent, or a neighbour coordinate the mask would
    /// materialise, lands outside the representable `i32` range. Refused
    /// before any mutation — checked even when every mask byte is zero.
    CoordinateOverflow,
}

impl fmt::Display for MaskImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MaskImportError::InvalidLength { expected, got } => {
                write!(f, "walk mask must be {expected} bytes, got {got}")
            }
            MaskImportError::ReservedHighBits { index, byte } => {
                write!(
                    f,
                    "walk mask byte {index} has reserved high bits (0x{byte:02x})"
                )
            }
            MaskImportError::CoordinateOverflow => {
                write!(f, "chunk walk-mask coordinates are not representable")
            }
        }
    }
}

type Tile = (i32, i32, i32);

/// One 600 ms stock update can cover five steps at the host's 120 ms pace.
/// The 11 by 11 window fits in 121 bits and intersects at most 3 by 3 chunks.
pub const WALK_RADIUS: i32 = 5;
pub const WALK_CHUNKS: usize = 9;

pub fn walk_bit(dx: i32, dy: i32) -> u128 {
    debug_assert!(dx.unsigned_abs() <= WALK_RADIUS as u32 && dy.unsigned_abs() <= WALK_RADIUS as u32);
    1u128 << ((dy + WALK_RADIUS) * (2 * WALK_RADIUS + 1) + dx + WALK_RADIUS)
}

/// The world's identity authority: entity storage plus the binding tables that
/// map network/save identifiers to live handles.
pub struct World {
    entities: SlotMap<EntityHandle, EntityRecord>,
    /// Downed entities in **contact order** (deterministic): a transient,
    /// world-owned condition. Not part of the entity record, never
    /// checkpointed, and empty in every fresh or restored world — a cold
    /// restart restores players at their saved tiles, never downed.
    downed: Vec<EntityHandle>,
    network_to_handle: HashMap<NetworkId, EntityHandle>,
    save_to_handle: HashMap<SaveId, EntityHandle>,
    /// Host-installed gates, in install order (the deterministic
    /// observer order).
    gates: Vec<Gate>,
    /// Directed-crossing index: (source tile, direction) -> gate.
    gate_crossings: HashMap<((i32, i32, i32), usize), GateHandle>,
    /// Canonical pair index for install identity (both orientations).
    gate_pairs: HashMap<(Tile, Tile), GateHandle>,
    next_gate: u64,
    terrain: Terrain,
    next_network: u32,
    next_save: u64,
    spawned_total: u64,
    despawned_total: u64,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        Self {
            entities: SlotMap::<EntityHandle, EntityRecord>::with_key(),
            downed: Vec::new(),
            network_to_handle: HashMap::new(),
            save_to_handle: HashMap::new(),
            gates: Vec::new(),
            gate_crossings: HashMap::new(),
            gate_pairs: HashMap::new(),
            next_gate: 0,
            // IDs start at 1; zero is never issued, so it is always unbound.
            terrain: Terrain::default(),
            next_network: 1,
            next_save: 1,
            spawned_total: 0,
            despawned_total: 0,
        }
    }

    /// The effective crossing decision for a step from `(x, y, z)` in
    /// `dir`, exactly as [`World::step`] applies it: a host-installed gate
    /// overrides the directed crossings it governs (a CLOSED gate refuses
    /// regardless of the baked mask; an OPEN gate uses the permissions
    /// established at installation, including verified prepared doorways),
    /// and without a gate the source tile's directional edge
    /// decides. `None` when the source tile has no terrain on this floor.
    ///
    /// This is the single source of truth shared by `step` and by any
    /// planner (e.g. the simulation's pursuit search), so no movement path
    /// can drift from the authoritative decision.
    pub fn crossing_open(&self, x: i32, y: i32, z: i32, dir: Direction) -> Option<bool> {
        let edge = self.edge_open(x, y, z, dir)?;
        if !self.terrain.obstructions.is_empty()
            || !self.terrain.folded.is_empty()
            || !self.terrain.occupied.is_empty()
            || !self.terrain.vehicles.bodies.is_empty()
        {
            let (dx, dy) = dir.delta();
            if let (Some(nx), Some(ny)) = (x.checked_add(dx), y.checked_add(dy)) {
                let to = (nx, ny, z);
                // Refuse walls and occupied destinations, but never trap an
                // entity on the tile it already occupies. `obstructed()`
                // keeps its occupied(a) semantics for stairs/climbing/
                // trading; only the crossing decision relaxes the source.
                if self.barrier((x, y, z), to) || self.occupied(to) {
                    return Some(false);
                }
            }
        }
        Some(match self.gate_on((x, y, z), dir) {
            Some(gate) => gate.open && gate.permits((x, y, z), dir),
            None => edge,
        })
    }
    /// Diagnostic for a `ClosedEdge` refusal: which layer closed the
    /// crossing. `ground` is a bitmask (16 = tile present, bit 0 north,
    /// bit 1 east, bit 2 south, bit 3 west; top bits are stair tags).
    /// Logs only field values, never payloads.
    pub fn explain_crossing(&self, from: Tile, dir: Direction) -> String {
        let (dx, dy) = dir.delta();
        let to = (
            from.0.saturating_add(dx),
            from.1.saturating_add(dy),
            from.2,
        );
        format!(
            "staging={:?} overlay={:?} ground={:?} gate={:?} barrier={} occ_from={} occ_to={} veh_from={} veh_to={}",
            self.terrain.staging.tile(from.0, from.1, from.2),
            self.terrain.tiles.get(&from),
            self.terrain.ground.tile(from.0, from.1, from.2),
            self.gate_on(from, dir).map(|g| (g.open, g.permits(from, dir))),
            self.barrier(from, to),
            self.terrain.occupied.contains_key(&from),
            self.terrain.occupied.contains_key(&to),
            self.terrain.vehicles.bodies.contains_key(&from),
            self.terrain.vehicles.bodies.contains_key(&to),
        )
    }
    pub fn obstructed(&self, a: Tile, b: Tile) -> bool {
        self.barrier(a, b) || self.occupied(a) || self.occupied(b)
    }
    pub fn occupied(&self, tile: Tile) -> bool {
        self.terrain.occupied.contains_key(&tile)
            || self.terrain.vehicles.bodies.contains_key(&tile)
    }
    // The three types of moving leaves use different vehicle tests.
    // Check non-vehicle obstacles independently of that decision.
    pub fn fixed_obstacle(&self, a: Tile, b: Tile) -> bool {
        self.barrier(a, b) || [a, b].iter().any(|t| self.terrain.occupied.contains_key(t))
    }
    // Isolate owners and count overlaps: moving a vehicle cannot clear a
    // construction footprint, another vehicle or an independent edge barrier.
    pub fn set_footprint(&mut self, id: (i32, i32), tiles: Vec<Tile>) {
        if let Some(old) = self.terrain.footprints.remove(&id) {
            for t in old {
                let count = self.terrain.occupied.get_mut(&t).unwrap();
                *count -= 1;
                if *count == 0 {
                    self.terrain.occupied.remove(&t);
                }
            }
        }
        if !tiles.is_empty() {
            for &t in &tiles {
                *self.terrain.occupied.entry(t).or_default() += 1;
            }
            self.terrain.footprints.insert(id, tiles);
        }
    }
    pub fn barrier(&self, a: Tile, b: Tile) -> bool {
        let edge = (a.min(b), a.max(b));
        self.terrain.obstructions.contains(&edge) || self.terrain.folded.contains_key(&edge)
    }
    // Several assemblies can fold against the same edge. Keep their
    // occupancy independent of a plank stack or a local barrier there.
    pub fn fold_edge(&mut self, a: Tile, b: Tile, add: bool) {
        let edge = (a.min(b), a.max(b));
        if add {
            *self.terrain.folded.entry(edge).or_default() += 1;
        } else {
            let count = self
                .terrain
                .folded
                .get_mut(&edge)
                .expect("live folded leaf");
            *count -= 1;
            if *count == 0 {
                self.terrain.folded.remove(&edge);
            }
        }
    }
    pub fn obstruct(&mut self, a: Tile, b: Tile, blocked: bool) {
        let edge = (a.min(b), a.max(b));
        if blocked {
            self.terrain.obstructions.insert(edge);
        } else {
            self.terrain.obstructions.remove(&edge);
        }
    }

    pub fn stage_stock_chunk(
        &mut self,
        coord: (i32, i32),
        z: i32,
        walk: u64,
        mask: &[u8; 64],
    ) {
        self.terrain.staging.insert(coord, z, walk, mask);
    }
    pub fn compact_stock(&mut self, climbs: [HashMap<Tile, [u64; 2]>; 2]) {
        let staged = std::mem::take(&mut self.terrain.staging);
        self.terrain.ground = std::sync::Arc::new(staged.finish(
            &mut self.terrain.tiles,
            std::mem::take(&mut self.terrain.stairs),
            climbs,
        ));
    }
    pub fn climb_map(&self) -> ClimbMap {
        ClimbMap(self.terrain.ground.clone())
    }
    pub fn trim_ground(&self, centers: &[(i32, i32)]) {
        self.terrain.ground.trim(centers);
    }
    fn ground(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        self.terrain
            .staging
            .tile(x, y, z)
            .or_else(|| self.terrain.ground.tile(x, y, z))
    }

    /// Create an entity. Issues a fresh handle plus bound network/save IDs.
    ///
    /// Capacity is checked BEFORE any mutation: when either counter is at
    /// its limit the spawn refuses with [`SpawnError`] and nothing — no
    /// entity, binding, counter, or total — changes. IDs are issued from 1
    /// upward; the limit value itself (`u32::MAX`/`u64::MAX`) is never
    /// issued and counters never wrap.
    pub fn spawn(
        &mut self,
        kind: EntityKind,
        tile: (i32, i32, i32),
    ) -> Result<EntityHandle, SpawnError> {
        if self.next_save == u64::MAX {
            return Err(SpawnError::SaveIdExhausted);
        }
        if self.next_network == u32::MAX {
            return Err(SpawnError::NetworkIdExhausted);
        }
        // Both checks passed: commit. Nothing above mutated any state.
        let handle = self.entities.insert(EntityRecord { kind, tile });
        let network = NetworkId(self.next_network);
        let save = SaveId(self.next_save);
        self.next_network += 1;
        self.next_save += 1;
        self.network_to_handle.insert(network, handle);
        self.save_to_handle.insert(save, handle);
        self.spawned_total += 1;
        Ok(handle)
    }

    /// Resolve a live entity. `None` for stale, recycled or unknown handles.
    pub fn resolve(&self, handle: EntityHandle) -> Option<&EntityRecord> {
        self.entities.get(handle)
    }

    /// Authoritative single-cardinal step on the same floor.
    ///
    /// The world reads the entity's *stored* tile (a caller can never claim
    /// a position), checks world-owned terrain for the target, and either
    /// commits the move or refuses without mutation. A closed-edge refusal
    /// carries the authoritative tile the entity still occupies. This is the
    /// same edge check used for each leg of a stock prediction.
    pub fn step(
        &mut self,
        handle: EntityHandle,
        dir: Direction,
    ) -> Result<EntityRecord, StepError> {
        let from = self.entities.get(handle).ok_or(StepError::NotLive)?.tile;
        let target = self.cardinal_target(from, dir)?;
        Ok(self.commit_step(handle, target))
    }

    pub fn cardinal_target(
        &self,
        from: (i32, i32, i32),
        dir: Direction,
    ) -> Result<(i32, i32, i32), StepError> {
        let (x, y, z) = from;

        // Terrain must exist at the authoritative position, on this floor.
        if !self.tile_exists(x, y, z) {
            return Err(StepError::NoTerrain { at: from });
        }

        // Overflow is refused before any mutation (baseline checked_add rule).
        let (dx, dy) = dir.delta();
        let (Some(nx), Some(ny)) = (x.checked_add(dx), y.checked_add(dy)) else {
            return Err(StepError::Overflow);
        };

        // The target must have terrain on this floor.
        if !self.tile_exists(nx, ny, z) {
            return Err(StepError::NoTerrain { at: (nx, ny, z) });
        }

        // Crossing decision: the shared, gate-aware query below — the
        // single source of truth for every movement path, including the
        // simulation's pursuit planner.
        let crossing_open = self
            .crossing_open(x, y, z, dir)
            .expect("source terrain existence checked above");
        if !crossing_open {
            return Err(StepError::ClosedEdge {
                authoritative: from,
            });
        }
        Ok((nx, ny, z))
    }

    fn stock_target_block(&self, from: (i32, i32, i32), dir: Direction) -> Result<(i32, i32, i32), StepBlock> {
        if let Some(to) = self.stair_transition(from, dir) {
            if self.obstructed(from, to) {
                return Err(StepBlock::ObstructedStair { from, to });
            }
            if self.gate_on(from, dir).is_some() {
                return Err(StepBlock::ClosedGate { from, dir });
            }
            return Ok(to);
        }
        self.cardinal_target(from, dir)
            .map_err(|err| block_of(from, dir, err))
    }

    /// One reported leg: a diagonal requires BOTH possible cardinal
    /// traversals. Never mutate an intermediate tile while checking a path.
    fn checked_leg(&self, at: (i32, i32, i32), delta: (i32, i32)) -> Result<(i32, i32, i32), StepBlock> {
        let horizontal = if delta.0 > 0 {
            Direction::East
        } else {
            Direction::West
        };
        let vertical = if delta.1 > 0 {
            Direction::South
        } else {
            Direction::North
        };
        match delta {
            (0, 0) => Ok(at),
            (0, _) => self.stock_target_block(at, vertical),
            (_, 0) => self.stock_target_block(at, horizontal),
            _ => {
                let xy = self.stock_target_block(
                    self.stock_target_block(at, horizontal)?,
                    vertical,
                )?;
                let yx = self.stock_target_block(
                    self.stock_target_block(at, vertical)?,
                    horizontal,
                )?;
                (xy == yx).then_some(xy).ok_or(StepBlock::DiagonalPathsDiverge { at, delta })
            }
        }
    }

    /// Trading uses the stock UI's two-tile range, but also requires a
    /// short unobstructed path on a shared floor. Never reach through a
    /// wall, vehicle, closed gate or a stairwell to a different level.
    pub fn trade_reachable(&self, a: Tile, b: Tile) -> bool {
        if a.2 != b.2
            || a.0.abs_diff(b.0) > 2
            || a.1.abs_diff(b.1) > 2
            || [a, b]
                .into_iter()
                .any(|t| self.occupied(t) || self.on_stairs(t))
        {
            return false;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let first = (dx.signum(), dy.signum());
        let second = (dx - first.0, dy - first.1);
        [(first, second), (second, first)]
            .into_iter()
            .any(|(p, q)| {
                self.checked_leg(a, p).ok().is_some_and(|m| {
                    m.2 == a.2 && !self.on_stairs(m) && self.checked_leg(m, q).ok() == Some(b)
                })
            })
    }

    /// Trace a bounded line through the reported tiles. At exact half-tile
    /// ties try both roundings, including both orders of the old (2, 1) step.
    /// No intermediate position is published or committed.
    pub fn step_window(
        &mut self,
        handle: EntityHandle,
        dx: i32,
        dy: i32,
        sample: [f32; 3],
        received: &[Option<(i32, i32)>; WALK_CHUNKS],
        excluded: u128,
    ) -> Option<EntityRecord> {
        self.step_window_detailed(handle, dx, dy, sample, received, excluded).ok()
    }

    /// Instrumented walking-window trace returning the exact blocked edge or
    /// policy. Diagonal legs still require BOTH cardinal paths; no check is
    /// relaxed to suppress a correction.
    pub fn step_window_detailed(
        &mut self,
        handle: EntityHandle,
        dx: i32,
        dy: i32,
        sample: [f32; 3],
        received: &[Option<(i32, i32)>; WALK_CHUNKS],
        excluded: u128,
    ) -> Result<EntityRecord, StepBlock> {
        let count = dx.unsigned_abs().max(dy.unsigned_abs());
        if count == 0 || count > WALK_RADIUS as u32 {
            return Err(StepBlock::InvalidDistance { dx, dy });
        }
        let steps = count as i32;
        let at = self.entities.get(handle).map(|r| r.tile).ok_or(StepBlock::NotLive)?;
        let delivered = |(x, y, _): Tile| {
            received.contains(&Some((x.div_euclid(8), y.div_euclid(8))))
        };
        let route = |bias: i32| -> Result<(i32, i32, i32), StepBlock> {
            let mut current = at;
            let mut previous = (0, 0);
            let mut all_delivered = delivered(at);
            let mut on_stairs = self.on_stairs(at);
            let mut elevated = at.2 != 0 || on_stairs;
            for n in 1..=steps {
                let offset = |d: i32| d.signum() * ((n * d.abs() + bias) / steps);
                let (x, y) = (offset(dx), offset(dy));
                let leg = (x - previous.0, y - previous.1);
                if excluded & walk_bit(x, y) != 0 {
                    return Err(StepBlock::Excluded { at: current, delta: leg });
                }
                previous = (x, y);
                // checked_leg requires both cardinal paths for every diagonal.
                current = self.checked_leg(current, leg)?;
                all_delivered &= delivered(current);
                on_stairs |= self.on_stairs(current);
                elevated |= current.2 != 0 || on_stairs;
                // A longer report must not bypass intermediate stair heights.
                if steps > 2 && (current.2 != at.2 || on_stairs) {
                    return Err(StepBlock::LongRouteStairs { at: current });
                }
            }
            if (steps > 2 || elevated) && !all_delivered {
                return Err(StepBlock::ChunkNotDelivered { at: current });
            }
            if !self.matches_height(current, sample) {
                return Err(StepBlock::HeightMismatch { tile: current });
            }
            Ok(current)
        };
        let target = match route(steps / 2) {
            Ok(t) => t,
            Err(first) => {
                if steps % 2 == 0 && dx != 0 && dy != 0 && dx.abs() != dy.abs() {
                    route(steps / 2 - 1).map_err(|_| first)?
                } else {
                    return Err(first);
                }
            }
        };
        Ok(self.commit_step(handle, target))
    }

    /// A completed climb is one directed edge, never a gate. Its caller has
    /// checked a live open sill or tall wall; both endpoints must have floor
    /// access. A bare endpoint created by mask import isn't a safe landing.
    pub fn step_sill(
        &mut self,
        handle: EntityHandle,
        from: (i32, i32),
        to: (i32, i32),
        z: i32,
    ) -> Option<EntityRecord> {
        let source = (from.0, from.1, z);
        let dest = (to.0, to.1, z);
        let dir = direction_between(source, dest)?;
        if self.entities.get(handle)?.tile != source
            || self.obstructed(source, dest)
            || self.gate_on(source, dir).is_some()
            || self.on_stairs(source)
            || self.on_stairs(dest)
            || self.edge_open(from.0, from.1, z, dir) != Some(false)
            || self.edge_open(to.0, to.1, z, dir.opposite()) != Some(false)
        {
            return None;
        }
        for tile in [source, dest] {
            let accessible = [
                Direction::North,
                Direction::West,
                Direction::East,
                Direction::South,
            ]
            .into_iter()
            .any(|d| {
                self.cardinal_target(tile, d).ok().is_some_and(|neighbor| {
                    self.cardinal_target(neighbor, d.opposite()) == Ok(tile)
                })
            });
            if !accessible {
                return None;
            }
        }
        Some(self.commit_step(handle, dest))
    }

    pub fn publish_replacement(&mut self,handle:EntityHandle,target:Tile) {
        self.commit_step(handle,target);
    }

    fn commit_step(&mut self, handle: EntityHandle, target: (i32, i32, i32)) -> EntityRecord {
        // Commit only a target returned by the checks above.
        let record = self
            .entities
            .get_mut(handle)
            .expect("checked live above; world is single-threaded here");
        record.tile = target;
        record.clone()
    }

    /// Fixture/query surface for world-owned terrain.
    ///
    /// Declares a tile's existence on floor `z`; all four edges start
    /// closed. [`World::set_edge_open`] then opens the specific cardinal
    /// edges a fixture needs. Steps are decided by the source tile's edge;
    /// absent tiles (at position or target, on the entity's floor) refuse
    /// with `NoTerrain`.
    fn ground_edges(&self, x: i32, y: i32, z: i32) -> Option<[bool; 4]> {
        let bits = self.terrain.ground.tile(x, y, z)?;
        Some(std::array::from_fn(|i| bits & (1 << i) != 0))
    }

    pub fn declare_tile(&mut self, x: i32, y: i32, z: i32) {
        // Seed from the compacted ground when present: an overlay entry
        // hides ground in `edge_open`, so re-declaring a compacted tile
        // as all-closed would wall it off. Ground is empty until
        // compaction, so startup behaviour is unchanged.
        let seeded = self.ground_edges(x, y, z).unwrap_or([false; 4]);
        self.terrain
            .tiles
            .entry((x, y, z))
            .or_insert(seeded);
    }

    /// Sets whether the source tile's cardinal edge may be crossed. Has no
    /// effect when the tile does not exist on this floor; declare it first.
    pub fn set_edge_open(&mut self, x: i32, y: i32, z: i32, dir: Direction, open: bool) {
        // Materialise a ground-only tile into the overlay first, carrying
        // its other edges, so the change takes effect instead of silently
        // doing nothing on a tile that only exists in `ground`.
        if !self.terrain.tiles.contains_key(&(x, y, z))
            && self.terrain.staging.tile(x, y, z).is_none()
            && let Some(edges) = self.ground_edges(x, y, z)
        {
            self.terrain.tiles.insert((x, y, z), edges);
        }
        if let Some(edges) = self.terrain.tiles.get_mut(&(x, y, z)) {
            edges[dir.index()] = open;
        }
        self.terrain.staging.edge(x, y, z, 1 << dir.index(), open);
    }

    pub fn tile_exists(&self, x: i32, y: i32, z: i32) -> bool {
        self.terrain.tiles.contains_key(&(x, y, z)) || self.ground(x, y, z).is_some()
    }

    /// Install a transient, initially closed gate between two cardinally
    /// adjacent ground-floor tiles with at least one baked-open directed
    /// crossing. Both orientations identify the **same** gate: installing
    /// the reverse pair returns the existing handle without resetting any
    /// state. The install-time mask of the two directed crossings is
    /// captured; an open gate restores only those original permissions.
    pub fn install_gate(
        &mut self,
        a: (i32, i32, i32),
        b: (i32, i32, i32),
    ) -> Result<GateInstall, GateError> {
        self.install_gate_inner(a, b, false)
    }

    // Only for a verified unobstructed door opening. Its bake records the
    // closed state in both directions. Do not change the underlying mask:
    // retiring this gate must leave that edge closed.
    pub fn install_prepared_door(
        &mut self,
        a: (i32, i32, i32),
        b: (i32, i32, i32),
    ) -> Result<GateInstall, GateError> {
        self.install_gate_inner(a, b, true)
    }
    fn install_gate_inner(
        &mut self,
        a: (i32, i32, i32),
        b: (i32, i32, i32),
        prepared_door: bool,
    ) -> Result<GateInstall, GateError> {
        // Canonicalize: both orientations identify the same gate.
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        if let Some(&handle) = self.gate_pairs.get(&(lo, hi)) {
            return Ok(GateInstall {
                handle,
                created: false,
                a: lo,
                b: hi,
            });
        }
        // Only directory-verified openings may extend the ground gate API.
        if !prepared_door && (lo.2 != 0 || hi.2 != 0) {
            return Err(GateError::NotGroundFloor);
        }
        // Cardinal adjacency on one floor.
        let dir = direction_between(lo, hi).ok_or(GateError::NotAdjacent)?;
        // Both endpoints must be known terrain.
        if !self.tile_exists(lo.0, lo.1, lo.2) {
            return Err(GateError::TerrainNotKnown { tile: lo });
        }
        if !self.tile_exists(hi.0, hi.1, hi.2) {
            return Err(GateError::TerrainNotKnown { tile: hi });
        }
        // Ordinary transient gates never grant a missing baked permission.
        let restore_a = prepared_door || self.edge_open(lo.0, lo.1, lo.2, dir) == Some(true);
        let restore_b =
            prepared_door || self.edge_open(hi.0, hi.1, hi.2, dir.opposite()) == Some(true);
        if !restore_a && !restore_b {
            return Err(GateError::NoBakedPassage);
        }
        // Non-wrapping handle allocation: fail rather than reuse a
        // reference. The counter never advances past the last usable
        // value, so a reused handle is impossible.
        if self.next_gate == u64::MAX {
            return Err(GateError::HandleExhausted);
        }
        let handle = GateHandle(self.next_gate);
        self.next_gate += 1;
        self.gates.push(Gate {
            handle,
            a: lo,
            b: hi,
            dir,
            restore_a,
            restore_b,
            open: false,
        });
        self.gate_crossings.insert((lo, dir.index()), handle);
        self.gate_crossings
            .insert((hi, dir.opposite().index()), handle);
        self.gate_pairs.insert((lo, hi), handle);
        Ok(GateInstall {
            handle,
            created: true,
            a: lo,
            b: hi,
        })
    }

    /// Retire a gate: remove **both directed-crossing entries and the
    /// canonical pair**, without changing terrain. The baked mask
    /// decides crossing again for that pair. Reinstalling the pair
    /// yields a **distinct**, initially closed gate (the handle counter
    /// never reuses a reference).
    pub fn retire_gate(&mut self, handle: GateHandle) -> Result<GateRemoval, GateError> {
        let Some(idx) = self.gates.iter().position(|g| g.handle == handle) else {
            return Err(GateError::UnknownGate(handle));
        };
        let gate = self.gates.remove(idx);
        self.gate_crossings.remove(&(gate.a, gate.dir.index()));
        self.gate_crossings
            .remove(&(gate.b, gate.dir.opposite().index()));
        self.gate_pairs.remove(&(gate.a, gate.b));
        Ok(GateRemoval {
            a: gate.a,
            b: gate.b,
        })
    }

    /// Set a gate's state. Returns whether an **actual** transition
    /// happened: a repeated state change is not a transition and reports
    /// `false`.
    pub fn set_gate_open(&mut self, handle: GateHandle, open: bool) -> Result<bool, GateError> {
        let gate = self
            .gates
            .iter_mut()
            .find(|g| g.handle == handle)
            .ok_or(GateError::UnknownGate(handle))?;
        if gate.open == open {
            return Ok(false);
        }
        gate.open = open;
        Ok(true)
    }

    /// All gates in install order (the deterministic observer order).
    pub fn gates(&self) -> Vec<GateView> {
        self.gates
            .iter()
            .map(|g| GateView {
                handle: g.handle,
                a: g.a,
                b: g.b,
                open: g.open,
            })
            .collect()
    }

    /// One gate by handle, or `None` when never issued by this world.
    pub fn gate(&self, handle: GateHandle) -> Option<GateView> {
        self.gates
            .iter()
            .find(|g| g.handle == handle)
            .map(|g| GateView {
                handle: g.handle,
                a: g.a,
                b: g.b,
                open: g.open,
            })
    }

    /// The gate governing this directed crossing, if any.
    fn gate_on(&self, tile: (i32, i32, i32), dir: Direction) -> Option<&Gate> {
        let handle = self.gate_crossings.get(&(tile, dir.index()))?;
        self.gates.iter().find(|g| &g.handle == handle)
    }

    /// `None` when the tile has no terrain on this floor.
    pub fn edge_open(&self, x: i32, y: i32, z: i32, dir: Direction) -> Option<bool> {
        if let Some(bits) = self.terrain.staging.tile(x, y, z) {
            return Some(bits & (1 << dir.index()) != 0);
        }
        self.terrain
            .tiles
            .get(&(x, y, z))
            .map(|edges| edges[dir.index()])
            .or_else(|| {
                self.terrain.ground.tile(x, y, z)
                    .map(|bits| bits & (1 << dir.index()) != 0)
            })
    }

    /// Import one prepared chunk's 64 ground-floor walk-mask bytes.
    ///
    /// This prepared-format API is **ground-floor only**: it always writes
    /// floor `z = 0`, for both source tiles and inferred neighbour tiles
    /// (the baker supplies no upper-floor data). The general [`World`]
    /// terrain APIs (`declare_tile`, `set_edge_open`, `edge_open`,
    /// `tile_exists`) remain floor-specific.
    ///
    /// Layout (read-only baseline provenance): `tools/TerrainBake.java`
    /// writes one byte per tile, row-major — byte `ly * 8 + lx` for local
    /// column `lx`, row `ly` — and `src/server/terrain.rs` `walk()` reads a
    /// tile's outgoing edge as `byte & (1 << dir)`. The N/E/S/W bit order
    /// matches [`Direction::index`] (North=0, East=1, South=2, West=3), so
    /// a set bit means the **source** tile has that outgoing edge open.
    ///
    /// Tile presence is separate from outgoing edges. The baker sets an edge
    /// bit only after finding the neighbouring square, so an open outgoing
    /// edge is itself evidence that the tile it points at exists: importing
    /// a byte with a direction bit set declares the source tile with those
    /// edges **and** materialises each pointed-at neighbour as existing,
    /// with no open outgoing edges (this mask carries no byte for it). A
    /// tile's own byte governs its outgoing edges:
    /// - a **non-zero** byte (low four bits) declares/overwrites the tile
    ///   with exactly those edges;
    /// - a **zero** byte closes all four outgoing edges of a tile that is
    ///   already known, and asserts nothing about a tile that is unknown —
    ///   "no open outgoing edge" never proves a stock square exists.
    ///
    /// Validation precedes every mutation: exact length; no reserved high
    /// bits (bits 4..7) in any byte; the full 8×8 chunk extent representable
    /// in `i32` — checked even when every byte is zero; and only the
    /// neighbour coordinates selected by set bits representable. Any refusal
    /// writes nothing.
    ///
    /// This is mask **import** into in-memory terrain; it is not full
    /// terrain-file loading and makes no client-compatibility claim.
    pub fn import_chunk_walk_mask(
        &mut self,
        chunk_x: i32,
        chunk_y: i32,
        mask: &[u8],
    ) -> Result<(), MaskImportError> {
        // Ground-floor only: every tile this import touches is on floor 0.
        const GROUND: i32 = 0;

        if mask.len() != 64 {
            return Err(MaskImportError::InvalidLength {
                expected: 64,
                got: mask.len(),
            });
        }

        // Native input validation: the stock format uses only the low four
        // direction bits. A reserved high bit is invalid input, even for a
        // byte that would otherwise "declare" a tile.
        for (index, &byte) in mask.iter().enumerate() {
            if byte & 0xF0 != 0 {
                return Err(MaskImportError::ReservedHighBits { index, byte });
            }
        }

        // The full 8×8 chunk extent must be representable — checked even
        // when every mask byte is zero. Tiles live at [base, base+7]; no
        // coordinate beyond that range is assumed for a tile itself.
        let base_x = chunk_x
            .checked_mul(8)
            .ok_or(MaskImportError::CoordinateOverflow)?;
        let base_y = chunk_y
            .checked_mul(8)
            .ok_or(MaskImportError::CoordinateOverflow)?;
        base_x
            .checked_add(7)
            .ok_or(MaskImportError::CoordinateOverflow)?;
        base_y
            .checked_add(7)
            .ok_or(MaskImportError::CoordinateOverflow)?;

        // An entirely-zero chunk carries no collision data at all: the
        // bake only records masks for chunks containing collision-relevant
        // squares (the building district). Open ground is recorded as all
        // zeros, not as closed tiles. Treating it as 64 closed (or absent)
        // tiles stranded players on the inferred one-tile ring around the
        // district (see Pass 2 below): a tile whose only authority was a
        // neighbour's open edge, with every outgoing edge closed. Declare
        // the whole chunk open instead; edges leaving the chunk are still
        // gated by tile existence at step time. A chunk with any nonzero
        // byte keeps the per-byte semantics below, where a zero byte is a
        // real closed tile.
        if mask.iter().all(|&byte| byte == 0) {
            for ly in 0..8i32 {
                for lx in 0..8i32 {
                    self.terrain.tiles.insert(
                        (base_x + lx, base_y + ly, GROUND),
                        [true; 4],
                    );
                }
            }
            return Ok(());
        }

        // Only the neighbour coordinates actually selected by set bits are
        // checked — not a hypothetical ring. An open edge pointing outside
        // the representable range is refused before any mutation.
        for ly in 0..8i32 {
            for lx in 0..8i32 {
                let byte = mask[(ly * 8 + lx) as usize];
                if byte == 0 {
                    continue;
                }
                let (x, y) = (base_x + lx, base_y + ly);
                for dir in [
                    Direction::North,
                    Direction::East,
                    Direction::South,
                    Direction::West,
                ] {
                    if byte & (1 << dir.index()) == 0 {
                        continue;
                    }
                    let (dx, dy) = dir.delta();
                    x.checked_add(dx)
                        .ok_or(MaskImportError::CoordinateOverflow)?;
                    y.checked_add(dy)
                        .ok_or(MaskImportError::CoordinateOverflow)?;
                }
            }
        }

        // Pass 1: a non-zero byte declares/overwrites its tile with exactly
        // those outgoing edges, on the ground floor.
        for ly in 0..8i32 {
            for lx in 0..8i32 {
                let byte = mask[(ly * 8 + lx) as usize];
                if byte == 0 {
                    continue;
                }
                let (x, y) = (base_x + lx, base_y + ly);
                self.terrain.tiles.insert(
                    (x, y, GROUND),
                    [
                        byte & 0b0001 != 0, // North
                        byte & 0b0010 != 0, // East
                        byte & 0b0100 != 0, // South
                        byte & 0b1000 != 0, // West
                    ],
                );
            }
        }

        // Pass 2 (flood fill): a zero byte is "no data", not a closed
        // tile. The bake only writes masks for collision-relevant squares,
        // so open ground next to a nonzero byte has byte 0 — but an open
        // edge claiming entry into such a tile proves it is walkable.
        // Declare every zero-byte tile reached by an open edge fully open
        // and propagate from it. This used to materialise inferred
        // neighbours with all edges closed (and Pass 3 re-closed them),
        // trapping players on the one-tile ring around the district:
        // enterable, never exitable. Genuine closed tiles have a nonzero
        // byte with the facing bit clear, and no neighbour ever claims an
        // open edge into them, so the flood never enters one. Tiles
        // declared by Pass 1 (or a prior import) are never overwritten.
        // Every neighbour coordinate was validated above.
        let mut queue: VecDeque<(i32, i32, i32)> = VecDeque::new();
        for ly in 0..8i32 {
            for lx in 0..8i32 {
                if mask[(ly * 8 + lx) as usize] != 0 {
                    queue.push_back((base_x + lx, base_y + ly, GROUND));
                }
            }
        }
        while let Some((x, y, z)) = queue.pop_front() {
            let edges = self.terrain.tiles[&(x, y, z)];
            for dir in [
                Direction::North,
                Direction::East,
                Direction::South,
                Direction::West,
            ] {
                if !edges[dir.index()] {
                    continue;
                }
                let (dx, dy) = dir.delta();
                let next = (x + dx, y + dy, z);
                // Flood only inside this chunk: tiles in neighbouring
                // chunks are owned by their own import (or already
                // declared by a prior one), and expanding past the chunk
                // boundary would never terminate.
                if !(base_x..base_x + 8).contains(&next.0)
                    || !(base_y..base_y + 8).contains(&next.1)
                    || self.terrain.tiles.contains_key(&next)
                {
                    continue;
                }
                self.terrain.tiles.insert(next, [true; 4]);
                queue.push_back(next);
            }
        }

        Ok(())
    }

    /// Despawn an entity: frees the handle and dissolves every binding to it.
    /// Returns the record iff the entity was live.
    /// Whether `handle` is downed. The condition is transient world state:
    /// a normal movement report cannot move a downed player (the movement
    /// path refuses with [`MovementRefusal::Downed`](crate::player::MovementRefusal::Downed)),
    /// and another live, non-downed player standing on the tile recovers
    /// them during a simulation tick.
    pub fn is_downed(&self, handle: EntityHandle) -> bool {
        self.downed.contains(&handle)
    }

    /// Down `handle` (idempotent for a live entity). Refused for a stale
    /// handle.
    pub fn down(&mut self, handle: EntityHandle) -> Result<(), LookupError> {
        if self.entities.get(handle).is_none() {
            return Err(LookupError::NotLive);
        }
        if !self.downed.contains(&handle) {
            self.downed.push(handle);
        }
        Ok(())
    }

    /// Lift `handle` (idempotent). Refused for a stale handle.
    pub fn lift(&mut self, handle: EntityHandle) -> Result<(), LookupError> {
        if self.entities.get(handle).is_none() {
            return Err(LookupError::NotLive);
        }
        self.downed.retain(|h| *h != handle);
        Ok(())
    }

    /// The downed entities in contact order (deterministic), skipping any
    /// that are no longer live.
    pub fn downed_entities(&self) -> Vec<EntityHandle> {
        self.downed
            .iter()
            .copied()
            .filter(|h| self.entities.get(*h).is_some())
            .collect()
    }

    pub fn despawn(&mut self, handle: EntityHandle) -> Option<EntityRecord> {
        let record = self.entities.remove(handle)?;
        self.network_to_handle.retain(|_, h| *h != handle);
        self.save_to_handle.retain(|_, h| *h != handle);
        // A despawned entity cannot stay downed: the condition dies with
        // the entity and can never affect a slot replacement.
        self.downed.retain(|h| *h != handle);
        self.despawned_total += 1;
        Some(record)
    }

    /// Restore an entity's authoritative record under an existing durable
    /// save ID (checkpoint/restore; see `src/persistence.rs`).
    ///
    /// Only the durable identity is consumed here: the handle is freshly
    /// issued by the slotmap (handles are never serialized), the save
    /// binding is taken as given, and a **fresh network ID is issued** —
    /// network IDs are never restored. The spawn watermark advances past
    /// the restored save ID so later spawns cannot overwrite its binding;
    /// every refusal leaves the world untouched.
    pub fn restore_entity(
        &mut self,
        save: SaveId,
        record: EntityRecord,
    ) -> Result<EntityHandle, RestoreError> {
        if save.0 == 0 {
            return Err(RestoreError::InvalidSaveId);
        }
        if self.save_to_handle.contains_key(&save) {
            return Err(RestoreError::BindingConflict);
        }
        // Watermark: future spawns must start strictly past the restored ID.
        let watermark = save.0.checked_add(1).ok_or(RestoreError::SaveIdExhausted)?;
        // Network capacity is checked before any mutation as well.
        if self.next_network == u32::MAX {
            return Err(RestoreError::NetworkIdExhausted);
        }
        if watermark > self.next_save {
            self.next_save = watermark;
        }

        let handle = self.entities.insert(record);
        self.save_to_handle.insert(save, handle);
        // Network IDs are re-issued at restore time, never serialized.
        let network = NetworkId(self.next_network);
        self.next_network += 1;
        self.network_to_handle.insert(network, handle);
        self.spawned_total += 1;
        Ok(handle)
    }

    /// Every live entity with its issued network ID and record, in no
    /// particular order (the observer API sorts by network ID). Read-only
    /// enumeration for world observation — it adds no stepping or binding
    /// path.
    pub fn live_entities(&self) -> Vec<(EntityHandle, NetworkId, EntityRecord)> {
        self.entities
            .iter()
            .filter_map(|(handle, record)| {
                self.network_id_of(handle)
                    .ok()
                    .map(|net| (handle, net, record.clone()))
            })
            .collect()
    }

    pub fn network_id_of(&self, handle: EntityHandle) -> Result<NetworkId, LookupError> {
        self.network_to_handle
            .iter()
            .find(|(_, h)| **h == handle)
            .map(|(id, _)| *id)
            .ok_or(LookupError::NotLive)
    }

    pub fn save_id_of(&self, handle: EntityHandle) -> Result<SaveId, LookupError> {
        self.save_to_handle
            .iter()
            .find(|(_, h)| **h == handle)
            .map(|(id, _)| *id)
            .ok_or(LookupError::NotLive)
    }

    /// Checked path from a wire identifier to a live handle.
    ///
    /// This is the only way a [`NetworkId`] or [`SaveId`] reaches entity
    /// storage; `Unbound` covers both "never issued" and "despawned".
    pub fn resolve_network(&self, id: NetworkId) -> Result<EntityHandle, LookupError> {
        self.network_to_handle
            .get(&id)
            .copied()
            .ok_or(LookupError::Unbound)
    }

    pub fn resolve_save(&self, id: SaveId) -> Result<EntityHandle, LookupError> {
        self.save_to_handle
            .get(&id)
            .copied()
            .ok_or(LookupError::Unbound)
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    pub fn spawned_total(&self) -> u64 {
        self.spawned_total
    }

    pub fn despawned_total(&self) -> u64 {
        self.despawned_total
    }
}

#[cfg(test)]
mod movement_diagnostics {
    use super::*;

    fn square() -> (World, EntityHandle) {
        let mut w = World::new();
        for x in 0..=1 {
            for y in 0..=1 { w.declare_tile(x, y, 0); }
        }
        let h = w.spawn(EntityKind::Player, (0, 0, 0)).unwrap();
        (w, h)
    }

    #[test]
    fn diagonal_requires_both_cardinal_paths() {
        let (mut w, h) = square();
        for (x, y, dir) in [
            (0, 0, Direction::East), (0, 0, Direction::South),
            (1, 0, Direction::South), (0, 1, Direction::East),
        ] { w.set_edge_open(x, y, 0, dir, true); }
        let received = [Some((0, 0)); WALK_CHUNKS];
        assert!(w.step_window_detailed(h, 1, 1, [1.5, 1.5, 0.0], &received, 0).is_ok());
        // Reset the entity and close one of the two paths.
        w.publish_replacement(h, (0, 0, 0));
        w.set_edge_open(1, 0, 0, Direction::South, false);
        assert!(w.step_window(h, 1, 1, [1.5, 1.5, 0.0], &received, 0).is_none());
        assert!(matches!(
            w.step_window_detailed(h, 1, 1, [1.5, 1.5, 0.0], &received, 0),
            Err(StepBlock::ClosedEdge { from: (1, 0, 0), .. })
        ));
    }

    #[test]
    fn all_zero_chunk_is_open_ground() {
        let mut w = World::new();
        w.import_chunk_walk_mask(0, 0, &[0u8; 64]).unwrap();
        for x in 0..8 {
            for y in 0..8 {
                assert!(w.tile_exists(x, y, 0));
                for dir in [Direction::North, Direction::East, Direction::South, Direction::West] {
                    assert_eq!(w.edge_open(x, y, 0, dir), Some(true), "{x},{y} {dir:?}");
                }
            }
        }
        let h = w.spawn(EntityKind::Player, (3, 0, 0)).unwrap();
        assert_eq!(w.step(h, Direction::East).unwrap().tile, (4, 0, 0));
        assert_eq!(w.step(h, Direction::South).unwrap().tile, (4, 1, 0));
    }
    #[test]
    fn zero_byte_reached_by_open_edge_is_open_ground() {
        // Like the 21-59 session: columns 0-1 of a nonzero chunk are all
        // zero, but the open ground beside them claims entry. The zero
        // tiles must flood-fill open, not become closed sinks.
        let mut w = World::new();
        let mut mask = [0u8; 64];
        for ly in 0..8 { for lx in 2..8 { mask[ly * 8 + lx] = 0x0f; } }
        w.import_chunk_walk_mask(0, 0, &mask).unwrap();
        assert_eq!(w.edge_open(1, 2, 0, Direction::East), Some(true));
        assert_eq!(w.edge_open(0, 2, 0, Direction::East), Some(true));
        let h = w.spawn(EntityKind::Player, (2, 2, 0)).unwrap();
        assert_eq!(w.step(h, Direction::West).unwrap().tile, (1, 2, 0));
        assert_eq!(w.step(h, Direction::West).unwrap().tile, (0, 2, 0));
        assert_eq!(w.step(h, Direction::East).unwrap().tile, (1, 2, 0));
    }
    #[test]
    fn interior_zero_tile_with_no_incoming_claim_stays_undeclared() {
        // A zero byte surrounded by nonzero tiles whose facing bits are
        // all clear is a genuine closed tile: the flood must not enter it.
        let mut w = World::new();
        let mut mask = [0x0f; 64];
        mask[9] = 0; // centre (1,1)
        mask[1] = 0x0b; // (1,0): south closed
        mask[17] = 0x0e; // (1,2): north closed
        mask[8] = 0x0d; // (0,1): east closed
        mask[10] = 0x07; // (2,1): west closed
        w.import_chunk_walk_mask(0, 0, &mask).unwrap();
        assert!(!w.tile_exists(1, 1, 0));
        let h = w.spawn(EntityKind::Player, (1, 0, 0)).unwrap();
        assert!(matches!(w.step(h, Direction::South), Err(StepError::NoTerrain { .. })));
    }
    #[test]
    fn open_ground_chunk_heals_inferred_ring_tile() {
        // District chunk (0,0) fully open; its south edge infers (7,8) as a
        // closed sink. Importing the all-zero chunk (0,1) must reopen it.
        let mut w = World::new();
        w.import_chunk_walk_mask(0, 0, &[0x0f; 64]).unwrap();
        for (cx, cy) in [(0, 1), (1, 0), (1, 1)] {
            w.import_chunk_walk_mask(cx, cy, &[0u8; 64]).unwrap();
        }
        let h = w.spawn(EntityKind::Player, (7, 8, 0)).unwrap();
        assert_eq!(w.step(h, Direction::North).unwrap().tile, (7, 7, 0));
        assert_eq!(w.step(h, Direction::South).unwrap().tile, (7, 8, 0));
        assert_eq!(w.step(h, Direction::East).unwrap().tile, (8, 8, 0));
    }
    #[test]
    fn occupied_source_tile_can_still_be_left() {
        let (mut w, h) = square();
        for (x, y, dir) in [
            (0, 0, Direction::East), (0, 0, Direction::South),
            (1, 0, Direction::South), (0, 1, Direction::East),
        ] { w.set_edge_open(x, y, 0, dir, true); }
        // A footprint on the tile the entity stands on must not pin it:
        // the destination is what matters for a crossing.
        w.set_footprint((9, 9), vec![(0, 0, 0)]);
        assert_eq!(w.step(h, Direction::East).unwrap().tile, (1, 0, 0));
        // Entering an occupied tile is still refused.
        w.publish_replacement(h, (0, 0, 0));
        w.set_footprint((9, 9), vec![(1, 0, 0)]);
        assert!(matches!(w.step(h, Direction::East), Err(StepError::ClosedEdge { .. })));
    }
    #[test]
    fn excluded_edge_and_height_mismatch_are_reported() {
        let (mut w, h) = square();
        for (x, y, dir) in [
            (0, 0, Direction::East), (0, 0, Direction::South),
            (1, 0, Direction::South), (0, 1, Direction::East),
        ] { w.set_edge_open(x, y, 0, dir, true); }
        let received = [Some((0, 0)); WALK_CHUNKS];
        let excluded = walk_bit(1, 1);
        assert!(matches!(
            w.step_window_detailed(h, 1, 1, [1.5, 1.5, 0.0], &received, excluded),
            Err(StepBlock::Excluded { .. })
        ));
        assert!(matches!(
            w.step_window_detailed(h, 1, 1, [1.5, 1.5, 0.25], &received, 0),
            Err(StepBlock::HeightMismatch { .. })
        ));
    }
}
