//! The playable two-player command loop: one consistent turn rule, one
//! operator-facing scene view, and the existing authoritative paths
//! underneath.
//!
//! # Turn rule (documented, applied throughout)
//!
//! - **A turn is a block of action commands ended by a blank line (or
//!   `endturn`, or end of input).** Within one turn each player may take
//!   **at most one action**; a second action by the same player in the
//!   same turn is an error and has no effect.
//! - **The simulation advances on a fixed cadence: one tick (100 ms) at
//!   the end of every second turn.** The cadence is regular — waiting,
//!   idling, or a refused action never freezes pursuit and never buys
//!   extra actions.
//! - **Pace** (the documented tuning): a player moves one tile per
//!   action; the zombie moves one tile per tick, i.e. one tile per two
//!   turns. Players are individually faster than the zombie, which is
//!   what makes a rescue under active pursuit possible; geometry and
//!   gates still shape every encounter.
//! - **A refused action still counts as that player's action**: a move
//!   into a closed edge, a move while downed, or a refused gate install
//!   marks the player as acted. No refunds, no extra actions.
//! - View/meta commands (`help`, `scene`, `map [radius]`) never consume
//!   a turn and never end it; an unparseable line is a parse error.
//!
//! # Command vocabulary
//!
//! ```text
//! A north|south|east|west     player A moves one tile (movement report path)
//! B north|south|east|west     player B moves one tile
//! A wait | B wait             explicit wait (that player's action for the turn)
//! A gate north|... | B ...    operator installs a gate between the acting
//!                             player's tile and the neighbour in that direction
//! A open | A close            set a gate state (the acting player must stand
//!   (same for B)              at an endpoint of a gate installed this session)
//! (blank line) | endturn      end the turn: the cadence may advance a tick
//! help                        list commands and the rule
//! scene                       reprint the scene (no turn consumed)
//! map [radius]                wider map view centred on A (1..=20)
//! quit                        leave and finish the session
//! ```
//!
//! # Authority
//!
//! Movement goes through `Application::handle_frame` (the movement-report
//! path), gates through `Application::install_gate` / `set_gate`, scene
//! reads through the observer feeds. The loop adds no authority of its
//! own: it never teleports, never sets player condition, and never steers
//! the zombie — the simulation chooses every zombie step.
//!
//! # Setup (documented, at construction)
//!
//! `PlaySession::new` performs the documented starting setup: fresh
//! startup from the verified terrain body, admission of principals 1 (A)
//! and 2 (B), and a pursuer spawned at the second tile of the map-
//! determined route from the prepared spawn. Everything after that is
//! operator commands.

use std::collections::{HashMap, VecDeque};

use crate::application::GateRef;
use crate::application::{Application, Authorization, ChangeFeed, OwnerId, WorldChange};
use crate::outbox::MovementStatus;
use crate::player::{MOVEMENT_FRAME_MARKER, PLAYER_UPDATE_RELIABLE};
use crate::prepared_terrain::PREPARED_SPAWN;
use crate::session::PeerAddr;
use crate::simulation::PursuitOutcome;
use crate::world::{Direction, EntityKind};

/// The WALK body fixture: one complete movement-report body from the
/// 42.22.2 server JAR (the same established fixture the examples use).
/// Only the reported x/y are re-pointed per step.
const WALK_HEX: &str = "0000014628420046206e00000000003f00000000000000400000000812340000ffff";

fn walk_body() -> [u8; 34] {
    let bytes = (0..WALK_HEX.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&WALK_HEX[i..i + 2], 16).expect("valid fixture hex"))
        .collect::<Vec<u8>>();
    assert_eq!(bytes.len(), 34, "the WALK fixture is 34 bytes");
    let mut out = [0u8; 34];
    out.copy_from_slice(&bytes);
    out
}

