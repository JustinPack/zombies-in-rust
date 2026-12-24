//! Listener-free, single-owner player lifecycle: one owner-admission
//! path for first entry, in-process reconnect, and cold rejoin.
//!
//! [`Application`] composes the prepared-world bootstrap, the session
//! registry, and the checkpoint store. **Startup and admission are
//! separate**: `fresh`/`resume` never admit a peer — they only create or
//! open the store and make the world (and, on cold startup, the restored
//! player) available. Every connection, including a returning one, then
//! passes [`Application::admit`], which applies the **same explicit
//! authorization decision for the configured owner** before activation.
//!
//! # Admission handles
//!
//! `admit` issues an **opaque, instance-scoped** [`Admission`]; every
//! owner operation — frame handling, scene reads, checkpoint, correction
//! acceptance, disconnect — requires it. There is no raw-ID bypass on
//! [`Application`]: session IDs and generations are private to the handle
//! and verified against this instance's registry (liveness plus exact
//! generation) before any effect. A foreign or ended admission produces
//! no scene data and no mutation, even when its endpoint and local ID
//! values match a live admission.
//!
//! # Ownership model
//!
//! Multi-principal prototype: the local operator configures a set of
//! trusted [`OwnerId`] principals at startup — independent of peer
//! address, session, and save ID. Admission takes a peer **route** plus a
//! **trusted authorization outcome** ([`Authorization`]) supplied by the
//! authorizer — never an identity claim from a frame. Each principal's
//! player is spawned **once**, on that principal's first authorized
//! activation, and is kept across connections: a principal may reconnect
//! from a **different route** after disconnect, and after a cold startup
//! the restored players are rebound to their principals. A principal
//! cannot hold two live sessions; a **different** principal activates
//! independently (two players share one authoritative world, each
//! controlling their own entity and save). A principal outside the
//! trusted configuration can never gain control, even by using a
//! configured principal's old address. The operator-supplied configuration
//! is **not** account authentication.
//!
//! # One authoritative world
//!
//! The application composes the scheduler: a single [`Simulation`] owns
//! the authoritative [`World`](crate::world::World), the server-controlled
//! actor registry, and the checked 100 ms clock. Movement reports, NPC
//! steps, correction freshness checks, and player checkpoints all observe
//! that one world; mutable world access stays private to the application
//! (only read-only [`Application::world`] is public). The server-side NPC
//! lifecycle — spawn on known terrain, set or replace a standing cardinal
//! intent, retire — goes through the existing scheduler and
//! `World::step`; it never steers, registers, or despawns the owner's
//! player, and a stale actor handle can never affect a slot replacement.
//!
//! # Empty-world timing
//!
//! [`Application::advance`] takes injected elapsed milliseconds and an
//! [`EmptyWorldPolicy`]. **Pause** counts *active in-world players* (live,
//! in-world, bound sessions — not retained entities): while empty, the
//! injected time is discarded but the scheduler's partial tick is
//! preserved, as in the read-only baseline's clock. **Run** lets NPCs
//! advance without any session. The scheduler's checked catch-up limits
//! are preserved (every rejection happens before mutation). Correction
//! cooldowns keep using their own injected monotonic time — never paused
//! simulation time.
//!
//! # Correction boundary
//!
//! Each application owns **one** bounded [`CorrectionSink`], fresh at
//! startup (a cold restart's sink is empty — accepted entries never
//! cross it). Two narrow operations delegate to the outbox:
//! [`Application::accept_correction`] injects time, and
//! [`Application::attempt_front`] offers the front item **in place** with
//! a borrowed offer whose route is resolved from the item's original
//! session. There is no second queue, no retry loop, and no address-based
//! rerouting; the session registry stays private to mutation. A checked
//! offer is **not** delivery.
//!
//! # Play, save, disconnect
//!
//! Movement is routed through the existing
//! [`process_frame_for_connection`](crate::outbox) dispatch unchanged.
//! A checkpoint resolves the **current owner's bound player**, reads the
//! world-assigned `SaveId` and the authoritative tile from the world
//! (never caller coordinates), and uses the existing world-backed writer,
//! which upserts one row per `SaveId` and reports success only after its
//! transaction commits (returning a fresh commit sequence).
//! `disconnect` ends the session and releases the slot; it neither saves
//! nor despawns the player.
//!
//! # Cold startup
//!
//! `resume` opens an existing store, bootstraps a fresh world, and
//! restores the operator-selected, world-issued `SaveId`. It keeps the
//! missing-checkpoint, non-player-record, and unsupported-tile refusals
//! and never silently spawns at the default. It admits no peer; the
//! caller then admits the owner through the same `admit` path.
//!
//! For a future **file** loader, the SHA-256 trailer that follows the
//! patch body must be verified before the body is trusted; object-state
//! bytes are separate from the compressed chunk payload and are skipped
//! (not interpreted) by the record parser.

use std::collections::HashMap;
type Tile = (i32, i32, i32);
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::outbox::{
    AcceptOutcome, Attempt, CorrectionSink, DispatchError, MovementStatus, NativeSend,
    OfferedFrame, ProcessedFrame, accept_correction, dispatch,
};
use crate::persistence::{CheckpointStore, StoreError};
use crate::player::MovementPolicy;
use crate::prepared_terrain::{
    BootstrapError, FINGERPRINT_LEN, PREPARED_SPAWN, bootstrap_prepared_world,
};
use crate::session::{PeerAddr, RejectReason, SessionId, SessionServer};
use crate::simulation::{
    ActorOutcome, AdvanceError, PursuitOutcome, RecoveryOutcome, Simulation, TickReport,
};
use crate::world::{
    Direction, EntityHandle, EntityKind, GateError, GateHandle, NetworkId, SaveId, World,
};

/// The capacity of the application's single bounded correction sink. A
/// stand-in for a future transport's send capacity; bounded like every
/// other queue in this project.
pub const CORRECTION_SINK_CAPACITY: usize = 4;

/// A typed principal identity, independent of peer address, session, and
/// save ID. Configured by the local operator at startup; not an account
/// system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OwnerId(pub u64);

/// The **trusted** outcome of an authorization decision, supplied by the
/// authorizer. Never derived from frame contents or any identity claim
/// inside a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authorization {
    /// The authorizer identified this principal.
    Principal(OwnerId),
    /// The authorizer refused (bad credentials, unknown principal, ...).
    Denied,
}

/// A server-controlled non-player actor: an **opaque, instance-scoped**
/// token. Handles are only ever produced by this application's
/// [`Application::spawn_actor`]; control operations verify the instance
/// before resolving, so a handle from one application instance can never
/// be used against another — the underlying slot generation protects
/// reuse only within one world. Within one instance, a stale handle fails
/// to resolve exactly like the entity handle it carries, so a retired
/// actor's handle can never affect its slot replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActorHandle {
    instance: InstanceId,
    entity: EntityHandle,
}

/// A server-controlled **pursuer**: an opaque, instance-scoped token from
/// [`Application::spawn_pursuer`]. The simulation — not the host — chooses
/// its direction every tick, through the same authoritative movement path
/// as every other actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PursuerHandle {
    instance: InstanceId,
    entity: EntityHandle,
}

/// The identity of one [`Application`] instance (one world, one store
/// pairing, one admission history). Fresh at every startup; a change
/// cursor is only valid for the instance that issued it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanceId(pub u64);

impl InstanceId {
    /// **Non-wrapping** instance allocation: refuses once the counter is
    /// exhausted instead of wrapping to a value that could collide with a
    /// live instance. Unreachable in any observable reality (2^64
    /// startups); the refusal is explicit rather than silent.
    fn next() -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .ok()
            .map(Self)
    }
}

/// The empty-world policy for [`Application::advance`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyWorldPolicy {
    /// Run when empty: NPCs advance even without any session.
    Run,
    /// Pause when empty: while no **active in-world player** exists (a
    /// live, in-world, bound session — not a retained entity), the
    /// injected elapsed time is discarded but the scheduler's partial tick
    /// is preserved, as in the read-only baseline's clock.
    Pause,
}

/// Why an actor spawn was refused. Nothing is spawned on refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorSpawnError {
    /// The tile has no terrain: actors spawn on known terrain only.
    TileNotKnown((i32, i32, i32)),
    /// The world's ID counters were exhausted; no entity was created.
    IdExhausted,
}

/// Why an actor control operation (intent, retire) was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorControlError {
    /// The handle belongs to a different application instance: its slot
    /// generation protected reuse within one world, not use against
    /// another.
    ForeignInstance,
    /// The handle does not resolve: the actor was retired, or the slot
    /// was replaced. A stale handle never affects a replacement.
    NotLive,
    /// The handle names the owner's player: NPC operations never steer,
    /// register, or despawn it.
    OwnerPlayer,
}

/// The bounded capacity of the change history, kept **separate** from the
/// correction sink. Once exceeded, the oldest changes are evicted; a
/// cursor older than the retained history has a gap and is resynchronised.
pub const CHANGE_HISTORY_CAPACITY: usize = 64;

/// One ordered change in the authoritative world, published exactly once
/// per successful mutation:
///
/// - a **spawn** when an activation or an actor spawn succeeds (a
///   reconnect to the retained player is **not** a spawn);
/// - a **move** for every successful movement — a blocked step is **not**
///   a move, and one advance running several ticks preserves every
///   intermediate NPC position as its own change;
/// - a **despawn** when an actor is retired (the scheduler's later `Gone`
///   for that retirement is **not** a second despawn).
///
/// An application-visible gate reference: **opaque and instance-scoped**.
/// The underlying world handle is private, and every command, receipt,
/// snapshot entry, and change carrying a gate reference is verified
/// against this instance before any effect. References survive
/// reconnects (they name a world gate, not an admission); a reference
/// from another instance can never act here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GateRef {
    instance: InstanceId,
    handle: GateHandle,
}

