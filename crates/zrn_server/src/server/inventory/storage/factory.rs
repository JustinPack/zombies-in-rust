//! Creation provenance is immutable. Control 23 remains the only location;
//! control 25 reconstructs the original body even after transfer or consumption.
use super::*;

pub(super) const FIRST_CREATED: i32 = 0x6500_0000;
// Within the positive receipt offset and below the next reserved ID band.
pub(super) const END_CREATED: i32 = FIRST_CREATED + (1 << 18);

pub(super) fn note_source(used: &mut BTreeSet<i32>, id: i32) {
    if (FIRST_CREATED..END_CREATED).contains(&id) {
        used.insert(id);
    }
}

pub(super) fn instantiate(
    defs: &Definitions,
    registry: u16,
    id: i32,
    condition: Option<u8>,
    hour: f32,
    age: f32,
) -> Option<(Stored, u8)> {
    let (condition, data) = defs.create_item(registry, id, condition)?;
    timed_factory_body(defs, id, data, condition, hour, age)
}
// A model selection precedes the Food subclass in the saved
// image. Rewrite only the latter when applying the time origin.
fn timed_factory_body(
    defs: &Definitions, id: i32, mut data: Vec<u8>, condition: u8, hour: f32, age: f32,
) -> Option<(Stored, u8)> {
    if let Some(state) = defs.describe(&data)
        && let Some(mut meal) = state.food
    {
        if !(0.0..=2e8).contains(&hour) || !(0.0..=1e9).contains(&age) {
            return None;
        }
        meal.age = age;
        meal.last = hour;
        meal.frozen_update = hour;
        data.truncate(state.base_end);
        meal.encode(&mut data);
    }
    store_factory_body(defs, id, data, condition)
}
fn store_factory_body(
    defs: &Definitions,
    id: i32,
    data: Vec<u8>,
    condition: u8,
) -> Option<(Stored, u8)> {
    let item = if let Some(kind) = materials::material(&data).or_else(|| defs.kind(&data)) {
        materials::stored(id, kind, &data)
    } else {
        let (bag, nested) = bags::decode(defs, id, &data)?;
        if !nested.is_empty() {
            return None;
        }
        bag
    };
    Some((item, condition))
}

