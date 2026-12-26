// Inline production modules. Source labels below are stable review keys.
//! zomboid-rust-native see
//! `docs/HANDOFF.md` and the archived baseline's `COMPATIBILITY.md` for the
//! evidence boundaries of the predecessor project.
//!
//! Subsystem layout (from SUBSYSTEM_PLAN.md): one module per gameplay
//! responsibility, created only when it owns real behavior. Modules that do
//! not yet own behavior are deliberately absent rather than stubbed:
//!
//! - `server`, `config` — startup/shutdown, scheduling, configuration validation
//! - `network`, `session` — checked codecs, connection lifecycle
//! - `world` — terrain, tiles, collision, spatial lookup, authoritative world objects
//! - `player`, `inventory` — identity, movement, authoritative item/container lifecycle
//! - `sound`, `ai`, `persistence`, `scripting` — event selection, simulation,
//!   durable writes, lifecycle-safe hooks
//!
//! - `server` and `transport`: opt-in, closed, loopback-only 42.22.2 host
//!   and serialized RakNet v6 owner. See `docs/NON_STEAM.md` for the
//!   unsupported features and evidence boundaries.
//!
//! - `world`: world-owned entity identity with typed handles distinct from
//!   network IDs and durable save IDs (`src/world.rs`).
//! - `session`: connection lifecycle — authentication gate, finite slot
//!   accounting, stale-session rejection across recycled peer addresses, and
//!   entity *references* the session does not own (`src/session.rs`).
//! - `player`: applying one offline movement report to the player of a
//!   trusted session — resolution rules, at most one `World::step`, and
//!   explicit refusals without mutation (`src/player.rs`). Inbound
//!   application frames: marker `0x86` + big-endian u16 type; 13 is
//!   `PlayerUpdateReliable`, 14 `PlayerUpdateUnreliable`.
//! - `outbox`: session-owned correction egress — frame handling and
//!   queueing are one production operation (`process_frame` returns
//!   movement status + queue decision, never correction bytes);
//!   `accept_correction` reserves bounded-sink capacity **before**
//!   draining (a full sink defers without losing the correction), queues
//!   the frame, and returns a status-only receipt — frame bytes leave
//!   through two checked paths: `dequeue_checked` (pop-and-return) and
//!   `attempt_front` (one attempt per call, offering the item **in place,
//!   borrowed**, with the route resolved from its original session —
//!   registry-recorded peer address and generation, never the current
//!   occupant of an address or slot — and never invoking the consumer for
//!   an empty or stale front); state lives in the private
//!   session record so termination releases it synchronously;
//!   acceptance-anchored 500 ms cooldown with injected monotonic time
//!   (native policy) (`src/outbox.rs`).
//! - `network`: offline, side-effect-free decoding of stock 42.22.2 wire
//!   bodies (player-movement first); typed fields, explicit rejections, no
//!   transport or dispatch (`src/network.rs`).
//! - `play`: the operator-facing command loop — a turn is a block of
//!   actions (each player at most one), ended by a blank line or
//!   `endturn`; the simulation advances one tick at the end of every
//!   second turn (a fixed, regular cadence). Waiting or a refused action
//!   still counts as the player's action and never freezes pursuit. The
//!   loop composes the authoritative movement, gate, admission, and
//!   observer paths; it adds no authority (`src/play.rs`).
//! - `simulation`: deterministic 100 ms ticks — the scheduler owns integer
//!   elapsed time, `World::step` owns movement; standing actor intents are
//!   applied per tick with ordered, observable outcomes
//!   (`src/simulation.rs`).
//! - `persistence`: checkpoint/restore of an entity's authoritative
//!   position through a disposable, versioned SQLite database
//!   (`src/persistence.rs`); durable save IDs only — never session IDs,
//!   network IDs, or slotmap handles. Allocation capacity is checked before
//!   mutation in `world` (spawn/restore refuse with explicit errors), and
//!   creation and reopening are separate operations: `create` reserves a
//!   brand-new path atomically (every existing file — even an empty one —
//!   is refused) and stamps schema, marker, and version in one transaction;
//!   `open` works only on an existing file and requires the project marker,
//!   both tables, and matching versions. Cleanup after a failed creation is
//!   best-effort: the removal error is ignored, so a failed creation can
//!   leave an empty orphan file that later calls refuse rather than trust.
//! - `terrain_file`: the disk-loading path — one read of a prepared
//!   `PZCHNK02` file inside the baseline's size window, with SHA-256
//!   trailer verification via `ring`; the
//!   verified body feeds the existing bootstrap, and fingerprint matching
//!   stays separate (`src/terrain_file.rs`).
//! - `chunk_record`: pure parser for one `PZCHNK02` terrain chunk record,
//!   starting at its `wx` field (never the file header). It skips the
//!   compressed payload and object state under checked bounds and returns
//!   the decoded coordinates, the **borrowed** 64-byte ground-floor walk
//!   mask, and the unconsumed remainder. Record parsing only — no
//!   whole-file integrity verification, no decompression, no terrain
//!   mutation; applying a parsed mask is `world::import_chunk_walk_mask`'s
//!   job.
//! - `application`: listener-free, multi-principal player lifecycle
//!   prototype —
//!   startup (fresh/cold) is separate from admission: every connection,
//!   including a returning one, passes one admission path. Principals
//!   are typed IDs independent of address, session, and save ID,
//!   configured by the trusted host; admission takes a peer route plus a
//!   trusted authorization outcome, never an identity claim from a
//!   frame, so a principal may reconnect from a different port while a
//!   rival using the old address cannot gain control. Each principal's
//!   player is spawned once and kept across connections: disconnect
//!   rebinds it, and cold startup restores the committed players by
//!   their server-selected save IDs. Two independently controlled
//!   players share one authoritative world: each controls their own
//!   entity and save, and both observe the same actors, gates, and
//!   movement. Each application owns one bounded
//!   correction sink, fresh at startup: corrections are accepted with
//!   injected time and offered in place with the original session's
//!   route; accepted entries never cross a cold restart. Checkpoints
//!   upsert one row per save ID and report success only after commit;
//!   disconnect neither saves nor despawns. The application composes the
//!   scheduler: one authoritative world serves movement reports,
//!   server-controlled actors (spawn on known terrain, standing intents,
//!   retire — never touching any principal's player) and **pursuers** —
//!   the host spawns and advances pursuers but never steers them: the
//!   simulation picks every step (first live bound target plus a
//!   directed, gate-aware search over the loaded map) through the same
//!   authoritative movement path, re-targeting a remaining reachable
//!   player or visibly idling as live targets come and go. Contact with
//!   a non-downed target **downs** that player (transient, world-owned,
//!   never checkpointed): a normal movement report is refused while
//!   downed, another live player standing on their tile lifts them at a
//!   tick, and a downed player is never pursued — correction checks, and
//!   player checkpoints; `advance` injects elapsed milliseconds under a
//!   run-when-empty or pause-when-empty policy (pause counts active
//!   in-world players, discards injected time while empty, and preserves
//!   the partial tick). The admitted owner also gets a domain observer
//!   view — an initial snapshot (tick plus live players/NPCs in
//!   deterministic NetworkId order, read from the world), ordered changes
//!   published exactly once per successful mutation (bounded history,
//!   separate from the correction sink), and resynchronisation to a fresh
//!   snapshot on a gapped, future, or reconnected cursor; stale connections
//!   receive no scene data. `ActorHandle` is opaque and instance-scoped.
//!   `admit` issues an opaque, instance-scoped `Admission` required by
//!   every owner operation (frames, scene reads, checkpoint, correction
//!   acceptance, disconnect) — no raw-ID bypass; foreign or ended
//!   admissions produce no scene data and no mutation. Instance
//!   allocation and change sequencing are non-wrapping: a refused fresh
//!   startup never leaves a new database (the instance ID is reserved
//!   after terrain validation and before the store exists), and an
//!   exhausted change history switches the instance to snapshot-only —
//!   every poll returns a current resync, never an empty delta. A
//!   transient, host-installed gate makes one mutable passage
//!   observable: installed between baked-open adjacent tiles, it blocks
//!   crossing while closed and restores only the original mask
//!   permissions when open; `World::step` stays the single movement
//!   decision. The owner may set the state only from an endpoint on the
//!   authoritative tile; installation and actual transitions are
//!   published once in the change history; gates survive reconnects and
//!   are never checkpointed. Application-visible gate references are
//!   opaque and instance-scoped across commands, receipts, snapshots,
//!   and changes; hosts can retire a gate (one `GateRemoved`, terrain
//!   untouched, a reinstall yields a distinct initially closed gate);
//!   gate-handle allocation fails rather than reusing a reference on
//!   exhaustion. The operator supplies the configuration; that is not
//!   account authentication.
//! - `prepared_terrain`: complete in-memory bootstrap for one prepared
//!   `PZCHNK02` patch body — magic, embedded world fingerprint against an
//!   independently supplied value, the fixed spawn `(10770, 10271, 0)`,
//!   patch origin and 49×49 dimensions, any record order with exactly one
//!   record per coordinate, exact body consumption, and the baseline's
//!   192 MiB file window (minus the separate 32-byte trailer). All-or-nothing:
//!   a fresh private `World` receives every mask through
//!   `world::import_chunk_walk_mask` and is returned only on full success.
//!   The input excludes the SHA-256 trailer; a matching fingerprint does not
//!   verify the body checksum. No disk path, no hash substitute, no new
//!   dependency.
//!
//! Reference evidence (routing ledger, census, baseline) lives OUTSIDE this
//! repository under the private extraction directory; nothing here embeds
//! decompiled sources.

