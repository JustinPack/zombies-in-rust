//! Direct personal containers. Quantities are integral millilitres. Changes
//! preserve the original item kind and provenance but update carrying mass.
use super::*;

fn volume(id: i32) -> Control {
    Control(54, id, 0)
}

fn consumed(id: i32) -> Control {
    Control(55, id, 0)
}

fn discarded(id: i32) -> Control {
    Control(115, id, 0)
}

// The creation receipt identifies the empty vessel. Its paired sealed
// input supplies the initial 300 mL before any later C54 volume changes.
pub(super) fn open_ration(defs: &Definitions, item: &mut Stored) -> Option<()> {
    let state = defs.describe(item.group.get(8..)?)?;
    let contents = state.fluid?;
    if state.definition.name != "WaterRationCanEmpty" || contents.capacity != 0.3
        || contents.pour_ml()? != 0 || state.condition != state.definition.maximum
    { return None; }
    rewrite(defs, item, 300)
}

fn rewrite(defs: &Definitions, item: &mut Stored, ml: u32) -> Option<()> {
    rewrite_portion(defs,item,0,ml)
}

fn rewrite_portion(defs: &Definitions, item: &mut Stored, slot: u8, ml: u32) -> Option<()> {
    let Control(23, id, kind) = item.control else {
        return None;
    };
    if !(definitions::ORDINARY..food::FOOD).contains(&kind) || item.bag.is_some() {
        return None;
    }
    let state = defs.describe(&item.group[8..])?;
    if state.condition == 0 {
        return None;
    }
    let name = state.pour_name(slot)?;
    if slot == 0 {
        state.set_water(&mut item.group, ml)?;
    } else {
        state.set_portion(&mut item.group, slot, ml)?;
    }
    let after = defs.describe(&item.group[8..])?;
    if after.fluid?.pour_ml()? != ml || after.condition != state.condition
        || after.fluid?.liquid != (ml > 0).then_some(name)
    {
        return None;
    }
    item.token = Issued::Material(id, kind, after.weight);
    Some(())
}

// Preserve the original water and first-drink keys. Once emptied, a
// vessel may accept another named liquid. Additional ledgers are keyed
// by the immutable local slot, never the shared wire type for modded drinks.
pub(super) fn ledger(c: &Controls, id: i32, slot: u8) -> i32 {
    if slot == 0 {
        0
    } else if c.get(Control(54, id, 1)).is_some_and(|word| word >> 16 != i64::from(slot)) {
        i32::from(slot)
    } else {
        1
    }
}

fn quantity(c: &Controls, id: i32, slot: u8) -> Control {
    Control(54, id, ledger(c, id, slot))
}

fn disposal(c: &Controls, id: i32, slot: u8) -> Control {
    if slot == 0 { discarded(id) } else { Control(115, id, ledger(c, id, slot)) }
}

fn intake(c: &Controls, id: i32, slot: u8) -> Control {
    if slot == 0 { consumed(id) } else { Control(55, id, ledger(c, id, slot)) }
}

fn quantity_word(slot: u8, ml: u32) -> i64 {
    (i64::from(slot) << 16) | i64::from(ml)
}

#[derive(Default)]
struct Balance {
    delta: i128,
    transfers: i128,
    most: i128,
    source: bool,
}

