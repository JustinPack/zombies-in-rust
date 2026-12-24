//! One durable location per imported item. An owner means carried; otherwise
//! `container` is the item's current world location. While carried we retain
//! the last world container, never a second copy of the item.
use super::*;
use crate::application::OwnerId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub id: i32,
    pub owner: Option<OwnerId>,
    pub container: u16,
    pub revision: i64,
}

/// None denotes the bound player's inventory. No client supplies an owner.
#[derive(Clone, Copy)]
pub struct Transfer {
    pub index: usize,
    pub from: Option<u16>,
    pub to: Option<u16>,
}
impl Transfer {
    pub fn project(self, owner: OwnerId, old: Location) -> Option<Location> {
        if self.from == self.to || old.owner != self.from.is_none().then_some(owner)
            || self.from.is_some_and(|key| key != old.container)
        {
            return None;
        }
        let direct = self.from.is_some() && self.to.is_some();
        Some(Location {
            owner: self.to.is_none().then_some(owner),
            container: self.to.unwrap_or(old.container),
            revision: old.revision.checked_add(if direct { 2 } else { 1 })?,
            ..old
        })
    }
}

fn invalid() -> StoreError {
    StoreError::Sql(rusqlite::Error::InvalidQuery)
}
fn version(conn: &Connection) -> rusqlite::Result<Option<String>> {
    Ok(stock::marker(conn)?.map(|s| s[..1].to_owned()))
}

impl CheckpointStore {
    // Ordered by item ID. Version 3 had only the original dresser (key 0).
    // Validate every prior row before synthesizing untouched new items.
    pub fn item_locations(
        &self,
        origins: &[(i32, u16)],
    ) -> Result<Vec<Location>, StoreError> {
        let exists = table_exists(&self.conn, "stock_item_v1")?;
        let touched = table_exists(&self.conn, "stock_looted_v1")?;
        let marker = version(&self.conn).map_err(StoreError::Sql)?;
        if (marker.as_deref() == Some("5")) != table_exists(&self.conn, "stock_hand_v1")? {
            return Err(invalid());
        }
        let legacy = match (marker.as_deref(), exists, touched) {
            (None, false, false) => return Ok(Vec::new()),
            (Some("2"), false, false) => {
                return Ok(origins
                    .iter()
                    .map(|&(id, container)| Location {
                        id,
                        container,
                        owner: None,
                        revision: 0,
                    })
                    .collect());
            }
            (Some("3"), true, false) if origins.iter().any(|&(_, c)| c == 0) => true,
            (Some("4" | "5"), true, true) if !origins.is_empty() => false,
            _ => return Err(invalid()),
        };
        let sql = if legacy {
            "SELECT item,owner,revision,0 FROM stock_item_v1 ORDER BY item"
        } else {
            "SELECT item,owner,revision,container FROM stock_item_v1 ORDER BY item"
        };
        let mut stmt = self.conn.prepare(sql).map_err(StoreError::Sql)?;
        let mut rows = stmt.query([]).map_err(StoreError::Sql)?;
        let mut result = Vec::new();
        for &(id, home) in origins {
            if legacy && home != 0 {
                result.push(Location {
                    id,
                    container: home,
                    owner: None,
                    revision: 0,
                });
                continue;
            }
            let row = rows.next().map_err(StoreError::Sql)?.ok_or_else(invalid)?;
            let item = Location {
                id: row.get(0).map_err(StoreError::Sql)?,
                owner: row
                    .get::<_, Option<u8>>(1)
                    .map_err(StoreError::Sql)?
                    .map(|n| OwnerId(n.into())),
                revision: row.get(2).map_err(StoreError::Sql)?,
                container: row.get(3).map_err(StoreError::Sql)?,
            };
            if item.id != id
                || item.revision < 0
                || (item.revision % 2 != 0) != item.owner.is_some()
                || (item.revision < 2 && item.container != home)
            {
                return Err(invalid());
            }
            result.push(item);
        }
        if rows.next().map_err(StoreError::Sql)?.is_some() {
            return Err(invalid());
        }
        Ok(result)
    }
    pub fn looted_containers(&self) -> Result<Vec<u16>, StoreError> {
        let sql = match version(&self.conn).map_err(StoreError::Sql)?.as_deref() {
            Some("3") => "SELECT 0 WHERE EXISTS(SELECT 1 FROM stock_item_v1 WHERE revision>0)",
            Some("4" | "5") => "SELECT container FROM stock_looted_v1 ORDER BY container",
            _ => return Ok(Vec::new()),
        };
        let mut stmt = self.conn.prepare(sql).map_err(StoreError::Sql)?;
        stmt.query_map([], |row| row.get(0))
            .map_err(StoreError::Sql)?
            .collect::<rusqlite::Result<_>>()
            .map_err(StoreError::Sql)
    }

