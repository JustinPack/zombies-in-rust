//! A single before-image for every participant, even when a request swaps
//! contents between several boxes. No intermediate player ownership.
use super::super::transfer::{Quote, Reservations};
use super::*;

#[derive(Default)]
pub(in crate::server::inventory) struct Changes {
    sites: BTreeMap<u16, BTreeMap<i32, Stored>>,
    looted: BTreeSet<u16>,
    edits: BTreeMap<Control, i64>,
    pages: Pages,
    removed: Vec<i32>,
    hands: bool,
    outfit: Option<Vec<u8>>,
    bags: bags::Plan,
    ground: floor::Plan,
    vehicles: BTreeMap<u16, cargo::Image>,
}
impl Changes {
    pub(in crate::server::inventory) fn prepare(
        w: &WorldHost<'_>,
        p: &Peer,
        r: &Batch,
        other: &Reservations,
        reserved: &BTreeSet<Tile>,
        fleet: &crate::server::fleet::Fleet,
        organizing: i8,
        q: &mut Quote,
    ) -> Option<Self> {
        let owner = p.active()?.owner;
        let seat = fleet.occupied(p.link);
        let who = owner.0 as i32;
        let mut change = Self::default();
        let mut personal = issued(w, owner);
        let worn = personal.worn;
        let hands = materials::held(&w.controls, owner);
        if seat.is_some()
            && r.legs.iter().any(|leg| {
                leg.source_floor.is_some()
                    || leg.dest_floor.is_some()
                    || leg.source_world.is_some()
                    || leg.dest_world.is_some()
            })
        {
            return None;
        }
        if change.ground.bind(w, p, r, reserved, q).is_none() {
            eprintln!("Changes denied: reason=ground_bind");
            return None;
        }
        if change.bags.bind(w, p, r, &mut change.edits, q).is_none() {
            eprintln!("Changes denied: reason=bags_bind");
            return None;
        }
        for &leg in &r.legs {
            for key in [leg.from, leg.to].into_iter().flatten() {
                if change.sites.contains_key(&key) {
                    continue;
                }
                let Some(s) = w.storage.site(key) else {
                    eprintln!("Changes denied: reason=site_missing key={key}");
                    return None;
                };
                let accessible = match &s.vehicle {
                    Some(part) => part.access(s.tile, p, w, seat),
                    None => seat.is_none() && s.access(key, p, w),
                };
                if !p.downloads.received_chunk((s.tile.0 / 8, s.tile.1 / 8)) {
                    eprintln!("Changes denied: reason=chunk_not_received key={key} tile={:?}", s.tile);
                    return None;
                }
                if !accessible {
                    eprintln!("Changes denied: reason=inaccessible key={key} tile={:?}", s.tile);
                    return None;
                }
                // A preflight may name an unrolled site but cannot reserve
                // or commit it. The host must fill and plan again first.
                if s.distribution.is_some() && !s.rolled {
                    q.explorations.insert(key);
                }
                change.sites.insert(key, s.items.clone());
            }
            let mut item = if let Some(id) = leg.source_bag {
                match change.bags.take(&w.storage, id, leg.item) {
                    Some(v) => v,
                    None => {
                        eprintln!("Changes denied: reason=bag_take_failed bag={} item={}", id, leg.item);
                        return None;
                    }
                }
            } else if let Some(key) = leg.from {
                change.looted.insert(key);
                let site_items = match change.sites.get_mut(&key) {
                    Some(items) => items,
                    None => {
                        eprintln!("Changes denied: reason=site_not_bound key={key} item={}", leg.item);
                        return None;
                    }
                };
                match site_items.remove(&leg.item) {
                    Some(removed) => removed,
                    None => {
                        let have: Vec<i32> = site_items.keys().copied().collect();
                        eprintln!("Changes denied: reason=item_not_in_site key={key} item={} in_site={} have={have:?}", leg.item, site_items.len());
                        return None;
                    }
                }
            } else if leg.source_floor.is_some() {
                let Some(&tile) = q.floor_claims.get(&leg.item) else {
                    eprintln!("Changes denied: reason=no_floor_claim item={}", leg.item);
                    return None;
                };
                match change.ground.take(tile, leg.item, &mut change.edits) {
                    Some(v) => v,
                    None => {
                        eprintln!("Changes denied: reason=ground_take_failed tile={tile:?} item={}", leg.item);
                        return None;
                    }
                }
            } else {
                if !p.known_keys.contains(&leg.item) {
                    eprintln!("Changes denied: reason=unknown_key item={}", leg.item);
                    return None;
                }
                if let Some(slot) = personal.worn.iter().position(|&id| id == Some(leg.item)) {
                    // The ordinary transfer and floor drop both detach
                    // equipment in the same commit as the location change.
                    let (actual, _, _, _) =
                        w.storage
                            .wearable_bag(&w.pack.items, &w.controls, owner, leg.item)?;
                    if actual != slot {
                        return None;
                    }
                    let key = Control(56, who, slot as i32);
                    q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
                    change.edits.insert(key, 0);
                    personal.worn[slot] = None;
                }
                let Some(token) = personal
                    .iter()
                    .find_map(|(&t, (id, _))| (*id == leg.item).then_some(t))
                else {
                    eprintln!("Changes denied: reason=item_not_personal item={}", leg.item);
                    return None;
                };
                let (_, group) = match personal.remove(&token) {
                    Some(pair) => pair,
                    None => {
                        eprintln!("Changes denied: reason=personal_remove_failed item={}", leg.item);
                        return None;
                    }
                };
                let control = match token {
                    Issued::Material(id, kind, _) | Issued::Bag(id, kind, ..) => {
                        Control(23, id, kind)
                    }
                    Issued::Key(code) => Control(15, code, w.serial(code, who) as i32),
                    Issued::Sheet(id) => Control(12, id, 0),
                    Issued::Part(id, battery) => Control(18, id, battery.into()),
                };
                for (slot, held) in hands.iter().enumerate() {
                    if *held == Some(leg.item) {
                        let hand = Control(24, who, slot as i32);
                        q.stamps
                            .push(Stamp::Issued(hand, w.controls.revision(hand)));
                        change.hands = true;
                        change.edits.insert(hand, 0);
                    }
                }
                change.removed.push(leg.item);
                Stored {
                    token,
                    group,
                    control,
                    bag: w
                        .storage
                        .materials
                        .get(&leg.item)
                        .and_then(|s| s.bag.clone()),
                }
            };
            if w.pack.items.is_animal(item.group.get(8..)?)
                && (leg.dest_bag.is_some()
                    || leg.to.is_some()
                    || leg.source_bag.is_some()
                    || leg.from.is_some())
            {
                return None;
            }
            let prior = w.storage.cold_site(leg.from);
            let heating =
                w.storage
                    .heat_transfer(w, leg.from, leg.to, &mut item, &mut change.edits, q)?;
            // Settle the old environment while every ancestor still points
            // at the source. Even ambient-to-ambient moves can carry food
            // that is thawing or still cooking from an earlier visit.
            let settle = w.pack.items.cooling.is_some()
                && (item.bag.is_some()
                    || matches!(item.control, Control(23, _, k) if k >= food::FOOD));
            if settle || heating || prior.is_some() || w.storage.cold_site(leg.to).is_some() {
                change
                    .bags
                    .temperature(w, leg.item, &mut item, prior, &mut change.edits, q)?;
            }
            let location = if let Some(id) = leg.dest_bag {
                change.bags.put(&w.pack.items, id, &item)?
            } else if let Some(k) = leg.to {
                let s = w.storage.site(k)?;
                if !s.writable()
                    || !s.accepts_deposit(&w.pack, &item)
                    || change
                        .sites
                        .get_mut(&k)?
                        .insert(leg.item, item.clone())
                        .is_some()
                {
                    return None;
                }
                s.location()
            } else if leg.dest_floor.is_some() {
                let tile = *q.floor_claims.get(&leg.item)?;
                change
                    .ground
                    .put(w, tile, leg.item, &item, &mut change.edits)?
            } else {
                if seat.is_some() && !capacity::seated_pickup(&w.pack.items, &item) {
                    return None;
                }
                if q.incoming
                    .insert(item.token, (leg.item, item.group.clone()))
                    .is_some()
                {
                    return None;
                }
                0
            };
            let weight = item.weight();
            let actual = if let Issued::Bag(id, kind, ..) = item.token {
                let marker = Control(26, id, 0);
                q.stamps
                    .push(Stamp::Issued(marker, w.controls.revision(marker)));
                materials::weight(kind)
            } else {
                weight
            };
            let registry = u16::from_be_bytes(item.group.get(8..10)?.try_into().ok()?);
            let (actual, pickup_weight) = w.pack.items.transfer_weights(registry, actual, weight);
            let prior_fill = if leg.from.is_none()
                && leg.source_bag.is_none()
                && leg.source_floor.is_none()
                && leg.dest_world.is_none()
                && leg.to.is_none()
                && let Some(id) = leg.dest_bag
            {
                let (used, limit) = w.storage.fill(id)?;
                if limit == 0 {
                    return None;
                }
                Some((used, limit))
            } else {
                None
            };
            q.include(leg, weight, pickup_weight, actual.min(3000), registry, prior_fill);
            if let Some(k) = leg.to {
                q.reserved.get_mut(&k)?.bytes += item.group.len();
            }
            let key = item.control;
            if key.0 == 23 {
                if radios::powered(&w.controls, leg.item) {
                    return None;
                }
                let radio = Control(81, leg.item, 0);
                if w.controls.get(radio).is_some() {
                    q.stamps
                        .push(Stamp::Issued(radio, w.controls.revision(radio)));
                }
                let charge = Control(33, leg.item, 0);
                if w.controls.get(charge).is_some_and(|v| v & (1 << 20) != 0) {
                    return None;
                }
                q.stamps
                    .push(Stamp::Issued(charge, w.controls.revision(charge)));
                if key.2 >= food::FOOD {
                    let portion = Control(28, leg.item, 0);
                    q.stamps
                        .push(Stamp::Issued(portion, w.controls.revision(portion)));
                }
                let fields = Control(27, leg.item, 0);
                q.stamps
                    .push(Stamp::Issued(fields, w.controls.revision(fields)));
                let pages = Control(35, leg.item, 0);
                q.stamps
                    .push(Stamp::Issued(pages, w.controls.revision(pages)));
                for k in [54, 55, 70] {
                    let state = Control(k, leg.item, 0);
                    q.stamps
                        .push(Stamp::Issued(state, w.controls.revision(state)));
                }
            }
            q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
            let value = match item.token {
                Issued::Key(code) => {
                    // A building grant represents one serial per player. A
                    // direct inter-box move must not change the actor's grant.
                    if leg.from.is_none() || leg.to.is_none() {
                        let grant = Control(2, code, who);
                        let serial = Control(7, code, who);
                        if (w.controls.get(grant) == Some(1)) != leg.from.is_none()
                            || change.edits.contains_key(&grant)
                        {
                            return None;
                        }
                        change.edits.insert(grant, i64::from(leg.to.is_none()));
                        change
                            .edits
                            .insert(serial, if location == 0 { i64::from(key.2) } else { 0 });
                        q.stamps
                            .push(Stamp::Issued(grant, w.controls.revision(grant)));
                        q.stamps
                            .push(Stamp::Issued(serial, w.controls.revision(serial)));
                    }
                    location
                }
                Issued::Part(id, battery) => {
                    let metadata = w.controls.get(key)? & 0xff_ffff;
                    let holder = if location == 0 { i64::from(who) } else { 65 };
                    change
                        .edits
                        .insert(Control(20, id, battery.into()), location);
                    (holder << 24) | metadata
                }
                Issued::Material(..) | Issued::Bag(..) | Issued::Sheet(_) => {
                    if location == 0 {
                        i64::from(who)
                    } else {
                        -location
                    }
                }
            };
            if change.edits.insert(key, value).is_some() {
                return None;
            }
        }
        change.bags.finish(
            &w.storage,
            &mut personal,
            &mut change.ground,
            &mut change.sites,
            organizing,
            &mut change.edits,
        )?;
        change.ground.stage(&mut change.pages)?;
        // Check the final destinations, not a series of impossible temporary
        // states. Other admissions cannot borrow space until a removal commits.
        for (&key, contents) in &change.sites {
            let site = w.storage.site(key)?;
            // Stock Transaction.updateItem marks only the source looted.
            // Retain the previous marker semantics for non-picker sites.
            if !site.looted {
                if site.corpse.is_some() && site.distribution.is_none() || site.vehicle.is_some() {
                    if change.looted.contains(&key)
                        || q.reserved.get(&key).is_some_and(|s| s.count != 0)
                    {
                        change
                            .edits
                            .insert(site.marker(), i64::from(change.looted.contains(&key)));
                    }
                } else if change.looted.contains(&key) || site.distribution.is_none() {
                    change.looted.insert(key);
                    change.edits.insert(site.marker(), 1);
                    if site.zone.is_some() && site.distribution.is_some() {
                        let (checkpoint, value) = site.mark_withdrawal(w)?;
                        change.edits.insert(checkpoint, value);
                    }
                } else if w.controls.get(site.marker()) == Some(0) {
                    let mut progress = site.progress(&w.controls)?;
                    progress.roots = contents.len();
                    change.edits.insert(site.checkpoint(), progress.encode());
                } else {
                    let incoming = q.reserved.get(&key)?.count as i64;
                    let prior = w.controls.get(site.deposits()).unwrap_or(0);
                    change.edits.insert(site.deposits(), prior + incoming);
                }
            }
            let looted = site.looted || change.looted.contains(&key);
            let held = other.get(&key).copied().unwrap_or_default();
            let entering = q.reserved.contains_key(&key);
            let (allowed, first_seat_item) =
                site.receiving_limit(fleet, organizing, held, contents)?;
            if let Some((marker, excess)) = site.excess_edit(
                &w.controls,
                contents,
                entering && (organizing == 1 || first_seat_item),
            )? {
                change.edits.insert(marker, excess);
            }
            if site.vehicle.is_some() {
                let image = site.cargo_image(contents, looted, true)?;
                change.vehicles.insert(key, image);
            } else {
                site.stage(key, contents, true, looted, &mut change.pages);
            }
            if !entering {
                continue;
            }
            if contents.len() + held.count > LIMIT
                || contents
                    .values()
                    .map(|item| item.group.len())
                    .sum::<usize>()
                    + held.bytes
                    > SITE_BYTES
                || !first_seat_item
                    && contents.values().map(Stored::weight).sum::<u64>() + held.weight > allowed
            {
                return None;
            }
        }
        if !change.vehicles.is_empty() {
            w.storage.cargo_fits(&change.vehicles, other)?;
        }
        if change
            .pages
            .iter()
            .any(|(&coord, page)| !w.map.storage_fits(coord, page))
        {
            return None;
        }
        // Other pending pickups reserve capacity but never confer ownership
        // or become valid sources until their own durable commit.
        for (&token, group) in q.incoming.iter().chain(p.transactions.incoming()) {
            if personal.insert(token, group.clone()).is_some() {
                return None;
            }
        }
        let mut counts = [0usize; 3];
        for token in personal.keys() {
            match token {
                Issued::Material(..) | Issued::Bag(..) => counts[0] += 1,
                Issued::Sheet(_) => counts[1] += 1,
                Issued::Part(..) => counts[2] += 1,
                Issued::Key(_) => (),
            }
        }
        if counts[0] > materials::MAX_CARRIED
            || counts[1] > curtains::MAX_SHEETS
            || counts[2] > lamps::MAX_PARTS
        {
            return None;
        }
        let body = &w.records.get(&owner)?.profile.as_ref()?.body;
        if worn != personal.worn {
            change.outfit = Some(w.clothing_frame(p.active()?, body, personal.worn)?);
        }
        let final_hands = hands.map(|slot| slot.filter(|id| !change.removed.contains(id)));
        can_receive(
            body,
            &personal,
            final_hands,
            r.legs
                .iter()
                .any(|l| l.to.is_none() && l.dest_floor.is_none() && l.dest_world.is_none()),
        )?;
        Some(change)
    }
    pub(in crate::server::inventory) fn commit(
        mut self,
        h: &mut Host<'_>,
        i: usize,
    ) -> io::Result<bool> {
        let id = h.live[i].active().ok_or_else(invalid)?;
        let w = &mut h.world;
        if self.sites.keys().any(|&key| {
            w.storage
                .site(key)
                .is_none_or(|s| s.distribution.is_some() && !s.rolled)
        }) {
            return Ok(false);
        }
        if !w
            .controls
            .try_set_many(w.app.store(), &self.edits.into_iter().collect::<Vec<_>>())?
        {
            return Ok(false);
        }
        self.bags.apply(&mut w.storage);
        let ground = self.ground.apply(&mut w.storage.ground);
        let changed: Vec<_> = self.sites.keys().copied().collect();
        for (key, items) in self.sites {
            let s = &mut w.storage.sites[usize::from(key - FIRST)];
            if let Some(body) = &mut s.corpse {
                body.retire_links(&s.items, &items);
            }
            if let Some(image) = self.vehicles.remove(&key) {
                s.install_cargo(image);
            }
            s.items = items;
            if !s.looted && s.zone.is_some() && s.rolled && self.looted.contains(&key) {
                w.storage.respawn.pending.push_back(key);
            }
            s.looted |= self.looted.contains(&key);
        }
        for (coord, page) in self.pages {
            w.storage.install_page(&mut w.map, coord, page);
        }
        if let Some(frame) = &self.outfit {
            for peer in &mut h.live {
                if peer.active().is_some() {
                    peer.notify(frame.clone());
                }
            }
        }
        // Private removals before public additions, then private additions
        // after world removals. Never expose a second location for an ID.
        self.bags
            .removals(&mut h.live[i], Some(id.online()), &w.storage);
        trade::delta(&mut h.live[i], id.online(), &self.removed, &[]);
        h.live[i]
            .known_keys
            .retain(|key| !self.removed.contains(key));
        for peer in &mut h.live {
            if peer.active().is_some() {
                self.bags.removals(peer, None, &w.storage);
            let floor_delta = w
                    .storage
                    .ground
                .stage_delta(peer, &ground, &w.storage.materials);
w.storage.publish_site_frames(peer, changed.iter().copied(), None, floor_delta, &[]);
                self.bags.additions(peer, None, &w.storage);
            }
        }
        self.bags
            .additions(&mut h.live[i], Some(id.online()), &w.storage);
        w.sync_issued(&mut h.live[i]);
        if self.hands {
            w.publish_hands(id, &mut h.live);
        } else if self
            .bags
            .updates_hands(materials::held(&w.controls, id.owner))
        {
            // The owner already has the child deltas. Other players only
            // received an equipment image and need a replacement now.
            let frame = w.material_equipment(id);
            h.broadcast(i, &frame);
        }
        if self.outfit.is_some() {
            h.script_player_event(id, "OnClothingUpdated");
        }
        Ok(true)
    }
}
