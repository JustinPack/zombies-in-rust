# Code-quality audit (automated)

No Rust toolchain (cargo / rustc / clippy / rustfmt) exists in the build sandbox, so these checks were done
with Python scripts (`scripts/audit_dedupe.py`). Run the real tools locally as the final step (commands below).

## 1. Structural sanity
- 350 `.rs` files scanned. Comment-, string- and char-literal-aware bracket balance: all files balanced.
- Every region file is at its labelled path, and no original code line went missing in the split.

## 2. Duplicate code
| Finding | Count | Action |
|---|---|---|
| `migrated_*` functions in `native_methods.rs` with identical signature **and** body under different names | 64 copies in 50 groups | **Fixed.** Each copy replaced by `use self::<canonical> as <name>;` (~1114 lines removed). Every call site keeps working. |
| `migrated_*` functions with identical bodies but different signatures (parameter types) | 927 | Left alone: merging them needs generics, so it's a human refactor. |
| Exact duplicate helper fns across modules (`flag`, `reply`, `read_ref`/`write_ref`, `remember`, `byte`, `keep`) | 8 groups, 64 lines | Reported only. They're private helpers in different modules, and moving them into a shared module is a design choice. |
| Repeated 12-statement blocks | 1,133 windows, ~95% in `native_methods.rs` | That code was machine-generated. Fixing it means regenerating it, not hand-editing. |

## 3. Looping references
- **Crate level: none.** The 10-crate dependency graph has no cycles.
- **Module level, inside crates (allowed in Rust, but they're design smells):**
  - `zrn_world`: `outbox` ↔ `player` ↔ `session`
  - `zrn_application`: `application` ↔ `persistence`
  - `zrn_server`: 32 of the 39 server modules form one cycle through `server/mod.rs` (mostly `use super::*` and shared types such as `Host`/`Peer`).
  Breaking these means moving shared types into leaf modules, which changes the API, so it wasn't automated.

## 4. Formatting hygiene
- Trailing whitespace stripped on 8 lines (never inside string literals). All files end with a newline.

## Run locally to finish
```
cargo fmt --all
cargo clippy --workspace --all-targets --fix --allow-dirty -- -W clippy::all
cargo clippy --workspace --all-targets -- -D warnings
cargo machete            # unused dependencies (cargo install cargo-machete)
cargo +nightly udeps     # alternative unused-dependency check
npx jscpd --min-lines 8 --format rust crates/   # duplicate-code report
cargo modules dependencies --package zrn_server --acyclic   # module cycle view (cargo install cargo-modules)
```
