//! Closed enrollment. Only an explicit offline add may widen a legacy
//! single-owner database. Neither a login nor a restore can assign a save.
use super::*;
use crate::application::OwnerId;
use ring::pbkdf2::{self, PBKDF2_HMAC_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use std::io;
use std::num::NonZeroU32;

const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
const MAX_ACCOUNTS: usize = 64;
const SCHEMA: &str = "CREATE TABLE stock_account_v1 (
    owner INTEGER PRIMARY KEY CHECK(owner BETWEEN 1 AND 64), name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
    salt BLOB NOT NULL CHECK(length(salt)=16), verifier BLOB NOT NULL CHECK(length(verifier)=32),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
) STRICT;
CREATE TABLE stock_character_v1 (
    owner INTEGER PRIMARY KEY REFERENCES stock_account_v1(owner),
    save_id INTEGER NOT NULL UNIQUE REFERENCES entity_checkpoint(save_id),
    body BLOB NOT NULL CHECK(length(body) BETWEEN 128 AND 65536)
) STRICT;
INSERT INTO meta(key,value) VALUES ('stock_accounts','2');";

// Canonical order keeps object extensions independent of inventory upgrades.
pub(super) fn marker(conn: &Connection) -> rusqlite::Result<Option<String>> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key='stock_accounts'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(v) = value.as_deref() {
        let (base, suffix) = v.split_at_checked(1).ok_or(rusqlite::Error::InvalidQuery)?;
        if !matches!(base, "2" | "3" | "4" | "5")
            || !matches!(
                suffix,
                "" | "+d1" | "+d2" | "+d3" | "+l1" | "+d1+l1" | "+d2+l1" | "+d3+l1"
            )
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
    }
    Ok(value)
}

pub struct Account {
    pub owner: OwnerId,
    pub name: String,
    pub enabled: bool,
    salt: [u8; 16],
    verifier: [u8; 32],
}
fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
impl Account {
    pub fn same_enrollment(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.name == other.name
            && self.enabled == other.enabled
            && self.salt == other.salt
            && self.verifier == other.verifier
    }
    pub fn verify(&self, name: &str, secret: &[u8]) -> bool {
        pbkdf2::verify(
            PBKDF2_HMAC_SHA256,
            ROUNDS,
            &self.salt,
            secret,
            &self.verifier,
        )
        .is_ok()
            && self.enabled
            && name.eq_ignore_ascii_case(&self.name)
    }
    fn new(owner: OwnerId, name: &str, secret: &[u8]) -> io::Result<Self> {
        if !valid_name(name)
            || secret.len() != 60
            || !secret.starts_with(b"$2")
            || !secret.iter().all(u8::is_ascii_graphic)
        {
            return Err(io::Error::other("invalid account or stock wire credential"));
        }
        let mut salt = [0; 16];
        SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| io::Error::other("entropy unavailable"))?;
        let mut verifier = [0; 32];
        pbkdf2::derive(PBKDF2_HMAC_SHA256, ROUNDS, &salt, secret, &mut verifier);
        Ok(Self {
            owner,
            name: name.to_owned(),
            enabled: true,
            salt,
            verifier,
        })
    }
    fn insert(&self, tx: &Connection, fingerprint: &[u8; 32]) -> rusqlite::Result<()> {
        tx.execute(
            "INSERT INTO stock_account_v1 VALUES(?1,?2,?3,?4,?5,1)",
            params![
                u8::try_from(self.owner.0).map_err(|_| rusqlite::Error::InvalidQuery)?,
                self.name,
                fingerprint,
                self.salt,
                self.verifier
            ],
        )?;
        Ok(())
    }
}

/// Offline operators can change access but never reassign an owner, swap
/// save IDs, rebind a pack, or enroll an unknown name as a side effect.
pub enum Change<'a> {
    Enabled(bool),
    Credential(&'a [u8]),
}