fn walk_at(tile: (i32, i32, i32)) -> Vec<u8> {
    let mut v = walk_body().to_vec();
    v[3..7].copy_from_slice(&((tile.0 as f32) + 0.5).to_be_bytes());
    v[7..11].copy_from_slice(&((tile.1 as f32) + 0.5).to_be_bytes());
    v
}

fn movement_frame(body: &[u8]) -> Vec<u8> {
    let mut f = vec![
        MOVEMENT_FRAME_MARKER,
        (PLAYER_UPDATE_RELIABLE >> 8) as u8,
        (PLAYER_UPDATE_RELIABLE & 0xff) as u8,
    ];
    f.extend_from_slice(body);
    f
}

/// One player side of the loop.
#[derive(Clone, Copy)]
struct Side {
    name: &'static str,
    admission: crate::application::Admission,
    net_id: u32,
}

/// A gate the session installed, remembered so `open`/`close` can address
/// it through the instance-scoped reference.
struct KnownGate {
    gate: GateRef,
    a: (i32, i32, i32),
    b: (i32, i32, i32),
    open: bool,
}

/// The playable session: setup, the turn loop, and the scene view.
pub struct PlaySession {
    app: Application,
    sides: [Side; 2],
    /// Gates installed through this session (for open/close).
    gates: Vec<KnownGate>,
    now_ms: u64,
    turn: u64,
    /// Which players have acted in the current turn.
    acted: [bool; 2],
    /// Whether a turn is open (an action command opens it; a blank line /
    /// `endturn` / end of input closes it).
    turn_open: bool,
    /// A's change-feed cursor: the event log drains from A (both players
    /// see the same world changes).
    cursor: crate::application::ChangeCursor,
    /// The map-determined route from the spawn (documentation + setup).
    pub route: Vec<(i32, i32, i32)>,
    finished: bool,
}

/// Why session setup failed.
#[derive(Debug)]
pub enum PlayError {
    Application(crate::application::FreshError),
    Admission(crate::application::AdmissionError),
    NoRoute,
    PursuerSpawn(crate::application::ActorSpawnError),
}

impl std::fmt::Display for PlayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Application(e) => write!(f, "application startup refused: {e:?}"),
            Self::Admission(e) => write!(f, "admission refused: {e:?}"),
            Self::NoRoute => f.write_str("the loaded map yields no route from the spawn"),
            Self::PursuerSpawn(e) => write!(f, "pursuer spawn refused: {e:?}"),
        }
    }
}

/// What one processed line produced.
#[derive(Clone, Debug)]
pub struct TurnOutput {
    /// True when the session should finish (`quit`).
    pub quit: bool,
    /// Lines to print: the action result, this tick's outcomes, the
    /// observed events, and the scene.
    pub lines: Vec<String>,
}

impl PlaySession {
    /// The documented starting setup: fresh startup, A and B admitted,
    /// pursuer at the second tile of the map-determined route.
    pub fn new(
        body: &[u8],
        fingerprint: &[u8; 32],
        db_path: &std::path::Path,
    ) -> Result<Self, PlayError> {
        let app = Application::fresh(body, fingerprint, db_path, &[OwnerId(1), OwnerId(2)])
            .map_err(PlayError::Application)?;
        let mut app = app;
        let admit_a = app
            .admit(
                PeerAddr("127.0.0.1:16261".to_string()),
                Authorization::Principal(OwnerId(1)),
            )
            .map_err(PlayError::Admission)?;
        let admit_b = app
            .admit(
                PeerAddr("127.0.0.1:16262".to_string()),
                Authorization::Principal(OwnerId(2)),
            )
            .map_err(PlayError::Admission)?;
        let route = explore_route(&app, PREPARED_SPAWN, 80);
        if route.len() < 2 {
            return Err(PlayError::NoRoute);
        }
        let spawn_tile = route[1];
        app.spawn_pursuer(spawn_tile)
            .map_err(PlayError::PursuerSpawn)?;

        let cursor = app.snapshot(&admit_a.admission).expect("snapshot").cursor;
        let mut session = Self {
            app,
            sides: [
                Side {
                    name: "A",
                    admission: admit_a.admission,
                    net_id: 1,
                },
                Side {
                    name: "B",
                    admission: admit_b.admission,
                    net_id: 2,
                },
            ],
            gates: Vec::new(),
            now_ms: 0,
            turn: 0,
            acted: [false, false],
            turn_open: false,
            cursor,
            route,
            finished: false,
        };
        // Consume the setup-time events (spawns) into the first render.
        let _ = session.drain_events();
        Ok(session)
    }

