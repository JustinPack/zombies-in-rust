//! Prepared supplies. An unmodified source item has no control row.
//! On first pickup it acquires exactly one positive owner, negative furniture
//! location or zero (consumed or mounted on a window).
use super::super::{definitions::ORDINARY, food::FOOD};
use super::*;
const FIRST_RECOVERED: i32 = 0x6400_0000;
const MAX_RECOVERED: i32 = 8192;
// Cheap rejection before allocating grants or rebuilding owners. Final
// admission measures each complete profile including the kit and worn table.
pub(super) const MAX_CARRIED: usize = groups::PROFILE_BYTES / groups::MIN_GROUP;
const HAMMER: i32 = 11;
const NAIL: i32 = 12;
pub(in crate::server) const SHEET: i32 = 13;
pub(in crate::server) const BULB: i32 = 14;
pub(super) const BATTERY: i32 = 15;
const KEY: i32 = 16;
pub(in crate::server::inventory) fn weight(kind: i32) -> u64 {
    match kind {
        1..=10 => 3000,
        HAMMER => 1500,
        NAIL | KEY => 50,
        SHEET => 1000,
        BULB => 300,
        BATTERY => 100,
        FOOD.. => (kind - FOOD) as u64,
        ORDINARY.. => (kind - ORDINARY) as u64,
        _ => unreachable!("validated supply kind"),
    }
}
fn key_code(data: &[u8]) -> Option<i32> {
    let tail = data.get(data.len().checked_sub(5)?..)?;
    let code = i32::from_be_bytes(tail[..4].try_into().ok()?);
    (data.len() >= 13 && tail[4] == 0 && code > 0).then_some(code)
}
fn uses(data: &[u8]) -> Option<i64> {
    let n = match data.get(7..)? {
        [0x41, a, b, c, d, 2, 0, 32 | 96, 0, 0, 0, 0, 0] => u32::from_be_bytes([*a, *b, *c, *d]),
        [0x40, 2, 0, 32 | 96, 0, 0, 0, 0, 0] => 1,
        _ => return None,
    };
    (n <= 142).then_some(i64::from(n))
}

