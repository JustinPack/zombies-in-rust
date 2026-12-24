//! Persist the interval ending at a cold-storage transition. A quote only
//! computes images. The successful inventory commit writes both words and
//! the ownership change together.
use super::*;
use food::Climate;

// The low 13 slot bits select a compartment. Each remaining positive
// ordinal starts an interval, and a second write closes that same interval.
const OPEN: u32 = u32::MAX;
const SLOT: i32 = 8191;

pub(super) fn restore_supply(s: &mut Storage, c: &Controls) -> io::Result<()> {
    for (key @ Control(k, xy, slot), value) in c.entries() {
        if k != 82 {
            continue;
        }
        let site = s
            .cold_power
            .get(&Control(82, xy, slot & SLOT))
            .ok_or_else(invalid)?;
        let log = &mut s.cooling.get_mut(site).ok_or_else(invalid)?.intervals;
        let on = f32::from_bits((value >> 32) as u32);
        let off = (value as u32 != OPEN).then(|| f32::from_bits(value as u32));
        if slot < 0
            || (slot >> 13) as usize != log.len()
            || c.revision(key) != 1 + i64::from(off.is_some())
            || !(0.0..=2e8).contains(&on)
            || off.is_some_and(|v| !(on..=2e8).contains(&v))
            || log
                .last()
                .is_some_and(|&(_, end)| end.is_none_or(|t| t > on))
        {
            return Err(invalid());
        }
        log.push((on, off));
    }
    Ok(())
}

impl Host<'_> {
    // Sample the effective supply rather than individual engines. Switching
    // between two overlapping generators leaves an interval uninterrupted.
    pub(super) fn observe_cold_power(&mut self) -> io::Result<()> {
        let w = &mut self.world;
        if w.clock.grid() || w.storage.cold_power.is_empty() {
            return Ok(());
        }
        let now = w.clock.food_time().1;
        let mut changes = Vec::new();
        let mut intervals = Vec::new();
        for (&Control(_, xy, slot), &location) in &w.storage.cold_power {
            let unit = w.storage.cooling.get(&location).ok_or_else(invalid)?;
            let count = unit.intervals.len();
            let tail = unit.intervals.last().copied();
            let powered = w.power.appliance(unit.tile, false);
            let (index, start, end) = match (tail, powered) {
                (Some((on, None)), false) => (count - 1, on, Some(now.max(on))),
                (Some((_, None)), true) | (_, false) => continue,
                (Some((_, Some(last))), true) => (count, now.max(last), None),
                (None, true) => (0, now, None),
            };
            if index > (i32::MAX >> 13) as usize {
                return Err(invalid());
            }
            let key = Control(82, xy, slot | ((index as i32) << 13));
            let word =
                (i64::from(start.to_bits()) << 32) | i64::from(end.map_or(OPEN, f32::to_bits));
            changes.push((key, word));
            intervals.push((location, index, start, end));
        }
        if changes.is_empty() || !w.controls.try_set_many(w.app.store(), &changes)? {
            return Ok(());
        }
        for (location, index, start, end) in intervals {
            let log = &mut w
                .storage
                .cooling
                .get_mut(&location)
                .ok_or_else(invalid)?
                .intervals;
            if index == log.len() {
                log.push((start, end));
            } else {
                log[index].1 = end;
            }
        }
        Ok(())
    }
}

pub(super) struct Unit {
    pub intervals: Vec<(f32, Option<f32>)>,
    pub initial: (bool, bool),
    pub tile: Tile,
    pub freezer: bool,
    pub factor: f32,
}
impl Unit {
    pub(super) fn climate(&self, w: &WorldHost<'_>) -> Climate {
        Climate {
            freezer: self.freezer,
            powered: w.power.appliance(self.tile, w.clock.grid()),
            factor: self.factor,
        }
    }
}
impl Storage {
    pub(in crate::server) fn observed_food(
        &self,
        w: &WorldHost<'_>,
        key: Option<u16>,
        food: Food,
    ) -> (Food, bool) {
        if !food.thermal {
            return (food.aged(&w.clock), false);
        }
        if let Some(oven) = self.hot_site(w, key) {
            return (food.in_oven(&w.clock, oven), false);
        }
        let source = self.cold_site(key);
        let unit = source.map(|u| u.climate(w));
        let freezing = unit.is_some_and(|u| u.powered && u.freezer);
        let supply = source.map_or(&[][..], |u| u.intervals.as_slice());
        (food.advance(&w.clock, unit, supply), freezing)
    }

    pub(in crate::server::inventory) fn loot_climate(
        &self,
        w: &WorldHost<'_>,
        site: loot::Site,
    ) -> Option<Climate> {
        let freezer = match site.kind {
            "fridge" => false,
            "freezer" => true,
            _ => return None,
        };
        // FridgeFactor belongs to the world. Power is local to this tile.
        let factor = self.cooling.first_key_value()?.1.factor;
        Some(
            Unit {
                freezer,
                tile: site.tile,
                factor,
                initial: (false, false),
                intervals: Vec::new(),
            }
            .climate(w),
        )
    }
    pub(super) fn cold_site(&self, key: Option<u16>) -> Option<&Unit> {
        self.cooling.get(&self.site(key?)?.location())
    }
    pub(in crate::server) fn cold_snapshot(
        &self,
        w: &WorldHost<'_>,
        key: u16,
    ) -> Option<(bool, f32)> {
        let unit = self.cold_site(Some(key))?.climate(w);
        Some((unit.powered, unit.heat(&w.clock)))
    }
}

