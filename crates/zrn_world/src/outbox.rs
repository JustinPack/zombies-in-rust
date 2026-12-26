//! Session-owned correction egress — the queueing boundary a future
//! transport adapter would own.
//!
//! References: the read-only baseline's `src/server/active.rs::correct_position`
//! (one pending correction per player slot, replaced in place, and a 500 ms
//! cooldown) and `src/server/network.rs::Peers::maintain`, which removes an
//! outgoing frame only on `Enqueued` and never on `Deferred`. Three
//! deliberate differences, documented as **native policy**:
//!
//! 1. State is keyed by the reporting **`SessionId`**, and the cooldown is
//!    anchored to the **acceptance** (the baseline stamps fresh *enqueue*
//!    times, not drains): a fresh correction is suppressed while
//!    `now - last_accept < 500 ms` and eligible at `>= 500 ms`.
//! 2. **Frame handling and queueing are one production operation.**
//!    [`process_frame`] applies a complete inbound frame exactly once
//!    through the authorized bytes handler and enqueues privately from
//!    that authorization, capturing the bound entity at process time.
//!    There is **no queue-insertion path** for caller-built or replayed
//!    outcomes.
//! 3. **Acceptance reserves capacity before draining.** [`accept_correction`]
//!    is the only consuming path: it checks the bounded sink's capacity for
//!    the trusted `SessionId` **before** touching pending bytes, so a full
//!    sink **defers without losing the correction** — pending bytes and the
//!    cooldown stamp stay exactly as they were, and no second retry queue
//!    exists (a deferred correction remains the session's single pending
//!    slot). Acceptance means **queued, not delivered**: the
//!    [`CorrectionSink`] stands in for a future transport's send capacity.
//!
//! **Adapter-facing API shape:** [`process_frame`] returns a
//! [`MovementStatus`] (movement outcome without correction bytes) plus the
//! [`QueueDecision`]. **Acceptance queues the frame and returns a
//! status-only [`AcceptReceipt`]; it does not yield frame bytes.** Bytes
//! leave the module through two checked paths: [`CorrectionSink::dequeue_checked`]
//! pops and returns the item, and [`CorrectionSink::attempt_front`] offers
//! it **in place, borrowed**, together with the route resolved from the
//! item's **original** session — the registry-recorded peer address and
//! server-issued generation, never the current occupant of an address or
//! slot. Both re-verify the session, exclusive player binding, online ID,
//! and authoritative tile (on every attempt) — otherwise the item is
//! discarded and capacity freed without invoking any consumer (no
//! unchecked public pop, no retry queue; the cooldown stays anchored to
//! acceptance).
//!
//! **Session lifetime owns the state.** Pending bytes and the acceptance
//! stamp live in the session's private record ([`SessionEgress`]); the
//! common termination path removes the record, releasing the state
//! **synchronously** — no caller-triggered pruning. Rejected or deferred
//! input never allocates. A reconnecting client gets a fresh `SessionId`
//! and inherits neither pending bytes nor cooldown.
//!
//! Boundedness: at most one pending correction per live session; a newer
//! blocked result replaces the pending one without touching the cooldown.
//!
//! In-memory only: no sockets, no RakNet integration, no delivery, no
//! persistence, no new packet types.

use crate::player::{FrameError, MovementCorrection, MovementOutcome, MovementPolicy, apply_frame};
use crate::session::{PeerAddr, SessionId, SessionServer};
use crate::world::{EntityHandle, StepBlock, World};
use std::collections::VecDeque;

/// Cooldown after an acceptance, in injected monotonic milliseconds
/// (native policy; the baseline's reference rate limit is also 500 ms but
/// anchors to fresh enqueue times).
pub const CORRECTION_COOLDOWN_MS: u64 = 500;

/// One session's optional egress state. Owned by the session record:
/// termination releases it synchronously.
#[derive(Clone, Copy, Debug, Default)]
pub struct SessionEgress {
    pub pending: Option<Pending>,
    pub last_accept_ms: Option<u64>,
}

