//! A player's packet references a direct inventory member. A nested, world
//! or remote clock cannot be addressed through this path.
use super::*;
use definitions::Alarm;

pub(super) fn key(id: i32) -> Control {
    Control(70, id, 0)
}

pub(super) fn saved(defs: &Definitions, item: &Stored) -> Option<(Alarm, u16)> {
    let state = defs.describe(item.group.get(8..)?)?;
    let d = state.definition;
    if d.family == "alarmclockclothing" && d.name.contains("Classic") {
        return None;
    }
    Some((state.alarm?, d.alarm.as_ref()?.1))
}

pub(super) fn rewrite(defs: &Definitions, item: &mut Stored, alarm: Alarm) -> Option<()> {
    let end = item.group.len();
    item.group
        .get_mut(end.checked_sub(17)?..)?
        .copy_from_slice(&alarm.bytes());
    (saved(defs, item)?.0 == alarm).then_some(())
}

pub(super) fn restore(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    let originals = storage.ground.original_clocks();
    for (control @ Control(k, id, slot), v) in c.entries() {
        if k != 70 {
            continue;
        }
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        if slot != 0
            || c.revision(control) < 1
            || (c.get(item.control).is_none() && !originals.contains(&id))
            || saved(defs, item).is_none()
        {
            return Err(invalid());
        }
        let state = Alarm::unpack(v).ok_or_else(invalid)?;
        if state.hour < 0 {
            return Err(invalid());
        }
        rewrite(defs, item, state).ok_or_else(invalid)?;
    }
    Ok(())
}

pub(super) fn request(mut b: &[u8]) -> Option<(i32, Option<(i32, i32, bool)>)> {
    let id = stock::int(&mut b)? as i32;
    if b == [1] {
        return Some((id, None));
    }
    b = b.strip_prefix(&[0])?;
    let hour = stock::int(&mut b)?;
    let minute = stock::int(&mut b)?;
    let force = stock::int(&mut b)? as i32;
    let &[enabled] = b else { return None };
    if hour >= 24
        || minute >= 60
        || minute % 10 != 0
        || enabled > 1
        || !(force == -1 || (0..60).contains(&force) && force % 10 == 0)
    {
        return None;
    }
    Some((id, Some((hour as i32, minute as i32, enabled != 0))))
}

fn frame(online: i16, id: i32, a: Alarm, stop: bool) -> Vec<u8> {
    let mut bytes = crate::server::network_frame::PacketKind::SyncPlayerAlarmClock.start_packet();
    bytes.extend(online.to_be_bytes());
    payload(&mut bytes, id, a, stop);
    bytes
}
pub(super) fn payload(bytes: &mut Vec<u8>, id: i32, a: Alarm, stop: bool) {
    bytes.extend(id.to_be_bytes());
    bytes.push(u8::from(stop));
    if !stop {
        bytes.extend(a.hour.to_be_bytes());
        bytes.extend(a.minute.to_be_bytes());
        bytes.extend(a.suppress.to_be_bytes());
        bytes.push(u8::from(a.enabled));
    }
}

#[derive(Clone, Copy)]
pub(super) struct Now {
    hour: i32,
    minute: i32,
    hours: f64,
}
impl Now {
    pub(super) fn current(w: &WorldHost<'_>) -> Self {
        // World age changes day at 07:00. Use the same integer minute as
        // the clock event dispatcher rather than a rounded network float.
        let minutes = w.clock.age_minutes() + 420;
        Self {
            hour: ((minutes / 60) % 24) as i32,
            minute: ((minutes % 60) / 10 * 10) as i32,
            hours: w.clock.age_seconds() as f64 / 3600.,
        }
    }
    pub(super) fn setting(self, prior: Alarm, intent: Option<(i32, i32, bool)>) -> Alarm {
        if let Some((hour, minute, enabled)) = intent {
            return self.update(Alarm {
                hour,
                minute,
                enabled,
                since: -1.,
                suppress: -1,
            });
        }
        if prior.since < 0. {
            return prior;
        }
        Alarm {
            since: -1.,
            suppress: self.minute,
            ..prior
        }
    }
    pub(super) fn update(self, mut a: Alarm) -> Alarm {
        if !a.enabled {
            return a;
        }
        if a.suppress != self.minute {
            a.suppress = -1;
        }
        if a.since < 0.
            && a.suppress != self.minute
            && a.hour == self.hour
            && a.minute == self.minute
        {
            a.since = self.hours as f32;
        }
        if a.since >= 0. {
            a.since = a.since.min(self.hours as f32);
            if f64::from(a.since) + 0.5 < self.hours {
                a.since = -1.;
                a.suppress = self.minute;
            }
        }
        a
    }
}

