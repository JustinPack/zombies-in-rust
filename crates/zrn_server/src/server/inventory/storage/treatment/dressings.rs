//! Applying a dressing retires one physical item. The body keeps its
//! script name. Removal creates a distinct item, and both transitions have
//! durable provenance even after that returned item is used elsewhere.
use super::*;

pub(super) fn active_key(owner: OwnerId, part: u8) -> Control {
    Control(49, owner.0 as i32, i32::from(part))
}
fn use_key(id: i32) -> Control {
    Control(48, id, 0)
}
fn result_key(id: i32) -> Control {
    Control(50, id, 0)
}
fn receipt(owner: OwnerId, part: u8, care: Care) -> i64 {
    let purpose = match care {
        Care::Wash => 4,
        Care::Poultice(tag) => i64::from(tag - 35),
        _ => 0,
    };
    (owner.0 as i64) << 8 | i64::from(part) | (purpose << 5)
}
fn reusable(d: &definitions::Definition) -> bool {
    d.tags.iter().any(|t| t == "base:reusablebandage")
}
pub(super) fn dressing(d: &definitions::Definition) -> bool {
    if d.family != "normal" || d.hidden || d.bandage_power <= 0. {
        return false;
    }
    if d.simple {
        return true;
    }
    let Some(base) = d.name.strip_suffix("Dirty") else {
        return false;
    };
    // These pinned ordinary scripts add an ItemAfterCleaning link. It is
    // deliberately outside the ordinary loot and operator factory.
    matches!(
        base,
        "Bandage" | "RippedSheets" | "DenimStrips" | "LeatherStrips"
    ) && d
        .after_cleaning
        .as_deref()
        .and_then(|name| name.strip_prefix("Base."))
        == Some(base)
        && d.bandage_power == 0.5
        && reusable(d)
}
pub(super) fn usable(state: &definitions::ItemState<'_>, care: Care) -> bool {
    let d = state.definition;
    if state.uses != 1 || state.activated || state.flags & 65536 != 0 {
        return false;
    }
    if let Care::Poultice(tag) = care {
        return !d.hidden
            && d.simple
            && d.family == "normal"
            && matches!(
                (tag, d.name.as_str()),
                (36, "PlantainCataplasm") | (37, "ComfreyCataplasm") | (38, "WildGarlicCataplasm")
            );
    }
    if !dressing(d) {
        return false;
    }
    match care {
        Care::Apply => true,
        // ReplaceOnUse copies state such as favourite, colour and condition.
        // Keep this branch to default, unmodified clean supplies.
        Care::Wash => {
            d.bandage_power >= 2.
                && d.after_use.is_some()
                && state.condition == d.maximum
                && state.flags & !(33554432 | 8192) == 0
        }
        _ => false,
    }
}
fn returned(d: &definitions::Definition, spent: bool) -> Option<&str> {
    if spent && !reusable(d) {
        d.after_use.as_deref()
    } else {
        Some(&d.name)
    }
}
pub(in crate::server::inventory::storage) fn dressing_output(
    defs: &Definitions,
    registry: u16,
    id: i32,
) -> Option<(Stored, u8)> {
    let d = defs.loot_definition(registry)?;
    if !dressing(d) || id <= 0 {
        return None;
    }
    if d.simple {
        return factory::instantiate(defs, registry, id, None, 0., 0.);
    }
    let mut data = registry.to_be_bytes().to_vec();
    data.push(255);
    data.extend(id.to_be_bytes());
    data.push(64);
    data.extend(0x0200_0000u32.to_be_bytes());
    Some((materials::stored(id, defs.kind(&data)?, &data), d.maximum))
}
pub(in crate::server::inventory::storage) fn dressing_outputs(
    c: &Controls,
    origins: &BTreeMap<i32, i64>,
) -> io::Result<BTreeSet<i32>> {
    let mut result = BTreeSet::new();
    for (key @ Control(tag, id, slot), word) in c.entries() {
        if tag != 50 {
            continue;
        }
        if slot != 0 || c.revision(key) != 1 || c.get(use_key(id)).is_none() {
            return Err(invalid());
        }
        if word == 0 {
            continue;
        }
        let new = i32::try_from(word.unsigned_abs()).map_err(|_| invalid())?;
        if !(factory::FIRST_CREATED..factory::END_CREATED).contains(&new)
            || origins.contains_key(&new)
            || new == id
            || c.get(Control(46, new, 0)).is_some()
            || !result.insert(new)
        {
            return Err(invalid());
        }
    }
    if !result.is_empty()
        && c.entries().any(|(Control(tag, _, _), v)| {
            tag == 34 && i32::try_from(v).is_ok_and(|id| result.contains(&id))
        })
    {
        return Err(invalid());
    }
    Ok(result)
}