/// What a gate installation produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstalledGate {
    /// The opaque, instance-scoped reference to the gate.
    pub gate: GateRef,
    /// `false` when the pair already had a gate: both orientations
    /// identify the same gate, and an existing gate is never reset.
    pub created: bool,
    /// Canonical endpoints (`a <= b` lexicographically).
    pub a: (i32, i32, i32),
    pub b: (i32, i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldChange {
    Spawn {
        network_id: NetworkId,
        kind: EntityKind,
        tile: (i32, i32, i32),
    },
    Move {
        network_id: NetworkId,
        from: (i32, i32, i32),
        to: (i32, i32, i32),
    },
    /// A pursuer's contact downed a player: published once, so every
    /// observer sees the downing in the shared scene.
    Downed {
        network_id: NetworkId,
        tile: (i32, i32, i32),
    },
    /// A downed player was lifted by another live, non-downed player
    /// standing on their tile at a tick: published once.
    Recovered {
        network_id: NetworkId,
        tile: (i32, i32, i32),
        rescuer: NetworkId,
    },
    Despawn {
        network_id: NetworkId,
        kind: EntityKind,
        tile: (i32, i32, i32),
    },
    /// A host installed a gate: recorded once, initially closed, so a
    /// resync reconstructs the passage correctly.
    GateInstalled {
        gate: GateRef,
        a: (i32, i32, i32),
        b: (i32, i32, i32),
    },
    /// A gate's **actual** state transition, recorded once. A repeated
    /// state change publishes nothing.
    GateStateChanged { gate: GateRef, open: bool },
    /// A host retired a gate: recorded once with the canonical
    /// endpoints, so a resync reconstructs that the passage no longer
    /// exists. The terrain is unchanged; the baked mask decides again.
    GateRemoved {
        gate: GateRef,
        a: (i32, i32, i32),
        b: (i32, i32, i32),
    },
}

/// A reader's position in the change history. Valid only for the
/// application **instance** and **admission** (generation) that issued
/// it; opaque to callers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeCursor {
    instance: InstanceId,
    generation: u64,
    sequence: u64,
}

/// One observed entity in a snapshot, in deterministic `NetworkId` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedEntity {
    pub network_id: NetworkId,
    pub kind: EntityKind,
    pub tile: (i32, i32, i32),
    /// The transient downed condition, read from the world at snapshot
    /// time. Not checkpointed: a cold restart restores players at their
    /// saved tiles, never downed.
    pub downed: bool,
}

/// The initial world view: the simulation tick plus every live player and
/// NPC (read from the world, not the actor registry — which excludes
/// inert NPCs and can include a retired intent until the next tick), with
/// the cursor for subsequent deltas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObserverSnapshot {
    pub instance: InstanceId,
    pub tick: u64,
    pub entities: Vec<ObservedEntity>,
    /// Installed gates with their location and state, in deterministic
    /// install order — enough for a resync to reconstruct the passage.
    pub gates: Vec<ObservedGate>,
    pub cursor: ChangeCursor,
}

/// One observed gate: location (canonical endpoints) and state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedGate {
    pub gate: GateRef,
    pub a: (i32, i32, i32),
    pub b: (i32, i32, i32),
    pub open: bool,
}

/// What [`Application::changes`] returns to an authorised reader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeFeed {
    /// The ordered changes after the cursor, plus the reader's new cursor.
    Delta {
        changes: Vec<WorldChange>,
        cursor: ChangeCursor,
    },
    /// A fresh snapshot: the cursor was not valid for this instance and
    /// admission, retained history has a gap, or the cursor is from the
    /// future.
    Resync(ObserverSnapshot),
}

/// What an owner's gate state request produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateReceipt {
    pub gate: GateRef,
    /// The gate's state after the call.
    pub open: bool,
    /// `true` only when an **actual** transition happened — a repeated
    /// state change publishes nothing and reports `false`.
    pub changed: bool,
    /// The player's **authoritative** endpoint tile at request time —
    /// read from the world, never caller-supplied.
    pub tile: (i32, i32, i32),
}

/// Why a gate state request was refused. A refusal publishes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateApplicationError {
    /// The presented admission is not current for this instance.
    StaleAdmission,
    /// The session holds no bound entity.
    NotInWorld,
    /// The gate reference belongs to a different application instance:
    /// it can never act here, even against a same-shaped replacement.
    ForeignInstance,
    /// The gate was retired or never issued by this world.
    UnknownGate,
    /// The player's authoritative tile is not an endpoint of the gate:
    /// the desired state may only be set from an endpoint.
    NotAtEndpoint((i32, i32, i32)),
}

/// Why a gate retirement was refused. A refusal publishes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateRetireError {
    /// The gate reference belongs to a different application instance.
    ForeignInstance,
    /// The gate was retired or never issued by this world.
    UnknownGate,
}

/// Why a scene operation was refused: the presented admission is not
/// current for this application instance — foreign (a different instance)
/// or ended (disconnected or superseded). A stale admission receives
/// **no scene data**, even when its endpoint and local ID values happen
/// to match a live admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneError {
    StaleConnection,
}

/// Why an admission-requiring operation was refused: the admission is not
/// current for this application instance — **foreign** (issued by a
/// different instance) or **ended** (disconnected or superseded). No scene
/// data and no mutation result from such an operation, even when the
/// endpoint and local ID values happen to match a live admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaleAdmission;

/// An **opaque, instance-scoped** handle to one authorized admission.
/// Issued only by [`Application::admit`]; every operation that touches the
/// owner's session — frame handling, scene reads, checkpoint, correction
/// acceptance, disconnect — requires it. There is **no raw-ID bypass**:
/// the underlying session ID and generation are private, verified against
/// this instance's registry (liveness plus generation) before any effect,
/// so a foreign or ended admission cannot act here even when its endpoint
/// and local ID values match a live admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Admission {
    instance: InstanceId,
    sid: SessionId,
    generation: u64,
}

/// The bounded, append-only-in-order change history. Separate from the
/// correction sink; eviction is explicit and observable as a gap.
#[derive(Clone, Debug)]
struct ChangeLog {
    entries: std::collections::VecDeque<(u64, WorldChange)>,
    next_sequence: u64,
    /// Set once the last representable sequence has been published: the
    /// history can no longer represent further changes, so the instance
    /// switches to **snapshot-only** (every poll returns a current
    /// Resync). Non-wrapping: the sequence never recycles.
    exhausted: bool,
}

impl ChangeLog {
    fn new() -> Self {
        Self {
            entries: std::collections::VecDeque::new(),
            next_sequence: 0,
            exhausted: false,
        }
    }

    /// Publish one change with a fresh sequence number. The sequence is
    /// **non-wrapping**: every value `0..=u64::MAX` is assignable exactly
    /// once; after the last one is published the log is exhausted and
    /// further publishing stops — retained entries remain readable, no
    /// change is ever misnumbered, and the application switches that
    /// instance to snapshot-only so an empty delta can never stand for
    /// "nothing changed" while the world moves on.
    fn publish(&mut self, change: WorldChange) {
        if self.exhausted {
            // Snapshot-only from here: the world may still mutate, but
            // the history can no longer represent it.
            return;
        }
        self.entries.push_back((self.next_sequence, change));
        match self.next_sequence.checked_add(1) {
            Some(next) => self.next_sequence = next,
            // The last representable sequence was just published.
            None => self.exhausted = true,
        }
        while self.entries.len() > CHANGE_HISTORY_CAPACITY {
            self.entries.pop_front();
        }
    }

    /// The oldest retained sequence number, or `None` when empty.
    fn oldest(&self) -> Option<u64> {
        self.entries.front().map(|(s, _)| *s)
    }

    /// The retained changes with sequence >= `from`, in order.
    fn range(&self, from: u64) -> Vec<WorldChange> {
        self.entries
            .iter()
            .filter(|(s, _)| *s >= from)
            .map(|(_, c)| *c)
            .collect()
    }
}

/// What an authorized activation produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivationReceipt {
    /// The opaque, instance-scoped admission handle. Every owner
    /// operation — frames, scene reads, checkpoint, correction acceptance,
    /// disconnect — requires it; raw session IDs and generations are not
    /// accepted anywhere on [`Application`].
    pub admission: Admission,
    /// The owner's player — spawned on first activation, rebound on
    /// reconnect, restored-and-rebound after cold startup.
    pub entity: EntityHandle,
    /// The world slot allocated for the session.
    pub slot: usize,
    /// The player's **authoritative current tile** at activation — the
    /// prepared spawn on first activation, the saved position on a
    /// reconnect or rejoin.
    pub tile: (i32, i32, i32),
}

