//! Update at inventory boundaries using the outermost container's environment.
//! World-age hours are relative to the scenario start, power cutoff includes
//! the sandbox's elapsed months.
use super::*;

#[derive(Clone, Copy)]
pub(in crate::server::inventory) struct Climate {
    pub freezer: bool,
    pub powered: bool,
    pub factor: f32,
}
impl Climate {
    pub(in crate::server::inventory) fn heat(self, clock: &clock::Clock) -> f32 {
        self.heat_at(clock, clock.food_time().1)
    }
    fn heat_at(self, clock: &clock::Clock, hour: f32) -> f32 {
        if self.powered {
            return 0.2;
        }
        let (shut, prior, _) = clock.food_climate();
        let elapsed = hour + (prior as f32 - shut as f32) * 24.;
        if shut >= 0 && (0.0..6.).contains(&elapsed) {
            0.2 + 0.8 * elapsed / 6.
        } else {
            1.
        }
    }
}
impl Food {
    // Normal-speed server updates accumulate a thirtieth-of-a-second scale.
    // Integrate the active interval without counting individual network polls.
    fn exchange_heat(&mut self, target: f32, hours: f32, day_minutes: f32) {
        let seconds = hours * day_minutes * 60. / 24.;
        let units = seconds * 0.8 * 60. / 1.6;
        if hours >= 1. / 3. {
            self.heat = target;
        } else if units >= 10. {
            if self.heat > target {
                self.heat = (self.heat - 0.001 * units).max(target.max(0.2));
            } else if self.heat < target {
                self.heat = (self.heat + target / 1000. * units).min(target.min(3.));
            }
        }
    }
    pub(super) fn set_progress(&mut self, progress: f32) {
        self.freezing_time = progress.clamp(0., 100.);
        // Partially thawing food remains frozen. Partially freezing food can
        // still be used, so the progress number alone is insufficient.
        if self.freezing_time == 100. {
            self.frozen = true;
        } else if self.freezing_time == 0. {
            self.frozen = false;
        }
    }

    pub(in crate::server::inventory) fn auto_cold(
        mut self,
        clock: &clock::Clock,
        unit: Climate,
    ) -> Self {
        let (_, now, speed) = clock.food_time();
        let (shut, prior, minutes) = clock.food_climate();
        let days = (f64::from(now) / 24. + f64::from(prior)) as f32;
        let mut elapsed = days;
        if shut >= 0 {
            let powered = days.min(shut as f32);
            if unit.freezer && self.freezable {
                // Automatic spawning uses the day-length-dependent thaw
                // conversion. Subsequent simulation uses fixed in-game hours.
                let thaw = 0.0095999995 * (1440. / minutes * 60. * 5.);
                let hours = (days - powered) * 24.;
                self.set_progress(100. - thaw * hours);
                elapsed = (days - powered - hours.min(100. / thaw) / 24.).max(0.);
            } else {
                elapsed = days - powered + powered * unit.factor;
            }
        }
        self.age = elapsed * speed;
        self.last = now;
        self.frozen_update = now;
        self.heat = unit.heat(clock);
        self
    }

    pub(in crate::server::inventory) fn advance(
        mut self,
        clock: &clock::Clock,
        unit: Option<Climate>,
        supply: &[(f32, Option<f32>)],
    ) -> Self {
        let (start, now, speed) = clock.food_time();
        if now > self.last {
            self.update_prepared();
        }
        self.afterheat(clock);
        let last = |hour: f32| if hour < 0. { start } else { hour.min(now) };
        let aged = last(self.last);
        let mut begin = last(self.frozen_update);
        let (shut, prior, day_minutes) = clock.food_climate();
        let cutoff = match unit {
            Some(c) if c.powered && clock.grid() => now,
            Some(_) if shut >= 0 && !clock.grid() => {
                ((shut as f32 - prior as f32) * 24.).clamp(0., now)
            }
            _ => 0.,
        };
        let factor = unit.map_or(1., |c| c.factor);
        // A long residence can span powered freezing, a period at 100%,
        // then unpowered thawing. Only unfrozen intervals contribute to age.
        let mut elapsed = 0.;
        let mut from = aged.min(begin);
        let first = supply.partition_point(|&(_, off)| off.is_some_and(|n| n <= from));
        let mut segment = |end: f32, powered: bool| {
            let end = end.min(now);
            if end <= from {
                return;
            }
            let weight = if powered { factor } else { 1. };
            let mut active = (end - aged.max(from)).max(0.);
            let target = unit.map_or(1., |c| Climate { powered, ..c }.heat_at(clock, end));
            self.exchange_heat(target, active, day_minutes);
            if self.freezable {
                let delta = (end - begin).max(0.);
                let freezing = powered && unit.is_some_and(|c| c.freezer);
                if freezing {
                    let finish = begin + (100. - self.freezing_time) / 100. * 4.;
                    if self.frozen {
                        active = 0.;
                    } else {
                        active -= (end - finish.max(aged)).max(0.);
                    }
                    self.set_progress(self.freezing_time + delta / 4. * 100.);
                } else {
                    let duration = if powered { 3. } else { 1.5 };
                    if self.frozen {
                        let finish = begin + self.freezing_time / 100. * duration;
                        active = (end - finish.max(aged)).max(0.);
                    }
                    self.set_progress(self.freezing_time - delta / duration * 100.);
                }
            }
            elapsed += active.max(0.) * weight;
            begin = begin.max(end);
            from = end;
        };
        segment(cutoff, true);
        for &(on, off) in &supply[first..] {
            segment(on, false);
            segment(off.unwrap_or(now), true);
        }
        segment(now, false);
        self.age = (f64::from(self.age) + f64::from(elapsed) * f64::from(speed) / 24.) as f32;
        self.frozen_update = now;
        self.last = now;
        self
    }
}
