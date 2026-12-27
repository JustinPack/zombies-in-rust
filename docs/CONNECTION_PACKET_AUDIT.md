# Player connection packet review

Historical review: the newer progress section in `MASTER.md` supersedes the
session-specific PlayerHit and movement findings below. Consult that section
for live-verified behavior and the current open issues.

Scope: source review of the connection lifecycle, with focused regression tests.
This is not a claim that every gameplay packet is implemented or that a stock
client session has passed after these changes.

| Stage | Implementation | Findings |
| --- | --- | --- |
| UDP/RakNet acceptance | `zrn_transport/src/transport.rs` | Application ownership is keyed by address **and generation**. A new transition retires the previous generation even with the same GUID. Control-only connected events refresh an existing lease; they cannot create one. |
| Login | `server/mod.rs`, `server/residency.rs` | Login syntax/version checks precede asynchronous verification. Results bind to the original generation and only a peer still in Verifying. Account and slot reservations prevent duplicate admission. Frames received while verification is pending do not enter gameplay dispatch. |
| Profile and loading queue | `server/loading.rs`, `server/login_queue.rs` | Profile lookup uses the authenticated account. Local slot zero is the playable slot. Queue requests require the primary profile exchange. Fixed expiration leaving the former loader authorized to finish. Completion now checks the deadline directly, including the interval between maintenance passes. |
| Lobby files | `server/stock.rs`, `server/loading.rs` | Dataset IDs must advance in order. Multipart progression waits for actual queue acceptance and a matching acknowledgement; early/wrong acknowledgements do not advance the transfer. Acknowledgement timeout is driven by host time. |
| Content and chunks | `server/loading.rs`, `server/terrain.rs` | Content match precedes chunk loading. Chunk cancellation and request decoding have separate malformed-input handling. Capacity refusal returns retryable chunk replies. Completion counters alone do not grant world admission. |
| World entry | `server/loading.rs`, `server/mod.rs` | Entry checks the saved/created character, loading completion, center/readiness, and authoritative admission. Initial replication follows successful transition to Active. Persistence failures still propagate as server errors; this path is not fault-injection tested. |
| Active packets | `server/mod.rs`, individual handlers | Explicit outcomes exist, but many legacy boolean handlers still use `from_strict`. Each false-return path must be reviewed before claiming ordinary gameplay rejection can never disconnect a player. |
| Outgoing packets | `server/mod.rs::flush`, transport queue | Deferred sends keep their queue entry. Transfer progress changes only after Enqueued. Ordered fragments finish before newer deltas. Overflow and missing/disconnected transport sessions retire the link. |
| Disconnect/reconnect | `server/mod.rs::left/release`, transport owner | Active admissions, vehicle/chat/trade state and loading turns have cleanup paths. Generation checks protect replacement sessions. Some application disconnect results are discarded and remain an error-reporting gap. |

## Changes in this pass

- Expired loading turns now put the old peer into Closing before handing the
  turn to a successor. A completion arriving at or after its deadline is refused.
  Duplicate completion cannot expire the successor's turn.
- Failed position resolution or first-character persistence after admission
  now releases that admission before propagating the error. Previously the peer
  was still Loading, so normal active-peer cleanup would skip it. These failure
  branches have source review and compiler validation only, not injected I/O
  failures.
- Inbound gameplay routes use the named PacketKind values, through a header/body
  matcher, instead of duplicating their numeric IDs. Removed the unused
  HitStatistic enum variant; its ID remains in the diagnostic packet catalog.
  This does not add a HitStatistic handler.
- Removed unused registry/maximum copies from WeaponState. The committed item
  still resolves through its definition. No weapon damage model was added.
- The old container-request boolean adapter is now test-only; production uses
  the explicit container outcome path.
- Fishing timing/bobber fields are still consumed from the wire but are no
  longer stored as unused Action fields. Host timing remains authoritative.
  Catch generation and bobber simulation are still incomplete.

## Validation

- `cargo test -p zrn_transport --lib --offline`: **9 passed**, including new
  same-address/same-GUID replacement and control-only lease refresh cases.
- `tools/tests/loading_queue_harness.rs`: **5 passed**. This compiles the actual
  queue source with world/climate/peer-I/O doubles, covering timely completion,
  exact-deadline completion, maintenance expiry, obsolete generations, and
  queue-disabled behavior. It is not a whole-server or client integration test.
- `cargo check -p zrn_server --offline --release` with the owner's LTO,
  codegen-unit, incremental and optimization overrides: passed with **no
  warnings** (7m 33s). The test-enabled check also passed without diagnostics
  (11m 37s including time waiting for the first check).
- The registry audit still reports 303 stock packet IDs, 178 with direct Rust
  references, and no PacketKind ID mismatches. References are not proof that a
  packet's behavior is complete.

## Session evidence and remaining verification

The original session refused RequestItemsForContainer (134). The newer session
`logs/2026-12-25_13-23-31_011221/server.log` entered the world, committed 74 moves,
then refused a 93-byte PlayerHit (152). Neither log includes packet bodies.
The prior PlayerHit nested-ID width fix is independently supported by installed
client bytecode, but these logs cannot prove it resolves every PlayerHit case.

A stock-client run is still required for fresh/saved profiles, reconnects,
simultaneous queued connections, timeout followed by reconnect, asset/chunk
loading, movement, and combat. Combat's stable zombie IDs, partial mutation,
weapon wear persistence, unsupported target effects, driving, and animal
simulation remain blockers documented in `PACKET_AUDIT.md`. A warning-free
compile alone cannot establish that these systems work.

Concrete remaining disconnect cases requiring implementation review:

- `fishing.rs::decode` returns None for content bit 4 with present-fish = 1.
  The comment identifies an unsupported nested fish image, but the caller
  reports Malformed and disconnects. A supported stock shape must be decoded,
  or explicitly classified Unsupported without treating it as corrupt input.
- `chat.rs::receive_perk_levels` returns false when the server cannot produce
  the saved perk snapshot. `Host::dispatch` converts that to Malformed. This
  needs an explicit state-unavailable outcome rather than blaming packet syntax.
- Gameplay entry points reached before Active frequently return false, which
  dispatch treats as Malformed. Their phase policy and stock-client ordering
  need validation individually; changing every false to success would conceal
  real decoder failures.