pub(super) fn instantiate_rolled(
    defs: &Definitions,
    registry: u16,
    id: i32,
    condition: u8,
    hour: f32,
    age: f32,
    issue: Option<i64>,
    fluid: Option<i64>,
    loot: bool,
    alarm: Option<definitions::Alarm>,
    padlock: Option<i32>,
    radio: Option<i64>,
    recording: Option<i16>,
    appearance: Option<u8>,
) -> Option<(Stored, u8)> {
    if let Some(index) = appearance {
        let food = defs.loot_definition(registry)?.food.is_some();
        if !food && age != 0. || food && fluid.is_some() || issue.is_some() || alarm.is_some()
            || padlock.is_some() || radio.is_some() || recording.is_some()
        {
            return None;
        }
        let data = if let Some(n) = fluid {
            defs.fluid_data(registry, id, condition, n, loot, Some(index))?
        } else {
            defs.create_variant(registry, id, Some(condition), Some(index))?.1
        };
        return timed_factory_body(defs, id, data, condition, hour, age);
    }
    if let Some(serial) = padlock {
        if age != 0.
            || issue.is_some()
            || fluid.is_some()
            || alarm.is_some()
            || radio.is_some()
            || recording.is_some()
        {
            return None;
        }
        let data = defs.padlock_data(registry, id, condition, serial)?;
        return Some((materials::stored(id, defs.kind(&data)?, &data), condition));
    }
    if let Some(index) = recording {
        if !loot
            || age != 0.
            || issue.is_some()
            || fluid.is_some()
            || alarm.is_some()
            || radio.is_some()
        {
            return None;
        }
        let data = defs.recording_data(registry, id, condition, index)?;
        return Some((materials::stored(id, defs.kind(&data)?, &data), condition));
    }
    if let Some(draw) = radio {
        if issue.is_some() || fluid.is_some() || alarm.is_some() || age != 0. {
            return None;
        }
        let data = definitions::Radio::initial(defs, registry, id, condition, draw)?;
        return Some((materials::stored(id, defs.kind(&data)?, &data), condition));
    }
    if let Some(alarm) = alarm {
        if issue.is_some() || fluid.is_some() || age != 0. {
            return None;
        }
        let d = defs.loot_definition(registry)?;
        let data = if d.watch_slot().is_some() {
            let data = d.new_watch(registry, id, condition, hour, alarm)?;
            if defs.describe(&data)?.alarm != Some(alarm) {
                return None;
            }
            data
        } else {
            alarm.initial(defs, registry, id, condition)?
        };
        return Some((materials::stored(id, defs.kind(&data)?, &data), condition));
    }
    let data = match (issue, fluid) {
        // A site receipt must still carry its own immutable C100
        // clip. Never recover a damaged draw as an empty cassette.
        (None, None) if !loot && age == 0.
            && defs.loot_definition(registry)?.media_category.is_some() =>
        {
            defs.blank_media_data(registry, id, condition)?
        }
        (None, None) if !loot && age == 0. && defs.wet_towel(registry).is_some() => {
            defs.wet_towel_data(registry, id, condition)?
        }
        (None, None) if age == 0. && defs.loot_definition(registry)?.cosmetic_slot().is_some() => {
            defs.loot_definition(registry)?.new_accessory(registry, id, condition, hour)?
        }
        (None, None) => return instantiate(defs, registry, id, Some(condition), hour, age),
        (Some(n), None) if age==0. && definitions::book_receipt(n) => {
            defs.volume_data(registry,id,condition,n)?
        }
        (Some(n), None) if age == 0. && defs.stock_loot => {
            defs.newspaper_data(registry, id, condition, u8::try_from(n).ok()?, loot)?
        }
        (None, Some(n)) if age == 0. => defs.fluid_data(registry, id, condition, n, loot, None)?,
        _ => return None,
    };
    Some((materials::stored(id, defs.kind(&data)?, &data), condition))
}

