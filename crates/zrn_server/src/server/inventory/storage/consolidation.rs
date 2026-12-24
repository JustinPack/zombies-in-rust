//! Timed item changes share admission, delivery and cancellation.
//! Drainables transfer script uses. Water changes both component amounts.
//! Portable devices consume or reissue discs and batteries atomically.
use super::*;

const DURATION: u64 = 90 * 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attachment {
    Disc,
    Battery,
    Radio(radios::remote::Command),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Water {
    Transfer(u32),
    Empty,
    DrySelf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Pair {
    tx: u8,
    from: i32,
    into: i32,
    water: Option<Water>,
    attachment: Option<Attachment>,
}
#[derive(Clone, Copy)]
struct Pending {
    pair: Pair,
    admission: Admission,
    moves: u64,
    duration: u64,
    stamp: [i64; 8],
    initial_ml: u32,
    removed_ml: u32,
    dried: u8,
    due: Option<u64>,
    expires: u64,
}

#[derive(Default)]
pub(in crate::server) struct Consolidation {
    pending: Option<Pending>,
    recent: VecDeque<(Pair, bool)>,
}
impl Consolidation {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.pair.tx as i8,action.duration))
    }
}

fn parse_pair(tx: u8, online: i16, mut b: &[u8]) -> Option<Pair> {
    if tx == 0 || b.len() > 320 {
        return None;
    }
    stock::text(&mut b, 128)?;
    b = b
        .strip_prefix(b"\0\0\0\x04\x01\0\x09character\x08")?
        .strip_prefix(&online.to_be_bytes())?
        .strip_prefix(b"\0\x01\0\x09drainable\x06\x07\0\0")?;
    let from = i32::try_from(stock::int(&mut b)?).ok()?;
    b = b.strip_prefix(b"\x01\0\x08intoItem\x06\x07\0\0")?;
    let into = i32::try_from(stock::int(&mut b)?).ok()?;
    // Repeated merges are separate timed actions. No caller-specified list
    // can authorize mutation of another physical item.
    let remaining = b.strip_prefix(b"\x01\0\x0aotherItems")?;
    (matches!(remaining, [27] | [3 | 4, 0, 0, 0, 0]) && from > 0 && into > 0 && from != into)
        .then_some(Pair {
            tx,
            from,
            into,
            water: None,
            attachment: None,
        })
}

fn reply(tx: u8, online: i16, status: u8) -> Vec<u8> {
    let [hi, lo] = online.to_be_bytes();
    vec![134, 0, 122, tx, status, hi, lo]
}

impl Consolidation {
    pub(in crate::server) fn pour_effort(&self) -> Option<survival::Exertion> {
        let work = self.pending?;
        let amount = match work.pair.water? {
            Water::DrySelf => return Some(survival::Exertion::labor(
                work.due?, work.duration, survival::met::LIGHT_DOMESTIC,
            )),
            Water::Empty => work.initial_ml,
            Water::Transfer(ml) => ml,
        };
        // Both scripts use the original action volume throughout a pour.
        let target = match amount {
            0..=999 => survival::met::LIGHT_DOMESTIC,
            1000..=4999 => survival::met::HEAVY_DOMESTIC,
            _ => survival::met::MEDIUM_WORK,
        };
        Some(survival::Exertion::labor(work.due?, work.duration, target))
    }
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.as_ref().is_some_and(|w| w.due.is_some())
    }
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn remember(&mut self, pair: Pair, done: bool) {
        if self.recent.len() == 32 {
            self.recent.pop_front();
        }
        self.recent.push_back((pair, done));
    }
    pub(in crate::server) fn queued(&mut self, f: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.due.is_none()
            && f.starts_with(&[134, 0, 122, work.pair.tx, 2])
            && f.get(7..) == Some(work.duration.to_be_bytes().as_slice())
        {
            let due = ms.saturating_add(work.duration);
            work.due = Some(due);
            work.expires = due.saturating_add(MAX_WAIT);
        }
    }
}

