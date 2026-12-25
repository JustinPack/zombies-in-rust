# Packet audit: 42.22.2

Status: in progress. The 303-ID registry is inventoried; this is **not** a claim
that all 303 packets are implemented or behaviorally verified.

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

1. **PlayerHit (152) has no receive route.** It still reaches the fallback refusal.
   Packet 173 only validates/counts collision reports and cannot replace hit
   processing. Correct support needs the nested hit codecs, authoritative weapon
   and target resolution, reach checks, damage/condition/endurance effects,
   persistence, and replies. Counting or dropping packet 152 would not implement
   combat. The older session mentioned in MASTER.md already observed this gap.
2. **Additional stock client actions lack direct receive routes.** Examples include
   HumanVisual/SyncVisuals (16/18), ChangeSafety (23), ForageItemFound (29),
   FishingAction (124), PlayerEmptyShot (174), PlayerSteppedOnGlass (175), and
   ranged weapon sound (178/179). Their desired authoritative behavior must be
   implemented and tested; blindly relaying client state is not a fix.
3. **Feature restrictions need explicit protocol contracts.** Animal ownership,
   driving physics/towing, debug/operator packets, co-op local slots, and Steam
   authentication are not all supported by this prepared NoSteam host. Some
   refusals are deliberate. A full stock-compatible server requires substantial
   additional gameplay work, not just parser corrections.
4. **A boolean handler result conflates several outcomes.** Some handlers return
   false for malformed data, missing support, or an ordinary rejected action.
   Host::frame disconnects on any false result. The container path is separated
   now; the remaining handlers need a staged conversion to explicit accepted,
   denied/stale, unsupported, and malformed outcomes with per-handler fixtures.
   Broadly accepting unknown packets would conceal these gaps.

## Regression checks

Tests added for container request fixtures, exact lengths/truncation, reach and
compartment preservation; sound material flags; time synchronization; movement
publication; RequestData enums and multipart acknowledgements; chunk ID conflicts,
CRC bounds, and cancellation atomicity; transport expiry and backpressure; and
4,096 deterministic inputs through nine shared decoders.

Build and test results will be recorded after completion. No live game session
has yet been run against the changed executable. The runtime database and
baseline executable have not been edited.

Reproduce the registry check with `python tools/audit_packets.py`.
Use `--cache-bytecode` for local inspection output and `--write-catalog` only when
intentionally refreshing the compiled diagnostic names.
