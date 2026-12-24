//! Deterministic simulation tick — the domain simulation update.
//!
//! The scheduler owns time; [`World::step`](crate::world::World::step) owns
//! movement. Time is the read-only baseline's integer elapsed approach
//! (`src/application/clock.rs`: an accumulated remainder plus whole-tick
//! division at a 100 ms step — the observed idle OnTick cadence for this
//! prototype, **not** a claim about stock AI behavior or stock tick
//! timing). Unlike the baseline's saturating clock, every limit here is
//! checked and **rejected before the clock or world is mutated**: no
//! partial catch-up, no silent saturation.
//!
//! Actors hold standing movement intents: each tick re-applies the intent
//! through `World::step` and records an ordered outcome per actor
//! (`Moved` / `Refused` with the authoritative tile / `Gone`). A `Gone`
//! actor is deregistered, so a despawned entity's intent can never act on
//! its slot replacement.
//!
//! No session, network, transport, pathfinding, or tick persistence is
//! involved; tests drive the production `advance` API with injected
//! durations, never sleeps. Tests never call `World::step` directly: the
//! `world_mut` accessor exists for setup and assertions and, being
//! `&mut World`, does expose `step` — it is simply not used for movement
//! proofs.

use crate::world::{Direction, EntityHandle, StepError, World};

/// Tick step in whole milliseconds (baseline idle OnTick cadence).
pub const TICK_MS: u64 = 100;

/// Default bound on catch-up ticks per `advance` call.
pub const DEFAULT_MAX_TICKS_PER_CALL: u64 = 10;

/// A registered actor: a world entity with a standing movement intent.
struct Actor {
    entity: EntityHandle,
    intent: Direction,
}

/// Why an actor could not be registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorError {
    /// The entity does not resolve in the world.
    EntityNotLive,
    /// The entity already holds a standing intent; two intents on one
    /// entity would step it twice per tick.
    AlreadyRegistered,
}

/// Why an advance was rejected. Every rejection happens **before** the
/// clock or world is mutated; a rejected advance changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvanceError {
    /// `elapsed + ms` would overflow the integer accumulator.
    ElapsedOverflow,
    /// The advance would run more than `max_ticks_per_call` catch-up
    /// ticks; oversized advances are refused, not truncated.
    OversizedCatchup {
        requested_ms: u64,
        would_run_ticks: u64,
        max_ticks_per_call: u64,
    },
    /// The tick counter would overflow `u64`; refused before mutation.
    TickCounterOverflow,
}

/// What one actor did (or failed to do) during one tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorOutcome {
    /// The intent moved the entity; `from` is the stored tile before the
    /// step, `to` the committed tile.
    Moved {
        entity: EntityHandle,
        from: (i32, i32, i32),
        to: (i32, i32, i32),
    },
    /// `World::step` refused; `at` is the authoritative tile the entity
    /// still occupies and `reason` the world's refusal.
    Refused {
        entity: EntityHandle,
        reason: StepError,
        at: (i32, i32, i32),
    },
    /// The actor's entity was despawned; its intent is deregistered and
    /// can never act on a slot replacement.
    Gone { entity: EntityHandle },
}

/// Why a pursuer stood still during a tick. Every reason is observable:
/// the host never has to guess why nothing moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PursuitIdle {
    /// No live target: every injected target entity is gone, or none was
    /// injected. The pursuer visibly idles.
    NoTarget,
    /// A target exists but the loaded map plus the current gate states
    /// leave no open crossing route from the pursuer's tile to it.
    Unreachable,
    /// The pursuer already occupies the target's tile.
    InPosition,
}

/// What one pursuer did (or failed to do) during one tick. Pursuers move
/// through the same authoritative path (`World::step`) as every other
/// actor; the simulation only chooses the direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PursuitOutcome {
    /// The pursuer committed one step toward its target.
    Moved {
        entity: EntityHandle,
        from: (i32, i32, i32),
        to: (i32, i32, i32),
    },
    /// The pursuer stood still; `reason` is the observable cause.
    Idle {
        entity: EntityHandle,
        at: (i32, i32, i32),
        reason: PursuitIdle,
    },
    /// The planner and the world disagreed (the world refused the step the
    /// gate-aware planner considered open). Reported honestly; no move.
    Refused {
        entity: EntityHandle,
        reason: StepError,
        at: (i32, i32, i32),
    },
    /// The pursuer reached a non-downed target's tile: the simulation
    /// **downed** that player as a consequence of the contact. The player
    /// stays where they are; a normal movement report can no longer move
    /// them until another live, non-downed player reaches their tile.
    Contact {
        entity: EntityHandle,
        target: EntityHandle,
        at: (i32, i32, i32),
    },
    /// The pursuer's entity was despawned; it is deregistered and can
    /// never act on a slot replacement.
    Gone { entity: EntityHandle },
}