// The former inline modules now live in workspace crates under crates/.
use zrn_server::server;
use zrn_play as _;

// No listener without an explicit `serve` command and an enrolled database.
use std::io::{self, BufRead, IsTerminal, Read};
use std::path::Path;
use zeroize::Zeroizing;
use crate::server::{Prepared, prepare_starter, prepare_terrain, prepare_world};

const HELP: &str = "Native dedicated server — non-Steam 42.22.2, experimental
  prepare-world <source-dir> <manifest-sha256> <pack-dir>  (create new stock-world.data only)
  prepare-starter <pack-dir> <world-sha256>  (create new stock-starter.data only)
  prepare-terrain <source-dir> <manifest-sha256> <pack-dir>  (create new stock-terrain.data only)
  verify <pack-dir> <world-sha256>
  init   <pack-dir> <world-sha256> <new-db> <account>  (stock credential via private stdin)
  add    <pack-dir> <world-sha256> <existing-db> <account>  (offline only)
  accounts <pack-dir> <world-sha256> <existing-db>
  backup <pack-dir> <world-sha256> <existing-db> <new-backup-db>
  addxp <pack-dir> <world-sha256> <existing-db> <account> <skill-id> <amount>
  ban|unban <pack-dir> <world-sha256> <existing-db> <account>
  passwd <pack-dir> <world-sha256> <existing-db> <account>  (stock credential via private stdin)
  rebind <pack-dir> <world-sha256> <existing-db>  (re-bind accounts to the current pack identity)
  serve  <pack-dir> <world-sha256> <existing-db> <udp-port> [server.ini]  (loopback by default)
