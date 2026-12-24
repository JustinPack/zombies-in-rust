//! A melted dessert is a new physical item. A committed replacement consumes
//! its source without marking a container looted or reserving a respawn.
use super::*;

#[derive(Default)]
pub(super) struct Interiors {
    by_child: BTreeMap<i32, (i32, i64)>,
    pub implicit: BTreeMap<i32, i64>,
}
impl Interiors {
    pub(super) fn load(c: &Controls) -> io::Result<Self> {
        let mut result = Self::default();
        for (key @ Control(k, id, root), location) in c.entries() {
            if k != 78 {
                continue;
            }
            if c.revision(key) != 1
                || root <= 0
                || root == id
                || location <= 0
                || c.get(bags::marker(root)) != Some(1)
                || c.get(holder(id))
                    .or_else(|| c.get(Control(76, id, 0)))
                    .is_none_or(|v| v >= -bags::PARENT)
                || result.by_child.insert(id, (root, location)).is_some()
            {
                return Err(invalid());
            }
        }
        Ok(result)
    }
    pub(super) fn check(
        &mut self,
        s: &Storage,
        c: &Controls,
        locations: &HashMap<i64, usize>,
    ) -> io::Result<()> {
        for (&id, &(root, location)) in &self.by_child {
            let site = &s.sites[*locations.get(&location).ok_or_else(invalid)?];
            let outer = s.materials.get(&root).ok_or_else(invalid)?;
            if !s.food_site(site) || outer.bag.is_none() {
                return Err(invalid());
            }
            if c.get(outer.control).is_none() {
                if !site.items.contains_key(&root)
                    || site.corpse.as_ref().is_some_and(|body| body.linked(root))
                {
                    return Err(invalid());
                }
                self.implicit.insert(root, location);
            }
            if let Some(draw) = c.get(Control(77, id, 0))
                && draw > i64::from(site.progress(c).ok_or_else(invalid)?.draws)
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

fn output(id: i32) -> Control {
    Control(74, id, 0)
}
fn holder(id: i32) -> Control {
    Control(75, id, 0)
}

// An implicit original can disappear without a withdrawal. Its very first
// location edit must retire it, with a receipt for this exact container.
// The receipt and the old and new food images are validated separately.
pub(super) fn original_consumed(site: &BoxSite, item: &Stored, c: &Controls) -> bool {
    let Control(23, id, kind) = item.control else {
        return false;
    };
    kind >= food::FOOD
        && c.get(item.control) == Some(0)
        && c.revision(item.control) == 1
        && c.get(holder(id)).or_else(|| c.get(Control(76, id, 0))) == Some(-site.location())
}

// A pristine child still belongs to the exact bag tree in its first-draw
// receipt. Prior bags on a human body are bound by 72 rather than 32.
fn spawned_in(c: &Controls, id: i32, root: i32, place: i64) -> bool {
    let mut cursor = id;
    for _ in 0..bags::DEPTH {
        let generated = c.get(Control(32, cursor, 0));
        let Some(parent) = generated.or_else(|| c.get(Control(72, cursor, 0))) else {
            return false;
        };
        if cursor == id && (-bags::PARENT).checked_sub(parent) != Some(place) {
            return false;
        }
        if parent == i64::from(root) {
            return c.get(Control(32, root, 0)).is_none() && c.get(Control(72, root, 0)).is_none();
        }
        if generated.is_none() || parent <= 0 || parent >= i64::from(cursor) {
            return false;
        }
        cursor = parent as i32;
    }
    false
}

fn nested(storage: &Storage, c: &Controls, item: &Stored, place: i64) -> io::Result<bool> {
    if place > -bags::PARENT {
        return Ok(false);
    }
    let parent = i32::try_from(place.checked_neg().ok_or_else(invalid)? - bags::PARENT)
        .map_err(|_| invalid())?;
    let bag = storage
        .materials
        .get(&parent)
        .and_then(|m| m.bag.as_ref())
        .ok_or_else(invalid)?;
    if c.get(bags::marker(parent)) != Some(1)
        || c.revision(item.control) == 1 && !bag.contents().any(|id| id == item.control.1)
    {
        return Err(invalid());
    }
    Ok(true)
}

pub(super) fn outputs(
    c: &Controls,
    origins: &BTreeMap<i32, i64>,
    untouched: &BTreeSet<i32>,
    interiors: &Interiors,
) -> io::Result<BTreeSet<i32>> {
    let mut ids = BTreeSet::new();
    for (key @ Control(tag, id, slot), v) in c.entries() {
        if matches!(tag, 75 | 76) && untouched.contains(&id) {
            let location = *origins.get(&id).ok_or_else(invalid)?;
            if let Some(&(root, site)) = interiors.by_child.get(&id) {
                if site != location || !spawned_in(c, id, root, v) {
                    return Err(invalid());
                }
            } else if -location != v {
                return Err(invalid());
            }
        }
        if !matches!(tag, 74 | 75) {
            continue;
        }
        if slot != 0
            || c.revision(key) != 1
            || c.get(output(id)).is_none()
            || c.get(holder(id)).is_none()
        {
            return Err(invalid());
        }
        if tag == 74 {
            let new = i32::try_from(v).map_err(|_| invalid())?;
            if !ids.insert(new)
                || new == id
                || origins.contains_key(&new)
                || c.get(Control(46, new, 0)).is_some()
                || c.get(Control(29, new, 0)).is_none()
                || c.get(output(new)).is_some()
            {
                return Err(invalid());
            }
        }
    }
    Ok(ids)
}

// Rebind the unchanged physical slot for a melted original or a root
// from the latest roll. Later legal transfers have their own revisions.
pub(super) fn restore_holders(
    storage: &Storage,
    c: &Controls,
    locations: &HashMap<i64, usize>,
    untouched: &mut BTreeSet<i32>,
    interiors: &Interiors,
) -> io::Result<BTreeSet<i64>> {
    let mut changed: BTreeSet<_> = interiors.implicit.values().copied().collect();
    for (Control(tag, id, _), place) in c.entries() {
        if tag != 75 {
            continue;
        }
        let new = i32::try_from(c.get(output(id)).ok_or_else(invalid)?).map_err(|_| invalid())?;
        let old = storage.materials.get(&id).ok_or_else(invalid)?;
        let item = storage.materials.get(&new).ok_or_else(invalid)?;
        if c.get(old.control) != Some(0)
            || c.revision(item.control) == 1 && c.get(item.control) != Some(place)
            || c.get(Control(45, id, 0)).is_some()
            || c.get(Control(61, id, 0)).is_some()
        {
            return Err(invalid());
        }
        if nested(storage, c, old, place)? {
            if untouched.remove(&id) {
                if c.revision(old.control) != 2 || !interiors.by_child.contains_key(&id) {
                    return Err(invalid());
                }
                untouched.insert(new);
            }
            continue;
        }
        if floor::on_ground(place) {
            if untouched.contains(&id) || c.get(Control(43, new, 0)).is_none() {
                return Err(invalid());
            }
            continue;
        }
        if (1..=64).contains(&place) {
            if c.revision(old.control) < 2 || untouched.contains(&id) {
                return Err(invalid());
            }
            continue;
        }
        let location = place.checked_neg().ok_or_else(invalid)?;
        let site = &storage.sites[*locations.get(&location).ok_or_else(invalid)?];
        if !storage.food_site(site) {
            return Err(invalid());
        }
        changed.insert(location);
        let implicit = c.revision(old.control) == 1;
        if implicit && !site.items.contains_key(&id) {
            return Err(invalid());
        }
        if !site.looted {
            let original = untouched.remove(&id);
            if original
                && (c.revision(old.control) != 2
                    || c.get(Control(32, id, 0)).is_some()
                    || c.get(Control(72, id, 0)).is_some())
            {
                return Err(invalid());
            }
            if (implicit && c.get(site.marker()).is_none()) || original {
                untouched.insert(new);
            }
        }
    }
    Ok(changed)
}

#[derive(Default)]
pub(super) struct Losses {
    counts: BTreeMap<i64, i64>,
    pub deposits: BTreeMap<i64, i64>,
    pub draws: BTreeSet<(i64, u32)>,
}
impl Losses {
    pub(super) fn count(&self, location: i64) -> i64 {
        self.counts.get(&location).copied().unwrap_or_default()
    }
}
pub(super) fn losses(
    storage: &Storage,
    c: &Controls,
    locations: &HashMap<i64, usize>,
    untouched: &mut BTreeSet<i32>,
    interiors: &Interiors,
) -> io::Result<Losses> {
    let mut result = Losses::default();
    for (key @ Control(tag, id, slot), place) in c.entries() {
        if !matches!(tag, 76 | 77) {
            continue;
        }
        if slot != 0
            || c.revision(key) != 1
            || storage.removal_days.is_none()
            || c.get(Control(76, id, 0)).is_none()
        {
            return Err(invalid());
        }
        if tag != 76 {
            continue;
        }
        let item = storage.materials.get(&id).ok_or_else(invalid)?;
        let draw = c
            .get(Control(77, id, 0))
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(invalid)?;
        if c.get(item.control) != Some(0)
            || c.get(Control(62, id, 0)).is_none()
            || [45, 61, 74]
                .into_iter()
                .any(|k| c.get(Control(k, id, 0)).is_some())
        {
            return Err(invalid());
        }
        if nested(storage, c, item, place)? {
            let in_site = interiors.by_child.contains_key(&id);
            if draw != 0 && !in_site
                || untouched.remove(&id) && (!in_site || c.revision(item.control) != 2)
            {
                return Err(invalid());
            }
            continue;
        }
        if floor::on_ground(place) {
            if draw != 0 || untouched.contains(&id) {
                return Err(invalid());
            }
            continue;
        }
        if (1..=64).contains(&place) {
            if draw != 0 || c.revision(item.control) < 2 || untouched.contains(&id) {
                return Err(invalid());
            }
            continue;
        }
        let location = place.checked_neg().ok_or_else(invalid)?;
        let site = &storage.sites[*locations.get(&location).ok_or_else(invalid)?];
        let progress = site.progress(c).ok_or_else(invalid)?;
        if !storage.food_site(site) || draw > progress.draws {
            return Err(invalid());
        }
        *result.counts.entry(location).or_default() += 1;
        result.draws.insert((location, draw));
        let implicit = c.revision(item.control) == 1;
        if implicit && !site.items.contains_key(&id) {
            return Err(invalid());
        }
        if !site.looted {
            let original = untouched.remove(&id);
            if original
                && (c.revision(item.control) != 2
                    || progress.draws != draw
                    || c.get(Control(32, id, 0)).is_some()
                    || c.get(Control(72, id, 0)).is_some())
            {
                return Err(invalid());
            }
            if !implicit && !original && c.get(site.marker()).is_none() {
                *result.deposits.entry(location).or_default() += 1;
            }
        }
    }
    Ok(result)
}

impl Storage {
    pub(super) fn food_site(&self, site: &BoxSite) -> bool {
        site.writable()
            && (site.looted
                || site.rolled
                || site.vehicle.is_some()
                || site.corpse.is_some() && site.distribution.is_none()
                || self.food_sources.contains_key(&site.location()))
    }
    pub(super) fn expired(&self, f: Food) -> bool {
        if f.pending_bake().is_some() {
            return true;
        }
        f.thermal
            && f.rotten < 1_000_000_000
            && f.stage() == 2
            && (f.melt.is_some()
                || self
                    .removal_days
                    .is_some_and(|days| f.age > (f.rotten as u32 + days) as f32))
    }
}

pub(super) fn validate_losses(
    storage: &Storage,
    defs: &Definitions,
    c: &Controls,
) -> io::Result<()> {
    for (Control(tag, id, _), _) in c.entries() {
        if tag != 76 {
            continue;
        }
        let item = storage.materials.get(&id).ok_or_else(invalid)?;
        let meal = defs
            .describe(&item.group[8..])
            .and_then(|s| s.food)
            .ok_or_else(invalid)?;
        if meal.melt.is_some() || meal.pending_bake().is_some() || !storage.expired(meal) {
            return Err(invalid());
        }
    }
    Ok(())
}

fn condition(source: &definitions::ItemState<'_>, target: &definitions::Definition) -> Option<u8> {
    if source.repaired != 0 || source.definition.maximum == 0 {
        return None;
    }
    Some(if source.definition.maximum == target.maximum {
        source.condition
    } else {
        (target.maximum as f32 * (source.condition as f32 / source.definition.maximum as f32)) as u8
    })
}

fn inherit(defs: &Definitions, item: &mut Stored, original: Food) -> Option<()> {
    let state = defs.describe(&item.group[8..])?;
    let mut meal = state.food?;
    if original.base != meal.base || original.melt?.strip_prefix("Base.")? != state.definition.name
    {
        return None;
    }
    // The Food factory overload copies the unmodified portion. Thirst,
    // stress and freshness thresholds come from the replacement script.
    meal.hunger = original.hunger;
    meal.boredom = original.boredom;
    meal.unhappy = original.unhappy;
    meal.nutrients = original.nutrients;
    item.portion(&state, meal)
}

// The initial toast penalty belongs to the newly created
// item. Reapply it before any later cook or portion records,
// using the recorded holder even if the toast has moved.
pub(super) fn restore_baked_origins(
    storage: &mut Storage, defs: &Definitions, c: &Controls,
) -> io::Result<()> {
    if !storage.cookers.values().any(|&microwave| microwave) {
        return Ok(());
    }
    let microwaves: BTreeSet<_> = storage.sites.iter()
        .filter(|site| storage.cookers.get(&site.marker()) == Some(&true))
        .map(|site| -site.location()).collect();
    for (Control(tag, id, _), value) in c.entries() {
        if tag != 74 || !c.get(holder(id)).is_some_and(|p| microwaves.contains(&p)) {
            continue;
        }
        let old = storage.materials.get(&id).ok_or_else(invalid)?;
        let original = defs.describe(&old.group[8..]).and_then(|s| s.food).ok_or_else(invalid)?;
        if original.bake_into.is_none() {
            continue;
        }
        let new = i32::try_from(value).map_err(|_| invalid())?;
        let item = storage.materials.get_mut(&new).ok_or_else(invalid)?;
        let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let mut food = state.food.filter(|f| f.prepared).ok_or_else(invalid)?;
        food.microwave_output();
        item.portion(&state, food).ok_or_else(invalid)?;
    }
    Ok(())
}

// Replay the old portion before restoring any later servings of the output.
pub(super) fn restore(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    for (Control(tag, id, _), value) in c.entries() {
        if tag != 74 {
            continue;
        }
        let new = i32::try_from(value).map_err(|_| invalid())?;
        let item = storage.materials.get(&id).ok_or_else(invalid)?;
        let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let meal = state.food.ok_or_else(invalid)?;
        let registry = u16::from_be_bytes([item.group[8], item.group[9]]);
        if let Some(name) = meal.bake_into {
            let (target, d) = defs.loot_item(name).ok_or_else(invalid)?;
            let expected = condition(&state, d).ok_or_else(invalid)?;
            let time = c.get(Control(29, new, 0)).ok_or_else(invalid)?;
            let age = c.get(Control(62, id, 0)).ok_or_else(invalid)?;
            if meal.pending_bake() != Some(name)
                || c.get(Control(88, id, 0)) != Some(heater::packed(meal))
                || time != i64::from(age as u32)
                || c.get(Control(62, new, 0)).is_none()
                || c.get(Control(25, new, i32::from(target))) != Some(i64::from(expected))
                || new <= id && c.get(Control(25, id, i32::from(registry))).is_some()
            {
                return Err(invalid());
            }
            continue;
        }
        let (target, d) = defs
            .loot_item(meal.melt.ok_or_else(invalid)?)
            .ok_or_else(invalid)?;
        let expected = condition(&state, d).ok_or_else(invalid)?;
        let time = c.get(Control(29, new, 0)).ok_or_else(invalid)?;
        let age = f32::from_bits((time >> 32) as u32);
        if meal.melt == Some("Base.SugarBeetSugarPot")
            && (c.get(Control(62, id, 0)) != Some(time)
                || cold::saved_food(c, id, meal).is_none_or(|f| f.stage() != 2))
        {
            return Err(invalid());
        }
        if !meal.thermal
            || age < meal.rotten as f32
            || age < meal.age
            || state.favorite && c.get(Control(27, new, 0)).is_none()
            || c.get(Control(62, id, 0))
                .is_some_and(|a| f32::from_bits((a >> 32) as u32) > age)
            || c.get(Control(25, new, i32::from(target))) != Some(i64::from(expected))
            || new <= id && c.get(Control(25, id, i32::from(registry))).is_some()
        {
            return Err(invalid());
        }
        let item = storage.materials.get_mut(&new).ok_or_else(invalid)?;
        inherit(defs, item, meal).ok_or_else(invalid)?;
    }
    Ok(())
}

pub(super) struct Expiry {
    pub(super) old: i32,
    pub(super) replacement: Option<(i32, Stored)>,
    pub(super) edits: Vec<(Control, i64)>,
}
pub(super) fn baked(
    w: &WorldHost<'_>, source: &Stored, place: i64, meal: Food,
    new: i32, microwave: bool,
) -> Option<Expiry> {
    let Control(23, old, _) = source.control else { return None };
    let defs = &w.pack.items;
    let state = defs.describe(&source.group[8..])?;
    let original = state.food?;
    let target = meal.pending_bake()?;
    if original.bake_into != Some(target) || original.cooked || original.burnt
        || !meal.valid() || w.controls.get(output(old)).is_some()
    {
        return None;
    }
    let (registry, d) = defs.loot_item(target)?;
    let condition = condition(&state, d)?;
    let (mut item, _) =
        factory::instantiate(defs, registry, new, Some(condition), meal.last, 0.)?;
    let fresh = defs.describe(&item.group[8..])?;
    let mut food = fresh.food.filter(|f| f.prepared)?;
    if microwave {
        food.microwave_output();
        item.portion(&fresh, food)?;
    }
    // A cooked replacement starts with its own script values,
    // even when the ingredient had only a partial serving.
    let mut edits = vec![
        (output(old), i64::from(new)),
        (holder(old), place),
        (source.control, 0),
        (Control(25, new, i32::from(registry)), i64::from(condition)),
        (Control(29, new, 0), i64::from(meal.last.to_bits())),
        (item.control, place),
    ];
    edits.extend(cold::words(old, meal));
    edits.extend(heater::progress(w, old, original, meal));
    edits.extend(cold::words(new, food));
    Some(Expiry { old, replacement: Some((new, item)), edits })
}
fn stage(w: &WorldHost<'_>, source: &Stored, place: i64, key: Option<u16>) -> Option<Expiry> {
    let Control(23, old, kind) = source.control else {
        return None;
    };
    if kind < food::FOOD || w.controls.get(output(old)).is_some() {
        return None;
    }
    let defs = &w.pack.items;
    let state = defs.describe(&source.group[8..])?;
    let original = state.food?;
    if original.melt.is_none() && original.bake_into.is_none()
        && w.storage.removal_days.is_none()
    {
        return None;
    }
    let (meal, _) = w.storage.observed_food(w, key, original);
    if !w.storage.expired(meal) || !meal.valid() {
        return None;
    }
    if meal.pending_bake().is_some() {
        let new = w.storage.available_ids(&w.controls).next()?;
        let microwave = w.storage.hot_site(w, key).is_some_and(|unit| unit.microwave);
        return baked(w, source, place, meal, new, microwave);
    }
    let Some(target) = original.melt else {
        let mut edits = vec![(Control(76, old, 0), place), (source.control, 0)];
        let mut draw = 0;
        if let Some(key) = key {
            let site = w.storage.site(key)?;
            let mut progress = site.progress(&w.controls)?;
            draw = progress.draws;
            if place > -bags::PARENT
                && site.zone.is_some()
                && !site.looted
                && w.controls.get(site.marker()) == Some(0)
            {
                progress.roots = site.items.len().checked_sub(1)?;
                edits.push((site.checkpoint(), progress.encode()));
            }
        }
        edits.push((Control(77, old, 0), i64::from(draw)));
        edits.extend(cold::words(old, meal));
        edits.extend(heater::progress(w, old, original, meal));
        return Some(Expiry {
            old,
            replacement: None,
            edits,
        });
    };
    let (registry, d) = defs.loot_item(target)?;
    let condition = condition(&state, d)?;
    let new = w.storage.available_ids(&w.controls).next()?;
    let (mut item, _) =
        factory::instantiate(defs, registry, new, Some(condition), meal.last, meal.age)?;
    inherit(defs, &mut item, meal)?;
    let time = (i64::from(meal.age.to_bits()) << 32) | i64::from(meal.last.to_bits());
    let mut edits = vec![
        (output(old), i64::from(new)),
        (holder(old), place),
        (source.control, 0),
        (Control(25, new, i32::from(registry)), i64::from(condition)),
        (Control(29, new, 0), time),
        (item.control, place),
    ];
    if target == "Base.SugarBeetSugarPot" {
        // Commit the final spent interval alongside the new pot origin.
        edits.extend(cold::words(old, meal));
    }
    if state.favorite {
        fields::inherit_favorite(defs, &mut item, &mut edits)?;
    }
    if w.storage.cold_site(key).is_some() {
        edits.extend(cold::words(new, defs.describe(&item.group[8..])?.food?));
    }
    Some(Expiry {
        old,
        replacement: Some((new, item)),
        edits,
    })
}

pub(super) fn candidate(
    w: &WorldHost<'_>,
    root: i32,
    item: &Stored,
    place: i64,
    key: Option<u16>,
) -> Option<(i32, Option<i32>, Expiry)> {
    if let Some(expiry) = stage(w, item, place, key) {
        return Some((root, None, expiry));
    }
    item.bag.as_ref()?;
    let mut pending = vec![root];
    while let Some(parent) = pending.pop() {
        let bag = w.storage.materials.get(&parent)?.bag.as_ref()?;
        for child in bag.contents() {
            let current = w.storage.materials.get(&child)?;
            if current.bag.is_some() {
                pending.push(child);
            } else if let Some(mut expiry) =
                stage(w, current, -bags::PARENT - i64::from(parent), key)
            {
                if let Some(key) = key {
                    expiry
                        .edits
                        .push((Control(78, child, root), w.storage.site(key)?.location()));
                }
                return Some((root, Some(parent), expiry));
            }
        }
    }
    None
}

impl Host<'_> {
    pub(super) fn advance_spoilage(&mut self) -> io::Result<()> {
        if self.world.inventory.is_some() || self.world.pack.items.cooling.is_none() {
            return Ok(());
        }
        let mut budget = 8;
        for i in 0..self.live.len() {
            if self.expire_carried(i)? {
                budget -= 1;
                if budget == 0 {
                    return Ok(());
                }
            }
        }
        budget -= self.expire_ground(budget.min(2))?;
        if budget == 0 {
            return Ok(());
        }
        let n = self.world.storage.sites.len();
        for _ in 0..n.min(512) {
            let index = self.world.storage.food_cursor;
            self.world.storage.food_cursor = (index + 1) % n;
            if self.expire_site(FIRST + index as u16)? {
                budget -= 1;
                if budget == 0 {
                    break;
                }
            }
        }
        Ok(())
    }

    fn expire_site(&mut self, key: u16) -> io::Result<bool> {
        let w = &mut self.world;
        let site = w.storage.site(key).ok_or_else(invalid)?;
        if !w.storage.food_site(site) || site.items.is_empty() {
            return Ok(false);
        }
        let coord = (site.tile.0 / 8, site.tile.1 / 8);
        let vehicle = site.vehicle.as_ref().map(|v| v.id);
        if !self.live.iter().any(|p| {
            p.active().is_some()
                && p.downloads.received_chunk(coord)
                && vehicle.is_none_or(|id| p.parked_ready(id))
        }) || self.live.iter().any(|p| match vehicle {
            // Other compartments reserve bytes in this same vehicle body.
            Some(id) => {
                p.transactions.busy()
                    && w.storage
                        .compartments
                        .range((id, 0)..=(id, u8::MAX))
                        .any(|(_, &other)| p.transactions.touches_site(other))
            }
            None => p.transactions.touches_site(key),
        }) {
            return Ok(false);
        }
        let Some((root, parent, mut plan)) = site
            .items
            .iter()
            // Replacing a linked root would also detach its worn or
            // attached appearance on clients. There is no inner bag
            // address for a corpse, so skip its linked subtrees too.
            .filter(|(id, _)| !site.corpse.as_ref().is_some_and(|body| body.linked(**id)))
            .find_map(|(&id, item)| candidate(w, id, item, -site.location(), Some(key)))
        else {
            return Ok(false);
        };
        let mut contents = site.items.clone();
        contents.remove(&root).ok_or_else(invalid)?;
        let mut nested = None;
        if let Some(parent) = parent {
            let Some((mut changes, updated)) = bags::Plan::expire(
                w,
                root,
                parent,
                plan.old,
                plan.replacement.as_ref(),
                &mut plan.edits,
            ) else {
                return Ok(false);
            };
            if vehicle.is_some()
                && changes
                    .expire_cargo(&w.storage, key, root, parent)
                    .is_none()
            {
                return Ok(false);
            }
            contents.insert(root, updated);
            nested = Some(changes);
        } else if let Some((new, item)) = &plan.replacement
            && contents.insert(*new, item.clone()).is_some()
        {
            return Err(invalid());
        }
        let looted = site.looted || w.storage.food_sources.get(&site.location()) == Some(&true);
        // A nested change must retain the bag and its own child
        // deltas. Cargo also needs the final part weight update.
        let replacement = plan.replacement.as_ref()
            .filter(|_| nested.is_none() && vehicle.is_none())
            .map(|(new, _)| SiteReplacement {
                key, previous: site.view.clone(), from: plan.old, to: *new,
            });
        let Some(excess) = site.excess_edit(&w.controls, &contents, false) else {
            return Ok(false);
        };
        if let Some(edit) = excess {
            plan.edits.push(edit);
        }
        let mut cargo = BTreeMap::new();
        let mut pages = Pages::new();
        if vehicle.is_some() {
            // Never use an automatic update to increase an occupied
            // seat's load beyond the mass admitted by the last transfer.
            if contents.values().map(Stored::weight).sum::<u64>()
                > site.items.values().map(Stored::weight).sum::<u64>()
            {
                return Ok(false);
            }
            let Some(image) = site.cargo_image(&contents, looted, true) else {
                return Ok(false);
            };
            cargo.insert(key, image);
            if w.storage.cargo_fits(&cargo, &BTreeMap::new()).is_none() {
                return Ok(false);
            }
        } else {
            site.stage(key, &contents, true, looted, &mut pages);
            if !w
                .map
                .storage_fits(coord, pages.get(&coord).ok_or_else(invalid)?)
            {
                return Ok(false);
            }
        }
        if !w.controls.try_set_many(w.app.store(), &plan.edits)? {
            return Ok(false);
        }
        if let Some(changes) = &mut nested {
            changes.apply(&mut w.storage);
        } else if let Some((new, item)) = plan.replacement {
            w.storage.materials.insert(new, item);
        }
        let site = &mut w.storage.sites[usize::from(key - FIRST)];
        site.items = contents;
        if let Some(image) = cargo.remove(&key) {
            site.install_cargo(image);
        } else {
            w.storage.install_page(
                &mut w.map,
                coord,
                pages.remove(&coord).expect("staged page"),
            );
        }
        for p in &mut self.live {
            if p.active().is_some() {
                if let Some(plan) = &nested {
                    plan.removals(p, None, &w.storage);
                }
                w.storage.publish_site_frames(
                    p, [key], None, floor::GroundDelta::default(),
                    replacement.as_slice(),
                );
                if let Some(plan) = &nested {
                    plan.additions(p, None, &w.storage);
                }
            }
        }
        Ok(true)
    }

    fn expire_carried(&mut self, i: usize) -> io::Result<bool> {
        let p = &self.live[i];
        let Some(who) = p.active() else {
            return Ok(false);
        };
        if p.overflow
            || p.transactions.busy()
            || self.trade.active_for(p.link)
            || !meals::delivered(p)
        {
            return Ok(false);
        }
        let w = &mut self.world;
        let place = who.owner.0 as i64;
        let Some((root, parent, mut plan)) = p.known_keys.iter().find_map(|id| {
            let item = w.storage.materials.get(id)?;
            if w.controls.get(item.control) != Some(place) {
                return None;
            }
            candidate(w, *id, item, place, None)
        }) else {
            return Ok(false);
        };
        let mut image = issued(w, who.owner);
        let old = w.storage.materials.get(&root).ok_or_else(invalid)?;
        if image.remove(&old.token).is_none() {
            return Err(invalid());
        }
        let mut nested = None;
        if let Some(parent) = parent {
            let Some((changes, updated)) = bags::Plan::expire(
                w,
                root,
                parent,
                plan.old,
                plan.replacement.as_ref(),
                &mut plan.edits,
            ) else {
                return Ok(false);
            };
            if image.insert(updated.token, (root, updated.group)).is_some() {
                return Err(invalid());
            }
            nested = Some(changes);
        } else if let Some((new, item)) = &plan.replacement
            && image
                .insert(item.token, (*new, item.group.clone()))
                .is_some()
        {
            return Err(invalid());
        }
        let held = materials::held(&w.controls, who.owner);
        let hands = held.map(|id| id.filter(|&k| k != plan.old));
        let profile = w
            .records
            .get(&who.owner)
            .and_then(|r| r.profile.as_ref())
            .ok_or_else(invalid)?;
        if can_receive(&profile.body, &image, hands, false).is_none() {
            return Ok(false);
        }
        w.release_supplies(who.owner, &mut plan.edits);
        if !w.controls.try_set_many(w.app.store(), &plan.edits)? {
            return Ok(false);
        }
        if let Some(mut changes) = nested {
            changes.removals(&mut self.live[i], Some(who.online()), &w.storage);
            changes.apply(&mut w.storage);
            changes.additions(&mut self.live[i], Some(who.online()), &w.storage);
        } else {
            let replacement = plan.replacement.map(|(new, item)| {
                w.storage.materials.insert(new, item);
                (plan.old, new)
            });
            w.sync_issued_change(&mut self.live[i], replacement);
        }
        if held.contains(&Some(root)) {
            w.publish_hands(who, &mut self.live);
        }
        Ok(true)
    }
}