/// One recovery outcome: a downed player was lifted because another live,
/// non-downed player stood on their tile at the tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Lifted {
        entity: EntityHandle,
        tile: (i32, i32, i32),
        rescuer: EntityHandle,
    },
}

/// One tick's ordered outcomes across all registered actors and pursuers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickOutcome {
    /// 1-based tick number.
    pub tick: u64,
    pub actors: Vec<ActorOutcome>,
    /// Pursuer outcomes in registration order.
    pub pursuits: Vec<PursuitOutcome>,
    /// Recovery outcomes in contact order (a downed player lifted by a
    /// rescuer standing on their tile at this tick).
    pub recoveries: Vec<RecoveryOutcome>,
}

/// The observable result of one `advance` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickReport {
    /// Ticks run by this call (may be 0).
    pub ticks_run: u64,
    /// Total ticks completed since construction.
    pub total_ticks: u64,
    /// Unconsumed whole-millisecond remainder after this call.
    pub remainder_ms: u64,
    /// Ordered per-tick outcomes for the ticks this call ran.
    pub outcomes: Vec<TickOutcome>,
}

/// The scheduler: owns integer simulation time, the registered actors, and
/// the world they act through.
pub struct Simulation {
    world: World,
    actors: Vec<Actor>,
    /// Pursuing entities in registration order. The simulation chooses
    /// each pursuer's direction; the host only spawns and advances.
    pursuers: Vec<EntityHandle>,
    /// Injected pursuit targets (live player entities), refreshed by the
    /// application before each advance; never owned by the scheduler.
    pursuit_targets: Vec<EntityHandle>,
    elapsed_ms: u64,
    ticks: u64,
    max_ticks_per_call: u64,
}

impl Simulation {
    pub fn new(world: World) -> Self {
        Self::with_limits(world, DEFAULT_MAX_TICKS_PER_CALL)
    }

    pub fn with_limits(world: World, max_ticks_per_call: u64) -> Self {
        Self {
            world,
            actors: Vec::new(),
            pursuers: Vec::new(),
            pursuit_targets: Vec::new(),
            elapsed_ms: 0,
            ticks: 0,
            max_ticks_per_call,
        }
    }

    /// Register a live entity with a standing intent. The intent is
    /// re-applied every tick through `World::step`.
    pub fn add_actor(&mut self, entity: EntityHandle, intent: Direction) -> Result<(), ActorError> {
        if self.world.resolve(entity).is_none() {
            return Err(ActorError::EntityNotLive);
        }
        if self.actors.iter().any(|a| a.entity == entity) {
            return Err(ActorError::AlreadyRegistered);
        }
        self.actors.push(Actor { entity, intent });
        Ok(())
    }

    /// Set or **replace** a live entity's standing intent: an unregistered
    /// entity is registered, a registered one has its intent replaced.
    /// Same liveness checks as [`Simulation::add_actor`](Self::add_actor);
    /// no second registration path is created.
    pub fn set_intent(
        &mut self,
        entity: EntityHandle,
        intent: Direction,
    ) -> Result<(), ActorError> {
        if self.world.resolve(entity).is_none() {
            return Err(ActorError::EntityNotLive);
        }
        match self.actors.iter_mut().find(|a| a.entity == entity) {
            Some(actor) => actor.intent = intent,
            None => self.actors.push(Actor { entity, intent }),
        }
        Ok(())
    }

