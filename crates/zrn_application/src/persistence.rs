//! Persistence foundation — checkpoint and restore one entity's
//! authoritative position into a fresh `World`, through a disposable,
//! versioned SQLite database.
//!
//! Transaction and pragma discipline follows the read-only baseline's
//! `src/application/store.rs` (`synchronous` per `apply_durability`, default WAL+NORMAL, `trusted_schema=OFF`,
//! `foreign_keys=ON`, an explicit `user_version` format gate, and
//! `transaction()`/`commit()` with upsert-on-conflict). Its account schema
//! is deliberately NOT reused: this store persists exactly one entity's
//! durable identity and position.
//!
//! What is serialized — and what is not:
//!
//! - serialized: the durable `SaveId` (as a signed SQLite INTEGER, with an
//!   explicit boundary: IDs above `i64::MAX` are refused, never truncated),
//!   the entity kind (stable encoding), and the exact `(x, y, z)` tile;
//! - **never serialized**: session IDs, network IDs, or slotmap handles.
//!   Restoring issues a fresh handle and a fresh network ID; the durable
//!   save ID is the only identity consumed.
//!
//! Database ownership — creation is separated from reopening, with no
//! emptiness heuristic in between:
//!
//! - [`CheckpointStore::create`] works only at a **brand-new path
//!   reserved atomically** (`create_new`): every existing file is refused,
//!   even an empty one. Schema, project marker, and version stamping happen
//!   in **one transaction**; a failure *attempts* to remove the reserved
//!   file — best-effort, not guaranteed, because the removal error is
//!   ignored, so an inert empty orphan file may remain (later `create`/`open`
//!   calls refuse it rather than trust it).
//! - [`CheckpointStore::open`] works only on an **existing** file and never
//!   creates or repairs it (opened without SQLite's CREATE flag). It
//!   requires the project marker, a matching meta version, and **both** the
//!   `meta` and `entity_checkpoint` tables — a marked `meta` table alone
//!   does not pass. Anything else is refused without alteration.
//!
//! The optional stock extensions store item locations and door revisions
//! separately from the core entity checkpoints.

mod backup;
pub mod facilities;
pub mod items;
pub mod objects;
pub mod runtime;
pub mod stock;

use crate::world::{EntityHandle, EntityKind, EntityRecord, RestoreError, SaveId, World};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

/// Schema format version.
pub const SCHEMA_VERSION: i32 = 1;

/// Project marker stamped into `meta` inside the schema transaction. A
/// database without this exact marker was not created by this store.
pub const PROJECT_MARKER: &str = "zomboid-rust-native.checkpoint.v1";

/// Why a store operation failed. Every failure leaves the previous
/// checkpoint intact and never alters a database it does not own.
#[derive(Debug)]
pub enum StoreError {
    Sql(rusqlite::Error),
    /// Filesystem failure while reserving or cleaning up the database file.
    Io(std::io::Error),
    /// `create` refused: the path already holds a file, even an empty one.
    DatabaseExists,
    /// `open` refused: the path holds no file. Opening never creates.
    MissingDatabase,
    /// The database carries tables but no verified project marker (or a
    /// corrupt marker row): it is not ours. Refused without alteration.
    UnrelatedDatabase,
    /// A verified database declares a format version other than
    /// [`SCHEMA_VERSION`]; migrations are a later task.
    UnsupportedSchemaVersion {
        found: i32,
    },
    /// `PRAGMA user_version` disagrees with the stamped meta version.
    VersionMismatch {
        pragma: i32,
        meta: i32,
    },
    /// The handle does not resolve in the given world.
    EntityNotLive,
    /// A live entity without a save binding (the world always binds one).
    MissingSaveBinding,
    /// The save ID does not fit SQLite's signed INTEGER; refused
    /// explicitly — no truncation, no wrap, no silent reuse.
    SaveIdOutOfRange(SaveId),
    /// A save ID that a world never issues (zero) reached the store.
    CorruptCheckpoint(SaveId),
    /// No checkpoint exists for the requested save ID.
    NotFound(SaveId),
    /// The entity restore into the world was refused (see `RestoreError`).
    Restore(RestoreError),
    /// Test-only fault injection (see `inject_pre_commit_failure`): the
    /// checkpoint wrote its rows inside the transaction, then failed
    /// before commit; the transaction rolls back and the previous
    /// checkpoint is intact.
    InjectedPreCommitFailure,
}