    /// The map-determined route used for the documented setup.
    pub fn route(&self) -> &[(i32, i32, i32)] {
        &self.route
    }

    fn tile_of(&self, side: Side) -> (i32, i32, i32) {
        self.app
            .snapshot(&side.admission)
            .expect("snapshot")
            .entities
            .iter()
            .find(|e| e.kind == EntityKind::Player && e.network_id.0 == side.net_id)
            .map(|e| e.tile)
            .unwrap_or((i32::MAX, i32::MAX, i32::MAX))
    }

    fn downed_of(&self, side: Side) -> bool {
        self.app
            .snapshot(&side.admission)
            .expect("snapshot")
            .entities
            .iter()
            .any(|e| e.kind == EntityKind::Player && e.network_id.0 == side.net_id && e.downed)
    }

    fn zombie_tile(&self) -> Option<(i32, i32, i32)> {
        let snap = self
            .app
            .snapshot(&self.sides[0].admission)
            .expect("snapshot");
        snap.entities
            .iter()
            .find(|e| e.kind == EntityKind::Zombie)
            .map(|e| e.tile)
    }

    /// Drain A's change feed into readable event lines.
    fn drain_events(&mut self) -> Vec<String> {
        let feed = self
            .app
            .changes(&self.sides[0].admission, self.cursor)
            .expect("A change feed");
        let mut out = Vec::new();
        match feed {
            ChangeFeed::Delta {
                changes,
                cursor: next,
            } => {
                self.cursor = next;
                for c in &changes {
                    out.push(describe_change(c));
                }
            }
            ChangeFeed::Resync(snap) => {
                self.cursor = snap.cursor;
                out.push(format!(
                    "[scene] resync: {} entity(ies), tick {}",
                    snap.entities.len(),
                    snap.tick
                ));
            }
        }
        out
    }

    /// Process one input line. Action commands open/extend the current
    /// turn (at most one action per player); view/meta commands are
    /// immediate; a blank line or `endturn` closes the turn, where the
    /// fixed cadence may advance a tick.
    pub fn apply_line(&mut self, line: &str) -> TurnOutput {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("endturn") {
            return self.end_turn();
        }
        if trimmed.starts_with('#') {
            // A comment line: never a command, never a turn.
            return TurnOutput {
                quit: self.finished,
                lines: Vec::new(),
            };
        }
        let mut tokens = trimmed.split_whitespace();
        let head = tokens.next().unwrap_or("").to_ascii_uppercase();
        match head.as_str() {
            "HELP" => TurnOutput {
                quit: self.finished,
                lines: vec![help_text()],
            },
            "SCENE" => {
                let mut lines = self.drain_events();
                lines.push(self.render());
                TurnOutput {
                    quit: self.finished,
                    lines,
                }
            }
            "MAP" => {
                let radius = match tokens.next() {
                    Some(word) => match word.parse::<i32>() {
                        Ok(r) if (1..=20).contains(&r) => r,
                        _ => {
                            return TurnOutput {
                                quit: self.finished,
                                lines: vec![
                                    "[parse] `map` radius must be 1..=20 — no turn consumed".into(),
                                ],
                            };
                        }
                    },
                    None => 6,
                };
                let mut lines = self.drain_events();
                lines.push(self.render_window(radius));
                TurnOutput {
                    quit: self.finished,
                    lines,
                }
            }
            "QUIT" => {
                self.finished = true;
                TurnOutput {
                    quit: true,
                    lines: vec!["[session] finished".into(), self.render()],
                }
            }
            "A" | "B" => {
                let collected: Vec<String> = tokens.map(|t| t.to_string()).collect();
                self.apply_action(&head, &collected, trimmed)
            }
            _ => TurnOutput {
                quit: self.finished,
                lines: vec![format!(
                    "[parse] unknown command {trimmed:?} — no turn consumed; type `help`"
                )],
            },
        }
    }