    /// Advance simulated time by an injected duration (milliseconds) and
    /// run every tick that becomes due.
    ///
    /// All rejections — elapsed overflow, oversized catch-up, tick-counter
    /// overflow — happen before the clock or world is mutated, so a
    /// rejected advance changes nothing and runs no tick.
    /// Register a live entity as a **pursuer**: the simulation chooses
    /// its direction every tick (target selection plus a directed,
    /// gate-aware search over the loaded map) and the move goes through
    /// `World::step`. An entity cannot hold both a standing intent and a
    /// pursuit (`AlreadyRegistered`).
    pub fn add_pursuer(&mut self, entity: EntityHandle) -> Result<(), ActorError> {
        if self.world.resolve(entity).is_none() {
            return Err(ActorError::EntityNotLive);
        }
        if self.actors.iter().any(|a| a.entity == entity) || self.pursuers.contains(&entity) {
            return Err(ActorError::AlreadyRegistered);
        }
        self.pursuers.push(entity);
        Ok(())
    }

    /// Inject the pursuit targets (live player entities) for the next
    /// tick phase. The application refreshes this from the session
    /// registry before every advance; a target that leaves the world
    /// simply drops out of selection.
    pub fn set_pursuit_targets(&mut self, targets: &[EntityHandle]) {
        self.pursuit_targets = targets.to_vec();
    }

    /// The number of registered pursuers.
    pub fn pursuer_count(&self) -> usize {
        self.pursuers.len()
    }

    pub fn advance(&mut self, ms: u64) -> Result<TickReport, AdvanceError> {
        // --- checks first: nothing is mutated below this line until all pass
        let total = self
            .elapsed_ms
            .checked_add(ms)
            .ok_or(AdvanceError::ElapsedOverflow)?;
        let due = total / TICK_MS - self.elapsed_ms / TICK_MS;
        if due > self.max_ticks_per_call {
            return Err(AdvanceError::OversizedCatchup {
                requested_ms: ms,
                would_run_ticks: due,
                max_ticks_per_call: self.max_ticks_per_call,
            });
        }
        let new_ticks = self
            .ticks
            .checked_add(due)
            .ok_or(AdvanceError::TickCounterOverflow)?;

        // --- checks passed: commit the clock, then run the due ticks.
        self.elapsed_ms = total;
        self.ticks = new_ticks;
        let completed_before = new_ticks - due;
        let mut outcomes = Vec::new();
        for i in 0..due {
            let tick_no = completed_before + i + 1;
            let (actors, pursuits, recoveries) = self.run_tick();
            outcomes.push(TickOutcome {
                tick: tick_no,
                actors,
                pursuits,
                recoveries,
            });
        }
        Ok(TickReport {
            ticks_run: due,
            total_ticks: self.ticks,
            remainder_ms: self.elapsed_ms % TICK_MS,
            outcomes,
        })
    }

    /// Total ticks completed so far (read-only; the scheduler is the only
    /// path that runs ticks).
    pub fn total_ticks(&self) -> u64 {
        self.ticks
    }

