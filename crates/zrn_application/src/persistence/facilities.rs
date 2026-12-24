//! Sparse durable controls. The directory belongs to the verified world;
//! a stored value cannot introduce a new site, owner or lock code.
use super::*;
mod rows;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Control(pub i32, pub i32, pub i32);
#[derive(Default)]
pub struct Controls {
    values: BTreeMap<Control, (i64, i64)>,
    held_by: BTreeMap<i32, BTreeSet<Control>>,
    manifest: Option<rows::Manifest>,
}
impl Controls {
    pub fn load(store: &CheckpointStore) -> io::Result<Self> {
        let mut controls = Self::default();
        let mut query = store
            .conn
            .prepare(
                "SELECT CASE WHEN length(CAST(value AS BLOB))<=1048576 THEN value END
        FROM meta WHERE key='stock_controls_v1'",
            )
            .map_err(io::Error::other)?;
        let bytes: Option<String> = query
            .query_row([], |r| r.get(0))
            .optional()
            .map_err(io::Error::other)?;
        drop(query);
        let table: bool = store
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='stock_controls_v2')",
                [],
                |row| row.get(0),
            )
            .map_err(io::Error::other)?;
        if table != bytes.as_deref().is_some_and(|s| s.starts_with("rows2:")) {
            return Err(io::Error::other("control schema and manifest disagree"));
        }
        if table {
            controls.load_rows(store, bytes.as_deref().unwrap())?;
        } else if let Some(bytes) = bytes {
            if bytes.len() > 1 << 20 {
                return Err(io::Error::other("oversized controls"));
            }
            for line in bytes.lines() {
                let mut fields = line.split(':');
                let bad = || io::Error::other("invalid control checkpoint");
                let mut next = || fields.next().ok_or_else(bad);
                let k = Control(
                    next()?.parse().map_err(|_| bad())?,
                    next()?.parse().map_err(|_| bad())?,
                    next()?.parse().map_err(|_| bad())?,
                );
                let value = next()?.parse().map_err(|_| bad())?;
                let rev = next()?.parse().map_err(|_| bad())?;
                if rev <= 0 || controls.values.insert(k, (value, rev)).is_some() {
                    return Err(bad());
                }
            }
            if bytes.is_empty() || controls.encode() != bytes {
                return Err(io::Error::other("noncanonical control checkpoint"));
            }
        }
        for (&k, &(v, _)) in &controls.values {
            if let Some(owner) = material_owner(k, v) {
                controls.held_by.entry(owner).or_default().insert(k);
            }
        }
        Ok(controls)
    }
    fn encode(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        for (Control(kind, id, owner), (value, rev)) in &self.values {
            writeln!(out, "{kind}:{id}:{owner}:{value}:{rev}").unwrap();
        }
        out
    }
    pub fn entries(&self) -> impl Iterator<Item = (Control, i64)> + '_ {
        self.values.iter().map(|(k, (v, _))| (*k, *v))
    }
    pub fn carried(&self, owner: i32) -> impl Iterator<Item = Control> + '_ {
        self.held_by.get(&owner).into_iter().flatten().copied()
    }
    pub fn visited(&self, owner: i32) -> impl Iterator<Item = (i32, u64)> + '_ {
        self.values
            .range(Control(116, owner, i32::MIN)..=Control(116, owner, i32::MAX))
            .map(|(key, (value, _))| (key.2, *value as u64))
    }
    pub fn last_creation(&self) -> Option<i32> {
        self.values
            .range(Control(25, i32::MIN, i32::MIN)..=Control(25, i32::MAX, i32::MAX))
            .next_back()
            .map(|(k, _)| k.1)
    }
    pub fn revision(&self, key: Control) -> i64 {
        self.values.get(&key).map_or(0, |entry| entry.1)
    }
    pub fn get(&self, key: Control) -> Option<i64> {
        self.values.get(&key).map(|v| v.0)
    }
    pub fn set(&mut self, store: &CheckpointStore, key: Control, value: i64) -> io::Result<()> {
        self.set_many(store, &[(key, value)])
    }
    /// One compare-and-swap for both ends of a transfer. No intermediate
    /// state is visible, even if the second revision cannot advance.
    pub fn set_many(
        &mut self,
        store: &CheckpointStore,
        changes: &[(Control, i64)],
    ) -> io::Result<()> {
        if !self.try_set_many(store, changes)? {
            return Err(io::Error::other("control checkpoint full"));
        }
        Ok(())
    }
    /// Reject capacity pressure before issuing SQL. Stale images and actual
    /// storage faults are not ordinary player rejections and must propagate.
    pub fn try_set_many(
        &mut self,
        store: &CheckpointStore,
        changes: &[(Control, i64)],
    ) -> io::Result<bool> {
        self.try_set_with_character(store, changes, None)
    }
    /// Consumption cannot leave an item intact after granting its effects,
    /// or discard it on a stale character write. Small checkpoints can stay
    /// on the canonical single-row format.
    pub fn try_set_with_character(
        &mut self,
        store: &CheckpointStore,
        changes: &[(Control, i64)],
        character: Option<(crate::application::OwnerId, &[u8], &[u8])>,
    ) -> io::Result<bool> {
        self.try_set_with_characters(store, changes, character)
    }
    // A consenting patient's change and the attending player's experience
    // can depend on a single supply. Keep all three CAS writes in one tx.
    pub fn try_set_with_characters<'a>(
        &mut self,
        store: &CheckpointStore,
        changes: &[(Control, i64)],
        characters: impl IntoIterator<Item = (crate::application::OwnerId, &'a [u8], &'a [u8])>,
    ) -> io::Result<bool> {
        let mut updates = BTreeMap::new();
        let mut count = self.values.len();
        for &(key, value) in changes {
            let rev = self
                .revision(key)
                .checked_add(1)
                .ok_or_else(|| io::Error::other("control revision overflow"))?;
            if updates.insert(key, (value, rev)).is_some() {
                return Err(io::Error::other("duplicated control in transaction"));
            }
            count += usize::from(rev == 1);
        }
        if count > rows::MAX_ROWS {
            return Ok(false);
        }
        let tx = store
            .conn
            .unchecked_transaction()
            .map_err(io::Error::other)?;
        let manifest = if self.manifest.is_some() || count > 4096 {
            Some(self.write_rows(&tx, &updates, count)?)
        } else {
            let mut next = Self {
                values: self.values.clone(),
                ..Self::default()
            };
            next.values.extend(&updates);
            rows::compare_and_swap(&tx, self.encode(), next.encode())?;
            None
        };
        let mut characters = characters.into_iter().peekable();
        if characters.peek().is_some() {
            CheckpointStore::swap_characters(&tx, characters).map_err(io::Error::other)?;
        }
        tx.commit().map_err(io::Error::other)?;
        self.manifest = manifest;
        for (key, record) in updates {
            if let Some((old, _)) = self.values.insert(key, record)
                && let Some(owner) = material_owner(key, old)
                && let Some(set) = self.held_by.get_mut(&owner)
            {
                set.remove(&key);
            }
            if let Some(owner) = material_owner(key, record.0) {
                self.held_by.entry(owner).or_default().insert(key);
            }
        }
        Ok(true)
    }
}

fn material_owner(k: Control, v: i64) -> Option<i32> {
    (k.0 == 23 && (1..=64).contains(&v)).then_some(v as i32)
}
