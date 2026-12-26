# Packet audit: 42.22.2

Status: in progress. The 303-ID registry is inventoried; this is **not** a claim
that all 303 packets are implemented or behaviorally verified. The owner reports
a successful optimized build (8m 36s). That build predates the follow-up fixes
below; it is not evidence of wire compatibility or gameplay correctness.

## Follow-up review of the updated implementation

Fixed the FishingAction decoder failing to advance past its state byte before
reading ConnectionPlayer. Fixed PlayerHit nested packet IDs to consume four
bytes: the installed client's PlayerHitPacket.parse calls getInt before converting
the ID to a short. Updated the codec fixtures accordingly. Removed unnecessary
mutability in the two ranged sound readers and restricted the full-body combat
fixture decoder to test builds.

Validation: the two combat codec tests passed in an isolated Rust test harness
using the actual source module. The registry audit reports 303 IDs, 178 with
direct references, and no PacketKind mismatches. No full build or live-session
verification has been performed after these follow-up edits.

Confirmed blockers in the current combat implementation:

- `damage_zombie` removes a vector element while wire IDs are still vector index
  plus one. This renumbers surviving zombies and invalidates client references,
  including later targets in the same attack. Stable IDs are required.
- Targets are mutated during validation. A later stale target can return Stale
  after earlier damage has already been applied, without completing wear or
  publication. Validate the entire attack before applying effects.
- Damage is fixed at 1.0; object, vehicle, player and animal hits are marked
  successful without implementing their effects. These are unfinished gameplay
  branches, not merely missing live tests.
- Weapon condition persistence errors are discarded. Damage, item wear and
  lifecycle persistence need a consistent commit strategy.
- Zombie reach currently checks a two-tile rectangle with no line-of-sight or
  weapon-specific range check.

The follow-up connection review and warning cleanup are recorded in
[CONNECTION_PACKET_AUDIT.md](CONNECTION_PACKET_AUDIT.md). Unused stored metadata
was removed without claiming the missing gameplay behavior is implemented.
Driving physics/towing and animal simulation remain implementation work.

## Evidence

- Session: `logs/2026-12-25_12-47-50_217147/`. The server refused an active-session
  17-byte frame with header `86 00 86` (RequestItemsForContainer, 134), after 31
  committed moves. There were no movement corrections or attack reports.
- The supplied client debug log contains no packet parsing exception. Its font,
  script, and map-asset errors do not establish a server serialization failure.
- Wire layouts were inspected in the locally installed `projectzomboid.jar` using
  `javap`. No game files were changed, and no external protocol guesses were used.
- `PACKET_INVENTORY.md` lists every stock ID and direct Rust references. Both send
  and receive references are included. Missing references are investigation leads,
  not proof of a missing handler: legacy callbacks and dynamic IDs need review.
- All explicit `PacketKind` names and IDs agree with the installed registry.

## Changes

### Container exploration (134)

Previously `nearby_container` returned the same failure for a malformed request,
an unsupported but valid ContainerID variant, and an out-of-reach request. The
caller disconnected the session for every failure.

The decoder now separates malformed data from non-actionable requests. Valid
object-form requests and delayed/out-of-reach requests are harmless no-ops.
Furniture and corpse exploration still requires the existing site, delivery,
reach, access, health, and persistence checks. The address is decoded once.
IsoObject has containerIndex=-1 in the stock format and must not be translated
into compartment zero. Unknown sites do not create loot.

The log records only the header and length, so it cannot distinguish an object
request from a corpse request: both can be 17 bytes. The fix covers both known
failure paths, but a live reproduction remains necessary.

### PlaySound optional material fields (177)

The Rust reader previously required a single flag byte in 0..=3 after the sound
name. Stock also uses bits 4 and 8 to append bullet-hit and melee-hit material
enums. These valid packets were silently discarded. The reader now validates
all four flags and the optional enum fields, including exact length and enum
bounds (27 bullet materials, 17 melee materials). Existing sender binding and
sound rate limits remain in effect.

### Repeated optional snapshot requests (194, 218, 294)

Previously the first request set an `extras` bit, and a repeated request fell
through to refusal and disconnection. Requests are now repeatable. Fishing and
radio snapshots are coalesced while a matching reply is already queued, and use
the bounded notification helper. The extras bits still record subscriptions.

### Explicit packet outcomes

`network_frame::PacketOutcome` now separates accepted, denied, stale,
unsupported and malformed results. `WorldHost::handle`, `Host::dispatch` and
`Host::frame` carry that type; only malformed data is terminal. Ordinary
rejected or stale actions stay connected. Existing phase, authorization and
feature policies remain explicit and per-handler rather than globally changing
every legacy `false`.

### PlayerHit (152) and combat actions

Added `server/combat.rs` and `server/combat/wire.rs`. The codec follows the
42.22.2 nested hit variants (PlayerHitSquare/Object/Vehicle/Zombie/Player/Animal)
with variable hit and tracer counts; it does not assume the historical 93-byte
frame. The host resolves the actor, held physical weapon and target from
committed state, checks condition/reach, stages zombie damage and actor removal,
records bounded combat exertion, decrements weapon condition when possible and
publishes population updates. Client-reported hit damage is never trusted.

PlayerEmptyShot (174) validates the active actor and authoritative hand item.
Zombie population now carries server-owned health and lifecycle removal.

### Additional stock client actions

