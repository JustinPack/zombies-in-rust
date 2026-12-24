//! Container, watch and jewelry changes. Both transaction forms require a
//! reciprocal script-defined pair. A request supplies a target type only.
//! The visual, fields, contents, equipment and new identity come from the
//! authenticated inventory and are committed together.
use super::*;

fn output(id: i32) -> Control {
    Control(95, id, 0)
}
fn origin(id: i32) -> Control {
    Control(96, id, 0)
}

pub(in crate::server::inventory) fn registry(defs: &Definitions, name: &[u8]) -> Option<u16> {
    let text = std::str::from_utf8(name).ok()?;
    let registry = defs.registry(text)?;
    let d = defs.loot_definition(registry)?;
    (text.strip_prefix("Base.") == Some(d.name.as_str()) && d.bag_variant.is_some())
        .then_some(registry)
}

// Multiple ring choices are parallel lists. Match exactly one entry
// in each direction, including the location label at the same index.
fn jewelry_choice(
    source: &definitions::Definition, target: &definitions::Definition, slot: usize,
) -> Option<()> {
    let label = match slot {
        clothing::EARS => "PutOnEarlobe",
        clothing::EAR_TOP => "PutOnEartop",
        clothing::LEFT_WRIST => "LeftWrist",
        clothing::RIGHT_WRIST => "RightWrist",
        clothing::LEFT_RING => "LeftRingFinger",
        clothing::RIGHT_RING => "RightRingFinger",
        clothing::LEFT_MIDDLE => "LeftMiddleFinger",
        clothing::RIGHT_MIDDLE => "RightMiddleFinger",
        clothing::LEFT_EYE => "EyeLeft",
        clothing::RIGHT_EYE => "EyeRight",
        clothing::EYES if target.name.ends_with("MonocleLeft") => "EyeLeft",
        clothing::EYES if target.name.ends_with("MonocleRight") => "EyeRight",
        _ => return None,
    };
    let mut labels = source.bag_option.as_deref()?.split(';');
    let mut found = false;
    for choice in source.bag_variant.as_deref()?.split(';') {
        let name = choice.trim().strip_prefix("Base.")?;
        let option = labels.next()?.trim();
        if name == target.name || option == label {
            if found || name != target.name || option != label { return None; }
            found = true;
        }
    }
    (found && labels.next().is_none()).then_some(())
}

fn pair(source: &definitions::Definition, target: &definitions::Definition) -> Option<usize> {
    if let Some((from, _)) = source.ornament() {
        let (to, _) = target.ornament()?;
        if from == to && (from != clothing::EYES || source.name == target.name)
            || source.weight != target.weight || source.maximum != target.maximum
        {
            return None;
        }
        jewelry_choice(source, target, to)?;
        jewelry_choice(target, source, from)?;
        return Some(to);
    }
    if let Some(from) = source.watch_slot() {
        let to = target.watch_slot()?;
        let option = |slot| match slot {
            clothing::LEFT_WRIST => Some("LeftWrist"),
            clothing::RIGHT_WRIST => Some("RightWrist"),
            _ => None,
        };
        return (from != to
            && source.bag_option.as_deref()? == option(to)?
            && target.bag_option.as_deref()? == option(from)?
            && source.bag_variant.as_deref()?.strip_prefix("Base.")? == target.name
            && target.bag_variant.as_deref()?.strip_prefix("Base.")? == source.name
            && source.name.rsplit_once('_')?.1 == target.name.rsplit_once('_')?.1
            && source.maximum == target.maximum && source.weight == target.weight
            && source.digital_watch() == target.digital_watch())
            .then_some(to);
    }
    let from = source.bag?;
    let to = target.bag?;
    let slot = to.slot?;
    let options = ["FannyPack_WearFront", "FannyPack_WearBack"];
    if from.slot? != (slot ^ 1)
        || source.bag_option.as_deref()? != *options.get(slot)?
        || target.bag_option.as_deref()? != *options.get(from.slot?)?
        || source.bag_variant.as_deref()?.strip_prefix("Base.")? != target.name
        || target.bag_variant.as_deref()?.strip_prefix("Base.")? != source.name
        || from.capacity != to.capacity
        || from.reduction != to.reduction
        || from.size != to.size
        || from.acceptance != to.acceptance
        || from.restricted
        || to.restricted
        || source.hidden
        || target.hidden
        || source.weight != target.weight
        || source.maximum != target.maximum
        || target.tags.iter().any(|s| s == "base:replaceprimary")
    {
        return None;
    }
    Some(slot)
}