/// Stable kind encoding for the checkpoint table.
fn kind_to_stable(kind: EntityKind) -> i64 {
    match kind {
        EntityKind::Player => 0,
        EntityKind::Zombie => 1,
        EntityKind::Item => 2,
        EntityKind::Container => 3,
        EntityKind::Unknown => 4,
    }
}

fn kind_from_stable(value: i64) -> Option<EntityKind> {
    match value {
        0 => Some(EntityKind::Player),
        1 => Some(EntityKind::Zombie),
        2 => Some(EntityKind::Item),
        3 => Some(EntityKind::Container),
        4 => Some(EntityKind::Unknown),
        _ => None,
    }
}

/// A checkpoint store over one SQLite database file. It **upserts one row
/// per `SaveId`** — a later checkpoint of the same player replaces that
/// row — and returns a fresh commit sequence each time.
pub struct CheckpointStore {
    conn: Connection,

}

impl CheckpointStore {
    /// Create a checkpoint database at a **brand-new path**.
    ///
    /// The path is reserved atomically with `create_new`: every existing
    /// file is refused with [`StoreError::DatabaseExists`], even an empty
    /// one. Schema, marker, and version are stamped in a single transaction.
    /// If anything fails, removal of the reserved file is attempted but is
    /// **best-effort, not guaranteed**: the removal error is ignored, so a
    /// failed creation can leave an empty orphan file behind. Such an orphan
    /// is inert — a later `create` refuses it (`DatabaseExists`) and `open`
    /// refuses it (`UnrelatedDatabase`) — but it is not cleaned up
    /// automatically.
    pub fn create(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::create_with(path.as_ref(), |_| Ok(()))
    }

