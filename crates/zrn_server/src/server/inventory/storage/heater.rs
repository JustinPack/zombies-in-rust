//! An oven switch commits the end of the preceding temperature interval
//! with the machine state. Between switches the clock and receipts suffice
//! to project both occupants and empty preheated appliances.
use super::*;
use food::Oven;

fn permitted(defs: &Definitions, item: &Stored, microwave: bool) -> Option<Food> {
    let Control(23, _, kind) = item.control else {
        return None;
    };
    if kind < food::FOOD || item.bag.is_some() {
        return None;
    }
    let state = defs.describe(&item.group[8..])?;
    let f = state.food?;
    if !f.thermal
        || !f.oven
        || !f.cookable
        || f.cant_eat && !f.preserves && !f.baking_batch()
        || f.opening_recipe.is_some()
        || f.melt.is_some()
        || microwave
            && (f.canned || state.definition.tags.iter().any(|t| t == "base:hasmetal")
            // A first microwave penalty sets two absolute quantities. A
            // partial origin cannot be re-scaled against that new baseline.
            || f.bad_in_microwave && !f.cooked && !f.burnt && f.hunger != f.base)
    {
        return None;
    }
    Some(f)
}

pub(super) fn packed(f: Food) -> i64 {
    (i64::from(f.cooking_time.to_bits()) << 32)
        | i64::from(f.last_cook_minute)
        | (i64::from(f.cooked) << 8)
        | (i64::from(f.burnt) << 9)
        | (i64::from(f.cooked_in_microwave) << 10)
}

pub(super) fn progress(w: &WorldHost<'_>, id: i32, old: Food, f: Food) -> Vec<(Control, i64)> {
    if packed(old) == packed(f) {
        return Vec::new();
    }
    let mut edits = vec![(Control(88, id, 0), packed(f))];
    if (old.unhappy != f.unhappy || old.boredom != f.boredom || old.thirst != f.thirst)
        && w.controls.get(Control(28, id, 0)).is_some()
    {
        edits.extend(portions::portion_edits(id, Some(f)));
    }
    edits
}

// Generation flags can only be written by the original distribution
// transaction. Later heat exposure is replayed separately from this image.
pub(super) fn cooked_origins(
    c: &Controls,
    origins: &BTreeMap<i32, i64>,
) -> io::Result<Vec<(i32, i64)>> {
    let mut result = Vec::new();
    for (key @ Control(k, id, slot), flags) in c.entries() {
        if k != 90 {
            continue;
        }
        if slot != 0
            || !(1..=3).contains(&flags)
            || c.revision(key) != 1
            || !origins.contains_key(&id)
            || c.revision(Control(29, id, 0)) != 1
        {
            return Err(invalid());
        }
        result.push((id, flags));
    }
    Ok(result)
}

pub(super) fn restore_origins(
    storage: &mut Storage,
    defs: &Definitions,
    cooked: Vec<(i32, i64)>,
) -> io::Result<()> {
    for (id, flags) in cooked {
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let mut meal = permitted(defs, item, false).ok_or_else(invalid)?;
        if flags & 1 != 0 {
            meal.spawn_cooked(false);
        }
        if flags & 2 != 0 {
            meal.spawn_cooked(true);
        }
        meal.preserve_contents();
        let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        item.portion(&state, meal).ok_or_else(invalid)?;
    }
    Ok(())
}

