//! Session lifecycle — the second foundation, and the first portfolio
//! challenge to the world-identity design.
//!
//! A `SessionServer` owns connection lifecycle: connect, authenticate,
//! enter-world (slot allocation), leave/peer-gone/kick. It proves the
//! boundaries the `network` and `session` subsystems must respect:
//!
//! - a session must authenticate before it may enter the world;
//! - slots are finite and exactly accounted for (exhaustion, release, reuse);
//! - session IDs are monotonic and never reused, so a stale handle cannot
//!   act on a connection even when the peer *address* is recycled — the
//!   session-level analogue of the baseline's "peer generation check prevents
//!   admitting recycled socket addresses". Rejection (bad credentials, kick)
//!   *terminates and removes* the session; no `Rejected` state is exposed;
//! - a peer address with a live session refuses overlapping reconnects
//!   (`DuplicatePeer`) without evicting or disturbing the live session in
//!   any way, and a late `peer_gone` for a terminated session ID cannot
//!   disturb a replacement that reused the address and slot;
//! - session-ID and generation allocation fail explicitly (`IdExhausted`)
//!   at the counter limit — no wrapping, no panic, no partial registration;
//!   non-reuse therefore holds for every issuable ID;
//! - a session may *reference* a world entity while in-world, but does not
//!   own it: leaving drops the reference, never the entity;
//! - every transition is appended to an ordered event log for diagnostics.
//!
//! No transport, no packet decoding and no gameplay authority lives here;
//! this is lifecycle state only.

use crate::outbox::SessionEgress;
use crate::world::EntityHandle;
use std::collections::HashMap;

/// Monotonic, never-reused session identifier. Distinct from [`EntityHandle`],
/// network IDs and save IDs by type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SessionId(pub u32);

/// Peer endpoint address. Modeled as an opaque string; the lifecycle layer
/// never parses it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PeerAddr(pub String);

/// Why a lifecycle operation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// Credentials failed; the session was terminated.
    BadCredentials,
    /// The session is not in a state that allows this operation.
    NotAuthenticated,
    /// All world slots are occupied.
    SlotsExhausted,
    /// The session handle is unknown or was terminated (possibly its peer
    /// address was recycled by a newer connection).
    UnknownSession,
    /// The peer address already has a live session; the connection was
    /// refused without disturbing the live one.
    DuplicatePeer,
    /// Session-ID or generation allocation reached its limit; the refused
    /// connection was not registered in any way.
    IdExhausted,
}

/// Lifecycle states a session can occupy. There is deliberately no
/// `Rejected` state: rejection terminates and removes the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    AwaitingAuth,
    Authenticated,
    InWorld,
}

/// Ordered, observable lifecycle events (diagnostics; `tracing` can adopt
/// this shape later without changing the state machine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogEvent {
    Connected { peer: String, generation: u64 },
    Authenticated,
    RejectedBadCredentials,
    EnteredWorld { slot: usize },
    Left { abrupt: bool },
    Kicked,
}

#[derive(Clone, Debug)]
struct Session {
    state: SessionState,
    peer: PeerAddr,
    generation: u64,
    slot: Option<usize>,
    entity: Option<EntityHandle>,
    /// Session-owned egress state (optional correction bytes +
    /// acceptance cooldown stamp). Tied to the private session record: the
    /// common termination path removes the record, which drops this state
    /// **synchronously** — no caller-triggered pruning, no retained
    /// invisible entries.
    egress: Option<SessionEgress>,
}

/// The lifecycle authority: sessions, slots, per-peer generations and the
/// event log.
pub struct SessionServer {
    sessions: HashMap<SessionId, Session>,
    slots: Vec<Option<SessionId>>,
    generations: HashMap<PeerAddr, u64>,
    peer_to_session: HashMap<PeerAddr, SessionId>,
    next_session: u32,
    next_generation: u64,
    log: Vec<(SessionId, LogEvent)>,
}

impl SessionServer {
    pub fn new(max_slots: usize) -> Self {
        Self {
            sessions: HashMap::new(),
            slots: vec![None; max_slots],
            generations: HashMap::new(),
            peer_to_session: HashMap::new(),
            next_session: 1,
            next_generation: 1,
            log: Vec::new(),
        }
    }