// C129 is ordered by the bag's new C33 revision. C130 ties that same
// use to one water withdrawal and one milk deposit at a single vessel.
// Multiple bags may refill the same vessel, and consolidation can move
// powder between bags. Validate both histories before applying overlays.
pub(super) fn recover_milk(storage: &Storage, defs: &Definitions, c: &Controls) -> Option<BTreeMap<i32, i128>> {
    let mut counts = BTreeMap::new();
    let mut draws = BTreeMap::<i32, (i32, i32)>::new();
    let mut batches = BTreeMap::<(i32, i64), i64>::new();
    let mut used = 0i128;
    for (key @ Control(tag, bag, draw), record) in c.entries() {
        if !matches!(tag, 129 | 130) { continue; }
        if c.revision(key) != 1 || record <= 0 || draw <= 0 || bag <= 0 { return None; }
        if tag == 130 {
            c.get(Control(129, bag, draw))?;
            continue;
        }
        let vessel = (record >> 32) as i32;
        let recipe = ((record >> 8) & 0xffffff) as i32;
        let before = (record & 255) as i32;
        let milk = defs.powder_recipe(recipe)?;
        let powder = storage.materials.get(&bag)?;
        let container = storage.materials.get(&vessel)?;
        let raw = defs.describe(&powder.group[8..])?;
        let liquid = defs.describe(&container.group[8..])?;
        let reg = |item: &Stored| u16::from_be_bytes([item.group[8], item.group[9]]);
        if bag == vessel || vessel <= 0 || c.get(powder.control).is_none() || c.get(container.control)? == 0
            || !milk.milk_vessel(liquid.definition) || liquid.fluid?.capacity != milk.uses() as f32
            || raw.definition.name != "AnimalMilkPowder" || !(milk.uses()..=20).contains(&before)
            || !defs.validate_handcraft_with_kept(recipe, &[reg(powder)], &[reg(container)], &[], None)
            || c.get(Control(45, bag, 0)).is_some() || c.get(Control(34, bag, 0)).is_some()
        { return None; }
        let (previous, prior) = draws.get(&bag).copied().unwrap_or((0, raw.uses));
        let amount = Control(33, bag, 0);
        let after = before - milk.uses();
        if draw <= previous || prior == 0 || draw == previous + 1 && before != prior
            || i64::from(draw) > c.revision(amount)
            || i64::from(draw) == c.revision(amount) && c.get(amount)? != i64::from(after)
            || after == 0 && c.revision(amount) != i64::from(draw)
        { return None; }
        draws.insert(bag, (draw, after));
        used += i128::from(milk.uses());
        let pair = c.get(Control(130, bag, draw))?;
        let water_rev = pair >> 32;
        let milk_rev = i64::from(pair as u32);
        let slot = crate::server::inventory::Beverage::refill_slot("AnimalMilk")?;
        let water_key = quantity(c, vessel, 0);
        let milk_key = quantity(c, vessel, slot);
        if !liquid.refill_slots().any(|v| v == slot)
            || !(1..=c.revision(water_key)).contains(&water_rev)
            || !(1..=c.revision(milk_key).min(i64::from(i32::MAX))).contains(&milk_rev)
            || water_rev == c.revision(water_key) && c.get(water_key)? != 0
            || milk_rev == c.revision(milk_key) && c.get(milk_key)? != quantity_word(slot, milk.ml())
            || batches.insert((vessel, water_rev), milk_rev).is_some()
        { return None; }
        *counts.entry(vessel).or_insert(0i128) += 1;
    }
    if counts.is_empty() { return Some(counts); }
    let mut prior = None;
    for ((vessel, water), milk) in batches {
        if let Some((id, last_water, last_milk)) = prior
            && id == vessel && (water < last_water + 2 || milk < last_milk + 2) { return None; }
        prior = Some((vessel, water, milk));
    }
    // Refill and consolidation transfer uses without creating any.
    // A consumed serving must be covered by actual net powder loss.
    let mut loss = 0i128;
    for (Control(tag, id, slot), remaining) in c.entries() {
        if tag != 33 || slot != 0 { continue; }
        let item = storage.materials.get(&id)?;
        let def = defs.loot_definition(u16::from_be_bytes([item.group[8], item.group[9]]));
        if def.is_some_and(|d| d.name == "AnimalMilkPowder") {
            let initial = defs.describe(&item.group[8..])?.uses;
            if !(0..=20).contains(&remaining) { return None; }
            loss += i128::from(initial) - i128::from(remaining);
        }
    }
    (loss >= used).then_some(counts)
}