/// A queued correction plus the state needed to prove it is not stale.
#[derive(Clone, Copy, Debug)]
pub struct Pending {
    correction: MovementCorrection,
    /// The authoritative tile the correction encoded; the pending bytes are
    /// discarded if the entity's stored tile differs at acceptance time.
    tile: (i32, i32, i32),
    /// The bound entity the correction was produced for, captured at
    /// process time from the authorized handler result.
    entity: EntityHandle,
}

impl SessionEgress {
    /// Whether this session holds pending correction bytes.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether an acceptance has been stamped (the cooldown anchor).
    pub fn has_accept_stamp(&self) -> bool {
        self.last_accept_ms.is_some()
    }
}

/// A correction handed off by [`accept_correction`]: **queued for delivery,
/// not delivered**. (`PartialEq` only: the correction carries f32 centers.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SinkedCorrection {
    /// The reporting session the correction was addressed to — the
    /// **original** session, captured at acceptance. Both checked paths
    /// (the dequeue and the in-place retry offer) resolve the route from
    /// this ID — the registry-recorded peer address and generation — never
    /// from the current occupant of an address or slot.
    pub to: SessionId,
    pub correction: MovementCorrection,
    /// The authoritative tile the correction encoded, captured at
    /// acceptance for the checked dequeue's freshness chain.
    pub tile: (i32, i32, i32),
}

/// What [`CorrectionSink::dequeue_checked`] decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dequeue {
    /// The front item passed the full check chain: the bytes are returned
    /// and capacity is freed.
    Item(SinkedCorrection),
    /// The front item's destination no longer matches: the item is
    /// **discarded** and capacity freed; **no bytes are returned**. The
    /// destination session is resolved from the item's original `to` —
    /// termination, a rebind, a despawn, a tile change, or an online-ID
    /// mismatch all discard.
    DiscardedStale,
    /// The sink was empty.
    Empty,
}

/// The outcome a scripted native consumer may return for a validated
/// front item. Mirrors the dispatch results the pinned transport exposes
/// (`QueueDispatchResult`, raknet-rust 0.2.0 `src/transport/server.rs:120-126`):
/// backpressure shedding (`Dropped`) is distinct from termination
/// (`MissingSession`, `Disconnected`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeSend {
    Enqueued,
    Deferred,
    Dropped,
    MissingSession,
    Disconnected,
}

/// A queued item offered **in place** by [`CorrectionSink::attempt_front`]:
/// the borrowed frame (still in the sink) plus the route resolved from the
/// item's **original** session — the registry-recorded peer address and
/// server-issued generation captured when that connection was established.
/// The route is never resolved from the current occupant of an address or
/// slot: a same-address replacement cannot become the addressee of an
/// item queued by a prior connection.
#[derive(Clone, Debug)]
pub struct OfferedFrame<'a> {
    /// The borrowed item — still queued in the sink until the outcome.
    pub item: &'a SinkedCorrection,
    /// The item's original destination session.
    pub to: SessionId,
    /// The peer address the registry recorded for that session at connect.
    pub peer: PeerAddr,
    /// The server-issued generation of that session (the value `connect`
    /// returned for it).
    pub generation: u64,
}

/// What [`CorrectionSink::attempt_front`] decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// The sink was empty; the consumer was **not** invoked.
    Empty,
    /// The front item's destination no longer matches: the item is
    /// **discarded** and capacity freed; the consumer was **not** invoked;
    /// no action is taken on a replacement (the current occupant of an
    /// address or slot). The next attempt reaches the item behind it.
    DiscardedStale,
    /// The front item passed the full check chain and was offered **in
    /// place** to the consumer — borrowed, with the route resolved from
    /// its original session (registry-recorded peer address and
    /// generation) — whose scripted outcome decided the item's fate under
    /// the documented native policy.
    Consumer(NativeSend),
}

/// The freshness chain, shared by the checked dequeue and the in-place
/// retry attempt: the destination session is live; it holds an entity
/// under an **exclusive** binding; that entity resolves; its stored tile
/// equals the item's authoritative tile; and its network ID still names
/// the correction's online ID. Resolved from the item's **original** `to`
/// session — never from the current occupant of an address or slot.
fn is_fresh(item: &SinkedCorrection, world: &World, sessions: &SessionServer) -> bool {
    sessions.state_of(item.to).is_some()
        && sessions.entity_of(item.to).is_some_and(|entity| {
            sessions.binding_count(entity) == 1
                && world
                    .network_id_of(entity)
                    .is_ok_and(|net| net.0 == u32::from(item.correction.online_id as u16))
                && world
                    .resolve(entity)
                    .is_some_and(|record| record.tile == item.tile)
        })
}