pub(super) fn words(id: i32, f: Food) -> [(Control, i64); 2] {
    let pair = |a: f32, b: f32| (i64::from(a.to_bits()) << 32) | i64::from(b.to_bits());
    let progress = if f.frozen {
        -f.freezing_time
    } else {
        f.freezing_time
    };
    [
        (Control(62, id, 0), pair(f.age, f.last)),
        (Control(63, id, 0), pair(f.heat, progress)),
    ]
}

pub(super) fn spawn(
    w: &WorldHost<'_>,
    item: &mut Stored,
    unit: Climate,
    edits: &mut Vec<(Control, i64)>,
) -> Option<()> {
    let state = w.pack.items.describe(&item.group[8..])?;
    let original = state.food.filter(|f| f.thermal)?;
    let mut meal = original.auto_cold(&w.clock, unit);
    // Spoilage rolls and respawn can deliberately override the initial age.
    meal.age = original.age;
    item.portion(&state, meal)?;
    edits.extend(words(item.control.1, meal));
    Some(())
}

pub(super) fn transition(
    w: &WorldHost<'_>,
    item: &mut Stored,
    prior: Option<&Unit>,
    edits: &mut BTreeMap<Control, i64>,
    q: &mut transfer::Quote,
) -> Option<bool> {
    let Control(23, id, kind) = item.control else {
        return Some(false);
    };
    if kind < food::FOOD || item.bag.is_some() {
        return Some(false);
    }
    let state = w.pack.items.describe(&item.group[8..])?;
    let climate = prior.map(|unit| unit.climate(w));
    let supply = prior.map_or(&[][..], |u| u.intervals.as_slice());
    let old = state.food.filter(|f| f.thermal)?;
    // A nested serving may have changed without moving its outer bag.
    // Include its own revisions in both the quote and commit plans.
    for key in [item.control, Control(28, id, 0), Control(88, id, 0)] {
        q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
    }
    let meal = old.advance(&w.clock, climate, supply);
    if meal.pending_bake().is_some() {
        // The expiry worker must publish the new physical
        // identity before a quote can bind a transfer.
        return None;
    }
    item.portion(&state, meal)?;
    for (key, value) in heater::progress(w, id, old, meal) {
        if edits.insert(key, value).is_some() {
            return None;
        }
    }
    for (key, value) in words(id, meal) {
        if edits.insert(key, value).is_some() {
            return None;
        }
        q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
    }
    Some(true)
}

// A package and its newly opened servings start on the same clock.
// Revision one is immutable until a later inventory or temperature
// operation advances C62 and C63 together.
pub(super) fn verify_opening(c: &Controls, id: i32, start: Food, source: Food) -> io::Result<()> {
    let current = saved_food(c, id, start).ok_or_else(invalid)?;
    if start.last < source.last || current.last < start.last
        || c.revision(Control(62, id, 0)) == 1 && words(id, start).iter()
            .any(|(key, value)| c.get(*key) != Some(*value))
    { return Err(invalid()); }
    Ok(())
}

pub(super) fn saved_food(c: &Controls, id: i32, mut meal: Food) -> Option<Food> {
    let age = Control(62, id, 0);
    let heat = Control(63, id, 0);
    if !meal.thermal || c.revision(age) != c.revision(heat) { return None; }
    let prior = meal.age;
    let value = c.get(age)?;
    let temp = c.get(heat)?;
    meal.age = f32::from_bits((value >> 32) as u32);
    meal.last = f32::from_bits(value as u32);
    meal.frozen_update = meal.last;
    meal.heat = f32::from_bits((temp >> 32) as u32);
    let progress = f32::from_bits(temp as u32);
    meal.freezing_time = progress.abs();
    meal.frozen = progress.is_sign_negative();
    (meal.age >= prior && meal.last >= 0. && meal.valid()).then_some(meal)
}

pub(super) fn restore(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    for (key @ Control(k, id, slot), _) in c.entries() {
        if !matches!(k, 62 | 63) {
            continue;
        }
        let age = Control(62, id, 0);
        let heat = Control(63, id, 0);
        if slot != 0 || c.revision(age) != c.revision(heat) || c.revision(key) < 1 {
            return Err(invalid());
        }
        if k == 63 {
            continue;
        }
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let meal = state.food.and_then(|f| saved_food(c, id, f)).ok_or_else(invalid)?;
        item.portion(&state, meal).ok_or_else(invalid)?;
    }
    Ok(())
}

pub(super) fn validate_locations(storage: &Storage, c: &Controls) -> io::Result<()> {
    for (Control(k, id, kind), v) in c.entries() {
        if k == 62 {
            // An implicit child can be cooled by transferring a complete
            // original bag. Its parent must be one of the recomposed images.
            let item = storage.materials.get(&id).ok_or_else(invalid)?;
            if c.get(item.control).is_none()
                && storage
                    .parents
                    .get(&id)
                    .is_none_or(|&p| c.get(bags::marker(p)).is_none())
            {
                return Err(invalid());
            }
        }
        if k == 23
            && kind >= food::FOOD
            && v.checked_neg()
                .is_some_and(|place| storage.cooling.contains_key(&place))
            && c.get(Control(62, id, 0)).is_none()
        {
            return Err(invalid());
        }
    }
    Ok(())
}