// An approved jewelry variant uses its own asset, without a clock tail.
// A C119 receipt authenticates the pristine visual before preferences.
pub(super) fn ornament_body(
    defs: &Definitions, source: &Stored, registry: u16, id: i32, condition: u8, hour: f32,
) -> Option<Stored> {
    let prior = defs.describe(source.group.get(8..)?)?;
    let target = defs.loot_definition(registry)?;
    target.ornament()?;
    pair(prior.definition, target)?;
    if source.bag.is_some() || condition == 0 || condition != prior.condition {
        return None;
    }
    let body = target.new_accessory(registry, id, condition, hour)?;
    let next = defs.describe(&body)?;
    if next.alarm.is_some() || next.condition != condition { return None; }
    Some(materials::stored(id, defs.kind(&body)?, &body))
}

// C71 is the original factory draw for the pair. Carry the current
// setting separately in C70. A new wrist never inherits a ring start.
pub(super) fn watch_body(
    defs: &Definitions, source: &Stored, registry: u16, id: i32, condition: u8,
    hour: f32, draw: definitions::Alarm,
) -> Option<Stored> {
    let prior = defs.describe(source.group.get(8..)?)?;
    let target = defs.loot_definition(registry)?;
    pair(prior.definition, target)?;
    if source.bag.is_some() || condition == 0 || condition != prior.condition {
        return None;
    }
    let body = target.new_watch(registry, id, condition, hour, draw)?;
    if defs.describe(&body)?.alarm != Some(draw) {
        return None;
    }
    Some(materials::stored(id, defs.kind(&body)?, &body))
}

fn copied_setting(prior: definitions::Alarm) -> definitions::Alarm {
    definitions::Alarm { since: -1., suppress: -1, ..prior }
}

fn transferred_watch(
    defs: &Definitions, c: &Controls, old: i32, id: i32, before: &Stored, after: &Stored,
) -> Option<()> {
    if old >= id || c.get(Control(71, old, 0))? != c.get(Control(71, id, 0))?
        || c.get(bags::marker(old)).is_some() || c.get(bags::marker(id)).is_some()
        || before.bag.is_some() || after.bag.is_some()
    {
        return None;
    }
    fields::authentic_cosmetic(defs, c, old, before, false)?;
    fields::authentic_cosmetic(defs, c, id, after, false)?;
    let prior = defs.describe(before.group.get(8..)?)?;
    let current = defs.describe(after.group.get(8..)?)?;
    if current.condition != prior.condition {
        return None;
    }
    if current.definition.digital_watch() {
        let key = alarms::key(id);
        if c.get(key).is_none()
            || c.revision(key) == 1 && current.alarm? != copied_setting(prior.alarm?)
        {
            return None;
        }
    } else if c.get(alarms::key(id)).is_some() || c.get(alarms::key(old)).is_some() {
        return None;
    }
    Some(())
}

// Rebuild only a validated, fully parsed inventory-container body. Keeping
// the visual tail preserves texture choice, tint, decal and damage arrays.
// Mutable name, favorite and condition overlays are restored separately.
pub(super) fn blank(
    defs: &Definitions,
    source: &Stored,
    registry: u16,
    id: i32,
    condition: u8,
) -> Option<Stored> {
    let data = source.group.get(8..)?;
    let state = defs.describe(data)?;
    let target = defs.loot_definition(registry)?;
    let from = state.definition;
    pair(from, target)?;
    let spec = target.bag?;
    let visual = definitions::Visual::read(data)?;
    if source.bag.is_none()
        || data[7] & !(4 | 8 | 16 | 64) != 0
        || state.flags & !(8 | 64 | 16384 | (1 << 25) | (1 << 30)) != 0
        || visual.full.strip_prefix("Base.")? != from.name
        || !visual.alternate.is_empty()
        || visual.model != *from.wearable_model.as_ref()?
        || condition == 0
        || condition > target.maximum
    {
        return None;
    }
    let offset = 8 + usize::from(data[7] & 4 != 0);
    let mut tail = data.get(offset + 1..state.flags_at)?;
    for _ in 0..3 {
        stock::text(&mut tail, 512)?;
    }
    let mut body = registry.to_be_bytes().to_vec();
    body.push(255);
    body.extend(id.to_be_bytes());
    body.push(64 | (data[7] & (8 | 16)));
    if condition != target.maximum {
        body[7] |= 4;
        body.push(condition);
    }
    body.push(data[offset]);
    stock::utf(&mut body, format!("Base.{}", target.name).as_bytes());
    stock::utf(&mut body, b"");
    stock::utf(&mut body, target.wearable_model.as_ref()?.as_bytes());
    body.extend(tail);
    body.extend(0x0200_0000u32.to_be_bytes());
    body.extend((-1i32).to_be_bytes());
    body.extend(u32::from(spec.reduction).to_be_bytes());
    stock::utf(&mut body, target.name.as_bytes());
    body.extend([0; 4]);
    body.extend(spec.capacity.to_be_bytes());
    let (item, children) = bags::decode(defs, id, &body)?;
    children.is_empty().then_some(item)
}

