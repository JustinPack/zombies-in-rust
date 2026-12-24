//! Native population contacts and the two distinct v251 zombie status
//! fields. Neither an examination update nor a player packet can set them.
use super::*;
use metabolism::FEVER;
use ring::rand::{SecureRandom, SystemRandom};

pub(super) const BLEED_WEIGHT: [f32; PARTS] = [
    0.2, 0.2, 0.3, 0.3, 0.4, 0.4, 0.5, 0.9, 1., 1.5, 0.5, 0.4, 0.4, 0.3, 0.3, 0.2, 0.2,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Thump,
    Scratch,
    Cut,
    Bite,
}

#[derive(Clone, Copy)]
pub(in crate::server::survival) struct Strike {
    part: usize,
    kind: Kind,
    damage: f32,
    duration: f32,
    bleeding: f32,
    infected: bool,
    fever: bool,
}

impl Strike {
    pub(in crate::server::survival) fn contact(
        count: u8,
        progress: &progression::Progress,
        rules: Rules,
    ) -> io::Result<Self> {
        // Roll once per admitted contact. Retries of the same saved character
        // checkpoint reuse this value, including the selected body part.
        let mut bytes = [0; 48];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| io::Error::other("population contact random source"))?;
        let roll = |slot: usize, limit: u32| {
            let n = u32::from_be_bytes(bytes[4 * slot..4 * slot + 4].try_into().unwrap());
            ((u64::from(n) * u64::from(limit)) >> 32) as i32
        };
        // Native population currently represents standing contacts only.
        let span = if roll(0, 10) == 0 { 11 } else { 10 };
        let mut part = roll(1, span) as usize;
        if matches!(part, 8 | 9) && roll(2, 100) > 70 {
            part = roll(3, 8) as usize;
        }
        let crowd = i32::from(count.saturating_sub(1));
        let mut avoid = 15 - 10 * crowd;
        if progress.has_trait("thickskinned") {
            avoid = (f64::from(avoid) * 1.3) as i32;
        }
        if progress.has_trait("thinskinned") {
            avoid = (f64::from(avoid) / 1.3) as i32;
        }
        let kind = if roll(4, 100) <= avoid {
            Kind::Thump
        } else if roll(5, 100) > 85 - 30 * crowd {
            Kind::Bite
        } else if roll(6, 100) > 65 - 15 * crowd {
            Kind::Cut
        } else {
            Kind::Scratch
        };
        let fast = progress.has_trait("fasthealer");
        let slow = progress.has_trait("slowhealer");
        let (low, range) = match kind {
            Kind::Thump => (0., 0),
            Kind::Scratch if fast => (4., 6000),
            Kind::Scratch if slow => (15., 10000),
            Kind::Scratch => (7., 8000),
            Kind::Cut if fast => (5., 5000),
            Kind::Cut if slow => (20., 10000),
            Kind::Cut => (10., 10000),
            Kind::Bite if fast => (30., 20000),
            Kind::Bite if slow => (80., 70000),
            Kind::Bite => (50., 30000),
        };
        let mut duration = low + roll(7, range) as f32 / 1000.;
        if kind != Kind::Bite {
            duration *= rules.severity;
        }
        let bleeding = match kind {
            Kind::Thump | Kind::Scratch => 0.,
            Kind::Cut => duration * (0.7 + roll(8, 300) as f32 / 1000.),
            Kind::Bite => 7.5 + roll(8, 7500) as f32 / 1000.,
        } * rules.severity
            * BLEED_WEIGHT[part];
        let transmitted = match kind {
            Kind::Thump => false,
            Kind::Bite => rules.transmission != 4,
            Kind::Cut | Kind::Scratch => {
                matches!(rules.transmission, 1 | 3)
                    && roll(9, 100) < if kind == Kind::Cut { 25 } else { 7 }
            }
        };
        Ok(Self {
            part,
            kind,
            damage: roll(10, 1000) as f32 / 1000. * (10 + roll(11, 10)) as f32,
            duration,
            bleeding,
            infected: transmitted && rules.mortality != 7,
            fever: transmitted && rules.mortality == 7,
        })
    }
    pub(super) fn bit(self, index: usize) -> bool {
        self.kind == Kind::Bite && self.part == index
    }
    pub(super) fn pain(self, rates: &recovery::Settings) -> f32 {
        let pain = match self.kind {
            Kind::Thump => rates.thump_pain,
            Kind::Scratch | Kind::Cut => rates.scratch_pain,
            Kind::Bite => rates.bite_pain,
        };
        pain * treatment::PAIN_WEIGHT[self.part]
    }
    pub(in crate::server::survival) fn apply(
        self,
        layout: &Layout,
        body: &mut [u8],
        next: &mut Vitals,
    ) {
        let (flag, timer) = match self.kind {
            Kind::Thump => return,
            Kind::Scratch => (7, 13),
            Kind::Cut => (39, 40),
            Kind::Bite => (3, 14),
        };
        let p = &layout.parts[self.part];
        let at = |tag| p.offset(tag).unwrap();
        next.health[self.part] = (next.health[self.part] - self.damage).max(0.);
        let exposed = !p.enabled(body, 2);
        // An attached dressing has a physical receipt. Let the removal
        // transaction retire that receipt, retaining the covered timers.
        if !exposed {
            put(body, at(12), 0.);
            body[at(25)] = 1;
        }
        body[at(flag)] = u8::from(exposed);
        put(body, at(timer), self.duration);
        if self.kind == Kind::Cut {
            put(body, p.cut_copy, self.duration);
        }
        if self.bleeding > 0. {
            let duration = p.value(body, 18).max(self.bleeding);
            put(body, at(18), duration);
            body[at(4)] = u8::from(exposed);
        }
        if self.infected {
            body[at(10)] = 1;
        }
        if self.fever && !p.enabled(body, 10) {
            body[at(11)] = 1;
        }
    }
}

