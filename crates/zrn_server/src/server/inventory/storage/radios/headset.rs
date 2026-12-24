//! An installed headset is represented by its model on the radio. The
//! consumed ID and any successor remain linked for durable recovery.
use super::super::consolidation::Change;
use super::*;

fn socket(radio: i32) -> Control {
    Control(107, radio, 0)
}
fn installed(id: i32) -> Control {
    Control(108, id, 0)
}
fn removed(id: i32) -> Control {
    Control(109, id, 0)
}

fn accessory(defs: &Definitions, item: &Stored) -> Option<(i32, u16, u8)> {
    let registry = u16::from_be_bytes(item.group.get(8..10)?.try_into().ok()?);
    let d = defs.loot_definition(registry)?;
    let kind = match d.name.as_str() {
        "Headphones" => 0,
        "Earbuds" => 1,
        _ => return None,
    };
    // Stock creates a new default item on removal. Never discard an
    // original's custom fields, wear, previous repair or unknown suffix.
    let (exact, maximum) = factory::instantiate(defs, registry, item.control.1, None, 0., 0.)?;
    (exact.group == item.group).then_some((kind, registry, maximum))
}

pub(super) fn restore_headsets(
    storage: &mut Storage,
    defs: &Definitions,
    c: &Controls,
) -> io::Result<()> {
    let mut changes = BTreeMap::<i32, (i64, Option<(i32, i32)>)>::new();
    for (key @ Control(kind, id, slot), value) in c.entries() {
        if !(107..=109).contains(&kind) || kind == 107 && slot >= 2 {
            continue;
        }
        if id <= 0 || value < 0 {
            return Err(invalid());
        }
        match (kind, slot) {
            (107, 1) => remote::restore_mute(storage, defs, c, id, value)?,
            (107, 0) => {
                changes.entry(id).or_default();
            }
            (108, 0) => {
                let radio = (value >> 32) as i32;
                let next = value as i32;
                let original = storage.materials.get(&id).ok_or_else(invalid)?;
                let (model, registry, maximum) = accessory(defs, original).ok_or_else(invalid)?;
                if radio <= 0
                    || next < 0
                    || next == id
                    || c.get(original.control) != Some(0)
                    || c.revision(original.control) < 2
                    || c.revision(key) != 1 + i64::from(next != 0)
                    || c.get(Control(95, id, 0)).is_some()
                    || c.get(Control(102, id, 0)).is_some()
                {
                    return Err(invalid());
                }
                let (count, held) = changes.entry(radio).or_default();
                *count += c.revision(key);
                if next == 0 {
                    if held.replace((id, model)).is_some() {
                        return Err(invalid());
                    }
                } else {
                    let item = storage.materials.get(&next).ok_or_else(invalid)?;
                    if c.get(removed(next)) != Some(i64::from(id))
                        || c.get(Control(25, next, i32::from(registry))) != Some(i64::from(maximum))
                        || c.get(Control(25, id, i32::from(registry))).is_some() && next <= id
                        || c.revision(item.control) == 1
                            && c.get(item.control).is_none_or(|at| at <= 0)
                    {
                        return Err(invalid());
                    }
                }
            }
            (109, 0) => {
                let original = i32::try_from(value).map_err(|_| invalid())?;
                if original <= 0
                    || c.revision(key) != 1
                    || c.get(installed(original)).map(|word| word as i32) != Some(id)
                {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
    for (radio, (count, held)) in changes {
        let item = storage.materials.get_mut(&radio).ok_or_else(invalid)?;
        let mut r = saved(defs, item).ok_or_else(invalid)?;
        let (id, model) = held.unwrap_or((0, -1));
        if count == 0
            || c.revision(socket(radio)) != count
            || c.get(socket(radio)) != Some(i64::from(id))
            || c.get(item.control).is_none_or(|at| at == 0)
            || r.headphones != -1
        {
            return Err(invalid());
        }
        r.headphones = model;
        stage(defs, item, &r).ok_or_else(invalid)?;
    }
    Ok(())
}

pub(in crate::server::inventory::storage) fn prepare_headset(
    w: &WorldHost<'_>,
    p: &Peer,
    who: Identity,
    from: i32,
    into: i32,
) -> Option<([i64; 8], Change)> {
    let c = &w.controls;
    let defs = &w.pack.items;
    let owner = who.owner.0 as i64;
    let (mut r, spec) = w.personal_radio(who.owner, into)?;
    let held = materials::held(c, who.owner);
    let mut radio = w.storage.materials.get(&into)?.clone();
    let remove = from == 0;
    let current = i32::try_from(c.get(socket(into)).unwrap_or(0)).ok()?;
    if !spec.enabled()
        || r.on && !held.contains(&Some(into))
        || !remote::ready(p, into)
        || w.storage.playing_media(into)
        || remove != (current > 0)
        || remove != (r.headphones >= 0)
        || defs.describe(&radio.group[8..])?.condition == 0
    {
        return None;
    }
    let source = if remove { current } else { from };
    let old = w.storage.materials.get(&source)?;
    let (model, registry, maximum) = accessory(defs, old)?;
    if w.storage.parents.contains_key(&source) || held.contains(&Some(source)) {
        return None;
    }
    let stamp = [
        radio.control,
        tune(into),
        socket(into),
        old.control,
        Control(27, source, 0),
        installed(source),
        Control(24, owner as i32, 0),
        Control(24, owner as i32, 1),
    ]
    .map(|k| c.revision(k));
    let mut records = BTreeMap::new();
    let mut image = issued(w, who.owner);
    image.remove(&radio.token)?;
    let mut edits = vec![(socket(into), i64::from(from))];
    let linked = i64::from(into) << 32;
    if remove {
        if c.get(installed(source))? != linked
            || c.get(old.control)? != 0
            || r.headphones != model
            || c.carried(owner as i32).count() >= materials::MAX_CARRIED
        {
            return None;
        }
        let id = w.storage.available_ids(c).next()?;
        let (new, _) = factory::instantiate(defs, registry, id, Some(maximum), 0., 0.)?;
        if image.insert(new.token, (id, new.group.clone())).is_some() {
            return None;
        }
        edits.extend([
            (installed(source), linked | i64::from(id)),
            (removed(id), i64::from(source)),
            (Control(25, id, i32::from(registry)), i64::from(maximum)),
            (new.control, owner),
        ]);
        records.insert(id, new);
        r.headphones = -1;
    } else {
        if !p.known_keys.contains(&source)
            || c.get(old.control)? != owner
            || c.get(installed(source)).is_some()
        {
            return None;
        }
        image.remove(&old.token)?;
        edits.extend([(installed(source), linked), (old.control, 0)]);
        r.headphones = model;
    }
    stage(defs, &mut radio, &r)?;
    image.insert(radio.token, (into, radio.group.clone()));
    records.insert(into, radio);
    let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
    can_receive(body, &image, held, remove)?;
    Some((
        stamp,
        Change {
            records,
            edits,
            frames: vec![part_frame(who, held, into, 6, &r)],
            hands: false,
        },
    ))
}
