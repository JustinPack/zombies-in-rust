//! A spent serving leaves one reusable vessel. The empty item has a new
//! creation identity and may then be filled, moved or traded independently.
use super::*;

fn key(id: i32) -> Control {
    Control(61, id, 0)
}

fn replacement(
    defs: &Definitions,
    original: &definitions::ItemState<'_>,
    id: i32,
) -> Option<(Stored, u16, u8)> {
    if original.repaired != 0 {
        return None;
    }
    let (reg, d) = defs.loot_item(original.food?.empty_vessel()?)?;
    // InventoryItem.Use copies the selected mug model to the
    // empty vessel. The definition pair shares a model order.
    let appearance = original.model_index.map(u8::try_from).transpose().ok()?;
    let condition = if original.definition.maximum == d.maximum {
        original.condition
    } else {
        (d.maximum as f32 * (original.condition as f32 / original.definition.maximum as f32)) as u8
    };
    let (mut tin, _) = factory::instantiate_rolled(
        defs,
        reg,
        id,
        condition,
        0.,
        0.,
        None,
        d.fluid.is_some().then_some(0),
        false,
        None,
        None,
        None,
        None,
        appearance,
    )?;
    if original.favorite {
        let state = defs.describe(&tin.group[8..])?;
        let offset = 8 + state.flags_at;
        tin.group[offset..offset + 4].copy_from_slice(&(state.flags | 16384).to_be_bytes());
        if !defs.describe(&tin.group[8..])?.favorite {
            return None;
        }
    }
    Some((tin, reg, condition))
}

pub(super) fn stage(
    w: &WorldHost<'_>,
    who: Identity,
    original: &definitions::ItemState<'_>,
    source: i32,
    edits: &mut Vec<(Control, i64)>,
    image: &mut Carried,
) -> Option<Stored> {
    let id = w.storage.available_ids(&w.controls).next()?;
    let (tin, registry, condition) = replacement(&w.pack.items, original, id)?;
    if w.controls.get(key(source)).is_some()
        || image.insert(tin.token, (id, tin.group.clone())).is_some()
    {
        return None;
    }
    edits.extend([
        (key(source), i64::from(id)),
        (Control(25, id, i32::from(registry)), i64::from(condition)),
        (tin.control, who.owner.0 as i64),
    ]);
    if w.pack.items.loot_definition(registry)?.fluid.is_some() {
        edits.push((Control(53, id, 0), 0));
    }
    if let Some(index) = original.model_index {
        edits.push((Control(120, id, 0), i64::from(index) + 1));
    }
    Some(tin)
}

pub(super) fn restore(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    let mut outputs = BTreeSet::new();
    for (Control(tag, source, slot), value) in c.entries() {
        if slot != 0 || !matches!(tag, 28 | 61) {
            continue;
        }
        let item = storage.materials.get(&source).ok_or_else(invalid)?;
        let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let meal = state.food.ok_or_else(invalid)?;
        if meal.base == 0. && !meal.hot_drink()
            || meal.cant_eat && (tag == 61 || value == 0)
        {
            return Err(invalid());
        }
        if tag == 28 {
            if (value == 0 && meal.empty_vessel().is_some()) != c.get(key(source)).is_some() {
                return Err(invalid());
            }
            continue;
        }
        let id = i32::try_from(value).map_err(|_| invalid())?;
        let prior = u16::from_be_bytes([item.group[8], item.group[9]]);
        if c.get(item.control) != Some(0)
            || c.revision(item.control) < 2
            || c.get(Control(28, source, 0)) != Some(0)
            || source >= id && c.get(Control(25, source, i32::from(prior))).is_some()
            || !outputs.insert(id)
        {
            return Err(invalid());
        }
        let (tin, registry, condition) = replacement(defs, &state, id).ok_or_else(invalid)?;
        let vessel = defs.loot_definition(registry).ok_or_else(invalid)?;
        let appearance = state.model_index.map(|index| i64::from(index) + 1);
        let saved = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        if saved.control != tin.control
            || c.get(Control(120, id, 0)) != appearance
            || c.get(Control(53, id, 0)) != vessel.fluid.is_some().then_some(0)
            || c.get(Control(25, id, i32::from(registry))) != Some(i64::from(condition))
            || c.revision(tin.control) == 1 && c.get(tin.control).is_none_or(|v| v <= 0)
        {
            return Err(invalid());
        }
        // The new vessel may have been renamed or unfavorited
        // since consumption. Replay those edits over the inherited
        // favorite instead of replacing them with the original.
        if c.get(Control(27, id, 0)).is_some() {
            fields::matches_preferences(defs, c, id, saved, &tin.group[8..])
                .ok_or_else(invalid)?;
        } else {
            *saved = tin;
        }
    }
    Ok(())
}
