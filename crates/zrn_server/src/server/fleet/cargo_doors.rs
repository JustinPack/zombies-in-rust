//! Stock cargo door and passenger window actions. The immutable
//! save supplies part identities, conditions and all flags besides open.
use super::*;
use terrain::{CargoDoor, PassengerWindow};

pub(in crate::server) fn door_marker(id: i16, part: u8) -> Control {
    Control(97, i32::from(id), i32::from(part))
}

impl Car {
    fn seat_window(&self, part: u8) -> Option<(usize, CargoDoor, PassengerWindow)> {
        self.cargo.iter().find_map(|slot| {
            let seat = usize::from(slot.seat?);
            let door = slot.door?;
            let window = door.window?;
            (window.part == part).then_some((seat, door, window))
        })
    }
    fn cargo_door(&self, part: u8) -> Option<CargoDoor> {
        self.cargo
            .iter()
            .filter_map(|s| s.door)
            .find(|d| d.part == part)
    }

    fn door_update(&self, door: CargoDoor) -> Vec<u8> {
        let mut out = self.prefix(70);
        out.extend(512u16.to_be_bytes());
        // One part. The inner byte count excludes its list terminator,
        // whereas the outer byte count includes that inner terminator.
        out.extend(10u16.to_be_bytes());
        out.extend([1, 0, 6, door.part, 0, 3]);
        out.extend(&self.body[door.open..door.open + 3]);
        out.extend([255, 255]);
        out
    }
    fn window_update(&self, window: PassengerWindow) -> Vec<u8> {
        let mut out = self.prefix(70);
        out.extend(256u16.to_be_bytes());
        // One index, health, open flag and terminator precede the
        // outer terminator. Windows have no per-part length.
        out.extend(4u16.to_be_bytes());
        out.push(window.part);
        out.extend(&self.body[window.open - 1..=window.open]);
        out.extend([255, 255]);
        out
    }
}

impl Fleet {
    pub(in crate::server) fn restore_doors(&mut self, w: &WorldHost<'_>) -> io::Result<()> {
        let bad = || io::Error::other("invalid parked cargo door checkpoint");
        for (key @ Control(tag, id, part), value) in w.controls.entries() {
            if !matches!(tag, 97 | 99) {
                continue;
            }
            let id = i16::try_from(id).map_err(|_| bad())?;
            let part = u8::try_from(part).map_err(|_| bad())?;
            let car = self.0.get_mut(&id).ok_or_else(bad)?;
            let (door, open) = if tag == 99 {
                let (_, door, window) = car.seat_window(part).ok_or_else(bad)?;
                (door, window.open)
            } else {
                let door = car.cargo_door(part).ok_or_else(bad)?;
                (door, door.open)
            };
            let revision = w.controls.revision(key);
            let initial = i64::from(car.body[open]);
            if !w.storage.door_bound(id, door.part)
                || revision <= 0
                || value != (initial ^ (revision & 1))
            {
                return Err(bad());
            }
            car.body[open] = value as u8;
            // Only a single close of an initially open door can have
            // occurred without a first entry in the action history.
            if tag == 97 && (value == 1 || revision > 1) {
                car.body[door.entered] = 1;
            }
        }
        Ok(())
    }

