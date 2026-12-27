# Rustoid Server

**Windows development baseline | 24 December 2026 | Project Zomboid 42.22.2 (3d39148846) | NoSteam**

This folder is the working project. Open the directory containing this document in your editor. The live code is the Cargo workspace here. The server uses the world and character database under `runtime`. Both are independent of the earlier directories.

## Run the local world

Double-click **[Start-Zomboid.cmd](Start-Zomboid.cmd)** for the server and client. No initial build is needed. The launcher prints the two local character logins in an interactive console. Leave **Server Password** blank. Choose Geneva Gustafson or Lamont Buckingham and use the corresponding account password. The client runs with VOIP disabled.

| Action from PowerShell in this folder | Command |
| --- | --- |
| Check the selected build, world fingerprint and installed client without launching | `.\Start-Zomboid.cmd --check` |
| Start just the server, without requiring a game installation | `.\Start-Zomboid.cmd --server-only` |
| Start or reuse this server and open the client | `.\Start-Zomboid.cmd` |
| Same, against a different database (e.g. clean characters) | `.\Start-Zomboid.cmd --db fresh.sqlite` |
| Save and shut down this server | `.\Start-Zomboid.cmd --stop` |

**Address** is `127.0.0.1:61853` over UDP. The previous world uses 61852. The new launcher has its own PID tracking, client cache, deployment and logs. It refuses a conflicting listener. Enter closes the interactive launcher while the host continues running. Typing `STOP` at its prompt requests a graceful shutdown. Closing the client alone leaves the host running.

The launcher chooses `target\release\zomboid-rust-native.exe` when present, otherwise `baseline\zomboid-rust-native.exe`. It copies the chosen executable to `runtime\launcher-native.exe` and checks its SHA-256. This keeps the compiler output unlocked. **Stop and restart after a successful rebuild.** An already running session keeps its original executable. Check the session's `supervisor.log` for the actual source and hash.

## Build from source

Run commands from this folder. Both shortcuts use Cargo.lock, the project-local offline cache and the same launcher-compatible output path. The first build creates a fresh target directory.

| Purpose | Command |
| --- | --- |
| Normal development with incremental compilation, optimization level 1, LTO off and 64 codegen units | `.\Build-Server.cmd fast` |
| Production with the original release profile, fat LTO and one codegen unit | `.\Build-Server.cmd full` |
| Original release command using the machine's usual Cargo configuration | `cargo build --locked --release` |

The default shortcut is fast. Switching modes may recompile dependencies. Keep `target` between edits. Cargo's timing report is written to `target\cargo-timings\cargo-timing.html`. The build shortcut only changes environment variables for its own process.

**Prerequisites on this PC**

- Windows x64 and Microsoft Visual C++ runtime including `VCRUNTIME140.dll`. The launcher uses Python 3.12 at `%LocalAppData%\Programs\Python\Python312\python.exe` and only its standard library.
- Development uses Rust and Cargo 1.98.1, target `x86_64-pc-windows-msvc`, Rust edition 2024, Visual Studio C++ build tools and the Windows SDK. The bundled Lua and SQLite dependencies need a C compiler. Keep the normal Rust toolchain on PATH.
- For client play, the launcher uses the installed game under `%ProgramFiles(x86)%\Steam\steamapps\common\ProjectZomboid`, including its JRE and NoSteam libraries. It checks the JAR fingerprint. The game, Windows runtimes and compilers stay installed separately.
- `offline\registry` includes the local sparse index entries and 104 checksum-matched package archives. Windows dependency resolution succeeded offline for all 11 workspace members. The Unix/WASI/Redox-only rustix 1.1.7 archive is absent. If you change dependencies, refresh the cache before using the offline shortcut.

## Source map

Start in [src/main.rs](src/main.rs) for CLI commands and [Cargo.toml](Cargo.toml) for the member list, dependency versions and release settings. There are 351 Rust source files across the binary and ten library crates. Each library has an entry point under `crates/<name>/src/lib.rs`.

