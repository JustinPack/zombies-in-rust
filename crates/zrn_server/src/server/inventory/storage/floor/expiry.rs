//! An expired floor root retires its own placement. A replacement is a
//! new class-6 member at the old local coordinates, with its own ID, age
//! and insertion order. Never overwrite an object in a subscriber's slot.
use super::*;

#[derive(Default)]
pub(super) struct FoodQueue {
    tiles: BTreeSet<Tile>,
    after: Option<Tile>,
}
impl FoodQueue {
    pub(super) fn update(&mut self, tile: Tile, pile: &Pile, materials: &BTreeMap<i32, Stored>) {
        fn contains_food(item: &Stored, records: &BTreeMap<i32, Stored>) -> bool {
            item.control.2 >= food::FOOD
                || item.bag.as_ref().is_some_and(|bag| {
                    bag.contents().any(|id| {
                        records
                            .get(&id)
                            .is_some_and(|child| contains_food(child, records))
                    })
                })
        }
        if pile
            .items
            .values()
            .any(|m| contains_food(&m.item, materials))
        {
            self.tiles.insert(tile);
        } else {
            self.tiles.remove(&tile);
        }
    }
    fn batch(&mut self) -> Vec<Tile> {
        use std::ops::Bound::{Excluded, Unbounded};
        let start = self.after.map_or(Unbounded, Excluded);
        let tiles: Vec<_> = self
            .tiles
            .range((start, Unbounded))
            .chain(self.tiles.iter())
            .take(self.tiles.len().min(64))
            .copied()
            .collect();
        self.after = tiles.last().copied();
        tiles
    }
}

fn saved_slot(id: i32) -> Control {
    Control(86, id, 0)
}
fn saved_drop(id: i32) -> Control {
    Control(87, id, 0)
}

fn drying_tile(place: i64) -> Option<Tile> {
    if !on_ground(place) { return None; }
    let payload = -place - GROUND;
    let z = (((payload >> 30) as i32 + 32) & 63) - 32;
    let tile = (((payload >> 15) & 32767) as i32, (payload & 32767) as i32, z);
    (-location(tile) == place).then_some(tile)
}

