//! A portable receiver can start with its own charge. Each later battery
//! change consumes or creates a physical item, including exhausted cells.
use super::super::consolidation::Change;
use super::*;

const SEQUENCE: Control = Control(104, 0, 0);
const MAX_SERIAL: i64 = 0x00ff_ffff;
fn source(radio: i32) -> Control {
    Control(104, radio, 0)
}
fn inserted(cell: i32) -> Control {
    Control(105, cell, 0)
}
fn issued_cell(cell: i32) -> Control {
    Control(106, cell, 0)
}
fn receipt(radio: i32, serial: i64, uses: u8) -> i64 {
    (i64::from(radio) << 32) | (serial << 8) | i64::from(uses)
}

pub(in crate::server::inventory::storage) fn make_cell(
    defs: &Definitions,
    id: i32,
    uses: u8,
) -> Option<(Stored, u8)> {
    let (registry, d) = defs.loot_item("Base.Battery")?;
    if registry != 3179 || d.drain?.max_uses() != 142 {
        return None;
    }
    let (mut item, condition) = factory::instantiate(defs, registry, id, None, 0., 0.)?;
    if item.control.2 != materials::BATTERY
        || drain::rewrite(defs, &mut item, i32::from(uses), false)? != i64::from(uses)
    {
        return None;
    }
    Some((item, condition))
}

fn charge_image(defs: &Definitions, item: &Stored) -> Option<(u8, f32)> {
    if item.control.2 != materials::BATTERY {
        return None;
    }
    let data = &item.group[8..];
    let state = defs.describe(data)?;
    let spec = state.definition.drain?;
    let uses = u8::try_from(state.uses).ok()?;
    let (exact, _) = make_cell(defs, item.control.1, uses)?;
    (exact.group == item.group).then_some((uses, spec.fraction(state.uses)))
}

fn capacity(defs: &Definitions, power: f32) -> Option<u8> {
    let maximum = defs.loot_definition(3179)?.drain?.max_uses();
    (maximum == 142 && (0.0..=1.0).contains(&power)).then_some((maximum as f32 * power) as u8)
}

// A cell moves through one chronology whether it is later used in a
// radio or in another portable. The integer ratio for setCurrentUsesFrom
// differs from the float power stored by a radio.
pub(in crate::server::inventory::storage) fn exchange(
    w: &WorldHost<'_>, who: Identity, plan: &recipes::Plan,
) -> Option<super::super::handcraft::Changes> {
    let eject = plan.cell_ejection?;
    let [device] = plan.kept.as_slice() else { return None; };
    let device = *device;
    let defs = &w.pack.items;
    let c = &w.controls;
    let owner = who.owner.0 as i64;
    let hands = materials::held(c, who.owner);
    let mut inventory = issued(w, who.owner);
    let mut receiver = w.storage.materials.get(&device)?.clone();
    if w.storage.parents.contains_key(&device)
        || !w.storage.equippable(c, who.owner, device) || receiver.bag.is_some()
    { return None; }
    inventory.remove(&receiver.token)?;
    let state = defs.describe(receiver.group.get(8..)?)?;
    let registry = u16::from_be_bytes(receiver.group.get(8..10)?.try_into().ok()?);
    let spec = defs.cell_receiver(plan.recipe, registry, eject)?;
    let cell_spec = defs.loot_definition(3179)?.drain?;
    let before = state.uses;
    if state.activated || state.condition == 0 || eject != (before > 0)
        || !(0..=spec.max_uses()).contains(&before) || cell_spec.max_uses() != 142
    { return None; }
    let serial = c.get(SEQUENCE).unwrap_or(0).checked_add(1)?;
    if !(1..=MAX_SERIAL).contains(&serial) { return None; }
    let history = Control(126, device, serial as i32);
    if c.get(history).is_some() { return None; }
    let mut edits = vec![
        (SEQUENCE, serial),
        (history, (i64::from(plan.recipe) << 16) | i64::from(before)),
    ];
    let mut products = Vec::new();
    let after = if eject {
        if !plan.consume.is_empty() || plan.outputs != [3179]
            || c.carried(owner as i32).count() >= materials::MAX_CARRIED
        { return None; }
        let uses = u8::try_from(cell_spec.uses_from_item(before, spec.max_uses())).ok()?;
        let id = w.storage.available_ids(c).next()?;
        let (cell, condition) = make_cell(defs, id, uses)?;
        if inventory.insert(cell.token, (id, cell.group.clone())).is_some() { return None; }
        edits.extend([
            (source(device), 0),
            (issued_cell(id), receipt(device, serial, uses)),
            (Control(25, id, 3179), i64::from(condition)),
            (cell.control, owner),
        ]);
        products.push((id, cell));
        0
    } else {
        let [id] = plan.consume.as_slice() else { return None; };
        let id = *id;
        let cell = w.storage.materials.get(&id)?;
        if !plan.outputs.is_empty() || w.storage.parents.contains_key(&id)
            || c.get(cell.control) != Some(owner) || hands.contains(&Some(id))
            || c.get(inserted(id)).is_some()
        { return None; }
        let (uses, _) = charge_image(defs, cell)?;
        if uses == 0 { return None; }
        inventory.remove(&cell.token)?;
        edits.extend([
            (source(device), i64::from(id)),
            (inserted(id), receipt(device, serial, uses)),
            (cell.control, 0),
        ]);
        spec.uses_from_item(i32::from(uses), cell_spec.max_uses())
    };
    let word = drain::rewrite(defs, &mut receiver, after, false)?;
    if inventory.insert(receiver.token, (device, receiver.group.clone())).is_some() { return None; }
    edits.push((Control(33, device, 0), word));
    products.push((device, receiver));
    let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
    can_receive(body, &inventory, hands, true)?;
    Some(super::super::handcraft::Changes { products, edits, inventory, hands })
}