impl Definitions {
    // Use the authenticated factory for randomized preview bodies.
    // The private encoder takes a temporary positive key and never
    // allocates a physical ID or records a grant or home tape.
    pub(in crate::server::inventory) fn preview_creation(
        &self, registry: u16, handle: i32, hour: f32,
    ) -> Option<Vec<u8>> {
        if handle >= 0 || !self.stock_loot { return None; }
        let id = handle.checked_neg()?;
        let d = self.loot_definition(registry)?;
        if d.hidden { return None; }
        let mut random = loot::Random::new();
        let fluid = d.fluid.as_ref().map(|s| s.draw(false, &mut random))
            .transpose().ok()?;
        let alarm = definitions::Alarm::random(d, &mut random).ok()?;
        let padlock = d.padlock_serial(&mut random).ok()?;
        let radio = definitions::Radio::draw(d, &mut random).ok()?;
        let appearance = d.appearance_draw(&mut random).ok()?;
        let (mut preview, _) = instantiate_rolled(
            self, registry, id, d.maximum, hour, 0., None, fluid, false,
            alarm, padlock, radio, None, appearance,
        )?;
        Some(preview.group.split_off(8))
    }
}
impl Storage {
    // A detached script catalog starts with the receipts already
    // used by this world. Its later draws cannot create receipts.
    pub(in crate::server) fn tape_history(&self) -> impl Iterator<Item = i16> + '_ {
        self.home_tapes.iter().copied()
    }

    // The optional v2 history includes tapes which no longer exist. It
    // must also cover every bound original home recording in this pack.
    pub(super) fn bind_home_tapes(&mut self, defs: &Definitions) -> io::Result<()> {
        let Some(history) = defs.home_history() else {
            return Ok(());
        };
        let registry = defs
            .registry("Base.VHS_Home")
            .ok_or_else(invalid)?
            .to_be_bytes();
        let mut imported = BTreeSet::new();
        for item in self.materials.values() {
            let Some(data) = item.group.get(8..) else {
                return Err(invalid());
            };
            if data.starts_with(&registry)
                && let Some(tape) = defs.describe(data).ok_or_else(invalid)?.recorded
                && (!history.contains(&tape.index) || !imported.insert(tape.index))
            {
                return Err(invalid());
            }
        }
        self.home_tapes.clone_from(history);
        Ok(())
    }

    pub(super) fn available_ids(&self, controls: &Controls) -> impl Iterator<Item = i32> + '_ {
        let first = controls.last_creation().map_or(FIRST_CREATED, |id| id + 1);
        (first..END_CREATED)
            .filter(|id| !self.source_ids.contains(id) && !self.materials.contains_key(id))
    }
    pub(super) fn restore_created(
        &mut self,
        defs: &Definitions,
        c: &Controls,
        mut origins: BTreeMap<i32, i64>,
        melted: &BTreeSet<i32>,
    ) -> io::Result<()> {
        let dressings = treatment::dressing_outputs(c, &origins)?;
        // Controls are sorted. The allocation order is deterministic and IDs
        // are never reused, including after mounting or consuming a supply.
        // Check the immutable tree against one receipt *before* consuming
        // the origin map. Current parentage may have changed since the roll.
        let mut issues = BTreeMap::new();
        let mut fluids = BTreeMap::new();
        let mut empty_aliases = BTreeSet::new();
        let mut alarms = BTreeMap::new();
        let mut padlocks = BTreeMap::new();
        let mut cosmetics = BTreeMap::new();
        let mut appearances = BTreeMap::new();
        let mut radios = BTreeMap::new();
        let mut recordings = BTreeMap::new();
        let mut old_bags = BTreeSet::new();
        for (key @ Control(k, id, slot), value) in c.entries() {
            if k != 72 {
                continue;
            }
            // restore_exploration already bound this original bag to this
            // exact body. It must not be an item from any factory draw.
            let parent = i32::try_from(value).map_err(|_| invalid())?;
            if slot != 0
                || c.revision(key) != 1
                || !origins.contains_key(&id)
                || origins.contains_key(&parent)
                || c.get(Control(32, id, 0)).is_some()
                || c.get(bags::marker(parent)).is_none()
            {
                return Err(invalid());
            }
            old_bags.insert(parent);
        }
        for (key @ Control(k, id, slot), value) in c.entries() {
            if k == 98 {
                let registry = u16::try_from(slot).map_err(|_| invalid())?;
                if value != 1
                    || c.revision(key) != 1
                    || origins.contains_key(&id)
                    || c.get(Control(25, id, slot)).is_none()
                    || c.get(Control(46, id, 0)).is_some()
                    || !defs
                        .loot_definition(registry)
                        .and_then(|def| def.fluid.as_ref())
                        .is_some_and(|fluid| fluid.alias && c.get(Control(53, id, 0))
                            .is_some_and(|n| fluid.empty_draw(n)))
                    || !empty_aliases.insert(id)
                {
                    return Err(invalid());
                }
            }
            if k == 80 {
                if slot != 0 || c.revision(key) != 1 {
                    return Err(invalid());
                }
                radios.insert(id, value);
            }
            if k == 100 {
                if slot != 0
                    || c.revision(key) != 1
                    || !origins.contains_key(&id)
                    || !(1..=32768).contains(&value)
                {
                    return Err(invalid());
                }
                let index = (value - 1) as i16;
                if defs.home_index(index) && !self.home_tapes.insert(index) {
                    return Err(invalid());
                }
                recordings.insert(id, index);
            }
            if k == 71 {
                if slot != 0 || c.revision(key) != 1 {
                    return Err(invalid());
                }
                alarms.insert(id, definitions::Alarm::unpack(value).ok_or_else(invalid)?);
            }
            if k == 118 {
                if slot != 0 || c.revision(key) != 1 || !(1..=10_000_000).contains(&value) {
                    return Err(invalid());
                }
                padlocks.insert(id, value as i32 - 1);
            }
            if k == 120 {
                if slot != 0 || c.revision(key) != 1 || !(1..=141).contains(&value)
                    || !defs.stock_loot
                {
                    return Err(invalid());
                }
                appearances.insert(id, (value - 1) as u8);
            }
            if k == 119 {
                if slot != 0 || c.revision(key) != 1 || !(1..=i64::from(u32::MAX)).contains(&value) {
                    return Err(invalid());
                }
                cosmetics.insert(id, f32::from_bits((value - 1) as u32));
            }
            if k == 61 {
                let new = i32::try_from(value).map_err(|_| invalid())?;
                let bakeware = defs.stock_loot
                    && ["Base.BakingPan", "Base.BakingTray"].into_iter().any(|name| {
                        defs.registry(name).is_some_and(|reg| {
                            c.get(Control(25, new, i32::from(reg))).is_some()
                        })
                    });
                if slot != 0
                    || c.revision(key) != 1
                    || origins.contains_key(&new)
                    || c.get(Control(46, new, 0)).is_some()
                    || c.get(Control(53, new, 0)) != (!bakeware).then_some(0)
                {
                    return Err(invalid());
                }
            }
            if k == 53 {
                if slot != 0 || c.revision(key) != 1 {
                    return Err(invalid());
                }
                fluids.insert(id, value);
            }
            if k == 42 {
                if slot != 0 || c.revision(key) != 1
                    || !(1..=38).contains(&value) && !definitions::book_receipt(value)
                    || !origins.contains_key(&id)
                        && (!defs.stock_loot || value <= i64::from(definitions::Edition::FIXED_BASE))
                {
                    return Err(invalid());
                }
                issues.insert(id, value);
            }
            if k == 34 && i32::try_from(value).is_ok_and(|new| origins.contains_key(&new)) {
                return Err(invalid());
            }
            if k == 32 {
                let parent = i32::try_from(value).map_err(|_| invalid())?;
                if slot != 0
                    || c.revision(key) != 1
                    || parent >= id
                    || !origins.contains_key(&id)
                    || origins.get(&parent) != origins.get(&id)
                    || c.get(bags::marker(parent)).is_none()
                {
                    return Err(invalid());
                }
            }
            if k == 26
                && value == 2
                && (c.revision(key) != 1 || !origins.contains_key(&id) && !old_bags.contains(&id))
            {
                return Err(invalid());
            }
        }
        let mut available = (FIRST_CREATED..END_CREATED).filter(|id| !self.source_ids.contains(id));
        for (Control(k, id, registry), value) in c.entries() {
            if k != 25 {
                continue;
            }
            if available.next() != Some(id) {
                return Err(invalid());
            }
            let registry = u16::try_from(registry).map_err(|_| invalid())?;
            let condition = u8::try_from(value).map_err(|_| invalid())?;
            let time = c.get(Control(29, id, 0));
            let bits = time.unwrap_or_default();
            let created = cosmetics.remove(&id);
            if defs.wet_towel(registry).is_some() != c.get(Control(121, id, 0)).is_some() {
                return Err(invalid());
            }
            let cosmetic = defs.loot_definition(registry).is_some_and(|d| d.cosmetic_slot().is_some());
            if cosmetic != created.is_some()
                || cosmetic && (time.is_some() || c.get(Control(46, id, 0)).is_some())
            {
                return Err(invalid());
            }
            let hour = created.unwrap_or_else(|| f32::from_bits(bits as u32));
            let age = f32::from_bits((bits >> 32) as u32);
            let origin = origins.remove(&id);
            if (origin.is_none() && bits >> 32 != 0 && !melted.contains(&id))
                || bits < 0
                || c.revision(Control(25, id, i32::from(registry))) != 1
                || c.revision(Control(29, id, 0)) > 1
            {
                return Err(invalid());
            }
            let issue = issues.remove(&id);
            let released_bulb = c.get(Control(113, id, 1)).is_some();
            if released_bulb && c.get(Control(109, id, 0)).is_some() {
                return Err(invalid());
            }
            if (released_bulb || c.get(Control(109, id, 0)).is_some())
                && (issue.is_some()
                    || time.is_some()
                    || origin.is_some()
                    || dressings.contains(&id)
                    || melted.contains(&id)
                    || empty_aliases.contains(&id)
                    || c.get(Control(46, id, 0)).is_some()
                    || c.get(Control(96, id, 0)).is_some()
                    || c.get(Control(103, id, 0)).is_some()
                    || c.get(Control(106, id, 0)).is_some())
            {
                return Err(invalid());
            }
            let (item, _) = if let Some(issued) = c.get(Control(106, id, 0)) {
                if issue.is_some()
                    || time.is_some()
                    || origin.is_some()
                    || dressings.contains(&id)
                    || melted.contains(&id)
                    || empty_aliases.contains(&id)
                    || registry != 3179
                    || c.get(Control(46, id, 0)).is_some()
                    || c.get(Control(96, id, 0)).is_some()
                    || c.get(Control(103, id, 0)).is_some()
                {
                    return Err(invalid());
                }
                let (cell, maximum) = radios::battery::make_cell(defs, id, issued as u8)
                    .ok_or_else(invalid)?;
                if condition != maximum
                    || c.revision(cell.control) == 1 && c.get(cell.control).is_none_or(|at| at <= 0)
                {
                    return Err(invalid());
                }
                (cell, maximum)
            } else if let Some(source) = c.get(Control(103, id, 0)) {
                if issue.is_some()
                    || time.is_some()
                    || origin.is_some()
                    || dressings.contains(&id)
                    || melted.contains(&id)
                {
                    return Err(invalid());
                }
                let disc =
                    radios::disc::restore_ejection(self, defs, c, source, id, registry, condition)
                        .ok_or_else(invalid)?;
                (disc, condition)
            } else if let Some(link) = c.get(Control(96, id, 0)) {
                if issue.is_some()
                    || time.is_some()
                    || origin.is_some()
                    || dressings.contains(&id)
                    || c.get(Control(46, id, 0)).is_some()
                    || melted.contains(&id)
                {
                    return Err(invalid());
                }
                let old = i32::try_from(link >> 8).map_err(|_| invalid())?;
                let source = self.materials.get(&old).ok_or_else(invalid)?;
                let item = if defs.loot_definition(registry).is_some_and(|d| d.watch_slot().is_some()) {
                    let draw = alarms.remove(&id).ok_or_else(invalid)?;
                    variants::watch_body(defs, source, registry, id, condition, hour, draw)
                        .ok_or_else(invalid)?
                } else if defs.loot_definition(registry).is_some_and(|d| d.ornament().is_some()) {
                    variants::ornament_body(defs, source, registry, id, condition, hour)
                        .ok_or_else(invalid)?
                } else {
                    variants::blank(defs, source, registry, id, condition).ok_or_else(invalid)?
                };
                (item, condition)
            } else if dressings.contains(&id)
                || defs.stock_loot && c.revision(Control(46, id, 0)) == 1
                    && defs.loot_definition(registry).is_some_and(|d| d.dirty_strip())
            {
                // The full C46 group is checked against its signed mapper by
                // handcraft::restore before any preferred fields are restored.
                if issue.is_some() || time.is_some() || origin.is_some() {
                    return Err(invalid());
                }
                treatment::dressing_output(defs, registry, id)
                    .filter(|(_, maximum)| *maximum == condition)
                    .ok_or_else(invalid)?
            } else {
                instantiate_rolled(
                    defs,
                    registry,
                    id,
                    condition,
                    hour,
                    age,
                    issue,
                    fluids.remove(&id),
                    origin.is_some() || empty_aliases.remove(&id),
                    alarms.remove(&id),
                    padlocks.remove(&id),
                    radios.remove(&id),
                    recordings.remove(&id),
                    appearances.remove(&id),
                )
                .ok_or_else(invalid)?
            };
            if let Some(site) = origin {
                self.spawns.record(registry);
                let location = match c
                    .get(Control(32, id, 0))
                    .or_else(|| c.get(Control(72, id, 0)))
                {
                    Some(parent) => bags::PARENT + parent,
                    None => site,
                };
                if item.bag.is_some() && c.get(bags::marker(id)).is_none()
                    || time.is_some()
                        && self.cooling.contains_key(&site)
                        && c.get(Control(62, id, 0)).is_none()
                    || c.revision(item.control) == 1 && c.get(item.control) != Some(-location)
                {
                    return Err(invalid());
                }
            }
            if time.is_some() != (item.control.2 >= food::FOOD) {
                return Err(invalid());
            }
            if origin.is_some()
                && defs.loot_definition(registry).and_then(|d| d.food).is_some_and(|f| f.preserves)
                && !matches!(c.get(Control(90, id, 0)), Some(1 | 3))
            {
                return Err(invalid());
            }
            if c.get(item.control).is_none() || self.materials.insert(id, item).is_some() {
                return Err(invalid());
            }
        }
        if !origins.is_empty()
            || !issues.is_empty()
            || !fluids.is_empty()
            || !alarms.is_empty()
            || !padlocks.is_empty()
            || !cosmetics.is_empty()
            || !appearances.is_empty()
            || !radios.is_empty()
            || !recordings.is_empty()
            || !empty_aliases.is_empty()
        {
            return Err(invalid());
        }
        Ok(())
    }
}