impl WorldHost<'_> {
    pub(in crate::server) fn restore_dressings(&self) -> io::Result<()> {
        let c = &self.controls;
        let defs = &self.pack.items;
        let mut revisions = BTreeMap::<Control, i64>::new();
        for (key @ Control(tag, id, slot), value) in c.entries() {
            if tag != 48 {
                continue;
            }
            let owner = OwnerId((value >> 8) as u64);
            let part = (value & 31) as u8;
            let care = match (value >> 5) & 7 {
                0 => Care::Apply,
                purpose @ 1..=3 => Care::Poultice(35 + purpose as u8),
                4 => Care::Wash,
                _ => return Err(invalid()),
            };
            let wash = care == Care::Wash;
            let item = self.storage.materials.get(&id).ok_or_else(invalid)?;
            let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
            let d = state.definition;
            if slot != 0
                || id <= 0
                || !(1..=64).contains(&owner.0)
                || part >= 17
                || c.revision(key) != 1
                || c.revision(item.control) < 2
                || c.get(item.control) != Some(0)
                || !usable(&state, care)
                || state.base_end + 8 != item.group.len()
                || wash && item.group[15] & (8 | 16 | 32) != 0
                || c.get(Control(45, id, 0)).is_some()
                || c.get(Control(33, id, 0)).is_some()
                || !(definitions::ORDINARY..food::FOOD).contains(&item.control.2)
            {
                return Err(invalid());
            }
            let profile = self
                .records
                .get(&owner)
                .and_then(|r| r.profile.as_ref())
                .ok_or_else(invalid)?;
            let active = active_key(owner, part);
            let current = c.get(active) == Some(i64::from(id));
            if matches!(care, Care::Poultice(_)) {
                if current || c.get(result_key(id)).is_some() {
                    return Err(invalid());
                }
                continue;
            }
            if !wash {
                *revisions.entry(active).or_default() += if current { 1 } else { 2 };
            }
            if current {
                if wash
                    || c.get(result_key(id)).is_some()
                    || !survival::has_dressing(&profile.body, part, &format!("Base.{}", d.name))
                {
                    return Err(invalid());
                }
                continue;
            }
            let word = c.get(result_key(id)).ok_or_else(invalid)?;
            if wash && word >= 0 {
                return Err(invalid());
            }
            if word == 0 {
                if returned(d, true).is_some() {
                    return Err(invalid());
                }
                continue;
            }
            let name = returned(d, word < 0).ok_or_else(invalid)?;
            let (registry, output) = defs.loot_item(name).ok_or_else(invalid)?;
            let new = i32::try_from(word.unsigned_abs()).map_err(|_| invalid())?;
            let reg = u16::from_be_bytes([item.group[8], item.group[9]]);
            if c.get(Control(25, new, i32::from(registry))) != Some(i64::from(output.maximum))
                || new <= id && c.get(Control(25, id, i32::from(reg))).is_some()
                || !self.storage.materials.contains_key(&new)
            {
                return Err(invalid());
            }
        }
        for (key @ Control(tag, _, _), value) in c.entries() {
            if tag == 49 {
                let expected = revisions.remove(&key).ok_or_else(invalid)?;
                if expected != c.revision(key) || (value == 0) != (expected % 2 == 0) {
                    return Err(invalid());
                }
            }
        }
        if !revisions.is_empty() {
            return Err(invalid());
        }
        Ok(())
    }
}