    /// Apply every standing intent through the world's single movement
    /// path, recording ordered outcomes; deregister gone actors.
    fn run_tick(&mut self) -> (Vec<ActorOutcome>, Vec<PursuitOutcome>, Vec<RecoveryOutcome>) {
        let mut outcomes = Vec::new();
        for actor in &self.actors {
            let before = self.world.resolve(actor.entity).map(|r| r.tile);
            let Some(before_tile) = before else {
                outcomes.push(ActorOutcome::Gone {
                    entity: actor.entity,
                });
                continue;
            };
            match self.world.step(actor.entity, actor.intent) {
                Ok(record) => outcomes.push(ActorOutcome::Moved {
                    entity: actor.entity,
                    from: before_tile,
                    to: record.tile,
                }),
                Err(reason) => outcomes.push(ActorOutcome::Refused {
                    entity: actor.entity,
                    reason,
                    at: before_tile,
                }),
            }
        }
        let alive: Vec<EntityHandle> = self
            .actors
            .iter()
            .map(|a| a.entity)
            .filter(|e| self.world.resolve(*e).is_some())
            .collect();
        self.actors.retain(|a| alive.contains(&a.entity));

        // Pursuit phase: each pursuer chooses its own direction from the
        // loaded map, gate states included, and moves through the same
        // authoritative `World::step`.
        let mut pursuits = Vec::new();
        let targets = std::mem::take(&mut self.pursuit_targets);
        let pursuers = self.pursuers.clone();
        for entity in pursuers {
            pursuits.push(self.pursuit_step(entity, &targets));
        }
        self.pursuit_targets = targets;
        let alive: Vec<EntityHandle> = self
            .pursuers
            .iter()
            .copied()
            .filter(|e| self.world.resolve(*e).is_some())
            .collect();
        self.pursuers.retain(|e| alive.contains(e));

        use crate::world::EntityKind;
        // Recovery phase: a downed player is lifted when another live,
        // non-downed, **connected and bound** teammate stands on their
        // tile at this tick. The rescuer must be one of the injected
        // targets (the registry-derived, connected+bound player list the
        // application refreshes before the tick): a retained but
        // disconnected player standing on the tile can never lift.
        // Contact order keeps the outcome deterministic.
        let mut recoveries = Vec::new();
        let downed = self.world.downed_entities();
        for entity in downed {
            let Some(record) = self.world.resolve(entity) else {
                continue;
            };
            let tile = record.tile;
            let rescuer = self
                .pursuit_targets
                .iter()
                .find(|candidate| {
                    **candidate != entity
                        && self.world.resolve(**candidate).is_some_and(|r| {
                            r.kind == EntityKind::Player
                                && !self.world.is_downed(**candidate)
                                && r.tile == tile
                        })
                })
                .copied();
            if let Some(rescuer) = rescuer {
                // Lift can only fail for a stale handle; downed_entities
                // filtered above, so this is checked, not assumed.
                if self.world.lift(entity).is_ok() {
                    recoveries.push(RecoveryOutcome::Lifted {
                        entity,
                        tile,
                        rescuer,
                    });
                }
            }
        }
        (outcomes, pursuits, recoveries)
    }

    /// One pursuer's deterministic tick resolution:
    ///
    /// 1. **Contact**: if the pursuer stands on a non-downed target's
    ///    tile, the simulation downs that player (first in injection
    ///    order) — no movement this tick.
    /// 2. **Target selection**: among the remaining non-downed targets,
    ///    the first whose reverse distance field reaches the pursuer's
    ///    tile (a downed target is never pursued; an unreachable one is
    ///    skipped in favour of a reachable one — the pursuer turns toward
    ///    whoever it can actually reach).
    /// 3. **Step**: the strictly-improving neighbour in the fixed
    ///    `North, East, South, West` order, through `World::step`.
    /// 4. **Idle**: camping on a downed target (`InPosition`), no active
    ///    target (`NoTarget`), or no open route (`Unreachable`).
    ///
    /// Nothing here moves an entity except `World::step` — the same
    /// authoritative path as every other actor.
    fn pursuit_step(&mut self, entity: EntityHandle, targets: &[EntityHandle]) -> PursuitOutcome {
        use crate::world::{Direction, EntityKind};

        let dirs = [
            Direction::North,
            Direction::East,
            Direction::South,
            Direction::West,
        ];
        let Some(record) = self.world.resolve(entity) else {
            return PursuitOutcome::Gone { entity };
        };
        let at = record.tile;

        // Eligible targets: live players, in injection order.
        let eligible: Vec<(EntityHandle, (i32, i32, i32))> = targets
            .iter()
            .filter_map(|t| {
                self.world
                    .resolve(*t)
                    .filter(|r| r.kind == EntityKind::Player)
                    .map(|r| (*t, r.tile))
            })
            .collect();

        // 1. Contact: standing on a non-downed target's tile downs them.
        for (target, tile) in &eligible {
            if *tile == at && !self.world.is_downed(*target) {
                // Checked live above with no mutation between: down cannot
                // fail here.
                self.world
                    .down(*target)
                    .expect("target resolved live above; down is infallible for a live entity");
                return PursuitOutcome::Contact {
                    entity,
                    target: *target,
                    at,
                };
            }
        }

        // 2. Selection: the first non-downed target whose distance field
        //    reaches the pursuer's tile.
        let mut selected = None;
        for (target, tile) in &eligible {
            if self.world.is_downed(*target) {
                continue;
            }
            let field = self.distance_field(*tile, &dirs);
            if field.contains_key(&at) {
                selected = Some((*target, field));
                break;
            }
        }
        let Some((target, field)) = selected else {
            // No reachable, non-downed target. Distinguish the causes:
            // camping on a downed target vs. nothing active at all.
            let camping = eligible
                .iter()
                .any(|(t, tile)| *tile == at && self.world.is_downed(*t));
            return PursuitOutcome::Idle {
                entity,
                at,
                reason: if camping {
                    PursuitIdle::InPosition
                } else if eligible.is_empty() {
                    PursuitIdle::NoTarget
                } else {
                    PursuitIdle::Unreachable
                },
            };
        };

        // 3. The strictly-improving, gate-aware neighbour; ties break in
        //    the fixed direction order (first found wins).
        let Some(&dz) = field.get(&at) else {
            return PursuitOutcome::Idle {
                entity,
                at,
                reason: PursuitIdle::Unreachable,
            };
        };
        let mut best: Option<(u32, Direction)> = None;
        for dir in dirs {
            let (dx, dy) = dir.delta();
            let Some(nx) = at.0.checked_add(dx) else {
                continue;
            };
            let Some(ny) = at.1.checked_add(dy) else {
                continue;
            };
            let n = (nx, ny, at.2);
            if !self.world.tile_exists(n.0, n.1, n.2) {
                continue;
            }
            if self.world.crossing_open(at.0, at.1, at.2, dir) != Some(true) {
                continue;
            }
            let Some(&dn) = field.get(&n) else { continue };
            if dn < dz && best.is_none_or(|(bd, _)| dn < bd) {
                best = Some((dn, dir));
            }
        }
        let Some((_, dir)) = best else {
            // The field reaches this tile, so a path exists; an empty
            // improvement set would mean planner/world drift. Report it.
            let _ = target;
            return PursuitOutcome::Idle {
                entity,
                at,
                reason: PursuitIdle::Unreachable,
            };
        };

        // 4. The committed move: the same authoritative path as everyone
        //    else.
        match self.world.step(entity, dir) {
            Ok(record) => PursuitOutcome::Moved {
                entity,
                from: at,
                to: record.tile,
            },
            Err(reason) => PursuitOutcome::Refused { entity, reason, at },
        }
    }