/// A bounded in-memory sink standing in for a future transport's send
/// capacity. Acceptance means **queued, not delivered** — no sockets, no
/// RakNet integration. A full sink makes [`accept_correction`] **defer**:
/// the correction stays the session's single pending slot (there is no
/// second retry queue), exactly mirroring the baseline's rule of removing
/// an outgoing frame only on `Enqueued`, never on `Deferred`.
pub struct CorrectionSink {
    capacity: usize,
    queued: VecDeque<SinkedCorrection>,
}

impl CorrectionSink {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            queued: VecDeque::new(),
        }
    }

    /// Whether a new acceptance could be handed off right now.
    pub fn has_capacity(&self) -> bool {
        self.queued.len() < self.capacity
    }

    pub fn len(&self) -> usize {
        self.queued.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queued.is_empty()
    }

    /// The pop-and-return path: pop the front item and return it
    /// **only if**
    /// its destination still matches the world and sessions. The
    /// destination is resolved from the item's original `to` session —
    /// never from the current occupant of an address or slot — and the
    /// check chain is: the session is live; the session holds an entity
    /// under an **exclusive** binding; that entity resolves; its stored
    /// tile equals the item's authoritative tile; and its **network ID
    /// still names the correction's online ID**. A failure **discards**
    /// the item and frees capacity without returning bytes. The cooldown
    /// stays anchored to acceptance; there is no retry queue.
    pub fn dequeue_checked(&mut self, world: &World, sessions: &SessionServer) -> Dequeue {
        let Some(item) = self.queued.pop_front() else {
            return Dequeue::Empty;
        };
        if is_fresh(&item, world, sessions) {
            Dequeue::Item(item)
        } else {
            // Discarded: capacity freed, no bytes returned.
            Dequeue::DiscardedStale
        }
    }

    /// Attempt the front item **in place**: validate without popping, then
    /// offer the still-queued item to the consumer exactly once. One call
    /// is one attempt — no retry queue, no retry loop, and the acceptance
    /// cooldown cannot be restamped (this operation only reads
    /// `sessions`).
    ///
    /// Empty or stale items never invoke the consumer: a stale front is
    /// discarded (capacity freed) and the next attempt reaches the item
    /// behind it. The freshness chain re-runs on **every** attempt. A
    /// valid item's fate follows the scripted outcome, per the documented
    /// native policy: [`NativeSend::Enqueued`] consumes it exactly once;
    /// [`NativeSend::Deferred`] and [`NativeSend::Dropped`] retain it in
    /// this sink (`Dropped` is backpressure shedding, not termination);
    /// [`NativeSend::MissingSession`] and [`NativeSend::Disconnected`]
    /// discard it **without acting on a replacement**.
    pub fn attempt_front(
        &mut self,
        world: &World,
        sessions: &SessionServer,
        consumer: impl FnOnce(OfferedFrame<'_>) -> NativeSend,
    ) -> Attempt {
        let Some(item) = self.queued.front() else {
            return Attempt::Empty;
        };
        if !is_fresh(item, world, sessions) {
            // Stale: discard, free capacity, never reach the consumer.
            self.queued.pop_front();
            return Attempt::DiscardedStale;
        }
        // The route comes from the item's ORIGINAL session record: the
        // registry-recorded peer address and generation. A live session
        // always has both; a missing record is treated as stale
        // (discarded, consumer never invoked) rather than guessed at.
        let Some(peer) = sessions.peer_of(item.to).cloned() else {
            self.queued.pop_front();
            return Attempt::DiscardedStale;
        };
        let Some(generation) = sessions.generation_of(item.to) else {
            self.queued.pop_front();
            return Attempt::DiscardedStale;
        };
        // Offered in place: the item stays the front until the outcome.
        let outcome = consumer(OfferedFrame {
            item,
            to: item.to,
            peer,
            generation,
        });
        match outcome {
            NativeSend::Enqueued => {
                self.queued.pop_front();
            }
            // Documented native policy: retain in this sink; a later
            // attempt re-verifies from scratch.
            NativeSend::Deferred | NativeSend::Dropped => {}
            // Termination: discard THIS item; never act on a replacement.
            NativeSend::MissingSession | NativeSend::Disconnected => {
                self.queued.pop_front();
            }
        }
        Attempt::Consumer(outcome)
    }

    /// Only the live host uses destination-selective delivery. A stalled
    /// socket cannot consume another player's offer or fill the whole sink.
    pub fn select_live(
        &mut self,
        sid: SessionId,
        world: &World,
        sessions: &SessionServer,
    ) -> bool {
        self.queued.retain(|item| is_fresh(item, world, sessions));
        let Some(index) = self.queued.iter().position(|item| item.to == sid) else {
            return false;
        };
        self.queued.make_contiguous()[..=index].rotate_right(1);
        true
    }

    fn push(&mut self, entry: SinkedCorrection) {
        // Single-threaded and called only after `has_capacity` in the same
        // synchronous operation.
        self.queued.push_back(entry);
    }
}