impl Layout {
    fn mortality_duration(&self, rules: Rules) -> io::Result<f32> {
        let (start, span) = match rules.mortality {
            1 => return Ok(0.),
            2 => (0., 30. / 3600.),
            3 => (0.5 / 60., 0.5 / 60.),
            4 => (3., 9.),
            5 => (48., 24.),
            6 => (168., 168.),
            7 => return Ok(-1.),
            _ => return Err(invalid()),
        };
        let mut bytes = [0; 4];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| io::Error::other("mortality timer random source"))?;
        let scale = if self.progress.has_trait("pronetoillness") {
            0.75
        } else if self.progress.has_trait("resilient") {
            1.25
        } else {
            1.
        };
        let draw = f64::from(u32::from_be_bytes(bytes)) / 4294967296.;
        Ok(((start + span * draw) * scale) as f32)
    }
    pub(in crate::server::survival) fn disease(
        &self,
        body: &mut [u8],
        next: &mut Vitals,
        elapsed: u64,
        rules: Rules,
    ) -> io::Result<bool> {
        let flagged = self.parts.iter().any(|part| part.enabled(body, 11));
        let infected = self.infected(body);
        let recovering = self.main + 13;
        if next.overall() <= 0. || !flagged && !infected && body[recovering] == 0 {
            return Ok(false);
        }
        if infected && rules.mortality != 7 {
            let now = next.hours as f32;
            let previous = number(body, self.main + 26);
            let start = if previous < 0. {
                now
            } else {
                previous.min(now)
            };
            let mut duration = number(body, self.main + 30);
            if previous < 0. || duration < 0. || rules.mortality == 1 {
                duration = self.mortality_duration(rules)?;
            }
            put(body, self.main + 26, start);
            put(body, self.main + 30, duration);
            let fraction = if duration == 0. {
                1.
            } else {
                ((now - start) / duration).clamp(0., 1.)
            };
            next.stats[INFECTION] = 100. * fraction;
            let ceiling = (1. - fraction.powi(4)) * 100.;
            if fraction >= 1. {
                next.reduce(110.);
            } else if ceiling <= 99. {
                next.reduce(next.overall() - ceiling);
            }
            next.stats[FEVER] = 0.;
        } else {
            // Nonfatal fever uses multiplier time and not hours survived.
            let mut increment = elapsed as f32 * 0.048 * next.recovery.infection_growth;
            if body[recovering] == 0 && next.reduce_infection == 0. {
                let rise = (100. - next.stats[FEVER]).min(increment);
                next.stats[FEVER] += rise;
                increment -= rise;
                if next.stats[FEVER] >= 100. {
                    body[recovering] = 1;
                }
            }
            if body[recovering] != 0 {
                next.stats[FEVER] = (next.stats[FEVER] - 2. * increment).max(0.);
            }
        }
        if next.stats[FEVER] <= 0. && (elapsed > 0 || infected) {
            self.clear_fever(body);
        }
        Ok(true)
    }

    fn clear_fever(&self, body: &mut [u8]) {
        body[self.main + 13] = 0;
        for p in &self.parts {
            body[p.offset(11).unwrap()] = 0;
        }
    }

    // Wounds consume their share before the character-wide
    // fever pass. This has no effect on mortality or infection.
    pub(super) fn reduce_fever(&self, body: &mut [u8], next: &mut Vitals, elapsed: u64) -> bool {
        if elapsed == 0 || next.reduce_infection <= 0. || next.overall() <= 0. {
            return false;
        }
        let amount = next.recovery.infection_growth * (elapsed as f32 * 0.048);
        next.reduce_infection = (next.reduce_infection - amount).max(0.);
        next.stats[FEVER] = (next.stats[FEVER] - amount).max(0.);
        if next.stats[FEVER] == 0. {
            self.clear_fever(body);
        }
        true
    }
}
