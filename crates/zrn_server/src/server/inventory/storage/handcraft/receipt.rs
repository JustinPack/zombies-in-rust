//! Controls 45 and 46 have one slot per physical input or output. The high
//! word encodes the one-based order and the low word names the first output.
//! Control 47 binds that output to a recipe in the authenticated catalogue.
//! Control 127 binds a reused food to the output, recording its exact
//! pre-use hunger and the revision of the resulting portion.
//! Control 131 stores the analogous integer use and C33 revision
//! for a spool or piece of twine used to sew a bag.
use super::*;

pub(super) fn pack(first: i32, ordinal: usize) -> i64 {
    ((ordinal as i64 + 1) << 32) | i64::from(first)
}

pub(in crate::server::inventory::storage) fn validate_origins(
    c: &Controls,
    origins: &BTreeMap<i32, i64>,
) -> io::Result<()> {
    for (k @ Control(tag, id, slot), v) in c.entries() {
        match tag {
            45..=47 if slot != 0 || c.revision(k) != 1 || id <= 0 || v <= 0 => {
                return Err(invalid());
            }
            46 if origins.contains_key(&id) => return Err(invalid()),
            128 if slot <= 0 || slot == id || c.revision(k) != 1 || id <= 0 || v >> 32 <= 0
                || !(factory::FIRST_CREATED..factory::END_CREATED).contains(&(v as i32)) => {
                return Err(invalid());
            }
            131 if slot <= 0 || c.revision(k) != 1 || v >> 32 <= 0
                || !(1..=20).contains(&(v as u32))
                || !(factory::FIRST_CREATED..factory::END_CREATED).contains(&id) => {
                return Err(invalid());
            }
            127 if slot < 0 || c.revision(k) != 1 || v < 0
                || slot > 0 && !(1..=16384).contains(&(v >> 32))
                || !(factory::FIRST_CREATED..factory::END_CREATED).contains(&id) => {
                return Err(invalid());
            }
            51 if slot <= 0 || c.revision(k) != 1 || !(1..=64).contains(&v) => {
                return Err(invalid());
            }
            34 if i32::try_from(v).is_ok_and(|new| c.get(Control(46, new, 0)).is_some()) => {
                return Err(invalid());
            }
            _ => (),
        }
    }
    Ok(())
}

#[derive(Default)]
struct Receipt {
    scoop_age: Option<i64>,
    measured: Option<(i32, i64)>,
    spool: Option<(i32, i64)>,
    inputs: Vec<(i64, i32)>,
    kept: Vec<(i64, i32)>,
    outputs: Vec<(i64, i32)>,
    recipe: Option<i32>,
}

fn entries(items: &mut [(i64, i32)], storage: &Storage, output: bool) -> Option<Vec<u16>> {
    if items.is_empty() {
        return None;
    }
    items.sort_unstable();
    items
        .iter()
        .enumerate()
        .map(|(index, &(n, id))| {
            let item = storage.materials.get(&id)?;
            if n != index as i64 + 1 || !output && item.bag.is_some()
                || item.control.2 < definitions::ORDINARY
                    && !(output && matches!(item.control.2, materials::BATTERY | materials::BULB))
            {
                return None;
            }
            Some(registry(item))
        })
        .collect()
}

// Replaying by first output ID orders receipts even when a spool was
// traded or consolidated between uses. A skipped revision may refill
// a spool, but the total charged per registry cannot exceed net loss.
#[derive(Default)]
struct SpoolHistory {
    draws: BTreeMap<i32, (i64, i32)>,
    charged: BTreeMap<u16, i64>,
}

impl SpoolHistory {
    fn recover(
        &mut self, storage: &Storage, defs: &Definitions, c: &Controls,
        first: i32, id: i32, word: i64,
    ) -> Option<()> {
        let item = storage.materials.get(&id)?;
        let state = defs.describe(item.group.get(8..)?)?;
        let spec = state.definition.drain?;
        let before = i32::try_from(word as u32).ok()?;
        let step = word >> 32;
        let (last, prior) = self.draws.get(&id).copied().unwrap_or((0, state.uses));
        let key = Control(33, id, 0);
        let final_step = c.revision(key);
        let final_uses = c.get(key)?;
        let reg = registry(item);
        if id == first || id >= first && c.get(Control(25, id, i32::from(reg))).is_some()
            || c.get(Control(45, id, 0)).is_some() || c.get(Control(34, id, 0)).is_some()
            || (c.get(item.control)? == 0) != (final_uses == 0)
            || !(1..=spec.max_uses()).contains(&before)
            || step <= last || step > final_step || prior == 0
            || step == last + 1 && before != prior
            || step == final_step && final_uses != i64::from(before - 1)
            || before == 1 && step != final_step
        { return None; }
        self.draws.insert(id, (step, before - 1));
        *self.charged.entry(reg).or_default() += 1;
        Some(())
    }