/// Why an admission was refused. `NotPrincipal` and
/// `PrincipalAlreadyActive` create no session; the authorization and
/// activation refusals release any session the attempt created and leave
/// every principal's retained player intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmissionError {
    /// The authorizer identified a principal outside the trusted host
    /// configuration: refused before any session exists, regardless of
    /// the route used or registry capacity — an untrusted principal
    /// never gains control, even from a trusted principal's old address.
    NotPrincipal,
    /// This principal already holds a live session (a reconnect before
    /// disconnect). A different principal is unaffected: each principal
    /// activates independently.
    PrincipalAlreadyActive,
    /// The connection itself was refused (ID exhaustion, ...).
    Connect(RejectReason),
    /// The explicit authorization decision was refused; the registry
    /// terminated the session.
    NotAuthorized(RejectReason),
    /// First activation, and the world has no terrain at the prepared
    /// spawn: no slot or entity was allocated.
    NoTerrainAtSpawn,
    /// Activation after authorization was refused (slot exhaustion or
    /// bind failure); the session was terminated and no entity was left
    /// behind by this attempt.
    Activation(RejectReason),
    /// The world's ID counters were exhausted during activation; the
    /// session was terminated and no entity remains.
    IdExhausted,
}

/// Why a checkpoint was refused.
#[derive(Debug)]
pub enum CheckpointError {
    /// The presented admission is not current for this instance (foreign
    /// or ended): no mutation, no save.
    StaleAdmission,
    /// The session has no bound entity (it never activated, or already
    /// disconnected).
    NotInWorld,
    /// The bound entity is not the current owner's player: only the
    /// owner's bound player is checkpointed.
    NotOwnerPlayer,
    /// The store writer refused or failed; the store's own transaction
    /// semantics decide whether anything landed (a failed commit leaves
    /// the previous checkpoint intact).
    Store(StoreError),
}

/// What a committed checkpoint produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckpointReceipt {
    /// The server-selected save ID: the one the world issued for the
    /// owner's player. This is the ID a cold startup must be given. The
    /// store **upserts one row per `SaveId`**; a later checkpoint of the
    /// same player replaces that row.
    pub save: SaveId,
    /// A fresh commit sequence number from the store's writer.
    pub seq: i64,
    /// The **authoritative** tile read from the world at checkpoint time
    /// — never coordinates supplied by the caller.
    pub tile: (i32, i32, i32),
}

/// What a cold startup restored (it admits no peer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoredPlayer {
    /// The trusted principal this player belongs to.
    pub principal: OwnerId,
    /// The operator-selected, world-issued save ID that was restored.
    pub save: SaveId,
    /// The restored player entity, unbound until the principal is
    /// admitted.
    pub entity: EntityHandle,
    /// The authoritative tile from the committed checkpoint.
    pub tile: (i32, i32, i32),
}

/// Why a fresh startup was refused.
#[derive(Debug)]
pub enum FreshError {
    /// The patch body failed the prepared-terrain bootstrap.
    Bootstrap(BootstrapError),
    /// The store creation was refused (the path already holds a file,
    /// ...).
    Store(StoreError),
    /// The instance-ID space is exhausted: allocation refused rather than
    /// wrapping to a collidable value. Unreachable in any observable
    /// reality.
    InstanceIdExhausted,
    /// The trusted host configuration named no principal.
    NoPrincipals,
}

/// Why a cold startup was refused.
#[derive(Debug)]
pub enum ResumeError {
    /// The patch body failed the prepared-terrain bootstrap.
    Bootstrap(BootstrapError),
    /// No checkpoint exists for the requested save ID.
    MissingCheckpoint(SaveId),
    /// The stored record is not a player; the restore is refused — never
    /// silently spawned at the prepared spawn instead.
    NonPlayerRecord {
        /// The save ID whose record was not a player.
        save: SaveId,
        /// The kind actually stored.
        kind: EntityKind,
    },
    /// The restored tile has no terrain in the freshly bootstrapped
    /// world: the restore is refused — never silently spawned at the
    /// prepared spawn instead.
    UnsupportedTile {
        /// The save ID whose tile was unsupported.
        save: SaveId,
        /// The tile the record pointed at.
        tile: (i32, i32, i32),
    },
    /// The store refused the restore for its own reasons (corrupt row,
    /// restore conflict, ...).
    Store(StoreError),
    /// The instance-ID space is exhausted: allocation refused rather than
    /// wrapping to a collidable value. Unreachable in any observable
    /// reality.
    InstanceIdExhausted,
    /// The recovery configuration names the same principal twice.
    DuplicatePrincipal(OwnerId),
    /// The recovery configuration named no principal.
    NoRecoveries,
}

/// The composed application: one world, one session registry, one
/// checkpoint store, one configured owner.
pub struct Application {
    /// The scheduler: owns the **single authoritative world**, the
    /// server-controlled actor registry, and the checked clock.
    sim: Simulation,
    sessions: SessionServer,
    store: CheckpointStore,
    /// The trusted host configuration: the principals admitted on this
    /// instance. Admission identifies a principal by this typed ID —
    /// never by the route used; the configuration is supplied by the
    /// local operator and is not account authentication.
    principals: Vec<OwnerId>,
    /// Each principal's player, kept across connections: spawned on the
    /// first authorized activation (or cold restore), rebound — never
    /// respawned — on reconnect. Distinct principals control distinct
    /// entities.
    players: HashMap<OwnerId, EntityHandle>,
    /// Which principal each live session was admitted as (maintained by
    /// `admit`/`disconnect`; the registry stays private to mutation).
    session_principal: HashMap<SessionId, OwnerId>,
    /// The application's single bounded correction sink, fresh at
    /// startup: accepted entries never cross a cold restart.
    sink: CorrectionSink,
    /// This instance's identity: cursors and actor handles are only valid
    /// for the instance that issued them.
    instance: InstanceId,
    /// The bounded change history for the observer API — separate from
    /// the correction sink.
    changes: ChangeLog,
}

impl core::fmt::Debug for Application {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Application")
            .field("world", &"<authoritative world>")
            .field("live_sessions", &self.sessions.live_sessions())
            .field("players", &self.players.len())
            .field("actors", &self.sim.actor_count())
            .field("corrections_queued", &self.sink.len())
            .finish()
    }
}

impl Application {
    /// Fresh startup: bootstrap the prepared world and **create** a new
    /// store at `db_path`. Admits no peer — the owner must be admitted
    /// through [`Application::admit`].
    pub fn fresh(
        body: &[u8],
        fingerprint: &[u8; FINGERPRINT_LEN],
        db_path: impl AsRef<Path>,
        principals: &[OwnerId],
    ) -> Result<Self, FreshError> {
        if principals.is_empty() {
            return Err(FreshError::NoPrincipals);
        }
        let prepared =
            bootstrap_prepared_world(body, fingerprint).map_err(FreshError::Bootstrap)?;
        // Reserve the instance ID AFTER terrain validation but BEFORE the
        // store exists: a refused fresh startup never leaves a new
        // database behind. An unused ID on store failure is fine; no
        // cleanup-by-deletion is needed.
        let instance = InstanceId::next().ok_or(FreshError::InstanceIdExhausted)?;
        let store = CheckpointStore::create(db_path).map_err(FreshError::Store)?;
        // Deduplicate the trusted configuration (a repeated principal is
        // harmless: one retained player per principal).
        let mut seen = Vec::with_capacity(principals.len());
        for p in principals {
            if !seen.contains(p) {
                seen.push(*p);
            }
        }
        Ok(Self {
            sim: Simulation::new(prepared.world),
            sessions: SessionServer::new(4),
            store,
            principals: seen,
            players: HashMap::new(),
            session_principal: HashMap::new(),
            sink: CorrectionSink::new(CORRECTION_SINK_CAPACITY),
            instance,
            changes: ChangeLog::new(),
        })
    }