/// What the queueing step decided during [`process_frame`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueDecision {
    /// The blocked correction was queued (replacing any pending one).
    Enqueued { replaced: bool },
    /// The session's post-acceptance cooldown suppressed this correction;
    /// no state changed and nothing was allocated.
    SuppressedByCooldown,
    /// The outcome carries no correction (`Moved`/`NoOp`); nothing queued.
    NotACorrection,
    /// Defensive: the handler's blocked outcome had no live binding to
    /// capture. A production handler outcome always has one; nothing queued.
    IgnoredStaleBinding,
}

/// The movement status of a processed frame — the outcome **without**
/// correction bytes. The adapter-facing `process_frame` never yields
/// sendable frames, and acceptance returns a status-only receipt: frame
/// bytes leave the module only through the two checked paths — the pop-
/// and-return dequeue, or the borrowed in-place offer of a retry attempt
/// with its registry-recorded route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementStatus {
    NoOp {
        tile: (i32, i32, i32),
    },
    Moved {
        from: (i32, i32, i32),
        to: (i32, i32, i32),
    },
    Blocked {
        authoritative: (i32, i32, i32),
        reason: StepBlock,
    },
}

impl MovementStatus {
    fn from_outcome(outcome: &MovementOutcome) -> Self {
        match outcome {
            MovementOutcome::NoOp { tile } => Self::NoOp { tile: *tile },
            MovementOutcome::Moved { from, to } => Self::Moved {
                from: *from,
                to: *to,
            },
            MovementOutcome::Blocked { authoritative, reason, .. } => Self::Blocked {
                authoritative: *authoritative,
                reason: *reason,
            },
        }
    }
}

/// The result of the one production operation: the movement **status** and
/// the queueing decision taken from that authorization. No correction
/// bytes are exposed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessedFrame {
    pub status: MovementStatus,
    pub queued: QueueDecision,
}

/// A status-only receipt for an acceptance: proof that a correction was
/// queued, **without returning a second copy of the frame**. The correction
/// itself lives only in the sink — queued once, not delivered — and tests
/// (and future adapters) inspect the queued item where it lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcceptReceipt {
    /// The reporting session the correction was addressed to.
    pub to: SessionId,
    /// The acceptance stamp time — the cooldown anchor (native policy).
    pub accepted_at_ms: u64,
}

/// What [`accept_correction`] decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AcceptOutcome {
    /// Capacity was reserved, the bytes passed the freshness chain, the
    /// pending slot was consumed, the acceptance stamp was set, and the
    /// correction is now **queued in the sink** (not delivered). The
    /// returned [`AcceptReceipt`] is status-only: no frame copy leaves the
    /// module.
    Accepted(AcceptReceipt),
    /// The sink is full: the correction was **not** handed off, and the
    /// pending bytes and acceptance stamp are unchanged. The correction
    /// remains the session's single pending slot — no second retry queue.
    Deferred,
    /// The session holds no pending correction.
    NothingToAccept,
    /// The freshness chain failed: the pending bytes were **discarded**
    /// (stale bytes are never handed off) and the stamp is untouched.
    Stale,
}