pub(super) fn material(data: &[u8]) -> Option<i32> {
    if !(8..=256).contains(&data.len()) || data[2] != 255 {
        return None;
    }
    let registry = u16::from_be_bytes([data[0], data[1]]);
    if registry == 3179 {
        return uses(data).map(|_| BATTERY);
    }
    if data[7] & !0x44 != 0 {
        return None;
    }
    let condition = if data[7] & 4 != 0 {
        i32::from(*data.get(8)?)
    } else {
        10
    };
    match registry {
        1097 if key_code(data).is_some() => Some(KEY),
        3995 if data[7] == 0x40 => Some(SHEET),
        1150 if condition > 0
            && matches!(
                &data[7..],
                [0x40, 2, 0, 32 | 96, 0, 0, 0, 0, 0] | [0x44, _, 2, 0, 32 | 96, 0, 0, 0, 0, 0]
            ) =>
        {
            Some(BULB)
        }
        4772 if (1..=10).contains(&condition) => Some(condition),
        4398 if (1..=10).contains(&condition) => Some(HAMMER),
        474 if data[7] & 4 == 0 => Some(NAIL),
        _ => None,
    }
}
pub(super) fn stored(id: i32, kind: i32, data: &[u8]) -> Stored {
    let mut group = 1u32.to_be_bytes().to_vec();
    group.extend((data.len() as u32).to_be_bytes());
    group.extend(data);
    group[11..15].copy_from_slice(&id.to_be_bytes());
    Stored {
        bag: None,
        token: Issued::Material(id, kind, weight(kind) as u32),
        control: Control(23, id, kind),
        group,
    }
}
fn recovered(id: i32, condition: i32) -> Stored {
    let mut data = 4772u16.to_be_bytes().to_vec();
    data.push(255);
    data.extend(id.to_be_bytes());
    if condition == 10 {
        data.push(0)
    } else {
        data.extend([4, condition as u8]);
    }
    data.extend([0; 4]); // default subclass overrides
    stored(id, condition, &data)
}
fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (v, tail) = b.split_at_checked(N)?;
    *b = tail;
    v.try_into().ok()
}
pub(super) fn source_id(id: i32) -> bool {
    id > 0
        && !(0x6000_0000..0x6000_0200).contains(&id)
        && !(0x6100_0000..0x6101_0000).contains(&id)
        && !(0x6200_0000..0x6201_0000).contains(&id)
        && !(0x6300_0000..0x6301_0000).contains(&id)
        && !(FIRST_RECOVERED..FIRST_RECOVERED + MAX_RECOVERED).contains(&id)
}
impl BoxSite {
    // Install a complete decoded bag tree or leave the entire group opaque.
    pub(super) fn import(
        &mut self,
        mut b: &[u8],
        defs: &Definitions,
        known: Option<(&Catalog, Entry)>,
        source_ids: &mut BTreeSet<i32>,
        nested: &mut BTreeMap<i32, Stored>,
    ) -> Option<()> {
        if b.len() > 65536 {
            return None;
        }
        take::<1>(&mut b)?;
        let groups = u16::from_be_bytes(take(&mut b)?);
        self.original_groups = groups;
        let mut ids = BTreeSet::new();
        let mut expanded = 0usize;
        for _ in 0..groups {
            let start = self.range.end - b.len();
            let mut members = Vec::new();
            let run = groups::read_run(&mut b, LIMIT)?;
            let n = run.count();
            let data = run.body;
            let kind = material(data).or_else(|| defs.kind(data)).or_else(|| {
                let (catalog, entry) = known?;
                let id = i32::from_be_bytes(data[3..7].try_into().ok()?);
                let item = catalog
                    .items
                    .iter()
                    .find(|i| i.home == entry.key && i.id == id)?;
                Some(ORDINARY + item.weight as i32)
            });
            if kind.is_some() && self.items.len() + n > LIMIT {
                return None;
            }
            // Keep already supported small source groups intact, including
            // highly compressed large records. Larger imports must fit a
            // full site projection before allocating the expanded records.
            if kind.is_some() {
                expanded = expanded.checked_add(run.expanded_bytes()?)?;
                if self.items.len() + n > 64 && expanded > SITE_BYTES {
                    return None;
                }
            }
            for id in run.ids() {
                factory::note_source(source_ids, id);
                if !ids.insert(id) || !source_id(id) {
                    return None;
                }
                if let Some(kind) = kind {
                    members.push(id);
                    self.items.insert(id, stored(id, kind, data));
                } else if let Some((bag, children)) = bags::decode(defs, id, data) {
                    expanded = expanded.checked_add(bag.group.len())?;
                    if self.items.len() >= LIMIT
                        || self.items.len() >= 64 && expanded > SITE_BYTES
                        || (n != 1 && !children.is_empty())
                    {
                        return None;
                    }
                    for &child in children.keys() {
                        if !ids.insert(child) {
                            return None;
                        }
                        factory::note_source(source_ids, child);
                    }
                    nested.extend(children);
                    members.push(id);
                    self.items.insert(id, bag);
                }
            }
            if !members.is_empty() {
                self.sources.push(SourceGroup {
                    range: start..self.range.end - b.len(),
                    ids: members,
                });
            }
        }
        (b.len() == 1 && !self.items.is_empty() && self.items.len() <= LIMIT).then_some(())
    }
}
pub(in crate::server) fn held(controls: &Controls, owner: OwnerId) -> [Option<i32>; 2] {
    [0, 1].map(|slot| {
        controls
            .get(Control(24, owner.0 as i32, slot))
            .filter(|v| *v != 0)
            .map(|id| id as i32)
    })
}
fn carried(controls: &Controls, owner: i32) -> impl Iterator<Item = Control> + '_ {
    controls.carried(owner)
}
pub(in crate::server) fn sheet(c: &Controls, owner: i32) -> Option<i32> {
    carried(c, owner).find_map(|Control(_, id, k)| (k == SHEET).then_some(id))
}
pub(in crate::server) fn can_carry(c: &Controls, owner: i32) -> bool {
    carried(c, owner).count() < MAX_CARRIED
}
pub(in crate::server) fn transfer(
    c: &Controls,
    transfers: &[(Issued, i32, i32)],
    changes: &mut Vec<(Control, i64)>,
) -> bool {
    let mut counts = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for &(token, from, to) in transfers {
        let (Issued::Material(id, kind, _) | Issued::Bag(id, kind, ..)) = token else {
            continue;
        };
        let k = Control(23, id, kind);
        if c.get(k) != Some(i64::from(from))
            || !ids.insert(id)
            || held(c, OwnerId(from as u64)).contains(&Some(id))
            || clothing::bags(c, OwnerId(from as u64)).contains(&Some(id))
        {
            return false;
        }
        *counts.entry(from).or_insert(0i32) -= 1;
        *counts.entry(to).or_default() += 1;
        changes.push((k, i64::from(to)));
    }
    counts.into_iter().all(|(owner, n)| {
        (0..=MAX_CARRIED as i32).contains(&(carried(c, owner).count() as i32 + n))
    })
}
impl Storage {
    pub(super) fn restore_materials(&mut self, c: &Controls) -> io::Result<()> {
        for s in &mut self.sites {
            let initial = s
                .items
                .values()
                .filter(|item| !spoilage::original_consumed(s, item, c))
                .count();
            s.items.retain(|_, item| c.get(item.control).is_none());
            // A fully decoded source can also be marked by a deposit. An
            // opaque source can only have been touched by removing an item.
            if s.populated()
                && c.get(s.marker()) != Some(0)
                && (!s.looted || !s.writable())
                && s.looted != (s.items.len() != initial)
            {
                return Err(invalid());
            }
        }
        let mut owners = BTreeMap::new();
        for (key @ Control(k, id, kind), v) in c.entries() {
            if k != 23 {
                continue;
            }
            if (FIRST_RECOVERED..FIRST_RECOVERED + MAX_RECOVERED).contains(&id) {
                if id != FIRST_RECOVERED + self.recovered || !(1..=10).contains(&kind) {
                    return Err(invalid());
                }
                self.materials.insert(id, recovered(id, kind));
                self.recovered += 1;
            }
            if self.materials.get(&id).is_none_or(|i| i.control != key)
                || v > 64
                || (matches!(kind, HAMMER | KEY) && v == 0)
                || ((ORDINARY..FOOD).contains(&kind)
                    && v == 0
                    && c.get(Control(45, id, 0)).is_none()
                    && c.get(Control(48, id, 0)).is_none()
                    && c.get(Control(95, id, 0)).is_none()
                    && c.get(Control(102, id, 0)).is_none()
                    && c.get(Control(108, id, 0)).is_none()
                    && c.get(Control(113, id, 0)).is_none()
                    // Only restore_reading may authorize a completed
                    // single-use magazine as a consumed ordinary item.
                    && c.get(Control(35, id, 0)) != Some(-1)
                    && c.get(Control(33, id, 0)) != Some(0))
                || (kind >= FOOD
                    && v == 0
                    && c.get(Control(28, id, 0)) != Some(0)
                    && c.get(Control(74, id, 0)).is_none()
                    && c.get(Control(76, id, 0)).is_none()
                    && c.get(Control(45, id, 0)).is_none())
            {
                return Err(invalid());
            }
            if v > 0 {
                let count = owners.entry(v).or_insert(0usize);
                *count += 1;
                if *count > MAX_CARRIED {
                    return Err(invalid());
                }
            }
        }
        for (Control(k, owner, slot), v) in c.entries() {
            if k == 24
                && (!(0..=1).contains(&slot)
                    || (v != 0
                        && !self.equippable(
                            c,
                            OwnerId(owner as u64),
                            i32::try_from(v).map_err(|_| invalid())?,
                        )))
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
    pub(in crate::server) fn issued<'a>(
        &'a self,
        c: &'a Controls,
        owner: OwnerId,
    ) -> impl Iterator<Item = (Issued, (i32, Vec<u8>))> + 'a {
        carried(c, owner.0 as i32).map(|key| {
            let item = &self.materials[&key.1];
            (item.token, (key.1, item.group.clone()))
        })
    }
    pub(in crate::server) fn has_key(&self, c: &Controls, owner: OwnerId, code: i32) -> bool {
        // Only key rings expose child keys for entry. A key in a wallet
        // or general bag must first be removed, even when equipped.
        carried(c, owner.0 as i32).any(|k| self.contains_key_code(k.1, code))
    }
    fn contains_key_code(&self, id: i32, code: i32) -> bool {
        let item = &self.materials[&id];
        if item.control.2 == KEY {
            return key_code(&item.group[8..]) == Some(code);
        }
        item.bag.as_ref().is_some_and(|b| {
            b.keyring_contents()
                .any(|child| self.contains_key_code(child, code))
        })
    }
    pub(in crate::server) fn lamp_supply(
        &self,
        c: &Controls,
        owner: i32,
        id: i32,
        battery: bool,
    ) -> Option<(Control, i64)> {
        let item = self.materials.get(&id)?;
        if item.control.2 != if battery { BATTERY } else { BULB }
            || c.get(item.control) != Some(i64::from(owner))
        {
            return None;
        }
        let data = if battery {
            uses(&item.group[8..])?
        } else {
            0xffffff
        };
        Some((item.control, data))
    }

