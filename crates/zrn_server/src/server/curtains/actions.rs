//! NetTimedAction (122) and BuildAction (123). Decode only supported stock constructors;
//! no client-specified Lua, completion result, material ID or duration.
use super::*;
mod build;
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Door,
    Boards(doors::Work),
    Toggle,
    Remove,
    Add,
    Laundry(bool),
    Light(lamps::Part),
}
impl Action {
    fn packet(self) -> u8 {
        if self == Self::Boards(doors::Work::Build) {
            123
        } else {
            122
        }
    }
    fn duration(self) -> u64 {
        match self {
            Self::Toggle | Self::Door => 0,
            Self::Boards(doors::Work::Legacy) => 2000,
            Self::Boards(_) => 4000,
            Self::Laundry(_) => 20,
            Self::Light(part) => {
                if part.battery {
                    1200
                } else {
                    2400
                }
            }
            Self::Add | Self::Remove => 1000,
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
struct Request {
    tx: u8,
    action: Action,
    site: Site,
}
#[derive(Clone, Copy)]
struct Pending {
    r: Request,
    board: Option<doors::BoardPlan>,
    index: usize,
    revision: u64,
    face_revision: i64,
    item: i32,
    due: Option<u64>,
    expires: u64,
}
#[derive(Default)]
pub(in crate::server) struct Actions {
    pending: Option<Pending>,
    recent: VecDeque<(Request, bool)>,
}
impl Actions {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let r=self.pending.as_ref()?.r;
        Some((r.tx as i8,r.action.duration()))
    }
}
fn text<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (size, rest) = b.split_at_checked(2)?;
    let (field, rest) =
        rest.split_at_checked(usize::from(u16::from_be_bytes(size.try_into().ok()?)))?;
    *b = rest;
    Some(field)
}
impl Request {
    fn parse(mut b: &[u8], who: i16) -> Option<Self> {
        let (&tx, rest) = b.split_first()?;
        b = rest.strip_prefix(&[1, 0, 0])?;
        let mut action = match text(&mut b)? {
            b"ISLightActions" => Action::Light(lamps::Part {
                battery: false,
                install: None,
            }),
            b"ISBarricadeAction" => Action::Boards(doors::Work::Legacy),
            b"ISUnbarricadeAction" => Action::Boards(doors::Work::Remove),
            b"ISOpenCloseCurtain" => Action::Toggle,
            b"ISOpenCloseDoor" => Action::Door,
            b"ISRemoveSheetAction" => Action::Remove,
            b"ISAddSheetAction" => Action::Add,
            b"ISToggleClothingWasher" => Action::Laundry(true),
            b"ISToggleClothingDryer" => Action::Laundry(false),
            _ => return None,
        };
        // The optional display name is never evaluated or echoed.
        if text(&mut b)?.len() > 128 {
            return None;
        }
        if let Action::Light(ref mut part) = action {
            b = b.strip_prefix(b"\0\0\0\x04\x01\0\x04mode\x01")?;
            let install;
            (part.battery, install) = match text(&mut b)? {
                b"RemoveLightBulb" => (false, false),
                b"AddLightBulb" => (false, true),
                b"RemoveBattery" => (true, false),
                b"AddBattery" => (true, true),
                _ => return None,
            };
            b = b
                .strip_prefix(b"\x01\0\x09character\x08")?
                .strip_prefix(&who.to_be_bytes())?
                .strip_prefix(b"\0\x01\0\x0blightswitch\x07\x01\0")?;
            let (object, tail) = b.split_at_checked(10)?;
            b = object;
            let tail = tail.strip_prefix(b"\x01\0\x04item")?;
            if install {
                let id = i32::from_be_bytes(tail.strip_prefix(&[6, 7, 0, 0])?.try_into().ok()?);
                part.install = Some(id);
            } else if tail != [27] {
                return None;
            }
        } else {
            let legacy = action == Action::Boards(doors::Work::Legacy);
            b = b.strip_prefix(&[0, 0, 0, if legacy { 4 } else { 2 }])?;
            if legacy {
                b = b.strip_suffix(b"\x01\0\x07isMetal\x05\0\x01\0\x0aisMetalBar\x05\0")?;
            }
            b = b
                .strip_prefix(b"\x01\0\x09character\x08")?
                .strip_prefix(&who.to_be_bytes())?
                .strip_prefix(if matches!(action, Action::Laundry(_)) {
                    &b"\0\x01\0\x06object\x07\x01\0"[..]
                } else {
                    &b"\0\x01\0\x04item\x07\x01\0"[..]
                })?;
        }
        let [slot, x @ .., z] = b else { return None };
        let [a, c] = x.as_chunks::<4>().0 else {
            return None;
        };
        if x.len() != 8 || *slot >= 128 || tx == 0 {
            return None;
        }
        Some(Self {
            tx,
            action,
            site: (
                (
                    i32::from_be_bytes(*a),
                    i32::from_be_bytes(*c),
                    i32::from(*z as i8),
                ),
                *slot,
            ),
        })
    }
}
fn response(packet: u8, tx: u8, state: u8, who: i16) -> Vec<u8> {
    let mut f = vec![134, 0, packet, tx, state];
    f.extend(who.to_be_bytes());
    f
}

#[cfg(test)]
mod context_door_tests {
    use super::*;
    fn captured() -> Vec<u8> {
        let hex = "05010000000f49534f70656e436c6f7365446f6f72000000000002010009636861726163746572080000000100046974656d0701000300002a100000281b00";
        hex.as_bytes().chunks_exact(2).map(|pair|
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
    }
    #[test]
    fn captured_door_constructor_is_bound_to_sender() {
        let body = captured();
        let request = Request::parse(&body, 0).unwrap();
        assert!(request.action == Action::Door);
        assert_eq!(request.site, ((10768, 10267, 0), 3));
        assert_eq!(request.tx, 5);
        assert!(Request::parse(&body, 4).is_none());
    }
    #[test]
    fn door_constructor_rejects_truncation_and_trailing_bytes() {
        let mut body = captured();
        for end in 0..body.len() { assert!(Request::parse(&body[..end], 0).is_none()); }
        body.push(0);
        assert!(Request::parse(&body, 0).is_none());
    }
}
impl Request {
    fn reply(self, state: u8, who: i16) -> Vec<u8> {
        response(self.action.packet(), self.tx, state, who)
    }
    fn accept(self) -> [u8; 5] {
        [134, 0, self.action.packet(), self.tx, 2]
    }
}
impl Actions {
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.as_ref().is_some_and(|w| w.due.is_some())
    }
    fn remember(&mut self, r: Request, done: bool) {
        if self.recent.len() == 32 {
            self.recent.pop_front();
        }
        self.recent.push_back((r, done));
    }
    pub(in crate::server) fn queued(&mut self, f: &[u8], ms: u64) {
        if let Some(a) = &mut self.pending
            && f.starts_with(&a.r.accept())
        {
            a.due
                .get_or_insert(ms.saturating_add(a.r.action.duration()));
        }
    }
}
impl Peer {
    pub(in crate::server) fn cancel_action(&mut self, notify: bool) {
        if let Some(a) = self.actions.pending.take() {
            self.out.retain(|f| !f.starts_with(&a.r.accept()));
            self.actions.remember(a.r, false);
            if notify && let Some(who) = self.active() {
                self.notify(a.r.reply(0, who.online()));
            }
        }
    }
}
impl WorldHost<'_> {
    fn bind_action(&self, p: &Peer, r: Request, ms: u64) -> Option<Pending> {
        let mut pending = Pending {
            r,
            board: None,
            index: 0,
            revision: 0,
            face_revision: 0,
            item: 0,
            due: None,
            expires: ms.saturating_add(5000),
        };
        match r.action {
            Action::Boards(work) => {
                pending.board = Some(self.board_plan(p, r.site, work)?);
                pending.expires = ms.saturating_add(8000);
                return Some(pending);
            }
            Action::Light(part) => {
                (pending.index, pending.revision) = self.part_binding(p, r.site, part)?;
                return Some(pending);
            }
            Action::Laundry(washer) => {
                (pending.index, pending.revision) = self.laundry_binding(p, r.site, washer)?;
                return Some(pending);
            }
            _ => (),
        }
        let owner = p.active()?.owner.0 as i32;
        let dirs = &self.curtains;
        let index = if r.action == Action::Add {
            let faces = dirs.by_window.get(&r.site)?;
            if faces.iter().any(|&index| dirs.sites[index].state != EMPTY) {
                return None;
            }
            *faces
                .iter()
                .find(|&&index| dirs.sites[index].mount.can_reach(&self.app, p))?
        } else if let Some(index) = dirs.lookup(p, r.site) {
            index
        } else if r.action == Action::Toggle {
            *dirs
                .by_window
                .get(&r.site)?
                .iter()
                .find(|&&i| dirs.sites[i].state != EMPTY)?
        } else {
            return None;
        };
        let c = &dirs.sites[index];
        let (a, b) = c.mount.edge();
        if p.downloads.seen_curtains.get(&index) != Some(&c.state)
            || !p.downloads.received_chunk((r.site.0.0 / 8, r.site.0.1 / 8))
            || !c.mount.can_reach(&self.app, p)
            || c.board
                .is_some_and(|key| !p.downloads.seen_boards.contains_key(&key))
            || (r.action == Action::Add) != (c.state == EMPTY)
        {
            return None;
        }
        if r.action != Action::Toggle
            && (c.mount.window.is_none()
                || !p.downloads.received_chunk((b.0 / 8, b.1 / 8))
                || self.app.world().obstructed(a, b))
        {
            return None;
        }
        let item = if r.action == Action::Toggle {
            0
        } else if r.action == Action::Add {
            carried(&self.controls, owner)
                .next()
                .or_else(|| inventory::materials::sheet(&self.controls, owner))?
        } else {
            let id = if c.state > 1 {
                (c.state >> 1) as i32
            } else {
                dirs.next
            };
            let space = if sheet_key(&self.controls, id).0 == 23 {
                inventory::materials::can_carry(&self.controls, owner)
            } else {
                can_carry(&self.controls, owner)
            };
            if !space || !self.room_for_supply(p.active()?.owner, 1000) {
                return None;
            }
            id
        };
        Some(Pending {
            index,
            revision: c.revision,
            face_revision: c.board.map_or(0, |(id, reverse)| {
                self.controls.revision(Control(10, id, reverse.into()))
            }),
            item,
            ..pending
        })
    }
}
impl Host<'_> {
    pub(in crate::server) fn context_door_request(&mut self, i: usize, frame: &[u8]) -> io::Result<bool> {
        let [134, 0, 122, body @ ..] = frame else { return Ok(false) };
        let Some(who) = self.live[i].active() else { return Ok(false) };
        let Some(request) = Request::parse(body, who.online()).filter(|r| r.action == Action::Door)
            else { return Ok(false) };
        if let Some(&(prior, done)) = self.live[i].actions.recent.iter().find(|(r, _)| r.tx == request.tx) {
            self.live[i].notify(request.reply(if prior == request && done { 3 } else { 0 }, who.online()));
            return Ok(true);
        }
        if self.live[i].actions.pending.is_some() || self.live[i].out.len() + 4 >= MAX_NOTIFICATIONS {
            self.live[i].notify(request.reply(0, who.online()));
            return Ok(true);
        }
        let done = self.toggle_context_door(i, request.site)?;
        self.live[i].actions.remember(request, done);
        if done {
            let mut accepted = request.reply(2, who.online());
            accepted.extend(0u64.to_be_bytes());
            self.live[i].notify(accepted);
        }
        self.live[i].notify(request.reply(if done { 3 } else { 0 }, who.online()));
        Ok(true)
    }
    pub(in crate::server) fn timed_action(
        &mut self,
        i: usize,
        packet: u8,
        b: &[u8],
        ms: u64,
    ) -> bool {
        let p = &mut self.live[i];
        let Some(id) = p.active() else { return false };
        let Some(&tx) = b.first() else { return false };
        let who = id.online();
        // Passive client animation wait: it grants no world or player state.
        // Validate the exact captured constructor and connection-bound actor.
        if packet == 122 && tx != 0 && let Some(mut tail) = b.get(1..).and_then(|b| b.strip_prefix(&[1, 0, 0])) {
            if text(&mut tail) == Some(b"ISWaitWhileGettingUp")
                && text(&mut tail).is_some_and(|name| name.len() <= 128)
                && tail.strip_prefix(b"\0\0\0\x01\x01\0\x09character\x08")
                    .is_some_and(|actor| actor == [who.to_be_bytes()[0], who.to_be_bytes()[1], 0]) {
                let mut accepted = response(122, tx, 2, who);
                accepted.extend(0u64.to_be_bytes());
                p.notify(accepted);
                p.notify(response(122, tx, 3, who));
                return true;
            }
        }
        if b == [tx, 0, 0, 0] {
            if p.actions.pending.is_some_and(|a| a.r.tx == tx) {
                p.cancel_action(false);
            }
            return true;
        }
        let request = match packet {
            123 if b.len() <= 2048 => build::parse(b, who),
            122 if b.len() <= 384 => Request::parse(b, who),
            _ => None,
        };
        if let Some(a) = p.actions.pending
            && a.r.tx == tx
        {
            if request != Some(a.r) {
                p.cancel_action(true);
            }
            return true;
        }
        let Some(r) = request else {
            p.notify(response(packet, tx, 0, who));
            return true;
        };
        if let Some(&(old, done)) = p.actions.recent.iter().find(|(old, _)| old.tx == tx) {
            p.notify(r.reply(if old == r && done { 3 } else { 0 }, who));
            return true;
        }
        let pending = self.world.bind_action(p, r, ms);
        if self.trade.is_some() || p.actions.pending.is_some() || pending.is_none() {
            p.actions.remember(r, false);
            p.notify(r.reply(0, who));
            return true;
        }
        p.cancel_transfer(true);
        p.climb = None;
        p.actions.pending = pending;
        let mut accept = r.reply(2, who);
        accept.extend(r.action.duration().to_be_bytes());
        p.notify(accept);
        true
    }
    pub(in crate::server) fn advance_actions(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let p = &mut self.live[i];
            let Some(a) = p.actions.pending else { continue };
            if ms >= a.expires || p.overflow || p.active().is_none() {
                p.cancel_action(true);
                continue;
            }
            if a.due.is_none_or(|due| ms < due)
                || p.out.len() + if a.board.is_some() { 8 } else { 3 } > MAX_NOTIFICATIONS
            {
                continue;
            }
            if !self.world.bind_action(p, a.r, ms).is_some_and(|n| {
                n.index == a.index
                    && n.board == a.board
                    && n.face_revision == a.face_revision
                    && n.revision == a.revision
                    && (a.r.action != Action::Add || n.item == a.item)
            }) {
                p.cancel_action(true);
                continue;
            }
            let id = p.active().unwrap();
            if matches!(
                a.r.action,
                Action::Laundry(_) | Action::Light(_) | Action::Boards(_)
            ) {
                match a.r.action {
                    Action::Boards(_) => self.finish_boards(i, a.board.unwrap())?,
                    Action::Light(part) => self.lamp_part(i, a.index, part)?,
                    _ => self.toggle_laundry(a.index)?,
                }
                let p = &mut self.live[i];
                p.actions.pending = None;
                p.actions.remember(a.r, true);
                p.notify(a.r.reply(3, id.online()));
                continue;
            }
            let w = &mut self.world;
            let c = &w.curtains.sites[a.index];
            if a.r.action == Action::Toggle {
                let next = c.state ^ 1;
                w.controls.set(w.app.store(), c.mount.key(), next)?;
                p.actions.pending = None;
                p.actions.remember(a.r, true);
                self.publish_curtain(a.index, next);
                self.live[i].notify(a.r.reply(3, id.online()));
                continue;
            }
            let add = a.r.action == Action::Add;
            let fresh = !add && c.state <= 1;
            let item = if fresh { w.curtains.next } else { a.item };
            let (state, owner) = if add {
                (i64::from(item) * 2 + 1, 0)
            } else {
                (EMPTY, id.owner.0 as i64)
            };
            let key = sheet_key(&w.controls, item);
            let mut changes = vec![(c.mount.key(), state), (key, owner)];
            let released = w.release_supplies(id.owner, &mut changes);
            w.controls.set_many(w.app.store(), &changes)?;
            if fresh {
                w.curtains.next += 1;
            }
            p.actions.pending = None;
            p.actions.remember(a.r, true);
            if released {
                w.publish_hands(id, &mut self.live);
            }
            if add {
                w.sync_issued(&mut self.live[i]);
            }
            self.publish_curtain(a.index, state);
            let p = &mut self.live[i];
            if !add {
                self.world.sync_issued(p);
            }
            p.notify(a.r.reply(3, id.online()));
        }
        Ok(())
    }
}