    /// Accept a connection.
    ///
    /// Refuses with `DuplicatePeer` when the address already has a live
    /// session, leaving the live session, its slot, entity reference, state
    /// and generation untouched. On success issues a fresh session ID and
    /// peer generation; allocation limits fail explicitly with `IdExhausted`
    /// before any state is mutated, so a refused connection is never
    /// partially registered. The peer address may be recycled across
    /// connections, but old session IDs never address the new connection.
    pub fn connect(&mut self, peer: PeerAddr) -> Result<(SessionId, u64), RejectReason> {
        if self.peer_to_session.contains_key(&peer) {
            return Err(RejectReason::DuplicatePeer);
        }
        if self.next_session == u32::MAX {
            return Err(RejectReason::IdExhausted);
        }
        let current = *self.generations.get(&peer).unwrap_or(&0);
        let generation = self
            .next_generation
            .max(current.checked_add(1).ok_or(RejectReason::IdExhausted)?);
        if generation == u64::MAX {
            return Err(RejectReason::IdExhausted);
        }

        // All checks passed: commit. Nothing above mutated any state.
        let peer_string = format!("{peer:?}");
        let sid = SessionId(self.next_session);
        self.next_session += 1;
        self.next_generation = generation + 1;
        self.peer_to_session.insert(peer.clone(), sid);
        self.generations.insert(peer.clone(), generation);
        self.sessions.insert(
            sid,
            Session {
                state: SessionState::AwaitingAuth,
                peer,
                generation,
                slot: None,
                entity: None,
                egress: None,
            },
        );
        self.log.push((
            sid,
            LogEvent::Connected {
                peer: peer_string,
                generation,
            },
        ));
        Ok((sid, generation))
    }

    /// Credentials check. Only an `AwaitingAuth` session may authenticate;
    /// failure terminates the session and consumes no slot.
    pub fn authenticate(
        &mut self,
        sid: SessionId,
        credentials_ok: bool,
    ) -> Result<(), RejectReason> {
        let session = self.require_live(sid)?;
        if session.state != SessionState::AwaitingAuth {
            return Err(RejectReason::NotAuthenticated);
        }
        if !credentials_ok {
            self.terminate(sid, LogEvent::RejectedBadCredentials);
            return Err(RejectReason::BadCredentials);
        }
        let session = self.sessions.get_mut(&sid).expect("live");
        session.state = SessionState::Authenticated;
        self.log.push((sid, LogEvent::Authenticated));
        Ok(())
    }

    /// Allocate a world slot. Requires `Authenticated`; exhaustion is a hard
    /// refusal, and slots are released exactly on leave/kick.
    pub fn enter_world(&mut self, sid: SessionId) -> Result<usize, RejectReason> {
        let session = self.require_live(sid)?;
        if session.state != SessionState::Authenticated {
            return Err(RejectReason::NotAuthenticated);
        }
        let slot = self
            .slots
            .iter()
            .position(|s| s.is_none())
            .ok_or(RejectReason::SlotsExhausted)?;
        self.slots[slot] = Some(sid);
        let session = self.sessions.get_mut(&sid).expect("live");
        session.state = SessionState::InWorld;
        session.slot = Some(slot);
        self.log.push((sid, LogEvent::EnteredWorld { slot }));
        Ok(slot)
    }

    /// Graceful leave: releases the slot and the entity reference, then
    /// terminates the session. The world entity itself is NOT owned here.
    pub fn leave(&mut self, sid: SessionId) -> Result<(), RejectReason> {
        self.require_live(sid)?;
        self.terminate(sid, LogEvent::Left { abrupt: false });
        Ok(())
    }

    /// Abrupt peer loss (EOF/timeout): same accounting as `leave`, logged as
    /// abrupt.
    pub fn peer_gone(&mut self, sid: SessionId) -> Result<(), RejectReason> {
        self.require_live(sid)?;
        self.terminate(sid, LogEvent::Left { abrupt: true });
        Ok(())
    }

    /// Administrative kick: terminates the session and releases its slot.
    pub fn kick(&mut self, sid: SessionId) -> Result<(), RejectReason> {
        self.require_live(sid)?;
        self.terminate(sid, LogEvent::Kicked);
        Ok(())
    }

    /// Bind a world entity to an in-world session. The session references,
    /// never owns, the entity.
    pub fn bind_entity(
        &mut self,
        sid: SessionId,
        entity: EntityHandle,
    ) -> Result<(), RejectReason> {
        let session = self.require_live(sid)?;
        if session.state != SessionState::InWorld {
            return Err(RejectReason::NotAuthenticated);
        }
        let session = self.sessions.get_mut(&sid).expect("live");
        session.entity = Some(entity);
        Ok(())
    }

    pub fn entity_of(&self, sid: SessionId) -> Option<EntityHandle> {
        self.sessions.get(&sid).and_then(|s| s.entity)
    }

    /// How many live sessions hold a binding to this entity. Read-only
    /// query used by movement reports to require **exclusive** control:
    /// a count above one makes the binding ambiguous.
    pub fn binding_count(&self, entity: EntityHandle) -> usize {
        self.sessions
            .values()
            .filter(|s| s.entity == Some(entity))
            .count()
    }

    pub fn state_of(&self, sid: SessionId) -> Option<SessionState> {
        self.sessions.get(&sid).map(|s| s.state)
    }

