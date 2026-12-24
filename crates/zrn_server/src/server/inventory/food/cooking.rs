//! The thermostat is a separate state from the vessel and its occupants.
//! Integrate from the preceding switch or deposit, never from a network poll.
use super::*;

#[derive(Clone, Copy)]
pub(in crate::server::inventory) struct Oven {
    pub microwave: bool,
    pub on: bool,
    pub limit: f32,
    pub initial: f32,
    pub at: f32,
}
impl Oven {
    pub(in crate::server::inventory) fn degrees(self, hour: f32, day_minutes: f32) -> f32 {
        if self.microwave {
            return if self.on { self.limit } else { 0. };
        }
        let units = (hour - self.at).max(0.) * day_minutes * (60. / 24.) * 0.8 * 60.;
        if !self.on {
            return (self.initial - units * 0.1).max(0.);
        }
        if self.initial >= self.limit {
            return self.limit + (self.initial - self.limit) * (-units / 1000.).exp();
        }
        // At a gap of 35 degrees the lower bound on the rise takes over.
        let gap = self.limit - self.initial;
        let taper = (700. * (gap / 35.).ln()).max(0.);
        if units < taper {
            self.limit - gap * (-units / 700.).exp()
        } else {
            self.limit - (gap.min(35.) - 0.05 * (units - taper)).max(0.)
        }
    }
}

impl Food {
    // Direct stock setters pin the time to at least the requested
    // threshold. Unlike the minute update they have no cooking callbacks.
    pub(in crate::server::inventory) fn spawn_cooked(&mut self, burnt: bool) {
        if burnt {
            self.burnt = true;
            self.cooking_time = self.cooking_time.max(self.minutes_to_burn);
        } else {
            self.cooked = true;
            self.cooking_time = self.cooking_time.max(self.minutes_to_cook);
        }
    }