impl WorldHost<'_> {
    // An alarm in a carried bag uses the outer player's square for noise.
    // Its immediate container has no player parent, so it must never send
    // the direct player clock packet. Update all changed clocks in one root
    // together, preserving the bag's exploration and looting flags.
    fn tick_bag_clocks(&mut self, who: Identity, root: i32, now: Now) -> io::Result<u16> {
        let Some(container) = self.storage.materials.get(&root) else { return Ok(0) };
        if self.storage.parents.contains_key(&root)
            || self.controls.get(container.control) != Some(who.owner.0 as i64)
        {
            return Ok(0);
        }
        let mut pending = vec![(root, 1usize)];
        let mut budget = bags::MAX_TREE;
        let mut radius = 0;
        let mut records = BTreeMap::new();
        let mut edits = Vec::new();
        while let Some((parent, depth)) = pending.pop() {
            if depth > bags::DEPTH || budget == 0 { return Ok(0); }
            budget -= 1;
            // Only the explicit trees recomposed by restore_bags can carry
            // these edits. Leave opaque and untracked save records untouched.
            if !matches!(self.controls.get(bags::marker(parent)), Some(1 | 2)) { continue; }
            let Some(bag) = self.storage.materials.get(&parent).and_then(|m| m.bag.as_ref()) else {
                return Ok(0);
            };
            for id in bag.contents() {
                let Some(child) = self.storage.materials.get(&id) else { return Ok(0) };
                if self.storage.parents.get(&id) != Some(&parent) { return Ok(0); }
                if self.controls.get(child.control) != Some(-bags::PARENT - i64::from(parent)) {
                    continue;
                }
                if child.bag.is_some() {
                    pending.push((id, depth + 1));
                    continue;
                }
                if budget == 0 { return Ok(0); }
                budget -= 1;
                let Some(data) = child.group.get(8..10) else { return Ok(0) };
                let registry = u16::from_be_bytes([data[0], data[1]]);
                if self.pack.items.loot_definition(registry).is_none_or(|d| d.alarm.is_none()) {
                    continue;
                }
                let Some((prior, range)) = saved(&self.pack.items, child) else { continue };
                if !prior.enabled { continue; }
                let next = now.update(prior);
                if next.since >= 0. { radius = radius.max(range); }
                if next != prior {
                    let mut item = child.clone();
                    rewrite(&self.pack.items, &mut item, next).ok_or_else(invalid)?;
                    if records.insert(id, item).is_some() { return Ok(0); }
                    edits.push((key(id), next.pack()));
                }
            }
        }
        if edits.is_empty() { return Ok(radius); }
        if self.storage.repack_clocks(root, &mut records).is_none() { return Ok(0); }
        let mut personal = issued(self, who.owner);
        let Some(group) = personal.get_mut(&container.token) else { return Ok(0) };
        group.1.clone_from(&records[&root].group);
        let held = materials::held(&self.controls, who.owner);
        let Some(profile) = self.records.get(&who.owner).and_then(|r| r.profile.as_ref()) else {
            return Ok(0);
        };
        if can_receive(&profile.body, &personal, held, false).is_none()
            || !self.controls.try_set_many(self.app.store(), &edits)?
        {
            return Ok(0);
        }
        self.storage.materials.extend(records);
        Ok(radius)
    }

    fn direct_alarm(&self, who: Identity, id: i32) -> Option<(Alarm, u16)> {
        let m = self.storage.materials.get(&id)?;
        if self.storage.parents.contains_key(&id)
            || self.controls.get(m.control) != Some(who.owner.0 as i64)
        {
            return None;
        }
        saved(&self.pack.items, m)
    }

    fn save_alarm(&mut self, who: Identity, id: i32, a: Alarm) -> io::Result<bool> {
        let mut next = self.storage.materials.get(&id).ok_or_else(invalid)?.clone();
        rewrite(&self.pack.items, &mut next, a).ok_or_else(invalid)?;
        if self.controls.get(next.control) != Some(who.owner.0 as i64)
            || !self
                .controls
                .try_set_many(self.app.store(), &[(key(id), a.pack())])?
        {
            return Ok(false);
        }
        self.storage.materials.insert(id, next);
        Ok(true)
    }
}