    /// One player's action within the current turn. Parse errors and
    /// duplicate actions in the same turn have no effect and do not close
    /// the turn.
    fn apply_action(&mut self, name: &str, tokens: &[String], raw: &str) -> TurnOutput {
        let idx = if name == "A" { 0 } else { 1 };
        let side = self.sides[idx];
        if self.acted[idx] {
            return TurnOutput {
                quit: self.finished,
                lines: vec![format!(
                    "[turn] {name} already acted this turn — `{raw}` ignored (no effect)"
                )],
            };
        }
        if tokens.is_empty() {
            return TurnOutput {
                quit: self.finished,
                lines: vec![format!(
                    "[parse] `{raw}` needs a verb (north/south/east/west, wait, gate <dir>, open, close)"
                )],
            };
        }
        if tokens.len() > 2 {
            return TurnOutput {
                quit: self.finished,
                lines: vec![format!("[parse] too many tokens in {raw:?} — no effect")],
            };
        }
        let verb = tokens[0].to_ascii_lowercase();
        let arg = tokens.get(1).map(|s| s.to_ascii_lowercase());

        self.turn_open = true;
        self.acted[idx] = true;
        let action;
        match (verb.as_str(), arg.as_deref()) {
            ("north" | "south" | "east" | "west", None) => {
                let d = parse_dir(&verb).expect("direction verb");
                let from = self.tile_of(side);
                let (dx, dy) = d.delta();
                let target = (from.0 + dx, from.1 + dy, from.2);
                let frame = movement_frame(&walk_at(target));
                match self.app.handle_frame(&side.admission, &frame, self.now_ms) {
                    Ok(processed) => match processed.status {
                        MovementStatus::Moved { from, to } => {
                            action = format!("[{}] moved {from:?} -> {to:?}", side.name);
                        }
                        status => {
                            action = format!(
                                "[{}] {status:?} (counts as this turn's action)",
                                side.name
                            );
                        }
                    },
                    Err(e) => {
                        action = format!(
                            "[{}] REFUSED: {e:?} (counts as this turn's action)",
                            side.name
                        );
                    }
                }
            }
            ("wait", None) => {
                action = format!(
                    "[{}] waited (counts as this turn's action; the cadence is regular)",
                    side.name
                );
            }
            ("gate", Some(dir_word)) => {
                let Some(d) = parse_dir(dir_word) else {
                    self.acted[idx] = false;
                    self.turn_open = self.any_acted();
                    return TurnOutput {
                        quit: self.finished,
                        lines: vec![
                            "[parse] `gate` needs a direction (north/south/east/west) — no effect"
                                .into(),
                        ],
                    };
                };
                let from = self.tile_of(side);
                let (dx, dy) = d.delta();
                let other = (from.0 + dx, from.1 + dy, from.2);
                match self.app.install_gate(from, other) {
                    Ok(installed) => {
                        self.gates.push(KnownGate {
                            gate: installed.gate,
                            a: installed.a,
                            b: installed.b,
                            open: false,
                        });
                        action = format!(
                            "[{}] gate installed between {from:?} and {other:?} (closed)",
                            side.name
                        );
                    }
                    Err(e) => {
                        action = format!(
                            "[{}] gate refused: {e:?} (counts as this turn's action)",
                            side.name
                        );
                    }
                }
            }
            ("open" | "close", None) => {
                let want_open = verb == "open";
                let tile = self.tile_of(side);
                // Copy the addressing data out so the gate list borrow
                // ends before the application call and the bookkeeping.
                let known = self
                    .gates
                    .iter()
                    .find(|g| (g.a == tile || g.b == tile) && g.open != want_open)
                    .map(|g| (g.gate, g.a, g.b));
                match known {
                    Some((gate_ref, ga, gb)) => {
                        match self.app.set_gate(&side.admission, gate_ref, want_open) {
                            Ok(receipt) => {
                                if let Some(entry) =
                                    self.gates.iter_mut().find(|x| x.gate == gate_ref)
                                {
                                    entry.open = receipt.open;
                                }
                                action = format!(
                                    "[{}] gate between {ga:?} and {gb:?} -> open={}",
                                    side.name, receipt.open
                                );
                            }
                            Err(e) => {
                                action = format!(
                                    "[{}] gate state refused: {e:?} (counts as this turn's action)",
                                    side.name
                                );
                            }
                        }
                    }
                    None => {
                        action = format!(
                            "[{}] no gate to {} at {tile:?} (counts as this turn's action)",
                            side.name,
                            if want_open { "open" } else { "close" },
                        );
                    }
                }
            }
            _ => {
                self.acted[idx] = false;
                self.turn_open = self.any_acted();
                return TurnOutput {
                    quit: self.finished,
                    lines: vec![format!(
                        "[parse] unknown verb {verb:?} for {name} — no effect; type `help`"
                    )],
                };
            }
        }
        TurnOutput {
            quit: self.finished,
            lines: vec![action],
        }
    }