impl Host<'_> {
    pub(super) fn commit_dressing(&mut self, i: usize, j: usize, work: Work) -> io::Result<bool> {
        let r = work.request;
        let actor = self.live[i].active().ok_or_else(invalid)?;
        let target = self.live[j].active().ok_or_else(invalid)?;
        let w = &self.world;
        let defs = &w.pack.items;
        let active = active_key(target.owner, r.part);
        let id = if r.care == Care::Remove {
            i32::try_from(w.controls.get(active).ok_or_else(invalid)?).map_err(|_| invalid())?
        } else {
            r.item
        };
        let item = &w.storage.materials[&id];
        let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let d = state.definition;
        if r.care == Care::Wash && item.group[15] & (8 | 16 | 32) != 0 {
            return Ok(false);
        }
        let roll = if matches!(r.care, Care::Apply | Care::Poultice(_)) {
            self.dressing_roll()?
        } else {
            0.
        };
        let Some((patient, doctor, spent)) = self.stage_dressing(
            i,
            j,
            r.part,
            r.care,
            &format!("Base.{}", d.name),
            d.bandage_power,
            work.binding.level,
            roll,
        ) else {
            return Ok(false);
        };
        let mut image = issued(w, actor.owner);
        let mut hands = materials::held(&w.controls, actor.owner);
        let mut edits = Vec::new();
        let mut release = false;
        if r.care != Care::Remove {
            if w.controls.get(use_key(id)).is_some()
                || !image
                    .remove(&item.token)
                    .is_some_and(|(key, group)| key == id && group == item.group)
            {
                return Ok(false);
            }
            edits.push((use_key(id), receipt(target.owner, r.part, r.care)));
            edits.push((item.control, 0));
            release = w.release_supplies(actor.owner, &mut edits);
            hands = hands.map(|h| h.filter(|&n| n != id));
        } else if w.controls.get(use_key(id)) != Some(receipt(target.owner, r.part, Care::Apply)) {
            return Ok(false);
        }
        if matches!(r.care, Care::Apply | Care::Remove) {
            edits.push((
                active,
                if r.care == Care::Apply {
                    i64::from(id)
                } else {
                    0
                },
            ));
        }
        let mut result = None;
        if matches!(r.care, Care::Remove | Care::Wash) {
            if w.controls.get(result_key(id)).is_some() {
                return Ok(false);
            }
            let mut output = 0;
            if let Some(name) = returned(d, spent) {
                let Some(reg) = defs.registry(name) else {
                    return Ok(false);
                };
                let Some(new) = w.storage.available_ids(&w.controls).next() else {
                    return Ok(false);
                };
                let Some((item, condition)) = dressing_output(defs, reg, new) else {
                    return Ok(false);
                };
                if image
                    .insert(item.token, (new, item.group.clone()))
                    .is_some()
                {
                    return Ok(false);
                }
                output = if spent {
                    -i64::from(new)
                } else {
                    i64::from(new)
                };
                edits.push((Control(25, new, i32::from(reg)), i64::from(condition)));
                edits.push((item.control, actor.owner.0 as i64));
                result = Some((new, item));
            }
            edits.push((result_key(id), output));
        }
        let w = &mut self.world;
        let prior = &w.records[&target.owner].profile.as_ref().unwrap().body;
        let actor_prior = &w.records[&actor.owner].profile.as_ref().unwrap().body;
        let final_body = if i == j {
            &patient.body
        } else {
            doctor.as_ref().map_or(actor_prior, |p| &p.body)
        };
        if i != j && !w.profile_fits(target.owner, &patient.body)
            || image
                .keys()
                .filter(|t| matches!(t, Issued::Material(..) | Issued::Bag(..)))
                .count()
                > materials::MAX_CARRIED
            || can_receive(final_body, &image, hands, result.is_some()).is_none()
        {
            return Ok(false);
        }
        let mut changes = vec![(target.owner, prior.as_slice(), patient.body.as_slice())];
        if let Some(profile) = &doctor {
            changes.push((actor.owner, actor_prior.as_slice(), profile.body.as_slice()));
        }
        if !w
            .controls
            .try_set_with_characters(w.app.store(), &edits, changes)?
        {
            return Ok(false);
        }
        if let Some((id, item)) = result {
            self.world.storage.materials.insert(id, item);
        }
        patient.install(self, j);
        if let Some(doctor) = doctor {
            doctor.install(self, i);
        }
        self.world.sync_issued(&mut self.live[i]);
        if release {
            self.world.publish_hands(actor, &mut self.live);
        }
        Ok(true)
    }
}