    pub fn held_items(&self) -> Result<Vec<(OwnerId, u8, i32)>, StoreError> {
        if version(&self.conn).map_err(StoreError::Sql)?.as_deref() != Some("5") {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .conn
            .prepare("SELECT owner,hand,item FROM stock_hand_v1 ORDER BY owner,hand LIMIT 129")
            .map_err(StoreError::Sql)?;
        stmt.query_map([], |r| {
            Ok((OwnerId(u64::from(r.get::<_, u8>(0)?)), r.get(1)?, r.get(2)?))
        })
        .map_err(StoreError::Sql)?
        .collect::<rusqlite::Result<_>>()
        .map_err(StoreError::Sql)
    }
    pub fn equip(
        &mut self,
        owner: OwnerId,
        save: SaveId,
        catalog: &[Location],
        hands: [Option<i32>; 2],
    ) -> Result<(), StoreError> {
        let principal = u8::try_from(owner.0).map_err(|_| invalid())?;
        let save = save_id_to_sql(save)?;
        let tx = self.conn.transaction().map_err(StoreError::Sql)?;
        Self::materialize(&tx, catalog)?;
        if version(&tx).map_err(StoreError::Sql)?.as_deref() == Some("4") {
            tx.execute_batch(
                "CREATE TABLE stock_hand_v1(
        owner INTEGER NOT NULL REFERENCES stock_character_v1(owner),
        hand INTEGER NOT NULL CHECK(hand IN (0,1)),
        item INTEGER NOT NULL REFERENCES stock_item_v1(item),
        PRIMARY KEY(owner,hand)) STRICT;
        UPDATE meta SET value='5'||substr(value,2) WHERE key='stock_accounts';",
            )
            .map_err(StoreError::Sql)?;
        }
        if !tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM stock_character_v1 WHERE owner=?1 AND save_id=?2)",
                params![principal, save],
                |r| r.get::<_, bool>(0),
            )
            .map_err(StoreError::Sql)?
        {
            return Err(invalid());
        }
        tx.execute("DELETE FROM stock_hand_v1 WHERE owner=?1", [principal])
            .map_err(StoreError::Sql)?;
        for (hand, item) in hands.into_iter().enumerate() {
            let Some(item) = item else { continue };
            let location = catalog
                .iter()
                .find(|l| l.id == item && l.owner == Some(owner))
                .ok_or_else(invalid)?;
            let count = tx
                .execute(
                    "INSERT INTO stock_hand_v1(owner,hand,item)
        SELECT owner,?1,item FROM stock_item_v1 WHERE owner=?2 AND item=?3 AND revision=?4",
                    params![hand as u8, principal, item, location.revision],
                )
                .map_err(StoreError::Sql)?;
            if count != 1 {
                return Err(invalid());
            }
        }
        tx.commit().map_err(StoreError::Sql)
    }

    /// Both sides of an exchange share one transaction. Carried items have
    /// odd revisions; advance by two without creating an intermediate world
    /// copy. A stale row or changed hand binding rolls back the entire deal.
    pub fn exchange_items(
        &mut self,
        players: [(OwnerId, SaveId); 2],
        catalog: &[Location],
        items: &[Location],
    ) -> Result<(), StoreError> {
        let [(a, sa), (b, sb)] = players;
        if a == b || sa == sb || items.is_empty() || items.len() > 40 {
            return Err(invalid());
        }
        let tx = self.conn.transaction().map_err(StoreError::Sql)?;
        Self::materialize(&tx, catalog)?;
        let principal = |owner: OwnerId| u8::try_from(owner.0).map_err(|_| invalid());
        for (owner, save) in players {
            let ok = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM stock_character_v1 WHERE owner=?1 AND save_id=?2)",
                    params![principal(owner)?, save_id_to_sql(save)?],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(StoreError::Sql)?;
            if !ok {
                return Err(invalid());
            }
        }
        let hands = match version(&tx).map_err(StoreError::Sql)?.as_deref() {
            Some("5") => true,
            Some("4") => false,
            _ => return Err(invalid()),
        };
        let mut seen = std::collections::HashSet::new();
        for old in items {
            let owner = old.owner.ok_or_else(invalid)?;
            let to = if owner == a {
                b
            } else if owner == b {
                a
            } else {
                return Err(invalid());
            };
            if !seen.insert(old.id)
                || old.revision.checked_add(2).is_none()
                || (hands
                    && tx
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM stock_hand_v1 WHERE item=?1)",
                            [old.id],
                            |r| r.get::<_, bool>(0),
                        )
                        .map_err(StoreError::Sql)?)
            {
                return Err(invalid());
            }
            let count = tx
                .execute(
                    "UPDATE stock_item_v1 SET owner=?1, revision=revision+2
         WHERE item=?2 AND owner=?3 AND revision=?4 AND container=?5",
                    params![
                        principal(to)?,
                        old.id,
                        principal(owner)?,
                        old.revision,
                        old.container
                    ],
                )
                .map_err(StoreError::Sql)?;
            if count != 1 {
                return Err(invalid());
            }
        }

        tx.commit().map_err(StoreError::Sql)
    }

    /// Initial materialization or catalog expansion, compare-and-swap and
    /// looted flag are one transaction. Opening a host never upgrades it.
    pub fn transfer_item(
        &mut self,
        owner: OwnerId,
        save: SaveId,
        catalog: &[Location],
        index: usize,
        container: u16,
    ) -> Result<Location, StoreError> {
        let old = catalog.get(index).ok_or_else(invalid)?;
        let action = Transfer {
            index,
            from: old.owner.is_none().then_some(container),
            to: old.owner.is_some().then_some(container),
        };
        Ok(self.transfer_items(owner, save, catalog, &[action])?[0])
    }
    pub fn transfer_items(
        &mut self,
        owner: OwnerId,
        save: SaveId,
        catalog: &[Location],
        actions: &[Transfer],
    ) -> Result<Vec<Location>, StoreError> {
        if actions.is_empty() || actions.len() > catalog.len() {
            return Err(invalid());
        }
        let principal = u8::try_from(owner.0).map_err(|_| invalid())?;
        let save = save_id_to_sql(save)?;
        let tx = self.conn.transaction().map_err(StoreError::Sql)?;
        Self::materialize(&tx, catalog)?;
        let hands = version(&tx).map_err(StoreError::Sql)?.as_deref() == Some("5");
        let mut new = Vec::with_capacity(actions.len());
        let mut ids = std::collections::HashSet::new();
        let mut touched = std::collections::BTreeSet::new();
        for &action in actions {
            let old = *catalog.get(action.index).ok_or_else(invalid)?;
            let next = action.project(owner, old).ok_or_else(invalid)?;
            if !ids.insert(old.id) {
                return Err(invalid());
            }
            if hands {
                tx.execute("DELETE FROM stock_hand_v1 WHERE item=?1", [old.id])
                    .map_err(StoreError::Sql)?;
            }
            let changed = tx.execute(
                "UPDATE stock_item_v1 SET owner=?1,revision=?2,container=?3
         WHERE item=?4 AND owner IS ?5 AND revision=?6 AND container=?7 AND EXISTS(
            SELECT 1 FROM stock_character_v1 WHERE owner=?8 AND save_id=?9)",
                params![next.owner.map(|_| principal), next.revision, next.container,
                        old.id, old.owner.map(|_| principal), old.revision, old.container,
                        principal, save],
            ).map_err(StoreError::Sql)?;
            if changed != 1 {
                return Err(invalid());
            }
            touched.extend(action.from);
            touched.extend(action.to);
            new.push(next);
        }
        for container in touched {
            tx.execute(
                "INSERT INTO stock_looted_v1 VALUES(?1) ON CONFLICT DO NOTHING",
                [container],
            ).map_err(StoreError::Sql)?;
        }

        tx.commit().map_err(StoreError::Sql)?;
        Ok(new)
    }
    fn materialize(tx: &rusqlite::Transaction<'_>, catalog: &[Location]) -> Result<(), StoreError> {
        let marker = version(tx).map_err(StoreError::Sql)?;
        match marker.as_deref() {
            Some("2" | "3") => {
                let legacy = marker.as_deref() == Some("3");
                if !legacy {
                    tx.execute_batch("CREATE TABLE stock_item_v1 (
                item INTEGER PRIMARY KEY CHECK(item>0),
                owner INTEGER REFERENCES stock_character_v1(owner),
                revision INTEGER NOT NULL CHECK(revision>=0 AND revision%2=(owner IS NOT NULL))
            ) STRICT;").map_err(StoreError::Sql)?;
                }
                tx.execute_batch("ALTER TABLE stock_item_v1 ADD COLUMN container INTEGER NOT NULL DEFAULT 0 CHECK(container BETWEEN 0 AND 65535);
            CREATE TABLE stock_looted_v1(container INTEGER PRIMARY KEY CHECK(container BETWEEN 0 AND 65535)) STRICT;
            INSERT INTO stock_looted_v1 SELECT 0 WHERE EXISTS(SELECT 1 FROM stock_item_v1 WHERE revision>0);
            UPDATE meta SET value='4'||substr(value,2) WHERE key='stock_accounts';").map_err(StoreError::Sql)?;
                for item in catalog {
                    if legacy && item.container == 0 {
                        continue;
                    }
                    if item.owner.is_some() || item.revision != 0 {
                        return Err(invalid());
                    }
                    tx.execute("INSERT INTO stock_item_v1(item,owner,revision,container) VALUES(?1,NULL,0,?2)",params![item.id,item.container]).map_err(StoreError::Sql)?;
                }
            }
            Some("4" | "5") => (),
            _ => return Err(invalid()),
        }
        Ok(())
    }
}
