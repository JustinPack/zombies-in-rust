# Tick-path panic points

`.unwrap()`/`.expect()` calls found directly inside the functions called by `Host::advance` and `Host::flush`. With one game thread, any of these panicking stops every session.
Calls in helpers further down are not listed: run `cargo clippy -p zrn_server -- -W clippy::unwrap_used -W clippy::expect_used` for the full set.

They were **not** auto-rewritten. Many are invariant checks (e.g. `expect("pinned request")`), so the right replacement (`?`, log and skip, or a disconnect) depends on the case.

| File | Line | Tick step | Code |
|---|---|---|---|
| `server/appliances.rs` | 464 | `advance_machines` | `let int = \|at: usize\| i32::from_be_bytes(f[at..at + 4].try_into().unwrap());` |
| `server/curtains/actions.rs` | 374 | `advance_actions` | `let id = p.active().unwrap();` |
| `server/curtains/actions.rs` | 380 | `advance_actions` | `Action::Boards(_) => self.finish_boards(i, a.board.unwrap())?,` |
| `server/fleet/cargo_doors.rs` | 398 | `advance_cargo_doors` | `let owner = self.live[i].active().expect("bound actor");` |
| `server/fleet/cargo_doors.rs` | 408 | `advance_cargo_doors` | `let car = self.fleet.0.get_mut(&request.id).expect("bound car");` |
| `server/fleet/cargo_doors.rs` | 412 | `advance_cargo_doors` | `.expect("bound passenger window");` |
| `server/fleet/cargo_doors.rs` | 416 | `advance_cargo_doors` | `let door = car.cargo_door(request.part).expect("bound cargo door");` |
| `server/inventory/clothing.rs` | 705 | `advance_clothing` | `let req = peer.wardrobe.pending.take().unwrap().request;` |
| `server/inventory/transfer.rs` | 1080 | `advance_transfers` | `let a = p.transactions.pending.remove(at).unwrap();` |
| `server/inventory/transfer.rs` | 1101 | `advance_transfers` | `p.transactions.lightweight = streak.expect("committed quote");` |
| `server/lamps.rs` | 377 | `advance_lamps` | `let l = w.lamps.sites.get_mut(&key).unwrap();` |
| `server/lamps.rs` | 431 | `advance_lamps` | `let read = \|at\| i32::from_be_bytes(f[at..at + 4].try_into().unwrap());` |
| `server/population.rs` | 1017 | `population_tick` | `.unwrap()` |
| `server/power.rs` | 420 | `advance_power` | `let owner = peer.active().unwrap().owner;` |
| `server/terrain.rs` | 784 | `unload` | `let chunk = self.0.get_mut(&coord).unwrap();` |
| `server/terrain.rs` | 787 | `unload` | `let (_, raw_len) = overlay.packed.expect("hot original");` |
| `server/terrain.rs` | 795 | `unload` | `.map(\|&at\| (at, chunk.state[at..at + 3].try_into().unwrap()))` |
| `server/terrain.rs` | 916 | `unload` | `.unwrap()` |
| `server/terrain.rs` | 1119 | `unload` | `.expect("supply page")` |
| `server/terrain.rs` | 1139 | `unload` | `.unwrap()` |
| `server/wave.rs` | 240 | `publish_radio_silence` | `let pending = self.live[i].speech.as_mut().expect("matched accepted speech");` |
