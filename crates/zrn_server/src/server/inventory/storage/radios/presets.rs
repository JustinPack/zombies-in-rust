//! Device state field 5 updates existing entries by index, then appends.
//! The stock receiver does not remove an unsent suffix on a short packet.
use super::*;

fn label(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.encode_utf16().count() <= 100
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " .,:/'-_()&+".contains(c))
}

pub(super) fn encode_rows(rows: &[(String, u32)]) -> Vec<u8> {
    let mut out = (rows.len() as u32).to_be_bytes().to_vec();
    for (name, frequency) in rows {
        stock::utf(&mut out, name.as_bytes());
        out.extend(frequency.to_be_bytes());
    }
    out
}

fn parse_rows(
    prior: &RadioState,
    spec: &definitions::Radio,
    mut b: &[u8],
) -> Option<Vec<(String, u32)>> {
    let count = stock::int(&mut b)? as usize;
    if count > 10 || !spec.enabled() || spec.no_transmit {
        return None;
    }
    let mut rows = prior.presets.clone();
    for i in 0..count {
        let name = std::str::from_utf8(stock::text(&mut b, 128)?).ok()?;
        let frequency = stock::int(&mut b)?;
        if !spec.accepts(frequency) {
            return None;
        }
        if !label(name) && !prior.presets.iter().any(|(old, _)| old == name) {
            return None;
        }
        if i < rows.len() {
            rows[i] = (name.to_owned(), frequency);
        } else if !rows.iter().any(|(n, f)| n == name || *f == frequency) {
            rows.push((name.to_owned(), frequency));
        }
    }
    // Native restoration requires a unique name and frequency for each
    // saved entry. Refuse ambiguous edits before replacing the item image.
    if !b.is_empty()
        || rows
            .iter()
            .enumerate()
            .any(|(i, (name, f))| rows[..i].iter().any(|(n, freq)| n == name || freq == f))
    {
        return None;
    }
    Some(rows)
}

fn stage_rows(defs: &Definitions, item: &mut Stored, b: &[u8]) -> Option<RadioState> {
    let original = defs.describe(item.group.get(8..)?)?;
    let r = original.radio?;
    let rows = parse_rows(&r, original.definition.radio.as_ref()?, b)?;
    r.write_presets(&mut item.group, &encode_rows(&rows))?;
    let next = saved(defs, item)?;
    (next.presets == rows
        && settings(&next) == settings(&r)
        && next.power == r.power
        && next.muted == r.muted
        && next.headphones == r.headphones
        && next.media_index == r.media_index)
        .then_some(next)
}

// C107 slots zero and one belong to the headset and microphone. Slot two
// binds the exact byte length and high-water mark. Every subsequent write
// clears unused words, even after shortening the user labels.
const HEADER: i32 = 2;
const WORDS: usize = 64;
fn key(id: i32, offset: usize) -> Control {
    Control(107, id, HEADER + offset as i32)
}
fn changes(c: &Controls, id: i32, rows: &[u8]) -> Option<Vec<(Control, i64)>> {
    let old = usize::try_from(c.get(key(id, 0)).unwrap_or(0) >> 16).ok()?;
    let words = old.max(rows.len().div_ceil(8));
    if words > WORDS {
        return None;
    }
    let mut body = rows.to_vec();
    body.resize(words * 8, 0);
    let mut edits = vec![(key(id, 0), ((words as i64) << 16) | rows.len() as i64)];
    for (i, chunk) in body.chunks_exact(8).enumerate() {
        edits.push((key(id, i + 1), i64::from_be_bytes(chunk.try_into().ok()?)));
    }
    Some(edits)
}

pub(super) fn restore_presets(
    storage: &mut Storage,
    defs: &Definitions,
    c: &Controls,
) -> io::Result<()> {
    let mut radios = BTreeSet::new();
    for (k @ Control(tag, id, slot), _) in c.entries() {
        if tag != 107 || slot < HEADER {
            continue;
        }
        let header = key(id, 0);
        let value = c.get(header).ok_or_else(invalid)?;
        let words = value >> 16;
        if id <= 0
            || !(1..=WORDS as i64).contains(&words)
            || i64::from(slot - HEADER) > words
            || c.revision(k) > c.revision(header)
            || c.revision(k) == 0
            || c.revision(tune(id)) == 0
        {
            return Err(invalid());
        }
        radios.insert(id);
    }
    for id in radios {
        let header = c.get(key(id, 0)).ok_or_else(invalid)?;
        let words = (header >> 16) as usize;
        let n = (header & 0xffff) as usize;
        if n < 4 || n > words * 8 || c.revision(key(id, 0)) == 1 && words != n.div_ceil(8) {
            return Err(invalid());
        }
        let mut rows = Vec::with_capacity(words * 8);
        let mut revision = c.revision(key(id, 0));
        for k in 1..=words {
            let slot = key(id, k);
            if c.revision(slot) > revision {
                return Err(invalid());
            }
            revision = c.revision(slot);
            rows.extend(c.get(slot).ok_or_else(invalid)?.to_be_bytes());
        }
        if rows[n..].iter().any(|b| *b != 0) {
            return Err(invalid());
        }
        rows.truncate(n);
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let r = stage_rows(defs, item, &rows).ok_or_else(invalid)?;
        if r.presets.is_empty() || encode_rows(&r.presets) != rows {
            return Err(invalid());
        }
    }
    Ok(())
}

impl WorldHost<'_> {
    pub(super) fn commit_presets(
        &mut self,
        who: Identity,
        id: i32,
        b: &[u8],
    ) -> io::Result<Option<RadioState>> {
        let Some((prior, _)) = self.personal_radio(who.owner, id) else {
            return Ok(None);
        };
        let hands = materials::held(&self.controls, who.owner);
        if !prior.on || !hands.contains(&Some(id)) || self.controls.revision(tune(id)) == 0 {
            return Ok(None);
        }
        let mut item = self.storage.materials.get(&id).ok_or_else(invalid)?.clone();
        let Some(next) = stage_rows(&self.pack.items, &mut item, b) else {
            return Ok(None);
        };
        if prior.presets == next.presets {
            return Ok(None);
        }
        let mut image = issued(self, who.owner);
        if image.insert(item.token, (id, item.group.clone())).is_none() {
            return Err(invalid());
        }
        let profile = self
            .records
            .get(&who.owner)
            .and_then(|r| r.profile.as_ref())
            .ok_or_else(invalid)?;
        let edits = changes(&self.controls, id, &encode_rows(&next.presets)).ok_or_else(invalid)?;
        if can_receive(&profile.body, &image, hands, false).is_none()
            || !self.controls.try_set_many(self.app.store(), &edits)?
        {
            return Ok(None);
        }
        self.storage.materials.insert(id, item);
        Ok(Some(next))
    }
}
