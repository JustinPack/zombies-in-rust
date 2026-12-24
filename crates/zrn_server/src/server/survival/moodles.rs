//! Stock severity thresholds applied to admitted values. These levels are
//! derived from their sources and never accepted from a player packet.
use super::*;

pub(super) const FED_HEALING: f32 = 0.015;
pub(super) const FED_PERIOD: u16 = 1600;

pub(super) fn above(value: f32, bounds: [f32; 4]) -> u8 {
    bounds.into_iter().filter(|&limit| value > limit).count() as u8
}
pub(super) fn bored_level(value: f32) -> u8 {
    above(value, [25., 50., 75., 90.])
}
pub(super) fn distress_level(value: f32) -> u8 {
    above(value, [0.25, 0.5, 0.75, 0.9])
}
pub(super) fn heat_level(value: f32) -> u8 {
    above(value, [37.5, 39., 40., 41.])
}
pub(super) fn wet_level(value: f32) -> u8 {
    above(value, [15., 40., 70., 90.])
}
pub(super) fn discomfort_level(value: f32) -> u8 {
    [20., 40., 60., 80.].into_iter().filter(|&n| value >= n).count() as u8
}
pub(super) fn load_level(ratio: f32) -> u8 {
    // The first threshold alone is strict. A full pack is still unpenalized.
    u8::from(ratio > 1.)
        + u8::from(ratio >= 1.25)
        + u8::from(ratio >= 1.5)
        + u8::from(ratio >= 1.75)
}
fn wind_level(chill: f32) -> u8 {
    // The low branch uses the high threshold and is immediately superseded.
    if chill > 20. {
        4
    } else if chill > 15. {
        3
    } else if chill > 10. {
        2
    } else {
        0
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Sample {
    pub(super) last_endurance: Option<f32>,
    pub(super) sprint: f32,
    pub(super) moving_for: f32,
    pub(super) blocked: bool,
    blocked_ms: u64,
    pain_ms: u64,
    pain: f32,
    wind: f32,
}
impl Sample {
    pub(super) fn advance(&mut self, elapsed: u64, pain: f32, air: Option<&thermal::Air>) {
        // The notification counts 300 dedicated updates. Clearing
        // the flag pauses the countdown, expiration resets it.
        if self.blocked {
            self.blocked_ms = self.blocked_ms.saturating_add(elapsed);
            if self.blocked_ms >= 30_000 {
                self.blocked_ms = 0;
                self.blocked = false;
            }
        }
        // Pain is resampled every 120 dedicated updates. Split action
        // checkpoints must neither reset nor advance this clock twice.
        self.pain_ms = self.pain_ms.saturating_add(elapsed);
        if self.pain_ms >= 12_000 {
            self.pain = pain;
            self.pain_ms %= 12_000;
        }
        self.wind = air.map_or(0., |sample| sample.wind_chill());
    }
}
impl Vitals {
    pub(super) fn hunger_level(&self) -> u8 {
        above(self.stats[7], [0.15, 0.25, 0.45, 0.7])
    }
    pub(super) fn thirst_level(&self) -> u8 {
        above(self.stats[THIRST], [0.12, 0.25, 0.7, 0.84])
    }
    pub(super) fn fed_level(&self) -> u8 {
        let n = self.recovery.fed_period as f32;
        above(self.fed, [0., n, 2. * n, 3. * n])
    }
    fn injury_level(&self) -> u8 {
        above(100. - self.overall(), [20., 40., 60., 75.])
    }
    pub(super) fn drunk_level(&self) -> u8 {
        above(self.stats[9], [10., 30., 50., 70.])
    }
    pub(super) fn unhappy_level(&self) -> u8 {
        above(self.stats[20], [20., 45., 60., 80.])
    }
    pub(super) fn strength_penalty(&self, bleeding: u8) -> i32 {
        Simulation::strength_loss(
            self.hunger_level(), self.thirst_level(), self.sick_level(), self.injury_level(), bleeding,
        )
    }
}
impl Simulation {
    pub(in crate::server) fn strength_loss(hunger: u8, thirst: u8, sick: u8, injury: u8, bleeding: u8) -> i32 {
        let cost = |level: u8, limit: u8| i32::from(level.saturating_sub(1).min(limit));
        cost(hunger, 2) + cost(thirst, 2) + cost(sick, 3) + cost(injury, 3) + cost(bleeding, 1)
    }
    pub(in crate::server) fn moodle_samples(&self, owner: OwnerId) -> Option<(f32, f32)> {
        let samples = self.lives.get(&owner)?.vitals.moodle_sample;
        Some((samples.pain, samples.wind))
    }
    pub(in crate::server) fn moodle_levels(
        &self,
        owner: OwnerId,
        body: &[u8],
        load: f32,
    ) -> Option<[u8; 26]> {
        let life = self.lives.get(&owner)?;
        let v = &life.vitals;
        let s = &v.stats;
        if v.overall() <= 0. {
            let mut levels = [0; 26];
            let zombie = Self::reanimation_infection(life.layout.fake_infected(body), s[INFECTION]);
            levels[if zombie { 18 } else { 17 }] = 4;
            return Some(levels);
        }
        let cold = if v.cold.active { v.cold.strength } else { 0. };
        let ratio = load / life.maximum as f32;
        let discomfort = discomfort_level(s[2]);
        let smell = [0., 0.001, 0.002]
            .into_iter()
            .filter(|&n| life.corpse_rate > n)
            .count() as u8;
        // Fixed registry order. The blocked-sprint flag is transient.
        Some([
            4 - above(s[3], [0.1, 0.25, 0.5, 0.75]),
            above(s[4], [0.6, 0.7, 0.8, 0.9]),
            v.hunger_level(),
            above(s[13], [6., 30., 65., 80.]),
            v.sick_level(),
            bored_level(s[1]),
            v.unhappy_level(),
            life.layout.bleeding_level(body),
            wet_level(s[21]),
            above(cold, [20., 40., 60., 75.]),
            above(s[0], [0.1, 0.25, 0.5, 0.75]),
            distress_level(s[17] + s[11]),
            v.thirst_level(),
            v.injury_level(),
            above(v.moodle_sample.pain, [10., 20., 50., 75.]),
            load_level(ratio),
            v.drunk_level(),
            0,
            0,
            heat_level(s[18]),
            exposure::hypothermia(s[18], s[9]),
            wind_level(v.moodle_sample.wind),
            u8::from(v.moodle_sample.blocked),
            discomfort,
            smell,
            v.fed_level(),
        ])
    }
}
