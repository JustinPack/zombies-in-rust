//! Compare-and-swap checkpoints for bounded, versioned native subsystems.
use super::CheckpointStore;
use rusqlite::{OptionalExtension, params};
use std::io;

const LIMIT: usize = 1024 * 1024;
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or stale runtime checkpoint",
    )
}

pub struct Snapshot {
    key: String,
    revision: i64,
    image: Vec<u8>,
}
impl Snapshot {
    pub fn open(store: &CheckpointStore, key: String) -> io::Result<Self> {
        if key.is_empty() || key.len() > 128 {
            return Err(invalid());
        }
        store
            .conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS stock_runtime_v1(
     name TEXT PRIMARY KEY, revision INTEGER NOT NULL CHECK(revision>0),
     image BLOB NOT NULL CHECK(length(image)<=1048576)
) STRICT;",
            )
            .map_err(io::Error::other)?;
        let (revision, image) = store
            .conn
            .query_row(
                "SELECT revision, CASE WHEN length(image)<=?2 THEN image END
         FROM stock_runtime_v1 WHERE name=?1",
                params![key, LIMIT as i64],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)),
            )
            .optional()
            .map_err(io::Error::other)?
            .map_or(Ok((0, Vec::new())), |row| {
                if row.0 > 0 { Ok(row) } else { Err(invalid()) }
            })?;
        Ok(Self {
            key,
            revision,
            image,
        })
    }
    pub fn image(&self) -> &[u8] {
        &self.image
    }
    pub fn save(&mut self, store: &CheckpointStore, next: Vec<u8>) -> io::Result<()> {
        self.save_with_characters(store, next, std::iter::empty())
    }
    /// Keep scripted awards and their ModData receipt in the same transaction.
    pub fn save_with_characters<'a>(
        &mut self,
        store: &CheckpointStore,
        next: Vec<u8>,
        updates: impl IntoIterator<Item = (crate::application::OwnerId, &'a [u8], &'a [u8])>,
    ) -> io::Result<()> {
        let mut updates = updates.into_iter().peekable();
        if self.image == next && updates.peek().is_none() {
            return Ok(());
        }
        if next.len() > LIMIT {
            return Err(invalid());
        }
        let revision = self.revision.checked_add(1).ok_or_else(invalid)?;
        let tx = store
            .conn
            .unchecked_transaction()
            .map_err(io::Error::other)?;
        let count = if self.revision == 0 {
            tx.execute(
                "INSERT INTO stock_runtime_v1(name,revision,image) VALUES(?1,1,?2)",
                params![self.key, next],
            )
        } else {
            tx.execute(
                "UPDATE stock_runtime_v1 SET revision=?2,image=?3
        WHERE name=?1 AND revision=?4 AND image=?5",
                params![self.key, revision, next, self.revision, self.image],
            )
        }
        .map_err(io::Error::other)?;
        if count != 1 {
            return Err(invalid());
        }
        CheckpointStore::swap_characters(&tx, updates).map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)?;
        self.revision = revision;
        self.image = next;
        Ok(())
    }
}
