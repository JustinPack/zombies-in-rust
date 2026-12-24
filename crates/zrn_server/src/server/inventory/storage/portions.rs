//! A portion is a mutation of a physical item, not a new item or a template.
//! Keep the exact f32 values after each serving; rounding a percentage on
//! recovery would change mass, grouping and subsequent serving sizes.
use super::*;

fn key(id: i32, slot: i32) -> Control {
    Control(28, id, slot)
}
pub(super) fn portion_edits(id: i32, remaining: Option<Food>) -> Vec<(Control, i64)> {
    let values = remaining.map_or([0.; 11], |f| f.portion());
    let mut edits = vec![(key(id, 0), i64::from(values[0].to_bits()))];
    for (n, pair) in values[1..].as_chunks::<2>().0.iter().enumerate() {
        let word = (u64::from(pair[0].to_bits()) << 32) | u64::from(pair[1].to_bits());
        edits.push((key(id, n as i32 + 1), word as i64));
    }
    edits
}
impl Stored {
    pub(super) fn portion(&mut self, state: &definitions::ItemState<'_>, food: Food) -> Option<()> {
        let Control(23, id, kind) = self.control else {
            return None;
        };
        if kind < food::FOOD || !food.valid() || state.food.is_none() {
            return None;
        }
        self.group.truncate(8 + state.base_end);
        // RecipeCodeOnCooked.nameCakePrep changes the title of the same
        // physical cake. Replay from the first cooked minute, never C27.
        if food.name_cake && (food.cooked || food.burnt) && !state.food?.cooked && !state.food?.burnt {
            let title = state.definition.cake_title.as_deref()?;
            if state.flags & (1 | 8 | 64) != 0 || self.group[15] & 64 == 0 { return None; }
            let flags = 8 + state.flags_at;
            self.group.get_mut(flags..flags + 4)?.copy_from_slice(&(state.flags | 8 | 64).to_be_bytes());
            let at = flags + 4 + 2 * usize::from(state.flags & 4 != 0);
            let mut name = Vec::new();
            stock::utf(&mut name, title.as_bytes());
            self.group.splice(at..at, name);
        }
        // InventoryItem.save dispatches getCurrentUses virtually. The optional
        // int precedes the condition and disappears for a one-point remainder.
        let end = 16 + 4 * usize::from(self.group[15] & 1 != 0);
        self.group[15] &= !1;
        self.group.drain(16..end);
        if food.uses() != 1 {
            self.group[15] |= 1;
            self.group.splice(16..16, food.uses().to_be_bytes());
        }
        food.encode(&mut self.group);
        let len = self.group.len() - 8;
        if len > 512 {
            return None;
        }
        self.group[4..8].copy_from_slice(&(len as u32).to_be_bytes());
        self.token = Issued::Material(id, kind, food.mass(state.definition.weight));
        Some(())
    }
}
impl Storage {
    pub(super) fn restore_portions(
        &mut self,
        defs: &Definitions,
        c: &Controls,
        replacements: &BTreeSet<i32>,
        after_melt: bool,
    ) -> io::Result<()> {
        for (Control(k, id, slot), value) in c.entries() {
            if (k != 28 && k != 29) || replacements.contains(&id) != after_melt {
                continue;
            }
            let item = self.materials.get_mut(&id).ok_or_else(invalid)?;
            let location = c.get(item.control).ok_or_else(invalid)?;
            if item.control.2 < food::FOOD {
                return Err(invalid());
            }
            if k == 29 {
                let registry = u16::from_be_bytes([item.group[8], item.group[9]]);
                if slot != 0 || c.get(Control(25, id, i32::from(registry))).is_none() {
                    return Err(invalid());
                }
                continue;
            }
            if !(0..=5).contains(&slot) || c.get(key(id, 0)).is_none() {
                return Err(invalid());
            }
            if slot != 0 {
                continue;
            }
            let mut values = [0.; 11];
            values[0] = f32::from_bits(u32::try_from(value).map_err(|_| invalid())?);
            for (n, pair) in values[1..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let child = key(id, n as i32 + 1);
                let word = c.get(child).ok_or_else(invalid)? as u64;
                if c.revision(child) != c.revision(key(id, 0)) {
                    return Err(invalid());
                }
                pair[0] = f32::from_bits((word >> 32) as u32);
                pair[1] = f32::from_bits(word as u32);
            }
            if location == 0
                && c.get(Control(74, id, 0)).is_none()
                && c.get(Control(76, id, 0)).is_none()
            {
                if values.iter().any(|v| v.to_bits() != 0) {
                    return Err(invalid());
                }
                continue;
            }
            let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
            let remaining = state
                .food
                .and_then(|f| f.with_portion(values, c.revision(key(id, 0))))
                .ok_or_else(invalid)?;
            item.portion(&state, remaining).ok_or_else(invalid)?;
        }
        Ok(())
    }
}

