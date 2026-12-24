//! PlayerCraftHistory is the final v251 profile section. The save counts
//! UTF-16 code units. SyncPlayerFields instead writes length-prefixed UTF-8.
use super::*;

struct Entry {
    name: String,
    count: i32,
    last: f64,
}

fn load_history(mut b: &[u8]) -> Option<Vec<Entry>> {
    let count = stock::int(&mut b)? as usize;
    if count > 4096 {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let units = stock::int(&mut b)? as usize;
        if !(1..=256).contains(&units) {
            return None;
        }
        let (chars, tail) = b.split_at_checked(units * 2)?;
        let text: Vec<_> = chars
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_be_bytes)
            .collect();
        let name = String::from_utf16(&text).ok()?;
        b = tail;
        let times = i32::try_from(stock::int(&mut b)?).ok()?;
        let (bytes, rest) = b.split_at_checked(8)?;
        let last = f64::from_be_bytes(bytes.try_into().ok()?);
        if !last.is_finite()
            || last < 0.
            || name.chars().any(char::is_control)
            || !seen.insert(name.clone())
        {
            return None;
        }
        entries.push(Entry {
            name,
            count: times,
            last,
        });
        b = rest;
    }
    b.is_empty().then_some(entries)
}

// The history is the last v251 section. Its decoder owns the terminal
// length check too, so an admission and a later craft see the same shape.
pub(super) fn admit_history(bytes: &[u8]) -> Option<()> {
    load_history(bytes).map(|_| ())
}

impl Simulation {
    pub(in crate::server) fn craft_view(
        &self,
        owner: OwnerId,
        body: &[u8],
    ) -> Option<Vec<(String, i32, f64)>> {
        let at = self.lives.get(&owner)?.layout.craft_history;
        // A history-only commit can replace this tail without disturbing
        // any offsets. Read the current image rather than caching counts.
        Some(
            load_history(body.get(at..)?)?
                .into_iter()
                .map(|entry| (entry.name, entry.count, entry.last))
                .collect(),
        )
    }
}

fn retain_history(entries: &mut Vec<Entry>) {
    if entries.len() <= 20 {
        return;
    }
    // Stock first selects the most recent entry. Its stable second sort
    // keeps the latest of equal-frequency recipes among the top ten.
    entries.sort_by(|a, b| a.last.total_cmp(&b.last));
    let latest = entries.last().unwrap().name.clone();
    entries.sort_by_key(|e| e.count);
    let cutoff = entries.len() - 10;
    let mut index = 0;
    entries.retain(|e| {
        let keep = index >= cutoff || e.name == latest;
        index += 1;
        keep
    });
}

pub(super) fn record(
    body: &mut Vec<u8>,
    layout: &Layout,
    online: i16,
    recipe: &str,
    hours: f64,
) -> Option<Vec<u8>> {
    let name = recipe.strip_prefix("Base.")?;
    if name.is_empty() || name.len() > 128 || !hours.is_finite() || hours < 0. {
        return None;
    }
    let mut entries = load_history(body.get(layout.craft_history..)?)?;
    if let Some(entry) = entries.iter_mut().find(|e| e.name == name) {
        entry.count = entry.count.checked_add(1)?;
        entry.last = hours;
    } else {
        entries.push(Entry {
            name: name.to_owned(),
            count: 1,
            last: hours,
        });
    }
    retain_history(&mut entries);
    let frame = sync_history(online, &entries)?;
    store_history(body, layout, &entries)?;
    Some(frame)
}

// The server script checkpoint edits only the final history section.
// It cannot grant recipes, increase skill levels or deliver items.
pub(super) fn replace_history(
    body: &mut Vec<u8>,
    layout: &Layout,
    rows: Vec<(String, i32, f64)>,
) -> Option<()> {
    if rows.len() > 4096 {
        return None;
    }
    let entries: Vec<_> = rows.into_iter()
        .map(|(name, count, last)| Entry { name, count, last })
        .collect();
    store_history(body, layout, &entries)
}

fn store_history(body: &mut Vec<u8>, layout: &Layout, entries: &[Entry]) -> Option<()> {
    let mut tail = Vec::new();
    tail.extend((entries.len() as u32).to_be_bytes());
    let mut names = std::collections::HashSet::new();
    for entry in entries {
        let units = entry.name.encode_utf16().count();
        if !(1..=256).contains(&units) || entry.name.chars().any(char::is_control)
            || !names.insert(&entry.name) || entry.count < 0
            || !entry.last.is_finite() || entry.last < 0.
        {
            return None;
        }
        tail.extend((units as u32).to_be_bytes());
        for unit in entry.name.encode_utf16() {
            tail.extend(unit.to_be_bytes());
        }
        tail.extend(entry.count.to_be_bytes());
        tail.extend(entry.last.to_be_bytes());
        if tail.len() > 65536 {
            return None;
        }
    }
    if layout.craft_history > body.len() || layout.craft_history.checked_add(tail.len())? > 65536 {
        return None;
    }
    body.truncate(layout.craft_history);
    body.extend(tail);
    Some(())
}

pub(super) fn script_frame(online: i16, tail: &[u8]) -> Option<Vec<u8>> {
    sync_history(online, &load_history(tail)?)
}

fn sync_history(online: i16, entries: &[Entry]) -> Option<Vec<u8>> {
    let mut frame = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
    frame.extend(online.to_be_bytes());
    frame.push(64);
    frame.extend((entries.len() as u32).to_be_bytes());
    for entry in entries {
        stock::utf(&mut frame, entry.name.as_bytes());
        frame.extend(entry.count.to_be_bytes());
        frame.extend(entry.last.to_be_bytes());
        if frame.len() > 65536 {
            return None;
        }
    }
    Some(frame)
}
