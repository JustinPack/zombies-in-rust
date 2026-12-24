//! Control 33 overlays a validated drainable. Physical location and the
//! original material kind stay fixed when the remaining mass changes.
use super::*;

const ACTIVE: i64 = 1 << 20;

fn key(id: i32) -> Control {
    Control(33, id, 0)
}

pub(super) fn rewrite(
    defs: &Definitions,
    item: &mut Stored,
    uses: i32,
    active: bool,
) -> Option<i64> {
    let Control(23, id, kind) = item.control else {
        return None;
    };
    if kind != materials::BATTERY && !(definitions::ORDINARY..food::FOOD).contains(&kind) {
        return None;
    }
    let out=drained_group(defs,&item.group,uses,active)?;
    let after=defs.describe(&out[8..])?;
    if kind==materials::BATTERY && materials::material(&out[8..])!=Some(kind) {return None}
    item.token = Issued::Material(id, kind, after.weight);
    item.group = out;
    Some(i64::from(uses) | if active { ACTIVE } else { 0 })
}

fn drained_group(defs:&Definitions,group:&[u8],uses:i32,active:bool)->Option<Vec<u8>> {
    let data=group.get(8..)?;
    let state = defs.describe(data)?;
    let d = state.definition;
    let drain = d.drain?;
    if !(0..=drain.max_uses()).contains(&uses)
        || active && (!drain.switch || uses == 0 || state.condition == 0)
    {
        return None;
    }
    let mut out = group.get(..16)?.to_vec();
    out[15] &= !65;
    if uses != 1 {
        out[15] |= 1;
        out.extend(uses.to_be_bytes());
    }
    let start = 8 + 4 * usize::from(data[7] & 1 != 0);
    out.extend_from_slice(data.get(start..state.flags_at)?);
    let weight = drain.custom_mass(d.weight, uses);
    let flags =
        (state.flags & !(2 | 128)) | (u32::from(active) << 1) | (u32::from(weight.is_some()) << 7);
    if flags != 0 {
        out[15] |= 64;
        out.extend(flags.to_be_bytes());
    }
    // The only allowed fields before custom weight are repair count and
    // custom name. Preserve their original encoding and all later bytes.
    let head = state.flags_at + 4 * usize::from(data[7] & 64 != 0);
    let mut offset = head + 2 * usize::from(state.flags & 4 != 0);
    if state.flags & 8 != 0 {
        offset += 2 + state.custom_name.as_deref()?.len();
    }
    out.extend_from_slice(data.get(head..offset)?);
    if let Some(value) = weight {
        out.extend(value.to_be_bytes());
    }
    offset += 4 * usize::from(state.flags & 128 != 0);
    out.extend_from_slice(data.get(offset..)?);
    let len = out.len() - 8;
    out[4..8].copy_from_slice(&(len as u32).to_be_bytes());
    let after = defs.describe(&out[8..])?;
    (after.uses==uses && after.activated==active).then_some(out)
}

impl Definitions {
    pub(in crate::server) fn parked_drain(
        &self,source:&[u8],remaining:Option<i32>,consumers:u32,minutes:u64
    )->Option<(i32,f32,Vec<u8>)> {
        let state=self.describe(source)?;
        if state.definition.hidden || state.activated {return None}
        let spec=state.definition.drain?;
        let mut uses=remaining.unwrap_or(state.uses);
        if !(0..=state.uses).contains(&uses) {return None}
        // VehicleUtils applies the delta in both clamps. Each
        // consumer calls setUsedDelta separately, rounding per call.
        let delta=-0.000025f64*minutes as f64;
        for _ in 0..consumers {
            let charge=f64::from(spec.fraction(uses));
            let next=((charge+delta).max(0.)+delta).min(1.);
            uses=spec.uses_from_fraction(next as f32).min(uses);
        }
        let mut group=vec![0;8];
        group.extend(source);
        let image=drained_group(self,&group,uses,false)?;
        Some((uses,spec.fraction(uses),image[4..].to_vec()))
    }
}