// EatFood uses Nutrition.save followed by the sized pre-consumption item.
// Food.save starts with age and lastAged. Project those from the same clock
// instant as the serving, without materializing elapsed hours in its origin.
pub(super) fn eaten(
    online: i16,
    share: f32,
    nutrition: [f32; 5],
    group: &[u8],
    base_end: usize,
    current: Food,
) -> Vec<u8> {
    let mut out = crate::server::network_frame::PacketKind::EatFood.start_packet();
    out.extend(online.to_be_bytes());
    out.extend(share.to_be_bytes());
    for n in nutrition {
        out.extend(n.to_be_bytes());
    }
    let age = 8 + base_end;
    if current.thermal {
        let at = out.len();
        out.extend_from_slice(&group[4..age]);
        current.encode(&mut out);
        let len = out.len() - at - 4;
        out[at..at + 4].copy_from_slice(&(len as u32).to_be_bytes());
        return out;
    }
    out.extend_from_slice(&group[4..age]);
    out.extend(current.age.to_be_bytes());
    out.extend(current.last.to_be_bytes());
    out.extend_from_slice(&group[age + 8..]);
    out
}

// The stock meal originates in a timed action. A client copy of packet 90
// is never a request to eat. Validate its envelope only to identify an
// already-delivered personal item for correction. Neither the callback nor
// Nutrition.load may be driven by an incoming item image.
fn correction_target(mut b: &[u8], defs: &Definitions) -> Option<(i32, u16)> {
    b = b.strip_prefix(&[0, 0])?;
    let share = f32::from_bits(stock::int(&mut b)?);
    if !(0.0..100.).contains(&share) {
        return None;
    }
    for _ in 0..5 {
        if !f32::from_bits(stock::int(&mut b)?).is_finite() {
            return None;
        }
    }
    let len = stock::int(&mut b)? as usize;
    if len != b.len() || !(8..=512).contains(&len) {
        return None;
    }
    defs.describe(b)?.food?;
    let registry = u16::from_be_bytes([b[0], b[1]]);
    let id = i32::from_be_bytes(b[3..7].try_into().ok()?);
    (id > 0).then_some((id, registry))
}
impl Host<'_> {
    pub(in crate::server) fn correct_meal(&mut self, i: usize, b: &[u8], ms: u64) -> bool {
        let p = &mut self.live[i];
        let Some((who, admission)) = p.inventory_actor(&self.world.app) else { return false };
        let w = &self.world;
        if p.overflow
            || p.out.len() >= 64
            || ms < p.fields_until
            || w.inventory.is_some()
            || !meals::delivered(p)
        {
            return true;
        }
        let Some((id, registry)) = correction_target(b, &w.pack.items) else {
            return true;
        };
        // A late report can refer to the last serving of an item already
        // removed. Only the original admission and the exact spent revision
        // can receive that correction. Never repeat eating or tin creation.
        if !p.known_keys.contains(&id) && p.meals.consumed_by(w, who.owner, admission, id, registry)
        {
            if let Some(profile) = w.records.get(&who.owner).and_then(|r| r.profile.as_ref())
                && let Some(stats) = self.survival.meal_correction(who, p.link, &profile.body)
            {
                p.fields_until = ms.saturating_add(150);
                p.notify(stats);
                trade::delta(p, who.online(), &[id], &[]);
            }
            return true;
        }
        if !p.known_keys.contains(&id)
            || w.storage.parents.contains_key(&id)
            || !w.storage.equippable(&w.controls, who.owner, id)
        {
            return true;
        }
        let data = &w.storage.materials[&id].group[8..];
        if data[..2] != registry.to_be_bytes() {
            return true;
        }
        let Some(state) = w.pack.items.describe(data) else {
            return true;
        };
        let Some(food) = state.food else { return true };
        let Some(profile) = w.records.get(&who.owner).and_then(|r| r.profile.as_ref()) else {
            return true;
        };
        let Some(stats) = self.survival.meal_correction(who, p.link, &profile.body) else {
            return true;
        };
        p.fields_until = ms.saturating_add(150);
        p.notify(stats);
        if let Some(fields) = fields::serving_frame(who.online(), id, &state) {
            p.notify(fields);
        }
        p.notify(food_stats(who.online(), id, &state, food.aged(&w.clock)));
        true
    }
}

