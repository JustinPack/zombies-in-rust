//! v251 stores cooldowns by title and permanently read print IDs in
//! separate tables. Neither is the player's skill-book bookmark list.
use super::*;

pub(in crate::server) struct PrintRead<'a> {
    pub title: &'a str,
    pub media: Option<&'a str>,
    pub day: u32,
    pub cooldown: u32,
}
pub(in crate::server) struct History<'a> {
    pub titles: Vec<(&'a str, i32)>,
    pub media: Vec<&'a str>,
    pub magazines: Vec<u16>,
}
fn text<'a>(b: &mut &'a [u8]) -> Option<&'a str> {
    std::str::from_utf8(stock::text(b, 128)?).ok()
}
fn count(b: &mut &[u8]) -> Option<u32> {
    let n = stock::int(b)?;
    (n <= 4096).then_some(n)
}
fn append(
    body: &mut Vec<u8>,
    range: std::ops::Range<usize>,
    n: u32,
    key: &str,
    day: Option<u32>,
) -> Option<()> {
    if n >= 4096 || key.is_empty() || key.len() > 128 || key.chars().any(char::is_control) {
        return None;
    }
    let mut entry = Vec::new();
    stock::utf(&mut entry, key.as_bytes());
    if let Some(day) = day {
        entry.extend(day.to_be_bytes());
    }
    if body.len() + entry.len() > 65536 {
        return None;
    }
    body[range.start..range.start + 4].copy_from_slice(&(n + 1).to_be_bytes());
    body.splice(range.end..range.end, entry);
    Some(())
}
// Maps and newspapers share the permanent print-media table. A second
// copy of the same edition must not append another entry.
fn add_media(layout: &Layout, body: &mut Vec<u8>, media: &str) -> Option<()> {
    let mut b = body.get(layout.print_media.clone())?;
    let n = count(&mut b)?;
    let mut seen = false;
    for _ in 0..n {
        if text(&mut b)? == media && std::mem::replace(&mut seen, true) {
            return None;
        }
    }
    if !b.is_empty() {
        return None;
    }
    if !seen {
        append(body, layout.print_media.clone(), n, media, None)?;
    }
    Some(())
}
pub(super) fn script_reads(
    body: &mut Vec<u8>,
    titles: &std::ops::Range<usize>,
    printed: &std::ops::Range<usize>,
    changes: &[(String, i32)],
    media: &[String],
) -> Option<()> {
    fn merge<'a>(
        body: &mut Vec<u8>,
        region: &std::ops::Range<usize>,
        dated: bool,
        entries: impl Iterator<Item = (&'a str, i32)>,
    ) -> Option<()> {
        let mut edits = std::collections::BTreeMap::new();
        let mut order = Vec::new();
        for (name, day) in entries {
            if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
                return None;
            }
            if edits.insert(name, day).is_none() {
                order.push(name);
            }
        }
        if order.is_empty() {
            return Some(());
        }
        let mut source = body.get(region.clone())?;
        let mut n = count(&mut source)?;
        let mut result = vec![0; 4];
        let mut touched = std::collections::BTreeSet::new();
        for _ in 0..n {
            let key = text(&mut source)?;
            let updated = edits.get(key);
            if updated.is_some() && !touched.insert(key) {
                return None;
            }
            stock::utf(&mut result, key.as_bytes());
            if dated {
                let prior = stock::int(&mut source)? as i32;
                result.extend(updated.copied().unwrap_or(prior).to_be_bytes());
            }
        }
        if !source.is_empty() {
            return None;
        }
        for key in order {
            if !touched.contains(key) {
                n += 1;
                if n > 4096 {
                    return None;
                }
                stock::utf(&mut result, key.as_bytes());
                if dated {
                    result.extend(edits[key].to_be_bytes());
                }
            }
        }
        result[..4].copy_from_slice(&n.to_be_bytes());
        body.splice(region.clone(), result);
        Some(())
    }
    merge(body, printed, false, media.iter().map(|key| (key.as_str(), 0)))?;
    merge(body, titles, true, changes.iter().map(|(key, day)| (key.as_str(), *day)))
}
impl PrintRead<'_> {
    // Apply later slices first so the offsets stay valid. Preserve every
    // unrelated record in its original order. Reject ambiguous target keys.
    pub(super) fn stage(&self, layout: &Layout, body: &mut Vec<u8>) -> Option<bool> {
        if let Some(media)=self.media { add_media(layout,body,media)?; }
        let mut b = body.get(layout.titles.clone())?;
        let n = count(&mut b)?;
        let mut stamp = None;
        for _ in 0..n {
            let key = text(&mut b)?;
            let at = layout.titles.end - b.len();
            let day = stock::int(&mut b)? as i32;
            if key == self.title && stamp.replace((day, at)).is_some() {
                return None;
            }
        }
        if !b.is_empty() {
            return None;
        }
        if let Some((day, at)) = stamp {
            if i64::from(self.day) < i64::from(day) + i64::from(self.cooldown) {
                return Some(false);
            }
            body[at..at + 4].copy_from_slice(&self.day.to_be_bytes());
        } else {
            append(body, layout.titles.clone(), n, self.title, Some(self.day))?;
        }
        Some(true)
    }
}
impl Simulation {
    pub(in crate::server) fn prepare_map_read<'a>(
        &'a mut self,
        id: Identity,
        link: Connection,
        body: &mut Vec<u8>,
        media: &str,
    ) -> Option<impl FnOnce() + use<'a>> {
        let life = self.lives.get_mut(&id.owner)?;
        if life.link != link || life.pose.asleep() || life.vitals.overall() <= 0. {
            return None;
        }
        add_media(&life.layout, body, media)?;
        let layout = Layout::parse(body)?;
        Some(move || life.layout = layout)
    }
    pub(in crate::server) fn print_records<'a>(
        &self,
        owner: OwnerId,
        body: &'a [u8],
    ) -> Option<History<'a>> {
        let layout = &self.lives.get(&owner)?.layout;
        let mut a = body.get(layout.titles.clone())?;
        let mut b = body.get(layout.print_media.clone())?;
        let mut titles = Vec::new();
        let mut media = Vec::new();
        for _ in 0..count(&mut a)? {
            titles.push((text(&mut a)?, stock::int(&mut a)? as i32));
        }
        for _ in 0..count(&mut b)? {
            media.push(text(&mut b)?);
        }
        let magazines = body
            .get(layout.magazines.start + 2..layout.magazines.end)?
            .chunks_exact(2)
            .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
            .collect();
        (a.is_empty() && b.is_empty()).then_some(History {
            titles,
            media,
            magazines,
        })
    }
}