    fn balanced(mut self, storage: &Storage, defs: &Definitions, c: &Controls) -> Option<()> {
        if self.charged.is_empty() { return Some(()); }
        for (Control(tag, id, slot), remaining) in c.entries() {
            if tag != 33 || slot != 0 { continue; }
            let item = storage.materials.get(&id)?;
            if let Some(total) = self.charged.get_mut(&registry(item)) {
                let state = defs.describe(item.group.get(8..)?)?;
                if !(0..=i64::from(state.definition.drain?.max_uses())).contains(&remaining) { return None; }
                *total -= i64::from(state.uses) - remaining;
            }
        }
        self.charged.values().all(|&due| due <= 0).then_some(())
    }
}

// C28 can also advance when the owner takes a bite. Adjacent revisions
// agree bit-for-bit and a gap must represent a further decrease. A later
// portion or an empty final box cannot fund an earlier serving.
fn recover_measured(
    storage: &Storage, defs: &Definitions, c: &Controls, first: i32, id: i32, word: i64,
    mix: recipes::MeasuredRecipe,
    history: &mut BTreeMap<i32, (i64, f32)>,
) -> Option<()> {
    let item = storage.materials.get(&id)?;
    let state = defs.describe(&item.group[8..])?;
    let mut raw = state.food?;
    let key = Control(28, id, 0);
    let step = word >> 32;
    let before = f32::from_bits(word as u32);
    let (prior, old) = history.get(&id).copied().unwrap_or((0, raw.hunger));
    let latest = c.revision(key);
    let current = f32::from_bits(u32::try_from(c.get(key)?).ok()?);
    if !mix.source(&state) || c.get(item.control).is_none()
        || c.get(Control(45, id, 0)).is_some()
        || id >= first && c.get(Control(25, id, i32::from(registry(item)))).is_some()
        || step <= prior || step > latest || latest > 16384 + i64::from(current == 0.)
        || !before.is_finite() || !current.is_finite() || !(old..0.).contains(&before)
        || (step == prior + 1) != (old == before) || current > 0. { return None; }
    raw.hunger = before;
    let after = raw.measured_remainder(mix.uses())?.map_or(0., |f| f.hunger);
    if current < after || (latest == step) != (after == current)
        || after == 0. && c.get(item.control) != Some(0) { return None; }
    history.insert(id, (step, after));
    Some(())
}

// Unlike a destroyed source the tub can keep aging between servings.
// Bound its snapshot by the sealed opening image and its latest C62.
fn recovered_scoop(
    storage: &Storage, defs: &Definitions, c: &Controls, id: i32, clock: i64,
    history: &mut BTreeMap<i32, (f32, f32)>,
) -> Option<Food> {
    let item = storage.materials.get(&id)?;
    let mut source = defs.describe(item.group.get(8..)?)?.food?;
    let latest = cold::saved_food(c, id, source)?;
    let (age, last) = history.get(&id).copied().unwrap_or((source.age, source.last));
    source.age = f32::from_bits((clock >> 32) as u32);
    source.last = f32::from_bits(clock as u32);
    if !(age..=latest.age).contains(&source.age) || !(last..=latest.last).contains(&source.last)
        || source.stage() == 2 || !source.valid() { return None; }
    history.insert(id, (source.age, source.last));
    Some(source)
}

pub(in crate::server::inventory::storage) enum InheritedFood {
    Breakfast { bowl: i32, mix: recipes::MeasuredRecipe },
    Seed { recipe: i32, position: usize, input: i32 },
    Baked { input: i32, servings: [i32; 6] },
    Jar { input: i32, output: i32 },
    Beans { bowl: i32, input: i32, output: i32 },
}