impl Peer {
    pub(in crate::server) fn cancel_consolidation(&mut self, notify: bool) {
        if let Some(work) = self.consolidation.pending.take() {
            let tx = work.pair.tx;
            self.out.retain(|f| !f.starts_with(&[134, 0, 122, tx, 2]));
            self.consolidation.remember(work.pair, false);
            if notify && let Some(who) = self.active() {
                self.notify(reply(tx, who.online(), 0));
            }
        }
    }
}

pub(super) struct Change {
    pub(super) records: BTreeMap<i32, Stored>,
    pub(super) edits: Vec<(Control, i64)>,
    pub(super) frames: Vec<Vec<u8>>,
    pub(super) hands: bool,
}

pub(super) fn replace_frame(online: i16, id: i32, new: &Stored) -> Vec<u8> {
    replace_at(Address::Player(online), id, &new.group)
}

// PlayerItem writes the presence flag and the raw v251 item.
// Neither the group count nor saveWithSize's length is sent.
pub(in crate::server::inventory) fn replace_at(
    address: Address<'_>, id: i32, group: &[u8],
) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::ReplaceInventoryItemInContainer.start_packet();
    address.write(&mut frame).expect("bound replacement container");
    frame.extend(id.to_be_bytes());
    frame.push(1);
    frame.extend_from_slice(&group[8..]);
    frame
}

pub(super) fn replacement_condition(
    source: &definitions::ItemState<'_>, output: &definitions::Definition,
) -> u8 {
    if output.maximum == source.definition.maximum {
        source.condition
    } else {
        (output.maximum as f32 * (source.condition as f32 / source.definition.maximum as f32)) as u8
    }
}

fn replacement(
    w: &WorldHost<'_>,
    who: Identity,
    id: i32,
    registry: u16,
    source: &definitions::ItemState<'_>,
    edits: &mut Vec<(Control, i64)>,
) -> Option<Stored> {
    let defs = &w.pack.items;
    let new = w.storage.available_ids(&w.controls).next()?;
    let output = defs.loot_definition(registry)?;
    // Never lose a repair history that the creation image cannot express.
    if source.repaired != 0 {
        return None;
    }
    let condition = replacement_condition(source, output);
    let empty = output.fluid.is_some().then_some(0);
    let (mut item, _) = factory::instantiate_rolled(
        defs, registry, new, condition, w.clock.food_time().1, 0.,
        None, empty, false, None, None, None, None, None,
    )?;
    if empty.is_some() {
        let state = defs.describe(&item.group[8..])?;
        if !defs.stock_loot || state.fluid?.amount != 0. || state.weight != output.weight {
            return None;
        }
        edits.push((Control(53, new, 0), 0));
    }
    if source.favorite {
        fields::inherit_favorite(defs, &mut item, edits)?;
    }
    edits.extend([
        (Control(34, id, 0), i64::from(new)),
        (Control(25, new, i32::from(registry)), i64::from(condition)),
        (item.control, who.owner.0 as i64),
    ]);
    Some(item)
}