// Packet 220 uses raw saves, not the size-prefixed grouped deltas of packet 125.
fn inventory_frame(online: i16, items: &[(i32, Stored)]) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::AddItemInInventory.start_packet();
    frame.extend(online.to_be_bytes());
    frame.extend((items.len() as i16).to_be_bytes());
    for (_, item) in items {
        frame.extend_from_slice(&item.group[8..]);
    }
    frame
}

impl Host<'_> {
    // Only called by the local operator queue. Never accept raw item bytes,
    // item IDs, ownership claims, fake hand state or prices from the network.
    pub(in crate::server) fn issue_items(
        &mut self,
        owner: OwnerId,
        name: &str,
        count: usize,
        condition: Option<u8>,
        fraction: Option<f32>,
    ) -> io::Result<bool> {
        let w = &mut self.world;
        if w.inventory.is_some() || !(1..=materials::MAX_CARRIED).contains(&count) {
            return Ok(false);
        }
        let Some((registry, definition, _, empty_alias)) = w.pack.items.factory_item(name) else {
            return Ok(false);
        };
        if fraction.is_some() && definition.drain.is_none() {
            return Ok(false);
        }
        let Some(p) = self
            .live
            .iter_mut()
            .find(|p| p.active().is_some_and(|id| id.owner == owner))
        else {
            return Ok(false);
        };
        if p.overflow
            || p.transactions.editing_bags()
            || p.out.len() >= MAX_NOTIFICATIONS
            || self.trade.active_for(p.link)
            || !self
                .survival
                .summary(owner)
                .is_some_and(|(_, health)| health > 0.)
        {
            return Ok(false);
        }
        let Some(profile) = w.records.get(&owner).and_then(|r| r.profile.as_ref()) else {
            return Ok(false);
        };
        let mut final_image = issued(w, owner);
        if !p
            .known_keys
            .iter()
            .copied()
            .eq(final_image.values().map(|v| v.0))
        {
            return Ok(false);
        }
        for (&token, group) in p.transactions.incoming() {
            if final_image.insert(token, group.clone()).is_some() {
                return Ok(false);
            }
        }
        if final_image
            .keys()
            .filter(|k| matches!(k, Issued::Material(..) | Issued::Bag(..)))
            .count()
            + count
            > materials::MAX_CARRIED
        {
            return Ok(false);
        }
        let mut created = Vec::with_capacity(count);
        let mut edits = Vec::with_capacity(count * 2);
        let mut room = groups::PROFILE_BYTES.saturating_sub(profile.body.len());
        for (_, record) in final_image.values() {
            room = room.saturating_sub(record.len());
        }
        if count > room / groups::MIN_GROUP {
            return Ok(false);
        }
        let hour = w.clock.food_time().1;
        let mut rng = loot::Random::new();
        for id in w.storage.available_ids(&w.controls).take(count) {
            let fluid = definition
                .fluid
                .as_ref()
                .map(|s| s.draw(empty_alias, &mut rng))
                .transpose()?;
            let alarm = definitions::Alarm::random(definition, &mut rng)?;
            let padlock = definition.padlock_serial(&mut rng)?;
            let radio = definitions::Radio::draw(definition, &mut rng)?;
            let appearance = definition.appearance_draw(&mut rng)?;
            let issue=if w.pack.items.has_volumes(registry) {
                Some(w.pack.items.draw_volume(registry,&mut rng)?)
            } else {
                w.pack.items.initial_issue(definition,&mut rng)?.map(i64::from)
            };
            let Some((mut item, state)) = instantiate_rolled(
                &w.pack.items,
                registry,
                id,
                condition.unwrap_or(definition.maximum),
                hour,
                0.,
                issue,
                fluid,
                empty_alias,
                alarm,
                padlock,
                radio,
                None,
                appearance,
            ) else {
                return Ok(false);
            };
            if empty_alias {
                edits.push((Control(98, id, i32::from(registry)), 1));
            }
            if let Some((_, cooldown)) = w.pack.items.wet_towel(registry) {
                edits.push((Control(121, id, 0), i64::from(cooldown.to_bits())));
            }
            if let Some(fraction) = fraction
                && drain::initialize_fraction(&w.pack.items, &mut item, fraction, &mut edits)
                    .is_none()
            {
                return Ok(false);
            }
            let Some(remaining) = room.checked_sub(item.group.len()) else {
                return Ok(false);
            };
            room = remaining;
            if let Some(number) = issue {
                edits.push((Control(42, id, 0), number));
            }
            if let Some(n) = fluid {
                edits.push((Control(53, id, 0), n));
            }
            if let Some(a) = alarm {
                edits.push((Control(71, id, 0), a.pack()));
            }
            if let Some(serial) = padlock {
                edits.push((Control(118, id, 0), i64::from(serial) + 1));
            }
            if let Some(index) = appearance {
                edits.push((Control(120, id, 0), i64::from(index) + 1));
            }
            if definition.cosmetic_slot().is_some() {
                edits.push((Control(119, id, 0), i64::from(hour.to_bits()) + 1));
            }
            if let Some(draw) = radio {
                edits.push((Control(80, id, 0), draw));
            }
            let origin = Control(25, id, i32::from(registry));
            if w.controls.get(origin).is_some()
                || w.controls.get(item.control).is_some()
                || final_image
                    .insert(item.token, (id, item.group.clone()))
                    .is_some()
            {
                return Err(invalid());
            }
            edits.extend([(origin, i64::from(state)), (item.control, owner.0 as i64)]);
            if item.control.2 >= food::FOOD {
                edits.push((Control(29, id, 0), i64::from(hour.to_bits())));
            }
            created.push((id, item));
        }
        if created.len() != count
            || can_receive(
                &profile.body,
                &final_image,
                materials::held(&w.controls, owner),
                true,
            )
            .is_none()
        {
            return Ok(false);
        }
        let frame = inventory_frame(p.active().ok_or_else(invalid)?.online(), &created);
        if !w.controls.try_set_many(w.app.store(), &edits)? {
            return Ok(false);
        }
        if w.pack.items.wet_towel(registry).is_some() {
            for &(id, _) in &created {
                w.storage.towels.insert(id, None);
            }
        }
        w.storage.materials.extend(created);
        p.known_keys = issued(w, owner).into_values().map(|v| v.0).collect();
        p.notify(frame);
        Ok(true)
    }
}