pub(in crate::server::inventory::storage) fn restore(
    storage: &mut Storage,
    defs: &Definitions,
    c: &Controls,
) -> io::Result<Vec<InheritedFood>> {
    let mut inherited = Vec::new();
    let mut receipts = BTreeMap::<i32, Receipt>::new();
    let mut measured = BTreeMap::new();
    let mut spools = SpoolHistory::default();
    let mut ages = BTreeMap::new();
    for (Control(tag, id, slot), v) in c.entries() {
        if tag == 131 {
            let entry = receipts.entry(id).or_default();
            if entry.spool.replace((slot, v)).is_some() || entry.inputs.len() >= 64 {
                return Err(invalid());
            }
            entry.inputs.push((2, slot));
            continue;
        }
        if tag == 127 {
            let entry = receipts.entry(id).or_default();
            if slot == 0 {
                if entry.scoop_age.replace(v).is_some() { return Err(invalid()); }
                continue;
            }
            if entry.measured.replace((slot, v)).is_some() || entry.inputs.len() >= 64 {
                return Err(invalid());
            }
            entry.inputs.push((2, slot));
            continue;
        }
        if tag == 51 {
            let item = storage.materials.get(&slot).ok_or_else(invalid)?;
            let kept = &mut receipts.entry(id).or_default().kept;
            // A previously created tool must already exist at this craft.
            // It may be consumed only by a strictly later receipt.
            if kept.len() >= 64
                || c.get(item.control).is_none()
                || slot >= id
                    && c.get(Control(25, slot, i32::from(registry(item))))
                        .is_some()
                || c.get(Control(45, slot, 0))
                    .is_some_and(|word| word as i32 <= id)
            {
                return Err(invalid());
            }
            kept.push((v, slot));
            continue;
        }
        if tag == 47 {
            receipts.entry(id).or_default().recipe = Some(i32::try_from(v).map_err(|_| invalid())?);
            continue;
        }
        if !matches!(tag, 45 | 46) {
            continue;
        }
        let (first, n) = (v as i32, v >> 32);
        let item = storage.materials.get(&id).ok_or_else(invalid)?;
        // Only the fixed money bundle permits more than 64 outputs.
        // validate_handcraft_with_kept below verifies the complete sequence.
        let limit = if tag == 46 { 100 } else { 64 };
        if !(1..=limit).contains(&n)
            || !(factory::FIRST_CREATED..factory::END_CREATED).contains(&first)
        {
            return Err(invalid());
        }
        let receipt = receipts.entry(first).or_default();
        let members = if tag == 45 {
            // Created ingredients must predate this craft. A source ID from
            // a prepared tile need not belong to the allocator's range.
            if c.get(item.control) != Some(0)
                || c.revision(item.control) < 2
                || c.get(Control(33, id, 0)).is_some() && !sack_discard(defs, c, id)
                || c.get(Control(34, id, 0)).is_some()
                || c.get(Control(28, id, 0)).is_some()
                || id >= first && c.get(Control(25, id, i32::from(registry(item)))).is_some()
            {
                return Err(invalid());
            }
            &mut receipt.inputs
        } else {
            let reg = registry(item);
            let def = defs.loot_definition(reg).ok_or_else(invalid)?;
            if !c.get(Control(25, id, i32::from(reg))).is_some_and(|v|(0..=i64::from(def.maximum)).contains(&v))
                || c.get(Control(32, id, 0)).is_some()
                || c.get(Control(42, id, 0)).is_some()
                || c.revision(item.control) == 1 && c.get(item.control).is_none_or(|v| v <= 0)
            {
                return Err(invalid());
            }
            &mut receipt.outputs
        };
        if members.len() >= limit as usize {
            return Err(invalid());
        }
        members.push((n, id));
    }
    for (first, mut receipt) in receipts {
        let recipe = receipt.recipe.ok_or_else(invalid)?;
        let opening = defs.bottle_opening(recipe);
        let consumed = if let Some(style) = opening {
            // C51 is keyed by physical ID, not by selection order.
            receipt.kept.sort_unstable();
            let [(1, opener), (2, bottle)] = receipt.kept.as_slice() else { return Err(invalid()); };
            if style != recipes::BottleOpening::Wine || !receipt.inputs.is_empty()
                || c.get(Control(128, *bottle, *opener)) != Some(opening_word(recipe, first)) { return Err(invalid()); }
            Vec::new()
        } else { entries(&mut receipt.inputs, storage, false).ok_or_else(invalid)? };
        let produced = entries(&mut receipt.outputs, storage, true).ok_or_else(invalid)?;
        let kept = if receipt.kept.is_empty() {
            Vec::new()
        } else {
            entries(&mut receipt.kept, storage, false).ok_or_else(invalid)?
        };
        let packed = if let [(_, input)] = receipt.inputs.as_slice() {
            let source = storage.materials.get(input).ok_or_else(invalid)?;
            defs.describe(&source.group[8..]).ok_or_else(invalid)?.packed_jars
        } else { None };
        if !defs.validate_handcraft_with_kept(recipe, &consumed, &kept, &produced, packed) {
            return Err(invalid());
        }
        if let Some(case) = defs.drink_case(recipe) {
            // Validate the factory image before preference, unsealing and
            // transfer replay. Every member of a closed case was still full.
            let members = if case.packing() { &receipt.inputs } else { &receipt.outputs };
            if members.len() != 6 { return Err(invalid()); }
            for &(_, id) in members {
                let item = storage.materials.get(&id).ok_or_else(invalid)?;
                let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
                case.check_drink(&state).ok_or_else(invalid)?;
                if case.packing() {
                    if c.get(Control(27, id, 0)).is_some_and(|v| v >> 8 != 0)
                        || c.get(Control(54, id, 0)).is_some() { return Err(invalid()); }
                } else if c.get(Control(53, id, 0)) != case.origin(&state.definition.name)
                    || c.get(Control(98, id, i32::from(registry(item)))).is_some() { return Err(invalid()); }
            }
        }
        let mix = defs.measured_recipe(recipe);
        if mix.is_some() != receipt.measured.is_some()
            || (mix == Some(recipes::MeasuredRecipe::Scoop)) != receipt.scoop_age.is_some()
        { return Err(invalid()); }
        let mut scoop = None;
        if let Some((source, word)) = receipt.measured {
            let mix = mix.ok_or_else(invalid)?;
            let [(1, vessel), (2, input)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            if source != *input || source == *vessel { return Err(invalid()); }
            recover_measured(storage, defs, c, first, source, word, mix, &mut measured).ok_or_else(invalid)?;
            if let Some(clock) = receipt.scoop_age {
                let cone = storage.materials.get(vessel).ok_or_else(invalid)?;
                let state = defs.describe(&cone.group[8..]).ok_or_else(invalid)?;
                let shell = state.food.and_then(|f| cold::saved_food(c, *vessel, f)).ok_or_else(invalid)?;
                let pref = c.get(Control(27, *vessel, 0))
                    .unwrap_or(i64::from(state.condition) | i64::from(state.favorite) << 7);
                if shell.stage() == 2 || shell.burnt || pref != i64::from(state.definition.maximum)
                    || shell.portion() != state.definition.food.ok_or_else(invalid)?.portion()
                    || state.repaired != 0 || state.flags & !0x0200_6000 != 0
                { return Err(invalid()); }
                let ice = recovered_scoop(storage, defs, c, source, clock, &mut ages).ok_or_else(invalid)?;
                scoop = Some((ice, shell));
            } else {
                inherited.push(InheritedFood::Breakfast { bowl: *vessel, mix });
            }
        }
        if defs.seed_recipe(recipe) {
            for (position, &(_, input)) in receipt.inputs.iter().enumerate() {
                inherited.push(InheritedFood::Seed { recipe, position, input });
            }
        }
        if defs.cake_recipe(recipe) {
            let [(1, cake), (2, bowl)] = receipt.outputs.as_slice() else { return Err(invalid()); };
            let meal = storage.materials.get(cake).and_then(|item| defs.describe(&item.group[8..]))
                .and_then(|state| state.food).ok_or_else(invalid)?;
            let vessel = storage.materials.get(bowl).ok_or_else(invalid)?;
            if *cake != first || !meal.name_cake || meal.age != 0. || meal.cooked || meal.burnt
                || c.get(Control(29, *cake, 0)).is_none() || c.get(Control(53, *bowl, 0)) != Some(0)
                || c.get(Control(98, *bowl, i32::from(registry(vessel)))).is_some()
                || defs.describe(&vessel.group[8..]).and_then(|v| v.fluid).and_then(|v| v.pour_ml()) != Some(0)
            { return Err(invalid()); }
        }
        let sack = defs.sack_recipe(recipe);
        if receipt.spool.is_some() != defs.sewing_recipe(recipe) { return Err(invalid()); }
        for &(_, id) in &receipt.outputs {
            let item = storage.materials.get(&id).ok_or_else(invalid)?;
            if item.bag.is_some() != (sack == Some(registry(item))) { return Err(invalid()); }
        }
        let mut expected =
            (first..factory::END_CREATED).filter(|id| !storage.source_ids.contains(id));
        let conditions=defs.handcraft_conditions(recipe,&produced,|i| {
            let (_,input)=*receipt.inputs.get(i)?;
            let original=storage.materials.get(&input)?;
            let state=defs.describe(original.group.get(8..)?)?;
            // The preference overlay is restored after all creation
            // receipts. A consumed item's C27 cannot be changed again.
            let condition=match c.get(Control(27,input,0)) {
                Some(v)=>u8::try_from(u32::try_from(v).ok()? & 127).ok()?,
                None=>state.condition,
            };
            Some((condition,state.definition.maximum))
        }).ok_or_else(invalid)?;
        for ((_,id),(&reg,condition)) in receipt.outputs.iter().zip(produced.iter().zip(conditions)) {
            if expected.next() != Some(*id)
                || defs.loot_definition(reg).is_some_and(|d| matches!(d.name.as_str(), "EmptyJar" | "JarCrafted"))
                    && (c.get(Control(53, *id, 0)) != Some(0)
                        || c.get(Control(98, *id, i32::from(reg))).is_some())
                || c.get(Control(25,*id,i32::from(reg)))!=Some(i64::from(condition)) {
                return Err(invalid());
            }
        }
        if let Some((spool, word)) = receipt.spool {
            let [(1, cloth), (2, thread)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let [(1, bag)] = receipt.outputs.as_slice() else { return Err(invalid()); };
            if *thread != spool || *cloth == spool || *bag != first
                || c.get(bags::marker(first)) != Some(1) { return Err(invalid()); }
            let source = storage.materials.get(cloth).ok_or_else(invalid)?;
            let state = defs.describe(&source.group[8..]).ok_or_else(invalid)?;
            let pref = c.get(Control(27, *cloth, 0))
                .unwrap_or(i64::from(state.condition) | i64::from(state.favorite) << 7);
            if !(1..=i64::from(state.definition.maximum)).contains(&pref)
                || state.repaired != 0 || state.flags & !0x0200_6000 != 0 || source.group[15] & !0x44 != 0
            { return Err(invalid()); }
            spools.recover(storage, defs, c, first, spool, word).ok_or_else(invalid)?;
            let returned = storage.materials.get_mut(&first).ok_or_else(invalid)?;
            stamp_sack(defs, recipe, &consumed, returned).ok_or_else(invalid)?;
        } else if let Some(sack) = sack {
            let [(_, input)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let original = storage.materials.get(input).ok_or_else(invalid)?;
            let state = defs.describe(&original.group[8..]).ok_or_else(invalid)?;
            let drain = state.definition.drain.ok_or_else(invalid)?;
            let uses = c.get(Control(33, *input, 0)).unwrap_or(i64::from(state.uses));
            let pref = c.get(Control(27, *input, 0))
                .unwrap_or(i64::from(state.condition) | i64::from(state.favorite) << 7);
            if drain.replacement != Some(sack) || state.activated || state.repaired != 0
                || state.flags & !0x0200_6080 != 0 || original.group[15] & !0x45 != 0
                || !(1..=i64::from(state.definition.maximum)).contains(&pref)
                || !(1..=i64::from(drain.max_uses())).contains(&uses)
                || produced.len() > 1 && uses != i64::from(drain.max_uses())
            { return Err(invalid()); }
            let &(_, id) = receipt.outputs.last().ok_or_else(invalid)?;
            let returned = storage.materials.get_mut(&id).ok_or_else(invalid)?;
            if c.get(bags::marker(id)) != Some(1) || registry(returned) != sack { return Err(invalid()); }
            if produced.len() == 1 {
                stamp_sack(defs, recipe, &consumed, returned).ok_or_else(invalid)?;
            }
        } else if let Some((ice, shell)) = scoop {
            let item = storage.materials.get_mut(&first).ok_or_else(invalid)?;
            defs.stamp_handcraft(recipe, &consumed, &mut item.group).ok_or_else(invalid)?;
            let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
            let start = state.food.and_then(|f| f.scooped(ice)).ok_or_else(invalid)?;
            cold::verify_opening(c, first, start, ice)?;
            cold::verify_opening(c, first, start, shell)?;
            item.portion(&state, start).ok_or_else(invalid)?;
            if defs.kind(&item.group[8..]) != Some(item.control.2) { return Err(invalid()); }
        } else if defs.age_recipe(recipe) {
            let [(_, left), (_, right)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let [(_, output)] = receipt.outputs.as_slice() else { return Err(invalid()); };
            let get = |id: i32| {
                let source = storage.materials.get(&id)?;
                let state = defs.describe(&source.group[8..])?;
                let meal = cold::saved_food(c, id, state.food?)?;
                let pref = c.get(Control(27, id, 0)).unwrap_or(i64::from(state.condition) | i64::from(state.favorite) << 7);
                if meal.base != state.definition.food?.base || meal.base != meal.hunger
                    || state.flags & !0x0200_6000 != 0 || pref != i64::from(state.definition.maximum)
                    || state.repaired != 0 || source.group[15] & !0x45 != 0 { return None; }
                Some(meal)
            };
            let pair = [get(*left).ok_or_else(invalid)?, get(*right).ok_or_else(invalid)?];
            let item = storage.materials.get_mut(output).ok_or_else(invalid)?;
            defs.stamp_handcraft(recipe, &consumed, &mut item.group).ok_or_else(invalid)?;
            let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
            let start = state.food.and_then(|f| f.combined_age(pair)).ok_or_else(invalid)?;
            for input in pair { cold::verify_opening(c, *output, start, input)?; }
            item.portion(&state, start).ok_or_else(invalid)?;
            if defs.kind(&item.group[8..]) != Some(item.control.2) { return Err(invalid()); }
        } else if defs.packet_recipe(recipe) == Some(recipes::FoodPack::Baked) {
            // C88 belongs to the batch, not the individual baked goods. Defer
            // consumption of that state until heater::restore validates it.
            let [(_, input)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let [(_, a), (_, b), (_, d), (_, e), (_, f), (_, g), (_, tray)] =
                receipt.outputs.as_slice() else { return Err(invalid()); };
            let vessel = storage.materials.get(tray).ok_or_else(invalid)?;
            if defs.describe(&vessel.group[8..]).is_none_or(|state| state.food.is_some()) {
                return Err(invalid());
            }
            inherited.push(InheritedFood::Baked { input: *input, servings: [*a, *b, *d, *e, *f, *g] });
        } else if let Some(kind) = defs.packet_recipe(recipe) {
            let [(_, input)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let source = storage.materials.get(input).ok_or_else(invalid)?;
            let state = defs.describe(&source.group[8..]).ok_or_else(invalid)?;
            let sealed = state.food.ok_or_else(invalid)?;
            let meal = cold::saved_food(c, *input, sealed).ok_or_else(invalid)?;
            let pref = c.get(Control(27, *input, 0)).unwrap_or(i64::from(state.condition) | i64::from(state.favorite) << 7);
            if sealed.portion() != state.definition.food.ok_or_else(invalid)?.portion()
                || state.flags & !0x0200_6000 != 0 || pref & 127 != i64::from(state.definition.maximum)
                || pref >> 8 != 0 || pref & 128 != 0 && kind != recipes::FoodPack::Pasta
            { return Err(invalid()); }
            for (index, &(_, id)) in receipt.outputs.iter().enumerate() {
                let target = storage.materials.get_mut(&id).ok_or_else(invalid)?;
                let state = defs.describe(&target.group[8..]).ok_or_else(invalid)?;
                let start = state.food.and_then(|f| kind.serving(meal, f, index)).ok_or_else(invalid)?;
                cold::verify_opening(c, id, start, meal)?;
                target.portion(&state, start).ok_or_else(invalid)?;
                if defs.kind(&target.group[8..]) != Some(target.control.2) { return Err(invalid()); }
            }
        } else if defs.jar_recipe(recipe) {
            let [(_, input)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let sealed = defs.loot_definition(consumed[0]).and_then(|d| d.food).ok_or_else(invalid)?;
            let item = storage.materials.get_mut(&first).ok_or_else(invalid)?;
            defs.stamp_open_jar(recipe, consumed[0], sealed, &mut item.group).ok_or_else(invalid)?;
            if defs.kind(&item.group[8..]) != Some(item.control.2) { return Err(invalid()); }
            inherited.push(InheritedFood::Jar { input: *input, output: first });
        } else if defs.beans_recipe(recipe) {
            let [(_, bowl), (_, input)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let item = storage.materials.get_mut(&first).ok_or_else(invalid)?;
            defs.stamp_handcraft(recipe, &consumed, &mut item.group).ok_or_else(invalid)?;
            if defs.kind(&item.group[8..]) != Some(item.control.2) { return Err(invalid()); }
            inherited.push(InheritedFood::Beans { bowl: *bowl, input: *input, output: first });
        } else if defs.knit_recipe(recipe) {
            let [(1, yarn)] = receipt.inputs.as_slice() else { return Err(invalid()); };
            let source = storage.materials.get(yarn).ok_or_else(invalid)?;
            let raw = source.group[8..].to_vec();
            let state = defs.describe(&raw).ok_or_else(invalid)?;
            if c.get(Control(27, *yarn, 0)).is_some_and(|v| v != i64::from(state.definition.maximum)) {
                return Err(invalid());
            }
            let item = storage.materials.get_mut(&first).ok_or_else(invalid)?;
            defs.stamp_doily(recipe, &raw, &mut item.group).ok_or_else(invalid)?;
            if defs.kind(&item.group[8..]) != Some(item.control.2) { return Err(invalid()); }
        } else if produced.len() == 1 {
            if defs.tray_recipe(recipe) {
                let [(_, input)] = receipt.inputs.as_slice() else { return Err(invalid()); };
                let source = storage.materials.get(input).ok_or_else(invalid)?;
                let state = defs.describe(&source.group[8..]).ok_or_else(invalid)?;
                let batch = state.food.and_then(|f| cold::saved_food(c, *input, f)).ok_or_else(invalid)?;
                let pref = c.get(Control(27, *input, 0)).unwrap_or(i64::from(state.condition) | i64::from(state.favorite) << 7);
                if batch.frozen || state.flags & !0x0200_6000 != 0 || pref != i64::from(state.definition.maximum)
                    || state.repaired != 0 || source.group[15] & !0x45 != 0
                { return Err(invalid()); }
            }
            let item = storage.materials.get_mut(&first).ok_or_else(invalid)?;
            if opening.is_some() {
                // The returned cork is a plain factory item. Both inputs were
                // retained, so there is no ingredient table to stamp on it.
                if defs.loot_definition(produced[0]).is_none_or(|d| d.name != "Cork") { return Err(invalid()); }
                continue;
            }
            if defs.ration_recipe(recipe) {
                if c.get(Control(53, first, 0)) != Some(0)
                    || c.get(Control(98, first, i32::from(produced[0]))).is_some()
                { return Err(invalid()); }
                water::open_ration(defs, item).ok_or_else(invalid)?;
                continue;
            }
            defs.stamp_handcraft(recipe, &consumed, &mut item.group)
                .ok_or_else(invalid)?;
            if defs.kind(&item.group[8..]) != Some(item.control.2) {
                return Err(invalid());
            }
        }
    }
    spools.balanced(storage, defs, c).ok_or_else(invalid)?;
    Ok(inherited)
}

// Ingredient states are final after restoring appliance and water
// history. Reconstruct the initial serving before any later consumption.
pub(in crate::server::inventory::storage) fn restore_opened_jars(
    storage: &mut Storage, defs: &Definitions, c: &Controls, entries: Vec<InheritedFood>,
) -> io::Result<()> {
    for entry in entries {
        let (input, first) = match entry {
            InheritedFood::Seed { recipe, position, input } => {
                let item = storage.materials.get(&input).ok_or_else(invalid)?;
                let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
                if c.get(Control(28, input, 0)).is_some() { return Err(invalid()); }
                let meal = match state.food {
                    Some(raw) if raw.thermal => Some(cold::saved_food(c, input, raw).ok_or_else(invalid)?),
                    other => other,
                };
                defs.check_seed_input(recipe, position, item.group[15], &state, meal).ok_or_else(invalid)?;
                continue;
            }
            InheritedFood::Jar { input, output } => (input, output),
            InheritedFood::Baked { input, servings } => {
                let source = storage.materials.get(&input).ok_or_else(invalid)?;
                let state = defs.describe(&source.group[8..]).ok_or_else(invalid)?;
                let batch = state.food.and_then(|f| cold::saved_food(c, input, f)).ok_or_else(invalid)?;
                if !recipes::FoodPack::Baked.allows(batch)
                    || batch.portion() != state.definition.food.ok_or_else(invalid)?.portion()
                    || state.condition != state.definition.maximum || state.favorite || state.repaired != 0
                    || state.flags & !0x0200_6000 != 0 || source.group[15] & !0x45 != 0
                { return Err(invalid()); }
                for (i, id) in servings.into_iter().enumerate() {
                    let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
                    let base = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
                    let food = base.food.and_then(|f| recipes::FoodPack::Baked.serving(batch, f, i)).ok_or_else(invalid)?;
                    cold::verify_opening(c, id, food, batch)?;
                    item.portion(&base, food).ok_or_else(invalid)?;
                    if c.get(Control(88, id, 0)).is_some() || defs.kind(&item.group[8..]) != Some(item.control.2) {
                        return Err(invalid());
                    }
                }
                continue;
            }
            InheritedFood::Breakfast { bowl, mix } => {
                let dish = storage.materials.get(&bowl).ok_or_else(invalid)?;
                let state = defs.describe(&dish.group[8..]).ok_or_else(invalid)?;
                if !mix.full_bowl(&state)
                    || state.condition != state.definition.maximum || state.favorite || state.repaired != 0
                { return Err(invalid()); }
                continue;
            }
            InheritedFood::Beans { bowl, input, output } => {
                let dish = storage.materials.get(&bowl).ok_or_else(invalid)?;
                let state = defs.describe(&dish.group[8..]).ok_or_else(invalid)?;
                if state.fluid.and_then(|f| f.pour_ml()) != Some(0)
                    || state.condition != state.definition.maximum || state.favorite || state.repaired != 0
                { return Err(invalid()); }
                let tin = storage.materials.get(&input).ok_or_else(invalid)?;
                let source = defs.describe(&tin.group[8..]).ok_or_else(invalid)?;
                if source.condition != source.definition.maximum || source.favorite || source.repaired != 0
                    || source.flags & !0x0200_6001 != 0 || tin.group[15] & !0x45 != 0
                    || source.flags & 1 != 0 && source.craft_counts.is_none() && !source.no_label
                { return Err(invalid()); }
                let meal = source.food.and_then(|f| cold::saved_food(c, input, f)).ok_or_else(invalid)?;
                let target = storage.materials.get_mut(&output).ok_or_else(invalid)?;
                let state = defs.describe(&target.group[8..]).ok_or_else(invalid)?;
                let final_heat = state.food.ok_or_else(invalid)?;
                let mut start = final_heat.served_beans(meal).ok_or_else(invalid)?;
                cold::verify_opening(c, output, start, meal)?;
                // C88 on this bowl includes carried cooking progress. Later
                // heating can only advance it, and can change its penalties.
                if final_heat.cooking_time < start.cooking_time
                    || start.cooking_time > 0. && c.revision(Control(88, output, 0)) == 1
                        && heater::packed(final_heat) != heater::packed(start)
                { return Err(invalid()); }
                start.cooking_time = final_heat.cooking_time;
                start.last_cook_minute = final_heat.last_cook_minute;
                start.cooked = final_heat.cooked;
                start.burnt = final_heat.burnt;
                start.cooked_in_microwave = final_heat.cooked_in_microwave;
                start.unhappy = final_heat.unhappy;
                start.boredom = final_heat.boredom;
                start.thirst = final_heat.thirst;
                target.portion(&state, start).ok_or_else(invalid)?;
                continue;
            }
        };
        let sealed = storage.materials.get(&input).ok_or_else(invalid)?;
        let state = defs.describe(&sealed.group[8..]).ok_or_else(invalid)?;
        let meal = cold::saved_food(c, input, state.food.ok_or_else(invalid)?).ok_or_else(invalid)?;
        if !meal.preserves || state.favorite || state.condition != state.definition.maximum
            || state.flags & !0x0200_2000 != 0 || state.repaired != 0
            || meal.portion() != state.definition.food.ok_or_else(invalid)?.portion()
        { return Err(invalid()); }
        let target = storage.materials.get_mut(&first).ok_or_else(invalid)?;
        let state = defs.describe(&target.group[8..]).ok_or_else(invalid)?;
        let start = state.food.and_then(|f| f.inherit_jar(meal)).ok_or_else(invalid)?;
        cold::verify_opening(c, first, start, meal)?;
        target.portion(&state, start).ok_or_else(invalid)?;
    }
    Ok(())
}