    fn create_with(
        path: &Path,
        extension: impl FnOnce(&Connection) -> rusqlite::Result<()>,
    ) -> Result<Self, StoreError> {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(StoreError::DatabaseExists);
            }
            Err(err) => return Err(StoreError::Io(err)),
        }
        match Self::initialize(path, extension) {
            Ok(store) => Ok(store),
            Err(err) => {
                // Best-effort cleanup: the removal error is ignored, so an
                // empty orphan file may remain. It is inert — later `create`
                // and `open` calls refuse it rather than trust it.
                let _ = std::fs::remove_file(path);
                Err(err)
            }
        }
    }

    /// One transaction: schema, marker, version. Only reachable from
    /// [`CheckpointStore::create`] after an atomic reservation, so the
    /// tables never pre-exist and no emptiness heuristic is consulted.
    fn initialize(
        path: &Path,
        extension: impl FnOnce(&Connection) -> rusqlite::Result<()>,
    ) -> Result<Self, StoreError> {
        let mut conn = Connection::open(path).map_err(StoreError::Sql)?;
        conn.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;",
        )
        .map_err(StoreError::Sql)?;
        apply_durability(&conn).map_err(StoreError::Sql)?;
        let tx = conn.transaction().map_err(StoreError::Sql)?;
        tx.execute_batch(
            "CREATE TABLE meta (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         ) STRICT;
         CREATE TABLE entity_checkpoint (
             save_id INTEGER PRIMARY KEY,
             kind INTEGER NOT NULL,
             x INTEGER NOT NULL,
             y INTEGER NOT NULL,
             z INTEGER NOT NULL,
             seq INTEGER NOT NULL
         ) STRICT;",
        )
        .map_err(StoreError::Sql)?;
        tx.execute(
            "INSERT INTO meta(key, value) VALUES ('project_marker', ?1)",
            params![PROJECT_MARKER],
        )
        .map_err(StoreError::Sql)?;
        tx.execute(
            "INSERT INTO meta(key, value) VALUES ('schema_version', ?1)",
            params![SCHEMA_VERSION.to_string()],
        )
        .map_err(StoreError::Sql)?;
        extension(&tx).map_err(StoreError::Sql)?;
        tx.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION};"))
            .map_err(StoreError::Sql)?;
        tx.commit().map_err(StoreError::Sql)?;
        Ok(Self {
            conn,

        })
    }

    /// Open an **existing** checkpoint database. Never creates, never
    /// repairs: a missing path is [`StoreError::MissingDatabase`], and the
    /// connection is opened without SQLite's CREATE flag so the file cannot
    /// be materialized here.
    ///
    /// Verification requires all of: the `meta` and `entity_checkpoint`
    /// tables, the exact [`PROJECT_MARKER`], a meta `schema_version` equal
    /// to [`SCHEMA_VERSION`], and a `PRAGMA user_version` matching the meta
    /// version. Anything else — including a marked `meta` table without the
    /// checkpoint table, or a view-only or foreign database — is refused
    /// without alteration.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if !path.exists() {
            return Err(StoreError::MissingDatabase);
        }
        // READ_WRITE without CREATE: the open must not materialize anything.
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(StoreError::Sql)?;
        conn.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;",
        )
        .map_err(StoreError::Sql)?;
        apply_durability(&conn).map_err(StoreError::Sql)?;

        let has_meta = table_exists(&conn, "meta")?;
        let has_checkpoint = table_exists(&conn, "entity_checkpoint")?;
        // Both tables are required: a marked meta table alone does not pass.
        if !has_meta || !has_checkpoint {
            return Err(StoreError::UnrelatedDatabase);
        }
        let marker: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'project_marker'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(StoreError::Sql)?;
        if marker.as_deref() != Some(PROJECT_MARKER) {
            return Err(StoreError::UnrelatedDatabase);
        }
        let meta_version: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(StoreError::Sql)?;
        let meta_version: i32 = meta_version
            .and_then(|v| v.parse().ok())
            .ok_or(StoreError::UnrelatedDatabase)?;
        if meta_version != SCHEMA_VERSION {
            return Err(StoreError::UnsupportedSchemaVersion {
                found: meta_version,
            });
        }
        let pragma_version: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(StoreError::Sql)?;
        if pragma_version != meta_version {
            return Err(StoreError::VersionMismatch {
                pragma: pragma_version,
                meta: meta_version,
            });
        }
        Ok(Self {
            conn,

        })
    }

    /// The database's declared format version.
    pub fn schema_version(&self) -> Result<i32, StoreError> {
        self.conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(StoreError::Sql)
    }

    /// Test-only fault switch: arm a failure that fires **after** the
    /// checkpoint's rows are written inside the transaction and **before**
    /// commit. This method does not exist in production builds.


    /// Checkpoint a live entity: reads its authoritative record and save
    /// binding from the world, then upserts the durable row in one
    /// transaction. Returns the committed sequence number. This is the only
    /// production writer; it is world-backed by design.
    pub fn checkpoint_entity(
        &mut self,
        world: &World,
        handle: EntityHandle,
    ) -> Result<i64, StoreError> {
        let record = world
            .resolve(handle)
            .cloned()
            .ok_or(StoreError::EntityNotLive)?;
        let save = world
            .save_id_of(handle)
            .map_err(|_| StoreError::MissingSaveBinding)?;
        self.write_checkpoint(save, &record)
    }

    /// Private writer shared by `checkpoint_entity` and in-crate boundary
    /// tests. Not part of the production API: callers checkpoint through a
    /// live world entity, never an arbitrary record.
    fn write_checkpoint(&mut self, save: SaveId, record: &EntityRecord) -> Result<i64, StoreError> {
        self.commit_record(save, record, None)
    }

    pub fn commit_replacement(
        &mut self,save:SaveId,owner:crate::application::OwnerId,
        before:(i32,i32,i32),target:(i32,i32,i32),prior:&[u8],body:&[u8],
    )->Result<(),StoreError> {
        let save=save_id_to_sql(save)?;
        let tx=self.conn.transaction().map_err(StoreError::Sql)?;
        Self::swap_characters(&tx,[(owner,prior,body)]).map_err(StoreError::Sql)?;
        let rows=tx.execute(
            "UPDATE entity_checkpoint SET x=?1,y=?2,z=?3,
                seq=(SELECT COALESCE(MAX(seq),0)+1 FROM entity_checkpoint)
             WHERE save_id=?4 AND kind=?5 AND x=?6 AND y=?7 AND z=?8
               AND EXISTS (SELECT 1 FROM stock_character_v1 WHERE owner=?9 AND save_id=?4)",
            params![target.0,target.1,target.2,save,kind_to_stable(EntityKind::Player),
                before.0,before.1,before.2,owner.0 as i64],
        ).map_err(StoreError::Sql)?;
        if rows!=1 {return Err(StoreError::MissingSaveBinding)}
        tx.commit().map_err(StoreError::Sql)
    }

    fn commit_record(
        &mut self,
        save: SaveId,
        record: &EntityRecord,
        starter: Option<(u8, &[u8])>,
    ) -> Result<i64, StoreError> {
        let save_sql = save_id_to_sql(save)?;
        let tx = self.conn.transaction().map_err(StoreError::Sql)?;
        let seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM entity_checkpoint",
                [],
                |r| r.get(0),
            )
            .map_err(StoreError::Sql)?;
        tx.execute(
            "INSERT INTO entity_checkpoint (save_id, kind, x, y, z, seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(save_id) DO UPDATE SET
            kind = excluded.kind,
            x = excluded.x,
            y = excluded.y,
            z = excluded.z,
            seq = excluded.seq",
            params![
                save_sql,
                kind_to_stable(record.kind),
                record.tile.0,
                record.tile.1,
                record.tile.2,
                seq
            ],
        )
        .map_err(StoreError::Sql)?;
        if let Some((owner, body)) = starter {
            tx.execute(
                "INSERT INTO stock_character_v1(owner, save_id, body) VALUES (?1, ?2, ?3)",
                params![owner, save_sql, body],
            )
            .map_err(StoreError::Sql)?;
        }

        tx.commit().map_err(StoreError::Sql)?;
        Ok(seq)
    }

    /// Restore one checkpointed entity into a fresh world.
    pub fn restore_entity(
        &self,
        world: &mut World,
        save: SaveId,
    ) -> Result<EntityHandle, StoreError> {
        let save_sql = save_id_to_sql(save)?;
        let row = self
            .conn
            .query_row(
                "SELECT kind, x, y, z FROM entity_checkpoint WHERE save_id = ?1",
                params![save_sql],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(StoreError::Sql)?;
        let (kind, x, y, z) = row.ok_or(StoreError::NotFound(save))?;
        let record = decode_row(save, kind, x, y, z)?;
        world
            .restore_entity(save, record)
            .map_err(StoreError::Restore)
    }
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = ?1",
        params![name],
        |r| r.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .map_err(StoreError::Sql)
}