| Crate | Responsibilities and starting files |
| --- | --- |
| [zrn_server](crates/zrn_server/src/server/mod.rs) | Host, login, world entry, packet routing, player lifecycle, replication, inventory, survival, population, vehicles and Lua. Start with Host::dispatch and Protocol::frame. |
| [zrn_transport](crates/zrn_transport/src/lib.rs) | RakNet transport, connection ownership, send pipeline and network scheduling. |
| [zrn_network](crates/zrn_network/src/network.rs) | Player movement decoding, prediction fields, flags and wire types. |
| [zrn_world](crates/zrn_world/src/lib.rs) | Entity identity, terrain edges, movement checks, sessions and correction delivery in world.rs, player.rs, session.rs and outbox.rs. |
| [zrn_application](crates/zrn_application/src/lib.rs) | Admission, session-to-player binding, simulation coordination, SQLite checkpoints and stock persistence. |
| [zrn_simulation](crates/zrn_simulation/src/lib.rs) | Simulation ticks and world updates. |
| [zrn_terrain](crates/zrn_terrain/src/lib.rs) | Prepared terrain and chunk record parsing. |
| [zrn_terrain_file](crates/zrn_terrain_file/src/lib.rs) | Terrain file loading and integrity checks. |
| [zrn_native_methods](crates/zrn_native_methods/src/lib.rs) | Native method implementations and bindings. |
| [zrn_play](crates/zrn_play/src/lib.rs) | Offline play loop and supporting commands. |

Within [the server module](crates/zrn_server/src/server), use `network_frame.rs` for packet helpers and connection-local player resolution, `loading.rs` for character entry and movement, `climb.rs` for state packets, `safehouses.rs` for claim checks and `stock.rs` for prepared-world structures. Gameplay modules live alongside them. Lua code spans `lua.rs` and `lua/`. Follow the Rust module declarations when tracing cross-crate re-exports.

## World, logs and private data

| Path | Contents |
| --- | --- |
| `runtime/world/` | The three matching files stock-world.data, stock-starter.data and stock-terrain.data. Keep the set together. |
| `runtime/demo.sqlite` | Live enrolled world database. The snapshot contains two accounts, two characters, two entity checkpoints, 11 item rows, one loot row and 26 door rows. |
| `runtime/client/` | Separate home, cache, preferences and multiplayer save. The copied save directory uses the new port. Client-generated temporary files are recreated on launch. |
| `runtime/local-accounts.json` | Private console display values. Editing them does not change the authentication records in SQLite. |
| [launcher/launcher.py](launcher/launcher.py) | Relative runtime paths, local port, client version guard, staging, process supervision and shutdown. |
| `logs/Latest.txt` | Full path to the newest server log after launch. Each session has server.log, supervisor.log and, when applicable, client output. Game debug and connection logs are in `runtime/client/cache/Logs`. |
| `baseline/` | Original executable and PDB, capture metadata, SHA-256 inventory and restore archive. Keep these untouched. |
| `reference/` | Private archives of predecessor source, preparation and migration tools, ledger and old source backups, plus two recent session log snapshots. Historical paths and task lists describe earlier layouts. |
| `tools/` and `docs/` | Original development scripts and technical notes. Many scripts performed one-time source transformations. Inspect their assumptions before running them. |

Keep the workspace private. The database, account file, world assets, archives, logs, symbols and generated material may contain sensitive or licensed data. Do not publish them. No Git repository was initialized. Local exclusions are recorded in .gitignore.

## Baseline and recovery

Snapshot taken **2026-12-24 21:03:58 UTC-07:00** while the original host was active. The earlier build source was the outer `C:\Users\justin\zombies-in-rust` workspace. The prepared world came from `play-20261224-164526`. The snapshot recovered 85 WAL frames in a separate working copy and passed SQLite integrity and foreign-key checks. Changes made to the old world after capture do not sync here.

- **Server SHA-256** `47971adcd7c7bb4d9ff1b498791dfc00eb0b5e8cb2bcb723b2749ec2926af078`
- **World profile SHA-256** `bbc3b24a6187af4e81b0d5f9a3f844dd66fe6ce725ef67a3c1bbdb6dc8963ebc`
- **Initial database SHA-256** `97d53048b20dd12c149442c8f6b6ccb21bd4b34b78a67337369e8eaa42b31c46`

