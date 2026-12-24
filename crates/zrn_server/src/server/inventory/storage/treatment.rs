//! NetTimedAction for component-free medical consumables. The request
//! identifies a delivered root and an examined part, never the effects.
use super::*;
mod dressings;
mod drinking;
use dressings::active_key;
pub(super) use dressings::{dressing_output, dressing_outputs};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server) enum Care {
    Disinfect,
    Apply,
    Remove,
    Wash,
    Poultice(u8),
    Pill,
    Bottle,
    Fluid(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    care: Care,
    tx: u8,
    patient: i16,
    item: i32,
    part: u8,
}
fn parse_treatment(tx: u8, online: i16, mut input: &[u8], mut care: Care) -> Option<Request> {
    if tx == 0 || input.len() > 256 {
        return None;
    }
    stock::text(&mut input, 128)?;
    if matches!(care, Care::Bottle | Care::Fluid(_)) {
        return drinking::parse_drink(tx, online, input, care);
    }
    if care == Care::Pill {
        input = input
            .strip_prefix(b"\0\0\0\x02\x01\0\x09character\x08")?
            .strip_prefix(&online.to_be_bytes())?
            .strip_prefix(b"\0\x01\0\x04item\x06\x07\0\0")?;
        let item = i32::try_from(stock::int(&mut input)?).ok()?;
        return (item > 0 && input.is_empty()).then_some(Request {
            care,
            tx,
            patient: online,
            item,
            part: 17,
        });
    }
    // PZNetKahluaTableImpl saves constructor arguments in declaration order.
    // Both PlayerID occurrences must agree, including the local/remote byte.
    let count = if care == Care::Apply { 5 } else { 4 };
    if stock::int(&mut input)? != count {
        return None;
    }
    input = input
        .strip_prefix(b"\x01\0\x09character\x08")?
        .strip_prefix(&online.to_be_bytes())?
        .strip_prefix(b"\0\x01\0\x0botherPlayer\x08")?;
    let player = input.get(..3)?;
    let patient = i16::from_be_bytes([player[0], player[1]]);
    if patient < 0 || player[2] != if patient == online { 0 } else { 255 } {
        return None;
    }
    input = match care {
        Care::Disinfect => input[3..].strip_prefix(b"\x01\0\x07alcohol")?,
        Care::Apply | Care::Poultice(_) => input[3..].strip_prefix(b"\x01\0\x04item")?,
        Care::Wash => input[3..].strip_prefix(b"\x01\0\x07bandage")?,
        Care::Remove | Care::Pill | Care::Bottle | Care::Fluid(_) => return None,
    };
    let item = if care == Care::Apply && input.first() == Some(&27) {
        care = Care::Remove;
        input = &input[1..];
        0
    } else {
        input = input.strip_prefix(b"\x06\x07\0\0")?;
        let id = i32::try_from(stock::int(&mut input)?).ok()?;
        if id <= 0 {
            return None;
        }
        id
    };
    input = input
        .strip_prefix(b"\x01\0\x08bodyPart\x0a")?
        .strip_prefix(player)?;
    let part = u8::try_from(stock::int(&mut input)?).ok()?;
    if matches!(care, Care::Apply | Care::Remove) {
        input = input
            .strip_prefix(b"\x01\0\x04doIt\x05")?
            .strip_prefix(&[u8::from(care == Care::Apply)])?;
    }
    (part < 17 && input.is_empty()).then_some(Request {
        tx,
        patient,
        item,
        part,
        care,
    })
}
fn reply(tx: u8, online: i16, state: u8, duration: u64) -> Vec<u8> {
    let mut out = crate::server::network_frame::PacketKind::NetTimedAction.start_packet();
    out.extend([tx, state]);
    out.extend(online.to_be_bytes());
    if state == ACCEPT {
        out.extend(duration.to_be_bytes());
    }
    out
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Participant {
    admission: Admission,
    owner: OwnerId,
    link: Connection,
    moves: u64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Binding {
    doctor: Participant,
    patient: Participant,
    consent: Option<u64>,
    revisions: [i64; 8],
    drink_ledger: i32,
    level: u8,
}
#[derive(Clone, Copy)]
struct Work {
    request: Request,
    binding: Binding,
    online: i16,
    duration: u64,
    due: Option<u64>,
    expires: u64,
    target_ml: u32,
    taken_ml: u32,
    next_event: u64,
}
impl Work {
    fn accepted(&self, f: &[u8]) -> bool {
        f.len() == 15
            && f.starts_with(&[134, 0, 122, self.request.tx, ACCEPT])
            && f[5..7] == self.online.to_be_bytes()
            && f[7..] == self.duration.to_be_bytes()
    }
}
#[derive(Default)]
pub(in crate::server) struct Treatment {
    pending: Option<Work>,
    history: VecDeque<(Request, bool)>,
    next_auto: u64,
}
impl Treatment {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.request.tx as i8,action.duration))
    }
}
impl Treatment {
    pub(in crate::server) fn care_effort(&self) -> Option<survival::Exertion> {
        let work = self.pending.as_ref()?;
        match work.request.care {
            Care::Disinfect | Care::Apply | Care::Remove | Care::Wash => {
                Some(survival::Exertion::labor(work.due?, work.duration, survival::met::LIGHT_DOMESTIC))
            }
            _ => None,
        }
    }
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.as_ref().is_some_and(|w| w.due.is_some())
    }
    pub(in crate::server) fn queued(&mut self, f: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.due.is_none()
            && work.accepted(f)
        {
            let due = ms.saturating_add(work.duration);
            work.due = Some(due);
            work.next_event = ms.saturating_add(100);
            work.expires = due.saturating_add(MAX_WAIT);
        }
    }
    fn remember(&mut self, request: Request, done: bool) {
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history.push_back((request, done));
    }
}
impl Peer {
    pub(in crate::server) fn cancel_treatment(&mut self, notify: bool) {
        if let Some(work) = self.treatment.pending.take() {
            self.out.retain(|f| !work.accepted(f));
            self.treatment.remember(work.request, false);
            if notify && let Some(who) = self.active() {
                self.notify(reply(work.request.tx, who.online(), REJECTED, 0));
            }
        }
    }
}