fn decode_row(save: SaveId, kind: i64, x: i32, y: i32, z: i32) -> Result<EntityRecord, StoreError> {
    if save.0 == 0 {
        // A world never issues save ID zero; a stored zero is corrupt.
        return Err(StoreError::CorruptCheckpoint(save));
    }
    let kind = kind_from_stable(kind).ok_or(StoreError::CorruptCheckpoint(save))?;
    Ok(EntityRecord {
        kind,
        tile: (x, y, z),
    })
}

/// Explicit u64 -> SQLite signed INTEGER boundary. Refuses out-of-range
/// IDs and the never-issued zero; never truncates or wraps.
fn save_id_to_sql(save: SaveId) -> Result<i64, StoreError> {
    if save.0 > i64::MAX as u64 {
        return Err(StoreError::SaveIdOutOfRange(save));
    }
    let value = save.0 as i64;
    if value <= 0 {
        return Err(StoreError::CorruptCheckpoint(save));
    }
    Ok(value)
}

/// Journal and sync policy, applied before any transaction on every open.
///
/// Default: `journal_mode=WAL` + `synchronous=NORMAL`. Commits no longer wait
/// for a disk sync, which keeps SQLite off the 25 ms tick's critical path.
/// The database cannot be corrupted by a crash or power loss, but a power loss
/// (not a process crash) may drop the last few commits.
///
/// Set `ZRN_SQLITE_DURABILITY=full` to restore `synchronous=FULL` (every commit
/// synced). A file already in WAL mode stays in WAL mode; WAL + FULL is fully
/// durable.
fn apply_durability(conn: &Connection) -> rusqlite::Result<()> {
    let full = std::env::var("ZRN_SQLITE_DURABILITY")
        .is_ok_and(|v| v.eq_ignore_ascii_case("full"));
    if full {
        return conn.execute_batch("PRAGMA synchronous=FULL;");
    }
    let mode: String =
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        // e.g. an in-memory or read-only database; keep the strict setting.
        return conn.execute_batch("PRAGMA synchronous=FULL;");
    }
    conn.execute_batch("PRAGMA synchronous=NORMAL;")
}
