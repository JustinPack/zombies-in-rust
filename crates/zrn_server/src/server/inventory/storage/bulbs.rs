//! Inventory side of the portable lamp transaction. A named tint can be
//! removed as a fresh script item only if its complete old image is known.
use super::*;
use crate::server::lamps::Tint;

fn stock_bulb(defs: &Definitions, item: &Stored) -> Option<(Tint, u16, u8)> {
    let registry = u16::from_be_bytes(item.group.get(8..10)?.try_into().ok()?);
    let state = defs.describe(&item.group[8..])?;
    let tint = state.definition.lamp_tint()?;
    let (expected, _) = factory::instantiate(
        defs,
        registry,
        item.control.1,
        Some(state.condition),
        0.,
        0.,
    )?;
    (state.condition > 0 && expected.control == item.control && expected.group == item.group)
        .then_some((tint, registry, state.definition.maximum))
}

pub(super) fn restore(storage: &Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    let mut installed = BTreeSet::new();
    let mut sockets = BTreeSet::new();
    for (key @ Control(kind, id, slot), word) in c.entries() {
        match (kind, slot) {
            (113, 0) => {
                let old = storage.materials.get(&id).ok_or_else(invalid)?;
                let (_, registry, maximum) = stock_bulb(defs, old).ok_or_else(invalid)?;
                let next = word as i32;
                if id <= 0
                    || next < -1
                    || next == id
                    || c.get(old.control) != Some(0)
                    || c.revision(old.control) < 2
                    || [27, 45, 48, 95, 102, 108]
                        .into_iter()
                        .any(|k| c.get(Control(k, id, 0)).is_some())
                {
                    return Err(invalid());
                }
                if next == 0 {
                    installed.insert(id);
                } else if next > 0 {
                    let item = storage.materials.get(&next).ok_or_else(invalid)?;
                    if c.get(Control(113, next, 1)) != Some(i64::from(id))
                        || c.get(Control(25, next, i32::from(registry))) != Some(i64::from(maximum))
                        || c.get(Control(25, id, i32::from(registry))).is_some() && next <= id
                        || c.revision(item.control) == 1
                            && c.get(item.control).is_none_or(|v| v <= 0)
                    {
                        return Err(invalid());
                    }
                }
            }
            (113, 1) => {
                let prior = i32::try_from(word).map_err(|_| invalid())?;
                if prior <= 0
                    || id <= 0
                    || c.revision(key) != 1
                    || c.get(Control(113, prior, 0)).map(|v| v as i32) != Some(id)
                {
                    return Err(invalid());
                }
            }
            (113, _) => return Err(invalid()),
            (114, _) if word != 0 => {
                let current = i32::try_from(word).map_err(|_| invalid())?;
                let source = storage.materials.get(&current).ok_or_else(invalid)?;
                let (tint, _, _) = stock_bulb(defs, source).ok_or_else(invalid)?;
                if !sockets.insert(current) || c.get(Control(19, id, slot)) != Some(tint.rgb()) {
                    return Err(invalid());
                }
            }
            _ => (),
        }
    }
    if installed != sockets {
        return Err(invalid());
    }
    Ok(())
}

impl Host<'_> {
    pub(in crate::server) fn lamp_inventory_ready(&self, p: &Peer) -> bool {
        !p.overflow
            && !self.trade.active_for(p.link)
            && !p.transactions.editing_bags()
            && meals::delivered(p)
            && p.out.len() + 4 <= MAX_NOTIFICATIONS
    }
}

impl WorldHost<'_> {
    pub(in crate::server) fn colored_supply(&self, owner: i32, id: i32) -> Option<(Control, Tint)> {
        let old = self.storage.materials.get(&id)?;
        if self.inventory.is_some()
            || self.storage.parents.contains_key(&id)
            || self.controls.get(old.control)? != i64::from(owner)
            || self.controls.get(Control(27, id, 0)).is_some()
            || self.controls.get(Control(113, id, 0)).is_some()
        {
            return None;
        }
        Some((old.control, stock_bulb(&self.pack.items, old)?.0))
    }

    pub(in crate::server) fn release_bulb(
        &self,
        p: &Peer,
        source: i32,
        tint: Tint,
        edits: &mut Vec<(Control, i64)>,
    ) -> Option<(i32, impl FnOnce(&mut Storage) + use<>)> {
        let owner = p.active()?.owner;
        let c = &self.controls;
        let old = self.storage.materials.get(&source)?;
        let (color, registry, maximum) = stock_bulb(&self.pack.items, old)?;
        if self.inventory.is_some()
            || c.get(old.control)? != 0
            || color != tint
            || c.carried(owner.0 as i32).count() >= materials::MAX_CARRIED
            || !meals::delivered(p)
            || p.transactions.editing_bags()
        {
            return None;
        }
        let id = self.storage.available_ids(c).next()?;
        let (new, _) = factory::instantiate(&self.pack.items, registry, id, None, 0., 0.)?;
        let mut image = issued(self, owner);
        for (&key, value) in p.transactions.incoming() {
            if image.insert(key, value.clone()).is_some() {
                return None;
            }
        }
        if image.insert(new.token, (id, new.group.clone())).is_some()
            || image
                .keys()
                .filter(|k| matches!(k, Issued::Material(..) | Issued::Bag(..)))
                .count()
                > materials::MAX_CARRIED
        {
            return None;
        }
        let body = &self.records.get(&owner)?.profile.as_ref()?.body;
        can_receive(body, &image, materials::held(c, owner), true)?;
        edits.extend([
            (Control(113, id, 1), i64::from(source)),
            (Control(25, id, i32::from(registry)), i64::from(maximum)),
            (new.control, owner.0 as i64),
        ]);
        Some((id, move |storage: &mut Storage| {
            storage.materials.insert(id, new);
        }))
    }
}
