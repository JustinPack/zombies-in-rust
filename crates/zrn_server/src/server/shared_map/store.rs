//! Slots are recycled only after a complete retirement. The high-water mark
//! counts successful additions, not live slots or subsequent revisions.
use super::*;

const LAST: Control = Control(112, 0, 0);
const WORDS: i32 = (MAX_ENTRY / 8) as i32;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid shared map records")
}

impl Edit {
    pub(super) fn changes(&self, c: &Controls) -> Vec<(Control, i64)> {
        let mut out = Vec::new();
        if self.add {
            let owner = self.entry.as_ref().expect("verified new map symbol").owner;
            out.push((LAST, i64::from(self.id)));
            out.push((Control(110, self.slot, 0), i64::from(self.id)));
            out.push((Control(110, self.slot, 1), owner.0 as i64));
        }
        let length = Control(110, self.slot, 2);
        out.push((length, self.data.len() as i64));
        let prior = c.get(length).unwrap_or_default() as usize;
        let mut bytes = self.data.clone();
        bytes.resize(prior.max(bytes.len()).next_multiple_of(8), 0);
        for (index, word) in bytes.as_chunks::<8>().0.iter().enumerate() {
            let key = Control(111, self.slot, index as i32 + 1);
            let value = i64::from_be_bytes(*word);
            if c.get(key).unwrap_or_default() != value {
                out.push((key, value));
            }
        }
        out
    }
}
impl Catalog {
    pub(in crate::server) fn open(
        assets: &Assets,
        c: &Controls,
        records: &HashMap<OwnerId, Record>,
    ) -> io::Result<Self> {
        let writable = assets.empty_symbol_catalog();
        let mut slots = 0;
        for (k @ Control(kind, slot, sub), value) in c.entries() {
            if !(110..=112).contains(&kind) {
                continue;
            }
            if !writable {
                return Err(invalid());
            }
            if k == LAST && value == c.revision(k) && value > 0 {
                continue;
            }
            if !(1..=ENTRIES as i32).contains(&slot) {
                return Err(invalid());
            }
            slots = slots.max(slot);
            match (kind, sub) {
                (110, 0..=2) => (),
                (111, 1..=WORDS)
                    if c.revision(k) <= c.revision(Control(110, slot, 2))
                        && (value != 0 || c.revision(k) > 1) =>
                {
                    ()
                }
                _ => return Err(invalid()),
            }
        }
        let last = i32::try_from(c.get(LAST).unwrap_or_default()).map_err(|_| invalid())?;
        let mut rows = Rows::new();
        let mut vacant = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut additions = 0i64;
        let mut counts = HashMap::<OwnerId, usize>::new();
        for slot in 1..=slots {
            let id_key = Control(110, slot, 0);
            let owner_key = Control(110, slot, 1);
            let length = Control(110, slot, 2);
            let id = i32::try_from(c.get(id_key).ok_or_else(invalid)?).map_err(|_| invalid())?;
            let raw = c.get(owner_key).ok_or_else(invalid)?;
            let owner = OwnerId(u64::try_from(raw).map_err(|_| invalid())?);
            records.get(&owner).ok_or_else(invalid)?;
            let n = usize::try_from(c.get(length).ok_or_else(invalid)?).map_err(|_| invalid())?;
            let revision = c.revision(length);
            let issued = c.revision(id_key);
            if !(1..=last).contains(&id)
                || !ids.insert(id)
                || issued != c.revision(owner_key)
                || !(1..=i64::from(id)).contains(&issued)
                || revision < issued * 2 - i64::from(n != 0)
                || n > MAX_ENTRY
            {
                return Err(invalid());
            }
            additions += issued;
            let mut data = Vec::with_capacity(MAX_ENTRY);
            for offset in 1..=WORDS {
                data.extend(
                    c.get(Control(111, slot, offset))
                        .unwrap_or_default()
                        .to_be_bytes(),
                );
            }
            if data[n..].iter().any(|&v| v != 0) {
                return Err(invalid());
            }
            if n == 0 {
                vacant.insert(slot);
                continue;
            }
            let count = counts.entry(owner).or_default();
            *count += 1;
            if *count > 128 {
                return Err(invalid());
            }
            let entry =
                Entry::decode(&data[..n], owner, records, slot, revision).ok_or_else(invalid)?;
            rows.insert(id, Arc::new(entry));
        }
        if additions != i64::from(last) || ids.last().copied().unwrap_or_default() != last {
            return Err(invalid());
        }
        snapshot(&rows).ok_or_else(invalid)?;
        Ok(Self {
            writable,
            rows,
            vacant,
            last,
            groups:Groups::default(),
        })
    }
}