impl Host<'_> {
    fn treatment_binding(&self, i: usize, request: Request) -> Option<(usize, Binding)> {
        let w = &self.world;
        let actor = &self.live[i];
        if w.inventory.is_some()
            || actor.transactions.busy()
            || request.care != Care::Remove
                && (!actor.known_keys.contains(&request.item)
                    || w.storage.parents.contains_key(&request.item))
        {
            return None;
        }
        let j = self
            .live
            .iter()
            .position(|p| p.active().is_some_and(|a| a.online() == request.patient))?;
        let target = &self.live[j];
        let bind = |p: &Peer, other: &Peer| {
            let Phase::Active { admission, .. } = p.phase else {
                return None;
            };
            let who = p.active()?;
            if p.overflow || self.trade.active_for(p.link) || self.fleet.occupied(p.link).is_some()
            {
                return None;
            }
            if p.link != other.link {
                let (x, y, _) = w.viewer(other)?.1.tile();
                if !p
                    .downloads
                    .received_chunk((x.div_euclid(8), y.div_euclid(8)))
                {
                    return None;
                }
            }
            let level = self.survival.treatment_level(who, p.link)?;
            Some((
                Participant {
                    admission,
                    link: p.link,
                    owner: who.owner,
                    moves: p.moves,
                },
                level,
            ))
        };
        let (doctor, level) = bind(actor, target)?;
        let (patient, _) = bind(target, actor)?;
        let consent = if i == j {
            None
        } else {
            let ticket = self.examination_ticket(doctor.link, patient.link)?;
            let pair = w
                .app
                .trading_players([doctor.admission, patient.admission])?;
            if pair[0].0 != doctor.owner || pair[1].0 != patient.owner {
                return None;
            }
            Some(ticket)
        };
        let body = &w.records.get(&patient.owner)?.profile.as_ref()?.body;
        if !matches!(request.care, Care::Pill | Care::Fluid(_) | Care::Bottle)
            && !self
                .survival
                .can_treat(target.active()?, request.part, body, request.care)
            || self.live.iter().enumerate().any(|(k, p)| {
                k != i
                    && p.treatment.pending.is_some_and(|work| {
                        work.binding.patient.link == target.link
                            && work.request.part == request.part
                    })
            })
        {
            return None;
        }
        let active = active_key(patient.owner, request.part);
        let id = if request.care == Care::Remove {
            i32::try_from(w.controls.get(active)?).ok()?
        } else {
            request.item
        };
        let item = w.storage.materials.get(&id)?;
        let state = w.pack.items.describe(item.group.get(8..)?)?;
        let d = state.definition;
        if d.hidden
            || state.uses <= 0
            || state.activated
            || !matches!(item.control,Control(23,_,kind) if (definitions::ORDINARY..food::FOOD).contains(&kind))
        {
            return None;
        }
        let mut drink_ledger = 0;
        if request.care == Care::Remove {
            if w.controls.get(item.control) != Some(0) || !dressings::dressing(d) {
                return None;
            }
        } else {
            if w.controls.get(item.control) != Some(doctor.owner.0 as i64)
                || w.controls.get(active).unwrap_or_default() != 0
            {
                return None;
            }
            if matches!(request.care, Care::Bottle | Care::Fluid(_)) {
                let (slot, drink, _) = water::drinkable(w, actor.active()?, id)?;
                if i != j || request.care == Care::Bottle && drink.name != "Water" {
                    return None;
                }
                drink_ledger = water::ledger(&w.controls, id, slot);
            } else if matches!(request.care, Care::Disinfect | Care::Pill) {
                let drain = d.drain?;
                let allowed = if request.care == Care::Pill {
                    i == j && (matches!(d.name.as_str(), "Pills" | "PillsAntiDep" | "PillsBeta")
                        || d.name == "PillsVitamins" && drain.vitamins().is_some())
                } else {
                    drain.alcohol_power == 4.
                };
                if !d.simple || !allowed || drain.keep || drain.replacement.is_some() {
                    return None;
                }
            } else if !dressings::usable(&state, request.care)
                || item.group.len() != state.base_end + 8
            {
                return None;
            }
        }
        let revisions = [
            item.control,
            Control(27, id, 0),
            Control(33, id, 0),
            Control(24, doctor.owner.0 as i32, 0),
            Control(24, doctor.owner.0 as i32, 1),
            active,
            Control(54, id, drink_ledger),
            Control(55, id, drink_ledger),
        ]
        .map(|key| w.controls.revision(key));
        Some((
            j,
            Binding {
                doctor,
                patient,
                consent,
                revisions,
                drink_ledger,
                level,
            },
        ))
    }
    pub(in crate::server) fn treatment_request(
        &mut self,
        i: usize,
        f: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(who) = self.live[i].active() else {
            return Ok(false);
        };
        if let [134, 0, 121 | 122, tx, 0, 0, 0] = f
            && self.live[i]
                .treatment
                .pending
                .is_some_and(|w| w.request.tx == *tx)
        {
            self.live[i].cancel_treatment(false);
            return Ok(true);
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = f else {
            return Ok(false);
        };
        let mut input = tail;
        let care = match stock::text(&mut input, 64) {
            Some(b"ISDisinfect") => Care::Disinfect,
            Some(b"ISApplyBandage") => Care::Apply,
            Some(b"ISCleanBurn") => Care::Wash,
            Some(b"ISPlantainCataplasm") => Care::Poultice(36),
            Some(b"ISComfreyCataplasm") => Care::Poultice(37),
            Some(b"ISGarlicCataplasm") => Care::Poultice(38),
            Some(b"ISTakePillAction") => Care::Pill,
            Some(b"ISDrinkFromBottle") => Care::Bottle,
            Some(b"ISDrinkFluidAction") => Care::Fluid(1),
            _ => return Ok(false),
        };
        let online = who.online();
        let peer = &mut self.live[i];
        let Some(request) = parse_treatment(*tx, online, input, care) else {
            peer.notify(reply(*tx, online, REJECTED, 0));
            return Ok(true);
        };
        if let Some((prior, done)) = peer.treatment.history.iter().find(|(r, _)| r.tx == *tx) {
            let state = if *prior == request && *done {
                DONE
            } else {
                REJECTED
            };
            peer.notify(reply(*tx, online, state, 0));
            return Ok(true);
        }
        if let Some(old) = peer.treatment.pending
            && old.request.tx == *tx
        {
            if old.request != request {
                peer.cancel_treatment(true);
            }
            return Ok(true);
        }
        let delivered = peer.out.len() < 64
            && meals::delivered(peer)
            && !peer
                .out
                .iter()
                .any(|f| matches!(f.as_slice(), [134, 0, 24 | 167, ..] | [134, 1, 42, ..]));
        if delivered && self.treatment_binding(i, request).is_some() {
            self.interrupt_meal(i, ms, true)?;
        }
        let plan = self.treatment_binding(i, request).and_then(|(_, binding)| {
            if !delivered || self.live[i].out.len() >= 64 {
                return None;
            }
            let body = &self.world.records.get(&who.owner)?.profile.as_ref()?.body;
            let ticks = match request.care {
                Care::Pill => 165,
                Care::Bottle => 120,
                Care::Fluid(_) => 460,
                Care::Wash => 250 - u64::from(binding.level) * 6,
                _ => 120 - u64::from(binding.level) * 4,
            };
            let base = ticks * 20;
            let (duration, target_ml) = if matches!(request.care, Care::Bottle | Care::Fluid(_)) {
                let (target, ticks) = self.drink_amount(who, request)?;
                (self.survival.meal_duration(who.owner, ticks * 20)?, target)
            } else {
                (self.survival.treatment_time(who, body, base)?, 0)
            };
            Some(Work {
                request,
                binding,
                online,
                duration,
                due: None,
                expires: ms.saturating_add(MAX_WAIT),
                target_ml,
                taken_ml: 0,
                next_event: 0,
            })
        });
        let peer = &mut self.live[i];
        if let Some(work) = plan {
            peer.cancel_transfer(true);
            peer.cancel_action(true);
            peer.cancel_clothing();
            peer.cancel_reading(true);
            peer.cancel_consolidation(true);
            peer.cancel_handcraft(true);
            peer.cancel_treatment(true);
            peer.climb = None;
            peer.treatment.pending = Some(work);
            peer.notify(reply(*tx, online, ACCEPT, work.duration));
        } else {
            peer.treatment.remember(request, false);
            peer.notify(reply(*tx, online, REJECTED, 0));
        }
        Ok(true)
    }
    pub(in crate::server) fn advance_treatments(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let Some(work) = self.live[i].treatment.pending else {
                self.auto_drink(i, ms)?;
                continue;
            };
            let Some((j, _)) = self
                .treatment_binding(i, work.request)
                .filter(|(_, binding)| *binding == work.binding && ms < work.expires)
            else {
                self.live[i].cancel_treatment(true);
                continue;
            };
            if work.due.is_none_or(|due| {
                ms < due && (ms < work.next_event || !matches!(work.request.care, Care::Fluid(_)))
            }) || self.live[i].out.len() + 6 + usize::from(work.request.care == Care::Pill) > MAX_NOTIFICATIONS
                || self.live[j].out.len() + 2 > MAX_NOTIFICATIONS
            {
                continue;
            }
            let done = match work.request.care {
                Care::Disinfect | Care::Pill => self.commit_medical_use(i, j, work)?,
                Care::Bottle | Care::Fluid(_) => match self.drink_event(i, ms, work)? {
                    Some(done) => done,
                    None => continue,
                },
                _ => self.commit_dressing(i, j, work)?,
            };
            if !done {
                self.live[i].cancel_treatment(true);
                continue;
            }
            let peer = &mut self.live[i];
            peer.treatment.pending = None;
            peer.treatment.remember(work.request, true);
            peer.notify(reply(work.request.tx, work.online, DONE, 0));
        }
        Ok(())
    }
    fn commit_medical_use(&mut self, i: usize, j: usize, work: Work) -> io::Result<bool> {
        let doctor = self.live[i].active().ok_or_else(invalid)?;
        let patient = self.live[j].active().ok_or_else(invalid)?;
        let w = &mut self.world;
        let id = work.request.item;
        let state = w
            .pack
            .items
            .describe(&w.storage.materials[&id].group[8..])
            .ok_or_else(invalid)?;
        let old = &w.records[&patient.owner]
            .profile
            .as_ref()
            .ok_or_else(invalid)?
            .body;
        let mut next = old.clone();
        let staged = if work.request.care == Care::Pill {
            self.survival.prepare_pill(
                patient,
                &mut next,
                &state.definition.name,
                state.definition.drain.ok_or_else(invalid)?.vitamins(),
            )
        } else {
            self.survival.prepare_disinfection(
                patient,
                work.request.part,
                &mut next,
                work.binding.level,
                state.definition.drain.ok_or_else(invalid)?.alcohol_power,
            )
        };
        let Some((frame, publish)) = staged else {
            return Ok(false);
        };
        let actor_body = if i == j {
            &next
        } else {
            &w.records[&doctor.owner]
                .profile
                .as_ref()
                .ok_or_else(invalid)?
                .body
        };
        let Some(dose) = Dose::stage(w, doctor, id, actor_body) else {
            return Ok(false);
        };
        if !w.controls.try_set_with_character(
            w.app.store(),
            &dose.edits,
            Some((patient.owner, old, &next)),
        )? {
            return Ok(false);
        }
        w.records
            .get_mut(&patient.owner)
            .unwrap()
            .profile
            .as_mut()
            .unwrap()
            .body = next;
        dose.publish(self, i, doctor);
        // The patient owns the full part. Authorized doctors see only their
        // ongoing examination stream, with its usual field delta cadence.
        let stat_update = publish.publish_use(&mut self.survival);
        self.live[j].notify(frame);
        if let Some(stats) = stat_update {
            self.live[j].notify(stats);
        }
        Ok(true)
    }
    pub(in crate::server) fn use_tissue(&mut self, i: usize) -> io::Result<bool> {
        let actor = &self.live[i];
        let Some(who) = actor.active() else {
            return Ok(false);
        };
        let w = &mut self.world;
        if w.inventory.is_some()
            || actor.overflow
            || actor.out.len() + 4 > MAX_NOTIFICATIONS
            || actor.transactions.busy()
            || actor.consolidation.busy()
            || actor.treatment.pending.is_some()
            || self.trade.active_for(actor.link)
            || !meals::delivered(actor)
        {
            return Ok(false);
        }
        let Some(id) = materials::held(&w.controls, who.owner)
            .into_iter()
            .flatten()
            .find(|id| {
                w.storage
                    .materials
                    .get(id)
                    .and_then(|item| w.pack.items.describe(&item.group[8..]))
                    .is_some_and(|state| {
                        matches!(state.definition.name.as_str(), "Tissue" | "ToiletPaper")
                            || state
                                .definition
                                .tags
                                .iter()
                                .any(|t| t == "base:mufflesneeze")
                    })
            })
        else {
            return Ok(false);
        };
        if !actor.known_keys.contains(&id) {
            return Ok(false);
        }
        let body = &w.records[&who.owner]
            .profile
            .as_ref()
            .ok_or_else(invalid)?
            .body;
        let Some(dose) = Dose::stage(w, who, id, body) else {
            return Ok(false);
        };
        if !w.controls.try_set_many(w.app.store(), &dose.edits)? {
            return Ok(false);
        }
        dose.publish(self, i, who);
        Ok(true)
    }
}