    fn any_acted(&self) -> bool {
        self.acted[0] || self.acted[1]
    }

    /// Operator-facing label for an entity: the player name when it is a
    /// side, otherwise its network ID. The operator never needs to read
    /// internal handles.
    fn label(&self, entity: crate::world::EntityHandle) -> String {
        match self.app.world().network_id_of(entity) {
            Ok(net) => match net.0 {
                1 => "player A".to_string(),
                2 => "player B".to_string(),
                other => format!("entity {other}"),
            },
            Err(_) => "unknown entity".to_string(),
        }
    }

    /// Close the current turn: the fixed cadence advances one tick at the
    /// end of every second turn, then the scene is reprinted. An empty
    /// turn is a waited turn — the cadence is regular either way.
    fn end_turn(&mut self) -> TurnOutput {
        self.turn += 1;
        let mut lines = vec![format!("── turn {} ──", self.turn)];
        if self.turn.is_multiple_of(2) {
            self.now_ms += 100;
            let report = self
                .app
                .advance(100, crate::application::EmptyWorldPolicy::Run)
                .expect("advance");
            if let Some(tick) = report.outcomes.last() {
                for o in &tick.pursuits {
                    lines.push(describe_pursuit(o, |e| self.label(e)));
                }
                for r in &tick.recoveries {
                    let crate::simulation::RecoveryOutcome::Lifted {
                        entity,
                        tile,
                        rescuer,
                    } = r;
                    lines.push(format!(
                        "[tick] {} LIFTED at {tile:?} (rescued by {})",
                        self.label(*entity),
                        self.label(*rescuer)
                    ));
                }
            }
        }
        self.acted = [false, false];
        self.turn_open = false;
        lines.extend(self.drain_events());
        lines.push(self.render());
        TurnOutput {
            quit: self.finished,
            lines,
        }
    }

    /// End of input: close any open turn and finish the session.
    pub fn end_session(&mut self) -> TurnOutput {
        self.finished = true;
        let mut out = self.end_turn();
        out.lines.push("[session] end of input".into());
        out.quit = true;
        out
    }

    /// The operator-facing scene view: a local map window centred on A,
    /// the status block, and the gate list.
    pub fn render(&self) -> String {
        self.render_window(6)
    }