    pub fn slot_of(&self, sid: SessionId) -> Option<usize> {
        self.sessions.get(&sid).and_then(|s| s.slot)
    }

    /// Resolve a live session from a peer address and the **server-issued
    /// generation captured when that connection was established** (the
    /// value `connect` returned). `None` means unknown or stale — the
    /// connection was terminated or superseded; callers must not substitute
    /// the address's current generation. Generations increase strictly per
    /// address and one live session per address exists (`DuplicatePeer`),
    /// so a match is unique.
    pub fn resolve_connection(&self, addr: &PeerAddr, generation: u64) -> Option<SessionId> {
        let sid = *self.peer_to_session.get(addr)?;
        (self.generation_of(sid) == Some(generation)).then_some(sid)
    }

    pub fn generation_of(&self, sid: SessionId) -> Option<u64> {
        self.sessions.get(&sid).map(|s| s.generation)
    }

    pub fn peer_of(&self, sid: SessionId) -> Option<&PeerAddr> {
        self.sessions.get(&sid).map(|s| &s.peer)
    }

    pub fn live_sessions(&self) -> usize {
        self.sessions.len()
    }

    pub fn occupied_slots(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// How many sessions have entered the world **and** hold a bound
    /// entity — the "active in-world players" the simulation's
    /// pause-when-empty policy counts. Retained entities (e.g. the
    /// owner's player after a disconnect) are deliberately not counted:
    /// only live, in-world, bound sessions are.
    pub fn active_in_world_players(&self) -> usize {
        self.sessions
            .values()
            .filter(|s| s.state == SessionState::InWorld && s.entity.is_some())
            .count()
    }

    /// The entities of live, in-world sessions with a bound player, in
    /// deterministic `SessionId` order. Disconnected sessions drop out:
    /// their retained players stay in the world but are no longer listed,
    /// so a pursuer re-targets a live connection or idles.
    pub fn bound_player_entities(&self) -> Vec<EntityHandle> {
        let mut pairs: Vec<(SessionId, EntityHandle)> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.state == SessionState::InWorld)
            .filter_map(|(sid, s)| s.entity.map(|e| (*sid, e)))
            .collect();
        pairs.sort_by_key(|(sid, _)| sid.0);
        pairs.into_iter().map(|(_, e)| e).collect()
    }

    pub fn log(&self) -> &[(SessionId, LogEvent)] {
        &self.log
    }

    // --- session-owned egress (correction outbox) --------------------------
    //
    // The outbox module drives these hooks; the state lives IN the session
    // record, so termination releases it synchronously and the counts below
    // observe physical state directly (never a pruned/filtered view).

    /// The session's egress state, allocating it on first use. `None` only
    /// when the session itself is gone.
    pub fn egress_mut(&mut self, sid: SessionId) -> Option<&mut SessionEgress> {
        self.sessions
            .get_mut(&sid)
            .map(|s| s.egress.get_or_insert_with(SessionEgress::default))
    }

    /// The session's egress state without allocating.
    pub fn egress(&self, sid: SessionId) -> Option<&SessionEgress> {
        self.sessions.get(&sid).and_then(|s| s.egress.as_ref())
    }

    /// Whether `sid`'s session-owned egress holds a pending correction.
    pub fn has_pending_correction(&self, sid: SessionId) -> bool {
        self.egress(sid).is_some_and(|e| e.has_pending())
    }

    /// Physically allocated egress states (sessions holding pending bytes,
    /// cooldown stamps, or both). Falls to zero as sessions terminate —
    /// synchronously, with no caller-triggered pruning.
    pub fn allocated_egress_count(&self) -> usize {
        self.sessions
            .values()
            .filter(|s| s.egress.is_some())
            .count()
    }

    /// Allocated egress states holding pending correction bytes.
    pub fn pending_egress_count(&self) -> usize {
        self.sessions
            .values()
            .filter(|s| s.egress.as_ref().is_some_and(|e| e.has_pending()))
            .count()
    }

    /// Allocated egress states holding an acceptance-cooldown stamp.
    pub fn accepted_egress_count(&self) -> usize {
        self.sessions
            .values()
            .filter(|s| s.egress.as_ref().is_some_and(|e| e.has_accept_stamp()))
            .count()
    }

    fn require_live(&self, sid: SessionId) -> Result<&Session, RejectReason> {
        self.sessions.get(&sid).ok_or(RejectReason::UnknownSession)
    }

    fn terminate(&mut self, sid: SessionId, event: LogEvent) {
        if let Some(session) = self.sessions.remove(&sid) {
            if let Some(slot) = session.slot {
                self.slots[slot] = None;
            }
            self.peer_to_session.remove(&session.peer);
            // next_generation is global, strictly increasing and checked
            // before allocation. Old source ports need no tombstones.
            self.generations.remove(&session.peer);
            self.log.push((sid, event));
        }
    }
}