pub(super) fn validate(storage: &Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    for (key @ Control(k, id, slot), value) in c.entries() {
        if !matches!(k, 95 | 96) {
            continue;
        }
        if slot != 0 || c.revision(key) != 1 || id <= 0 {
            return Err(invalid());
        }
        if k == 95 {
            let new = i32::try_from(value).map_err(|_| invalid())?;
            if c.get(origin(new)).map(|n| n >> 8) != Some(i64::from(id)) {
                return Err(invalid());
            }
            continue;
        }
        let old = i32::try_from(value >> 8).map_err(|_| invalid())?;
        let owner = value & 255;
        let before = storage.materials.get(&old).ok_or_else(invalid)?;
        let after = storage.materials.get(&id).ok_or_else(invalid)?;
        let prior = defs.describe(&before.group[8..]).ok_or_else(invalid)?;
        let current = defs.describe(&after.group[8..]).ok_or_else(invalid)?;
        let slot = pair(prior.definition, current.definition).ok_or_else(invalid)?;
        let registry = u16::from_be_bytes([after.group[8], after.group[9]]);
        if prior.definition.watch_slot().is_some() {
            transferred_watch(defs, c, old, id, before, after).ok_or_else(invalid)?;
        } else if prior.definition.ornament().is_some() {
            if old >= id || prior.condition != current.condition
                || before.bag.is_some() || after.bag.is_some()
                || [old, id].into_iter().any(|item| {
                    c.get(bags::marker(item)).is_some() || c.get(alarms::key(item)).is_some()
                        || c.get(Control(71, item, 0)).is_some()
                })
                || prior.favorite && c.get(Control(27, id, 0)).is_none()
            {
                return Err(invalid());
            }
            fields::authentic_cosmetic(defs, c, old, before, false).ok_or_else(invalid)?;
            fields::authentic_cosmetic(defs, c, id, after, false).ok_or_else(invalid)?;
        } else if c.get(bags::marker(old)) != Some(1)
            || before.bag.as_ref().is_none_or(|b| b.contents().next().is_some())
            || c.get(bags::marker(id)) != Some(1) || after.bag.is_none()
            || c.get(Control(27, id, 0)).is_none()
        {
            return Err(invalid());
        }
        if !(factory::FIRST_CREATED..factory::END_CREATED).contains(&id)
            || old <= 0
            || old == id
            || !(1..=64).contains(&owner)
            || c.get(output(old)) != Some(i64::from(id))
            || c.get(before.control) != Some(0)
            || c.revision(before.control) < 2
            || c.get(Control(25, id, i32::from(registry))) != Some(i64::from(prior.condition))
            || c.get(Control(56, owner as i32, slot as i32)).is_none()
            || c.revision(after.control) == 1 && c.get(after.control) != Some(owner)
            || c.get(Control(45, old, 0)).is_some()
            || c.get(Control(48, old, 0)).is_some()
            || c.get(Control(33, old, 0)).is_some()
        {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(in crate::server::inventory) struct Switch {
    pub(in crate::server::inventory) revisions: Vec<(Control, i64)>,
    edits: Vec<(Control, i64)>,
    records: BTreeMap<i32, Stored>,
    new: i32,
    outfit: Vec<u8>,
    hands: bool,
}
impl Switch {
    pub(in crate::server::inventory) fn bind(
        w: &WorldHost<'_>,
        p: &Peer,
        id: i32,
        registry: u16,
    ) -> Option<Self> {
        let who = p.active()?;
        if w.inventory.is_some()
            || p.transactions.busy()
            || !p.known_keys.contains(&id)
            || p.out
                .iter()
                .any(|v| matches!(v.as_slice(), [134, 0, 125 | 126 | 127 | 149, ..]))
        {
            return None;
        }
        let c = &w.controls;
        let defs = &w.pack.items;
        let owner = who.owner.0 as i32;
        let (from, location, _, data) = w.storage.wearable_bag(defs, c, who.owner, id)?;
        let source = w.storage.materials.get(&id)?;
        let state = defs.describe(data)?;
        let target = defs.loot_definition(registry)?;
        let to = pair(state.definition, target)?;
        let new = w.storage.available_ids(c).next()?;
        let watch = state.definition.watch_slot().is_some();
        let jewelry = state.definition.ornament().is_some();
        let mut replacement = if watch {
            let draw = definitions::Alarm::unpack(c.get(Control(71, id, 0))?)?;
            watch_body(defs, source, registry, new, state.condition, w.clock.food_time().1, draw)?
        } else if jewelry {
            ornament_body(defs, source, registry, new, state.condition, w.clock.food_time().1)?
        } else {
            blank(defs, source, registry, new, state.condition)?
        };
        let mut edits = vec![
            (output(id), i64::from(new)),
            (origin(new), (i64::from(id) << 8) | i64::from(owner)),
            (location, 0),
            (replacement.control, i64::from(owner)),
            (
                Control(25, new, i32::from(registry)),
                i64::from(state.condition),
            ),
        ];
        let records = if watch || jewelry {
            edits.push((Control(119, new, 0), i64::from(w.clock.food_time().1.to_bits()) + 1));
            if watch {
                edits.push((Control(71, new, 0), c.get(Control(71, id, 0))?));
                if state.definition.digital_watch() {
                    let setting = copied_setting(state.alarm?);
                    alarms::rewrite(defs, &mut replacement, setting)?;
                    edits.push((alarms::key(new), setting.pack()));
                }
            }
            if state.favorite {
                fields::inherit_favorite(defs, &mut replacement, &mut edits)?;
            }
            BTreeMap::from([(new, replacement)])
        } else {
            fields::inherit_bag_fields(defs, c, source, &mut replacement, &mut edits)?;
            w.storage.switch_bag(source, replacement, &mut edits)?
        };
        let created = records.get(&new)?;
        let mut revisions = vec![];
        let mut stamp = |key| revisions.push((key, c.revision(key)));
        for key in [
            location,
            output(id),
            bags::marker(id),
            Control(27, id, 0),
            Control(85, id, 0),
        ] {
            stamp(key);
        }
        if watch || jewelry {
            for key in [alarms::key(id), Control(71, id, 0), Control(119, id, 0)] {
                stamp(key);
            }
        }
        let mut image = issued(w, who.owner);
        for slot in 0..clothing::BAG_LOCATIONS.len() as i32 {
            stamp(Control(56, owner, slot));
        }
        if from != to && image.worn[from] == Some(id) {
            image.worn[from] = None;
            edits.push((Control(56, owner, from as i32), 0));
        }
            if let Some(other) = clothing::displace_exclusive(&mut image.worn, to, owner, &mut edits) {
                stamp(Control(26, other, 0));
                stamp(Control(27, other, 0));
            }
        image.worn[to] = Some(new);
        edits.push((Control(56, owner, to as i32), i64::from(new)));
        image.remove(&source.token)?;
        if image
            .insert(created.token, (new, created.group.clone()))
            .is_some()
        {
            return None;
        }
        let mut held = materials::held(c, who.owner);
        let mut hands = false;
        for (index, hand) in held.iter_mut().enumerate() {
            let key = Control(24, owner, index as i32);
            stamp(key);
            if *hand == Some(id) {
                edits.push((key, 0));
                *hand = None;
                hands = true;
            }
        }
        let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
        can_receive(body, &image, held, true)?;
        let outfit = w.clothing_with_variant(
            who,
            body,
            image.worn,
            Some((new, &target.name, &created.group[8..])),
        )?;
        Some(Self {
            revisions,
            edits,
            records,
            new,
            outfit,
            hands,
        })
    }
    pub(in crate::server::inventory) fn commit(
        self,
        h: &mut Host<'_>,
        i: usize,
    ) -> io::Result<bool> {
        let who = h.live[i].active().ok_or_else(invalid)?;
        let w = &mut h.world;
        if !w.controls.try_set_many(w.app.store(), &self.edits)? {
            return Ok(false);
        }
        if let Some(bag) = &self.records[&self.new].bag {
            for child in bag.contents() {
                w.storage.parents.insert(child, self.new);
            }
        }
        w.storage.materials.extend(self.records);
        w.sync_issued(&mut h.live[i]);
        if self.hands {
            w.publish_hands(who, &mut h.live);
        }
        for peer in &mut h.live {
            if peer.active().is_some() {
                peer.notify(self.outfit.clone());
            }
        }
        h.script_player_event(who, "OnClothingUpdated");
        Ok(true)
    }
}
