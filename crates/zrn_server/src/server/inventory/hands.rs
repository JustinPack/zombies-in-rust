//! Held item IDs are references to carried inventory, never another item.
//! The supported non-visual entries serialize directly from their trusted
//! v251 singleton group. Worn clothing and item visuals use different data.
            use super::*;

use crate::server::inventory::storage::meals;
pub(super) type Hands = [Option<i32>; 2];
impl Inventory {
    pub(super) fn held(&self, owner: OwnerId) -> Hands {
        self.hands.get(&owner).copied().unwrap_or_default()
    }
    fn hand_item(&self, owner: OwnerId, id: i32) -> Option<&Item> {
        let index = self
            .locations
            .iter()
            .position(|l| l.owner == Some(owner) && l.id == id)?;
        let item = &self.catalog.items[index];
        let registry = u16::from_be_bytes(item.group[8..10].try_into().ok()?);
        matches!(registry, 3006 | 3012 | 3995 | 583 | 3138).then_some(item)
    }
    pub(super) fn restore_hands(&mut self, store: &CheckpointStore) -> io::Result<()> {
        for (owner, slot, id) in store
            .held_items()
            .map_err(|e| io::Error::other(format!("hand restore: {e:?}")))?
        {
            if self.hand_item(owner, id).is_none() {
                return Err(invalid());
            }
            let hand = self
                .hands
                .entry(owner)
                .or_default()
                .get_mut(usize::from(slot))
                .ok_or_else(invalid)?;
            if hand.replace(id).is_some() {
                return Err(invalid());
            }
        }
        Ok(())
    }
    fn equipment(&self, id: Identity) -> Vec<u8> {
        equipment_frame(id, self.held(id.owner), None, |item| {
            &self
                .hand_item(id.owner, item)
                .expect("validated carried hand item")
                .group[4..]
        })
    }
}
fn equipment_frame<'a>(
    id: Identity,
    hands: Hands,
    defs: Option<&Definitions>,
    body: impl Fn(i32) -> &'a [u8],
) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::Equip.start_packet();
    crate::server::network_frame::ConnectionPlayer::write(id, &mut frame);
    for (slot, held) in hands.iter().enumerate() {
        match held {
            None => frame.push(0),
            Some(_) if slot == 1 && *held == hands[0] => frame.push(2),
            Some(item) => {
                frame.push(1);
                let record = body(*item);
                groups::write_sized(&mut frame, &record[4..]);
                if let Some(visual) = defs.and_then(|d| d.held_visual(record, *item, slot)) {
                    frame.push(1);
                    frame.extend(visual);
                } else {
                    frame.push(0);
                }
            }
        }
    }
    frame
}
impl WorldHost<'_> {
    // A mounted/consumed item cannot remain in either hand. Stage the two
    // slot changes in the very same CAS as the consuming action.
    pub(in crate::server) fn release_supplies(
        &self,
        owner: OwnerId,
        changes: &mut Vec<(Control, i64)>,
    ) -> bool {
        let mut changed = false;
        for (slot, held) in materials::held(&self.controls, owner)
            .into_iter()
            .enumerate()
        {
            if let Some(id) = held
                && changes
                    .iter()
                    .any(|&(Control(k, item, _), value)| k == 23 && item == id && value == 0)
            {
                changes.push((Control(24, owner.0 as i32, slot as i32), 0));
                changed = true;
            }
        }
        changed
    }
    pub(in crate::server) fn publish_hands(&self, id: Identity, peers: &mut [Peer]) {
        let frame = self.material_equipment(id);
        for p in peers {
            if p.active().is_some() {
                p.notify(frame.clone());
            }
        }
    }
    pub(in crate::server) fn material_equipment(&self, id: Identity) -> Vec<u8> {
        equipment_frame(id, materials::held(&self.controls, id.owner), Some(&self.pack.items), |item| {
            self.storage.hand_group(item)
        })
    }
    pub(in crate::server) fn after_vehicle_exit(&self, id: Identity) -> Vec<u8> {
        match &self.inventory {
            Some(inventory) => inventory.equipment(id),
            None => self.material_equipment(id),
        }
    }
    pub(in crate::server) fn announce_hands(&self, id: Identity, recipient: &mut Peer) {
        if self.inventory.is_none() && self.pack.items.radios.is_some() {
            let frame = self.frequencies(id);
            if frame.len() > 9 {
                recipient.notify(frame);
            }
        }
        let worn = clothing::bags(&self.controls, id.owner);
        if worn.iter().any(Option::is_some)
            && let Some(profile) = &self.records[&id.owner].profile
            && let Some(frame) = self.clothing_frame(id, &profile.body, worn)
        {
            recipient.notify(frame);
        }
        if let Some(inv) = &self.inventory {
            if inv.held(id.owner) != [None; 2] {
                recipient.notify(inv.equipment(id));
            }
        } else if materials::held(&self.controls, id.owner) != [None; 2] {
            recipient.notify(self.material_equipment(id));
        }
    }
}
impl Inventory {
    pub(super) fn clear_transferred(&mut self, id: Identity, item: i32) -> Option<Vec<u8>> {
        let hands = self.hands.get_mut(&id.owner)?;
        if !hands.contains(&Some(item)) {
            return None;
        }
        for hand in hands {
            if *hand == Some(item) {
                *hand = None
            }
        }
        Some(self.equipment(id))
    }
}
fn read_hand_ids(peer: &crate::server::Peer, mut ids: &[u8]) -> Option<Hands> {
    crate::server::network_frame::ConnectionPlayer::parse(peer, &mut ids)?;
    let ([primary, secondary], []) = ids.as_chunks::<4>() else { return None };
    Some([*primary, *secondary].map(|bytes| match i32::from_be_bytes(bytes) {
        -1 => None,
        id => Some(id),
    }))
}
impl Host<'_> {
    pub(in crate::server) fn equip(&mut self, i: usize, b: &[u8]) -> io::Result<bool> {
        let peer = &mut self.live[i];
        let Some((id, admission)) = peer.inventory_actor(&self.world.app) else {
            return Ok(false);
        };
        let Some(requested) = read_hand_ids(peer, b) else { return Ok(false) };
        let old = match &self.world.inventory {
            Some(inv) => inv.held(id.owner),
            None => materials::held(&self.world.controls, id.owner),
        };
        if old == requested {
            return Ok(true);
        }
        // Reserve room for each possible deactivation before committing C24.
        // A shared two-hand item is released only once.
        let releases = old.iter().enumerate().filter(|&(i, item)| {
            self.world.inventory.is_none() && item.is_some()
                && !requested.contains(item) && !old[..i].contains(item)
        }).count();
        if peer.overflow
            || peer.out.len() + releases.max(1) > MAX_NOTIFICATIONS
            || self.trade.active_for(peer.link)
            || peer.transactions.reserves_equipment(old, requested)
            || !meals::delivered(peer)
            || !self.survival.summary(id.owner).is_some_and(|(_, hp)| hp > 0.)
        {
            peer.notify(self.world.after_vehicle_exit(id));
            return Ok(true);
        }
        let Some(inv) = &mut self.world.inventory else {
            let w = &mut self.world;
            if requested.iter().flatten().any(|&item| {
                !peer.known_keys.contains(&item)
                    || !w.storage.equippable(&w.controls, id.owner, item)
            }) {
                peer.notify(w.material_equipment(id));
                return Ok(true);
            }
            let edits: Vec<_> = requested
                .iter()
                .enumerate()
                .filter(|(i, v)| old[*i] != **v)
                .map(|(slot, v)| {
                    (
                        Control(24, id.owner.0 as i32, slot as i32),
                        i64::from(v.unwrap_or_default()),
                    )
                })
                .collect();
            let Some(frames) = w.switch_hands(id, old, requested, edits)? else {
                peer.notify(w.material_equipment(id));
                return Ok(true);
            };
            for frame in frames {
                peer.notify(frame);
            }
            let frame = w.material_equipment(id);
            self.broadcast(i, &frame);
            return Ok(true);
        };
        // Correct only the sender on invalid ownership. Valid changes go
        // only to observers; the stock owner has already equipped locally.
        if requested
            .iter()
            .flatten()
            .any(|&item| inv.hand_item(id.owner, item).is_none())
        {
            peer.notify(inv.equipment(id));
            return Ok(true);
        }
        self.world
            .app
            .equip_items(&admission, id.owner, &inv.locations, requested)
            .map_err(|e| io::Error::other(format!("hand commit: {e:?}")))?;
        inv.hands.insert(id.owner, requested);
        let frame = inv.equipment(id);
        self.broadcast(i, &frame);
        Ok(true)
    }
}