To preserve progress, stop this server gracefully before copying the entire runtime directory. Never copy a live SQLite main file alone. Its WAL can contain newer commits. Keep each backup separate from the starting snapshot.

To restore the original baseline, verify `baseline\Restore-Rustoid.zip` against `baseline\Restore-Rustoid.zip.sha256` with `Get-FileHash`. Extract into an **empty sibling directory**, stop any previous host on 61853 and launch from the extracted root. The ZIP includes the source, launcher, offline cache, references, executable and starting world. The archive excludes itself and its external checksum. The initial file hashes in `baseline/SHA256SUMS.txt` describe the starting files and will differ after edits or play.

## Progress — updated 2026-12-26 (evening)

Current deployed build: `145b8895ad1bd825eb03709e913cebd0e785a8221d1c3fdf4f1af529ad8ede8f`
(`runtime/launcher-native.exe`, verified identical to `target/release/zomboid-rust-native.exe`).
21 `zrn_server` lib tests pass. Fast build command (use this one):

```
cargo build -r --timings --config "profile.release.lto='off'" --config "profile.release.codegen-units=64" --config "profile.release.incremental=true" --config "profile.release.opt-level=1"
```

then copy `target/release/zomboid-rust-native.exe` over `runtime/launcher-native.exe`.
`Build-Server.cmd fast` does the same and deploys. Enabling/disabling stock packs changes
the pack identity, so run `rebind` on each database afterwards (`demo.sqlite`, `fresh.sqlite`).

### Fixed and live-verified

- **PlayerHit kick (packet 152):** the wire codec skipped `Player.hitList`, desyncing every
  field after `AttackVars`; unarmed sentinel `-1` also rejected. Both fixed; sessions no
  longer disconnect on attack reports.
- **Movement on open ground:** all-zero terrain chunks are now open ground, and zero-byte
  tiles inside non-zero chunks flood-fill open from neighbouring open edges (bounded to
  the chunk). Diagonal rule (both cardinal paths) and stair checks unchanged. Player
  confirmed fluid movement.
- **Container access:** adjacency fallback is now distance-only (Chebyshev ≤ 1, diagonals
  included) — the walk-mask edge onto a furniture tile is closed by occupancy, not a wall.
  Multi-container objects register one site per compartment; fridge/freezer cooling sites
  register via `stock-items/refrigeration.txt` generated by `tools/generate-stock-packs.py`.
- **Stock packs:** `stock-items` (pinned verbatim game scripts) and `stock-loot` (pinned
  distribution Lua) are generated into `runtime/world/`. Startup now prints
  `Modes: items_enabled=true inventory_catalog=false picker=true`. `RoomGeometry::load`
  no longer blocks the picker when `stock-rooms/*.lotheader` (offline lot bake) is absent
  — loot rolls without zone/room forcing.
- **Fresh characters:** `runtime/fresh.sqlite` enrolled with Headless_Amber and
  Headless_Green (bcrypt hashes generated with the Python 3.12 `bcrypt` package; the
  server executable's `init`/`add` still require a 60-char `$2…` hash on stdin — no
  in-server bcrypt by design). Launch with `.\Start-Zomboid.cmd --db fresh.sqlite`.
  `--db` must come first and name a `.sqlite` file directly inside `runtime/`.