impl Storage {
    // Validate prior occurrences before the ordinary restoration pass
    // removes retired originals from the raw source projection.
    pub(super) fn validate_floor_expiry(&self, map: &Map, c: &Controls) -> io::Result<()> {
        for (key @ Control(kind, id, slot), place) in c.entries() {
            if kind == 124 && slot == 0 {
                let tile = drying_tile(place).ok_or_else(invalid)?;
                let item = self.materials.get(&id).ok_or_else(invalid)?;
                if map.floor_slot(tile).is_none()
                    || c.get(Control(124, id, 1)) == Some(c.revision(placement(id)))
                        && c.get(item.control) != Some(place)
                {
                    return Err(invalid());
                }
            }
            if matches!(kind, 86 | 87) {
                if slot != 0
                    || c.revision(key) != 1
                    || !c
                        .get(Control(75, id, 0))
                        .or_else(|| c.get(Control(76, id, 0)))
                        .or_else(|| c.get(Control(124, id, 2)))
                        .is_some_and(on_ground)
                {
                    return Err(invalid());
                }
                continue;
            }
            let towel = kind == 124 && slot == 2;
            if !(matches!(kind, 75 | 76) || towel) || !on_ground(place) {
                continue;
            }
            let payload = -place - GROUND;
            if payload >> 36 != 0 {
                return Err(invalid());
            }
            let x = ((payload >> 15) & 32767) as i32;
            let y = (payload & 32767) as i32;
            let z = (((payload >> 30) as i32 + 32) & 63) - 32;
            let tile = (x, y, z);
            let slot = map.floor_slot(tile).ok_or_else(invalid)?;
            let original = self
                .ground
                .0
                .get(&coord(tile))
                .and_then(|list| list.get(&tile));
            let old = self.materials.get(&id).ok_or_else(invalid)?;
            if (old.control.2 < food::FOOD) != towel
                || towel && (c.get(Control(121, id, 0)) != Some(0) || c.revision(placement(id)) == 0)
                || old.bag.is_some()
                || self.parents.contains_key(&id)
                || c.get(old.control) != Some(0)
                || slot.initial != 0 && original.is_none()
            {
                return Err(invalid());
            }
            let revision = c.revision(placement(id));
            if revision == 0 {
                if c.revision(old.control) != 1
                    || c.get(saved_slot(id)).is_some()
                    || c.get(saved_drop(id)).is_some()
                    || !original.is_some_and(|p| p.items.values().any(|m| m.id == id))
                {
                    return Err(invalid());
                }
                continue;
            }
            // A dynamic member's live slot and drop words are cleared by
            // take(). Keep their old values as immutable location evidence.
            let prior = c.get(saved_slot(id)).ok_or_else(invalid)?;
            let drop = c.get(saved_drop(id)).ok_or_else(invalid)?;
            let prior_z = (((prior >> 52) as i32 + 32) & 63) - 32;
            if revision < 2
                || revision % 2 != 0
                || c.get(placement(id)) != Some(0)
                || c.get(dropped(id)) != Some(0)
                || prior >> 58 != 0
                || prior_z != z
                || ((prior >> 20) as u32) <= u32::from(slot.initial)
                || (prior & 1023) >= 1000
                || (prior >> 10 & 1023) >= 1000
                || drop >> 32 != payload & 0x3fff_ffff
                || !(0.0..=175_200_024.0).contains(&f32::from_bits(drop as u32))
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

impl Member {
    fn local_offsets(&self) -> [u32; 3] {
        if let Some(pose) = self.pose {
            return [pose.values[0], pose.values[1], pose.values[2]];
        }
        match &self.placement {
            Placement::New { offset, .. } => {
                let [x, y] = offset.map(|v| (f32::from(v) / 1000.).to_bits());
                [x, y, 0]
            }
            Placement::Recorded { offsets, .. } => {
                let words = offsets.as_chunks::<4>().0;
                [words[0], words[1], words[2]].map(|word| {
                    let value = f32::from_be_bytes(word);
                    if value == 0. { 0 } else { value.to_bits() }
                })
            }
        }
    }
}

impl Host<'_> {
    // A wet item on the ground updates only while an authenticated
    // outdoor square is visible. An inactive or reserved square restarts
    // with a zero elapsed interval when it becomes available again.
    pub(in crate::server::inventory::storage) fn tick_ground_towel(
        &mut self, id: i32, place: i64, now: u64,
    ) -> io::Result<()> {
        let tile @ (x, y, z) = drying_tile(place).ok_or_else(invalid)?;
        let xy = coord(tile);
        let w = &mut self.world;
        let previous = w.storage.towels.insert(id, None).flatten();
        if w.power.indoors(tile) != Some(false) || w.power.roofed(tile)
            || !self.live.iter().any(|p| p.active().is_some() && p.downloads.ground_visible(xy))
            || self.live.iter().any(|p| p.transactions.reserves_floor(tile))
        {
            return Ok(());
        }
        let Some(weather) = self.climate.conditions else { return Ok(()) };
        if !(0.0..=1.).contains(&weather.rain) { return Ok(()); }
        let pile = w.storage.ground.0.get(&xy).and_then(|p| p.get(&tile)).ok_or_else(invalid)?;
        let source = pile.items.values().find(|v| v.id == id).ok_or_else(invalid)?;
        if source.revision <= 0 || source.revision != w.controls.revision(placement(id))
            || w.controls.get(source.item.control) != Some(place)
            || w.storage.parents.contains_key(&id)
            || w.storage.materials.get(&id).is_none_or(|v| v.group != source.item.group)
        {
            return Err(invalid());
        }
        let revision = source.revision;
        w.storage.towels.insert(id, Some((place, id, revision, now)));
        let Some((_, _, _, last)) = previous.filter(|&(site, key, serial, _)| {
            site == place && key == id && serial == revision
        }) else { return Ok(()) };
        let elapsed = now.saturating_sub(last).min(6000);
        if elapsed == 0 { return Ok(()); }
        let defs = &w.pack.items;
        let data = source.item.group.get(8..).ok_or_else(invalid)?;
        let state = defs.describe(data).ok_or_else(invalid)?;
        let cooldown = state.wet_cooldown.ok_or_else(invalid)?;
        let timer = Control(121, id, 0);
        if w.controls.get(timer) != Some(i64::from(cooldown.to_bits())) {
            return Err(invalid());
        }
        let multiplier = elapsed as f32 * 0.001 * 0.8 * 60.;
        let mut edits = BTreeMap::new();
        let mut plan = Plan(BTreeMap::from([(tile, pile.clone())]));
        let (key, updated, stats) = if cooldown > multiplier {
            let time = cooldown - multiplier + weather.rain * (4. * multiplier);
            if time == cooldown || !time.is_finite() { return Ok(()); }
            let mut wet = source.item.clone();
            drain::patch_towel(defs, &mut wet, time).ok_or_else(invalid)?;
            let frame = drain::towel_stats(Address::Floor((x, y, z as i8), &[]), id, state.condition, time)
                .ok_or_else(invalid)?;
            let member = plan.0.get_mut(&tile).and_then(|p| p.items.values_mut().find(|m| m.id == id))
                .ok_or_else(invalid)?;
            member.replace(&wet);
            edits.insert(timer, i64::from(time.to_bits()));
            if weather.rain > 0. {
                edits.insert(Control(124, id, 0), place);
                edits.insert(Control(124, id, 1), revision);
            }
            (id, wet, Some(frame))
        } else {
            let reg = u16::from_be_bytes(*data.first_chunk::<2>().ok_or_else(invalid)?);
            let (dry, _) = defs.wet_towel(reg).ok_or_else(invalid)?;
            let Some(new) = w.storage.available_ids(&w.controls).next() else { return Ok(()) };
            let (mut output, maximum) = factory::instantiate(defs, dry, new, None, 0., 0.).ok_or_else(invalid)?;
            if state.favorite {
                let mut preferences = Vec::new();
                fields::inherit_favorite(defs, &mut output, &mut preferences).ok_or_else(invalid)?;
                edits.extend(preferences);
            }
            edits.insert(timer, 0);
            edits.insert(Control(122, id, 0), i64::from(new));
            edits.insert(Control(123, new, 0), i64::from(id));
            edits.insert(Control(124, id, 2), place);
            edits.insert(source.item.control, 0);
            edits.insert(Control(25, new, i32::from(dry)), i64::from(maximum));
            edits.insert(output.control, place);
            edits.insert(saved_slot(id), w.controls.get(placement(id)).ok_or_else(invalid)?);
            edits.insert(saved_drop(id), w.controls.get(dropped(id)).ok_or_else(invalid)?);
            plan.take(tile, id, &mut edits).ok_or_else(invalid)?;
            if plan.put(w, tile, new, &output, &mut edits) != Some(-place) { return Ok(()); }
            let member = plan.0.get_mut(&tile).and_then(|p| p.items.last_entry())
                .map(|entry| entry.into_mut()).ok_or_else(invalid)?;
            if member.id != new { return Err(invalid()); }
            let Some(pose) = member.pose.as_mut() else { return Ok(()) };
            pose.values[..3].copy_from_slice(&source.local_offsets());
            pose.stage(new, member.revision, &mut edits).ok_or_else(invalid)?;
            (new, output, None)
        };
        let mut pages = Pages::new();
        if plan.0[&tile].stage_members(tile, &mut pages, None).is_none() { return Ok(()); }
        let page = pages.remove(&xy).ok_or_else(invalid)?;
        if !w.map.storage_fits(xy, &page)
            || !w.controls.try_set_many(w.app.store(), &edits.into_iter().collect::<Vec<_>>())?
        {
            return Ok(());
        }
        if key != id { w.storage.towels.remove(&id); }
        w.storage.materials.insert(key, updated);
        let tiles = plan.apply(&mut w.storage.ground);
        w.storage.install_page(&mut w.map, xy, page);
        for peer in &mut self.live {
            if peer.active().is_none() || !peer.downloads.ground_visible(xy) { continue; }
            let seen = peer.downloads.seen_ground.get(&tile).is_some_and(|prior| {
                prior.members.contains(&(id, revision))
            });
            for frame in w.storage.ground.publish(peer, &tiles, None, &w.storage.materials) {
                peer.notify(frame);
            }
            if seen && let Some(frame) = &stats { peer.notify(frame.clone()); }
        }
        Ok(())
    }

    pub(in crate::server::inventory::storage) fn expire_ground(
        &mut self,
        budget: usize,
    ) -> io::Result<usize> {
        let mut changes = 0;
        for tile in self.world.storage.ground.3.batch() {
            if changes == budget {
                break;
            }
            let xy = coord(tile);
            if !self
                .live
                .iter()
                .any(|p| p.active().is_some() && p.downloads.ground_visible(xy))
                || self
                    .live
                    .iter()
                    .any(|p| p.transactions.reserves_floor(tile))
            {
                continue;
            }
            let w = &mut self.world;
            let pile = &w.storage.ground.0[&xy][&tile];
            let place = -location(tile);
            let candidate = pile.items.values().find_map(|m| {
                let (_, parent, expiry) = spoilage::candidate(w, m.id, &m.item, place, None)?;
                Some((m, parent, expiry))
            });
            let Some((source, parent, mut expiry)) = candidate else {
                continue;
            };
            let id = source.id;
            if w.controls.get(source.item.control) != (source.revision != 0).then_some(place)
                || w.controls.revision(placement(id)) != source.revision
                || w.storage.parents.contains_key(&id)
                || w.storage
                    .materials
                    .get(&id)
                    .is_none_or(|r| r.group != source.item.group)
            {
                return Err(invalid());
            }
            let mut plan = Plan(BTreeMap::from([(tile, pile.clone())]));
            let mut changed_bag = None;
            let mut replaced_child = None;
            if let Some(parent) = parent {
                // WorldObject addresses name the visible bag. For deeper
                // changes resend its affected direct child as one image.
                if parent != id {
                    let mut cursor = parent;
                    loop {
                        let next = *w.storage.parents.get(&cursor).ok_or_else(invalid)?;
                        if next == id {
                            replaced_child = Some(cursor);
                            break;
                        }
                        cursor = next;
                    }
                }
                let Some((changes, image)) = bags::Plan::expire(
                    w,
                    id,
                    parent,
                    expiry.old,
                    expiry.replacement.as_ref(),
                    &mut expiry.edits,
                ) else {
                    continue;
                };
                plan.replace_bag(tile, id, &image).ok_or_else(invalid)?;
                changed_bag = Some(changes);
            }
            let mut edits: BTreeMap<_, _> = expiry.edits.into_iter().collect();
            if parent.is_none() {
                if source.revision != 0 {
                    edits.insert(
                        saved_slot(id),
                        w.controls.get(placement(id)).ok_or_else(invalid)?,
                    );
                    edits.insert(
                        saved_drop(id),
                        w.controls.get(dropped(id)).ok_or_else(invalid)?,
                    );
                }
                plan.take(tile, id, &mut edits).ok_or_else(invalid)?;
                if let Some((new, item)) = &expiry.replacement {
                    if plan.put(w, tile, *new, item, &mut edits) != Some(-place) {
                        continue;
                    }
                    let m = plan
                        .0
                        .get_mut(&tile)
                        .and_then(|p| p.items.last_entry())
                        .map(|v| v.into_mut())
                        .ok_or_else(invalid)?;
                    if m.id != *new {
                        return Err(invalid());
                    }
                    let Some(pose) = m.pose.as_mut() else {
                        continue;
                    };
                    pose.values[..3].copy_from_slice(&source.local_offsets());
                    pose.stage(*new, m.revision, &mut edits)
                        .ok_or_else(invalid)?;
                }
            }
            let mut pages = Pages::new();
            if plan.0[&tile]
                .stage_members(tile, &mut pages, replaced_child)
                .is_none()
            {
                continue;
            }
            let page = pages.remove(&xy).ok_or_else(invalid)?;
            let edits: Vec<_> = edits.into_iter().collect();
            if !w.map.storage_fits(xy, &page) || !w.controls.try_set_many(w.app.store(), &edits)? {
                continue;
            }
            if let Some(mut bag) = changed_bag {
                bag.apply(&mut w.storage);
            } else if let Some((new, item)) = expiry.replacement {
                w.storage.materials.insert(new, item);
            }
            let tiles = plan.apply(&mut w.storage.ground);
            w.storage.install_page(&mut w.map, xy, page);
            for p in &mut self.live {
                if p.active().is_some() {
                    for frame in w
                        .storage
                        .ground
                        .publish(p, &tiles, None, &w.storage.materials)
                    {
                        p.notify(frame);
                    }
                }
            }
            changes += 1;
        }
        Ok(changes)
    }
}
