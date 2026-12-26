//! Bodyweight ISFitnessAction. Client animation/state reports cannot grant
//! repetitions. A repetition requires an accepted action and a server period.
use super::*;
use survival::Exercise;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    tx: u8,
    exercise: Exercise,
    minutes: u8,
}
fn byte(b: &mut &[u8]) -> Option<u8> {
    let (&v, rest) = b.split_first()?;
    *b = rest;
    Some(v)
}
fn param(b: &mut &[u8], name: &[u8], kind: u8) -> Option<()> {
    (byte(b)? == 1 && stock::text(b, 32)? == name && byte(b)? == kind).then_some(())
}
fn double(b: &mut &[u8]) -> Option<f64> {
    let (v, tail) = b.split_at_checked(8)?;
    *b = tail;
    Some(f64::from_be_bytes(v.try_into().ok()?))
}
fn request(tx: u8, online: i16, mut b: &[u8]) -> Option<Request> {
    if tx == 0 || b.len() > 4096 {
        return None;
    }
    stock::text(&mut b, 128)?;
    if stock::int(&mut b)? != 5 {
        return None;
    }
    param(&mut b, b"character", 8)?;
    b = b.strip_prefix(&online.to_be_bytes())?.strip_prefix(&[0])?;
    param(&mut b, b"exercise", 1)?;
    let exercise = Exercise::parse(stock::text(&mut b, 32)?)?;
    param(&mut b, b"timeToExe", 2)?;
    let duration = double(&mut b)?;
    if !(10.0..=60.).contains(&duration) || duration % 10. != 0. {
        return None;
    }
    param(&mut b, b"exeData", 3)?;
    // Unlike the outer PZNet table this is KahluaTableImpl.save. Validate
    // definition identity and use the server's own gains and duration.
    let count = stock::int(&mut b)?;
    if !(3..=5).contains(&count) {
        return None;
    }
    let mut seen = 0;
    for _ in 0..count {
        if byte(&mut b)? != 0 {
            return None;
        }
        let key = match (stock::text(&mut b, 24)?, byte(&mut b)?) {
            (b"type", 0) if stock::text(&mut b, 32)? == exercise.key().as_bytes() => 1,
            (b"stiffness", 0) if stock::text(&mut b, 32)? == exercise.parts().as_bytes() => 2,
            (b"xpMod", 1) if double(&mut b)? == exercise.scale() => 4,
            (b"name", 0) => {
                stock::text(&mut b, 512)?;
                8
            }
            (b"tooltip", 0) => {
                stock::text(&mut b, 2048)?;
                16
            }
            _ => return None,
        };
        if seen & key != 0 {
            return None;
        }
        seen |= key;
    }
    param(&mut b, b"exeDataType", 1)?;
    if seen & 7 != 7 || stock::text(&mut b, 32)? != exercise.key().as_bytes() || !b.is_empty() {
        return None;
    }
    Some(Request {
        tx,
        exercise,
        minutes: duration as u8,
    })
}
fn reply(tx: u8, online: i16, state: u8, duration: u64) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::NetTimedAction.start_packet();
    f.extend([tx, state]);
    f.extend(online.to_be_bytes());
    if state == ACCEPT {
        f.extend(duration.to_be_bytes());
    }
    f
}
#[derive(Clone, Copy)]
struct Work {
    req: Request,
    admission: Admission,
    tile: Tile,
    duration: u64,
    expiry: u64,
    next: Option<u64>,
    entered: bool,
}
#[derive(Clone, Copy)]
struct Visible {
    tx: u8,
    exercise: Exercise,
    position: Position,
}
#[derive(Default)]
pub(in crate::server) struct Workout {
    pending: Option<Work>,
    history: VecDeque<(Request, bool)>,
    bucket: Option<i64>,
    shown: Option<Visible>,
}
impl Workout {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.req.tx as i8,action.duration))
    }
}
impl Workout {
    pub(in crate::server) fn current_exercise(&self) -> Option<Exercise> {
        let work = self.pending?;
        work.next?;
        Some(work.req.exercise)
    }
    pub(in crate::server) fn exercise_effort(&self) -> Option<survival::Exertion> {
        let work = self.pending?;
        Some(survival::Exertion::exercise(work.expiry, work.duration, self.effort()?))
    }
    pub(in crate::server) fn queued(&mut self, frame: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.next.is_none()
            && frame.starts_with(&[134, 0, 122, work.req.tx, ACCEPT])
        {
            work.next = Some(ms.saturating_add(work.req.exercise.period()));
            work.expiry = ms.saturating_add(work.duration);
        }
    }
    pub(in crate::server) fn effort(&self) -> Option<f32> {
        let work = self.pending?;
        work.next?;
        Some(if work.req.exercise == Exercise::Burpees {
            survival::met::HEAVY_FITNESS
        } else {
            survival::met::FITNESS
        })
    }
}
impl Peer {
    fn retire_workout(&mut self, notify: bool, done: bool) {
        let Some(work) = self.workout.pending.take() else {
            return;
        };
        self.out
            .retain(|f| !f.starts_with(&[134, 0, 122, work.req.tx, ACCEPT]));
        if self.workout.history.len() == 32 {
            self.workout.history.pop_front();
        }
        self.workout.history.push_back((work.req, done));
        if notify && let Some(id) = self.active() {
            self.notify(reply(
                work.req.tx,
                id.online(),
                if done { DONE } else { REJECTED },
                0,
            ));
        }
    }
    pub(in crate::server) fn cancel_workout(&mut self, notify: bool) {
        self.retire_workout(notify, false);
    }
}
impl Host<'_> {
    pub(in crate::server) fn exercise_state(&mut self, i: usize, b: &[u8]) -> bool {
        let Some((id, pos, _)) = self.world.viewer(&self.live[i]) else {
            return false;
        };
        let Some((ex, stage)) = climb::fitness_stage(b, id.online(), pos) else {
            return false;
        };
        if let Some(work) = &mut self.live[i].workout.pending
            && work.req.exercise == ex
        {
            match stage {
                // Enter only counts on the exercise tile itself.
                0 if work.tile == pos.tile() => work.entered = true,
                // Exit ends the workout wherever the client now stands:
                // a movement correction may not have committed yet, so
                // gating on the authoritative tile here left the workout
                // running after the player had visibly walked away.
                // `advance_workouts` still retires it if the authoritative
                // tile moved without an Exit report.
                2 if work.entered => self.live[i].cancel_workout(false),
                // Execute is a local animation observation and may arrive
                // before the timer due time or after a repeated packet.
                _ => (),
            }
        }
        true
    }
    pub(in crate::server) fn active_exercise_image(
        &self,
        who: Identity,
        pos: Position,
    ) -> Option<Vec<u8>> {
        let peer = self
            .live
            .iter()
            .find(|p| p.active().is_some_and(|v| v.owner == who.owner))?;
        let active = peer.workout.pending?;
        if !active.entered || active.next.is_none() || active.tile != pos.tile() {
            return None;
        }
        let (speed, struggle) = self.survival.exercise_speed(who.owner)?;
        Some(climb::fitness_image(
            who.online(),
            pos,
            active.req.exercise,
            speed,
            struggle,
            true,
        ))
    }
    pub(in crate::server) fn show_workout(&mut self, i: usize) {
        let Some((id, pos, _)) = self.world.viewer(&self.live[i]) else {
            return;
        };
        let workout = &mut self.live[i].workout;
        let current = workout
            .pending
            .filter(|w| w.entered && w.next.is_some() && w.tile == pos.tile());
        let previous = workout.shown;
        if previous.map(|w| w.tx) == current.map(|w| w.req.tx) {
            return;
        }
        workout.shown = current.map(|w| Visible {
            tx: w.req.tx,
            exercise: w.req.exercise,
            position: pos,
        });
        let ending = previous.map(|w| {
            (
                w.position,
                climb::fitness_image(id.online(), w.position, w.exercise, 1., false, false),
            )
        });
        let start = self.active_exercise_image(id, pos);
        for (index, p) in self.live.iter_mut().enumerate() {
            if i == index {
                continue;
            }
            let Some((_, center, width)) = self.world.viewer(p) else {
                continue;
            };
            if let Some((old, frame)) = &ending
                && center.relevant(*old, width)
            {
                p.notify(frame.clone());
            }
            if let Some(frame) = &start
                && center.relevant(pos, width)
            {
                p.notify(frame.clone());
            }
        }
    }
    fn exercise_binding(&self, i: usize, minutes: u8) -> Option<(Admission, Tile, u64, u64)> {
        let p = &self.live[i];
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let (_, pos, _) = self.world.viewer(p)?;
        let tile = pos.tile();
        if p.overflow
            || pos.z.fract() != 0.
            || p.transactions.busy()
            || p.climb.is_some()
            || self.trade.active_for(p.link)
            || self.fleet.occupied(p.link).is_some()
            || !p
                .downloads
                .received_chunk((tile.0.div_euclid(8), tile.1.div_euclid(8)))
        {
            return None;
        }
        let (declared, duration) = self.exercise_time(i, minutes)?;
        Some((admission, tile, declared, duration))
    }
    pub(in crate::server) fn workout_request(
        &mut self,
        i: usize,
        frame: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(id) = self.live[i].active() else {
            return Ok(false);
        };
        if let [134, 0, 121 | 122, tx, 0, 0, 0] = frame
            && self.live[i]
                .workout
                .pending
                .is_some_and(|work| work.req.tx == *tx)
        {
            self.live[i].cancel_workout(false);
            return Ok(true);
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = frame else {
            return Ok(false);
        };
        let mut b = tail;
        if stock::text(&mut b, 64) != Some(b"ISFitnessAction".as_slice()) {
            return Ok(false);
        }
        let peer = &mut self.live[i];
        let Some(req) = request(*tx, id.online(), b) else {
            peer.notify(reply(*tx, id.online(), REJECTED, 0));
            return Ok(true);
        };
        if let Some((old, done)) = peer.workout.history.iter().find(|(old, _)| old.tx == *tx) {
            let code = if *done && *old == req { DONE } else { REJECTED };
            peer.notify(reply(*tx, id.online(), code, 0));
            return Ok(true);
        }
        if let Some(work) = peer.workout.pending
            && work.req.tx == req.tx
        {
            if work.req != req {
                peer.cancel_workout(true);
            }
            return Ok(true);
        }
        if peer.out.len() > 64 || self.exercise_binding(i, req.minutes).is_none() {
            self.live[i].notify(reply(req.tx, id.online(), REJECTED, 0));
            return Ok(true);
        }
        self.interrupt_meal(i, ms, true)?;
        let Some((admission, tile, declared, duration)) = self.exercise_binding(i, req.minutes)
        else {
            self.live[i].notify(reply(req.tx, id.online(), REJECTED, 0));
            return Ok(true);
        };
        let peer = &mut self.live[i];
        peer.cancel_workout(true);
        peer.cancel_transfer(true);
        peer.cancel_action(true);
        peer.cancel_reading(true);
        peer.cancel_consolidation(true);
        peer.cancel_handcraft(true);
        peer.cancel_treatment(true);
        peer.cancel_clothing();
        peer.workout.pending = Some(Work {
            req,
            admission,
            tile,
            duration,
            expiry: ms.saturating_add(MAX_WAIT),
            next: None,
            entered: false,
        });
        peer.notify(reply(req.tx, id.online(), ACCEPT, declared));
        Ok(true)
    }
    pub(in crate::server) fn advance_workouts(&mut self, ms: u64) -> io::Result<()> {
        let now = self.world.clock.calendar_ms();
        let bucket = now.div_euclid(600_000);
        for i in 0..self.live.len() {
            let p = &mut self.live[i];
            if p.active().is_none() || p.overflow {
                continue;
            }
            let prior = *p.workout.bucket.get_or_insert(bucket);
            let work = p.workout.pending;
            if bucket > prior {
                // Bound catch-up work without charging time spent offline.
                // Complete the previous calendar intervals before accepting
                // another repetition in this interval.
                let through = bucket.min(prior.saturating_add(144));
                if p.out.len() + 4 > MAX_NOTIFICATIONS
                    || !self.train(i, None, prior, through * 600_000)?
                {
                    continue;
                }
                self.live[i].workout.bucket = Some(through);
                if through < bucket {
                    continue;
                }
            }
            let Some(mut work) = work else { continue };
            if !self
                .exercise_binding(i, work.req.minutes)
                .is_some_and(|(admission, tile, _, _)| {
                    admission == work.admission && tile == work.tile
                })
            {
                self.live[i].cancel_workout(true);
                continue;
            }
            let Some(due) = work.next else {
                if ms >= work.expiry {
                    self.live[i].cancel_workout(true);
                }
                continue;
            };
            if ms >= due && due <= work.expiry && ms <= work.expiry.saturating_add(MAX_WAIT) {
                if self.live[i].out.len() + 5 > MAX_NOTIFICATIONS
                    || !self.train(i, Some(work.req.exercise), bucket, now)?
                {
                    self.live[i].cancel_workout(true);
                    continue;
                }
                // A stalled transport must not produce a burst of XP.
                work.next = Some(ms.saturating_add(work.req.exercise.period()));
                self.live[i].workout.pending = Some(work);
            }
            if ms >= work.expiry {
                self.live[i].retire_workout(true, true);
            }
        }
        for i in 0..self.live.len() {
            self.show_workout(i);
        }
        Ok(())
    }
}