pub(super) fn restore(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    let microwaves = storage.cookers.values().any(|&m| m);
    let stoves = storage.cookers.values().any(|&m| !m);
    for (key @ Control(k, id, slot), value) in c.entries() {
        if k == 89 {
            let heat = f32::from_bits((value >> 32) as u32);
            let at = f32::from_bits(value as u32);
            if !storage.cookers.contains_key(&Control(16, id, slot))
                || c.get(Control(13, id, slot)).is_none()
                || c.revision(key) != c.revision(Control(13, id, slot))
                || !(0.0..=300.).contains(&heat)
                || !(0.0..=2e8).contains(&at)
            {
                return Err(invalid());
            }
        } else if k == 88 {
            let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
            let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
            let mut f = state.food.ok_or_else(invalid)?;
            let microwave = value & (1 << 10) != 0;
            let time = f32::from_bits((value >> 32) as u32);
            // A zero-duration cooked flag can come from a
            // normal temperature update on a pre-baked item.
            let prepared = f.prepared
                && value == ((1 << 8) | (i64::from(f.cooked_in_microwave) << 10));
            if slot != 0
                || time <= 0. && !prepared
                || time < f.cooking_time
                || c.get(item.control).is_none()
                || c.revision(Control(62, id, 0)) < c.revision(key)
                || permitted(defs, item, microwave).is_none()
                || !prepared && f.cooking_time == 0.
                    && ((microwave && !microwaves)
                        || (!stoves && (f.canned || f.cant_eat || !microwaves
                            || state.definition.tags.iter().any(|tag| tag == "base:hasmetal"))))
            {
                return Err(invalid());
            }
            f.cooking_time = time;
            f.last_cook_minute = (value & 63) as i32;
            if f.bake_into.is_some() {
                // The old item is still at its factory age
                // until cold::restore replays the heat record.
                let age = c.get(Control(62, id, 0)).ok_or_else(invalid)?;
                let cooked_at = f32::from_bits((age >> 32) as u32);
                if !(f.age..=1e9).contains(&cooked_at) {
                    return Err(invalid());
                }
                f.age = cooked_at;
            }
            f.update_prepared();
            f.finish_cooking(microwave);
            if f.bake_into.is_some()
                && f.pending_bake().is_some() != c.get(Control(74, id, 0)).is_some()
            {
                return Err(invalid());
            }
            // A later cool interval can set cooked again without
            // clearing burnt or changing the last heated minute.
            if f.burnt && value & (1 << 8) != 0 {
                f.update_prepared();
            }
            if packed(f) != value {
                return Err(invalid());
            }
            item.portion(&state, f).ok_or_else(invalid)?;
        }
    }
    Ok(())
}