    fn door_args(&self, mut b: &[u8], online: i16, tx: u8, open: Option<bool>) -> Option<Request> {
        stock::text(&mut b, 128)?;
        if stock::int(&mut b)? != 3 {
            return None;
        }
        // NetTimedAction reconstructs the constructor in argument order.
        let [hi, lo] = online.to_be_bytes();
        b = b.strip_prefix(&[1])?;
        if stock::text(&mut b, 16)? != b"character" {
            return None;
        }
        b = b.strip_prefix(&[8, hi, lo, 0, 1])?;
        // Door actions name both a vehicle and a part. A window action
        // names only the part and a strict boolean after the character.
        let expected = if open.is_some() {
            if stock::text(&mut b, 16)? != b"vehicle" {
                return None;
            }
            b = b.strip_prefix(&[12])?;
            let id = short(&mut b)?;
            b = b.strip_prefix(&[1])?;
            Some(id)
        } else {
            None
        };
        if stock::text(&mut b, 16)? != b"part" {
            return None;
        }
        b = b.strip_prefix(&[11])?;
        let id = short(&mut b)?;
        if expected.is_some_and(|vehicle| vehicle != id) {
            return None;
        }
        let name = stock::text(&mut b, 64)?;
        let car = self.0.get(&id)?;
        let (part, state) = if let Some(state) = open {
            let door = car
                .cargo
                .iter()
                .filter_map(|s| s.door)
                .find(|d| &car.body[d.name.0..d.name.1] == name)?;
            (door.part, state)
        } else {
            b = b.strip_prefix(&[1])?;
            if stock::text(&mut b, 16)? != b"open" {
                return None;
            }
            let [5, state @ 0..=1, rest @ ..] = b else {
                return None;
            };
            b = rest;
            let window = car
                .cargo
                .iter()
                .filter_map(|s| s.door?.window)
                .find(|w| &car.body[w.name.0..w.name.1] == name)?;
            (window.part, *state != 0)
        };
        (b.is_empty() && tx != 0).then_some(Request {
            tx,
            id,
            part,
            open: state,
            window: open.is_none(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    tx: u8,
    id: i16,
    part: u8,
    open: bool,
    window: bool,
}
impl Request {
    fn key(self) -> Control {
        if self.window {
            Control(99, i32::from(self.id), i32::from(self.part))
        } else {
            door_marker(self.id, self.part)
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Binding {
    admission: Admission,
    seat: Option<(i16, usize)>,
    revision: i64,
    latch_revision: i64,
}
#[derive(Clone, Copy)]
struct Pending {
    request: Request,
    before: Binding,
    expiry: u64,
    duration: u64,
    due: Option<u64>,
}
#[derive(Default)]
pub(in crate::server) struct DoorActions {
    pending: Option<Pending>,
    history: VecDeque<(Request, Option<i64>, u64)>,
    next: u64,
}
impl DoorActions {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.request.tx as i8,action.duration))
    }
}
impl DoorActions {
    pub(in crate::server) fn queued(&mut self, frame: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.due.is_none()
            && ms < work.expiry
            && matches!(frame, [134, 0, 122, tx, 2, _, _, bytes @ ..]
                if *tx == work.request.tx && bytes == work.duration.to_be_bytes())
        {
            let due = ms.saturating_add(work.duration);
            work.due = Some(due);
            work.expiry = due.saturating_add(10_000);
        }
    }
    fn remember(&mut self, request: Request, revision: Option<i64>, ms: u64) {
        if self.history.len() >= 32 {
            self.history.pop_front();
        }
        // The byte ID is shared with other timed actions. A player who
        // rarely opens a door must eventually be allowed to reuse it.
        self.history
            .push_back((request, revision, ms.saturating_add(60_000)));
    }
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
impl Peer {
    pub(in crate::server) fn cancel_cargo_door(&mut self, notify: bool) {
        if let Some(work) = self.cargo_doors.pending.take() {
            let tx = work.request.tx;
            self.cargo_doors.remember(work.request, None, work.expiry);
            self.out.retain(|f| !f.starts_with(&[134, 0, 122, tx, 2]));
            if notify && let Some(who) = self.active() {
                self.notify(reply(tx, who.online(), 0, 0));
            }
        }
    }
}

impl Host<'_> {
    fn bind_door(&self, i: usize, request: Request) -> Option<Binding> {
        let p = &self.live[i];
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let actor = p.active()?;
        let w = &self.world;
        let seat = self.fleet.occupied(p.link);
        let car = self.fleet.0.get(&request.id)?;
        let (door, open) = if request.window {
            let (owner, door, window) = car.seat_window(request.part)?;
            if seat != Some((request.id, owner)) {
                return None;
            }
            (door, window.open)
        } else {
            let door = car.cargo_door(request.part)?;
            (door, door.open)
        };
        if p.overflow
            || p.out.len() >= 64
            || w.inventory.is_some()
            || self.trade.active_for(p.link)
            || self.survival.sleeping(actor.owner)
            || !self
                .survival
                .summary(actor.owner)
                .is_some_and(|(_, hp)| hp > 0.)
            || !w
                .storage
                .can_move_door(w, &self.live, p, seat, request.id, door.part)
            || car.body[open] == u8::from(request.open)
        {
            return None;
        }
        Some(Binding {
            admission,
            seat,
            revision: w.controls.revision(request.key()),
            latch_revision: w.controls.revision(door_marker(request.id, door.part)),
        })
    }

    pub(in crate::server) fn cargo_door_request(
        &mut self,
        i: usize,
        frame: &[u8],
        ms: u64,
    ) -> bool {
        let Some(actor) = self.live[i].active() else {
            return false;
        };
        let online = actor.online();
        if let [134, 0, 121 | 122, tx, 0, 0, 0] = frame
            && self.live[i]
                .cargo_doors
                .pending
                .is_some_and(|work| work.request.tx == *tx)
        {
            self.live[i].cancel_cargo_door(false);
            return true;
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = frame else {
            return false;
        };
        let mut b = tail;
        let open = match stock::text(&mut b, 64) {
            Some(b"ISOpenVehicleDoor") => Some(true),
            Some(b"ISCloseVehicleDoor") => Some(false),
            Some(b"ISOpenCloseVehicleWindow") => None,
            _ => return false,
        };
        let tx = *tx;
        let Some(request) = self.fleet.door_args(b, online, tx, open) else {
            if self.live[i]
                .cargo_doors
                .pending
                .is_some_and(|work| work.request.tx == tx)
            {
                self.live[i].cancel_cargo_door(false);
            }
            self.live[i].notify(reply(tx, online, 0, 0));
            return true;
        };
        let p = &mut self.live[i];
        if let Some(work) = p.cargo_doors.pending
            && work.request.tx == tx
        {
            if work.request != request {
                p.cancel_cargo_door(true);
            }
            return true;
        }
        p.cargo_doors.history.retain(|(_, _, until)| *until > ms);
        if let Some((previous, rev, _)) = p.cargo_doors.history.iter().find(|(r, _, _)| r.tx == tx)
        {
            let ok =
                previous == &request && *rev == Some(self.world.controls.revision(request.key()));
            p.notify(reply(tx, online, if ok { 3 } else { 0 }, 0));
            return true;
        }
        p.cancel_cargo_door(true);
        let Some(before) = self
            .bind_door(i, request)
            .filter(|_| ms >= self.live[i].cargo_doors.next)
        else {
            self.live[i].cargo_doors.remember(request, None, ms);
            self.live[i].notify(reply(tx, online, 0, 0));
            return true;
        };
        // The 50-tick passenger action uses the mood and body temperature
        // modifier without hand pain. Both door actions are immediate.
        let duration = if request.window {
            let Some(duration) = self.survival.meal_duration(actor.owner, 1000) else {
                self.live[i].notify(reply(tx, online, 0, 0));
                return true;
            };
            duration
        } else {
            0
        };
        let p = &mut self.live[i];
        p.cancel_treatment(true);
        p.cancel_handcraft(true);
        p.cancel_reading(true);
        p.cancel_consolidation(true);
        p.cancel_meal(true);
        p.cancel_clothing();
        p.cancel_action(true);
        p.cargo_doors.next = ms.saturating_add(50);
        p.cargo_doors.pending = Some(Pending {
            request,
            before,
            expiry: ms.saturating_add(10_000),
            duration,
            due: None,
        });
        p.notify(reply(tx, online, 2, duration));
        true
    }

    pub(in crate::server) fn advance_cargo_doors(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let Some(work) = self.live[i].cargo_doors.pending else {
                continue;
            };
            let request = work.request;
            if work.expiry <= ms || self.bind_door(i, request) != Some(work.before) {
                self.live[i].cancel_cargo_door(true);
                continue;
            }
            if work.due.is_none_or(|due| due > ms) {
                continue;
            }
            let owner = self.live[i].active().expect("bound actor");
            let key = request.key();
            let w = &mut self.world;
            if !w
                .controls
                .try_set_many(w.app.store(), &[(key, i64::from(request.open))])?
            {
                self.live[i].cancel_cargo_door(true);
                continue;
            }
            let car = self.fleet.0.get_mut(&request.id).expect("bound car");
            let frame = if request.window {
                let (_, _, window) = car
                    .seat_window(request.part)
                    .expect("bound passenger window");
                car.body[window.open] = u8::from(request.open);
                car.window_update(window)
            } else {
                let door = car.cargo_door(request.part).expect("bound cargo door");
                car.body[door.open] = u8::from(request.open);
                if request.open {
                    car.body[door.entered] = 1;
                }
                car.door_update(door)
            };
            let actor = &mut self.live[i];
            actor.cargo_doors.pending = None;
            actor
                .cargo_doors
                .remember(request, Some(w.controls.revision(key)), ms);
            self.seat_notify(request.id, frame, None);
            self.live[i].notify(reply(request.tx, owner.online(), 3, 0));
            if !request.window {
                self.script_container_update();
            }
        }
        Ok(())
    }
}