    /// Unified admission: the **same** path for first entry, in-process
    /// reconnect (from any route), and post-cold-startup activation.
    ///
    /// Order: the **trusted authorization outcome** identifies the
    /// principal — a different principal is refused before any session
    /// exists, regardless of the route used; then, while a controller is
    /// live, **any** second activation is refused from any route; then the
    /// connection is made on the supplied route — owner identity is
    /// independent of routing; then the registry authorization check; then
    /// activation. Activation **rebinds the existing owner player** when
    /// one is live — the player is kept across disconnects — and spawns it
    /// exactly once otherwise, gated on terrain at the prepared spawn. No
    /// failure path leaves a slot or an entity behind: a freshly spawned
    /// but unbound entity is despawned, a rebound player is never
    /// despawned.
    pub fn admit(
        &mut self,
        route: PeerAddr,
        authorization: Authorization,
    ) -> Result<ActivationReceipt, AdmissionError> {
        // 1. Trusted authorization identifies the principal. Never a
        //    claim from a frame: a principal outside the trusted host
        //    configuration is refused before any session exists, from
        //    any route — a rival cannot gain control by presenting a
        //    trusted principal's old address. A Denied decision claims
        //    no principal and is refused by the registry below.
        let claimed = match authorization {
            Authorization::Principal(id) if self.principals.contains(&id) => Some(id),
            Authorization::Principal(_) => return Err(AdmissionError::NotPrincipal),
            Authorization::Denied => None,
        };

        // 2. A principal cannot hold two live sessions; a DIFFERENT
        //    principal may activate independently, on any route.
        if let Some(p) = claimed
            && self
                .session_principal
                .iter()
                .any(|(sid, q)| *q == p && self.sessions.state_of(*sid).is_some())
        {
            return Err(AdmissionError::PrincipalAlreadyActive);
        }

        // 3. Connection on the supplied route: principal identity is
        //    independent of routing, so a principal may reconnect from a
        //    different port.
        let (sid, generation) = self
            .sessions
            .connect(route)
            .map_err(|reason| match reason {
                RejectReason::DuplicatePeer => AdmissionError::PrincipalAlreadyActive,
                other => AdmissionError::Connect(other),
            })?;

        // 4. Registry authorization: a refusal terminates the session.
        //    A Denied decision reaches the registry without a claimed
        //    principal and is refused here.
        if let Err(reason) = self.sessions.authenticate(sid, claimed.is_some()) {
            return Err(AdmissionError::NotAuthorized(reason));
        }
        // Past this point a principal is always claimed: the registry
        // refused every Denied decision above.
        let principal = claimed.expect("Denied was refused by the registry above");

        // 5. Activation: rebind this principal's kept player, or spawn
        //    once. Each principal controls its own entity.
        let mut spawned_now = false;
        let entity = match self.players.get(&principal).copied() {
            Some(handle) if self.sim.world().resolve(handle).is_some() => handle,
            _ => {
                // First authorized activation: terrain-gated spawn.
                if !self.sim.world().tile_exists(
                    PREPARED_SPAWN.0,
                    PREPARED_SPAWN.1,
                    PREPARED_SPAWN.2,
                ) {
                    let _ = self.sessions.kick(sid); // live on this path
                    return Err(AdmissionError::NoTerrainAtSpawn);
                }
                match self
                    .sim
                    .world_mut()
                    .spawn(EntityKind::Player, PREPARED_SPAWN)
                {
                    Ok(handle) => {
                        self.players.insert(principal, handle);
                        spawned_now = true;
                        handle
                    }
                    Err(_) => {
                        let _ = self.sessions.kick(sid); // live on this path
                        return Err(AdmissionError::IdExhausted);
                    }
                }
            }
        };

        // 5. Slot and exclusive bind. A bind failure on a freshly spawned
        //    entity despawns it; a rebound player is never despawned.
        let slot = match self.sessions.enter_world(sid) {
            Ok(slot) => slot,
            Err(reason) => {
                if spawned_now {
                    self.players.remove(&principal);
                    self.sim.world_mut().despawn(entity);
                }
                let _ = self.sessions.kick(sid); // live on this path
                return Err(AdmissionError::Activation(reason));
            }
        };
        if let Err(reason) = self.sessions.bind_entity(sid, entity) {
            if spawned_now {
                self.players.remove(&principal);
                self.sim.world_mut().despawn(entity);
            }
            let _ = self.sessions.kick(sid); // live on this path
            return Err(AdmissionError::Activation(reason));
        }
        // Record which principal this session was admitted as.
        self.session_principal.insert(sid, principal);

        let tile = self
            .sim
            .world()
            .resolve(entity)
            .map(|record| record.tile)
            .unwrap_or(PREPARED_SPAWN);
        // Publish the first-activation spawn exactly once, after success:
        // a reconnect to the retained player is not a spawn, and a failed
        // activation never published anything.
        if spawned_now && let Ok(network_id) = self.sim.world().network_id_of(entity) {
            self.changes.publish(WorldChange::Spawn {
                network_id,
                kind: EntityKind::Player,
                tile,
            });
        }
        Ok(ActivationReceipt {
            admission: Admission {
                instance: self.instance,
                sid,
                generation,
            },
            entity,
            slot,
            tile,
        })
    }

    /// Route one application frame through the existing connection
    /// dispatch. The opaque admission is verified first — instance, then
    /// liveness plus generation — and the frame is applied exactly once
    /// with the resolved trusted session. A foreign or ended admission is
    /// refused **before any mutation**, reported as an unknown-or-stale
    /// connection, even when its endpoint and local ID values match a
    /// live admission.
    pub fn handle_frame(
        &mut self,
        admission: &Admission,
        frame: &[u8],
        now_ms: u64,
    ) -> Result<ProcessedFrame, DispatchError> {
        self.handle_movement(admission, frame, now_ms, MovementPolicy::Cardinal)
    }

    pub fn handle_movement(
        &mut self,
        admission: &Admission,
        frame: &[u8],
        now_ms: u64,
        policy: MovementPolicy,
    ) -> Result<ProcessedFrame, DispatchError> {
        let sid = self
            .verify_admission(admission)
            .map_err(|_| DispatchError::UnknownOrStaleConnection)?;
        let Some(addr) = self.sessions.peer_of(sid).cloned() else {
            return Err(DispatchError::UnknownOrStaleConnection);
        };
        let processed = dispatch(
            self.sim.world_mut(),
            &mut self.sessions,
            &addr,
            admission.generation,
            frame,
            now_ms,
            policy,
        )?;
        // A successful move publishes exactly once; a blocked step is not
        // a move, and a replay no-op publishes nothing.
        if let MovementStatus::Moved { from, to } = processed.status
            && let Some(entity) = self.sessions.entity_of(sid)
            && let Ok(network_id) = self.sim.world().network_id_of(entity)
        {
            self.changes.publish(WorldChange::Move {
                network_id,
                from,
                to,
            });
        }
        Ok(processed)
    }

    /// Checkpoint the **current owner's bound player**. The save ID and
    /// tile come from the world — the server selects them; caller-
    /// supplied coordinates play no part. The store upserts one row per
    /// `SaveId` and returns a fresh commit sequence; success is reported
    /// only after the transaction commits.
    pub fn checkpoint(
        &mut self,
        admission: &Admission,
    ) -> Result<CheckpointReceipt, CheckpointError> {
        self.commit_player(admission, None)
    }

    /// The stock host can persist its server-issued character only at first
    /// entry, in the same transaction as the owner position.
    pub fn commit_player(
        &mut self,
        admission: &Admission,
        starter: Option<&[u8]>,
    ) -> Result<CheckpointReceipt, CheckpointError> {
        let (owner, entity, save, tile) = self.player_binding(admission)?;
        let seq = match starter {
            Some(body) => self
                .store
                .first_entry(self.sim.world(), entity, owner, body),
            None => self.store.checkpoint_entity(self.sim.world(), entity),
        }
        .map_err(CheckpointError::Store)?;
        Ok(CheckpointReceipt { save, seq, tile })
    }

    // A replacement occupies the existing save and entity. Only a successful
    // compare-and-swap of the old character AND its position permits relocation.
    pub fn replace_at(
        &mut self,admission:&Admission,expected:Tile,target:Tile,prior:&[u8],body:&[u8],
    )->std::io::Result<()> {
        let invalid=||std::io::Error::other("stale replacement binding");
        let (owner,entity,save,tile)=self.player_binding(admission).map_err(|_|invalid())?;
        let world=self.sim.world();
        if tile!=expected || !world.tile_exists(target.0,target.1,target.2)
            || world.on_stairs(target) || world.occupied(target)
            || world.live_entities().iter().any(|(other,_,row)|*other!=entity && row.tile==target)
        {return Err(invalid())}
        self.store.commit_replacement(save,owner,expected,target,prior,body)
            .map_err(|_|std::io::Error::other("replacement checkpoint refused"))?;
        self.sim.world_mut().publish_replacement(entity,target);
        Ok(())
    }

    fn player_binding(
        &self,
        admission: &Admission,
    ) -> Result<(OwnerId, EntityHandle, SaveId, Tile), CheckpointError> {
        let sid = self
            .verify_admission(admission)
            .map_err(|_| CheckpointError::StaleAdmission)?;
        let entity = self
            .sessions
            .entity_of(sid)
            .ok_or(CheckpointError::NotInWorld)?;
        // Only this session's own principal's retained player: each
        // principal checkpoints its own entity and save.
        let owner = *self
            .session_principal
            .get(&sid)
            .filter(|p| self.players.get(p) == Some(&entity))
            .ok_or(CheckpointError::NotOwnerPlayer)?;
        let save = self
            .sim
            .world()
            .save_id_of(entity)
            .map_err(|_| CheckpointError::Store(StoreError::MissingSaveBinding))?;
        let tile = self
            .sim
            .world()
            .resolve(entity)
            .map(|record| record.tile)
            .ok_or(CheckpointError::Store(StoreError::EntityNotLive))?;
        Ok((owner, entity, save, tile))
    }