pub fn manage(
    path: &Path,
    fingerprint: &[u8; 32],
    name: &str,
    change: Change<'_>,
) -> io::Result<()> {
    let mut store = CheckpointStore::open(path)
        .map_err(|e| io::Error::other(format!("checkpoint: {e:?}")))?;
    store.claim_host().map_err(io::Error::other)?;
    let users = store.accounts(fingerprint).map_err(io::Error::other)?;
    let account = users.iter().find(|a| a.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown enrolled account"))?;
    let owner = account.owner.0 as u8;
    let tx = store.conn.transaction().map_err(io::Error::other)?;
    let changed = match change {
        Change::Enabled(enabled) => tx.execute(
            "UPDATE stock_account_v1 SET enabled=?1
     WHERE owner=?2 AND fingerprint=?3 AND enabled=?4 AND name=?5",
            params![enabled, owner, fingerprint, account.enabled, account.name],
        ),
        Change::Credential(secret) => {
            let fresh = Account::new(account.owner, &account.name, secret)?;
            tx.execute(
                "UPDATE stock_account_v1 SET salt=?1, verifier=?2
         WHERE owner=?3 AND fingerprint=?4 AND salt=?5 AND verifier=?6",
                params![fresh.salt, fresh.verifier, owner, fingerprint, account.salt, account.verifier],
            )
        }
    }.map_err(io::Error::other)?;
    if changed != 1 {
        return Err(io::Error::other("stale account update"));
    }
    tx.commit().map_err(io::Error::other)
}

pub fn create(
    path: &Path,
    fingerprint: &[u8; 32],
    name: &str,
    secret: &[u8],
) -> io::Result<()> {
    let account = Account::new(OwnerId(1), name, secret)?;
    CheckpointStore::create_with(path, |tx| {
        tx.execute_batch(SCHEMA)?;
        account.insert(tx, fingerprint)
    })
    .map_err(|e| io::Error::other(format!("cannot initialize account database: {e:?}")))?;
    Ok(())
}

/// Re-bind every account to a new pack identity (e.g. after enabling
/// stock-items). Characters, doors and inventory bind by owner, not by
/// fingerprint, so only the account rows change.
pub fn rebind(path: &Path, fingerprint: &[u8; 32]) -> io::Result<()> {
    let mut store =
        CheckpointStore::open(path).map_err(|e| io::Error::other(format!("checkpoint: {e:?}")))?;
    store.claim_host().map_err(io::Error::other)?;
    let tx = store.conn.transaction().map_err(io::Error::other)?;
    let changed = tx
        .execute(
            "UPDATE stock_account_v1 SET fingerprint=?1",
            rusqlite::params![fingerprint],
        )
        .map_err(io::Error::other)?;
    if changed == 0 {
        return Err(io::Error::other("no accounts to rebind"));
    }
    tx.commit().map_err(io::Error::other)?;
    Ok(())
}

pub fn add(
    path: &Path,
    fingerprint: &[u8; 32],
    name: &str,
    secret: &[u8],
) -> io::Result<()> {
    let mut store =
        CheckpointStore::open(path).map_err(|e| io::Error::other(format!("checkpoint: {e:?}")))?;
    store.claim_host().map_err(io::Error::other)?;
    let existing = store.accounts(fingerprint).map_err(io::Error::other)?;
    if existing.len() >= MAX_ACCOUNTS || existing.iter().any(|a| a.name.eq_ignore_ascii_case(name))
    {
        return Err(io::Error::other("duplicate account or account limit"));
    }
    let account = Account::new(OwnerId(existing.len() as u64 + 1), name, secret)?;
    let tx = store.conn.transaction().map_err(io::Error::other)?;
    if existing.len() == 1
        && !tx
            .prepare("SELECT 1 FROM meta WHERE key='stock_accounts'")
            .map_err(io::Error::other)?
            .exists([])
            .map_err(io::Error::other)?
    {
        tx.execute_batch(
            "ALTER TABLE stock_character_v1 RENAME TO old_characters;
    ALTER TABLE stock_account_v1 RENAME TO old_accounts;",
        )
        .map_err(io::Error::other)?;
        tx.execute_batch(SCHEMA).map_err(io::Error::other)?;
        tx.execute_batch(
            "INSERT INTO stock_account_v1 SELECT * FROM old_accounts;
    INSERT INTO stock_character_v1 SELECT * FROM old_characters;
    DROP TABLE old_characters; DROP TABLE old_accounts;",
        )
        .map_err(io::Error::other)?;
    }
    account.insert(&tx, fingerprint).map_err(io::Error::other)?;
    tx.commit().map_err(io::Error::other)
}

/// Active profiles are produced by the server from an admitted character.
/// Keep the durable binding alongside the exact input and output images.
pub struct ActiveCharacter<'a> {
    pub owner: OwnerId,
    pub save: SaveId,
    pub prior: &'a [u8],
    pub next: &'a [u8],
}
pub struct ClockCommit<'a> {
    pub prior: Option<u64>,
    pub now: u64,
    pub weather_before: Option<&'a str>,
    pub weather: &'a str,
}