// Single-use cost shared by manual treatments and automatic muffle items.
// The caller determines the eligible script and commits the dose edits.
struct Dose {
    item: Stored,
    edits: Vec<(Control, i64)>,
    stats: Option<(Vec<u8>, Vec<u8>)>,
    held: bool,
}
impl Dose {
    fn stage(w: &WorldHost<'_>, who: Identity, id: i32, body: &[u8]) -> Option<Self> {
        let mut item = w.storage.materials.get(&id)?.clone();
        let state = w.pack.items.describe(&item.group[8..])?;
        let d = state.definition;
        let drain = d.drain?;
        if !d.simple
            || d.hidden
            || drain.keep
            || drain.replacement.is_some()
            || state.activated
            || state.uses <= 0
            || w.storage.parents.contains_key(&id)
            || w.controls.get(item.control) != Some(who.owner.0 as i64)
        {
            return None;
        }
        let uses = state.uses - 1;
        let mut image = issued(w, who.owner);
        if !image
            .remove(&item.token)
            .is_some_and(|(key, group)| key == id && group == item.group)
        {
            return None;
        }
        let word = drain::rewrite(&w.pack.items, &mut item, uses, false)?;
        let mut edits = vec![(Control(33, id, 0), word)];
        let mut hands = materials::held(&w.controls, who.owner);
        let held = hands.contains(&Some(id));
        let stats = if uses > 0 {
            if image.insert(item.token, (id, item.group.clone())).is_some() {
                return None;
            }
            let after = w.pack.items.describe(&item.group[8..])?;
            Some((
                fields::serving_frame(who.online(), id, &after)?,
                drain::stats(who.online(), id, &after)?,
            ))
        } else {
            edits.push((item.control, 0));
            w.release_supplies(who.owner, &mut edits);
            hands = hands.map(|h| h.filter(|&k| k != id));
            None
        };
        can_receive(body, &image, hands, false)?;
        Some(Self {
            item,
            edits,
            stats,
            held,
        })
    }
    fn publish(self, host: &mut Host<'_>, i: usize, who: Identity) {
        let w = &mut host.world;
        w.storage.materials.insert(self.item.control.1, self.item);
        if let Some((fields, stats)) = self.stats {
            host.live[i].notify(fields);
            if stats.get(2) == Some(&136) {
                host.live[i].notify(stats);
            }
        } else {
            w.sync_issued(&mut host.live[i]);
        }
        if self.held {
            w.publish_hands(who, &mut host.live);
        }
    }
}
