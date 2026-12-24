//! Large checkpoints switch to revisioned rows inside the first write that
//! exceeds the inline budget. The original meta key becomes a generation CAS
//! and format gate. Earlier readers reject it as a noncanonical v1 payload.
use super::*;
use ring::digest::{Context, SHA256};

pub(super) const MAX_ROWS: usize = 1 << 20;
type Records = BTreeMap<Control, (i64, i64)>;

#[derive(Clone, Copy, Default)]
pub(super) struct Manifest {
    generation: u64,
    checksum: [u8; 32],
}

fn invalid() -> io::Error {
    io::Error::other("inconsistent row control checkpoint")
}

impl Manifest {
    // Removing the prior leaf and adding its successor keeps the checksum
    // incremental. This detects damaged rows, not hostile database owners.
    fn toggle(&mut self, Control(k, id, slot): Control, (v, rev): (i64, i64)) {
        let mut h = Context::new(&SHA256);
        h.update(b"stock_controls_v2");
        for n in [k, id, slot] {
            h.update(&n.to_be_bytes());
        }
        h.update(&v.to_be_bytes());
        h.update(&rev.to_be_bytes());
        for (out, byte) in self.checksum.iter_mut().zip(h.finish().as_ref()) {
            *out ^= byte;
        }
    }
    fn encode(self, count: usize) -> String {
        use std::fmt::Write;
        let mut text = format!("rows2:{}:{count}:", self.generation);
        for b in self.checksum {
            write!(text, "{b:02x}").unwrap();
        }
        text
    }
}

pub(super) fn compare_and_swap(conn: &Connection, old: String, next: String) -> io::Result<()> {
    if next.is_empty() {
        let absent: bool = conn
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM meta WHERE key='stock_controls_v1')",
                [],
                |row| row.get(0),
            )
            .map_err(io::Error::other)?;
        return if absent { Ok(()) } else { Err(invalid()) };
    }
    let n = if old.is_empty() {
        conn.execute(
            "INSERT INTO meta(key,value) VALUES ('stock_controls_v1',?1)",
            [next],
        )
    } else {
        conn.execute(
            "UPDATE meta SET value=?1 WHERE key='stock_controls_v1' AND value=?2",
            [next, old],
        )
    }
    .map_err(io::Error::other)?;
    if n != 1 {
        return Err(io::Error::other("stale control checkpoint"));
    }
    Ok(())
}

impl Controls {
    pub(super) fn load_rows(&mut self, store: &CheckpointStore, text: &str) -> io::Result<()> {
        let mut parts = text.split(':');
        if parts.next() != Some("rows2") {
            return Err(invalid());
        }
        let generation = parts
            .next()
            .and_then(|v| v.parse().ok())
            .filter(|&n| n != 0)
            .ok_or_else(invalid)?;
        let count = parts
            .next()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| (1..=MAX_ROWS).contains(n))
            .ok_or_else(invalid)?;
        let mut manifest = Manifest {
            generation,
            ..Manifest::default()
        };
        let mut stmt = store
            .conn
            .prepare(
                "SELECT kind,id,slot,value,revision FROM stock_controls_v2 ORDER BY kind,id,slot",
            )
            .map_err(io::Error::other)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    Control(row.get(0)?, row.get(1)?, row.get(2)?),
                    (row.get::<_, i64>(3)?, row.get::<_, i64>(4)?),
                ))
            })
            .map_err(io::Error::other)?;
        for result in rows {
            let (k, record) = result.map_err(io::Error::other)?;
            if record.1 <= 0
                || self.values.len() >= count
                || self.values.insert(k, record).is_some()
            {
                return Err(invalid());
            }
            manifest.toggle(k, record);
        }
        if self.values.len() != count || manifest.encode(count) != text {
            return Err(invalid());
        }
        self.manifest = Some(manifest);
        Ok(())
    }

    pub(super) fn write_rows(
        &self,
        conn: &Connection,
        edits: &Records,
        count: usize,
    ) -> io::Result<Manifest> {
        let mut next = self.manifest.unwrap_or_default();
        let old = self
            .manifest
            .map_or_else(|| self.encode(), |m| m.encode(self.values.len()));
        next.generation = next.generation.checked_add(1).ok_or_else(invalid)?;
        if self.manifest.is_none() {
            conn.execute_batch(
                "CREATE TABLE stock_controls_v2(
    kind INTEGER NOT NULL, id INTEGER NOT NULL, slot INTEGER NOT NULL,
    value INTEGER NOT NULL, revision INTEGER NOT NULL CHECK(revision>0),
    PRIMARY KEY(kind,id,slot)) STRICT, WITHOUT ROWID;",
            )
            .map_err(io::Error::other)?;
        }
        let mut insert = conn
            .prepare_cached(
                "INSERT INTO stock_controls_v2(kind,id,slot,value,revision) VALUES(?1,?2,?3,?4,?5)",
            )
            .map_err(io::Error::other)?;
        let mut update = conn
            .prepare_cached(
                "UPDATE stock_controls_v2 SET value=?4,revision=?5
 WHERE kind=?1 AND id=?2 AND slot=?3 AND value=?6 AND revision=?7",
            )
            .map_err(io::Error::other)?;
        if self.manifest.is_none() {
            for (&k, &record) in &self.values {
                let Control(kind, id, slot) = k;
                let (v, rev) = record;
                if edits.contains_key(&k) {
                    continue;
                }
                if insert
                    .execute(params![kind, id, slot, v, rev])
                    .map_err(io::Error::other)?
                    != 1
                {
                    return Err(invalid());
                }
                next.toggle(k, record);
            }
        }
        for (&k, &record) in edits {
            let Control(kind, id, slot) = k;
            let (v, rev) = record;
            let n = if self.manifest.is_some()
                && let Some(&old) = self.values.get(&k)
            {
                next.toggle(k, old);
                update.execute(params![kind, id, slot, v, rev, old.0, old.1])
            } else {
                insert.execute(params![kind, id, slot, v, rev])
            }
            .map_err(io::Error::other)?;
            if n != 1 {
                return Err(invalid());
            }
            next.toggle(k, record);
        }
        compare_and_swap(conn, old, next.encode(count))?;
        Ok(next)
    }
}