    /// A map window centred on A with an explicit radius (the `map`
    /// view command; 1..=20).
    pub fn render_window(&self, radius: i32) -> String {
        let a_tile = self.tile_of(self.sides[0]);
        let mut out = String::new();
        let (cx, cy, cz) = a_tile;
        out.push_str(&format!(
            "map (centred on A at {cx},{cy},{cz}; '.'=floor, ' '=no terrain, A/B players, Z zombie, +/- gates):\n"
        ));
        let gate_closed: Vec<(i32, i32, i32)> = self
            .gates
            .iter()
            .filter(|g| !g.open)
            .flat_map(|g| [g.a, g.b])
            .collect();
        let gate_open: Vec<(i32, i32, i32)> = self
            .gates
            .iter()
            .filter(|g| g.open)
            .flat_map(|g| [g.a, g.b])
            .collect();
        let a_downed = self.downed_of(self.sides[0]);
        let b_downed = self.downed_of(self.sides[1]);
        let b_tile = self.tile_of(self.sides[1]);
        let z_tile = self.zombie_tile();
        for y in (cy - radius)..=(cy + radius) {
            let mut row = String::new();
            for x in (cx - radius)..=(cx + radius) {
                let tile = (x, y, cz);
                let ch = if tile == a_tile {
                    if a_downed { 'a' } else { 'A' }
                } else if tile == b_tile {
                    if b_downed { 'b' } else { 'B' }
                } else if Some(tile) == z_tile {
                    'Z'
                } else if gate_closed.contains(&tile) {
                    '+'
                } else if gate_open.contains(&tile) {
                    '='
                } else if self.app.terrain_tile_exists(x, y, cz) {
                    '.'
                } else {
                    ' '
                };
                row.push(ch);
                row.push(' ');
            }
            out.push_str(row.trim_end());
            out.push('\n');
        }
        out.push_str(&format!(
            "A(1) {a_tile:?} downed={a_downed}   B(2) {b_tile:?} downed={b_downed}\n"
        ));
        match z_tile {
            Some(t) => out.push_str(&format!("Z(3) zombie at {t:?}\n")),
            None => out.push_str("Z(3) no zombie\n"),
        }
        if self.gates.is_empty() {
            out.push_str("gates: none\n");
        } else {
            out.push_str("gates:\n");
            for g in &self.gates {
                out.push_str(&format!("  {:?} - {:?} open={}\n", g.a, g.b, g.open));
            }
        }
        out
    }

    /// Finish: the operator database is never deleted by the session;
    /// the binary decides (it only removes a disposable db it created).
    pub fn into_app(self) -> Application {
        self.app
    }
}

fn parse_dir(word: &str) -> Option<Direction> {
    match word {
        "north" => Some(Direction::North),
        "south" => Some(Direction::South),
        "east" => Some(Direction::East),
        "west" => Some(Direction::West),
        _ => None,
    }
}

fn describe_change(c: &WorldChange) -> String {
    match c {
        WorldChange::Move { network_id, to, .. } => {
            format!("[observed] player {} moved to {to:?}", network_id.0)
        }
        WorldChange::Spawn {
            network_id,
            kind,
            tile,
        } => {
            format!("[observed] {kind:?} {network_id:?} spawned at {tile:?}")
        }
        WorldChange::Downed { network_id, tile } => {
            format!("[observed] player {} DOWNED at {tile:?}", network_id.0)
        }
        WorldChange::Recovered {
            network_id,
            tile,
            rescuer,
        } => {
            format!(
                "[observed] player {} RECOVERED at {tile:?} (rescued by player {})",
                network_id.0, rescuer.0
            )
        }
        WorldChange::Despawn { network_id, .. } => {
            format!("[observed] entity {network_id:?} despawned")
        }
        WorldChange::GateInstalled { a, b, .. } => {
            format!("[observed] gate installed between {a:?} and {b:?} (closed)")
        }
        WorldChange::GateStateChanged { open, .. } => {
            format!("[observed] gate state -> {open}")
        }
        WorldChange::GateRemoved { a, b, .. } => {
            format!("[observed] gate retired ({a:?} - {b:?})")
        }
    }
}

