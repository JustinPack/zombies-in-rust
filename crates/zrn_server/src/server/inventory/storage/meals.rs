//! ISEatFoodAction is an intent. A client never supplies an edible body,
//! nutrition state, time credit, utensil bonus or completed serving.
use super::*;

#[derive(Clone, Copy, PartialEq)]
struct Serving {
    tx: u8,
    id: i32,
    requested: f32,
}
#[derive(Clone, Copy)]
struct Work {
    request: Serving,
    admission: Admission,
    link: Connection,
    owner: OwnerId,
    online: i16,
    revision: [i64; 7],
    utensil: Option<Utensil>,
    duration: u64,
    start: Option<u64>,
    expires: u64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Utensil {
    id: i32,
    root: i32,
    revisions: [i64; 4],
}
impl Work {
    fn acceptance(&self, frame: &[u8]) -> bool {
        frame.len() == 15
            && frame.starts_with(&[134, 0, 122, self.request.tx, ACCEPT])
            && frame[5..7] == self.online.to_be_bytes()
            && frame[7..] == self.duration.to_be_bytes()
    }
    fn bound(&self, host: &Host<'_>, i: usize) -> bool {
        let p = &host.live[i];
        let w = &host.world;
        let id = self.request.id;
        !p.overflow
            && p.link == self.link
            && matches!(p.phase, Phase::Active { admission, .. } if admission == self.admission)
            && p.active()
                .is_some_and(|who| who.owner == self.owner && who.online() == self.online)
            && !p.transactions.busy()
            && !host.trade.active_for(p.link)
            && host.fleet.occupied(p.link).is_none()
            && host.survival.can_eat(self.owner, p.link)
            && p.known_keys.contains(&id)
            && w.serving_revisions(self.owner, id) == Some(self.revision)
            && self.utensil.is_none_or(|u| {
                p.known_keys.contains(&u.root) && w.utensil_stamp(self.owner, u.id) == Some(u)
            })
    }
}
#[derive(Default)]
pub(in crate::server) struct Meals {
    pending: Option<Work>,
    history: VecDeque<(Serving, bool)>,
    finished: VecDeque<Finished>,
}
impl Meals {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.request.tx as i8,action.duration))
    }
}
struct Finished {
    owner: OwnerId,
    admission: Admission,
    location: Control,
    registry: u16,
    revision: i64,
}
fn reply(tx: u8, online: i16, state: u8, duration: u64) -> Vec<u8> {
    let mut out = crate::server::network_frame::PacketKind::NetTimedAction.start_packet();
    out.extend([tx, state]);
    out.extend(online.to_be_bytes());
    if state == 2 {
        out.extend(duration.to_be_bytes());
    }
    out
}
fn parse_serving(tx: u8, online: i16, mut b: &[u8]) -> Option<Serving> {
    if tx == 0 || b.len() > 256 {
        return None;
    }
    stock::text(&mut b, 128)?;
    b = b
        .strip_prefix(b"\0\0\0\x03\x01\0\x09character\x08")?
        .strip_prefix(&online.to_be_bytes())?;
    b = b.strip_prefix(b"\0\x01\0\x04item\x06\x07\0\0")?;
    let id = i32::try_from(stock::int(&mut b)?).ok()?;
    b = b.strip_prefix(b"\x01\0\x0apercentage")?;
    let requested = match b.split_first()? {
        (2, n) => f64::from_be_bytes(n.try_into().ok()?),
        (0, n) => f64::from(i32::from_be_bytes(n.try_into().ok()?)),
        (27, []) => 1.,
        _ => return None,
    };
    (id > 0 && (0.01..=1.).contains(&requested)).then_some(Serving {
        tx,
        id,
        requested: requested as f32,
    })
}
// The private key list is updated while enqueueing a delta. A key is not
// evidence of delivery until the corresponding frame leaves the peer queue.
pub(super) fn delivered(p: &Peer) -> bool {
    !p.out.iter().any(|frame| {
        matches!(
            frame.as_slice(),
            [134, 0, 125..=127, 7 | 8, ..] | [134, 0, 136 | 143 | 149 | 220, ..]
        )
    })
}
impl Meals {
    pub(super) fn consumed_by(
        &self,
        w: &WorldHost<'_>,
        owner: OwnerId,
        admission: Admission,
        id: i32,
        registry: u16,
    ) -> bool {
        self.finished.iter().rev().any(|r| {
            r.owner == owner
                && r.admission == admission
                && r.registry == registry
                && r.location.1 == id
                && w.controls.get(r.location) == Some(0)
                && w.controls.revision(r.location) == r.revision
                && w.controls.get(Control(28, id, 0)) == Some(0)
        })
    }
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.as_ref().is_some_and(|w| w.start.is_some())
    }
    pub(in crate::server) fn queued(&mut self, frame: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.start.is_none()
            && work.acceptance(frame)
        {
            work.start = Some(ms);
            work.expires = ms.saturating_add(work.duration + MAX_WAIT);
        }
    }
    fn remember(&mut self, r: Serving, done: bool) {
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history.push_back((r, done));
    }
}
impl Peer {
    pub(in crate::server) fn cancel_meal(&mut self, notify: bool) {
        if let Some(work) = self.meals.pending.take() {
            let tx = work.request.tx;
            self.out.retain(|f| !work.acceptance(f));
            self.meals.remember(work.request, false);
            if notify && let Some(who) = self.active() {
                self.notify(reply(tx, who.online(), 0, 0));
            }
        }
    }
}
impl WorldHost<'_> {
    fn serving_revisions(&self, owner: OwnerId, id: i32) -> Option<[i64; 7]> {
        let item = self.storage.materials.get(&id)?;
        if item.control.2 < food::FOOD
            || self.storage.parents.contains_key(&id)
            || self.controls.get(item.control) != Some(owner.0 as i64)
        {
            return None;
        }
        Some(
            [
                item.control,
                Control(27, id, 0),
                Control(28, id, 0),
                Control(62, id, 0),
                Control(63, id, 0),
                Control(24, owner.0 as i32, 0),
                Control(24, owner.0 as i32, 1),
            ]
            .map(|key| self.controls.revision(key)),
        )
    }
    fn utensil_stamp(&self, owner: OwnerId, id: i32) -> Option<Utensil> {
        let item = self.storage.materials.get(&id)?;
        let mut root = id;
        while let Some(&parent) = self.storage.parents.get(&root) {
            root = parent;
        }
        let root_control = self.storage.materials.get(&root)?.control;
        if self.controls.get(root_control) != Some(owner.0 as i64) {
            return None;
        }
        let revisions = [
            item.control,
            Control(27, id, 0),
            root_control,
            bags::marker(root),
        ]
        .map(|key| self.controls.revision(key));
        Some(Utensil {
            id,
            root,
            revisions,
        })
    }
    fn utensil(&self, p: &Peer, owner: OwnerId, mode: u8) -> Option<Utensil> {
        if mode == 0 {
            return None;
        }
        // The action resolves forks before spoons, except for bowls. Within
        // each type prefer tagged and unbroken items, including bag contents.
        self.owned_items(owner)?
            .items
            .into_iter()
            .filter_map(|item| {
                let state = item.state?;
                let d = state.definition;
                if state.condition == 0 || d.hidden {
                    return None;
                }
                let rank = if mode == 2 && d.tags.iter().any(|t| t == "base:fork") {
                    0
                } else if mode == 2 && d.name == "Fork" {
                    1
                } else if d.tags.iter().any(|t| t == "base:spoon") {
                    2
                } else if d.name == "Spoon" {
                    3
                } else {
                    return None;
                };
                let stamp = self.utensil_stamp(owner, item.id)?;
                p.known_keys.contains(&stamp.root).then_some((rank, stamp))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, stamp)| stamp)
    }
}
impl Host<'_> {
    // Retire the transaction before computing a partial use. A late reject,
    // duplicate start or a competing action cannot apply the portion twice.
    pub(in crate::server) fn interrupt_meal(&mut self, i: usize, ms: u64, notify: bool) -> io::Result<()> {
        let Some(work) = self.live[i].meals.pending else {
            return Ok(());
        };
        self.live[i].cancel_meal(false);
        if let Some(start) = work.start
            && ms > start
            && ms < work.expires
            && self.live[i].out.len() + 6 <= MAX_NOTIFICATIONS
        {
            let progress = (ms - start) as f32 / work.duration as f32;
            self.consume(i, work, if progress > 0.95 { 1. } else { progress }, true)?;
        }
        let p = &mut self.live[i];
        if notify
            && p.active()
                .is_some_and(|who| who.owner == work.owner && who.online() == work.online)
            && matches!(p.phase, Phase::Active { admission, .. } if admission == work.admission)
        {
            p.notify(reply(work.request.tx, work.online, REJECTED, 0));
        }
        Ok(())
    }
    fn bind_serving(&self, i: usize, r: Serving, ms: u64) -> Option<Work> {
        let p = &self.live[i];
        let who = p.active()?;
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let w = &self.world;
        if p.overflow
            || w.inventory.is_some()
            || p.transactions.busy()
            || !p.known_keys.contains(&r.id)
            || self.trade.active_for(p.link)
            || self.fleet.occupied(p.link).is_some()
            || !self.survival.can_eat(who.owner, p.link)
        {
            return None;
        }
        let item = w.storage.materials.get(&r.id)?;
        let revision = w.serving_revisions(who.owner, r.id)?;
        let state = w.pack.items.describe(&item.group[8..])?;
        if state.definition.hidden || !state.definition.simple {
            return None;
        }
        let f = state.food?;
        if f.cant_eat || f.byproduct || f.opening_recipe.is_some()
            || f.whole_medicine() && r.requested != 1.
            || w.storage.expired(f.aged(&w.clock))
        {
            return None;
        }
        let utensil = w.utensil(p, who.owner, f.utensils);
        let duration = self
            .survival
            .meal_duration(who.owner, f.duration(r.requested, utensil.is_some()))?;
        Some(Work {
            request: r,
            admission,
            link: p.link,
            owner: who.owner,
            online: who.online(),
            revision,
            utensil,
            duration,
            start: None,
            expires: ms.saturating_add(MAX_WAIT),
        })
    }
    pub(in crate::server) fn meal_request(
        &mut self,
        i: usize,
        frame: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(who) = self.live[i].active() else {
            return Ok(false);
        };
        if let [134, 0, 121 | 122, tx, 0, 0, 0] = frame
            && let Some(work) = self.live[i].meals.pending
            && work.request.tx == *tx
        {
            self.interrupt_meal(i, ms, false)?;
            return Ok(true);
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = frame else {
            return Ok(false);
        };
        let mut b = tail;
        if stock::text(&mut b, 64) != Some(b"ISEatFoodAction") {
            return Ok(false);
        }
        let online = who.online();
        let Some(r) = parse_serving(*tx, online, b) else {
            let p = &mut self.live[i];
            if p.meals.pending.is_some_and(|w| w.request.tx == *tx) {
                p.cancel_meal(false);
            }
            p.notify(reply(*tx, online, REJECTED, 0));
            return Ok(true);
        };
        let p = &mut self.live[i];
        if let Some((old, done)) = p.meals.history.iter().find(|(old, _)| old.tx == *tx) {
            p.notify(reply(
                *tx,
                online,
                if *old == r && *done { 3 } else { 0 },
                0,
            ));
            return Ok(true);
        }
        if let Some(pending) = p.meals.pending
            && pending.request.tx == *tx
        {
            if pending.request != r {
                p.cancel_meal(true);
            }
            return Ok(true);
        }
        let mut work = if p.out.len() < 64 && delivered(p) {
            self.bind_serving(i, r, ms)
        } else {
            None
        };
        if let Some(prior) = work
            && self.live[i].meals.pending.is_some()
        {
            self.interrupt_meal(i, ms, true)?;
            // The stop may have changed the very same item, hands, mood or
            // satiety. Never reuse a plan built before the prior meal's CAS.
            work = self
                .bind_serving(i, r, ms)
                .filter(|new| prior.revision[2] == new.revision[2]);
        }
        let p = &mut self.live[i];
        if let Some(work) = work {
            p.cancel_transfer(true);
            p.cancel_clothing();
            p.cancel_action(true);
            p.climb = None;
            p.meals.pending = Some(work);
            p.notify(reply(*tx, online, 2, work.duration));
        } else {
            p.meals.remember(r, false);
            p.notify(reply(*tx, online, 0, 0));
        }
        Ok(true)
    }
    pub(in crate::server) fn advance_meals(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let Some(work) = self.live[i].meals.pending else {
                continue;
            };
            if ms >= work.expires || !work.bound(self, i) {
                self.live[i].cancel_meal(true);
                continue;
            }
            if self.live[i].out.len() + 6 > MAX_NOTIFICATIONS
                || work
                    .start
                    .is_none_or(|start| ms.saturating_sub(start) < work.duration)
            {
                continue;
            }
            let done = self.consume(i, work, 1., false)?;
            let p = &mut self.live[i];
            p.meals.pending = None;
            p.meals.remember(work.request, done);
            if let Some(who) = p.active() {
                p.notify(reply(
                    work.request.tx,
                    who.online(),
                    if done { 3 } else { 0 },
                    0,
                ));
            }
        }
        Ok(())
    }
    fn consume(&mut self, i: usize, work: Work, progress: f32, stopped: bool) -> io::Result<bool> {
        let r = work.request;
        if !work.bound(self, i) {
            return Ok(false);
        }
        let Some(bound) = self.bind_serving(i, r, 0) else {
            return Ok(false);
        };
        if bound.revision != work.revision || bound.utensil != work.utensil {
            return Ok(false);
        }
        let peer = &mut self.live[i];
        let who = peer.active().ok_or_else(invalid)?;
        let w = &mut self.world;
        let item = &w.storage.materials[&r.id];
        let state = w
            .pack
            .items
            .describe(&item.group[8..])
            .ok_or_else(invalid)?;
        let original = state.food.ok_or_else(invalid)?;
        let location = item.control;
        let registry = u16::from_be_bytes([item.group[8], item.group[9]]);
        let current = original.aged(&w.clock);
        if stopped && current.effective_hunger().abs() * 100. <= 1. {
            return Ok(false);
        }
        let share = current.fraction(r.requested * progress);
        if share <= 0. || 1. - share == 1. {
            return Ok(false);
        }
        let mut updated = item.clone();
        let mut replacement = None;
        let mut edits;
        let held = materials::held(&w.controls, who.owner);
        let mut final_hands = held;
        let mut image = issued(w, who.owner);
        if !image
            .remove(&item.token)
            .is_some_and(|(id, group)| id == r.id && group == item.group)
        {
            return Ok(false);
        }
        let cooking = heater::packed(original) != heater::packed(current);
        let partial = if share < 1. {
            if work.revision[2] >= 16384 {
                return Ok(false);
            }
            let basis = if cooking { current } else { original };
            let Some(remaining) = basis.with_portion(basis.portion().map(|n| n * (1. - share)), 1)
            else {
                return Ok(false);
            };
            if updated.portion(&state, remaining).is_none() {
                return Ok(false);
            }
            let Some(after) = w.pack.items.describe(&updated.group[8..]) else {
                return Ok(false);
            };
            if image
                .insert(updated.token, (r.id, updated.group.clone()))
                .is_some()
            {
                return Ok(false);
            }
            edits = portions::portion_edits(r.id, Some(remaining));
            let Some(fields) = fields::serving_frame(who.online(), r.id, &after) else {
                return Ok(false);
            };
            Some((
                fields,
                portions::food_stats(who.online(), r.id, &after, remaining.aged(&w.clock)),
            ))
        } else {
            edits = portions::portion_edits(r.id, None);
            edits.push((item.control, 0));
            if original.empty_vessel().is_some() {
                let Some(tin) = cans::stage(w, who, &state, r.id, &mut edits, &mut image) else {
                    return Ok(false);
                };
                replacement = Some(tin);
            }
            w.release_supplies(who.owner, &mut edits);
            final_hands = held.map(|hand| hand.filter(|&id| id != r.id));
            None
        };
        if cooking {
            edits.extend(cold::words(r.id, current));
            edits.push((Control(88, r.id, 0), heater::packed(current)));
        }
        let profile = w
            .records
            .get_mut(&who.owner)
            .and_then(|r| r.profile.as_mut())
            .ok_or_else(invalid)?;
        let mut next = profile.body.clone();
        let (nutrition, publish) =
            self.survival
                .prepare_meal(who, &mut next, current, share, work.utensil.is_some())?;
        let eat = portions::eaten(
            who.online(),
            share,
            nutrition,
            &item.group,
            state.base_end,
            current,
        );
        if can_receive(&next, &image, final_hands, replacement.is_some()).is_none()
            || !w.controls.try_set_with_character(
                w.app.store(),
                &edits,
                Some((who.owner, &profile.body, &next)),
            )?
        {
            return Ok(false);
        }
        profile.body = next;
        if let Some(tin) = replacement {
            w.storage.materials.insert(tin.control.1, tin);
        }
        publish(peer);
        peer.notify(eat);
        if let Some((fields, frame)) = partial {
            w.storage.materials.insert(r.id, updated);
            peer.notify(fields);
            peer.notify(frame);
            if held.contains(&Some(r.id)) {
                let frame = w.material_equipment(who);
                self.broadcast(i, &frame);
            }
        } else {
            if peer.meals.finished.len() == 32 {
                peer.meals.finished.pop_front();
            }
            peer.meals.finished.push_back(Finished {
                owner: who.owner,
                admission: work.admission,
                location,
                registry,
                revision: w.controls.revision(location),
            });
            w.sync_issued(peer);
            if held.contains(&Some(r.id)) {
                w.publish_hands(who, &mut self.live);
            }
        }
        Ok(true)
    }
}
