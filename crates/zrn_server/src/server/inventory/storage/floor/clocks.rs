//! Ground clocks retain the same physical ID, slot and placement serial
//! through a setting change. Subscribers with older split pages receive a
//! settings delta, while fresh downloads see the updated class-6 image.
use super::super::alarms::{self, Now};
use super::*;
use definitions::Alarm;

pub(super) fn frame((x, y, z): Tile, id: i32, a: Alarm, stop: bool) -> Vec<u8> {
    let mut bytes = crate::server::network_frame::PacketKind::SyncWorldAlarmClock.start_packet();
    bytes.extend(x.to_be_bytes());
    bytes.extend(y.to_be_bytes());
    bytes.push(z as i8 as u8);
    alarms::payload(&mut bytes, id, a, stop);
    bytes
}

impl Ground {
    pub(in crate::server::inventory::storage) fn original_clocks(&self) -> BTreeSet<i32> {
        self.0
            .values()
            .flat_map(|list| list.values())
            .flat_map(|pile| pile.items.values())
            .filter(|m| m.revision == 0 && m.alarm.is_some())
            .map(|m| m.id)
            .collect()
    }

    fn visible_clock(&self, p: &Peer, tile: Tile, id: i32) -> Option<Alarm> {
        let pile = self.0.get(&coord(tile))?.get(&tile)?;
        let seen = p.downloads.seen_ground.get(&tile)?;
        if !Arc::ptr_eq(seen, &pile.view) {
            return None;
        }
        let member = pile.items.values().find(|m| m.id == id)?;
        Some(member.alarm?.0)
    }
}

impl Host<'_> {
    // Stage all clock changes for one square in one page and one commit.
    fn save_ground_clocks(&mut self, tile: Tile, changes: &[(i32, Alarm)]) -> io::Result<bool> {
        let w = &mut self.world;
        let xy = coord(tile);
        let mut pile = w
            .storage
            .ground
            .0
            .get(&xy)
            .and_then(|list| list.get(&tile))
            .ok_or_else(invalid)?
            .clone();
        let mut edits = Vec::with_capacity(changes.len());
        let mut items = Vec::with_capacity(changes.len());
        for &(id, a) in changes {
            let member = pile
                .items
                .values_mut()
                .find(|m| m.id == id)
                .ok_or_else(invalid)?;
            let (_, radius) = member.alarm.ok_or_else(invalid)?;
            if w.controls.get(member.item.control)
                != (member.revision != 0).then_some(-location(tile))
                || w.storage.parents.contains_key(&id)
                || w.storage
                    .materials
                    .get(&id)
                    .is_none_or(|item| item.group != member.item.group)
            {
                return Err(invalid());
            }
            let mut item = member.item.clone();
            alarms::rewrite(&w.pack.items, &mut item, a).ok_or_else(invalid)?;
            member.replace(&item);
            member.alarm = Some((a, radius));
            edits.push((alarms::key(id), a.pack()));
            items.push((id, item));
        }
        let mut pages = Pages::new();
        pile.stage_pile(tile, &mut pages).ok_or_else(invalid)?;
        let page = pages.remove(&xy).ok_or_else(invalid)?;
        if !w.map.storage_fits(xy, &page) || !w.controls.try_set_many(w.app.store(), &edits)? {
            return Ok(false);
        }
        w.storage.materials.extend(items);
        w.storage
            .ground
            .0
            .get_mut(&xy)
            .expect("staged ground square")
            .insert(tile, pile);
        w.storage.install_page(&mut w.map, xy, page);
        for peer in &mut self.live {
            if peer.active().is_some() {
                let updates = w
                    .storage
                    .ground
                    .publish(peer, &[tile], None, &w.storage.materials);
                for packet in updates {
                    peer.notify(packet);
                }
            }
        }
        Ok(true)
    }

    pub(in crate::server) fn world_alarm(
        &mut self,
        i: usize,
        b: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let [x0, x1, x2, x3, y0, y1, y2, y3, z, body @ ..] = b else {
            return Ok(false);
        };
        let tile = (
            i32::from_be_bytes([*x0, *x1, *x2, *x3]),
            i32::from_be_bytes([*y0, *y1, *y2, *y3]),
            i32::from(*z as i8),
        );
        let Some((id, intent)) = alarms::request(body) else {
            return Ok(false);
        };
        let peer = &self.live[i];
        let Some((who, position, _)) = self.world.viewer(peer) else {
            return Ok(false);
        };
        let here = position.tile();
        if self.world.inventory.is_some()
            || peer.overflow
            || self.trade.active_for(peer.link)
            || self.fleet.occupied(peer.link).is_some()
            || peer.transactions.busy()
            || self
                .survival
                .summary(who.owner)
                .is_none_or(|(_, hp)| hp <= 0.)
            || here.0.abs_diff(tile.0) > 1
            || here.1.abs_diff(tile.1) > 1
            || !reachable(&self.world, peer, here, tile)
            || self
                .live
                .iter()
                .any(|p| p.transactions.reserves_floor(tile))
            || peer
                .out
                .iter()
                .any(|f| matches!(f.as_slice(), [134, 0, 129 | 132 | 141, ..]))
        {
            return Ok(false);
        }
        let Some(prior) = self.world.storage.ground.visible_clock(peer, tile, id) else {
            return Ok(false);
        };
        if ms < peer.alarm_until {
            return Ok(true);
        }
        self.live[i].alarm_until = ms.saturating_add(100);
        let a = Now::current(&self.world).setting(prior, intent);
        if a == prior || !self.save_ground_clocks(tile, &[(id, a)])? {
            self.live[i].notify(frame(tile, id, prior, false));
        }
        Ok(true)
    }

    pub(in crate::server::inventory::storage) fn ground_alarms(
        &mut self,
        now: Now,
        ms: u64,
    ) -> io::Result<()> {
        let tiles: Vec<_> = self
            .world
            .storage
            .ground
            .2
            .iter()
            .copied()
            .filter(|&tile| {
                self.live
                    .iter()
                    .any(|p| p.active().is_some() && p.downloads.ground_visible(coord(tile)))
            })
            .collect();
        for tile in tiles {
            let mut changes = Vec::new();
            let mut radius = 0;
            let pile = &self.world.storage.ground.0[&coord(tile)][&tile];
            for member in pile.items.values() {
                let Some((prior, range)) = member.alarm else {
                    continue;
                };
                let next = now.update(prior);
                if next != prior {
                    changes.push((member.id, next));
                }
                if next.since >= 0. {
                    radius = radius.max(range);
                }
            }
            if !changes.is_empty() && !self.save_ground_clocks(tile, &changes)? {
                continue;
            }
            if radius > 0 {
                self.population.hear(tile, radius, ms);
            }
        }
        Ok(())
    }
}
