# Dedicated server usage

`zomboid-rust-native` is a closed, non-Steam 42.22.2 dedicated host. It never
opens a listener unless you run `serve` against an existing, enrolled pack and
database. All commands are offline preparation or maintenance except `serve`.

Build the release binary first:

```
cargo build --release
```

The binary is `target/release/zomboid-rust-native.exe` on Windows (no `.exe`
suffix on Unix). Run it with no arguments or with `help` / `-h` / `--help` to
print the command summary.

## 1. Pack directory

Every command takes a `<pack-dir>` that holds the prepared world components.
`Prepared::load` requires at least:

| File | Purpose |
|---|---|
| `stock-world.data` | PZDATA06 world profile (fingerprint is the `<world-sha256>` argument) |
| `stock-starter.data` | PZSTART1 starter pack bound to the same fingerprint |
| `stock-terrain.data` | PZCHNK02 terrain patch with SHA-256 trailer |
| `stock-lots/` | optional; `prepared-terrain.txt` (or `*_*.lotheader` + `world_*.lotpack`) and `newtiledefinitions.tiles` |
| `stock-items/` | optional; `normal.txt`, `clothing.txt`, `literature.txt`, `map.txt`, `key.txt`, `alarmclock*.txt`, plus optional `container.txt`, `food.txt`, `drainable.txt` |
| `stock-recipes/` | optional recipe catalog (requires `stock-items`) |
| `stock-loot/` | optional loot tables; when present, `stock-rooms/` is also required |
| `stock-utilities.txt` | optional utility exclusion export |

The `<world-sha256>` argument is the 64-hex-digit SHA-256 of
`stock-world.data`. Every command re-verifies the pack against it.

## 2. Create a new world

A fresh pack is built in three offline steps. Each step writes only its own
component and refuses to overwrite an existing one.

### 2.1 Prepare the world profile

```
zomboid-rust-native prepare-world <source-dir> <manifest-sha256> <pack-dir>
```

- `<source-dir>` must contain `world.txt` (PZ-WORLD-251.1 description) and
  `WorldDictionary.bin`, plus `recorded_media.lua` / `recorded_media.bin` when
  the manifest pins a media index, and `servermap_symbols.bin` when it pins a
  shared map.
- `<manifest-sha256>` is the SHA-256 of `world.txt`.
- `<pack-dir>` must not already contain `stock-world.data`,
  `stock-starter.data` or `stock-terrain.data`.
- On success the command prints the new `stock-world.data` SHA-256. Keep that
  value: it is the `<world-sha256>` used by every later command.

### 2.2 Prepare the starter pack

```
zomboid-rust-native prepare-starter <pack-dir> <world-sha256>
```

Writes `stock-starter.data` into `<pack-dir>`, bound to the world fingerprint.

### 2.3 Prepare the terrain patch

```
zomboid-rust-native prepare-terrain <source-dir> <manifest-sha256> <pack-dir>
```

- `<source-dir>` must contain `terrain.txt` (PZ-TERRAIN-251.1 manifest) and
  the cell files it references.
- `<manifest-sha256>` is the SHA-256 of `terrain.txt`.
- Fails if `stock-terrain.data` already exists.

### 2.4 Verify the pack

```
zomboid-rust-native verify <pack-dir> <world-sha256>
```

Checks the world fingerprint, starter, terrain and every chunk record without
opening a listener.

## 3. Enroll accounts

Enrollment is closed: only accounts written into the SQLite database can log
in. Credentials are read from **piped stdin** (the command refuses a terminal),
up to 63 bytes, with a trailing newline stripped.

```
zomboid-rust-native init <pack-dir> <world-sha256> <new-db> <account>
```

Creates a brand-new enrollment database and the first account. `<new-db>` must
not exist.

```
zomboid-rust-native add <pack-dir> <world-sha256> <existing-db> <account>
```

Adds another account to an existing database.

```
zomboid-rust-native accounts <pack-dir> <world-sha256> <existing-db>
```

Lists accounts: owner id, name, enabled/disabled, and character state
(`hours survived, health` or `not created`).

```
zomboid-rust-native passwd <pack-dir> <world-sha256> <existing-db> <account>
```

