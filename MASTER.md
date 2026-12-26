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

## Next development work

The release executable matches the one used in the 20:55:30 session. That session reached active gameplay and processed one attack report. The copied source and runtime have not been rebuilt or played as part of this transfer.

Runtime validation status: source changes are in place for explicit packet outcomes, container fallback handling, authoritative PlayerHit (152), stock client actions (16/18, 23, 29, 124, 174, 175, 178/179), and structured diagonal movement diagnostics. The combat wire codec follows the variable nested hit layout instead of assuming a fixed 93-byte frame. Cargo build/check/test has not been run; these changes still need compilation, regression fixtures and a live session replay against the prepared world. The runtime database and baseline executable were not edited.

1. **Validate PlayerHit, packet 152, live.** The receive route and authoritative weapon/zombie resolution are implemented, with server-owned zombie health and lifecycle updates, exertion, weapon condition and population publication. Verify exact stock reply parity and condition persistence on a stopped-world copy.
2. **Use movement diagnostics to identify the blocked diagonal edge.** `Movement blocked` now carries a structured `StepBlock` reason from `checked_leg`/`step_window_detailed` through loading.rs. The two-path diagonal rule and stair checks remain intact; no acceptance rule was relaxed. Reproduce with the diagnostic reason before changing any terrain, door, stair or claim rule.
3. **Keep changes isolated.** Preserve local-only access, authenticated account binding and server ownership of movement, items and combat. Avoid logging packet payloads or secrets. Use a separate stopped-world copy for destructive experiments.

See [server usage](docs/SERVER_USAGE.md) for CLI and pack maintenance, [threading](docs/THREADING.md) for execution ownership and [split notes](docs/SPLIT_NOTES.md) for the earlier conversion. Use this document and the current manifests for the active workspace. There is no need to re-enroll the copied accounts or regenerate this world.