impl Host<'_> {
    fn bind_pair(&self, i: usize, pair: Pair) -> Option<([i64; 8], Option<Change>)> {
        let p = &self.live[i];
        let who = p.active()?;
        let w = &self.world;
        if p.overflow
            || w.inventory.is_some()
            || self.trade.active_for(p.link)
            || self.fleet.occupied(p.link).is_some()
            || p.transactions.busy()
            || !self
                .survival
                .summary(who.owner)
                .is_some_and(|(_, hp)| hp > 0.)
        {
            return None;
        }
        if let Some(part) = pair.attachment {
            let (stamp, change) = match part {
                Attachment::Disc => radios::disc::prepare_disc(w, p, who, pair.from, pair.into)?,
                Attachment::Battery => {
                    radios::battery::prepare_cell(w, p, who, pair.from, pair.into)?
                }
                Attachment::Radio(command) => {
                    radios::remote::prepare_command(w, p, who, pair.from, pair.into, command)?
                }
            };
            return Some((stamp, Some(change)));
        }
        if pair.water == Some(Water::DrySelf) {
            let id = pair.from;
            if !self.survival.can_dry(who, p.link)
                || !p.known_keys.contains(&id)
                || !w.storage.equippable(&w.controls, who.owner, id)
                || w.storage.parents.contains_key(&id)
            {
                return None;
            }
            let item = w.storage.materials.get(&id)?;
            let state = w.pack.items.describe(&item.group[8..])?;
            let d = state.definition.drain?;
            let reg = u16::from_be_bytes([item.group[8], item.group[9]]);
            let (dry, _) = w.pack.items.wet_towel(d.replacement?)?;
            if dry != reg || state.activated || state.repaired != 0
                || !(1..=10).contains(&state.uses)
                || state.flags & !(8 | 64 | 128 | 8192 | 16384 | 33554432) != 0
            {
                return None;
            }
            let holder = who.owner.0 as i32;
            let stamp = [item.control, Control(27, id, 0), Control(33, id, 0),
                Control(34, id, 0), Control(25, id, i32::from(reg)), Control(123, id, 0),
                Control(24, holder, 0), Control(24, holder, 1)].map(|key| w.controls.revision(key));
            return Some((stamp, None));
        }
        if pair.water == Some(Water::Empty) {
            if self.survival.sleeping(who.owner) {
                return None;
            }
            let (stamp, _, _) = water::empty_binding(w, p, who, pair.from)?;
            return Some((stamp, None));
        }
        if let Some(Water::Transfer(ml)) = pair.water {
            let (stamp, [donor, target]) = water::transfer(w, p, who, pair.from, pair.into, ml)?;
            return Some((
                stamp,
                Some(Change {
                    hands: donor.held || target.held,
                    records: BTreeMap::from([(pair.from, donor.item), (pair.into, target.item)]),
                    edits: donor.edits.into_iter().chain(target.edits).collect(),
                    frames: vec![donor.frame, target.frame],
                }),
            ));
        }
        let mut stamp = [0; 8];
        let mut registry = None;
        for (n, id) in [pair.from, pair.into].into_iter().enumerate() {
            if !p.known_keys.contains(&id)
                || !w.storage.equippable(&w.controls, who.owner, id)
                || w.storage.parents.contains_key(&id)
            {
                return None;
            }
            let item = w.storage.materials.get(&id)?;
            let state = w.pack.items.describe(&item.group[8..])?;
            let d = state.definition.drain?;
            let ty = &item.group[8..10];
            if registry.replace(ty).is_some_and(|old| old != ty)
                || !d.consolidate
                || state.activated
                || state.condition == 0
                || (n == 0 && state.uses == 0)
                || (n == 1 && state.uses >= d.max_uses())
            {
                return None;
            }
            for (offset, k) in [item.control, Control(27, id, 0), Control(33, id, 0)]
                .into_iter()
                .enumerate()
            {
                stamp[n * 3 + offset] = w.controls.revision(k);
            }
        }
        for slot in 0..2 {
            stamp[6 + slot] = w
                .controls
                .revision(Control(24, who.owner.0 as i32, slot as i32));
        }
        Some((stamp, None))
    }

    pub(in crate::server) fn consolidation_request(
        &mut self,
        i: usize,
        frame: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(who) = self.live[i].active() else {
            return Ok(false);
        };
        if let [134, 0, 121 | 122, tx, 0, 0, 0] = frame
            && self.live[i]
                .consolidation
                .pending
                .is_some_and(|w| w.pair.tx == *tx)
        {
            self.live[i].cancel_consolidation(false);
            return Ok(true);
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = frame else {
            return Ok(false);
        };
        let mut b = tail;
        let pair = match stock::text(&mut b, 64) {
            Some(b"ISConsolidateDrainable") => parse_pair(*tx, who.online(), b),
            Some(b"ISDryMyself") if *tx != 0 && b.len() <= 256 =>
                clothing::args(b, who.online(), true).filter(|id| *id > 0).map(|from| Pair {
                    tx: *tx,
                    from,
                    into: 0,
                    water: Some(Water::DrySelf),
                    attachment: None,
                }),
            Some(b"ISFluidEmptyAction") => water::parse_empty(who.online(), b)
                .filter(|_| *tx != 0)
                .map(|from| Pair {
                    tx: *tx,
                    from,
                    into: 0,
                    water: Some(Water::Empty),
                    attachment: None,
                }),
            Some(b"ISFluidTransferAction") => water::parse_transfer(who.online(), b)
                .filter(|_| *tx != 0)
                .map(|(from, into, ml)| Pair {
                    tx: *tx,
                    from,
                    into,
                    water: Some(Water::Transfer(ml)),
                    attachment: None,
                }),
            Some(b"ISRadioAction") => radios::remote::parse_command(who.online(), b)
                .filter(|_| *tx != 0)
                .map(|(from, into, command)| Pair {
                    tx: *tx,
                    from,
                    into,
                    water: None,
                    attachment: Some(Attachment::Radio(command)),
                }),
            Some(action) if matches!(action, b"ISDeviceMediaAction" | b"ISDeviceBatteryAction") => {
                radios::disc::parse_disc(who.online(), b)
                    .filter(|_| *tx != 0)
                    .map(|(from, into)| Pair {
                        tx: *tx,
                        from,
                        into,
                        water: None,
                        attachment: Some(if action == b"ISDeviceBatteryAction" {
                            Attachment::Battery
                        } else {
                            Attachment::Disc
                        }),
                    })
            }
            _ => return Ok(false),
        };
        let p = &mut self.live[i];
        let Some(pair) = pair else {
            p.notify(reply(*tx, who.online(), 0));
            return Ok(true);
        };
        if let Some((prior, done)) = p.consolidation.recent.iter().find(|(r, _)| r.tx == *tx) {
            p.notify(reply(
                *tx,
                who.online(),
                if *prior == pair && *done { 3 } else { 0 },
            ));
            return Ok(true);
        }
        if let Some(old) = p.consolidation.pending
            && old.pair.tx == *tx
        {
            if old.pair != pair {
                p.cancel_consolidation(true);
            }
            return Ok(true);
        }
        let stamp = if p.out.len() < 64 && meals::delivered(p) && self.bind_pair(i, pair).is_some()
        {
            self.interrupt_meal(i, ms, true)?;
            // A completed serving may have released a held item.
            self.bind_pair(i, pair)
        } else {
            None
        };
        let pending = stamp.and_then(|(stamp, _)| {
            let p = &self.live[i];
            let Phase::Active { admission, .. } = p.phase else {
                return None;
            };
            let mut initial_ml = 0;
            let duration = match pair.water {
                Some(Water::DrySelf) => {
                    let body = &self.world.records.get(&who.owner)?.profile.as_ref()?.body;
                    self.survival.treatment_time(who, body, 200 * 20)?
                }
                Some(Water::Empty) => {
                    let (_, ml, base) = water::empty_binding(&self.world, p, who, pair.from)?;
                    initial_ml = ml;
                    let body = &self.world.records.get(&who.owner)?.profile.as_ref()?.body;
                    self.survival.treatment_time(who, body, base)?
                }
                Some(Water::Transfer(ml)) => {
                    let body = &self.world.records.get(&who.owner)?.profile.as_ref()?.body;
                    // ISFluidTransferAction inherits the normal hand-wound,
                    // mood and temperature adjustments from ISBaseTimedAction.
                    self.survival
                        .treatment_time(who, body, (u64::from(ml) * 4 / 5).max(400))?
                }
                None if pair.attachment.is_some() => {
                    self.survival.meal_duration(who.owner, 30 * 20)?
                }
                None => DURATION,
            };
            (duration > 0).then_some(Pending {
                pair,
                admission,
                duration,
                stamp,
                initial_ml,
                removed_ml: 0,
                dried: 0,
                moves: p.moves,
                due: None,
                expires: ms.saturating_add(MAX_WAIT),
            })
        });
        let p = &mut self.live[i];
        if let Some(work) = pending {
            p.cancel_clothing();
            p.cancel_action(true);
            p.cancel_handcraft(true);
            p.cancel_reading(true);
            p.cancel_treatment(true);
            p.cancel_consolidation(true);
            p.climb = None;
            p.consolidation.pending = Some(work);
            let mut accepted = reply(*tx, who.online(), 2);
            accepted.extend(work.duration.to_be_bytes());
            p.notify(accepted);
        } else {
            p.notify(reply(*tx, who.online(), 0));
        }
        Ok(true)
    }

    fn prepare_merge(&self, i: usize, work: Pending) -> Option<Change> {
        let pair = work.pair;
        let (stamp, prepared) = self.bind_pair(i, pair)?;
        if stamp != work.stamp {
            return None;
        }
        if pair.water.is_some() || pair.attachment.is_some() {
            return prepared;
        }
        let who = self.live[i].active()?;
        let w = &self.world;
        let defs = &w.pack.items;
        let mut image = issued(w, who.owner);
        let mut held = materials::held(&w.controls, who.owner);
        let mut donor = w.storage.materials.get(&pair.from)?.clone();
        let mut target = w.storage.materials.get(&pair.into)?.clone();
        let source = defs.describe(&donor.group[8..])?;
        let into = defs.describe(&target.group[8..])?;
        let drain = source.definition.drain?;
        let amount = source.uses.min(drain.max_uses() - into.uses);
        let left = source.uses - amount;
        let remove = left == 0 && (!drain.keep || drain.replacement.is_some());
        image.remove(&donor.token)?;
        image.remove(&target.token)?;
        let mut edits = Vec::new();
        let mut frames = Vec::new();
        let mut records = BTreeMap::new();
        let mut hands = held.contains(&Some(pair.from)) || held.contains(&Some(pair.into));
        let word = drain::rewrite(defs, &mut target, into.uses + amount, false)?;
        edits.push((Control(33, pair.into, 0), word));
        frames.push(drain::stats(
            who.online(),
            pair.into,
            &defs.describe(&target.group[8..])?,
        )?);
        records.insert(pair.into, target);
        let word = drain::rewrite(defs, &mut donor, left, false)?;
        edits.push((Control(33, pair.from, 0), word));
        if remove {
            edits.push((donor.control, 0));
            let new = if let Some(registry) = drain.replacement {
                let item = replacement(w, who, pair.from, registry, &source, &mut edits)?;
                let id = item.control.1;
                frames.push(replace_frame(who.online(), pair.from, &item));
                records.insert(id, item);
                Some(id)
            } else {
                frames.push(remove_item(who.online(), pair.from));
                None
            };
            for (slot, hand) in held.iter_mut().enumerate() {
                if *hand == Some(pair.from) {
                    *hand = new;
                    edits.push((
                        Control(24, who.owner.0 as i32, slot as i32),
                        i64::from(new.unwrap_or(0)),
                    ));
                    hands = true;
                }
            }
        } else {
            frames.push(drain::stats(
                who.online(),
                pair.from,
                &defs.describe(&donor.group[8..])?,
            )?);
        }
        records.insert(pair.from, donor);
        for (&id, item) in &records {
            if id == pair.from && remove {
                continue;
            }
            if image.insert(item.token, (id, item.group.clone())).is_some() {
                return None;
            }
        }
        let profile = w.records.get(&who.owner)?.profile.as_ref()?;
        can_receive(&profile.body, &image, held, true)?;
        Some(Change {
            records,
            edits,
            frames,
            hands,
        })
    }

    fn apply_drying(&mut self, index: usize, work: Pending, earned: u8, finished: bool) -> io::Result<bool> {
        if self.bind_pair(index, work.pair).is_none_or(|(stamp, _)| stamp != work.stamp) {
            return Ok(false);
        }
        let peer = &mut self.live[index];
        let Some(who) = peer.active() else { return Ok(false) };
        let w = &mut self.world;
        let defs = &w.pack.items;
        let id = work.pair.from;
        let mut towel = w.storage.materials.get(&id).ok_or_else(invalid)?.clone();
        let state = defs.describe(&towel.group[8..]).ok_or_else(invalid)?;
        let spent = i32::from(earned.saturating_sub(work.dried)).min(state.uses);
        if spent <= 0 { return Ok(false); }
        let remaining = state.uses - spent;
        let mut image = issued(w, who.owner);
        if !peer.known_keys.iter().copied().eq(image.values().map(|v| v.0))
            || image.remove(&towel.token).is_none()
        {
            return Ok(false);
        }
        let mut held = materials::held(&w.controls, who.owner);
        let mut hands = false;
        let Some(word) = drain::rewrite(defs, &mut towel, remaining, false) else { return Ok(false) };
        let mut edits = vec![(Control(33, id, 0), word)];
        let mut wet = None;
        let frame = if remaining == 0 {
            let target = state.definition.drain.and_then(|d| d.replacement).ok_or_else(invalid)?;
            let Some(new) = replacement(w, who, id, target, &state, &mut edits) else {
                return Ok(false);
            };
            let next_id = new.control.1;
            let (_, start) = defs.wet_towel(target).ok_or_else(invalid)?;
            edits.push((Control(121, next_id, 0), i64::from(start.to_bits())));
            edits.push((towel.control, 0));
            for (slot, hand) in held.iter_mut().enumerate() {
                if *hand == Some(id) {
                    hands = true;
                    *hand = Some(next_id);
                    edits.push((Control(24, who.owner.0 as i32, slot as i32), i64::from(next_id)));
                }
            }
            let frame = replace_frame(who.online(), id, &new);
            if image.insert(new.token, (next_id, new.group.clone())).is_some() { return Ok(false); }
            wet = Some(new);
            frame
        } else {
            if image.insert(towel.token, (id, towel.group.clone())).is_some() { return Ok(false); }
            let changed = defs.describe(&towel.group[8..]).ok_or_else(invalid)?;
            drain::stats(who.online(), id, &changed).ok_or_else(invalid)?
        };
        let profile = w.records.get_mut(&who.owner)
            .and_then(|record| record.profile.as_mut()).ok_or_else(invalid)?;
        let mut body = profile.body.clone();
        let Some(publish) = self.survival.prepare_drying(who, peer.link, &mut body, spent as u8) else {
            return Ok(false);
        };
        if can_receive(&body, &image, held, remaining == 0).is_none()
            || !w.controls.try_set_with_character(
                w.app.store(), &edits, Some((who.owner, &profile.body, &body)),
            )?
        {
            return Ok(false);
        }
        profile.body = body;
        w.storage.materials.insert(id, towel);
        if let Some(new) = wet {
            w.storage.towels.insert(new.control.1, None);
            w.storage.materials.insert(new.control.1, new);
        }
        peer.known_keys = image.into_values().map(|entry| entry.0).collect();
        publish(peer);
        peer.notify(frame);
        if remaining == 0 || finished {
            peer.consolidation.pending = None;
            peer.consolidation.remember(work.pair, true);
            peer.notify(reply(work.pair.tx, who.online(), 3));
        } else {
            let mut next = work;
            next.dried = earned;
            next.stamp[2] = w.controls.revision(Control(33, id, 0));
            peer.consolidation.pending = Some(next);
        }
        if hands { w.publish_hands(who, &mut self.live); }
        Ok(true)
    }

    pub(in crate::server) fn advance_consolidations(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let p = &mut self.live[i];
            let Some(work) = p.consolidation.pending else {
                continue;
            };
            let Some(who) = p.active() else {
                p.cancel_consolidation(false);
                continue;
            };
            if p.overflow
                || ms >= work.expires
                || !matches!(p.phase, Phase::Active { admission, .. } if admission == work.admission)
                || (work.pair.water.is_some() || work.pair.attachment.is_some())
                    && p.moves != work.moves
            {
                p.cancel_consolidation(true);
                continue;
            }
            let Some(due) = work.due else {
                continue;
            };
            if work.pair.water == Some(Water::DrySelf) {
                if p.out.len() + 5 > MAX_NOTIFICATIONS { continue; }
                // ISDryMyself schedules its event from the unadjusted
                // 200-tick duration, at 200 ms per charge.
                let elapsed = ms.min(due).saturating_sub(due.saturating_sub(work.duration));
                let earned = (elapsed / 200).min(10) as u8;
                if earned == work.dried {
                    if ms >= due {
                        p.consolidation.pending = None;
                        p.consolidation.remember(work.pair, true);
                        p.notify(reply(work.pair.tx, who.online(), 3));
                    }
                } else if !self.apply_drying(i, work, earned, ms >= due)? {
                    self.live[i].cancel_consolidation(true);
                }
                continue;
            }
            let empty = work.pair.water == Some(Water::Empty);
            if (!empty && ms < due) || p.out.len() + 5 > MAX_NOTIFICATIONS {
                continue;
            }
            // The server callback runs every 100 ms. Compute the cumulative
            // target from the original fill so missed ticks and truncation
            // never remove extra water. A stop retains only committed steps.
            let earned = if ms >= due {
                work.initial_ml
            } else {
                let elapsed = ms.saturating_sub(due.saturating_sub(work.duration));
                let at = elapsed / 100 * 100;
                (u128::from(work.initial_ml) * u128::from(at) / u128::from(work.duration)) as u32
            };
            let change = if empty {
                if earned <= work.removed_ml {
                    continue;
                }
                self.bind_pair(i, work.pair)
                    .filter(|(stamp, _)| *stamp == work.stamp)
                    .and_then(|_| {
                        water::empty_change(
                            &self.world,
                            who,
                            work.pair.from,
                            earned - work.removed_ml,
                        )
                    })
            } else {
                self.prepare_merge(i, work)
            };
            let Some(change) = change else {
                self.live[i].cancel_consolidation(true);
                continue;
            };
            let w = &mut self.world;
            let p = &mut self.live[i];
            if !change.edits.is_empty() && !w.controls.try_set_many(w.app.store(), &change.edits)? {
                p.cancel_consolidation(true);
                continue;
            }
            w.storage.materials.extend(change.records);
            if matches!(
                work.pair.attachment,
                Some(Attachment::Radio(radios::remote::Command::Microphone(_)))
            ) {
                self.broadcast(i, &self.world.frequencies(who));
            } else if work.pair.attachment.is_some() && !change.edits.is_empty() {
                w.sync_issued(p);
                for frame in change.frames {
                    if radios::only_owner(&frame) {
                        self.live[i].notify(frame);
                    } else {
                        self.publish_activation(i, frame);
                    }
                }
            } else if work.pair.attachment.is_none() {
                p.known_keys = issued(w, who.owner).into_values().map(|v| v.0).collect();
                for frame in change.frames {
                    p.notify(frame);
                }
            }
            if empty && ms < due {
                let mut next = work;
                next.removed_ml = earned;
                // Only this tick's two sink/quantity revisions may change.
                let ledger = water::ledger(&self.world.controls, work.pair.from, work.stamp[7] as u8);
                next.stamp[1] = self.world.controls.revision(Control(54, work.pair.from, ledger));
                next.stamp[3] = self
                    .world
                    .controls
                    .revision(Control(115, work.pair.from, ledger));
                self.live[i].consolidation.pending = Some(next);
                if change.hands {
                    self.world.publish_hands(who, &mut self.live);
                }
                continue;
            }
            let p = &mut self.live[i];
            p.consolidation.pending = None;
            p.consolidation.remember(work.pair, true);
            p.notify(reply(work.pair.tx, who.online(), 3));
            if change.hands {
                self.world.publish_hands(who, &mut self.live);
            }
        }
        Ok(())
    }
}

fn remove_item(online: i16, id: i32) -> Vec<u8> {
    remove(&player(online), id)
}