/// Why a dispatched frame was rejected before (or during) application.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DispatchError {
    /// No live session matches the (peer address, server-issued
    /// generation) pair: the connection is unknown or stale (terminated or
    /// superseded). The frame was rejected **before** anything was applied;
    /// the address's current generation is never substituted, and no
    /// authority is ever derived from packet bytes.
    UnknownOrStaleConnection,
    /// The connection resolved, and the frame was then refused by the
    /// application pipeline (malformed header, unsupported type, or a
    /// movement/decode refusal).
    Frame(FrameError),
}

/// The in-memory dispatch entry point: resolve an inbound movement frame
/// to its **live session** from the peer address and the server-issued
/// generation captured when the connection was established, then delegate
/// to [`process_frame`] **exactly once** with the resolved trusted
/// `SessionId`.
///
/// Unknown or stale connections are rejected before the frame is applied.
/// This is in-memory dispatch — no sockets, no RakNet integration; the
/// transport layer would supply the same (address, generation) pair it
/// captured at connection establishment.
pub fn process_frame_for_connection(
    world: &mut World,
    sessions: &mut SessionServer,
    addr: &PeerAddr,
    generation: u64,
    frame: &[u8],
    now_ms: u64,
) -> Result<ProcessedFrame, DispatchError> {
    dispatch(
        world,
        sessions,
        addr,
        generation,
        frame,
        now_ms,
        MovementPolicy::Cardinal,
    )
}

pub fn dispatch(
    world: &mut World,
    sessions: &mut SessionServer,
    addr: &PeerAddr,
    generation: u64,
    frame: &[u8],
    now_ms: u64,
    policy: MovementPolicy,
) -> Result<ProcessedFrame, DispatchError> {
    // Resolve BEFORE applying anything: a stale or unknown connection
    // never reaches the handler.
    let sid = sessions
        .resolve_connection(addr, generation)
        .ok_or(DispatchError::UnknownOrStaleConnection)?;
    // Delegate exactly once; the trusted session comes from the registry,
    // never from packet bytes or the address's current generation.
    process(world, sessions, sid, frame, now_ms, policy).map_err(DispatchError::Frame)
}

/// The one production operation: apply a complete inbound frame once
/// through the authorized handler (trusted `SessionId`, injected
/// monotonic time) and enqueue privately from that authorization.
///
/// Returns the movement [`MovementStatus`] and the [`QueueDecision`] —
/// never correction bytes. Rejected frames surface as [`FrameError`] and
/// allocate no egress state. Only a `Blocked` outcome queues; the bound
/// entity is captured at process time, so a later rebind cannot make a
/// queued correction name the wrong player. While the post-acceptance
/// cooldown is active, a fresh correction is suppressed with no state
/// change and no allocation.
pub fn process_frame(
    world: &mut World,
    sessions: &mut SessionServer,
    sid: SessionId,
    frame: &[u8],
    now_ms: u64,
) -> Result<ProcessedFrame, FrameError> {
    process(
        world,
        sessions,
        sid,
        frame,
        now_ms,
        MovementPolicy::Cardinal,
    )
}

fn process(
    world: &mut World,
    sessions: &mut SessionServer,
    sid: SessionId,
    frame: &[u8],
    now_ms: u64,
    policy: MovementPolicy,
) -> Result<ProcessedFrame, FrameError> {
    // Apply the frame exactly once, through the authorized handler.
    let outcome = apply_frame(world, sessions, sid, frame, policy)?;
    let status = MovementStatus::from_outcome(&outcome);
    let queued = match &outcome {
        MovementOutcome::Blocked {
            authoritative,
            correction,
            ..
        } => {
            // Cooldown first — without allocating egress state.
            if sessions
                .egress(sid)
                .and_then(|e| e.last_accept_ms)
                .is_some_and(|last| now_ms.saturating_sub(last) < CORRECTION_COOLDOWN_MS)
            {
                return Ok(ProcessedFrame {
                    status,
                    queued: QueueDecision::SuppressedByCooldown,
                });
            }
            // Capture the authorized binding at process time.
            let Some(entity) = sessions.entity_of(sid) else {
                return Ok(ProcessedFrame {
                    status,
                    queued: QueueDecision::IgnoredStaleBinding,
                });
            };
            let replaced = sessions.egress(sid).is_some_and(|e| e.has_pending());
            let egress = sessions
                .egress_mut(sid)
                .expect("the handler just authorized a live session");
            egress.pending = Some(Pending {
                correction: *correction,
                tile: *authoritative,
                entity,
            });
            QueueDecision::Enqueued { replaced }
        }
        MovementOutcome::NoOp { .. } | MovementOutcome::Moved { .. } => {
            QueueDecision::NotACorrection
        }
    };
    Ok(ProcessedFrame { status, queued })
}