- HumanVisual (16) and SyncVisuals (18): structural validation against the
  profile/visual bounds, sender binding, and rebroadcast to relevant viewers.
  HumanVisual only rewrites the profile at the verified visual range and length.
- ChangeSafety (23): server-owned transition, cooldown, actor binding and
  non-PvP zone policy, with authoritative replication.
- ForageItemFound (29): validates the wild-food catalogue token and amount;
  unknown items are denied without granting anything.
- FishingAction (124): decodes the stock Action envelope, validates the
  committed rod/condition/position, owns start/stop timing and does not treat
  the fishing snapshot as authorization.
- PlayerSteppedOnGlass (175): validates actor/location/health, checks issued
  footwear, and applies a committed foot injury to barefoot characters.
- RangedWeaponSound / LoopedRangedWeaponSound (178/179): verified codecs,
  sender-bound source checks, rate limits and loop termination state.

### Movement diagnostics

`StepBlock` diagnostics are carried through `MovementOutcome` and
`MovementStatus` to loading.rs. `checked_leg`, `step_window_detailed` and the
stair/gate crossing path report the exact blocked edge or policy (closed edge,
excluded tile, stair obstruction/gate, divergent diagonal paths, undelivered
chunk, height mismatch, long-route stairs). The two-path diagonal requirement
and stair checks are preserved, not relaxed.

### Diagnostics

Refusal messages now include the stock packet name. The catalog is generated
from the installed registry, and the shared packet ordinal check uses its size.
Malformed container requests additionally report a fixed reason (player slot,
address encoding, or trailing data). No packet payloads or credentials are logged.

## Review coverage and limits

| Area | Review performed | Remaining validation |
| --- | --- | --- |
| Transport | Connection generations, expiry/replacement, terminal versus deferred queue results, ordered/chunk lanes, receive cancellation and shutdown cleanup | Real loss/reordering/backpressure sessions |
| Session dispatch | Header/ID branches, phase gates, fallback refusal, local versus online player IDs, queue checks | Complete fixtures for every branch and phase |
| Loading/chunks | RequestData enum layout, multipart acknowledgement windows, chunk count/CRC/address validation, cancellation before mutation | Full cold-world download and reconnect |
| Movement/state | Movement codec, published movement, state envelope and binding, authoritative movement update | Every prediction/state subtype and diagonal/climb gameplay |
| Inventory | ContainerID variants, equipment direction asymmetry, transfer batch validation and commit ordering, drop flags, stats hints, alarm/placement layouts | Item families, nested containers, timed actions and concurrent trades |
| World objects | SyncIsoObject length routing; doors, curtains, lights, stoves and generator state/access checks | Each object subtype in the prepared world |
| Social | Chat author binding/rate limits, faction/safehouse staged persistence, ticket author restriction, remote position visibility | Multiple clients, membership changes during backpressure |
| Zombies/vehicles | Server-owned zombie policy, request counts, vehicle seat binding and request queue handling | Stock driving and client-owned simulation are not implemented by these paths |
| Sound/radio | PlaySound, StopSound, WorldSound, PlayWorldSound field order; accepted-speech radio relay | Multi-client playback and all source-object types |
| Lua/custom/gameplay | Shared command routing inspected; source references inventoried | The large Lua bridge and all gameplay commands have not been exhaustively reviewed |

## Unresolved implementation gaps

1. **PlayerHit (152) is routed but needs runtime validation.** The nested codec,
   authoritative weapon/target resolution, reach/condition checks, zombie health
   and lifecycle updates, exertion and item-condition staging are present. A live
   combat reproduction and exact reply-parity review remain.
2. **Additional stock client actions are routed but need live validation.**
   HumanVisual/SyncVisuals (16/18), ChangeSafety (23), ForageItemFound (29),
   FishingAction (124), PlayerEmptyShot (174), PlayerSteppedOnGlass (175), and
   ranged weapon sound (178/179) now validate and stay connected on ordinary
   denial/staleness. Some deeper stock effects (for example full fishing catch
   item generation, PvP target injuries and all visual fields) remain partial.
3. **Feature restrictions need explicit protocol contracts.** Animal ownership,
   driving physics/towing, debug/operator packets, co-op local slots, and Steam
   authentication are not all supported by this prepared NoSteam host. Some
   refusals are deliberate. A full stock-compatible server requires substantial
   additional gameplay work, not just parser corrections.
4. **Some legacy handlers still return booleans.** The shared outcome type and
   loading/container/new-action paths use explicit outcomes. Older gameplay
   handlers are mapped explicitly at the dispatch boundary (mostly strict for
   malformed decoders); they still need individual migration and per-handler
   fixtures so ordinary denial is never conflated with malformed data.

## Regression checks

Tests added for container request fixtures, exact lengths/truncation, reach and
compartment preservation; sound material flags; time synchronization; movement
publication; RequestData enums and multipart acknowledgements; chunk ID conflicts,
CRC bounds, and cancellation atomicity; transport expiry and backpressure; and
4,096 deterministic inputs through nine shared decoders.

Tests were extended for packet outcomes, container outcomes, combat hit codec
variability/truncation, sound material flags, and movement diagnostic fixtures.
Cargo build/check/test was intentionally not run per the workorder. No live game
session has yet been run against the changed executable. The runtime database
and baseline executable have not been edited.

Reproduce the registry check with `python tools/audit_packets.py`.
Use `--cache-bytecode` for local inspection output and `--write-catalog` only when
intentionally refreshing the compiled diagnostic names.