Replaces an account credential from piped stdin.

```
zomboid-rust-native ban|unban <pack-dir> <world-sha256> <existing-db> <account>
```

Disables or re-enables an account. The character is retained.

```
zomboid-rust-native addxp <pack-dir> <world-sha256> <existing-db> <account> <skill-id> <amount>
```

Grants XP to an existing character and prints the new XP total and level.

```
zomboid-rust-native backup <pack-dir> <world-sha256> <existing-db> <new-backup-db>
```

Writes a private backup copy of the enrollment database.

Example (PowerShell, piped credential):

```
"correct-horse-battery" | .\zomboid-rust-native.exe init .\pack <world-sha256> .\world.db alice
```

## 4. Serve the world

```
zomboid-rust-native serve <pack-dir> <world-sha256> <existing-db> <udp-port> [server.ini]
```

- `<udp-port>` must be 1024 to 65535.
- Without `server.ini` the host binds to loopback only (`127.0.0.1`).
- The pack is loaded and the database is claimed exclusively before the
  listener binds; an account must be enabled.
- The process runs until stdin sends `quit` (or the stream closes).

### 4.1 `server.ini` overlay

The optional INI is a closed overlay. Unknown, duplicate or malformed options
abort before the listener binds. Native-only keys:

| Key | Meaning |
|---|---|
| `BindAddress` | IPv4 bind address; default `127.0.0.1` |
| `AllowedIPs` | Comma-separated RFC1918 peer addresses (required for a private bind) |
| `SaveWorldEveryMinutes` | Periodic checkpoint interval; `0` disables |
| `ServerLua` | `sha256:file` for an operator script |
| `TranslationCatalog` | `sha256:file` for a translation catalog (requires `ServerLua`) |
| `VehicleCatalog` | `sha256:file` for a vehicle catalog |
| `ZombiePopulation` | Zombie population cap (0 to 128) |
| `ClientCommandFilter` | Logging filter rules |
| `ClientCommandModules` | Comma-separated module names (requires `ServerLua`) |
| `GlobalObjectCommandSystems` | Comma-separated system names (requires `ServerLua`) |

Public options (`MaxPlayers`, `PublicName`, `GlobalChat`, `AnnounceDeath`,
`SleepAllowed`, `SleepNeeded`, `Faction`, `FactionDaySurvivedToCreate`,
`FactionPlayersRequiredForTag`, `PlayerSafehouse`, `SafehouseAllowLoot`,
`SafehouseAllowRespawn`, `MapRemotePlayerVisibility`,
`SafehouseAllowNonResidential`, `SafehouseDaySurvivedToClaim`,
`SafehouseAllowTrepass`, `DisableSafehouseWhenOwnerConnected`,
`SafeHouseRemovalTime`, `War`, `WarStartDelay`, `WarDuration`,
`WarSafehouseHitPoints`, `LoginQueueEnabled`, `LoginQueueConnectTimeout`,
`ChatStreams`, `ServerWelcomeMessage`, `Open`/`Public`, `DoLuaChecksum`,
`PauseEmpty`) follow the stock 42.22.2 table.

Example private-LAN host:

```
BindAddress=192.168.1.10
AllowedIPs=192.168.1.20,192.168.1.21
MaxPlayers=8
PublicName=My Rust World
SaveWorldEveryMinutes=15
```

## 5. Local console

While `serve` is running, lines typed on stdin are applied to the live world.
`quit` stops the host; `save` commits a checkpoint. Other accepted commands
include `servermsg <text>`, `players`, `connections`, `list`, `help`,
`addxp <account> <skill>=<amount>`, `additem <account> <name> [count]`,
`setTimeSpeed <value>`, `startrain` / `stoprain` / `stopweather` /
`startstorm`, safehouse commands, and the barricade/key/battery/fuel controls.
A line that is rejected prints `local world control rejected`.

## 6. Limitations

- Non-Steam 42.22.2 only; the host is closed and experimental.
- Loopback by default. A private bind requires an explicit `BindAddress` and
  `AllowedIPs`; public addresses are not supported.
- The pack fingerprint must match `stock-world.data` exactly; changing any
  component requires preparing a new pack.
- Enrollment is offline only; there is no self-registration.
