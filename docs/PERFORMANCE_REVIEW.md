# Concurrency & resource review: player sessions

Static review of the split workspace (no Rust toolchain was available, so nothing here was run or profiled).
Paths are relative to each crate's `src/`.

## How the server runs
- `src/main.rs:309` builds a **single-threaded** Tokio runtime (`new_current_thread`). The whole game, meaning
  networking, the simulation tick and saving, runs on **one thread** inside `transport.rs::drive` (line 315).
- The tick runs every **25 ms** (`transport.rs:324`), with `MissedTickBehavior::Skip`.
- Every tick, `server/mod.rs::advance` (lines 1276-1344) runs **34 steps** in sequence, for all players.
- Sessions are capped at **64** (`transport.rs:20`, `CAPACITY`).

Because only one thread touches game state, there is **no lock contention** to speak of. The only `Mutex` uses
are the terrain page/region caches (`server/terrain/pages.rs`, `server/terrain/lots/regions.rs`), which are bounded.
The cost of this design is that anything slow on that thread stalls **every** player.

## Ranked findings

### 1. HIGH: SQLite writes are synchronous on the game thread
- Connections are opened with `PRAGMA synchronous=FULL` (`persistence.rs:184`, `:243`), and no `journal_mode`
  pragma was found, so SQLite uses its default rollback journal. Each commit waits for several disk syncs.
- **17 of the 34 tick steps** can reach a save/checkpoint/commit (e.g. `advance_transfers`, `advance_clothing`,
  `advance_lamps`, `population_tick`, `survival_tick`, `clock.save` at `server/mod.rs:1294`).
- On a slow disk one commit can take several to tens of milliseconds, so a few in one tick can exceed the
  25 ms budget. Because missed ticks are *skipped*, game time quietly falls behind under load.
- **Options, in order of effort:**
  1. `PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;`. This greatly reduces the number of disk syncs per commit.
     It won't corrupt the database, but a power loss can drop the last few commits. That conflicts with the
     deliberate `FULL` choice (see the comment at `persistence.rs:5-7`), so it's a durability decision for you.
  2. Group each tick's writes into one transaction instead of one per step.
  3. Move the database writes to a dedicated writer thread fed by a bounded channel.
     This is the largest change, because the save logic currently returns errors synchronously into the tick.

### 2. HIGH: Tick overruns are invisible
- Nothing measures how long `host.advance` takes. Add an `Instant::now()` around it in `transport.rs:423` and
  log when it exceeds 25 ms (counter + p99). Do this **before** changing anything in finding 1, so you know
  whether disk I/O is actually the bottleneck.

### 3. MEDIUM: A panic stops the whole server
- `zrn_server` has **256** `.unwrap()`/`.expect()` calls. With one game thread, a panic in any tick step ends
  every session. Review the ones reachable from `advance`/`flush` and convert them to `?` or logged skips.
  `cargo clippy -- -W clippy::unwrap_used -W clippy::expect_used` will list them.

### 4. MEDIUM: Each broadcast copies the frame for every player
- 25 sites send one frame to many players via `frame.clone()` into each player's `VecDeque<Vec<u8>>`
  (e.g. `server/chat.rs:85`, `server/mod.rs:1297-1300`). The send path copies again
  (`transport.rs:381`, `bytes.clone().into()`).
- With 64 players this is modest but continuous. Storing `bytes::Bytes` (or `Arc<[u8]>`) in `Peer::out`
  makes each extra player a pointer copy instead of a buffer copy.

### 5. LOW: Filesystem reads during the tick
- `std::fs` is used in 38 places, mostly at startup. The terrain region reader (`Mutex<File>`,
  `server/terrain/lots/regions.rs:72`) and `self.unload()` (`server/mod.rs:1341`) may do disk I/O during the
  tick. Both are bounded by caches (`MAX_PAGES = 128`, `MAX_BYTES = 4 MiB`). Confirm with the timing from finding 2.

## Already handled well (leave as is)
- **Login password checks** run off the game thread: `server/mod.rs:723-731` uses a semaphore plus
  `spawn_blocking`, so slow logins don't stall the tick.
- **Per-player send queues are capped** at `MAX_NOTIFICATIONS = 256` with an `overflow` flag
  (`server/mod.rs:301`, `:378-383`), and many producers back off at half capacity. One slow client can't use unbounded memory.
- **One shared Lua VM**, not one per player (`server/lua.rs:42061`), with memory limits (16 MiB scripts / 64 MiB VM).
- **Bounded caches and tables everywhere:** `userlog` 16k rows / 1 MiB, `shared_map` 64 KiB, `terrain/objects` 4096, etc.
- **Fair flushing:** `owner.live.rotate_left(1)` (`transport.rs:427`) stops one slow link from always being served first.

## What would *not* help much
- **Switching to a multi-threaded runtime.** The game state is a single `&mut Host` with no locks, so more
  threads would sit idle unless the simulation is redesigned around sharded or message-passing state. That's a
  big rewrite, and at a 64-player cap the single-thread design is reasonable. Fix findings 1-2 first.

## Suggested order
1. Add tick timing (finding 2), run with 10-20 clients, and record p50/p99 tick time and time spent in commits.
2. If commits dominate, try WAL + NORMAL (finding 1.1) or one transaction per tick (finding 1.2).
3. Audit the unwraps on the tick path (finding 3).
4. Switch broadcast queues to `Bytes` (finding 4).