// The factory takes a fraction of maximum uses. The per-charge script
// delta can be inexact, so dividing the fraction by that delta is wrong.
pub(super) fn initialize_fraction(
    defs: &Definitions,
    item: &mut Stored,
    fraction: f32,
    edits: &mut Vec<(Control, i64)>,
) -> Option<()> {
    if !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    let spec = defs.describe(&item.group[8..])?.definition.drain?;
    let uses = (spec.max_uses() as f32 * fraction) as i32;
    if uses != 0 {
        return stage(defs, item, uses, edits);
    }
    // A live zero-charge grant cannot also have a depletion receipt.
    if !spec.keep || spec.replacement.is_some() {
        return None;
    }
    let word = rewrite(defs, item, 0, false)?;
    edits.push((key(item.control.1), word));
    Some(())
}

pub(super) fn stage(
    defs: &Definitions,
    item: &mut Stored,
    uses: i32,
    edits: &mut Vec<(Control, i64)>,
) -> Option<()> {
    let state = defs.describe(&item.group[8..])?;
    if uses <= 0 || state.definition.drain.is_none() {
        return None;
    }
    if state.uses != uses {
        let word = rewrite(defs, item, uses, false)?;
        edits.push((key(item.control.1), word));
    }
    Some(())
}

pub(super) fn restore(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    let mut outputs = BTreeSet::new();
    for (k @ Control(tag, id, slot), word) in c.entries() {
        if tag == 61 && defs.stock_loot {
            let new = i32::try_from(word).map_err(|_| invalid())?;
            if !outputs.insert(new) { return Err(invalid()); }
        }
        if tag == 34 {
            let new = i32::try_from(word).map_err(|_| invalid())?;
            if slot != 0
                || c.revision(k) != 1
                || c.get(key(id)) != Some(0)
                || !outputs.insert(new)
                || id == new
            {
                return Err(invalid());
            }
        }
        if tag != 33 {
            continue;
        }
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let location = c.get(item.control).ok_or_else(invalid)?;
        let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        let d = state.definition.drain.ok_or_else(invalid)?;
        let active = word & ACTIVE != 0;
        let uses = i32::try_from(word & !ACTIVE).map_err(|_| invalid())?;
        let gone = uses == 0 && (!d.keep || d.replacement.is_some());
        let replacement = c.get(Control(34, id, 0));
        if let (true, Some(registry)) = (gone, d.replacement) {
            let new = i32::try_from(replacement.ok_or_else(invalid)?).map_err(|_| invalid())?;
            let output = defs.loot_definition(registry).ok_or_else(invalid)?;
            let origin = c.get(Control(25, new, i32::from(registry))).ok_or_else(invalid)?;
            if defs.wet_towel(registry).is_some()
                && (state.repaired != 0 || c.get(Control(121, new, 0)).is_none()
                    || origin != i64::from(consolidation::replacement_condition(&state, output)))
            {
                return Err(invalid());
            }
            if output.fluid.is_some() && (!defs.stock_loot || state.repaired != 0
                || origin != i64::from(consolidation::replacement_condition(&state, output))
                || c.get(Control(53, new, 0)) != Some(0)
                || c.get(Control(98, new, i32::from(registry))).is_some()
                || c.get(Control(46, new, 0)).is_some()
                || c.get(Control(120, new, 0)).is_some())
            {
                return Err(invalid());
            }
        } else if replacement.is_some() {
            return Err(invalid());
        }
        // Lamps and radios consume batteries while retaining their installed
        // charge separately. A radio-issued cell records its original uses
        // in the ejection receipt and never has a drainable overlay.
        if slot != 0
            || item.control.2 == materials::BATTERY
                && (uses == 0 || c.get(Control(106, id, 0)).is_some())
            || (item.control.2 != materials::BATTERY
                && (gone || handcraft::sack_discard(defs, c, id)) != (location == 0))
            || active
                && (location <= 0
                    || !materials::held(c, OwnerId(location as u64)).contains(&Some(id)))
            || rewrite(defs, item, uses, active) != Some(word)
            || c.revision(k) < 1
        {
            return Err(invalid());
        }
    }
    Ok(())
}

// A wet receipt belongs to a direct creation. Moving an opaque
// original into an active tile cannot create a timed grant.
// Only the final f32 is mutable in this exact subset of v251 fields.
pub(super) fn patch_towel(defs: &Definitions, item: &mut Stored, time: f32) -> Option<()> {
    let data = item.group.get_mut(8..)?;
    let state = defs.describe(data)?;
    if state.wet_cooldown.is_none()
        || state.flags & !(8 | 64 | 16384) != 0x0200_2000
        || state.base_end != data.len()
        || !matches!(data[7], 64 | 68)
        || state.uses != 1
        || state.weight != state.definition.weight
    {
        return None;
    }
    data.last_chunk_mut::<4>()?.copy_from_slice(&time.to_be_bytes());
    (defs.describe(data)?.wet_cooldown == Some(time)).then_some(())
}