    pub(in crate::server) fn held_rain_cover(
        &self,
        defs: &Definitions,
        c: &Controls,
        owner: OwnerId,
    ) -> bool {
        self.held_equipment(defs, c, owner, |spec| spec.rain_cover)
    }

    // Ordinary worn slots are owner controls. Avoid attributing
    // effects from a bag inside another bag or a stale binding.
    // Only the clothing subtotal takes the sandbox multiplier.
    pub(in crate::server) fn worn_modifiers(
        &self, defs: &Definitions, c: &Controls, owner: OwnerId,
    ) -> (f32, f32, f32) {
        let (mut clothing_total, mut bags_total, mut defense) = (0., 0., 0f32);
        for (index, id) in clothing::bags(c, owner).into_iter().enumerate() {
            let Some(id) = id else { continue };
            let Some((slot, _, _, data)) = self.wearable_bag(defs, c, owner, id) else {
                continue;
            };
            if slot != index { continue; }
            let Some(state) = defs.describe(data) else { continue };
            let (discomfort, protection) = state.definition.wear_effects();
            if index >= clothing::EYES {
                clothing_total += discomfort;
                defense = defense.max(protection);
            } else {
                bags_total += discomfort;
            }
        }
        (clothing_total, bags_total, defense)
    }

    // Apply each occupied worn and hand slot in order. The
    // container's actual contents determine its speed penalty.
    pub(in crate::server) fn bag_pace(
        &self, defs: &Definitions, c: &Controls, owner: OwnerId, organizing: i8,
    ) -> f32 {
        let delta = |id: i32| -> Option<f32> {
            let item = self.materials.get(&id)?;
            if id <= 0 || self.parents.contains_key(&id)
                || c.get(item.control) != Some(owner.0 as i64)
            {
                return None;
            }
            let bag = item.bag.as_ref()?;
            let spec = defs.describe(item.group.get(8..)?)?.definition;
            let rate = spec.bag_run_delta()?;
            let load = bag.pace_load(&self.materials, organizing)?;
            Some(rate * (1. + load / 2.))
        };
        let mut modifier = 1.;
        for (i, slot) in clothing::bags(c, owner).into_iter().enumerate() {
            if let Some(id) = slot
                && self.wearable_bag(defs, c, owner, id).is_some_and(|row| row.0 == i)
            {
                modifier += delta(id).unwrap_or(0.);
            }
        }
        for id in held(c, owner).into_iter().flatten() {
            modifier += delta(id).unwrap_or(0.);
        }
        modifier - 1.
    }