- **Diagnostics:** named denial logs for access/plan/changes/ground/dispatch/vehicle-gate,
  a `Site registered:` dump for spawn chunks, and the opt-in verbatim frame recorder
  (`ZR_DEBUG_FRAMES=1` in the server's environment; appends to `runtime/debug-frames.log`).
  Packet layouts were verified against decompiled 42.22.2 `.class` files in
  `reference/decomp/` (ItemTransactionPacket, RequestItemsForContainerPacket,
  ContainerID, ConnectionPlayer).
- **Eating:** `ISEatFoodAction` (packet 122) now reaches `meal_request`; a fridge take
  after packet 134 succeeds.

### Open issues (next session)

1. **Counter take fails: `item_not_in_site key=2546 item=1965169194 in_site=3 have=[448898756, 515163368, 991877982]`.**
   The client takes an item from chunk-baked container contents without first sending
   packet 134, but `BoxSite::import` silently drops groups whose kind it cannot
   determine, so the server's set differs from what the client shows. Fix: keep a
   placeholder for unknown-kind groups (or fail the import loudly), so published ids
   match the chunk. The `have=[…]` log is already in place.
2. **Floor drop at spawn: `Ground denied: reason=choose_drop`** — `choose_drop` returns
   `Some(tile)` but `Plan::bind_tile` then returns `None` silently (pile/view mismatch
   or `slot.initial != 0` with no current pile). Add a diagnostic to `bind_tile`.
3. **`ISTakeWaterAction` (sink/tap/rain-barrel drinking, packet 122) falls through to
   the `timed_action` catch-all and is rejected.** Frame decoded: table is
   `character`, `item=null`, `waterObject=(slot 5, 10767, 10267, z=1)`,
   `waterTaintedCL=false`. Implement as a thirst-grant action (no item consumed).
4. **`ISOpenCloseDoor` (context-menu doors, packet 122) also falls through to the
   catch-all.** Route it through the same `change_door` path as packet 197 `sync_door`
   once its table layout is confirmed from a captured frame.
5. **`ISWaitWhileGettingUp` (packet 122, passive, duration -1) hits the catch-all.**
   Harmless so far; accept it as a no-op if it proves noisy.
6. **Noise:** ~200-500 `Access denied: reason=not_adjacent` lines per join come from
   internal sweeps (`stats.rs`, `temperature.rs`) calling `BoxSite::access`, not from
   client packets. Gate the log to client-driven paths or demote it.
7. **Procedural loot depth:** without `stock-rooms/*.lotheader` there is no zone/room
   forcing; and `newtiledefinitions.tiles` / `WorldFiller.lua` overlays are absent.
   Obtain the lot bake outputs if room-accurate loot is wanted.
8. **`init`/`add` still need a bcrypt hash on stdin.** The client computes bcrypt
   client-side, so plain-password enrollment would require a bcrypt implementation
   in-server (no crate is vendored offline). Python `bcrypt` is the current workaround.

### Follow-up source changes (not yet live-verified)

- Unknown-kind container groups now log the tile, item and registry and fail
  that container import instead of registering a misleading partial item set.
  This selects the explicit-failure alternative in issue 1; unknown items are
  not yet transferable and the counter-take case still needs a client retest.
- Floor `Plan::bind_tile` now reports missing floor slots and the initial,
  current-pile and observed-view state on a binding mismatch (issue 2).
- Captured `ISOpenCloseDoor` requests for ordinary registered doors now use
  `sync_door`, including its reach, visibility, lock, persistence and replication
  checks. Completed transaction IDs are remembered to prevent duplicate toggles.
  Compound panel/swing-door action routing still needs implementation.
- The captured `ISWaitWhileGettingUp` constructor is accepted as a passive no-op
  after exact table and sender validation. It grants no character state.
- Expected `not_adjacent` access logs are now opt-in through
  `ZR_DEBUG_ACCESS_DISTANCE=1`; other access diagnostics remain enabled.
- Two captured-door parser tests pass in an isolated harness using the production
  parser. These do not verify world mutation or a live client session.
- World-source drinking remains open. Inventory liquid consumption has an
  authoritative quantity ledger, but sinks and barrels need corresponding
  source binding, quantity/taint handling and persistence before granting thirst.
- The requested fast release build passed. The initial build took 10m 09s;
  after removing two additional unused-code warnings, the incremental rebuild
  passed in 23.41s with no warnings. Output:
  `target/release/zomboid-rust-native.exe`. No deployment or restart was performed;
  the launcher selects this executable on the next fresh server start.

See [server usage](docs/SERVER_USAGE.md) for CLI and pack maintenance, [threading](docs/THREADING.md) for execution ownership and [split notes](docs/SPLIT_NOTES.md) for the earlier conversion. Use this document and the current manifests for the active workspace. There is no need to re-enroll the copied accounts or regenerate this world.