impl CheckpointStore {
    pub fn weather_record(&self) -> rusqlite::Result<Option<String>> {
        use rusqlite::OptionalExtension;
        // Reject an oversized value before allocating a host String.
        // Only a genuinely absent row is a legacy clock-only store.
        self.conn.query_row(
            "SELECT CASE WHEN length(CAST(value AS BLOB)) BETWEEN 1 AND 1024
             THEN value END FROM meta WHERE key='stock_climate_v1'",
            [],
            |r| r.get::<_, String>(0),
        ).optional()
    }
    pub fn active_ms(&self) -> rusqlite::Result<Option<u64>> {
        let v: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key='stock_active_ms_v1'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        v.map(|value| {
            value
                .parse::<u64>()
                .ok()
                .filter(|n| n.to_string() == value)
                .ok_or(rusqlite::Error::InvalidQuery)
        })
        .transpose()
    }
    /// Independent monotonic simulation-time checkpoint. A stale host must
    /// never replace a later value or silently recreate a deleted row.
    pub fn save_active_ms(&self, change: ClockCommit<'_>) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::swap_active_ms(&tx, change)?;
        tx.commit()
    }
    fn swap_active_ms(conn: &Connection, change: ClockCommit<'_>) -> rusqlite::Result<()> {
        let ClockCommit { prior, now, weather_before, weather } = change;
        // An operator can change the forecast while the clock is paused.
        // Both old values still participate in the same transaction.
        if prior.is_some_and(|v| v>now || (v==now && weather_before==Some(weather))) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let changed = match prior {
            None => conn.execute(
                "INSERT INTO meta(key,value) VALUES('stock_active_ms_v1',?1)",
                [now.to_string()],
            )?,
            Some(old) => conn.execute(
                "UPDATE meta SET value=?1 WHERE key='stock_active_ms_v1' AND value=?2",
                [now.to_string(), old.to_string()],
            )?,
        };
        if changed != 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let updated = match weather_before {
            None => conn.execute(
                "INSERT INTO meta(key,value) VALUES('stock_climate_v1',?1)", [weather],
            )?,
            Some(old) => conn.execute(
                "UPDATE meta SET value=?1 WHERE key='stock_climate_v1' AND value=?2",
                [weather, old],
            )?,
        };
        if updated != 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    }
    pub fn claim_host(&self) -> rusqlite::Result<()> {
        self.conn.busy_timeout(std::time::Duration::ZERO)?;
        self.conn
            .execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")
    }
    pub fn accounts(&self, fingerprint: &[u8; 32]) -> rusqlite::Result<Vec<Account>> {
        let mut stmt = self.conn.prepare("SELECT owner,name,salt,verifier,enabled,fingerprint FROM stock_account_v1 ORDER BY owner LIMIT 65")?;
        let mut rows = stmt.query([])?;
        let mut accounts = Vec::<Account>::new();
        while let Some(r) = rows.next()? {
            let name: String = r.get(1)?;
            let owner = OwnerId(r.get::<_, u8>(0)?.into());
            if owner.0 != accounts.len() as u64 + 1
                || accounts.len() >= MAX_ACCOUNTS
                || !valid_name(&name)
                || accounts.iter().any(|a| a.name.eq_ignore_ascii_case(&name))
                || r.get::<_, [u8; 32]>(5)? != *fingerprint
            {
                return Err(rusqlite::Error::InvalidQuery);
            }
            accounts.push(Account {
                owner,
                name,
                salt: r.get(2)?,
                verifier: r.get(3)?,
                enabled: match r.get::<_, i64>(4)? {
                    0 => false,
                    1 => true,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                },
            });
        }
        let valid_version = marker(&self.conn)?.is_some() || accounts.len() == 1;
        let unclaimed = "SELECT 1 FROM entity_checkpoint e LEFT JOIN stock_character_v1 c
                 ON e.save_id=c.save_id WHERE c.owner IS NULL";
        if accounts.is_empty()
            || !valid_version
            || self.conn.prepare("PRAGMA foreign_key_check")?.exists([])?
            || self.conn.prepare(unclaimed)?.exists([])?
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(accounts)
    }
    pub fn character(&self, owner: OwnerId) -> rusqlite::Result<Option<(SaveId, Vec<u8>)>> {
        self.conn
            .query_row(
                "SELECT save_id, body FROM stock_character_v1 WHERE owner=?1",
                [u8::try_from(owner.0).map_err(|_| rusqlite::Error::InvalidQuery)?],
                |r| {
                    let id: i64 = r.get(0)?;
                    let body: Vec<u8> = r.get(1)?;
                    if id <= 0 || !(128..=65536).contains(&body.len()) {
                        return Err(rusqlite::Error::InvalidQuery);
                    }
                    Ok((SaveId(id as u64), body))
                },
            )
            .optional()
    }
    /// Swap only the base character images used to derive these updates.
    /// A stale owner or body aborts the whole simulation batch.
    pub fn update_characters<'a>(
        &self,
        updates: impl IntoIterator<Item = (OwnerId, &'a [u8], &'a [u8])>,
    ) -> rusqlite::Result<()> {
        self.checkpoint_characters(updates, None)
    }
    /// Survival and active time share the same rollback boundary. The
    /// caller publishes neither the new layouts nor the clock CAS token
    /// until this transaction succeeds.
    pub fn checkpoint_characters<'a>(
        &self,
        updates: impl IntoIterator<Item = (OwnerId, &'a [u8], &'a [u8])>,
        clock: Option<ClockCommit<'_>>,
    ) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::swap_characters(&tx, updates)?;
        if let Some(change) = clock {
            Self::swap_active_ms(&tx, change)?;
        }
        tx.commit()
    }
    pub fn checkpoint_active_characters<'a>(
        &self,
        updates: impl IntoIterator<Item = ActiveCharacter<'a>>,
        clock: Option<ClockCommit<'_>>,
    ) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let mut seen = [false; 256];
        {
            let mut swap = tx.prepare_cached(
                "UPDATE stock_character_v1 SET body=?4 WHERE owner=?1 AND save_id=?2 AND body=?3",
            )?;
            for ActiveCharacter { owner, save, prior, next } in updates {
                let id = u8::try_from(owner.0).map_err(|_| rusqlite::Error::InvalidQuery)?;
                let key = i64::try_from(save.0).map_err(|_| rusqlite::Error::InvalidQuery)?;
                if key <= 0 || std::mem::replace(&mut seen[usize::from(id)], true)
                    || !(128..=65_536).contains(&prior.len())
                    || !(128..=65_536).contains(&next.len())
                    || swap.execute(rusqlite::params![id, key, prior, next])? != 1
                {
                    return Err(rusqlite::Error::InvalidQuery);
                }
            }
        }
        if let Some(change) = clock {
            Self::swap_active_ms(&tx, change)?;
        }
        tx.commit()
    }
    pub(super) fn swap_characters<'a>(
        tx: &Connection,
        updates: impl IntoIterator<Item = (OwnerId, &'a [u8], &'a [u8])>,
    ) -> rusqlite::Result<()> {
        {
            let mut swap = tx.prepare_cached(
                "UPDATE stock_character_v1 SET body=?3 WHERE owner=?1 AND body=?2",
            )?;
            for (owner, prior, next) in updates {
                let id = u8::try_from(owner.0).map_err(|_| rusqlite::Error::InvalidQuery)?;
                if !(128..=65536).contains(&next.len())
                    || swap.execute(rusqlite::params![id, prior, next])? != 1
                {
                    return Err(rusqlite::Error::InvalidQuery);
                }
            }
        }
        Ok(())
    }
    pub fn first_entry(
        &mut self,
        world: &World,
        entity: EntityHandle,
        owner: OwnerId,
        body: &[u8],
    ) -> Result<i64, StoreError> {
        let record = world.resolve(entity).ok_or(StoreError::EntityNotLive)?;
        let save = world
            .save_id_of(entity)
            .map_err(|_| StoreError::MissingSaveBinding)?;
        self.commit_record(
            save,
            record,
            Some((
                u8::try_from(owner.0)
                    .map_err(|_| StoreError::Sql(rusqlite::Error::InvalidQuery))?,
                body,
            )),
        )
    }
}