    pub(in crate::server) fn jar_callback(self) -> Option<&'static str> {
        if self.name_cake { Some("RecipeCodeOnCooked.nameCakePrep") }
        else { self.preserves.then_some("RecipeCodeOnCooked.cannedFood") }
    }

    pub(in crate::server) fn jar_age(age: f32, limit: i32) -> (f32, i32, i32) {
        let fraction = age / limit as f32;
        (1560. * fraction, 730, 1560)
    }

    // RecipeCodeOnCooked.cannedFood preserves the fraction of
    // shelf life already spent. The picker calls it after all
    // age overrides, whereas a stove calls it on first cook.
    pub(in crate::server::inventory) fn preserve_contents(&mut self) {
        if !self.preserves || !self.cooked || (self.fresh, self.rotten) != (30, 60) {
            return;
        }
        (self.age, self.fresh, self.rotten) = Self::jar_age(self.age, self.rotten);
    }

    // ALREADY_COOKED is an update-time setter. It is independent
    // of the picker-only SPAWN_COOKED callback and its receipt.
    pub(in crate::server::inventory) fn update_prepared(&mut self) {
        if self.prepared {
            self.spawn_cooked(false);
        }
    }
    pub(in crate::server::inventory) fn baking_output(name: &str) -> Option<&'static str> {
        match name {
            "BreadSlices" => Some("Base.Toast"),
            "BaguetteDough" => Some("Base.Baguette"),
            "PancakesCraft" => Some("Base.Pancakes"),
            _ => None,
        }
    }
    pub(in crate::server::inventory) fn pending_bake(&self) -> Option<&'static str> {
        self.bake_into.filter(|_| {
            self.cooked && !self.burnt && self.stage() != 2
                && self.cooking_time > self.minutes_to_cook
        })
    }
    pub(in crate::server::inventory) fn microwave_output(&mut self) {
        if self.bad_in_microwave {
            self.unhappy = 5.;
            self.boredom = 5.;
            self.cooked_in_microwave = true;
        }
    }

    // A hot item still advances in an ordinary container. Once it has
    // cooled below the threshold no later minute in this interval qualifies.
    pub(super) fn afterheat(&mut self, clock: &clock::Clock) {
        if !self.oven
            || !self.cookable
            || self.cooking_time == 0.
            || self.frozen
            || self.heat <= 1.6
            || self.last < 0.
        {
            return;
        }
        let start = (f64::from(self.last) * 3600.).round() as u64;
        let end = (f64::from(clock.food_time().1) * 3600.).round() as u64;
        let real_seconds = clock.food_climate().2 / 1440.;
        let mut at = start;
        while at < end {
            let heat = self.heat - (at - start) as f32 * real_seconds * 0.03;
            if heat <= 1.6 {
                break;
            }
            let minute = ((at / 60) % 60) as i32;
            if minute != self.last_cook_minute {
                self.cooking_time += heat / 1.5 * 0.05;
                self.last_cook_minute = minute;
                self.finish_cooking(false);
                if self.pending_bake().is_some() {
                    break;
                }
            }
            at = (at / 60 + 1) * 60;
        }
    }

    pub(in crate::server::inventory) fn finish_cooking(&mut self, microwave: bool) {
        if !self.cooked && !self.burnt && self.cooking_time > self.minutes_to_cook {
            // ReplaceOnCooked precedes ordinary first-cook
            // modifiers. A delayed tick can cross both limits.
            if self.bake_into.is_some() && self.stage() != 2 {
                self.cooking_time = self.cooking_time.min(self.minutes_to_burn);
                self.cooked = true;
                return;
            }
            if self.remove_unhappiness {
                self.unhappy = 0.;
            }
            if self.reset_on_cook() {
                self.age = 0.;
                self.fresh = 1;
                self.rotten = 2;
            }
            // Preserve beneficial (negative) changes. Apply
            // microwave penalties only after clearing the
            // positive raw-food effects on the first cook.
            if self.remove_negative {
                if self.thirst > 0. { self.thirst = 0.; }
                if self.unhappy > 0. { self.unhappy = 0.; }
                if self.boredom > 0. { self.boredom = 0.; }
            }
            if microwave && self.bad_in_microwave {
                self.unhappy = 5.;
                self.boredom = 5.;
                self.cooked_in_microwave = true;
            }
            self.cooked = true;
            self.preserve_contents();
        }
        if self.cooking_time > self.minutes_to_burn {
            self.cooked = false;
            self.burnt = true;
        }
    }

    pub(in crate::server::inventory) fn in_oven(
        mut self,
        clock: &clock::Clock,
        unit: Oven,
    ) -> Self {
        let (_, now, speed) = clock.food_time();
        let minutes = clock.food_climate().2;
        if self.last < 0. || now <= self.last {
            return self;
        }
        self.update_prepared();
        let elapsed = f64::from(now - self.last);
        let seconds_per_hour = f64::from(minutes) * 60. / 24.;
        // A minute may elapse in less than a real second on short days.
        // Resolve the changing thermostat and food temperature first. After
        // stabilization the remainder can be integrated by minute count.
        let step = (1. / seconds_per_hour).min(1. / 60.);
        let mut t = 0f64;
        let mut aged = 0.;
        let mut accum = 0.;
        let mut steps = 0;
        while t < elapsed {
            let end = if steps >= 512 {
                elapsed
            } else {
                (t + step).min(elapsed)
            };
            let dt = (end - t) as f32;
            let hour = f64::from(self.last) + end;
            let heat = (unit.degrees(hour as f32, minutes) + 100.) / 100.;
            accum += dt * seconds_per_hour as f32 * 30.;
            if accum >= 10. {
                if self.heat > heat {
                    self.heat = (self.heat - 0.001 * accum).max(heat);
                } else if self.heat < heat {
                    self.heat = (self.heat + heat * 0.001 * accum).min(heat.min(3.));
                }
                accum = 0.;
            }
            let thaw = if heat > 1. { 0.25 } else { 1.5 };
            let until_thawed = self.freezing_time * thaw / 100.;
            aged += if self.frozen {
                (dt - until_thawed).max(0.)
            } else {
                dt
            };
            if self.freezing_time > 0. {
                self.set_progress(self.freezing_time - dt / thaw * 100.);
            }
            if self.heat > 1.6 && !self.frozen {
                let as_minute = |h: f64| (h * 3600.).round() as i64 / 60;
                let minute = as_minute(hour);
                let before = as_minute(f64::from(self.last) + t);
                let ticks =
                    (minute - before).max(i64::from(self.last_cook_minute != (minute % 60) as i32));
                if ticks > 0 {
                    let rate = self.heat / 1.5 * if heat > 1.6 { 1. } else { 0.05 };
                    self.cooking_time += rate * ticks as f32;
                    self.last_cook_minute = (minute % 60) as i32;
                    if (self.preserves || self.reset_on_cook() || self.bake_into.is_some())
                        && !self.cooked && !self.burnt
                        && self.cooking_time > self.minutes_to_cook
                    {
                        self.age = (f64::from(self.age)
                            + f64::from(aged) * f64::from(speed) / 24.) as f32;
                        aged = 0.;
                    }
                    self.finish_cooking(unit.microwave);
                    if self.pending_bake().is_some() {
                        break;
                    }
                }
            }
            steps += 1;
            t = end;
        }
        self.age = (f64::from(self.age) + f64::from(aged) * f64::from(speed) / 24.) as f32;
        self.last = now;
        self.frozen_update = now;
        self
    }
}
