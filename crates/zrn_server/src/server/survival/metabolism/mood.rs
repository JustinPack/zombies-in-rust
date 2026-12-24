//! Idle-square time is transient. Boredom, idleness, nicotine withdrawal
//! and unhappiness use their own existing CharacterStat slots.
use super::*;

// Moving and panic can prevent idleness without counting as busy.
// Both the bounded simulation steps and script views use this distinction.
fn idle(s: &[f32; STATS], moving: bool, seated: bool, busy: bool) -> bool {
    !moving && !busy && !(seated && s[ENDURANCE] <= 0.75) && s[PANIC] <= 30.
}
fn busy(asleep: bool, reading: bool, acting: bool, combat: bool) -> bool {
    asleep || reading || acting || combat
}
impl Simulation {
    pub(in crate::server) fn current_activity(
        &self,
        owner: OwnerId,
        peer: &Peer,
    ) -> Option<[bool; 3]> {
        let life = self.lives.get(&owner)?;
        if peer.link != life.link || peer.active()?.owner != owner {
            return None;
        }
        let reading = peer.reading.in_progress();
        let combat = life.strike.is_some() || life.sight.in_combat();
        let busy = busy(life.pose.asleep(), reading, peer.timed_work(), combat);
        let moving = life.observed_gait().is_some()
            || peer.climb.is_some_and(|climb| life.last < climb.exertion_span().1);
        let idle = idle(&life.vitals.stats, moving, life.pose == Pose::Ground, busy);
        Some([reading, idle, busy])
    }
}
fn moodle(level: u8) -> f32 {
    if level > 1 { f32::from(level) } else { 0. }
}
impl Simulation {
    pub(in crate::server) fn panic_gain(
        base: f32, count: f32, effect: f32, delta: f32, afraid: bool, brave: bool,
    ) -> f32 {
        let mut scale = if effect > 0. {
            (1. - delta).clamp(0., 1.)
        } else {
            1.
        };
        if afraid {
            scale *= 2.;
        }
        if brave {
            scale *= 0.3;
        }
        base * count * scale
    }

    pub(in crate::server) fn panic_decay(base: f32, ticks: f32, hours: f64, asleep: bool) -> f32 {
        let months = (hours as i32 / 24 / 30).min(5) as f32;
        (base * ticks + base * months * ticks) * if asleep { 2. } else { 1. }
    }
}
impl Vitals {
    fn alarm(&self, effort: Effort, traits: &Progress) -> f32 {
        let seen = if effort.vehicle {
            effort.threat.new / 2
        } else {
            effort.threat.new
        };
        Simulation::panic_gain(
            self.recovery.sight_panic, f32::from(seen), self.medication[2], self.medication[3],
            traits.has_trait("cowardly"), traits.has_trait("brave"),
        )
    }
    fn fears(&self, effort: Effort, traits: &Progress) -> f32 {
        let mut rate = 0.;
        if effort.indoors == Some(false) && traits.has_trait("agoraphobic") {
            rate += 0.5;
        }
        let size = if effort.vehicle {
            Some(60)
        } else {
            effort.threat.room
        };
        if let Some(n @ 1..=69) = size
            && traits.has_trait("claustrophobic")
        {
            rate += 0.6 * (1. - f32::from(n) / 70.);
        }
        if effort.threat.bleeding > 0 {
            let fear = if traits.has_trait("hemophobic") {
                0.4
            } else {
                0.2
            };
            rate += fear * (1. - self.overall() / 100.) * f32::from(effort.threat.bleeding);
        }
        rate
    }
    pub(super) fn panic_state(&mut self, effort: Effort, ticks: f32, traits: &Progress) {
        if traits.has_trait("desensitized") {
            self.stats[PANIC] = 0.;
            return;
        }
        let mut value = (self.stats[PANIC] + self.fears(effort, traits) * ticks).min(100.);
        if effort.threat.new > 0 {
            value += self.alarm(effort, traits);
        } else {
            value -= Simulation::panic_decay(self.recovery.panic_recovery, ticks, self.hours, effort.asleep);
        }
        self.stats[PANIC] = value.clamp(0., 100.);
    }
    fn square_time(&mut self, moved: bool, seconds: f32) {
        if moved {
            self.idle_square = 0.;
        } else {
            self.idle_square = (self.idle_square + seconds).min(3600.);
        }
    }
    pub(super) fn mood(&mut self, effort: Effort, m: f32, seconds: f32, traits: &Progress) {
        self.update_discomfort(effort, m, seconds);
        let moving = effort.gait.is_some();
        if effort.asleep {
            self.square_time(moving, seconds);
            return;
        }
        let s = &mut self.stats;
        let busy = busy(effort.asleep, effort.reading, effort.acting, effort.combat);
        let idle = idle(s, moving || effort.action.climbing, effort.seated, busy);
        let long_stay = !moving && self.idle_square >= 1800.;
        let change = if effort.indoors == Some(true) || long_stay {
            let gain = 0.001 * s[IDLENESS] * if idle { 1. } else { 0.1 };
            let relief = if busy && s[IDLENESS] < 0.1 {
                0.0385 * 0.5
            } else {
                0.
            };
            gain - relief
        } else if effort.indoors.is_none() {
            0.
        } else if effort.vehicle {
            // Supported seats are parked. Only use the stopped-vehicle rate.
            if effort.reading { 0.0002 } else { 0.001 }
        } else {
            -0.0385 * 0.1
        };
        s[BOREDOM] = (s[BOREDOM] + change * m).clamp(0., 100.);
        if s[INTOXICATION] > 20. {
            s[BOREDOM] = (s[BOREDOM] - 0.0385 * 2. * m).max(0.);
        }
        if s[PANIC] > 5. {
            s[BOREDOM] = 0.;
        }
        if !effort.reading {
            let bored = moodle(moodles::bored_level(s[BOREDOM]));
            let stress = moodle(moodles::distress_level((s[STRESS] + s[WITHDRAWAL]).min(1.)));
            s[UNHAPPINESS] = (s[UNHAPPINESS] + 0.0005 * (bored + 0.5 * stress) * m).min(100.);
        }
        if traits.has_trait("smoker") {
            self.smoke = (self.smoke + m * 0.0001).min(10.);
            if self.smoke > 1. {
                let rate = (self.smoke / 10.).floor() + 1.;
                s[WITHDRAWAL] = (s[WITHDRAWAL] + 0.00005 / 8. * rate * m).min(0.51);
            }
        }
        // Stock updates this timer in the awake stat path and again in
        // the general character update. Sleeping takes only the latter.
        self.square_time(moving, seconds);
        let value = &mut self.stats[IDLENESS];
        if effort.combat {
            *value = 0.;
        } else if idle {
            let mut rate = if self.idle_square >= 1800. {
                0.0005
            } else {
                0.
            };
            if effort.indoors == Some(true) {
                rate += 0.0005 / 3.;
            }
            *value = (*value + rate * seconds).min(1.);
        } else if !effort.seated {
            *value = (*value - 0.006 * seconds).max(0.);
        }
        self.square_time(moving, seconds);
    }
}