struct Portable {
    registry: u16,
    current: i32,
    ceiling: i32,
    installed: i32,
    changes: i64,
}
struct History {
    battery: bool,
    ceiling: f32,
    installed: i32,
    changes: i64,
}

// All receivers share one chronology. A cell cannot be inserted before
// its own ejection, including moves between radios and handheld lights.
pub(super) fn restore_cells(
    storage: &mut Storage,
    defs: &Definitions,
    c: &Controls,
) -> io::Result<()> {
    let mut devices = BTreeMap::new();
    let mut events = BTreeMap::new();
    let mut portables = BTreeMap::new();
    let mut transfers = BTreeMap::new();
    for (k @ Control(kind, id, slot), value) in c.entries() {
        if kind == 126 {
            let recipe = i32::try_from(value >> 16).map_err(|_| invalid())?;
            let before = i32::from(value as u16);
            if c.revision(k) != 1 || id <= 0 || recipe <= 0
                || !(1..=MAX_SERIAL).contains(&i64::from(slot))
                || transfers.insert(i64::from(slot), (id, recipe, before)).is_some()
            { return Err(invalid()); }
            continue;
        }
        if !(104..=106).contains(&kind) || k == SEQUENCE {
            continue;
        }
        if id <= 0 || slot != 0 || value < 0 {
            return Err(invalid());
        }
        let item = storage.materials.get(&id).ok_or_else(invalid)?;
        if kind == 104 {
            let body = item.group.get(8..).ok_or_else(invalid)?;
            let state = defs.describe(body).ok_or_else(invalid)?;
            if let Some(spec) = state.definition.drain {
                if c.get(item.control).is_none_or(|at| at == 0) || c.revision(k) < 1
                    || c.revision(Control(33, id, 0)) < c.revision(k)
                { return Err(invalid()); }
                portables.insert(id, Portable {
                    registry: u16::from_be_bytes([body[0], body[1]]),
                    current: state.uses, ceiling: spec.max_uses(), installed: 0, changes: 0,
                });
                continue;
            }
            let r = saved(defs, item).ok_or_else(invalid)?;
            if c.get(item.control).is_none_or(|at| at == 0)
                || c.revision(k) < 1
                || c.revision(tune(id)) < c.revision(k)
            {
                return Err(invalid());
            }
            devices.insert(
                id,
                History {
                    battery: r.battery,
                    ceiling: r.power,
                    installed: 0,
                    changes: 0,
                },
            );
            continue;
        }
        let radio = (value >> 32) as i32;
        let serial = (value >> 8) & MAX_SERIAL;
        let (uses, power) = charge_image(defs, item).ok_or_else(invalid)?;
        if c.revision(k) != 1
            || value as u8 != uses
            || serial == 0
            || radio <= 0
            || events
                .insert(serial, (radio, kind, id, uses, power))
                .is_some()
        {
            return Err(invalid());
        }
        if kind == 105 {
            if c.get(item.control) != Some(0)
                || c.revision(item.control) < 2
                || c.get(issued_cell(id))
                    .is_some_and(|v| (v >> 8) & MAX_SERIAL >= serial)
            {
                return Err(invalid());
            }
        } else if c.get(Control(25, id, 3179)).is_none() || c.get(Control(33, id, 0)).is_some() {
            return Err(invalid());
        }
    }
    let count = events.len() as i64;
    if c.get(SEQUENCE) != (count != 0).then_some(count) || c.revision(SEQUENCE) != count {
        return Err(invalid());
    }
    let mut previous = 0;
    for (n, (serial, (radio, kind, id, uses, power))) in events.into_iter().enumerate() {
        if serial != n as i64 + 1 { return Err(invalid()); }
        let eject = kind == 106;
        if eject {
            if id <= previous { return Err(invalid()); }
            previous = id;
        }
        if let Some(history) = portables.get_mut(&radio) {
            let (device, recipe, before) = transfers.remove(&serial).ok_or_else(invalid)?;
            let spec = defs.cell_receiver(recipe, history.registry, eject).ok_or_else(invalid)?;
            let cell = defs.loot_definition(3179).and_then(|d| d.drain).ok_or_else(invalid)?;
            if device != radio || before > history.ceiling || eject != (before > 0)
                || cell.max_uses() != 142
            { return Err(invalid()); }
            if eject {
                if i32::from(uses) != cell.uses_from_item(before, spec.max_uses()) {
                    return Err(invalid());
                }
                history.installed = 0;
                history.ceiling = 0;
            } else {
                if uses == 0 { return Err(invalid()); }
                history.installed = id;
                history.ceiling = spec.uses_from_item(i32::from(uses), cell.max_uses());
            }
            history.changes += 1;
            continue;
        }
        let history = devices.get_mut(&radio).ok_or_else(invalid)?;
        if history.battery != eject { return Err(invalid()); }
        if eject {
            if uses > capacity(defs, history.ceiling).ok_or_else(invalid)? {
                return Err(invalid());
            }
            history.battery = false;
            history.installed = 0;
            history.ceiling = 0.;
        } else {
            history.battery = true;
            history.installed = id;
            history.ceiling = power;
        }
        history.changes += 1;
    }
    if !transfers.is_empty() { return Err(invalid()); }
    for (id, history) in portables {
        if c.get(source(id)) != Some(i64::from(history.installed))
            || c.revision(source(id)) != history.changes || history.current > history.ceiling
        { return Err(invalid()); }
    }
    for (id, history) in devices {
        if c.get(source(id)) != Some(i64::from(history.installed))
            || c.revision(source(id)) != history.changes
        {
            return Err(invalid());
        }
        let radio = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let mut r = saved(defs, radio).ok_or_else(invalid)?;
        r.battery = history.battery;
        // The latest C81 charge may only reduce this ceiling. A radio with
        // no installed cell must therefore have exactly zero remaining.
        r.power = history.ceiling;
        stage(defs, radio, &r).ok_or_else(invalid)?;
    }
    Ok(())
}

