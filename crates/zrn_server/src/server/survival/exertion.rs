//! Accepted action intervals use the server's queued time and quoted end.
//! Keep short actions between survival checkpoints, without recharging a
//! finished interval on a save, a retry, or a second transfer in a batch.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Action {
    pub(super) heat: f32,
    pub(super) calories: f32,
    pub(super) reading: bool,
    pub(super) climbing: bool,
    pub(super) handcraft: Option<&'static str>,
}
impl Default for Action {
    fn default() -> Self {
        Self {
            heat: met::DEFAULT,
            calories: 1.,
            reading: false,
            climbing: false,
            handcraft: None,
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::server) struct Exertion {
    start: u64,
    end: u64,
    action: Action,
}
impl Exertion {
    pub(in crate::server) fn labor(end: u64, duration: u64, heat: f32) -> Self {
        Self {
            start: end.saturating_sub(duration),
            end,
            action: Action {
                heat,
                ..Action::default()
            },
        }
    }
    pub(in crate::server) fn handcraft(end: u64, duration: u64, heat: f32, action: &'static str) -> Self {
        let mut work = Self::labor(end, duration, heat);
        work.action.handcraft = Some(action);
        work
    }
    pub(in crate::server) fn exercise(end: u64, duration: u64, heat: f32) -> Self {
        let mut interval = Self::labor(end, duration, heat);
        interval.action.calories = 3.;
        interval
    }
    // Authoritative melee swing: a short bounded interval derived from
    // committed weapon condition, never from client-reported animation.
    pub(super) fn combat(end: u64, condition: u8) -> Self {
        Self {
            start: end.saturating_sub(120),
            end,
            action: Action {
                heat: if condition <= 2 { 1.2 } else { 0.7 },
                calories: 1.5,
                ..Action::default()
            },
        }
    }
    pub(in crate::server) fn literature(start: u64, duration: u64, calories: f32) -> Self {
        Self {
            start,
            end: start.saturating_add(duration),
            action: Action {
                reading: true,
                calories,
                ..Action::default()
            },
        }
    }
}

#[derive(Default)]
pub(super) struct Schedule {
    observed: u64,
    intervals: Vec<Exertion>,
}
impl Schedule {
    fn capture(&mut self, peer: &Peer, last: u64, now: u64) {
        let from = self.observed.max(last);
        if now <= from {
            return;
        }
        self.observed = now;
        let mut active = Vec::new();
        let mut add = |mut work: Exertion| {
            work.start = work.start.max(from);
            work.end = work.end.min(now);
            if work.start < work.end {
                active.push(work);
            }
        };
        if let Some(climb) = peer.climb {
            let (start, end, boosted) = climb.exertion_span();
            add(Exertion {
                start,
                end,
                action: Action {
                    calories: if boosted { 8. } else { 1. },
                    climbing: true,
                    ..Action::default()
                },
            });
        }
        if let Some(task) = peer.workout.exercise_effort() {
            add(task);
        }
        if peer.reading.in_progress()
            && let Some(task) = peer.reading.read_effort()
        {
            add(task);
        }
        if let Some(task) = peer.treatment.care_effort() {
            add(task);
        }
        if let Some(task) = peer.wardrobe.wring_effort() {
            add(task);
        }
        if let Some(task) = peer.consolidation.pour_effort() {
            add(task);
        }
        if let Some(task) = peer.handcraft.handcraft_effort() {
            add(task);
        }
        peer.transactions.transfer_effort().for_each(add);
        // A transfer batch can have concurrent entries. Count the union.
        // For an overlapping distinct action retain the first queued work.
        active.sort_by_key(|entry| entry.start);
        for mut next in active {
            if let Some(prior) = self.intervals.last_mut() {
                next.start = next.start.max(prior.end);
                if next.start >= next.end {
                    continue;
                }
                if prior.end == next.start && prior.action == next.action {
                    prior.end = next.end;
                    continue;
                }
            }
            // Normally drained once each second. Bound memory during an
            // extended failed checkpoint without manufacturing extra work.
            if self.intervals.len() < 128 {
                self.intervals.push(next);
            }
        }
    }
    pub(super) fn clear(&mut self) {
        self.intervals.clear();
    }
    pub(super) fn record(&mut self, work: Exertion) {
        if work.start < work.end && self.intervals.len() < 128 {
            self.intervals.push(work);
        }
    }
    pub(super) fn cursor(&self, start: u64) -> Cursor<'_> {
        Cursor {
            start,
            pending: &self.intervals,
        }
    }
}

pub(super) struct Cursor<'a> {
    start: u64,
    pending: &'a [Exertion],
}
impl Cursor<'_> {
    pub(super) fn sample(&mut self, elapsed: u64, limit: u64) -> (Action, u64) {
        let now = self.start.saturating_add(elapsed);
        while let Some((entry, remaining)) = self.pending.split_first() {
            if entry.start > now {
                return (Action::default(), limit.min(entry.start - now));
            }
            if entry.end > now {
                return (entry.action, limit.min(entry.end - now));
            }
            self.pending = remaining;
        }
        (Action::default(), limit)
    }
}

impl Simulation {
    pub(super) fn record_exertion(&mut self, owner: OwnerId, p: &Peer, now: u64) -> io::Result<()> {
        let life = self
            .lives
            .get_mut(&owner)
            .filter(|v| v.link == p.link)
            .ok_or_else(invalid)?;
        if !life.pose.asleep() {
            life.work.capture(p, life.last, now);
        }
        Ok(())
    }
}