impl Host<'_> {
    pub(in crate::server) fn player_alarm(
        &mut self,
        i: usize,
        b: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some((id, intent)) = b.strip_prefix(&[0, 0]).and_then(request) else {
            return Ok(false);
        };
        let p = &mut self.live[i];
        let Some(who) = p.active() else {
            return Ok(false);
        };
        if self.world.inventory.is_some()
            || !p.known_keys.contains(&id)
            || p.transactions.busy()
            || !meals::delivered(p)
            || self.trade.active_for(p.link)
            || p.overflow
            || self
                .survival
                .summary(who.owner)
                .is_none_or(|(_, hp)| hp <= 0.)
        {
            return Ok(false);
        }
        let Some((prior, _)) = self.world.direct_alarm(who, id) else {
            return Ok(false);
        };
        if ms < p.alarm_until {
            return Ok(true);
        }
        p.alarm_until = ms.saturating_add(100);
        let now = Now::current(&self.world);
        let a = now.setting(prior, intent);
        if a == prior || !self.world.save_alarm(who, id, a)? {
            p.notify(frame(who.online(), id, prior, false));
        } else {
            self.publish_activation(i, frame(who.online(), id, a, intent.is_none()));
        }
        Ok(true)
    }

    pub(in crate::server) fn advance_alarms(&mut self, ms: u64) -> io::Result<()> {
        if ms < self.alarm_tick || self.world.inventory.is_some() {
            return Ok(());
        }
        self.alarm_tick = ms.saturating_add(1000);
        let now = Now::current(&self.world);
        self.ground_alarms(now, ms)?;
        for i in 0..self.live.len() {
            let Some((who, pos, _)) = self.world.viewer(&self.live[i]) else {
                continue;
            };
            let mut radius = 0;
            let ids: Vec<_> = self
                .world
                .controls
                .carried(who.owner.0 as i32)
                .filter_map(|Control(_, id, _)| {
                    let m = self.world.storage.materials.get(&id)?;
                    if m.bag.is_some() { return Some((id, true)); }
                    let data = m.group.get(8..10)?;
                    let registry = u16::from_be_bytes(data.try_into().ok()?);
                    self.world
                        .pack
                        .items
                        .loot_definition(registry)?
                        .alarm
                        .as_ref()
                        .map(|_| (id, false))
                })
                .collect();
            let p = &self.live[i];
            let ready = !p.overflow && !p.transactions.busy() && !p.consolidation.busy()
                && meals::delivered(p) && !self.trade.active_for(p.link);
            for (id, bag) in ids {
                if bag {
                    if ready && self.live[i].known_keys.contains(&id) {
                        radius = radius.max(self.world.tick_bag_clocks(who, id, now)?);
                    }
                    continue;
                }
                let Some((prior, range)) = self.world.direct_alarm(who, id) else {
                    continue;
                };
                if !prior.enabled {
                    continue;
                }
                let a = now.update(prior);
                if a != prior {
                    if !self.world.save_alarm(who, id, a)? {
                        continue;
                    }
                    if (a.since >= 0.) != (prior.since >= 0.) {
                        self.publish_activation(i, frame(who.online(), id, a, a.since < 0.));
                    }
                }
                if a.since >= 0. {
                    radius = radius.max(range);
                }
            }
            if radius > 0 {
                self.population.hear(pos.tile(), radius, ms);
            }
        }
        Ok(())
    }
}
