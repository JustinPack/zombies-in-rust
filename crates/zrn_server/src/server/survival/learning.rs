//! Derive automatic recipes only from the bound catalog and the saved skill
//! levels. The pending character body is the single source of truth.
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Levels {
    skills: [u8; progression::SKILLS.len()],
    inventive: bool,
}
impl Levels {
    pub(super) fn of(layout: &Layout) -> Self {
        let progress = &layout.progress;
        Self {
            skills: std::array::from_fn(|i| progress.level(progression::SKILLS[i])),
            inventive: inventive(layout),
        }
    }
}

fn inventive(layout: &Layout) -> bool {
    layout.progress.has_trait("inventive") || layout.progress.has_trait("inventive_prof")
}

impl Simulation {
    pub(in crate::server) fn is_inventive(&self, owner: OwnerId) -> Option<bool> {
        Some(inventive(&self.lives.get(&owner)?.layout))
    }
}

pub(super) struct Discovery {
    pub body: Vec<u8>,
    pub layout: Layout,
    pub frame: Vec<u8>,
}
pub(super) fn propose(
    defs: &inventory::Definitions,
    source: &[u8],
    layout: &Layout,
    online: i16,
) -> io::Result<Option<Discovery>> {
    if !defs.has_auto_learn() {
        return Ok(None);
    }
    let mut input = source.get(layout.recipes.clone()).ok_or_else(invalid)?;
    let count = stock::int(&mut input).ok_or_else(invalid)?;
    if count > 4096 {
        return Err(invalid());
    }
    let mut known = BTreeSet::new();
    for _ in 0..count {
        let raw = stock::text(&mut input, 128).ok_or_else(invalid)?;
        known.insert(std::str::from_utf8(raw).map_err(|_| invalid())?.to_owned());
    }
    if !input.is_empty() {
        return Err(invalid());
    }
    let additions = defs.auto_learn(known, Levels::of(layout).inventive, |name| {
        layout.progress.level(name)
    });
    if additions.is_empty() {
        return Ok(None);
    }
    let mut body = source.to_vec();
    let mut frame = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
    frame.extend(online.to_be_bytes());
    frame.push(1); // PF_Recipes merges exact names and leaves magazines alone.
    frame.extend((additions.len() as u32).to_be_bytes());
    for name in &additions {
        stock::utf(&mut frame, name.as_bytes());
    }
    let new_count = count + additions.len() as u32;
    if new_count > 4096 || body.len() + frame.len() - 10 > 65536 {
        // Preserve all prior grants, including the complete XP change.
        return Ok(None);
    }
    body[layout.recipes.start..layout.recipes.start + 4].copy_from_slice(&new_count.to_be_bytes());
    body.splice(
        layout.recipes.end..layout.recipes.end,
        frame[10..].iter().copied(),
    );
    let layout = Layout::parse(&body).ok_or_else(invalid)?;
    Ok(Some(Discovery {
        body,
        layout,
        frame,
    }))
}
