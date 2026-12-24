//! Typed v251 player tables adjacent to the fitness and crafting records.
//! Mechanics uses signed Java long keys. Preserve untouched rows and their
//! order even when an imported record contains repeated keys.
use super::*;
use std::collections::{BTreeMap, HashSet};

pub(super) struct Mechanics {
    range: Range<usize>,
    stamps: BTreeMap<i64, i64>,
}

impl Mechanics {
    pub(super) fn read_mechanics(c: &mut Input<'_>) -> Option<Self> {
        let start = c.at;
        let mut stamps = BTreeMap::new();
        for _ in 0..c.count(4096)? {
            let key = i64::from_be_bytes(c.take(8)?.try_into().ok()?);
            let last = i64::from_be_bytes(c.take(8)?.try_into().ok()?);
            stamps.insert(key, last);
        }
        Some(Self {
            range: start..c.at,
            stamps,
        })
    }

    pub(super) fn expire(&self, body: &mut Vec<u8>, now: i64) {
        let elapsed = |last: i64| now > last.saturating_add(86_400_000);
        if !self.stamps.values().copied().any(elapsed) {
            return;
        }
        let mut kept = vec![0; 4];
        for row in body[self.range.start + 4..self.range.end].chunks_exact(16) {
            // Remove every occurrence of an expired key. Otherwise a reload
            // could resurrect an earlier timestamp shadowed by the last row.
            let key = i64::from_be_bytes(row[..8].try_into().unwrap());
            if !elapsed(self.stamps[&key]) {
                kept.extend_from_slice(row);
            }
        }
        let n = ((kept.len() - 4) / 16) as u32;
        kept[..4].copy_from_slice(&n.to_be_bytes());
        body.splice(self.range.clone(), kept);
    }
}

pub(super) struct Lines {
    range: Range<usize>,
    known: HashSet<String>,
}

pub(super) fn media_lines(c: &mut Input<'_>) -> Option<Lines> {
    let start = c.at;
    let mut known = HashSet::new();
    for _ in 0..c.short_count()? {
        known.insert(c.key()?.to_owned());
    }
    Some(Lines {
        range: start..c.at,
        known,
    })
}

impl Layout {
    // Script edits are confined to the line set. Playback rewards
    // and listener checks remain in the separate prepare_line path.
    pub(in crate::server::survival) fn edit_lines(
        &self,
        body: &mut Vec<u8>,
        clear: bool,
        edits: &[(String, bool)],
    ) -> Option<()> {
        let mut final_state = BTreeMap::new();
        for (key, known) in edits {
            if key.is_empty() || key.len() > 128 || key.chars().any(char::is_control) {
                return None;
            }
            final_state.insert(key.as_str(), *known);
        }
        let range = self.known_lines.range.clone();
        let mut cursor = Input { data: body, at: range.start };
        let mut result = vec![0; 2];
        let mut count = 0i16;
        for _ in 0..cursor.short_count()? {
            let start = cursor.at;
            let key = cursor.key()?;
            if !clear && final_state.get(key) != Some(&false) {
                result.extend_from_slice(&body[start..cursor.at]);
                count = count.checked_add(1)?;
            }
        }
        if cursor.at != range.end {
            return None;
        }
        // Keep untouched duplicate rows and append each new key once.
        for (key, _) in edits {
            if final_state.remove(key.as_str()) == Some(true)
                && (clear || !self.known_lines.known.contains(key))
            {
                stock::utf(&mut result, key.as_bytes());
                count = count.checked_add(1)?;
            }
        }
        result[..2].copy_from_slice(&count.to_be_bytes());
        body.splice(range, result);
        Some(())
    }
}

impl Lines {
    // Retain opaque and repeated entries exactly. The serialized count is
    // the number of records, which can exceed the number of unique GUIDs.
    fn append_line(&self, prior: &[u8], guid: &str) -> Option<Vec<u8>> {
        let uuid = guid.strip_prefix("RM_")?;
        if uuid.len() != 36
            || !uuid.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
            || self.known.contains(guid)
            || prior.len().checked_add(2 + guid.len())? > 65536
        {
            return None;
        }
        let mut c = Input {
            data: prior,
            at: self.range.start,
        };
        let saved = media_lines(&mut c)?;
        if saved.range != self.range || saved.known != self.known {
            return None;
        }
        let start = self.range.start;
        let count = i16::from_be_bytes(prior[start..start + 2].try_into().ok()?).checked_add(1)?;
        let mut out = Vec::with_capacity(prior.len() + guid.len() + 2);
        out.extend_from_slice(&prior[..start]);
        out.extend(count.to_be_bytes());
        out.extend_from_slice(&prior[start + 2..self.range.end]);
        stock::utf(&mut out, guid.as_bytes());
        out.extend_from_slice(&prior[self.range.end..]);
        Some(out)
    }
}

pub(in crate::server) struct RecordView<'a> {
    pub mechanics: &'a BTreeMap<i64, i64>,
    pub known: &'a HashSet<String>,
}

impl Simulation {
    pub(in crate::server) fn record_view(&self, owner: OwnerId) -> Option<RecordView<'_>> {
        let layout = &self.lives.get(&owner)?.layout;
        Some(RecordView {
            mechanics: &layout.mechanics.stamps,
            known: &layout.known_lines.known,
        })
    }

    /// The caller has the authenticated playback and listener geometry.
    /// Hold the changed record privately until its profile checkpoint wins.
    pub(in crate::server) fn prepare_line<'a>(
        &'a mut self,
        id: Identity,
        link: Connection,
        prior: &[u8],
        guid: &str,
        reduce_boredom: bool,
    ) -> Option<(Vec<u8>, impl FnOnce(&mut Peer) -> Option<Vec<u8>> + use<'a>)> {
        let life = self.lives.get_mut(&id.owner)?;
        if life.link != link || life.pose.asleep() || life.vitals.overall() <= 0. {
            return None;
        }
        let guid = guid.trim_matches(|c| c <= ' ');
        let mut body = life.layout.known_lines.append_line(prior, guid)?;
        let (layout, mut next) = load(&body).ok()?;
        if layout.asleep(&body) || next.overall() <= 0. {
            return None;
        }
        next.keep_precision(&life.vitals);
        let frame = if reduce_boredom {
            // The supported BOR-1 line changes only this character stat.
            let index = metabolism::BOREDOM;
            next.stats[index] = (next.stats[index] - 5.).max(0.);
            put(&mut body, layout.stats + 4 * index, next.stats[index]);
            Some(layout.stats_frame(&body, id.online()))
        } else {
            None
        };
        Some((body, move |_peer: &mut Peer| {
            life.layout = layout;
            life.vitals = next;
            frame
        }))
    }
}