fn restore_beverages(
    storage: &mut Storage, defs: &Definitions, c: &Controls, milk: &BTreeMap<i32, i128>,
) -> io::Result<()> {
    let mut rows = BTreeMap::<i32, Vec<(u8, u32)>>::new();
    for (key @ Control(tag, id, index), value) in c.entries() {
        if !matches!(tag, 54 | 55 | 115) { continue; }
        if c.revision(key) <= 0 || !(0..=255).contains(&index) {
            return Err(invalid());
        }
        if tag != 54 {
            if value <= 0 || c.get(Control(54, id, index)).is_none() { return Err(invalid()); }
            continue;
        }
        let slot = u8::try_from(value >> 16).map_err(|_| invalid())?;
        let ml = (value & 0xffff) as u32;
        if ml > 50000 || slot == 1 || ledger(c, id, slot) != index {
            return Err(invalid());
        }
        rows.entry(id).or_default().push((slot, ml));
    }

    let mut totals = BTreeMap::<(&'static str, Option<[u8; 3]>), Balance>::new();
    for (id, history) in rows {
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let location = c.get(item.control).ok_or_else(invalid)?;
        let original = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let fluid = original.fluid.ok_or_else(invalid)?;
        let start = i128::from(fluid.pour_ml().ok_or_else(invalid)?);
        let capacity = (fluid.capacity * 1000.).round() as i128;
        // A jar consumed by a validated packing receipt may have prior
        // fluid transfers, but all liquid must have left it before packing.
        let craft = c.get(Control(45, id, 0)).and_then(|word| c.get(Control(47, word as i32, 0)))
            .and_then(|recipe| i32::try_from(recipe).ok());
        let packed = location == 0 && craft.is_some()
            && matches!(original.definition.name.as_str(), "EmptyJar" | "JarCrafted");
        // A destroyed bowl retains its final pre-craft image as the fluid
        // sink. The signed receipt checks the quantity after all ledgers are
        // reconstructed. No player drink, disposal or transfer is synthesized.
        let bowl = location == 0 && matches!(original.definition.name.as_str(), "Bowl" | "ClayBowl")
            && craft.is_some_and(|recipe| defs.beans_recipe(recipe)
                || matches!(defs.measured_recipe(recipe), Some(recipes::MeasuredRecipe::Oats | recipes::MeasuredRecipe::Cereal)));
        if location == 0 && !packed && !bowl || location <= 0 && c.revision(item.control) < 2 {
            return Err(invalid());
        }
        // Recover on an empty image of this exact vessel. The initial
        // contents may only be debited from their original ledger once.
        if let Some(name) = fluid.liquid {
            let slot = original.pour_slot(name).ok_or_else(invalid)?;
            if !history.iter().any(|&(s, _)| s == slot) || ledger(c, id, slot) > 1 {
                return Err(invalid());
            }
            rewrite_portion(defs, item, slot, 0).ok_or_else(invalid)?;
        }
        let empty = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let mut remaining = None;
        for (slot, ml) in history {
            let name = empty.pour_name(slot).ok_or_else(invalid)?;
            if ml != 0 && remaining.replace((slot, ml)).is_some() {
                return Err(invalid());
            }
            let initial = if fluid.liquid == Some(name) { start } else { 0 };
            let discarded_key = disposal(c, id, slot);
            let consumed_key = intake(c, id, slot);
            let discarded_ml = i128::from(c.get(discarded_key).unwrap_or(0));
            let removed = i128::from(c.revision(discarded_key));
            let drunk = i128::from(c.get(consumed_key).unwrap_or(0));
            let drinks = i128::from(c.revision(consumed_key));
            let batches = milk.get(&id).copied().unwrap_or(0);
            let withdrawn = if name == "Water" { batches } else { 0 };
            let made = if name == "AnimalMilk" { batches } else { 0 };
            let transfers = i128::from(c.revision(quantity(c, id, slot))) - removed - drinks - withdrawn - made;
            let delta = i128::from(ml) + discarded_ml + drunk - initial + (withdrawn - made) * capacity;
            if !(removed..=removed * capacity).contains(&discarded_ml)
                || !(drinks..=drinks * capacity).contains(&drunk)
                || drunk > 0 && crate::server::inventory::Beverage::for_name(name).is_none()
                || transfers < 0 || delta.abs() > transfers * capacity
                || transfers == 1 && delta == 0
            {
                return Err(invalid());
            }
            let total = totals.entry((name, empty.pour_color(slot))).or_default();
            total.source |= initial > 0 || made > 0;
            total.delta += delta;
            total.transfers += transfers;
            total.most = total.most.max(transfers);
        }
        if packed && remaining.is_some() { return Err(invalid()); }
        if let Some((slot, ml)) = remaining {
            if slot == 0 {
                rewrite(defs, item, ml).ok_or_else(invalid)?;
            } else {
                rewrite_portion(defs, item, slot, ml).ok_or_else(invalid)?;
            }
        }
    }
    for total in totals.values() {
        if !total.source || total.delta != 0 || total.transfers % 2 != 0
            || total.most * 2 > total.transfers
        {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(super) fn restore(
    storage: &mut Storage, defs: &Definitions, c: &Controls, milk: &BTreeMap<i32, i128>,
) -> io::Result<()> {
    restore_beverages(storage, defs, c, milk)
}

// NetTimedAction serializes a FluidContainer as tag 23, followed by the
// owner's wire type. The two ISFluidContainer wrappers are local Lua values
// and their constructor parameter names resolve to the Kahlua null marker.
fn arg(b: &mut &[u8], name: &[u8], tag: u8) -> Option<()> {
    *b = b.strip_prefix(&[1])?;
    if stock::text(b, 32)? != name {
        return None;
    }
    *b = b.strip_prefix(&[tag])?;
    Some(())
}
fn container(b: &mut &[u8], name: &[u8]) -> Option<i32> {
    arg(b, name, 23)?;
    *b = b.strip_prefix(&[6])?;
    if !matches!(Address::read(b)?, Address::Player(0)) {
        return None;
    }
    let id = i32::try_from(stock::int(b)?).ok()?;
    (id > 0).then_some(id)
}
// The empty action sends only character and containerObject. Its local
// amount and maxTime come from the server's current inventory image.
pub(super) fn parse_empty(online: i16, mut b: &[u8]) -> Option<i32> {
    if b.len() > 256 {
        return None;
    }
    stock::text(&mut b, 128)?;
    if stock::int(&mut b)? != 2 {
        return None;
    }
    arg(&mut b, b"character", 8)?;
    b = b.strip_prefix(&online.to_be_bytes())?.strip_prefix(&[0])?;
    let id = container(&mut b, b"containerObject")?;
    b.is_empty().then_some(id)
}

pub(super) fn parse_transfer(online: i16, mut b: &[u8]) -> Option<(i32, i32, u32)> {
    if b.len() > 384 {
        return None;
    }
    stock::text(&mut b, 128)?;
    if stock::int(&mut b)? != 6 {
        return None;
    }
    arg(&mut b, b"character", 8)?;
    b = b.strip_prefix(&online.to_be_bytes())?.strip_prefix(&[0])?;
    arg(&mut b, b"sourceContainer", 27)?;
    let from = container(&mut b, b"sourceFluidObject")?;
    arg(&mut b, b"targetContainer", 27)?;
    let into = container(&mut b, b"targetFluidObject")?;
    b = b.strip_prefix(&[1])?;
    if stock::text(&mut b, 32)? != b"amount" {
        return None;
    }
    let litres = match b.split_first()? {
        (2, bytes) => f64::from_be_bytes(bytes.try_into().ok()?),
        (28, bytes) => f64::from(f32::from_be_bytes(bytes.try_into().ok()?)),
        (0, bytes) => f64::from(i32::from_be_bytes(bytes.try_into().ok()?)),
        _ => return None,
    };
    if from == into || !(0.0..=50.).contains(&litres) {
        return None;
    }
    let ml = (litres * 1000.).round() as u32;
    // Accommodate the Java float capacity widened by Lua. Do not round a
    // fractional request to a materially different quantity.
    (ml > 0 && (litres * 1000. - f64::from(ml)).abs() < 0.005).then_some((from, into, ml))
}

fn owned<'a>(w: &'a WorldHost<'_>, who: Identity, id: i32) -> Option<&'a Stored> {
    let item = w.storage.materials.get(&id)?;
    (w.controls.get(item.control) == Some(who.owner.0 as i64)
        && !w.storage.parents.contains_key(&id)
        && item.bag.is_none())
    .then_some(item)
}

// The vessel keeps its identity throughout the water withdrawal and
// the callback refill. Stage both fluid ledgers and the powder draw
// before the handcraft profile transaction can grant progress.
pub(super) fn mix_milk(
    w: &WorldHost<'_>, who: Identity, plan: &recipes::Plan, milk: recipes::PowderMilk,
) -> Option<handcraft::Changes> {
    let (&[vessel], &[powder]) = (plan.kept.as_slice(), plan.consume.as_slice()) else { return None; };
    if !plan.outputs.is_empty() || vessel == powder { return None; }
    let mut bottle = owned(w, who, vessel)?.clone();
    let mut bag = owned(w, who, powder)?.clone();
    let defs = &w.pack.items;
    let c = &w.controls;
    let mut inventory = issued(w, who.owner);
    let mut hands = materials::held(c, who.owner);
    let mut products = Vec::with_capacity(2);
    let mut edits = Vec::new();
    let water = defs.describe(&bottle.group[8..])?;
    let dry = defs.describe(&bag.group[8..])?;
    if !milk.milk_vessel(water.definition) || water.fluid?.water_ml()? != milk.ml()
        || dry.definition.name != "AnimalMilkPowder" || dry.favorite || dry.activated
        || !(milk.uses()..=20).contains(&dry.uses) { return None; }
    let left = dry.uses - milk.uses();
    let before = dry.uses;
    let old_bag = bag.token;
    let old_bottle = bottle.token;
    let new_powder = drain::rewrite(defs, &mut bag, left, false)?;
    if new_powder != i64::from(left) { return None; }
    rewrite(defs, &mut bottle, 0)?;
    let slot = defs.describe(&bottle.group[8..])?.pour_slot("AnimalMilk")?;
    if !compatible(w, vessel, slot) { return None; }
    rewrite_portion(defs, &mut bottle, slot, milk.ml())?;
    let powder_key = Control(33, powder, 0);
    let step = |key| i32::try_from(c.revision(key).checked_add(1)?).ok();
    let draw = step(powder_key)?;
    let empty = quantity(c, vessel, 0);
    let full = quantity(c, vessel, slot);
    let history = Control(129, powder, draw);
    let clocks = Control(130, powder, draw);
    if c.get(history).is_some() || c.get(clocks).is_some() { return None; }
    edits.extend([
        (history, (i64::from(vessel) << 32) | (i64::from(plan.recipe) << 8) | i64::from(before)),
        (clocks, (i64::from(step(empty)?) << 32) | i64::from(step(full)?)),
        (powder_key, new_powder), (empty, 0), (full, quantity_word(slot, milk.ml())),
    ]);
    if inventory.remove(&old_bottle)?.0 != vessel || inventory.remove(&old_bag)?.0 != powder
        || inventory.insert(bottle.token, (vessel, bottle.group.clone())).is_some() { return None; }
    products.push((vessel, bottle));
    if left == 0 {
        edits.push((bag.control, 0));
        for (n, hand) in hands.iter_mut().enumerate() {
            if *hand == Some(powder) {
                *hand = None;
                edits.push((Control(24, who.owner.0 as i32, n as i32), 0));
            }
        }
    } else {
        if inventory.insert(bag.token, (powder, bag.group.clone())).is_some() { return None; }
        products.push((powder, bag));
    }
    let profile = w.records.get(&who.owner)?.profile.as_ref()?;
    can_receive(&profile.body, &inventory, hands, true)?;
    Some(handcraft::Changes { products, edits, inventory, hands })
}

fn current_portion(w: &WorldHost<'_>, who: Identity, id: i32) -> Option<(u8, &'static str, u32)> {
    let item = owned(w, who, id)?;
    let state = w.pack.items.describe(&item.group[8..])?;
    let fluid = state.fluid?;
    let name = fluid.liquid?;
    let amount = fluid.pour_ml()?;
    let slot = state.pour_slot(name)?;
    (state.condition > 0 && amount > 0).then_some((slot, name, amount))
}

fn compatible(w: &WorldHost<'_>, id: i32, slot: u8) -> bool {
    w.controls.get(quantity(&w.controls, id, slot))
        .is_none_or(|word| word >> 16 == i64::from(slot))
}

pub(super) fn available_ml(w: &WorldHost<'_>, who: Identity, id: i32) -> Option<u32> {
    let item = owned(w, who, id)?;
    let state = w.pack.items.describe(&item.group[8..])?;
    let ml = state.fluid?.water_ml()?;
    (state.condition > 0 && ml > 0).then_some(ml)
}

pub(super) struct Intake {
    pub(super) item: Stored,
    pub(super) edits: Vec<(Control, i64)>,
    pub(super) frame: Vec<u8>,
    pub(super) held: bool,
}

fn stage(
    w: &WorldHost<'_>,
    who: Identity,
    id: i32,
    slot: u8,
    ml: u32,
    image: &mut Personal,
    hands: hands::Hands,
) -> Option<Intake> {
    if !compatible(w,id,slot) { return None; }
    let mut item = owned(w, who, id)?.clone();
    image.remove(&item.token)?;
    let defs = &w.pack.items;
    rewrite_portion(defs, &mut item, slot, ml)?;
    let state = defs.describe(&item.group[8..])?;
    let frame = fields::water_frame(who.online(), id, &state)?;
    if image.insert(item.token, (id, item.group.clone())).is_some() {
        return None;
    }
    Some(Intake {
        item,
        edits: vec![(quantity(&w.controls, id, slot), quantity_word(slot, ml))],
        frame,
        held: hands.contains(&Some(id)),
    })
}

pub(super) fn drinkable(
    w: &WorldHost<'_>, who: Identity, id: i32,
) -> Option<(u8, crate::server::inventory::Beverage, u32)> {
    let (slot, name, ml) = current_portion(w, who, id)?;
    if !compatible(w, id, slot) { return None; }
    Some((slot, crate::server::inventory::Beverage::for_name(name)?, ml))
}

pub(super) fn stage_intake(
    w: &WorldHost<'_>, who: Identity, id: i32, ml: u32,
) -> Option<(Intake, crate::server::inventory::Beverage)> {
    let (_, drink, _) = drinkable(w, who, id)?;
    Some((withdraw(w, who, id, ml, false)?, drink))
}

fn withdraw(w: &WorldHost<'_>, who: Identity, id: i32, ml: u32, discard: bool) -> Option<Intake> {
    let (slot, _, amount) = current_portion(w,who,id)?;
    let left = amount.checked_sub(ml)?;
    if ml == 0 {
        return None;
    }
    let sink = if discard { disposal(&w.controls, id, slot) } else { intake(&w.controls, id, slot) };
    let mut image = issued(w, who.owner);
    let hands = materials::held(&w.controls, who.owner);
    let mut result = stage(w, who, id, slot, left, &mut image, hands)?;
    let total = w
        .controls
        .get(sink)
        .unwrap_or(0)
        .checked_add(i64::from(ml))?;
    result.edits.push((sink, total));
    let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
    can_receive(body, &image, hands, false)?;
    Some(result)
}

pub(super) fn empty_binding(
    w: &WorldHost<'_>,
    p: &Peer,
    who: Identity,
    id: i32,
) -> Option<([i64; 8], u32, u64)> {
    if !p.known_keys.contains(&id) || !meals::delivered(p) {
        return None;
    }
    let item = owned(w, who, id)?;
    let fluid = w.pack.items.describe(&item.group[8..])?.fluid?;
    let (slot, _, ml) = current_portion(w, who, id)?;
    if !compatible(w, id, slot) { return None; }
    let rate = if fluid.transfer_rate > 0. {
        f64::from(fluid.transfer_rate)
    } else {
        1.
    };
    let ms = (f64::from(fluid.amount) * 40. / rate).max(20.) * 20.;
    let mut stamp = [0; 8];
    for (offset, key) in [
        item.control,
        quantity(&w.controls, id, slot),
        intake(&w.controls, id, slot),
        disposal(&w.controls, id, slot),
        Control(24, who.owner.0 as i32, 0),
        Control(24, who.owner.0 as i32, 1),
        Control(27, id, 0),
    ]
    .into_iter()
    .enumerate()
    {
        stamp[offset] = w.controls.revision(key);
    }
    stamp[7] = i64::from(slot);
    Some((stamp, ml, ms as u64))
}

pub(super) fn empty_change(
    w: &WorldHost<'_>,
    who: Identity,
    id: i32,
    ml: u32,
) -> Option<consolidation::Change> {
    let removed = withdraw(w, who, id, ml, true)?;
    Some(consolidation::Change {
        hands: removed.held,
        records: BTreeMap::from([(id, removed.item)]),
        edits: removed.edits,
        frames: vec![removed.frame],
    })
}

pub(super) fn transfer(
    w: &WorldHost<'_>,
    p: &Peer,
    who: Identity,
    from: i32,
    into: i32,
    ml: u32,
) -> Option<([i64; 8], [Intake; 2])> {
    if from == into || ml == 0 || !meals::delivered(p) {
        return None;
    }
    let (source_slot, name, available) = current_portion(w, who, from)?;
    let target = owned(w, who, into)?;
    let target_state = w.pack.items.describe(&target.group[8..])?;
    let target_slot = target_state.pour_slot(name)?;
    let source = owned(w, who, from)?;
    let source_state = w.pack.items.describe(&source.group[8..])?;
    if source_state.pour_color(source_slot) != target_state.pour_color(target_slot) { return None; }
    let filled = target_state.fluid?.pour_ml()?.checked_add(ml)?;
    let mut stamp = [0; 8];
    for (n, id) in [from, into].into_iter().enumerate() {
        if !p.known_keys.contains(&id) {
            return None;
        }
        let item = owned(w, who, id)?;
        // Every drink or disposal also advances its corresponding
        // quantity revision, including full empty/refill cycles.
        let state = w.pack.items.describe(&item.group[8..])?;
        stamp[n * 3] = w.controls.revision(item.control);
        stamp[n * 3 + 1] = w.controls.revision(volume(id));
        // An empty target can be filled and emptied with a
        // different beverage while a timed transfer is queued.
        stamp[n * 3 + 2] = state.refill_slots().try_fold(
            w.controls.revision(Control(54, id, 1)), |total, slot| {
                total.checked_add(w.controls.revision(Control(54, id, i32::from(slot))))
            }
        )?;
        stamp[6 + n] = w
            .controls
            .revision(Control(24, who.owner.0 as i32, n as i32));
    }
    let left = available.checked_sub(ml)?;
    let mut image = issued(w, who.owner);
    let hands = materials::held(&w.controls, who.owner);
    let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
    if remaining_weight(body, &image, hands)? == 0 {
        return None;
    }
    let donor = stage(w, who, from, source_slot, left, &mut image, hands)?;
    let receiver = stage(w, who, into, target_slot, filled, &mut image, hands)?;
    // Equipping just one of the two vessels can change effective burden.
    can_receive(body, &image, hands, true)?;
    Some((stamp, [donor, receiver]))
}