// Packet 136 updates the existing object, preserving hand and queued action
// references. Unlike the save header the stats bitset always has poison power.
pub(super) fn food_stats(
    online: i16,
    id: i32,
    state: &definitions::ItemState<'_>,
    f: Food,
) -> Vec<u8> {
    food_stats_at(Address::Player(online), id, state, f)
}

pub(super) fn food_stats_at(
    address: Address<'_>,
    id: i32,
    state: &definitions::ItemState<'_>,
    f: Food,
) -> Vec<u8> {
    let mut b = crate::server::network_frame::PacketKind::ItemStats.start_packet();
    address.write(&mut b).expect("bound food address");
    for n in [id, i32::from(state.condition), f.uses(), 0] {
        b.extend(n.to_be_bytes());
    }
    b.push(0);
    b.extend(f.heat.to_be_bytes());
    b.push(1);
    let pos = b.len();
    b.extend([0; 4]);
    let mut bits = 262144 | u32::from(f.frozen);
    bits |= u32::from(f.cooked) * 4 | u32::from(f.burnt) * 8;
    for (bit, value) in [
        (16, f.cooking_time), (32, f.minutes_to_cook),
        (64, f.minutes_to_burn), (128, f.hunger),
    ] {
        if value != 0. {
            bits |= bit;
            b.extend(value.to_be_bytes());
        }
    }
    if f.nutrients.iter().any(|v| *v != 0.) {
        bits |= 256;
        for n in f.nutrients {
            b.extend(n.to_be_bytes());
        }
    }
    // Bit order is also the wire order. Cold and food sickness
    // use signed integers between the floating-point effects.
    if f.effective_thirst() != 0. {
        bits |= 512;
        b.extend(f.effective_thirst().to_be_bytes());
    }
    if f.flu_reduction() != 0 {
        bits |= 1024;
        b.extend(f.flu_reduction().to_be_bytes());
    }
    for (bit, n) in [(2048, f.pain_reduction()), (4096, f.endurance)] {
        if n != 0. {
            bits |= bit;
            b.extend(n.to_be_bytes());
        }
    }
    if f.food_sickness_change() != 0 {
        bits |= 8192;
        b.extend(f.food_sickness_change().to_be_bytes());
    }
    for (bit, n) in [
        (16384, f.effective_stress()),
        (32768, f.fatigue),
        (65536, f.effective_unhappy()),
        (131072, f.mood(f.boredom)),
    ] {
        if n != 0. {
            bits |= bit;
            b.extend(n.to_be_bytes());
        }
    }
    b.push(f.food_power());
    if f.detection_level() >= 0 {
        bits |= 524288;
        b.push(f.detection_level() as u8);
    }
    if f.base != 0. {
        bits |= 2097152;
        b.extend(f.base.to_be_bytes());
    }
    if state.custom_name.is_some() {
        bits |= 16777216;
    }
    stock::utf(
        &mut b,
        state
            .custom_name
            .as_deref()
            .unwrap_or(&state.definition.name)
            .as_bytes(),
    );
    b.extend((state.definition.weight as f32 / 1000.).to_be_bytes());
    b[pos..pos + 4].copy_from_slice(&bits.to_be_bytes());
    b.push(0);
    b
}