/// Hand one correction to the bounded in-memory sink **without losing it
/// when the sink is full**.
///
/// Capacity for the trusted `SessionId` is reserved **before** anything is
/// consumed: a full sink returns [`AcceptOutcome::Deferred`] with the
/// pending bytes and the acceptance stamp **unchanged** (mirroring the
/// baseline's `Peers::maintain`, which removes an outgoing frame only on
/// `Enqueued`, never on `Deferred`). There is no second retry queue: a
/// deferred correction remains the session's single pending slot and can
/// still be replaced by a newer genuine blocked result.
///
/// When capacity exists, the freshness chain runs (session live; same
/// entity under an exclusive binding; entity resolves; stored tile equals
/// the encoded authoritative tile; network ID still names the correction's
/// online ID). A failure returns [`AcceptOutcome::Stale`] and discards the
/// pending bytes; success consumes the slot, stamps the acceptance time
/// (the cooldown anchor), and queues the correction — **queued, not
/// delivered**. Success returns a status-only [`AcceptReceipt`]; the frame
/// itself is inspected where it lives (the sink), never returned twice.
pub fn accept_correction(
    world: &World,
    sessions: &mut SessionServer,
    sink: &mut CorrectionSink,
    sid: SessionId,
    now_ms: u64,
) -> AcceptOutcome {
    // Read-only stage: is there anything to accept?
    let snapshot = {
        let Some(egress) = sessions.egress(sid) else {
            return AcceptOutcome::NothingToAccept;
        };
        let Some(pending) = egress.pending.as_ref() else {
            return AcceptOutcome::NothingToAccept;
        };
        (pending.correction, pending.tile, pending.entity)
    };

    // Reserve capacity BEFORE draining: a full sink defers without
    // touching pending bytes or the stamp.
    if !sink.has_capacity() {
        return AcceptOutcome::Deferred;
    }

    // Freshness chain.
    let (correction, tile, entity) = snapshot;
    let online_id_still_names = world
        .network_id_of(entity)
        .is_ok_and(|net| net.0 == u32::from(correction.online_id as u16));
    let fresh = sessions.state_of(sid).is_some()
        && sessions.entity_of(sid) == Some(entity)
        && sessions.binding_count(entity) == 1
        && world
            .resolve(entity)
            .is_some_and(|record| record.tile == tile)
        && online_id_still_names;

    // Mutable stage: discard stale bytes, or commit the acceptance.
    let egress = sessions.egress_mut(sid).expect("pending was just read");
    if !fresh {
        // Stale bytes are never handed off; the stamp is untouched.
        egress.pending = None;
        return AcceptOutcome::Stale;
    }
    egress.pending = None;
    egress.last_accept_ms = Some(now_ms);
    sink.push(SinkedCorrection {
        to: sid,
        correction,
        tile,
    });
    AcceptOutcome::Accepted(AcceptReceipt {
        to: sid,
        accepted_at_ms: now_ms,
    })
}

/// Whether `sid`'s session-owned egress holds pending correction bytes.
/// Physical, not filtered: a terminated session's record (and with it the
/// egress state) is already gone.
pub fn has_pending(sessions: &SessionServer, sid: SessionId) -> bool {
    sessions.has_pending_correction(sid)
}

/// Sessions holding pending correction bytes (physical count over live
/// session records).
pub fn pending_count(sessions: &SessionServer) -> usize {
    sessions.pending_egress_count()
}