    pub(in crate::server) fn held_blood(
        &self, defs: &Definitions, c: &Controls, owner: OwnerId,
    ) -> f32 {
        let worn = clothing::bags(c, owner);
        let hands = held(c, owner);
        let mut total = 0.;
        for (slot, hand) in hands.iter().copied().enumerate() {
            let Some(id) = hand else { continue };
            if id <= 0 || hands[..slot].contains(&hand) || worn.contains(&hand)
                || self.parents.contains_key(&id)
            {
                continue;
            }
            let Some(item) = self.materials.get(&id) else { continue };
            if item.bag.is_none() || c.get(item.control) != Some(owner.0 as i64) {
                continue;
            }
            let Some(data) = item.group.get(8..) else { continue };
            let Some(state) = defs.describe(data) else { continue };
            if !state.definition.bag_covers_back { continue; }
            let Some(v) = definitions::Visual::read(data) else { continue };
            if v.full.strip_prefix("Base.") == Some(state.definition.name.as_str()) {
                total += f32::from(v.back[0]) / 255. * 100.;
            }
        }
        total
    }

    pub(in crate::server) fn held_no_sprint(
        &self,
        defs: &Definitions,
        c: &Controls,
        owner: OwnerId,
    ) -> bool {
        self.held_equipment(defs, c, owner, |spec| spec.no_sprint)
    }

    fn held_equipment(
        &self,
        defs: &Definitions,
        c: &Controls,
        owner: OwnerId,
        matches: impl Fn(&definitions::Equipment) -> bool,
    ) -> bool {
        held(c, owner).into_iter().flatten().any(|id| {
            let Some(item) = self.materials.get(&id) else {
                return false;
            };
            if self.parents.contains_key(&id) || c.get(item.control) != Some(owner.0 as i64) {
                return false;
            }
            item.group.get(8..10)
                .and_then(|raw| defs.loot_definition(u16::from_be_bytes(raw.try_into().ok()?)))
                .and_then(|d| d.equipment.as_deref())
                .is_some_and(&matches)
        })
    }