pub(in crate::server::inventory::storage) fn prepare_cell(
    w: &WorldHost<'_>,
    p: &Peer,
    who: Identity,
    from: i32,
    into: i32,
) -> Option<([i64; 8], Change)> {
    if into <= 0
        || !p.known_keys.contains(&into)
        || !meals::delivered(p)
        || p.out
            .iter()
            .any(|f| matches!(f.as_slice(), [134, 1, 39, ..] | [134, 0, 19, ..]))
    {
        return None;
    }
    let c = &w.controls;
    let defs = &w.pack.items;
    let owner = who.owner.0 as i64;
    let held = materials::held(c, who.owner);
    let mut radio = w.storage.materials.get(&into)?.clone();
    let (mut r, spec) = w.personal_radio(who.owner, into)?;
    let remove = from == 0;
    if r.on
        || r.battery != remove
        || !spec.enabled()
        || defs.describe(&radio.group[8..])?.condition == 0
    {
        return None;
    }
    let serial = c.get(SEQUENCE).unwrap_or(0) + 1;
    if serial > MAX_SERIAL {
        return None;
    }
    let mut image = issued(w, who.owner);
    image.remove(&radio.token)?;
    let mut records = BTreeMap::new();
    let mut edits = vec![(SEQUENCE, serial), (source(into), i64::from(from))];
    if remove {
        if c.carried(owner as i32).count() >= materials::MAX_CARRIED {
            return None;
        }
        let uses = capacity(defs, r.power)?;
        let id = w.storage.available_ids(c).next()?;
        let (cell, condition) = make_cell(defs, id, uses)?;
        if image.insert(cell.token, (id, cell.group.clone())).is_some() {
            return None;
        }
        edits.extend([
            (issued_cell(id), receipt(into, serial, uses)),
            (Control(25, id, 3179), i64::from(condition)),
            (cell.control, owner),
        ]);
        records.insert(id, cell);
        r.power = 0.;
    } else {
        let cell = w.storage.materials.get(&from)?;
        if !p.known_keys.contains(&from)
            || c.get(cell.control) != Some(owner)
            || held.contains(&Some(from))
            || w.storage.parents.contains_key(&from)
            || c.get(inserted(from)).is_some()
        {
            return None;
        }
        let (uses, power) = charge_image(defs, cell)?;
        image.remove(&cell.token)?;
        edits.extend([
            (inserted(from), receipt(into, serial, uses)),
            (cell.control, 0),
        ]);
        r.power = power;
    }
    let stamp = [
        radio.control,
        tune(into),
        source(into),
        Control(23, from, materials::BATTERY),
        Control(33, from, 0),
        inserted(from),
        Control(24, owner as i32, 0),
        Control(24, owner as i32, 1),
    ]
    .map(|k| c.revision(k));
    r.battery = !remove;
    stage(defs, &mut radio, &r)?;
    edits.extend([
        (tune(into), settings(&r)),
        (charge(into), i64::from(r.power.to_bits())),
    ]);
    image.insert(radio.token, (into, radio.group.clone()));
    records.insert(into, radio);
    let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
    can_receive(body, &image, held, remove)?;
    Some((
        stamp,
        Change {
            records,
            edits,
            frames: vec![part_frame(who, held, into, 2, &r)],
            hands: false,
        },
    ))
}