pub(super) fn restore_towels(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    for (key @ Control(tag, id, slot), value) in c.entries() {
        if tag == 124 {
            let timer = Control(121, id, 0);
            let exposure = Control(124, id, 0);
            let occurrence = Control(124, id, 1);
            if id <= 0 || !defs.stock_loot || c.get(timer).is_none() {
                return Err(invalid());
            }
            match slot {
                0 | 1 => {
                    let serial = c.get(occurrence).ok_or_else(invalid)?;
                    if c.revision(exposure) != c.revision(occurrence)
                        || c.revision(exposure) >= c.revision(timer)
                        || !c.get(exposure).is_some_and(floor::on_ground)
                        || serial <= 0 || serial % 2 == 0
                        || serial > c.revision(Control(43, id, 0))
                    {
                        return Err(invalid());
                    }
                }
                2 if c.revision(key) == 1 && floor::on_ground(value)
                    && c.get(timer) == Some(0) && c.get(Control(122, id, 0)).is_some() => (),
                _ => return Err(invalid()),
            }
            continue;
        }
        if !matches!(tag, 121..=123) {
            continue;
        }
        if slot != 0 || id <= 0 || !defs.stock_loot {
            return Err(invalid());
        }
        if tag != 121 {
            let other = i32::try_from(value).map_err(|_| invalid())?;
            let (wet, dry) = if tag == 122 { (id, other) } else { (other, id) };
            if c.revision(key) != 1 || wet <= 0 || dry <= wet
                || c.get(Control(121, wet, 0)) != Some(0)
                || c.get(Control(122, wet, 0)) != Some(i64::from(dry))
                || c.get(Control(123, dry, 0)) != Some(i64::from(wet))
            {
                return Err(invalid());
            }
            continue;
        }
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let reg = u16::from_be_bytes(*item.group.get(8..).and_then(|v| v.first_chunk::<2>()).ok_or_else(invalid)?);
        let (dry, start) = defs.wet_towel(reg).ok_or_else(invalid)?;
        let at = c.get(item.control).ok_or_else(invalid)?;
        let remaining = f32::from_bits(u32::try_from(value).map_err(|_| invalid())?);
        let created = c.get(Control(25, id, i32::from(reg))).ok_or_else(invalid)?;
        let old = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
        // At most six active seconds and four rain units per
        // multiplier step can be credited by one exposure.
        let updates = c.revision(Control(124, id, 0));
        let maximum = f64::from(start) + updates as f64 * (6. * 48. * 4.);
        if !remaining.is_finite() || remaining.is_sign_negative() || f64::from(remaining) > maximum
            || old.wet_cooldown != Some(start) || created != i64::from(old.condition)
            || c.revision(key) == 1 && remaining != start
            || c.revision(item.control) == 1 && at <= 0
            || c.get(Control(46, id, 0)).is_some()
            || c.get(Control(123, id, 0)).is_some()
        {
            return Err(invalid());
        }
        if remaining > 0. {
            if c.get(Control(122, id, 0)).is_some() {
                return Err(invalid());
            }
            patch_towel(defs, item, remaining).ok_or_else(invalid)?;
            if at != 0 {
                storage.towels.insert(id, None);
            }
        } else {
            let new = c.get(Control(122, id, 0))
                .and_then(|v| i32::try_from(v).ok()).ok_or_else(invalid)?;
            let output = storage.materials.get(&new).ok_or_else(invalid)?;
            let maximum = defs.loot_definition(dry).ok_or_else(invalid)?.maximum;
            if let Some(place) = c.get(Control(124, id, 2)) {
                if !floor::on_ground(place) || c.revision(Control(43, new, 0)) < 1
                    || c.revision(output.control) == 1 && c.get(output.control) != Some(place)
                {
                    return Err(invalid());
                }
            } else if c.revision(output.control) == 1 {
                let location = c.get(output.control).ok_or_else(invalid)?;
                if !(1..=64).contains(&location) {
                    let parent = location.checked_neg().and_then(|n| n.checked_sub(bags::PARENT))
                        .and_then(|n| i32::try_from(n).ok()).ok_or_else(invalid)?;
                    let container = storage.materials.get(&parent).ok_or_else(invalid)?;
                    if parent <= 0 || container.bag.is_none() || c.get(container.control).is_none()
                        || c.get(bags::marker(parent)) != Some(1)
                    {
                        return Err(invalid());
                    }
                }
            }
            if at != 0
                || c.get(Control(25, new, i32::from(dry))) != Some(i64::from(maximum))
                || c.get(Control(46, new, 0)).is_some()
                || c.get(Control(121, new, 0)).is_some()
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

// Only follow explicit C23 child locations through registered C26
// containers. An unloaded or implicit world owner cannot advance this clock.
fn towel_holder(storage: &Storage, c: &Controls, id: i32) -> Option<(i32, i64)> {
    let mut cursor = id;
    for _ in 0..=bags::DEPTH {
        let record = storage.materials.get(&cursor)?;
        let location = c.get(record.control)?;
        let Some(&parent) = storage.parents.get(&cursor) else {
            return (1..=64).contains(&location).then_some((cursor, location));
        };
        if parent <= 0 || location != -bags::PARENT - i64::from(parent)
            || c.get(bags::marker(parent)) != Some(1)
            || !storage.materials.get(&parent)?.bag.as_ref()?.contents().any(|n| n == cursor)
        {
            return None;
        }
        cursor = parent;
    }
    None
}

pub(crate) fn towel_stats(address: Address<'_>, id: i32, condition: u8, time: f32) -> Option<Vec<u8>> {
    let mut f = crate::server::network_frame::PacketKind::ItemStats.start_packet();
    address.write(&mut f)?;
    f.extend(id.to_be_bytes());
    f.extend(i32::from(condition).to_be_bytes());
    f.extend(1i32.to_be_bytes());
    f.extend(0f32.to_be_bytes());
    f.push(0);
    f.extend(1f32.to_be_bytes());
    f.extend([0, 1]);
    f.extend(time.to_be_bytes());
    Some(f)
}

// The local player slot is encoded as a short. Reported uses
// can signal a stale projection but never refill the item.
struct ActivationReport {
    id: i32,
    active: bool,
    reported_uses: i32,
}

fn activation_report(body: &[u8]) -> Option<ActivationReport> {
    let [0, 0, a, b, c, d, on @ (0 | 1), u, v, w, x] = body else {
        return None;
    };
    Some(ActivationReport {
        id: i32::from_be_bytes([*a, *b, *c, *d]),
        active: *on != 0,
        reported_uses: i32::from_be_bytes([*u, *v, *w, *x]),
    })
}

pub(super) fn activation(online: i16, id: i32, active: bool, uses: i32) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::SyncItemActivated.start_packet();
    f.extend(online.to_be_bytes());
    f.extend(id.to_be_bytes());
    f.push(u8::from(active));
    f.extend(uses.to_be_bytes());
    f
}

// The receiver of 136 truncates maxUses * usedDelta. Use the exact integer
// carrier on 143 or 149 if a stock delta would lose one charge in transit.
pub(super) fn stats(online: i16, id: i32, state: &definitions::ItemState<'_>) -> Option<Vec<u8>> {
    stats_at(Address::Player(online), id, state)
}

pub(super) fn stats_at(
    address: Address<'_>,
    id: i32,
    state: &definitions::ItemState<'_>,
) -> Option<Vec<u8>> {
    let drain = state.definition.drain?;
    let fraction = drain.fraction(state.uses);
    if (drain.max_uses() as f32 * fraction) as i32 != state.uses {
        let Address::Player(online) = address else {
            return None;
        };
        return fields::serving_frame(online, id, state);
    }
    let mut f = crate::server::network_frame::PacketKind::ItemStats.start_packet();
    address.write(&mut f)?;
    f.extend(id.to_be_bytes());
    f.extend(i32::from(state.condition).to_be_bytes());
    f.extend(state.uses.to_be_bytes());
    f.extend(fraction.to_be_bytes());
    f.push(0);
    f.extend(1f32.to_be_bytes());
    f.extend([0, 0]);
    Some(f)
}

impl WorldHost<'_> {
    // Hand changes and deactivation are one durable operation. A two-handed
    // reference consumes a single charge and stays live in either slot.
    pub(in crate::server::inventory) fn switch_hands(
        &mut self,
        who: Identity,
        old: hands::Hands,
        next: hands::Hands,
        mut edits: Vec<(Control, i64)>,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        let mut changed = BTreeMap::new();
        let mut frames = Vec::new();
        for id in old.into_iter().flatten() {
            if next.contains(&Some(id))
                || changed.contains_key(&id)
                || self.controls.get(key(id)).is_none_or(|v| v & ACTIVE == 0)
            {
                continue;
            }
            let mut item = self.storage.materials.get(&id).ok_or_else(invalid)?.clone();
            let uses = self
                .pack
                .items
                .describe(&item.group[8..])
                .ok_or_else(invalid)?
                .uses;
            let word = rewrite(&self.pack.items, &mut item, uses, false).ok_or_else(invalid)?;
            edits.push((key(id), word));
            changed.insert(id, item);
            frames.push(activation(who.online(), id, false, uses));
        }
        let Some(profile) = self
            .records
            .get(&who.owner)
            .and_then(|r| r.profile.as_ref())
        else {
            return Ok(None);
        };
        if can_receive(&profile.body, &issued(self, who.owner), next, false).is_none()
            || !self.controls.try_set_many(self.app.store(), &edits)?
        {
            return Ok(None);
        }
        self.storage.materials.extend(changed);
        Ok(Some(frames))
    }
}

impl Host<'_> {
    pub(in crate::server) fn activate_item(
        &mut self,
        i: usize,
        b: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(ActivationReport { id, active, reported_uses }) = activation_report(b) else {
            return Ok(true);
        };
        let peer = &mut self.live[i];
        let Some((who, _)) = peer.inventory_actor(&self.world.app) else {
            return Ok(false);
        };
        let w = &mut self.world;
        if w.inventory.is_some()
            || peer.overflow
            || peer.out.len() >= MAX_NOTIFICATIONS
            || ms < peer.activation_until
            || !meals::delivered(peer)
            || !peer.known_keys.contains(&id)
            || !w.storage.equippable(&w.controls, who.owner, id)
        {
            return Ok(true);
        }
        let Some(mut item) = w.storage.materials.get(&id).cloned() else {
            return Ok(true);
        };
        let Some(state) = w.pack.items.describe(&item.group[8..]) else {
            return Ok(true);
        };
        if !state.definition.drain.is_some_and(|d| d.switch) {
            return Ok(true);
        }
        peer.activation_until = ms.saturating_add(100);
        let uses = state.uses;
        if active == state.activated && reported_uses == uses {
            return Ok(true);
        }
        if active == state.activated
            || peer.transactions.busy()
            || self.trade.active_for(peer.link)
            || !materials::held(&w.controls, who.owner).contains(&Some(id))
            || !self
                .survival
                .summary(who.owner)
                .is_some_and(|(_, hp)| hp > 0.)
            || active && (uses <= 0 || state.condition == 0)
        {
            peer.notify(activation(who.online(), id, state.activated, uses));
            return Ok(true);
        }
        let Some(word) = rewrite(&w.pack.items, &mut item, uses, active) else {
            peer.notify(activation(who.online(), id, state.activated, uses));
            return Ok(true);
        };
        if !w.controls.try_set_many(w.app.store(), &[(key(id), word)])? {
            peer.notify(activation(who.online(), id, state.activated, uses));
            return Ok(true);
        }
        w.storage.materials.insert(id, item);
        self.publish_activation(i, activation(who.online(), id, active, uses));
        Ok(true)
    }

    pub(super) fn publish_activation(&mut self, index: usize, frame: Vec<u8>) {
        if let Some((_, pos, _)) = self.world.viewer(&self.live[index]) {
            self.send_to_clients(None, Some(pos), &frame);
        } else {
            self.live[index].notify(frame);
        }
    }

    // Cooldowns run for active inventories and carried bags. Transfers and
    // unloaded holders keep the last committed value. A new ownership
    // interval starts with the paired server's zero-delta first update.
    fn advance_towels(&mut self) -> io::Result<()> {
        let now = self.world.clock.active_timestamp();
        if self.world.inventory.is_some() || self.world.storage.towels.is_empty()
            || now < self.world.storage.towel_poll
        {
            return Ok(());
        }
        self.world.storage.towel_poll = now.saturating_add(1000);
        let owners: BTreeMap<_, _> = self.live.iter().enumerate().filter_map(|(i, p)| {
            let who = p.active()?;
            (!p.overflow && !p.transactions.busy() && !self.trade.active_for(p.link)
                && p.out.len() < MAX_NOTIFICATIONS
                && self.survival.summary(who.owner).is_some_and(|(_, hp)| hp > 0.))
                .then_some((who.owner.0 as i64, (i, who)))
        }).collect();
        let keys: Vec<_> = self.world.storage.towels.keys().copied().collect();
        for id in keys {
            let w = &mut self.world;
            let item = w.storage.materials.get(&id).ok_or_else(invalid)?;
            let location = w.controls.get(item.control).ok_or_else(invalid)?;
            if floor::on_ground(location) {
                self.tick_ground_towel(id, location, now)?;
                continue;
            }
            let Some((root, owner)) = towel_holder(&w.storage, &w.controls, id) else {
                if location == 0 {
                    w.storage.towels.remove(&id);
                } else {
                    w.storage.towels.insert(id, None);
                }
                continue;
            };
            let Some(&(index, who)) = owners.get(&owner) else {
                w.storage.towels.insert(id, None);
                continue;
            };
            let peer = &mut self.live[index];
            if peer.out.len() >= MAX_NOTIFICATIONS || !peer.known_keys.contains(&root) {
                w.storage.towels.insert(id, None);
                continue;
            }
            let parent = w.storage.parents.get(&id).copied();
            let address = parent.map_or(Address::Player(who.online()), |p| Address::Bag(who.online(), p));
            let last = w.storage.towels.get(&id).copied().flatten();
            w.storage.towels.insert(id, Some((owner, root, location, now)));
            let Some((_, _, _, prior)) = last.filter(|&(o, r, place, _)| {
                o == owner && r == root && place == location
            }) else { continue };
            let elapsed = now.saturating_sub(prior).min(6000);
            if elapsed == 0 { continue; }
            let defs = &w.pack.items;
            let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
            let cooldown = state.wet_cooldown.ok_or_else(invalid)?;
            let timer = Control(121, id, 0);
            if w.controls.get(timer) != Some(i64::from(cooldown.to_bits())) {
                return Err(invalid());
            }
            let remaining = cooldown - elapsed as f32 * 0.001 * 0.8 * 60.;
            if remaining > 0. {
                let mut updated = item.clone();
                patch_towel(defs, &mut updated, remaining).ok_or_else(invalid)?;
                let frame = towel_stats(address, id, state.condition, remaining).ok_or_else(invalid)?;
                let mut records = BTreeMap::from([(id, updated)]);
                if parent.is_some() {
                    if w.storage.repack_clocks(root, &mut records).is_none() { continue; }
                    let mut image = issued(w, who.owner);
                    let Some(row) = image.get_mut(&records[&root].token) else { continue };
                    row.1.clone_from(&records[&root].group);
                    let held = materials::held(&w.controls, who.owner);
                    let Some(profile) = w.records.get(&who.owner).and_then(|r| r.profile.as_ref()) else {
                        continue;
                    };
                    if can_receive(&profile.body, &image, held, false).is_none() { continue; }
                }
                let changes = [(timer, i64::from(remaining.to_bits()))];
                if w.controls.try_set_many(w.app.store(), &changes)? {
                    w.storage.materials.extend(records);
                    peer.notify(frame);
                }
                continue;
            }
            let reg = u16::from_be_bytes([item.group[8], item.group[9]]);
            let (dry, _) = defs.wet_towel(reg).ok_or_else(invalid)?;
            let Some(new) = w.storage.available_ids(&w.controls).next() else { continue };
            let (mut output, maximum) =
                factory::instantiate(defs, dry, new, None, 0., 0.).ok_or_else(invalid)?;
            let mut edits = vec![
                (timer, 0),
                (Control(122, id, 0), i64::from(new)),
                (Control(123, new, 0), i64::from(id)),
                (item.control, 0),
                (Control(25, new, i32::from(dry)), i64::from(maximum)),
                (output.control, location),
            ];
            if state.favorite {
                fields::inherit_favorite(defs, &mut output, &mut edits).ok_or_else(invalid)?;
            }
            let mut held = materials::held(&w.controls, who.owner);
            let hands = w.release_supplies(who.owner, &mut edits);
            for slot in &mut held {
                if *slot == Some(id) { *slot = None; }
            }
            let mut personal = issued(w, who.owner);
            if !peer.known_keys.iter().copied().eq(personal.values().map(|v| v.0)) {
                continue;
            }
            let mut nested = None;
            let frame = if let Some(parent) = parent {
                let before = w.storage.materials.get(&root).ok_or_else(invalid)?;
                let Some((changes, image)) = bags::Plan::expire(
                    w, root, parent, id, Some(&(new, output.clone())), &mut edits,
                ) else { continue };
                if personal.remove(&before.token).is_none()
                    || personal.insert(image.token, (root, image.group)).is_some()
                {
                    continue;
                }
                nested = Some(changes);
                consolidation::replace_at(address, id, &output.group)
            } else {
                if personal.remove(&item.token).is_none()
                    || personal.insert(output.token, (new, output.group.clone())).is_some()
                {
                    continue;
                }
                consolidation::replace_frame(who.online(), id, &output)
            };
            let Some(profile) = w.records.get(&who.owner).and_then(|p| p.profile.as_ref()) else { continue };
            if can_receive(&profile.body, &personal, held, false).is_none() { continue; }
            if !w.controls.try_set_many(w.app.store(), &edits)? { continue; }
            w.storage.towels.remove(&id);
            if let Some(mut changes) = nested {
                changes.apply(&mut w.storage);
            } else {
                w.storage.materials.insert(new, output);
            }
            peer.known_keys = personal.into_values().map(|v| v.0).collect();
            peer.notify(frame);
            if hands || held.contains(&Some(root)) {
                w.publish_hands(who, &mut self.live);
            }
        }
        Ok(())
    }

    pub(in crate::server) fn advance_drainables(&mut self, previous: u64) -> io::Result<()> {
        self.advance_towels()?;
        let steps = (self.world.clock.age_minutes() / 10).saturating_sub(previous / 10);
        if steps == 0 || self.world.inventory.is_some() {
            return Ok(());
        }
        for i in 0..self.live.len() {
            let Some(who) = self.live[i].active() else {
                continue;
            };
            let held = materials::held(&self.world.controls, who.owner);
            for (slot, id) in held.into_iter().enumerate() {
                let Some(id) = id else { continue };
                if slot == 1 && held[0] == Some(id) {
                    continue;
                }
                let w = &mut self.world;
                let active = w.controls.get(key(id)).is_some_and(|v| v & ACTIVE != 0);
                // A non-switchable equipped drainable spends its first
                // charge without any activation control. Require the
                // signed definition and actual top-level held location.
                if !active && (!w.pack.items.stock_loot
                    || !w.storage.equippable(&w.controls, who.owner, id)
                    || w.storage.parents.contains_key(&id))
                {
                    continue;
                }
                let item = w.storage.materials.get(&id).ok_or_else(invalid)?;
                let Some(state) = w.pack.items.describe(&item.group[8..]) else {
                    if active { return Err(invalid()); }
                    continue;
                };
                if !active && !(state.definition.name == "Bullhorn"
                    && state.definition.drain.is_some_and(|d| d.equip && !d.switch)
                    && state.uses > 0)
                {
                    continue;
                }
                let drain = state.definition.drain.ok_or_else(invalid)?;
                if !drain.equip {
                    continue;
                }
                let uses = (state.uses as u64).saturating_sub(steps) as i32;
                let remove = uses == 0 && !drain.keep;
                let running = active && uses > 0;
                let mut item = item.clone();
                let word = rewrite(&w.pack.items, &mut item, uses, running).ok_or_else(invalid)?;
                let frame = if active {
                    activation(who.online(), id, running, uses)
                } else {
                    let next = w.pack.items.describe(&item.group[8..]).ok_or_else(invalid)?;
                    stats(who.online(), id, &next).ok_or_else(invalid)?
                };
                let mut edits = vec![(key(id), word)];
                if remove {
                    edits.push((item.control, 0));
                    w.release_supplies(who.owner, &mut edits);
                }
                if !w.controls.try_set_many(w.app.store(), &edits)? {
                    continue;
                }
                w.storage.materials.insert(id, item);
                self.publish_activation(i, frame);
                if remove {
                    self.world.sync_issued(&mut self.live[i]);
                    self.world.publish_hands(who, &mut self.live);
                }
            }
        }
        Ok(())
    }
}