    /// Reverse breadth-first distance field: `dist[m]` is the number of
    /// steps from `m` to `from` over **directed** crossings the
    /// authoritative decision permits (`crossing_open(m, opposite(dir))`,
    /// gates included). Tiles with no route to `from` are absent. The
    /// planner and `step` share the one crossing query, so a pursuer can
    /// never plan a crossing the world would refuse.
    fn distance_field(
        &self,
        from: (i32, i32, i32),
        dirs: &[Direction; 4],
    ) -> std::collections::HashMap<(i32, i32, i32), u32> {
        use std::collections::{HashMap, VecDeque};
        let mut dist: HashMap<(i32, i32, i32), u32> = HashMap::new();
        dist.insert(from, 0);
        let mut queue = VecDeque::from([from]);
        while let Some(n) = queue.pop_front() {
            let d = dist[&n];
            for dir in dirs {
                let (dx, dy) = dir.delta();
                let Some(mx) = n.0.checked_add(dx) else {
                    continue;
                };
                let Some(my) = n.1.checked_add(dy) else {
                    continue;
                };
                let m = (mx, my, n.2);
                if dist.contains_key(&m) || !self.world.tile_exists(m.0, m.1, m.2) {
                    continue;
                }
                if self.world.crossing_open(m.0, m.1, m.2, dir.opposite()) != Some(true) {
                    continue;
                }
                dist.insert(m, d + 1);
                queue.push_back(m);
            }
        }
        dist
    }

    // --- observability (setup/assertion surface; the scheduler is the only
    // path that steps actors during ticks) ---

    pub fn world(&self) -> &World {
        &self.world
    }

    /// Setup/assertion access to the world (despawn, spawn replacements,
    /// tile queries). Correction to an earlier doc claim: this returns
    /// `&mut World`, which **does** expose `World::step` — the tests
    /// deliberately use it only for setup and assertions, and every movement
    /// proof goes through `advance`. The accessor adds no stepping path of
    /// its own.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    pub fn remainder_ms(&self) -> u64 {
        self.elapsed_ms % TICK_MS
    }

    pub fn actor_count(&self) -> usize {
        self.actors.len()
    }

    pub fn max_ticks_per_call(&self) -> u64 {
        self.max_ticks_per_call
    }
}
