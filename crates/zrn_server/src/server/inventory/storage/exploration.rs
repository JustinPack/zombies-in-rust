//! A successful draw (including zero results) belongs to a physical site,
//! not a session. The looted flag records a later withdrawal independently.
use super::*;
use factory::{END_CREATED, FIRST_CREATED};

impl BoxSite {
    pub(super) fn exploration(&self) -> Control {
        let Control(_, xy, slot) = self.marker();
        Control(31, xy, slot)
    }
}
// Two procedural choices, item count and first allocation offset. A single
// draw gets consecutive free IDs, skipping the same immutable source IDs as
// the factory. Nothing is rerolled when a world wakes or a player reconnects.
// The one-based offset needs 19 bits, including the final creation ID.
// Keep the two list IDs and the low count byte in their original slots.
// Counts above 255 use the spare positive bits 59..62 in both 31 and 40.
const OFFSET_MASK: i64 = (1 << 19) - 1;
const _: () = assert!((END_CREATED - FIRST_CREATED) as i64 <= OFFSET_MASK);
fn receipt(lists: [u16; 2], items: &BTreeMap<i32, Stored>, assigned: &[i32]) -> io::Result<i64> {
    if items.len() > LIMIT || !items.keys().eq(assigned) {
        return Err(invalid());
    }
    let count = items.len() as i64;
    let first = items.keys().next().map_or(0, |&id| id - FIRST_CREATED + 1);
    Ok(((count >> 8) << 59)
        | (i64::from(first) << 40)
        | ((count & 255) << 32)
        | (i64::from(lists[1]) << 16)
        | i64::from(lists[0]))
}
fn read_receipt(bits: i64) -> Option<([u16; 2], usize, i32)> {
    let lists = [bits as u16, (bits >> 16) as u16];
    let first = ((bits >> 40) & OFFSET_MASK) as i32;
    let count = (((bits >> 59) << 8) | ((bits >> 32) & 255)) as usize;
    (bits >= 0
        && count <= LIMIT
        && first <= END_CREATED - FIRST_CREATED
        && (count == 0) == (first == 0))
        .then_some((lists, count, first))
}
fn account(counts: &mut loot::Counts, site: loot::Site, lists: [u16; 2]) {
    if let Some(room) = site.room {
        for id in lists.into_iter().filter(|&n| n != 0) {
            *counts.entry((room, id)).or_default() += 1;
        }
    }
}
pub(in crate::server) struct FillView<'a> {
    pub sprite_id: Option<u32>,
    pub overlay: Option<&'a str>,
    pub room_id: Option<u64>,
    pub room: Option<&'a str>,
    pub building: Option<Vec<&'a str>>,
    pub intensity: Option<u8>,
    pub kind: &'static str,
    pub tile: Tile,
    pub slot: u8,
    pub compartment: u8,
    pub explored: bool,
    pub looted: bool,
    pub contents: InventoryView<'a>,
}
impl Storage {
    // The creation cursor only advances. When the entire immutable source
    // set would still leave room for one maximum draw, defer the actual ID
    // walk until the picker knows how many records it needs.
    fn draw_limit(&self, c: &Controls) -> usize {
        let first = c.last_creation().map_or(FIRST_CREATED, |id| id + 1);
        if (END_CREATED - first) as usize >= LIMIT + self.source_ids.len() {
            LIMIT
        } else {
            self.available_ids(c).take(LIMIT).count()
        }
    }
    // Called only after the receipt and every item's location are durable.
    // A script cannot retain a reference into the mutable site directory.
    pub(in crate::server) fn filled_container<'a>(
        &'a self,
        pack: &'a Prepared,
        key: u16,
    ) -> Option<FillView<'a>> {
        self.site(key).filter(|s| s.rolled)?.distribution?;
        self.snapshot_site(pack, key)
    }

    // Reading the other side of a refrigerator does not explore it,
    // produce a receipt, schedule a roll or fire another callback.
    pub(in crate::server) fn other_compartment<'a>(
        &'a self,
        pack: &'a Prepared,
        key: u16,
    ) -> Option<(u16, FillView<'a>)> {
        self.cold_site(Some(key))?;
        let site = self.site(key)?;
        let (x, y, z) = site.tile;
        let addr = wire::furniture(
            (x, y, z as i8),
            i16::from(site.slot),
            i16::from(site.compartment ^ 1),
        );
        let other = self.lookup(&addr)?;
        self.cold_site(Some(other))?;
        Some((other, self.snapshot_site(pack, other)?))
    }

    fn snapshot_site<'a>(&'a self, pack: &'a Prepared, key: u16) -> Option<FillView<'a>> {
        let site = self.site(key).filter(|s| s.writable())?;
        let unit = self.cold_site(Some(key));
        let kind = if let Some(source) = site.distribution {
            source.kind
        } else if unit?.freezer {
            "freezer"
        } else {
            "fridge"
        };
        let mut items = Vec::new();
        for item in site.items.values() {
            self.snapshot_item(&pack.items, &item.group[8..], None, &mut items)?;
        }
        let load = site.items.values().map(Stored::weight).sum::<u64>() as f32 / 1000.;
        Some(FillView {
            sprite_id: site.sprite_id,
            overlay: site.view.overlay.as_deref(),
            room_id: site.distribution.and_then(|s| s.room),
            room: site
                .distribution
                .and_then(|s| s.room)
                .and_then(|id| pack.room_geometry.room_name(id)),
            building: site
                .distribution
                .and_then(|s| s.room)
                .and_then(|id| pack.room_geometry.building_room_names(id)),
            intensity: site.distribution.zip(pack.picker.as_ref())
                .map(|(s, picker)| picker.site_intensity(s)),
            kind,
            tile: site.tile,
            slot: site.slot,
            compartment: site.compartment,
            explored: site.rolled || site.looted || unit.is_some_and(|u| u.initial.0),
            looted: site.looted || (!site.rolled && unit.is_some_and(|u| u.initial.1)),
            contents: InventoryView {
                items,
                hands: [None; 2],
                worn: 0,
                worn_bags: Default::default(),
                capacity: (site.effective_limit(0) / 1000) as u32,
                load,
                contents: load,
            },
        })
    }
    pub(super) fn restore_exploration(
        &mut self,
        pack: &Prepared,
        c: &Controls,
    ) -> io::Result<(BTreeMap<i32, i64>, BTreeSet<i32>)> {
        let mut origins = BTreeMap::new();
        let mut untouched = BTreeSet::new();
        // Limit temporary origin records to the actual number of factory
        // records. Other kinds of creation need not have a loot receipt.
        let mut available = 0usize;
        let mut receipts = BTreeMap::new();
        for (key, value) in c.entries() {
            match key.0 {
                25 => available += 1,
                31 | 40 => {
                    receipts.insert(key, value);
                }
                _ => {}
            }
        }
        for (index, site) in self.sites.iter_mut().enumerate() {
            let Some(source) = site.distribution else {
                continue;
            };
            if !receipts.contains_key(&site.exploration()) {
                if site.looted {
                    // Populated sites touched before first-fill support have
                    // no receipt. Keep them outside the picker permanently.
                    if !site.populated() || site.zone.is_some() || site.corpse.is_some() {
                        return Err(invalid());
                    }
                    site.distribution = None;
                }
                continue;
            }
            let picker = pack.picker.as_ref().ok_or_else(invalid)?;
            let progress = site.progress(c).ok_or_else(invalid)?;
            if c.get(site.checkpoint()).is_some() {
                let interval = picker.respawn().ok_or_else(invalid)?.interval;
                let hour = progress.window.saturating_sub(7);
                if site.zone.is_none()
                    || c.revision(site.checkpoint()) <= i64::from(progress.draws)
                    || progress.window != 0 && (hour < interval || hour % interval != 0)
                    || progress.draws > hour / interval
                    // A final expired root can leave a refill empty but
                    // unlooted. Storage verifies its exact removal receipt.
                    || site.looted && progress.roots != 0
                    || !site.looted && progress.roots == 0 && c.get(site.marker()) != Some(0)
                {
                    return Err(invalid());
                }
            } else if site.zone.is_some() && c.get(site.marker()).is_some() {
                return Err(invalid());
            }
            let mut successes = 0i64;
            let mut last_id = FIRST_CREATED - 1;
            for draw in 0..=progress.draws {
                let key = site.draw_key(draw);
                let bits = receipts.remove(&key).ok_or_else(invalid)?;
                let (lists, n, first) = read_receipt(bits).ok_or_else(invalid)?;
                let pristine = !site.looted && draw == progress.draws;
                if c.revision(key) != 1
                    || bits != 0 && site.corpse.as_ref().is_some_and(|b| b.skeleton)
                    || draw > 0 && pristine && n == 0
                    || !picker.accepts_lists(&pack.room_geometry, source, lists)
                {
                    return Err(invalid());
                }
                if n != 0 {
                    available = available.checked_sub(n).ok_or_else(invalid)?;
                    successes += i64::from(draw > 0);
                    let start = FIRST_CREATED + first - 1;
                    if start <= last_id || self.source_ids.contains(&start) {
                        return Err(invalid());
                    }
                    let mut ids = (start..END_CREATED).filter(|id| !self.source_ids.contains(id));
                    for _ in 0..n {
                        let id = ids.next().ok_or_else(invalid)?;
                        if let Some(parent) = c.get(Control(72, id, 0)) {
                            let parent = i32::try_from(parent).map_err(|_| invalid())?;
                            if site.corpse.is_none()
                                || site
                                    .items
                                    .get(&parent)
                                    .and_then(|item| item.bag_table(picker, &pack.items))
                                    .is_none()
                            {
                                return Err(invalid());
                            }
                        }
                        // Factory recovery checks parents precede children.
                        // Their lower bound is the start of this exact draw,
                        // even for two rolls of the same physical container.
                        if origins.insert(id, site.location()).is_some()
                            || c.get(Control(42, id, 0))
                                .is_some_and(|n| !picker.admits_issue(source, n))
                            || c.get(Control(32, id, 0))
                                .is_some_and(|p| p < i64::from(start))
                        {
                            return Err(invalid());
                        }
                        if pristine {
                            untouched.insert(id);
                        }
                        last_id = id;
                    }
                }
                account(&mut self.counts, source, lists);
            }
            if c.revision(site.marker()) != 2 * successes + i64::from(site.looted) {
                return Err(invalid());
            }
            if site.looted && site.zone.is_some() {
                self.respawn.pending.push_back(FIRST + index as u16);
            }
            site.rolled = true;
        }
        self.respawn.restore(&self.sites, c)?;
        if !receipts.is_empty() {
            return Err(invalid());
        }
        Ok((origins, untouched))
    }
}
impl Host<'_> {
    pub(in crate::server) fn explore_furniture(
        &mut self,
        index: usize,
        input: &[u8],
        pos: Position,
    ) -> io::Result<PacketOutcome> {
        let address = match wire::container_request(input, pos) {
            Ok(Some(address)) => address,
            Ok(None) => return Ok(PacketOutcome::Stale),
            Err(reason) => {
                eprintln!("Refused RequestItemsForContainer: {reason}");
                return Ok(PacketOutcome::Malformed);
            }
        };
        let key = match address {
            Address::Furniture(tile, object, compartment) =>
                self.world.storage.lookup(&wire::furniture(tile, object, compartment)),
            Address::Corpse(tile, slot) => self.world.storage.lookup_corpse(tile, slot),
            _ => return Ok(PacketOutcome::Stale),
        };
        let Some(key) = key else {
            return Ok(PacketOutcome::Stale);
        };
        Ok(PacketOutcome::from_valid(self.explore_site(index, key)?))
    }
    pub(in crate::server::inventory) fn explore_site(
        &mut self,
        index: usize,
        key: u16,
    ) -> io::Result<bool> {
        let w = &mut self.world;
        let p = &self.live[index];
        let site = w.storage.site(key).ok_or_else(invalid)?;
        if site.distribution.is_none() {
            return Ok(true);
        }
        let coord = (site.tile.0 / 8, site.tile.1 / 8);
        // Each bail-out names its gate: an exploration that silently
        // returns Ok(true) leaves the client with an empty container and
        // no server-side trace.
        let denied = if site.rolled {
            Some("already_rolled")
        } else if p.overflow {
            Some("overflow")
        } else if p.out.len() >= MAX_NOTIFICATIONS {
            Some("out_full")
        } else if self.fleet.occupied(p.link).is_some() {
            Some("seated")
        } else if !p.downloads.received_chunk(coord) {
            Some("chunk_not_received")
        } else if !site.access(key, p, w) {
            Some("access")
        } else if !p
            .active()
            .and_then(|id| self.survival.summary(id.owner))
            .is_some_and(|(_, hp)| hp > 0.)
        {
            Some("dead")
        } else {
            None
        };
        if let Some(reason) = denied {
            eprintln!(
                "Explore denied: key={key} site={:?} reason={reason}",
                site.tile
            );
            return Ok(true);
        }
        self.fill_site(key, None)
    }
    pub(super) fn fill_site(
        &mut self,
        key: u16,
        refill: Option<respawn::Progress>,
    ) -> io::Result<bool> {
        let w = &mut self.world;
        let site = w.storage.site(key).ok_or_else(invalid)?;
        let source = site.distribution.ok_or_else(invalid)?;
        let coord = (site.tile.0 / 8, site.tile.1 / 8);
        let marker = site.draw_key(refill.map_or(0, |p| p.draws));
        if !site.writable()
            || site.rolled != refill.is_some()
            || site.looted != refill.is_some()
            || w.controls.get(marker).is_some()
        {
            return Err(invalid());
        }
        let picker = w.pack.picker.as_ref().ok_or_else(invalid)?;
        let occupied = site.items.values().map(Stored::weight).sum::<u64>();
        let capacity = site.effective_limit(0).saturating_sub(occupied);
        let slots = LIMIT - site.items.len();
        let skeleton = site.corpse.as_ref().is_some_and(|b| b.skeleton);
        let previous = match &site.corpse {
            Some(body) => body.original_bags(w, picker, site).ok_or_else(invalid)?,
            None => Vec::new(),
        };
        let limit = w.storage.draw_limit(&w.controls);
        if !skeleton && limit == 0 && capacity != 0 && (slots != 0 || !previous.is_empty()) {
            return Ok(true);
        }
        let draw = if skeleton {
            loot::Draw::default()
        } else {
            picker.draw(
                w,
                source,
                &w.storage.counts,
                &w.storage.features,
                capacity,
                limit,
                slots,
                &previous,
            )?
        };
        let free: Vec<_> = w
            .storage
            .available_ids(&w.controls)
            .take(draw.items.len())
            .collect();
        let mut items = BTreeMap::new();
        let mut parents = BTreeMap::new();
        let mut edits = Vec::new();
        let hour = w.clock.food_time().1;
        let climate = w
            .storage
            .cooling
            .get(&site.location())
            .map(|c| c.climate(w));
        let mut new_tapes = BTreeSet::new();
        for (n, mut spawn) in draw.items.into_iter().enumerate() {
            let id = *free.get(n).ok_or_else(invalid)?;
            if let Some(parent) = spawn.parent {
                let parent = match parent {
                    loot::Parent::Generated(index) => *free[..n].get(index).ok_or_else(invalid)?,
                    loot::Parent::Original(id) => id,
                };
                parents.insert(id, parent);
            } else if refill.is_some() {
                // LootRespawn resets only newly added top-level items.
                spawn.age = 0.;
                if let Some(meal) = &mut spawn.remaining {
                    meal.age = 0.;
                }
            }
            let Some((mut item, condition)) = factory::instantiate_rolled(
                &w.pack.items,
                spawn.registry,
                id,
                spawn.condition,
                hour,
                spawn.age,
                spawn.issue,
                spawn.fluid,
                true,
                spawn.alarm,
                spawn.padlock,
                spawn.radio,
                spawn.recording,
                spawn.appearance,
            ) else {
                return Ok(true);
            };
            edits.push((
                Control(25, id, i32::from(spawn.registry)),
                i64::from(condition),
            ));
            if let Some(issue) = spawn.issue {
                edits.push((Control(42, id, 0), issue));
            }
            if let Some(fluid) = spawn.fluid {
                edits.push((Control(53, id, 0), fluid));
            }
            if let Some(a) = spawn.alarm {
                edits.push((Control(71, id, 0), a.pack()));
            }
            if let Some(serial) = spawn.padlock {
                edits.push((Control(118, id, 0), i64::from(serial) + 1));
            }
            if let Some(index) = spawn.appearance {
                edits.push((Control(120, id, 0), i64::from(index) + 1));
            }
            if w.pack.items.loot_definition(spawn.registry).is_some_and(|d| d.cosmetic_slot().is_some()) {
                edits.push((Control(119, id, 0), i64::from(hour.to_bits()) + 1));
            }
            if let Some(draw) = spawn.radio {
                edits.push((Control(80, id, 0), draw));
            }
            if let Some(index) = spawn.recording {
                if w.pack.items.home_index(index)
                    && (w.storage.home_tapes.contains(&index) || !new_tapes.insert(index))
                {
                    return Err(invalid());
                }
                edits.push((Control(100, id, 0), i64::from(index) + 1));
            }
            if let Some(uses) = spawn.uses {
                drain::stage(&w.pack.items, &mut item, uses, &mut edits).ok_or_else(invalid)?;
            }
            if item.control.2 >= food::FOOD {
                let time = (i64::from(spawn.age.to_bits()) << 32) | i64::from(hour.to_bits());
                edits.push((Control(29, id, 0), time));
                if let Some(mut meal) = spawn.remaining {
                    // Portion values come from the roll; the time baseline
                    // must match the factory image restored from control 29.
                    meal.last = hour;
                    meal.frozen_update = hour;
                    let state = w
                        .pack
                        .items
                        .describe(&item.group[8..])
                        .ok_or_else(invalid)?;
                    item.portion(&state, meal).ok_or_else(invalid)?;
                    if meal.hunger != meal.base {
                        edits.extend(portions::portion_edits(id, Some(meal)));
                    }
                    if meal.cooked || meal.burnt {
                        let flags = i64::from(meal.cooked) | (i64::from(meal.burnt) << 1);
                        edits.push((Control(90, id, 0), flags));
                    }
                }
                if let Some(unit) = climate {
                    cold::spawn(w, &mut item, unit, &mut edits).ok_or_else(invalid)?;
                }
            }
            items.insert(id, item);
        }
        let Some(contents) = bags::prepare_loot_bags(
            &w.pack.items,
            &mut items,
            &parents,
            site,
            &w.storage.materials,
            &mut edits,
        ) else {
            return Ok(true);
        };
        if contents.len() > LIMIT
            || contents.values().map(Stored::weight).sum::<u64>() > occupied + capacity
        {
            return Ok(true);
        }
        if !items.is_empty() && contents.values().map(|s| s.group.len()).sum::<usize>() > SITE_BYTES
        {
            return Ok(true);
        }
        let looted = refill.is_some() && items.is_empty();
        if let Some(mut state) = refill {
            if !looted {
                state.roots = contents.len();
                edits.push((site.marker(), 0));
            }
            edits.push((site.checkpoint(), state.encode()));
        }
        let mut pages = Pages::new();
        site.stage(key, &contents, true, looted, &mut pages);
        let page = pages.remove(&coord).ok_or_else(invalid)?;
        edits.push((marker, receipt(draw.lists, &items, &free)?));
        if !w.map.storage_fits(coord, &page) || !w.controls.try_set_many(w.app.store(), &edits)? {
            return Ok(true);
        }

        w.storage.home_tapes.extend(new_tapes);
        for item in items.values() {
            w.storage
                .spawns
                .record(u16::from_be_bytes([item.group[8], item.group[9]]));
        }
        w.storage.materials.extend(items);
        for bag in &previous {
            w.storage
                .materials
                .insert(bag.id, contents[&bag.id].clone());
        }
        w.storage.parents.extend(parents);
        let site = &mut w.storage.sites[usize::from(key - FIRST)];
        site.items = contents;
        site.rolled = true;
        site.looted = looted;
        account(&mut w.storage.counts, source, draw.lists);
        w.storage.install_page(&mut w.map, coord, page);
        for peer in &mut self.live {
            if peer.active().is_some() {
                w.storage.publish_sites(peer, [key], None);
            }
        }
        if !skeleton {
            self.script_fill_container(
                key,
                draw.bag_fills.iter().map(|(parent, distribution)| {
                    let id = match *parent {
                        loot::Parent::Generated(index) => free[index],
                        loot::Parent::Original(id) => -id,
                    };
                    (id, distribution.as_deref())
                }),
            );
        }
        Ok(true)
    }
}