pub(super) fn validate_locations(s: &Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    for site in &s.sites {
        let marker @ Control(_, xy, slot) = site.marker();
        let Some(&microwave) = s.cookers.get(&marker) else {
            continue;
        };
        let last = c
            .get(Control(89, xy, slot))
            .map(|v| f32::from_bits(v as u32));
        if last.is_some() != c.get(Control(13, xy, slot)).is_some() {
            return Err(invalid());
        }
        for (&id, item) in &site.items {
            let food = permitted(defs, item, microwave).ok_or_else(invalid)?;
            if !site.looted
                || c.get(Control(62, id, 0)).is_none()
                || c.get(item.control) != Some(-site.location())
                || last.is_some_and(|at| food.last < at)
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

impl Storage {
    fn oven(&self, w: &WorldHost<'_>, site: &BoxSite) -> Option<Oven> {
        let marker @ Control(_, xy, slot) = site.marker();
        let microwave = *self.cookers.get(&marker)?;
        let (on, limit) = w.oven_setting((site.tile, site.slot), microwave)?;
        let receipt = w.controls.get(Control(89, xy, slot)).unwrap_or(0);
        Some(Oven {
            microwave,
            on,
            limit,
            initial: f32::from_bits((receipt >> 32) as u32),
            at: f32::from_bits(receipt as u32),
        })
    }
    pub(super) fn hot_site(&self, w: &WorldHost<'_>, key: Option<u16>) -> Option<Oven> {
        self.oven(w, self.site(key?)?)
    }
    pub(in crate::server) fn cooker_snapshot(
        &self,
        w: &WorldHost<'_>,
        key: u16,
    ) -> Option<(bool, bool, f32)> {
        let site = self.site(key)?;
        let oven = self.oven(w, site)?;
        let powered = w.power.appliance(site.tile, w.clock.grid());
        let degrees = if powered {
            oven.degrees(w.clock.food_time().1, w.clock.food_climate().2)
        } else {
            0.
        };
        Some((oven.microwave, powered, (degrees + 100.) / 100.))
    }
    pub(super) fn heat_transfer(
        &self,
        w: &WorldHost<'_>,
        from: Option<u16>,
        to: Option<u16>,
        item: &mut Stored,
        edits: &mut BTreeMap<Control, i64>,
        q: &mut transfer::Quote,
    ) -> Option<bool> {
        let mut changed = false;
        for (out, key) in [(true, from), (false, to)] {
            let Some(key) = key else { continue };
            let site = self.site(key)?;
            let marker @ Control(_, xy, slot) = site.marker();
            if !self.cookers.contains_key(&marker) {
                continue;
            }
            let machine = Control(13, xy, slot);
            q.stamps
                .push(Stamp::Issued(machine, w.controls.revision(machine)));
            let unit = self.oven(w, site)?;
            let old = permitted(&w.pack.items, item, unit.microwave)?;
            changed = true;
            if out {
                let id = item.control.1;
                let receipt = Control(88, id, 0);
                q.stamps
                    .push(Stamp::Issued(receipt, w.controls.revision(receipt)));
                let f = old.in_oven(&w.clock, unit);
                if f.pending_bake().is_some() {
                    return None;
                }
                let state = w.pack.items.describe(&item.group[8..])?;
                item.portion(&state, f)?;
                for (key, value) in progress(w, id, old, f) {
                    if edits.insert(key, value).is_some() {
                        return None;
                    }
                }
            }
        }
        Some(changed)
    }
}

#[derive(Default)]
pub(in crate::server) struct Cooking {
    occupants: BTreeMap<u16, BTreeMap<i32, Stored>>,
    replacements: Vec<SiteReplacement>,
    pages: Pages,
}
impl Storage {
    pub(in crate::server) fn before_oven_change(
        &self,
        w: &WorldHost<'_>,
        changes: impl Iterator<Item = (Tile, u8)>,
        rows: &mut Vec<(Control, i64)>,
    ) -> io::Result<Cooking> {
        let mut plan = Cooking::default();
        if self.cookers.is_empty() || w.inventory.is_some() {
            return Ok(plan);
        }
        let now = w.clock.food_time().1;
        let reserved: BTreeSet<_> = rows.iter()
            .filter_map(|(key, _)| (key.0 == 25).then_some(key.1)).collect();
        let mut ids = self.available_ids(&w.controls).filter(|id| !reserved.contains(id));
        for ((x, y, z), slot) in changes {
            let wire = wire::furniture((x, y, z as i8), i16::from(slot), 0);
            let Some(key) = self.lookup(&wire) else {
                continue;
            };
            let site = self.site(key).ok_or_else(invalid)?;
            let Some(unit) = self.oven(w, site) else {
                continue;
            };
            let Control(_, xy, index) = site.marker();
            let degrees = unit.degrees(now, w.clock.food_climate().2);
            let word = (i64::from(degrees.to_bits()) << 32) | i64::from(now.to_bits());
            rows.push((Control(89, xy, index), word));
            if site.items.is_empty() {
                continue;
            }
            let mut occupants = site.items.clone();
            let mut replaced = false;
            for (&id, item) in &site.items {
                let state = w
                    .pack
                    .items
                    .describe(&item.group[8..])
                    .ok_or_else(invalid)?;
                let old = state.food.ok_or_else(invalid)?;
                let f = old.in_oven(&w.clock, unit);
                if f.pending_bake().is_some() {
                    let new = ids.next().ok_or_else(invalid)?;
                    let result = spoilage::baked(
                        w, item, -site.location(), f, new, unit.microwave,
                    ).ok_or_else(invalid)?;
                    let (_, baked) = result.replacement.ok_or_else(invalid)?;
                    if occupants.remove(&id).is_none() || occupants.insert(new, baked).is_some() {
                        return Err(invalid());
                    }
                    plan.replacements.push(SiteReplacement {
                        key, previous: site.view.clone(), from: id, to: new,
                    });
                    rows.extend(result.edits);
                    replaced = true;
                    continue;
                }
                occupants.get_mut(&id).ok_or_else(invalid)?
                    .portion(&state, f).ok_or_else(invalid)?;
                rows.extend(cold::words(id, f));
                rows.extend(progress(w, id, old, f));
            }
            if replaced && let Some(edit) = site.excess_edit(&w.controls, &occupants, false)
                .ok_or_else(invalid)?
            {
                rows.push(edit);
            }
            site.stage(key, &occupants, true, site.looted, &mut plan.pages);
            plan.occupants.insert(key, occupants);
        }
        if plan
            .pages
            .iter()
            .any(|(&coord, page)| !w.map.storage_fits(coord, page))
        {
            return Err(invalid());
        }
        Ok(plan)
    }
}
impl Cooking {
    pub(in crate::server) fn install(self, w: &mut WorldHost<'_>, peers: &mut [Peer]) {
        if self.occupants.is_empty() {
            return;
        }
        let keys: Vec<_> = self.occupants.keys().copied().collect();
        for (key, items) in self.occupants {
            for (&id, item) in &items {
                w.storage.materials.insert(id, item.clone());
            }
            w.storage.sites[usize::from(key - FIRST)].items = items;
        }
        for (coord, page) in self.pages {
            w.storage.install_page(&mut w.map, coord, page);
        }
        for p in peers {
            if p.active().is_some() {
                w.storage.publish_site_frames(
                    p, keys.iter().copied(), None, floor::GroundDelta::default(),
                    &self.replacements,
                );
            }
        }
    }
}
