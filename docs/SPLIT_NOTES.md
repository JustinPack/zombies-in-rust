# Split notes

Generated automatically from the single-file `main.rs` (460,602 lines, 340 `// region src/...` blocks).

- Each region became a file at its labelled path (e.g. `src/server/lua/codec.rs`). Inline `mod x { ... }` was replaced by `mod x;`.
- The 15 top-level modules were grouped into 10 crates along their dependency cycles, so the crate graph is acyclic:
  network | world (world, player, session, outbox) | terrain (chunk_record, prepared_terrain) | terrain_file |
  simulation | transport | application (application, persistence) | play | native_methods | server (all server/* regions).
- Each crate's `lib.rs` re-exports its dependency modules (`pub use zrn_x::{...}`), so existing `crate::world::...` paths compile unchanged.
- `pub(crate)` became `pub`, and `pub(super)` on top-level module items became `pub`, because those items now cross crate boundaries.
- `src/main.rs` keeps the CLI entry point and imports `zrn_server::server`.

Not compiled here (no Rust toolchain in the sandbox). Run `cargo check` and look for:
1. External crate versions/features in the root `Cargo.toml` are guesses. Copy the real ones from the original manifest.
2. Orphan-rule errors, if any module implements a foreign trait for a type owned by another crate.
3. `#[cfg(test)]` helpers used across the old module boundaries.