fn describe_pursuit(
    o: &PursuitOutcome,
    label: impl Fn(crate::world::EntityHandle) -> String,
) -> String {
    match o {
        PursuitOutcome::Moved { from, to, .. } => {
            format!("[zombie] moved {from:?} -> {to:?}")
        }
        PursuitOutcome::Contact { target, at, .. } => {
            format!("[zombie] CONTACT: downed {} at {at:?}", label(*target))
        }
        PursuitOutcome::Idle { at, reason, .. } => {
            let why = match reason {
                crate::simulation::PursuitIdle::NoTarget => "no live target",
                crate::simulation::PursuitIdle::Unreachable => {
                    "target unreachable through open, gate-aware passages"
                }
                crate::simulation::PursuitIdle::InPosition => "already on the target's tile",
            };
            format!("[zombie] idle at {at:?}: {why}")
        }
        PursuitOutcome::Refused { reason, at, .. } => {
            format!("[zombie] step refused at {at:?}: {reason:?}")
        }
        PursuitOutcome::Gone { .. } => "[zombie] despawned and deregistered".to_string(),
    }
}

pub fn help_text() -> String {
    let mut s = String::new();
    s.push_str("commands (a turn is a block of actions ended by a blank line or `endturn`;\n");
    s.push_str("each player may act at most once per turn; the simulation advances one tick\n");
    s.push_str("at the end of every second turn — a fixed, regular cadence):\n");
    s.push_str("  A north|south|east|west   move player A one tile\n");
    s.push_str("  B north|south|east|west   move player B one tile\n");
    s.push_str("  A wait | B wait           explicit wait (that player's action)\n");
    s.push_str("  A gate north|... | B ...  install a gate from your tile in that direction\n");
    s.push_str("  A open | A close          set a gate state (stand at an endpoint)\n");
    s.push_str("  (blank line) | endturn    end the turn\n");
    s.push_str("  help | scene | map [r] | quit   view/meta (no turn consumed)\n");
    s.push_str("rule: waiting or a refused action still counts as the player's action and\n");
    s.push_str("never freezes pursuit. Pace: players 1 tile/turn; the zombie 1 tile/tick\n");
    s.push_str("(one tick per two turns).\n");
    s.push_str("rescue: only a connected, bound, non-downed teammate standing on the\n");
    s.push_str("downed player's tile lifts them, at a tick.\n");
    s
}

/// Deterministic BFS over open directed edges (fixed direction order).
fn explore_route(app: &Application, start: (i32, i32, i32), cap: usize) -> Vec<(i32, i32, i32)> {
    let mut parent: HashMap<(i32, i32, i32), (i32, i32, i32)> = HashMap::new();
    let mut dist: HashMap<(i32, i32, i32), usize> = HashMap::new();
    let mut queue = VecDeque::from([start]);
    dist.insert(start, 0);
    let dirs = [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ];
    while let Some(cur) = queue.pop_front() {
        let d = dist[&cur];
        if d >= cap {
            continue;
        }
        for dir in dirs {
            if app.terrain_edge_open(cur.0, cur.1, cur.2, dir) != Some(true) {
                continue;
            }
            let (dx, dy) = dir.delta();
            let next = (cur.0 + dx, cur.1 + dy, cur.2);
            if dist.contains_key(&next) || !app.terrain_tile_exists(next.0, next.1, next.2) {
                continue;
            }
            dist.insert(next, d + 1);
            parent.insert(next, cur);
            queue.push_back(next);
        }
    }
    let best = dist
        .iter()
        .max_by_key(|(_, d)| **d)
        .map(|(t, _)| *t)
        .unwrap_or(start);
    let mut route = vec![best];
    let mut cur = best;
    while cur != start {
        cur = parent[&cur];
        route.push(cur);
    }
    route.reverse();
    route
}
