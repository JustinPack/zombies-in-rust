//! A binary object's revision is the number of changes from its baked state.
//! Prepared families materialize their original directories on first change.
//! Authenticated lot extensions only materialize changed sites.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision<const LIGHT: bool> {
    pub key: i32,
    pub revision: i64,
}
pub type DoorState = Revision<false>;
// d3 adds tile-and-orientation keys strictly after the d2 catalog.
pub const SITE_BASE: i32 = 1_200_000_000;
pub type LightState = Revision<true>;
impl DoorState {
    pub fn open(self) -> bool {
        self.revision % 2 == 1
    }
}
impl LightState {
    pub fn active(self, baked: bool) -> bool {
        baked ^ (self.revision % 2 == 1)
    }
}
fn invalid() -> StoreError {
    StoreError::Sql(rusqlite::Error::InvalidQuery)
}
impl<const LIGHT: bool> Revision<LIGHT> {
    const TABLE: &'static str = if LIGHT {
        "stock_light_v1"
    } else {
        "stock_door_v1"
    };
    const SUFFIX: &'static str = if LIGHT { "+l1" } else { "+d1" };

    // d1 has exactly two spawn doors. d2 keeps their keys and adds
    // independently addressed openings. Reading a d1 save is not a write.
    fn expanded(keys: &[i32]) -> bool {
        !LIGHT && keys.len() > 2 && keys.starts_with(&[24, 43])
    }
    fn prior_count(keys: &[i32], marker: &str) -> Result<usize, StoreError> {
        if LIGHT {
            return Ok(keys.len());
        }
        let old = keys.partition_point(|&k| k < SITE_BASE);
        if marker.contains("+d3") {
            if !Self::expanded(keys) || old < 3 || old == keys.len() {
                return Err(invalid());
            }
        } else if marker.contains("+d2") {
            if !Self::expanded(keys) || old < 3 {
                return Err(invalid());
            }
            return Ok(old);
        } else if marker.contains("+d1") && Self::expanded(keys) {
            return Ok(2);
        }
        Ok(keys.len())
    }
    // Positive keys retain the exact historical catalog and schema. A
    // sorted negative tail describes generated sites, keyed by location
    // rather than discovery order. Only changed lot objects allocate rows.
    fn split(keys: &[i32]) -> Result<(&[i32], &[i32]), StoreError> {
        let (prepared, lots) = keys.split_at(keys.partition_point(|k| *k >= 0));
        if prepared.iter().any(|k| *k < 0)
            || lots.iter().any(|k| *k >= 0)
            || !lots.windows(2).all(|w| w[0] < w[1])
        {
            return Err(invalid());
        }
        Ok((prepared, lots))
    }
    fn read(conn: &Connection, keys: &[i32]) -> Result<Vec<Self>, StoreError> {
        let (prepared, lots) = Self::split(keys)?;
        let mut result = Self::read_prepared(conn, prepared)?;
        if result.is_empty() && !prepared.is_empty() {
            return Ok(result);
        }
        result.extend(lots.iter().map(|&key| Self { key, revision: 0 }));
        if table_exists(conn, "stock_lot_revision_v1")? {
            let mut stmt = conn
                .prepare("SELECT id,revision FROM stock_lot_revision_v1 WHERE light=?1 ORDER BY id")
                .map_err(StoreError::Sql)?;
            let mut rows = stmt.query([LIGHT]).map_err(StoreError::Sql)?;
            while let Some(row) = rows.next().map_err(StoreError::Sql)? {
                let key = row.get(0).map_err(StoreError::Sql)?;
                let i = lots.binary_search(&key).map_err(|_| invalid())?;
                let target = &mut result[prepared.len() + i];
                let rev = row.get(1).map_err(StoreError::Sql)?;
                if rev <= 0 || target.revision != 0 {
                    return Err(invalid());
                }
                target.revision = rev;
            }
        }
        Ok(result)
    }
    fn read_prepared(conn: &Connection, keys: &[i32]) -> Result<Vec<Self>, StoreError> {
        let marker = stock::marker(conn).map_err(StoreError::Sql)?;
        let enabled = marker
            .as_deref()
            .is_some_and(|v| v.contains(if LIGHT { "+l1" } else { "+d" }));
        if enabled != table_exists(conn, Self::TABLE)? || !keys.windows(2).all(|w| w[0] < w[1]) {
            return Err(invalid());
        }
        if marker.is_none() {
            return Ok(Vec::new());
        }
        if !enabled {
            return Ok(keys.iter().map(|&key| Self { key, revision: 0 }).collect());
        }
        if keys.is_empty() {
            return Err(invalid());
        }
        let sql = format!("SELECT id,revision FROM {} ORDER BY id", Self::TABLE);
        let mut stmt = conn.prepare(&sql).map_err(StoreError::Sql)?;
        let mut rows = stmt.query([]).map_err(StoreError::Sql)?;
        let mut result = Vec::new();
        let stored = Self::prior_count(keys, marker.as_deref().unwrap())?;
        for &key in &keys[..stored] {
            let row = rows.next().map_err(StoreError::Sql)?.ok_or_else(invalid)?;
            let state = Self {
                key: row.get(0).map_err(StoreError::Sql)?,
                revision: row.get(1).map_err(StoreError::Sql)?,
            };
            if state.key != key || state.revision < 0 {
                return Err(invalid());
            }
            result.push(state);
        }
        if rows.next().map_err(StoreError::Sql)?.is_some() {
            return Err(invalid());
        }
        result.extend(keys[stored..].iter().map(|&key| Self { key, revision: 0 }));
        Ok(result)
    }
    fn commit(self, store: &mut CheckpointStore, keys: &[i32]) -> Result<Self, StoreError> {
        let next = Self {
            key: self.key,
            revision: self.revision.checked_add(1).ok_or_else(invalid)?,
        };
        let tx = store.conn.transaction().map_err(StoreError::Sql)?;
        let (keys, lots) = Self::split(keys)?;
        if self.key < 0 {
            if lots.binary_search(&self.key).is_err()
                || self.revision < 0
                || stock::marker(&tx).map_err(StoreError::Sql)?.is_none()
            {
                return Err(invalid());
            }
            tx.execute_batch("CREATE TABLE IF NOT EXISTS stock_lot_revision_v1(light INTEGER NOT NULL CHECK(light IN (0,1)),id INTEGER NOT NULL CHECK(id<0),revision INTEGER NOT NULL CHECK(revision>0),PRIMARY KEY(light,id)) STRICT;").map_err(StoreError::Sql)?;
            let changed=if self.revision==0{
                tx.execute("INSERT INTO stock_lot_revision_v1(light,id,revision) VALUES(?1,?2,1) ON CONFLICT DO NOTHING",params![LIGHT,self.key])
            }else{
                tx.execute("UPDATE stock_lot_revision_v1 SET revision=?1 WHERE light=?2 AND id=?3 AND revision=?4",params![next.revision,LIGHT,self.key,self.revision])
            }.map_err(StoreError::Sql)?;
            if changed != 1 {
                return Err(invalid());
            }

            tx.commit().map_err(StoreError::Sql)?;
            return Ok(next);
        }
        if !Self::read_prepared(&tx, keys)?.contains(&self) {
            return Err(invalid());
        }
        let table = Self::TABLE;
        let old = stock::marker(&tx)
            .map_err(StoreError::Sql)?
            .ok_or_else(invalid)?;
        let stored = Self::prior_count(keys, &old)?;
        let upgrade = stored < keys.len();
        let suffix = if Self::expanded(keys) {
            if keys.last().is_some_and(|k| *k >= SITE_BASE) {
                "+d3"
            } else {
                "+d2"
            }
        } else {
            Self::SUFFIX
        };
        if upgrade || !table_exists(&tx, table)? {
            let mut marker = old.clone();
            if upgrade {
                marker.replace_range(1..4, suffix);
            } else {
                marker.insert_str(if LIGHT { old.len() } else { 1 }, suffix);
            }
            let changed = tx
                .execute(
                    "UPDATE meta SET value=?1 WHERE key='stock_accounts' AND value=?2",
                    params![marker, old],
                )
                .map_err(StoreError::Sql)?;
            if changed != 1 {
                return Err(invalid());
            }
            if !upgrade {
                tx.execute_batch(&format!("CREATE TABLE {table}(id INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>=0)) STRICT;")).map_err(StoreError::Sql)?;
            }
            let mut insert = tx
                .prepare(&format!("INSERT INTO {table} VALUES(?1,0)"))
                .map_err(StoreError::Sql)?;
            for key in if upgrade { &keys[stored..] } else { keys } {
                insert.execute([key]).map_err(StoreError::Sql)?;
            }
        }
        let changed = tx
            .execute(
                &format!("UPDATE {table} SET revision=?1 WHERE id=?2 AND revision=?3"),
                params![next.revision, self.key, self.revision],
            )
            .map_err(StoreError::Sql)?;
        if changed != 1 {
            return Err(invalid());
        }

        tx.commit().map_err(StoreError::Sql)?;
        Ok(next)
    }
}
impl CheckpointStore {
    pub fn doors(&self, keys: &[i32]) -> Result<Vec<DoorState>, StoreError> {
        DoorState::read(&self.conn, keys)
    }
    pub fn lights(&self, keys: &[i32]) -> Result<Vec<LightState>, StoreError> {
        LightState::read(&self.conn, keys)
    }
    pub fn commit_door(
        &mut self,
        keys: &[i32],
        prior: DoorState,
    ) -> Result<DoorState, StoreError> {
        prior.commit(self, keys)
    }
    pub fn commit_light(
        &mut self,
        keys: &[i32],
        prior: LightState,
    ) -> Result<LightState, StoreError> {
        prior.commit(self, keys)
    }
}