    /// Both reservation and completion require the same live character
    /// on the server-defined interaction tile. Never trust a wire player ID.
    pub fn can_access(
        &self,
        admission: &Admission,
        principal: OwnerId,
        access: Tile,
    ) -> bool {
        self.player_binding(admission)
            .is_ok_and(|(owner, _, _, tile)| owner == principal && tile == access)
    }
    /// Resolve the live generation, retained character and save together
    /// before inventory paths use an owner to select control records.
    pub fn owns_inventory(&self, admission: &Admission, principal: OwnerId) -> bool {
        self.player_binding(admission).is_ok_and(|(owner, _, _, _)| owner == principal)
    }
    pub fn active_character<'a>(
        &self, admission: &Admission, principal: OwnerId, prior: &'a [u8], next: &'a [u8],
    ) -> Option<crate::persistence::stock::ActiveCharacter<'a>> {
        let (owner, _, save, _) = self.player_binding(admission).ok()?;
        (owner == principal).then_some(crate::persistence::stock::ActiveCharacter {
            owner, save, prior, next,
        })
    }
    pub fn trading_players(
        &self,
        admissions: [Admission; 2],
    ) -> Option<[(OwnerId, SaveId); 2]> {
        let (a, ha, sa, ta) = self.player_binding(&admissions[0]).ok()?;
        let (b, hb, sb, tb) = self.player_binding(&admissions[1]).ok()?;
        let w = self.world();
        (a != b && sa != sb && !w.is_downed(ha) && !w.is_downed(hb) && w.trade_reachable(ta, tb))
            .then_some([(a, sa), (b, sb)])
    }
    pub fn trade_items(
        &mut self,
        admissions: [Admission; 2],
        catalog: &[crate::persistence::items::Location],
        items: &[crate::persistence::items::Location],
    ) -> std::io::Result<()> {
        let players = self
            .trading_players(admissions)
            .ok_or_else(|| std::io::Error::other("stale trade admissions"))?;
        self.store
            .exchange_items(players, catalog, items)
            .map_err(|e| std::io::Error::other(format!("inventory exchange: {e:?}")))
    }
    pub fn equip_items(
        &mut self,
        admission: &Admission,
        principal: OwnerId,
        catalog: &[crate::persistence::items::Location],
        hands: [Option<i32>; 2],
    ) -> Result<(), CheckpointError> {
        let (owner, _, save, _) = self.player_binding(admission)?;
        if owner != principal {
            return Err(CheckpointError::NotOwnerPlayer);
        }
        self.store
            .equip(owner, save, catalog, hands)
            .map_err(CheckpointError::Store)
    }
    pub fn transfer_items(
        &mut self,
        admission: &Admission,
        principal: OwnerId,
        access: Tile,
        catalog: &[crate::persistence::items::Location],
        actions: &[crate::persistence::items::Transfer],
    ) -> Result<Option<Vec<crate::persistence::items::Location>>, CheckpointError> {
        if let [action] = actions
            && let (Some(old), Some(key)) = (catalog.get(action.index), action.from.or(action.to))
            && action.from.is_some() != action.to.is_some()
            && action.project(principal, *old).is_some()
        {
            return self.transfer_item(admission, principal, access, catalog, action.index, key)
                .map(|result| result.map(|value| vec![value]));
        }
        let (owner, _, save, tile) = self.player_binding(admission)?;
        if owner != principal || tile != access {
            return Ok(None);
        }
        self.store
            .transfer_items(owner, save, catalog, actions)
            .map(Some)
            .map_err(CheckpointError::Store)
    }
    pub fn transfer_item(
        &mut self,
        admission: &Admission,
        principal: OwnerId,
        access: Tile,
        catalog: &[crate::persistence::items::Location],
        index: usize,
        container: u16,
    ) -> Result<Option<crate::persistence::items::Location>, CheckpointError> {
        let (owner, _, save, tile) = self.player_binding(admission)?;
        if owner != principal || tile != access {
            return Ok(None);
        }
        self.store
            .transfer_item(owner, save, catalog, index, container)
            .map(Some)
            .map_err(CheckpointError::Store)
    }

    /// A live socket flush is destination-specific. Retry its own checked
    /// item first and allow at most one accepted item per live session.
    pub fn flush_correction(
        &mut self,
        admission: &Admission,
        ms: u64,
        consumer: impl FnOnce(OfferedFrame<'_>) -> NativeSend,
    ) -> Result<Attempt, StaleAdmission> {
        let sid = self.verify_admission(admission)?;
        if !self.sink.select_live(sid, self.sim.world(), &self.sessions) {
            self.accept_correction(admission, ms)?;
            if !self.sink.select_live(sid, self.sim.world(), &self.sessions) {
                return Ok(Attempt::Empty);
            }
        }
        Ok(self.attempt_front(consumer))
    }

    /// Accept the session's pending correction into the application's
    /// single bounded sink, with **injected** time (the cooldown anchor).
    /// Delegates to the outbox's `accept_correction`: capacity is
    /// reserved before the pending slot is consumed, so a full sink
    /// defers without losing bytes or stamping. Acceptance means queued,
    /// not delivered.
    pub fn accept_correction(
        &mut self,
        admission: &Admission,
        now_ms: u64,
    ) -> Result<AcceptOutcome, StaleAdmission> {
        let sid = self.verify_admission(admission)?;
        Ok(accept_correction(
            self.sim.world(),
            &mut self.sessions,
            &mut self.sink,
            sid,
            now_ms,
        ))
    }

    /// Offer the sink's front correction **in place** to a scripted
    /// consumer, with the route resolved from the item's **original**
    /// session (registry-recorded peer address and generation) — never
    /// from a current address occupant. A stale item is discarded without
    /// invoking the consumer. No retry loop: a deferred item is re-verified
    /// from scratch by a later attempt. A checked offer is **not**
    /// delivery.
    pub fn attempt_front(
        &mut self,
        consumer: impl FnOnce(OfferedFrame<'_>) -> NativeSend,
    ) -> Attempt {
        self.sink
            .attempt_front(self.sim.world(), &self.sessions, consumer)
    }

    /// Read-only query: how many corrections the sink currently holds.
    pub fn correction_queue_len(&self) -> usize {
        self.sink.len()
    }

    /// Spawn a server-controlled non-player actor on **known terrain**.
    /// The actor is inert until a standing intent is set. This never
    /// touches the owner's player: no steering, no registration, no
    /// despawn — the player moves only through movement reports.
    pub fn spawn_actor(&mut self, tile: (i32, i32, i32)) -> Result<ActorHandle, ActorSpawnError> {
        if !self.sim.world().tile_exists(tile.0, tile.1, tile.2) {
            return Err(ActorSpawnError::TileNotKnown(tile));
        }
        match self.sim.world_mut().spawn(EntityKind::Zombie, tile) {
            Ok(entity) => {
                if let Ok(network_id) = self.sim.world().network_id_of(entity) {
                    self.changes.publish(WorldChange::Spawn {
                        network_id,
                        kind: EntityKind::Zombie,
                        tile,
                    });
                }
                Ok(ActorHandle {
                    instance: self.instance,
                    entity,
                })
            }
            Err(_) => Err(ActorSpawnError::IdExhausted),
        }
    }

    /// Preflight the exact same cardinal transition that step_npc commits.
    /// All planned actors have distinct handles. Between planning and
    /// application only the durable snapshot writer may run.
    pub fn plan_npc_step(
        &self, actor: ActorHandle, expected: Tile, dir: Direction,
    ) -> Option<Tile> {
        if actor.instance != self.instance { return None; }
        let world = self.sim.world();
        let from = world.resolve(actor.entity)?.tile;
        if from != expected { return None; }
        world.network_id_of(actor.entity).ok()?;
        world.cardinal_target(from, dir).ok()
    }

    /// One server-selected stock NPC step, without registering a perpetual
    /// offline intent. A rejected step never enters the observer history.
    pub fn step_npc(&mut self, actor: ActorHandle, dir: Direction) -> Option<Tile> {
        if actor.instance != self.instance { return None; }
        let world = self.sim.world_mut();
        let from = world.resolve(actor.entity)?.tile;
        let network_id = world.network_id_of(actor.entity).ok()?;
        let to = world.step(actor.entity, dir).ok()?.tile;
        self.changes.publish(WorldChange::Move { network_id, from, to });
        Some(to)
    }

    /// Host operation: spawn a **pursuing** zombie at a known tile. The
    /// host never steers it: every tick the simulation selects a target
    /// (the first injected live, bound player) and chooses a direction
    /// with a directed, gate-aware search over the loaded map; the
    /// committed move goes through `World::step`. The spawn is published
    /// once in the change history, like any other actor spawn.
    pub fn spawn_pursuer(
        &mut self,
        tile: (i32, i32, i32),
    ) -> Result<PursuerHandle, ActorSpawnError> {
        if !self.sim.world().tile_exists(tile.0, tile.1, tile.2) {
            return Err(ActorSpawnError::TileNotKnown(tile));
        }
        match self.sim.world_mut().spawn(EntityKind::Zombie, tile) {
            Ok(entity) => {
                if let Ok(network_id) = self.sim.world().network_id_of(entity) {
                    self.changes.publish(WorldChange::Spawn {
                        network_id,
                        kind: EntityKind::Zombie,
                        tile,
                    });
                }
                match self.sim.add_pursuer(entity) {
                    Ok(()) => Ok(PursuerHandle {
                        instance: self.instance,
                        entity,
                    }),
                    Err(_) => {
                        // Unreachable for a just-spawned, unregistered
                        // entity; refuse and leave no orphan behind.
                        let _ = self.sim.world_mut().despawn(entity);
                        Err(ActorSpawnError::IdExhausted)
                    }
                }
            }
            Err(_) => Err(ActorSpawnError::IdExhausted),
        }
    }

    /// Read-only query: how many pursuers the scheduler currently holds.
    pub fn pursuer_count(&self) -> usize {
        self.sim.pursuer_count()
    }

    /// Set or replace the actor's standing cardinal intent. The scheduler
    /// re-applies it every tick through `World::step` — no second movement
    /// implementation. The owner's player can never be registered
    /// (`OwnerPlayer`), and a stale handle is refused (`NotLive`) so it
    /// can never affect a slot replacement.
    pub fn set_actor_intent(
        &mut self,
        actor: ActorHandle,
        intent: Direction,
    ) -> Result<(), ActorControlError> {
        if actor.instance != self.instance {
            return Err(ActorControlError::ForeignInstance);
        }
        if self.players.values().any(|h| *h == actor.entity) {
            return Err(ActorControlError::OwnerPlayer);
        }
        if self.sim.world().resolve(actor.entity).is_none() {
            return Err(ActorControlError::NotLive);
        }
        self.sim
            .set_intent(actor.entity, intent)
            .map_err(|_| ActorControlError::NotLive)
    }

    /// Retire the actor: its entity is despawned. The scheduler
    /// deregisters the intent on the next tick through the existing `Gone`
    /// path, and the stale handle can never act on a slot replacement. The
    /// owner's player is never despawned here (`OwnerPlayer`).
    pub fn retire_actor(&mut self, actor: ActorHandle) -> Result<(), ActorControlError> {
        if actor.instance != self.instance {
            return Err(ActorControlError::ForeignInstance);
        }
        if self.players.values().any(|h| *h == actor.entity) {
            return Err(ActorControlError::OwnerPlayer);
        }
        // Read the authoritative state BEFORE the despawn, then publish
        // exactly once: the scheduler's later `Gone` for this retirement
        // is not a second despawn.
        let (network_id, kind, tile) = match self.sim.world().resolve(actor.entity) {
            Some(record) => match self.sim.world().network_id_of(actor.entity) {
                Ok(network_id) => (network_id, record.kind, record.tile),
                Err(_) => return Err(ActorControlError::NotLive),
            },
            None => return Err(ActorControlError::NotLive),
        };
        if self.sim.world_mut().despawn(actor.entity).is_none() {
            return Err(ActorControlError::NotLive);
        }
        self.changes.publish(WorldChange::Despawn {
            network_id,
            kind,
            tile,
        });
        Ok(())
    }

    /// Advance simulated time by injected elapsed milliseconds under the
    /// empty-world policy.
    ///
    /// `Run`: the scheduler advances (and its checked catch-up limits
    /// apply) whether or not any session exists — NPCs advance without any
    /// session. `Pause`: while no active in-world player exists, the
    /// injected time is **discarded** but the scheduler's partial tick is
    /// **preserved** (the remainder is untouched, exactly the baseline
    /// clock's behaviour); with an active player the advance proceeds
    /// normally. Correction cooldowns use their own injected monotonic
    /// time and are unaffected by this policy.
    pub fn advance(
        &mut self,
        elapsed_ms: u64,
        policy: EmptyWorldPolicy,
    ) -> Result<TickReport, AdvanceError> {
        if policy == EmptyWorldPolicy::Pause && self.sessions.active_in_world_players() == 0 {
            // Empty: discard the injected time, preserve the partial tick.
            return Ok(TickReport {
                ticks_run: 0,
                total_ticks: self.sim.total_ticks(),
                remainder_ms: self.sim.remainder_ms(),
                outcomes: Vec::new(),
            });
        }
        // Refresh the pursuit targets from the session registry: live,
        // in-world, bound players in deterministic order. A disconnected
        // principal drops out, so a pursuer re-targets a remaining
        // reachable player or visibly idles.
        self.sim
            .set_pursuit_targets(&self.sessions.bound_player_entities());
        let report = self.sim.advance(elapsed_ms)?;
        // Publish every successful tick move exactly once. One advance
        // running several ticks preserves every intermediate NPC position
        // as its own ordered change; a refused (blocked) step publishes
        // nothing, and a `Gone` for an explicit retirement is not a
        // second despawn (the retirement published it).
        for tick in &report.outcomes {
            for outcome in &tick.actors {
                if let ActorOutcome::Moved { entity, from, to } = outcome
                    && let Ok(network_id) = self.sim.world().network_id_of(*entity)
                {
                    self.changes.publish(WorldChange::Move {
                        network_id,
                        from: *from,
                        to: *to,
                    });
                }
            }
            // A pursuer's committed step is published exactly like any
            // other actor's move; a contact downing is published once;
            // idles and refusals publish nothing.
            for outcome in &tick.pursuits {
                match outcome {
                    PursuitOutcome::Moved { entity, from, to } => {
                        if let Ok(network_id) = self.sim.world().network_id_of(*entity) {
                            self.changes.publish(WorldChange::Move {
                                network_id,
                                from: *from,
                                to: *to,
                            });
                        }
                    }
                    PursuitOutcome::Contact { target, at, .. } => {
                        if let Ok(network_id) = self.sim.world().network_id_of(*target) {
                            self.changes.publish(WorldChange::Downed {
                                network_id,
                                tile: *at,
                            });
                        }
                    }
                    PursuitOutcome::Idle { .. }
                    | PursuitOutcome::Refused { .. }
                    | PursuitOutcome::Gone { .. } => {}
                }
            }
            // Recoveries publish once: the lifted player and the rescuer
            // are both resolved from the world at publish time.
            for recovery in &tick.recoveries {
                let RecoveryOutcome::Lifted {
                    entity,
                    tile,
                    rescuer,
                } = recovery;
                if let (Ok(network_id), Ok(rescuer_id)) = (
                    self.sim.world().network_id_of(*entity),
                    self.sim.world().network_id_of(*rescuer),
                ) {
                    self.changes.publish(WorldChange::Recovered {
                        network_id,
                        tile: *tile,
                        rescuer: rescuer_id,
                    });
                }
            }
        }
        Ok(report)
    }

    /// Read-only query: how many actors the scheduler currently holds.
    pub fn actor_count(&self) -> usize {
        self.sim.actor_count()
    }

    /// Restore an audited, initially closed north or west doorway. The walk
    /// bake alone cannot distinguish an ordinary wall from a closed door.
    pub fn prepared_door(
        &mut self,
        tile: Tile,
        north: bool,
        open: bool,
    ) -> std::io::Result<GateRef> {
        let (x, y, z) = tile;
        let dir = if north {
            Direction::North
        } else {
            Direction::West
        };
        let (dx, dy) = dir.delta();
        let invalid = || std::io::Error::other("invalid door tile");
        let other = (
            x.checked_add(dx).ok_or_else(invalid)?,
            y.checked_add(dy).ok_or_else(invalid)?,
            z,
        );
        let world = self.sim.world_mut();
        if world.crossing_open(x, y, z, dir) != Some(false)
            || world.crossing_open(other.0, other.1, z, dir.opposite()) != Some(false)
        {
            return Err(std::io::Error::other("door does not match closed terrain"));
        }
        let install = world
            .install_prepared_door(tile, other)
            .map_err(|e| std::io::Error::other(format!("door installation: {e:?}")))?;
        if !install.created {
            return Err(std::io::Error::other("duplicate door edge"));
        }
        let gate = GateRef {
            instance: self.instance,
            handle: install.handle,
        };
        self.changes.publish(WorldChange::GateInstalled {
            gate,
            a: install.a,
            b: install.b,
        });
        if open {
            world
                .set_gate_open(gate.handle, true)
                .expect("newly installed door");
            self.changes
                .publish(WorldChange::GateStateChanged { gate, open: true });
        }
        Ok(gate)
    }
    /// Stock host only: committed players without an admission have no live
    /// simulation work. The world's save watermark survives releasing a slot.
    pub fn sleep_stock_player(&mut self, owner: OwnerId) {
        if self.session_principal.values().any(|p| *p == owner) {
            return;
        }
        if let Some(h) = self.players.remove(&owner) {
            self.sim.world_mut().despawn(h);
        }
    }
    pub fn wake_stock_player(
        &mut self,
        owner: OwnerId,
        tile: Tile,
    ) -> std::io::Result<Vec<u8>> {
        let bad = || std::io::Error::other("missing or inconsistent dormant player");
        let (save, body) = self
            .store
            .character(owner)
            .map_err(std::io::Error::other)?
            .ok_or_else(bad)?;
        if self.players.contains_key(&owner) || !self.world().tile_exists(tile.0, tile.1, tile.2) {
            return Err(bad());
        }
        let h = self
            .store
            .restore_entity(self.sim.world_mut(), save)
            .map_err(|_| bad())?;
        if !self
            .world()
            .resolve(h)
            .is_some_and(|r| r.tile == tile && r.kind == EntityKind::Player)
        {
            self.sim.world_mut().despawn(h);
            return Err(bad());
        }
        self.players.insert(owner, h);
        Ok(body)
    }
    pub fn set_vehicle(&mut self, id: i32, shape: crate::world::VehicleShape) {
        self.sim.world_mut().set_vehicle(id, shape);
    }
    pub fn set_footprint(&mut self, id: (i32, i32), tiles: Vec<Tile>) {
        self.sim.world_mut().set_footprint(id, tiles);
    }
    pub fn fold_edge(&mut self, a: Tile, b: Tile, add: bool) {
        self.sim.world_mut().fold_edge(a, b, add);
    }
    pub fn obstruct_opening(&mut self, a: Tile, b: Tile, blocked: bool) {
        self.sim.world_mut().obstruct(a, b, blocked);
    }

    // All panels share one durable decision. The caller derives physical
    // approaches from the selected assembly and its current pose.
    pub fn operate_panels(
        &mut self,
        admission: &Admission,
        gates: &mut Vec<GateRef>,
        edges: &[(Tile, Tile)],
        access: &[Tile],
        open: bool,
        commit: impl FnOnce(&CheckpointStore) -> std::io::Result<()>,
    ) -> std::io::Result<bool> {
        let Ok((_, _, _, tile)) = self.player_binding(admission) else {
            return Ok(false);
        };
        let prior = !gates.is_empty();
        if edges.is_empty() || !access.contains(&tile) || (prior && gates.len() != edges.len()) {
            return Ok(false);
        }
        for (i, &(face, other)) in edges.iter().enumerate() {
            if self.world().fixed_obstacle(face, other) {
                return Ok(false);
            }
            if let Some(gate) = gates.get(i)
                && (gate.instance != self.instance
                    || !self
                        .world()
                        .gate(gate.handle)
                        .is_some_and(|v| v.open && v.a == other && v.b == face))
            {
                return Ok(false);
            }
        }
        // Closed leaves are already in the baked edge masks. Reserve all
        // overrides before committing and release every partial reservation
        // on failure. A lock-only change needs no simulation handles at all.
        let result = (|| {
            if open && !prior {
                for &(face, other) in edges {
                    gates.push(self.prepared_door(face, face.0 == other.0, false)?);
                }
            }
            commit(&self.store)
        })();
        if result.is_ok() && prior != open {
            for &gate in gates.iter() {
                let changed = self
                    .sim
                    .world_mut()
                    .set_gate_open(gate.handle, open)
                    .expect("prechecked panel");
                assert!(changed);
                self.changes
                    .publish(WorldChange::GateStateChanged { gate, open });
            }
        }
        if (result.is_err() && !prior) || (result.is_ok() && !open) {
            for gate in std::mem::take(gates) {
                self.retire_gate(gate).expect("closed panel");
            }
        }
        result?;
        Ok(true)
    }

    /// Prepared wall switches have an audited same-room approach tile.
    /// Geometric proximity alone would allow reaching through a wall.
    pub fn change_light(
        &mut self,
        admission: &Admission,
        access: [Tile; 2],
        keys: &[i32],
        prior: crate::persistence::objects::LightState,
    ) -> std::io::Result<Option<crate::persistence::objects::LightState>> {
        let Ok((_, _, _, tile)) = self.player_binding(admission) else {
            return Ok(None);
        };
        if !access.contains(&tile) {
            return Ok(None);
        }
        self.store
            .commit_light(keys, prior)
            .map(Some)
            .map_err(|e| std::io::Error::other(format!("room light checkpoint: {e:?}")))
    }

    /// Raising a sash is not a climb. Never install a walkable gate here.
    pub fn change_window(
        &mut self,
        admission: &Admission,
        access: [Tile; 2],
        keys: &[i32],
        prior: crate::persistence::objects::DoorState,
    ) -> std::io::Result<Option<crate::persistence::objects::DoorState>> {
        let Ok((_, _, _, tile)) = self.player_binding(admission) else {
            return Ok(None);
        };
        if !access.contains(&tile) || self.world().obstructed(access[0], access[1]) {
            return Ok(None);
        }
        self.store
            .commit_door(keys, prior)
            .map(Some)
            .map_err(|e| std::io::Error::other(format!("window checkpoint: {e:?}")))
    }

    /// Called only for a validated desired-state change, never a blind
    /// toggle. No await or competing world mutation between check and apply.
    pub fn change_door(
        &mut self,
        admission: &Admission,
        active: &mut Option<GateRef>,
        [face, other]: [Tile; 2],
        keys: &[i32],
        prior: crate::persistence::objects::DoorState,
    ) -> std::io::Result<Option<crate::persistence::objects::DoorState>> {
        let Ok((_, _, _, tile)) = self.player_binding(admission) else {
            return Ok(None);
        };
        if (tile != face && tile != other)
            || self.world().fixed_obstacle(face, other)
            || self.world().shadow_at(face)
            || active.is_some() != prior.open()
        {
            return Ok(None);
        }
        // Reserve a closed gate before persistence so handle exhaustion cannot
        // strand a durable open revision. A failed CAS leaves no live gate.
        let gate = if let Some(gate) = *active {
            if gate.instance != self.instance
                || !self
                    .world()
                    .gate(gate.handle)
                    .is_some_and(|v| v.open && v.a == other && v.b == face)
            {
                return Ok(None);
            }
            gate
        } else {
            self.prepared_door(face, face.0 == other.0, false)?
        };
        let next = match self.store.commit_door(keys, prior) {
            Ok(next) => next,
            Err(e) => {
                if active.is_none() {
                    self.retire_gate(gate)
                        .expect("newly reserved ordinary gate");
                }
                return Err(std::io::Error::other(format!("door checkpoint: {e:?}")));
            }
        };
        self.set_gate(admission, gate, next.open())
            .expect("current admission at validated door endpoint");
        if next.open() {
            *active = Some(gate);
        } else {
            self.retire_gate(gate).expect("closed ordinary gate");
            *active = None;
        }
        Ok(Some(next))
    }

    /// Host operation: install a transient, initially closed gate between
    /// two cardinally adjacent ground-floor tiles. Installation is
    /// published **once** in the change history; installing the reverse
    /// orientation returns the same handle and publishes nothing (both
    /// orientations identify the same gate). Gates survive reconnects
    /// (they live in the world) and are never checkpointed.
    pub fn install_gate(
        &mut self,
        a: (i32, i32, i32),
        b: (i32, i32, i32),
    ) -> Result<InstalledGate, GateError> {
        let install = self.sim.world_mut().install_gate(a, b)?;
        let gate = GateRef {
            instance: self.instance,
            handle: install.handle,
        };
        if install.created {
            self.changes.publish(WorldChange::GateInstalled {
                gate,
                a: install.a,
                b: install.b,
            });
        }
        Ok(InstalledGate {
            gate,
            created: install.created,
            a: install.a,
            b: install.b,
        })
    }

    /// Host operation: retire a gate. Removes both directed-crossing
    /// entries and the canonical pair **without changing terrain** — the
    /// baked mask decides crossing again — and publishes exactly one
    /// `GateRemoved`. The gate is omitted from subsequent snapshots.
    /// Reinstalling the pair yields a **distinct**, initially closed
    /// gate (handles are never reused).
    pub fn retire_gate(&mut self, gate: GateRef) -> Result<(), GateRetireError> {
        if gate.instance != self.instance {
            return Err(GateRetireError::ForeignInstance);
        }
        let removal = self
            .sim
            .world_mut()
            .retire_gate(gate.handle)
            .map_err(|_| GateRetireError::UnknownGate)?;
        self.changes.publish(WorldChange::GateRemoved {
            gate,
            a: removal.a,
            b: removal.b,
        });
        Ok(())
    }

    /// Owner operation: set a gate's desired state. Requires a current
    /// admission and the bound player's **authoritative** tile to be an
    /// endpoint of the gate — the world supplies the position, never the
    /// caller. An actual transition is published exactly once; a refusal
    /// or a repeated state change publishes nothing.
    pub fn set_gate(
        &mut self,
        admission: &Admission,
        gate: GateRef,
        open: bool,
    ) -> Result<GateReceipt, GateApplicationError> {
        let sid = self
            .verify_admission(admission)
            .map_err(|_| GateApplicationError::StaleAdmission)?;
        if gate.instance != self.instance {
            return Err(GateApplicationError::ForeignInstance);
        }
        let entity = self
            .sessions
            .entity_of(sid)
            .ok_or(GateApplicationError::NotInWorld)?;
        // The authoritative tile comes from the world.
        let tile = self
            .sim
            .world()
            .resolve(entity)
            .map(|record| record.tile)
            .ok_or(GateApplicationError::NotInWorld)?;
        let view = self
            .sim
            .world()
            .gate(gate.handle)
            .ok_or(GateApplicationError::UnknownGate)?;
        if tile != view.a && tile != view.b {
            return Err(GateApplicationError::NotAtEndpoint(tile));
        }
        if view.open == open {
            // Repeated state change: publish nothing.
            return Ok(GateReceipt {
                gate,
                open,
                changed: false,
                tile,
            });
        }
        match self.sim.world_mut().set_gate_open(gate.handle, open) {
            Ok(true) => {
                self.changes
                    .publish(WorldChange::GateStateChanged { gate, open });
                Ok(GateReceipt {
                    gate,
                    open,
                    changed: true,
                    tile,
                })
            }
            // The state matched after all: no transition, no publication.
            Ok(false) => Ok(GateReceipt {
                gate,
                open,
                changed: false,
                tile,
            }),
            Err(_) => Err(GateApplicationError::UnknownGate),
        }
    }

    /// This instance's identity: cursors and actor handles are only valid
    /// for the instance that issued them.
    pub fn instance(&self) -> InstanceId {
        self.instance
    }

    /// Read-only: the server-issued generation of a **verified, current**
    /// admission, or `None` when the admission is foreign or ended. This
    /// reveals a value for observation; it cannot act — every operation
    /// requires the opaque handle itself, so there is no raw-ID bypass.
    pub fn admission_generation(&self, admission: &Admission) -> Option<u64> {
        self.verify_admission(admission).ok()?;
        Some(admission.generation)
    }

    /// Verify an opaque admission against this instance: the instance must
    /// match, and the session must be **live with exactly that
    /// generation**. A foreign or ended admission is refused here — before
    /// any effect — even when its endpoint and local ID values happen to
    /// match a live admission (a different instance's matching values are
    /// caught by the instance check; an ended admission is caught because
    /// `generation_of` is `None` for terminated sessions and session IDs
    /// are never reused within one registry).
    fn verify_admission(&self, admission: &Admission) -> Result<SessionId, StaleAdmission> {
        if admission.instance != self.instance {
            return Err(StaleAdmission);
        }
        if self.sessions.generation_of(admission.sid) == Some(admission.generation) {
            Ok(admission.sid)
        } else {
            Err(StaleAdmission)
        }
    }

    fn cursor_at(&self, admission: &Admission) -> ChangeCursor {
        ChangeCursor {
            instance: self.instance,
            generation: admission.generation,
            sequence: self.changes.next_sequence,
        }
    }

    /// The initial world view for an authorised reader: the simulation
    /// tick plus every live player and NPC — read from the **world**, in
    /// deterministic `NetworkId` order, with kind and authoritative tile.
    /// (Not `actor_count()`: that excludes inert NPCs and can include a
    /// retired intent until the next tick.) The returned cursor is valid
    /// for this instance and admission.
    /// Read-only terrain query over the loaded patch: tile presence. Host
    /// tooling (route exploration) uses this; it carries no authority and
    /// never mutates.
    pub fn terrain_tile_exists(&self, x: i32, y: i32, z: i32) -> bool {
        self.sim.world().tile_exists(x, y, z)
    }

    /// Read-only terrain query over the loaded patch: whether the source
    /// tile's edge in `dir` is open. `None` when the tile has no terrain on
    /// this floor.
    pub fn terrain_edge_open(&self, x: i32, y: i32, z: i32, dir: Direction) -> Option<bool> {
        self.sim.world().edge_open(x, y, z, dir)
    }

    pub fn snapshot(&self, admission: &Admission) -> Result<ObserverSnapshot, SceneError> {
        self.verify_admission(admission)
            .map_err(|_| SceneError::StaleConnection)?;
        let mut entities: Vec<ObservedEntity> = self
            .sim
            .world()
            .live_entities()
            .into_iter()
            .filter(|(_, _, record)| matches!(record.kind, EntityKind::Player | EntityKind::Zombie))
            .map(|(handle, network_id, record)| ObservedEntity {
                network_id,
                kind: record.kind,
                tile: record.tile,
                downed: self.sim.world().is_downed(handle),
            })
            .collect();
        entities.sort_by_key(|e| e.network_id.0);
        let gates = self
            .sim
            .world()
            .gates()
            .into_iter()
            .map(|g| ObservedGate {
                gate: GateRef {
                    instance: self.instance,
                    handle: g.handle,
                },
                a: g.a,
                b: g.b,
                open: g.open,
            })
            .collect();
        Ok(ObserverSnapshot {
            instance: self.instance,
            tick: self.sim.total_ticks(),
            entities,
            gates,
            cursor: self.cursor_at(admission),
        })
    }

    /// Ordered changes since the cursor, for an authorised reader.
    ///
    /// Resynchronisation rule — a **fresh snapshot** is returned instead
    /// of a delta when:
    /// - the cursor is from a different application **instance**;
    /// - the cursor is from a different **admission** (the owner
    ///   reconnected);
    /// - the cursor is from the **future** (beyond the published history);
    /// - retained history has a **gap** (the cursor is older than the
    ///   bounded history).
    ///
    /// A stale connection receives no scene data (`SceneError`) before any
    /// of this is considered.
    pub fn changes(
        &self,
        admission: &Admission,
        cursor: ChangeCursor,
    ) -> Result<ChangeFeed, SceneError> {
        self.verify_admission(admission)
            .map_err(|_| SceneError::StaleConnection)?;
        if self.changes.exhausted {
            // Snapshot-only: the history can no longer represent changes,
            // so an empty delta must never stand for "nothing changed".
            // EVERY poll returns a current Resync — including one using
            // the previous resync's cursor.
            return Ok(ChangeFeed::Resync(self.snapshot(admission)?));
        }
        if cursor.instance != self.instance || cursor.generation != admission.generation {
            return Ok(ChangeFeed::Resync(self.snapshot(admission)?));
        }
        if cursor.sequence > self.changes.next_sequence {
            return Ok(ChangeFeed::Resync(self.snapshot(admission)?));
        }
        if self
            .changes
            .oldest()
            .is_some_and(|oldest| cursor.sequence < oldest)
        {
            return Ok(ChangeFeed::Resync(self.snapshot(admission)?));
        }
        Ok(ChangeFeed::Delta {
            changes: self.changes.range(cursor.sequence),
            cursor: self.cursor_at(admission),
        })
    }

    /// Disconnect: end the session and release its slot. Distinct from
    /// save — the store is untouched — and the owner's player is **not**
    /// despawned: an authorized reconnect rebinds it. Terminating the
    /// session also releases its egress state, so corrections accepted
    /// under it become stale without ever crossing to a new connection.
    pub fn disconnect(&mut self, admission: &Admission) -> Result<(), StaleAdmission> {
        let sid = self.verify_admission(admission)?;
        // The session is live by verification; leave cannot fail here.
        let _ = self.sessions.leave(sid);
        // The principal may reconnect: its retained player stays, and
        // the live-session record is released.
        self.session_principal.remove(&sid);
        Ok(())
    }

    /// Cold startup: open an existing store (the caller supplies it via
    /// [`CheckpointStore::open`]), bootstrap a **fresh** world, and
    /// restore the operator-selected, world-issued `SaveId`. Admits no
    /// peer: the restored player is unbound until the owner is admitted
    /// through [`Application::admit`].
    ///
    /// A missing checkpoint, a non-player record, or a tile the fresh
    /// world has no terrain for is refused — the application never falls
    /// back to spawning at the prepared spawn. The restored world is
    /// private until every step succeeds.
    pub fn resume(
        store: CheckpointStore,
        body: &[u8],
        fingerprint: &[u8; FINGERPRINT_LEN],
        recoveries: &[(OwnerId, SaveId)],
    ) -> Result<(Self, Vec<RestoredPlayer>), ResumeError> {
        if recoveries.is_empty() {
            return Err(ResumeError::NoRecoveries);
        }
        Self::open_enrolled(store, body, fingerprint, recoveries, Vec::new())
    }

    /// A new enrolled owner may have no character yet. Unlike `resume`,
    /// this path never creates the database, nor does it infer an owner.
    pub fn open_enrolled(
        store: CheckpointStore,
        body: &[u8],
        fingerprint: &[u8; FINGERPRINT_LEN],
        recoveries: &[(OwnerId, SaveId)],
        seen_principals: Vec<OwnerId>,
    ) -> Result<(Self, Vec<RestoredPlayer>), ResumeError> {
        let world = bootstrap_prepared_world(body, fingerprint)
            .map_err(ResumeError::Bootstrap)?
            .world;
        Self::open_imported(store, world, recoveries, seen_principals, 4)
    }
    pub fn open_imported(
        store: CheckpointStore,
        mut world: World,
        recoveries: &[(OwnerId, SaveId)],
        mut seen_principals: Vec<OwnerId>,
        capacity: usize,
    ) -> Result<(Self, Vec<RestoredPlayer>), ResumeError> {
        if recoveries.is_empty() && seen_principals.is_empty() {
            return Err(ResumeError::NoRecoveries);
        }
        for (principal, _) in recoveries {
            if seen_principals.contains(principal) {
                return Err(ResumeError::DuplicatePrincipal(*principal));
            }
            seen_principals.push(*principal);
        }

        let mut players = HashMap::with_capacity(recoveries.len());
        let mut restored = Vec::with_capacity(recoveries.len());

        for &(principal, save) in recoveries {
            // Restore by the operator-selected save ID.
            let handle = match store.restore_entity(&mut world, save) {
                Ok(handle) => handle,
                Err(StoreError::NotFound(save)) => {
                    return Err(ResumeError::MissingCheckpoint(save));
                }
                Err(other) => return Err(ResumeError::Store(other)),
            };

            // The record must be a player, on a tile this world has
            // terrain for. Both refusals discard the private world.
            let (kind, tile) = match world.resolve(handle) {
                Some(record) => (record.kind, record.tile),
                None => return Err(ResumeError::Store(StoreError::EntityNotLive)),
            };
            if kind != EntityKind::Player {
                return Err(ResumeError::NonPlayerRecord { save, kind });
            }
            if !world.tile_exists(tile.0, tile.1, tile.2) {
                return Err(ResumeError::UnsupportedTile { save, tile });
            }

            players.insert(principal, handle);
            restored.push(RestoredPlayer {
                principal,
                save,
                entity: handle,
                tile,
            });
        }

        Ok((
            Self {
                // Transient: a cold startup restores only the committed
                // players. Actors, standing intents, ticks, and the
                // remainder all start fresh; the checkpoint schema is
                // unchanged.
                sim: Simulation::new(world),
                sessions: SessionServer::new(capacity),
                store,
                principals: seen_principals,
                players,
                session_principal: HashMap::new(),
                // One place for each live connection even when another
                // receiver is backpressured. Never restore queued frames.
                sink: CorrectionSink::new(capacity.max(CORRECTION_SINK_CAPACITY)),
                // Fresh instance identity and change history: the
                // observer view restarts with the instance.
                instance: InstanceId::next().ok_or(ResumeError::InstanceIdExhausted)?,
                changes: ChangeLog::new(),
            },
            restored,
        ))
    }

    /// Read access to the **single authoritative world** (lifecycle
    /// assertions, tile queries). Mutable world access stays private:
    /// movement reports, NPC steps, correction checks, and checkpoints all
    /// go through the application's own operations.
    pub fn world(&self) -> &World {
        self.sim.world()
    }

    /// Read access to the session registry.
    pub fn sessions(&self) -> &SessionServer {
        &self.sessions
    }

    /// Consume an idle stock simulation while retaining the exact connection
    /// and its exclusive SQLite world lease. No session handles survive.
    pub fn into_idle_store(self) -> CheckpointStore {
        assert_eq!(self.sessions.live_sessions(), 0);
        self.store
    }

    /// Read access to the checkpoint store.
    pub fn store(&self) -> &CheckpointStore {
        &self.store
    }
}
