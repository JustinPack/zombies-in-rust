# Threading plan (level 1): what's done and what's next

Target design: **one thread owns the game, everything else feeds it over bounded channels.**

```
[network: tokio]  --bounded-->  [game thread: GameLoop, owns Host + Lua]  --bounded-->  [save thread: SaveWorker, owns SQLite]
```

## Done in this version
| Change | Where | Status |
|---|---|---|
| SQLite `journal_mode=WAL` + `synchronous=NORMAL` (set `ZRN_SQLITE_DURABILITY=full` to opt out) | `zrn_application/src/persistence.rs`, `apply_durability()` | Applied at both open paths |
| Tick timing: p50/p99/worst + overruns per 60 s for `host.advance` and the whole maintenance pass | `zrn_transport/src/transport.rs`, `TickStats` | Applied. Prints only when ticks overrun, or always with `ZRN_TICK_STATS=1` |
| `GameLoop`, `SaveWorker`, `bounded`, `drain` building blocks with 4 unit tests | `zrn_transport/src/pipeline.rs` | Added. **Not wired in yet** |
| Release LTO + `codegen-units = 1` | root `Cargo.toml` | Applied |
| Tick-path panic inventory | `TICK_PANIC_POINTS.md` | Report only |

## Not changed automatically, and why
1. **Sending saves to the save thread.** About 125 save/checkpoint calls currently write through `&CheckpointStore`
   inline and use the result immediately (sequence numbers, compare-and-swap checks in `clock.rs`, `loading.rs`).
   Moving them means turning each into a `SaveJob` value and deciding what the game does when a later report says
   `Failed`. That changes behaviour, and doing it without a compiler would very likely leave the code broken.
2. **Moving the game state onto `GameLoop`.** `drive()` interleaves `net.recv_and_process().await` with the tick in one
   `select!`. Splitting it means the network thread sends `TransportEvent`s to the game thread and gets back
   `(Connection, Lane, Bytes)` sends. `Host` borrows `&Pack` (`Host<'_>`), so the pack must become `Arc<Pack>` or `'static` first.
3. **`Bytes` in `Peer::out`.** 25 broadcast sites would benefit, but `out` is also edited in place
   (`loading.rs:206` `iter_mut`, `insert`, `retain` in ~15 files). Change the type, then let `cargo check` show the call
   sites; most only need `Vec<u8>` → `Bytes::from(vec)`.

## Migration order
1. `cargo check` / `cargo test -p zrn_transport` (exercises `pipeline.rs`).
2. Run with real clients and `ZRN_TICK_STATS=1`. Compare before/after WAL using the p99 lines.
3. **Saves:** route `clock.save` (`server/mod.rs:1294`) through a `SaveWorker` first, then the other per-step checkpoints.
   Use `OnFailure::Halt` + stop the server on `Failed` to keep today's "a failed save stops the tick" semantics.
4. **Game thread:** make `Pack` `Arc`-shared, run `Host` inside `GameLoop`, keep tokio for the RakNet socket only,
   and connect them with `bounded()` channels (inbound events ~1024, outbound frames ~4096).
5. Use `rayon` only for the steps `TickStats` shows are slow.