See docs/NON_STEAM.md for preparation and limitations.";

fn parse_hash(hash: &str, name: &str) -> io::Result<[u8; 32]> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::Error::other(format!("expected 64 hex digits for {name} SHA-256")));
    }
    Ok(std::array::from_fn(|i| u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).unwrap()))
}
fn world_hash(hash: &str) -> io::Result<[u8; 32]> {
    parse_hash(hash, "stock-world.data")
}
fn pack(dir: &str, hash: &str) -> io::Result<Prepared> {
    Prepared::load(Path::new(dir), world_hash(hash)?)
}
fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => println!("{HELP}"),
        [flag] if matches!(flag.as_str(), "help" | "-h" | "--help") => println!("{HELP}"),
        [cmd, source, hash, dir] if cmd == "prepare-world" => {
            let digest = prepare_world(Path::new(source), parse_hash(hash, "world.txt")?, Path::new(dir))?;
            let digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            println!("Created stock-world.data with SHA-256 {digest}");
        }
        [cmd, source, hash, dir] if cmd == "prepare-terrain" => {
            let digest = prepare_terrain(Path::new(source), parse_hash(hash, "terrain.txt")?, Path::new(dir))?;
            let digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            println!("Created stock-terrain.data with SHA-256 {digest}");
        }
        [cmd, dir, hash] if cmd == "prepare-starter" => {
            let dir = Path::new(dir);
            let digest = prepare_starter(dir, world_hash(hash)?, &dir.join("stock-starter.data"))?;
            let digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            println!("Created stock-starter.data with SHA-256 {digest}");
        }
        [cmd, dir, hash] if cmd == "verify" => {
            let count = pack(dir, hash)?.verify_records()?;
            println!(
                "Verified world fingerprint, starter, terrain and {count} chunk records. No listener opened."
            );
        }
        [cmd, dir, hash, db] if cmd == "accounts" => {
            let accounts = pack(dir, hash)?.accounts(Path::new(db))?;
            for a in accounts {
                let access = if a.enabled { "enabled" } else { "disabled" };
                let state = match a.character {
                    Some(c) => format!("{:.2} hours, {:.2} health", c.hours_survived, c.health),
                    None => "not created".to_owned(),
                };
                println!("{}\t{}\t{access}\t{state}", a.owner, a.name);
            }
        }
        [cmd, dir, hash, db] if cmd == "rebind" => {
            pack(dir, hash)?.rebind(Path::new(db))?;
            println!("Accounts re-bound to the current pack identity.");
        }
        [cmd, dir, hash, db, target] if cmd == "backup" => {
            let bytes = pack(dir, hash)?.backup(Path::new(db), Path::new(target))?;
            println!("Saved {bytes} bytes. Protect this database as private enrollment data.");
        }
        [cmd, dir, hash, db, user, skill, amount] if cmd == "addxp" => {
            let amount = amount
                .parse::<f32>()
                .map_err(|_| io::Error::other("expected numeric XP amount"))?;
            let (xp, level) = pack(dir, hash)?.add_xp(Path::new(db), user, skill, amount)?;
            println!("{skill}: {xp} XP, level {level}");
        }
        [cmd, dir, hash, db, user] if matches!(cmd.as_str(), "ban" | "unban") => {
            pack(dir, hash)?.set_enabled(Path::new(db), user, cmd == "unban")?;
            println!("Account access updated. Character retained.");
        }
        [cmd, dir, hash, db, user] if matches!(cmd.as_str(), "init" | "add" | "passwd") => {
            let input = io::stdin();
            if input.is_terminal() {
                return Err(io::Error::other(
                    "use a private pipe from the stock enrollment helper",
                ));
            }
            let mut secret = Zeroizing::new(Vec::with_capacity(63));
            input.take(63).read_to_end(&mut secret)?;
            if secret.ends_with(b"\n") {
                secret.pop();
                if secret.ends_with(b"\r") {
                    secret.pop();
                }
            }
            let pack = pack(dir, hash)?;
            match cmd.as_str() {
                "init" => pack.enroll(Path::new(db), user, &secret)?,
                "add" => pack.add_account(Path::new(db), user, &secret)?,
                _ => pack.replace_credential(Path::new(db), user, &secret)?,
            }
            println!("Account credential saved. No listener opened.");
        }
        [cmd, dir, hash, db, port, options @ ..] if cmd == "serve" && options.len() <= 1 => {
            let port = port
                .parse::<u16>()
                .ok()
                .filter(|p| *p >= 1024)
                .ok_or_else(|| io::Error::other("specify a dedicated port from 1024 to 65535"))?;
            let mut pack = pack(dir, hash)?;
            if let Some(path) = options.first() {
                pack.configure(Path::new(path))?;
            }
            let (tx, rx) = tokio::sync::oneshot::channel();
            let (commands, input) = std::sync::mpsc::sync_channel(16);
            std::thread::Builder::new()
                .name("console".into())
                .spawn(move || {
                    for line in io::stdin().lock().lines() {
                        let Ok(line) = line else {
                            break;
                        };
                        if line.trim() == "quit" {
                            break;
                        }
                        if !line.trim().is_empty()
                            && (line.len() > 128 || commands.try_send(line).is_err())
                        {
                            eprintln!("invalid or busy local control queue");
                        }
                    }
                    let _ = tx.send(());
                })?;
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(pack.serve_with_controls(Path::new(db), port, rx, input))?;
        }
        _ => return Err(io::Error::other(HELP)),
    }
    Ok(())
}