    pub(in crate::server) fn equippable(&self, c: &Controls, owner: OwnerId, id: i32) -> bool {
        !clothing::bags(c, owner).contains(&Some(id))
            && self
                .materials
                .get(&id)
                .is_some_and(|m| c.get(m.control) == Some(owner.0 as i64))
    }
    pub(in crate::server::inventory) fn wearable_bag<'a>(
        &self,
        defs: &'a Definitions,
        c: &Controls,
        owner: OwnerId,
        id: i32,
    ) -> Option<(usize, Control, &'a str, &[u8])> {
        let item = self.materials.get(&id)?;
        if self.parents.contains_key(&id)
            || c.get(item.control) != Some(owner.0 as i64)
        {
            return None;
        }
        let data = item.group.get(8..)?;
        let state = defs.describe(data)?;
        let d = state.definition;
        if state.condition == 0 || d.hidden || d.tags.iter().any(|s| s == "base:replaceprimary") {
            return None;
        }
        let slot = if item.bag.is_some() {
            d.bag?.slot?
        } else {
            fields::authentic_cosmetic(defs, c, id, item, false)?;
            d.cosmetic_slot()?
        };
        Some((slot, item.control, &d.name, data))
    }
    pub(super) fn restore_worn_bags(&self, defs: &Definitions, c: &Controls) -> io::Result<()> {
        for (Control(k, owner, index), value) in c.entries() {
            if k != 56 {
                continue;
            }
            if !(1..=64).contains(&owner) || !(0..clothing::BAG_LOCATIONS.len() as i32).contains(&index) {
                return Err(invalid());
            }
            if value == 0 {
                continue;
            }
            let id = i32::try_from(value).map_err(|_| invalid())?;
            let owner = OwnerId(owner as u64);
            let (slot, _, name, data) =
                self.wearable_bag(defs, c, owner, id).ok_or_else(invalid)?;
            if slot != index as usize || held(c, owner).contains(&Some(id))
                || clothing::exclusive(slot).is_some_and(|other| {
                    c.get(Control(56, owner.0 as i32, other as i32)).unwrap_or(0) != 0
                })
            {
                return Err(invalid());
            }
            clothing::bag_description(slot, name, data).ok_or_else(invalid)?;
        }
        Ok(())
    }
    pub(in crate::server) fn hand_group(&self, id: i32) -> &[u8] {
        &self.materials[&id].group[4..]
    }
    pub(in crate::server) fn register_plank(&mut self, id: i32, condition: i32) {
        debug_assert_eq!(id, FIRST_RECOVERED + self.recovered);
        self.materials.insert(id, recovered(id, condition));
        self.recovered += 1;
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::server) struct Supplies {
    pub plank: Control,
    pub nails: [Option<Control>; 2],
    tool: i32,
    hand_revisions: [i64; 2],
}
impl WorldHost<'_> {
    pub(in crate::server) fn supplies(
        &self,
        p: &Peer,
        remove: Option<u16>,
        legacy: bool,
    ) -> Option<Supplies> {
        let owner = p.active()?.owner;
        let who = owner.0 as i32;
        let c = &self.controls;
        let [primary, secondary] = held(c, owner);
        let tool = primary?;
        if c.get(Control(23, tool, HAMMER)) != Some(i64::from(who)) || !p.known_keys.contains(&tool)
        {
            return None;
        }
        let mut result = Supplies {
            plank: Control(23, 0, 0),
            nails: [None; 2],
            tool,
            hand_revisions: [0, 1].map(|slot| c.revision(Control(24, who, slot))),
        };
        if let Some(health) = remove {
            if !can_carry(c, who)
                || self.storage.recovered >= MAX_RECOVERED
                || !self.room_for_supply(owner, 3000)
            {
                return None;
            }
            result.plank = Control(
                23,
                FIRST_RECOVERED + self.storage.recovered,
                i32::from((health / 100).clamp(1, 10)),
            );
        } else {
            let available = || carried(c, who).filter(|k| p.known_keys.contains(&k.1));
            let planks = || available().filter(|k| (1..=10).contains(&k.2));
            result.plank = planks()
                .find(|k| Some(k.1) == secondary)
                .or_else(|| (!legacy).then(|| planks().next()).flatten())?;
            let mut nails = available().filter(|k| k.2 == NAIL);
            result.nails[0] = Some(nails.next()?);
            if legacy {
                result.nails[1] = Some(nails.next()?);
            }
        }
        Some(result)
    }
}
