//! CharacterStat.ORDERED_STATS and metabolism for issued characters.
//! Distinguish real time, GameTime multiplier units, and game-world seconds.
use super::body::PARTS;
use super::progression::Progress;
use super::weight::Trend;
use super::{Activity, Gait, Layout, OwnerId, Peer, Pose, Simulation, Threat, exposure::Cold, starter};
use super::{exposure::Thermal, met, moodles, recovery, thermal};
mod comfort;
mod mood;

pub(super) const STATS: usize = 24;
pub(super) const BASE_CAPACITY: f32 = 8.;
const ANGER: usize = 0;
pub(super) const BOREDOM: usize = 1;
const ENDURANCE: usize = 3;
const FATIGUE: usize = 4;
const FITNESS: usize = 5;
const FOOD_SICKNESS: usize = 6;
const HUNGER: usize = 7;
const IDLENESS: usize = 8;
const INTOXICATION: usize = 9;
const MORALE: usize = 10;
const WITHDRAWAL: usize = 11;
pub(super) const PAIN: usize = 12;
const PANIC: usize = 13;
const POISON: usize = 14;
const SICKNESS: usize = 16;
const STRESS: usize = 17;
pub(super) const THIRST: usize = 19;
const UNHAPPINESS: usize = 20;
pub(super) const FEVER: usize = 22;
pub(super) const INFECTION: usize = 23;
pub(super) const MEAL_STATS: u32 =
    (1 << ENDURANCE) | (1 << FATIGUE) | (1 << HUNGER) | (1 << PAIN) | (1 << STRESS) | (1 << THIRST);

impl Simulation {
    pub(in crate::server) fn strength_scale(level: u8) -> f32 {
        [0.8, 0.9, 1.07, 1.24, 1.41, 1.58, 1.75, 1.92, 2.09, 2.26, 2.5]
            [usize::from(level.min(10))]
    }
}
impl Progress {
    pub(super) fn weight_modifier(&self) -> f32 {
        Simulation::strength_scale(self.level("Strength"))
    }
    pub(super) fn max_weight_delta(&self) -> f32 {
        [("strong", 1.5), ("weak", 0.75), ("feeble", 0.9), ("stout", 1.25)]
            .into_iter()
            .find_map(|(trait_name, scale)| self.has_trait(trait_name).then_some(scale))
            .unwrap_or(1.)
    }
    fn recovery(&self) -> f32 {
        let level = usize::from(self.level("Fitness").min(10));
        let mut result = RECOVERY_SCALE[level];
        for (name, factor) in [
            ("obese", 0.4),
            ("overweight", 0.7),
            ("very underweight", 0.7),
            ("emaciated", 0.3),
        ] {
            if self.has_trait(name) {
                result *= factor;
            }
        }
        result
    }
    fn pacing(&self) -> f32 {
        let level = usize::from(self.level("Fitness").min(10));
        PACE_SCALE[level]
    }
    fn sleep_rate(&self) -> f32 {
        let mut factor = if self.has_trait("insomniac") { 0.5 } else { 1. };
        if self.has_trait("nightowl") {
            factor *= 1.4;
        }
        if self.has_trait("needslesssleep") {
            factor /= 0.75;
        } else if self.has_trait("needsmoresleep") {
            factor /= 1.18;
        }
        factor
    }
    fn fatigue_rate(&self) -> f32 {
        if self.has_trait("needsmoresleep") {
            1.3
        } else if self.has_trait("needslesssleep") {
            0.7
        } else {
            1.
        }
    }
    fn appetite(&self) -> f32 {
        let mut factor = 1.;
        if self.has_trait("heartyappetite") {
            factor *= 1.5;
        }
        if self.has_trait("lighteater") {
            factor *= 0.75;
        }
        factor
    }
    fn thirst(&self) -> f32 {
        let mut factor = 1.;
        if self.has_trait("highthirst") {
            factor *= 2.;
        }
        if self.has_trait("lowthirst") {
            factor *= 0.5;
        }
        factor
    }
    fn rot_chance(&self, food: crate::server::inventory::Food) -> u32 {
        Simulation::spoiled_risk(
            food.age, food.fresh as f32, food.rotten as f32,
            self.has_trait("irongut"), self.has_trait("weakstomach"),
        )
    }
}

impl Simulation {
    pub(in crate::server) fn food_healing_time(mut timer: f32, hunger: f32, cooked: bool) -> f32 {
        // Both additions use an intermediate signed integer.
        for _ in 0..=u8::from(cooked) {
            timer = (timer + hunger.abs() * 13000.) as i32 as f32;
        }
        timer.min(11000.)
    }
    pub(in crate::server) fn spoiled_risk(age: f32, fresh: f32, rotten: f32, iron: bool, weak: bool) -> u32 {
        let days = age - rotten;
        let days = if days == 0. { 1. } else { days.min(5.) };
        let mut chance = if rotten > fresh {
            (days / (rotten - fresh) * 100.) as u32
        } else {
            100
        };
        if iron {
            chance /= 2;
        }
        if weak {
            chance = chance.saturating_mul(2);
        }
        chance
    }
}

// Share the per-level curves with standalone script characters.
// Their levels can change during a callback, unlike a player snapshot.
const BUILD_TIME: [f32; 11] = [0.7, 0.8, 0.7, 0.62, 0.56, 0.5, 0.42, 0.36, 0.3, 0.26, 0.2];
const BARRIER: [f32; 11] = [1., 1., 1.1, 1.14, 1.18, 1.22, 1.26, 1.3, 1.34, 1.4, 1.5];
const HIDE: [f32; 11] = [0.95, 0.9, 0.8, 0.75, 0.7, 0.65, 0.6, 0.55, 0.5, 0.45, 0.4];
pub(super) fn concealment(level: u8) -> f32 {
    HIDE[usize::from(level.min(10))] * 1.2
}
const AGILITY: [f32; 11] = [1., 1.1, 1.14, 1.18, 1.22, 1.26, 1.3, 1.34, 1.38, 1.42, 1.5];
const FATIGUE_COST: [f32; 11] = [1., 0.95, 0.92, 0.89, 0.87, 0.85, 0.83, 0.81, 0.79, 0.77, 0.75];
const FOOTSTEPS: [f32; 11] = [0.99, 0.9, 0.79, 0.71, 0.65, 0.59, 0.52, 0.45, 0.37, 0.3, 0.2];
pub(super) fn footstep(layout: &Layout, gait: Gait, indoors: bool) -> std::io::Result<Option<u16>> {
    use ring::rand::{SecureRandom, SystemRandom};
    let skills = &layout.progress;
    let lightfoot = skills.level("Lightfoot").min(10);
    let nimble = skills.level("Nimble").min(10);
    let sneaking = matches!(gait, Gait::Sneak);
    let mut volume = match gait {
        Gait::Sneak => 0.25_f32,
        Gait::Walk => 0.5,
        Gait::Run => 0.75,
        Gait::Sprint => 1.,
    } * 1.4;
    if skills.has_trait("graceful") { volume *= 0.6; }
    if skills.has_trait("clumsy") { volume *= 1.2; }
    if layout.outfit.1 & 4 == 0 { volume *= 0.5; }
    volume *= FOOTSTEPS[usize::from(lightfoot)];
    volume *= 2. - AGILITY[usize::from(nimble)];
    if sneaking { volume *= concealment(skills.level("Sneak")); }
    let mut radius = (volume * 10.).ceil() as u16;
    if sneaking { radius = radius.max(1); }
    if indoors { radius /= 2; }
    if radius == 0 { return Ok(None); }
    let bound = if sneaking { (4 + lightfoot).min(12) } else { 2 };
    let mut bytes = [0; 4];
    SystemRandom::new().fill(&mut bytes)
        .map_err(|_| std::io::Error::other("footstep random source"))?;
    let roll = (u64::from(u32::from_be_bytes(bytes)) * u64::from(bound)) >> 32;
    Ok((roll == 0).then_some(radius))
}
const SPRINT_SPEED: [f32; 11] = [0.9, 1.1, 1.15, 1.2, 1.25, 1.3, 1.35, 1.4, 1.45, 1.5, 1.6];
const RECOVERY_SCALE: [f32; 11] = [0.7, 0.8, 0.9, 1., 1.1, 1.2, 1.3, 1.4, 1.5, 1.55, 1.6];
const PACE_SCALE: [f32; 11] = [0.9, 0.8, 0.75, 0.7, 0.65, 0.6, 0.57, 0.53, 0.49, 0.46, 0.43];
const BUILD_SOUND: [f32; 11] = [1., 1., 0.8, 0.6, 0.4, 0.4, 0.4, 0.4, 0.4, 0.4, 0.4];
const FORCE_CHANCE: [f32; 11] = [1., 1., 4., 4., 6., 6., 10., 10., 20., 20., 20.];
fn hyperthermia_cost(temperature: f32) -> f32 {
    if moodles::heat_level(temperature) == 4 { 2. } else { 1. }
}
impl Simulation {
    pub(in crate::server) fn skill_curves() -> [(&'static str, [f32; 11]); 11] {
        [
            ("sound", BUILD_SOUND), ("time", BUILD_TIME), ("barrier", BARRIER),
            ("concealment", HIDE), ("agility", AGILITY), ("effort", FATIGUE_COST),
            ("steps", FOOTSTEPS), ("sprint", SPRINT_SPEED), ("recovery", RECOVERY_SCALE),
            ("pace", PACE_SCALE), ("strength", FORCE_CHANCE),
        ]
    }
    pub(in crate::server) fn skill_modifiers(&self, owner: OwnerId) -> Option<[f32; 17]> {
        let life = self.lives.get(&owner)?;
        let progress = &life.layout.progress;
        let level = |key: &str| usize::from(progress.level(key).min(10));
        let wood = level("Woodwork");
        let weld = level("MetalWelding");
        // Level zero uses its own construction time. Below metalworking
        // level two the metal barricade strength uses carpentry instead.
        Some([
            BUILD_SOUND[wood],
            BUILD_SOUND[weld],
            BUILD_TIME[wood],
            BARRIER[if weld < 2 { wood } else { weld }],
            BARRIER[wood],
            concealment(progress.level("Sneak")),
            AGILITY[level("Nimble")],
            FATIGUE_COST[level("Fitness")],
            FOOTSTEPS[level("Lightfoot")],
            progress.pacing(),
            hyperthermia_cost(life.vitals.stats[18]),
            progress.recovery(),
            progress.weight_modifier(),
            SPRINT_SPEED[level("Sprinting")],
            FORCE_CHANCE[level("Strength")],
            BASE_CAPACITY,
            progress.max_weight_delta(),
        ])
    }
}

#[derive(Clone, Copy)]
struct Effort {
    gait: Option<Gait>,
    indoors: Option<bool>,
    reading: bool,
    acting: bool,
    combat: bool,
    action: super::exertion::Action,
    asleep: bool,
    seated: bool,
    vehicle: bool,
    clothing: f32,
    heavy: usize,
    stress: f32,
    threat: Threat,
}
impl Effort {
    fn calorie_rate(self, energy: f32) -> f32 {
        Self::calories(self.gait, self.asleep, self.action.calories, energy)
    }
    fn calories(gait: Option<Gait>, asleep: bool, action: f32, energy: f32) -> f32 {
        // Movement overrides the current action. Thermal demand only
        // multiplies stationary and sleeping consumption.
        match gait {
            Some(Gait::Sprint) => 0.13 * 1.3,
            Some(Gait::Run) => 0.13,
            Some(_) => 0.13 * 0.6,
            None if asleep => 0.003 * action * energy,
            None => 0.016 * action * energy,
        }
    }
    fn heat(self) -> f32 {
        let movement = match self.gait {
            Some(Gait::Sprint) => met::SPRINT,
            Some(Gait::Run) => met::RUN,
            Some(Gait::Walk) => met::WALK,
            Some(Gait::Sneak) => met::SLOW,
            None => met::DEFAULT,
        };
        self.action.heat.max(movement)
    }
    fn endurance_delta(
        self,
        traits: &Progress,
        rules: Rules,
        fatigue: f32,
        reserve: f32,
        temperature: f32,
        multiplier: f32,
    ) -> f32 {
        let restore = 0.000031 * rules.endurance_regen * traits.recovery() * multiplier;
        if self.asleep {
            return 2. * restore;
        }
        if self.seated || self.vehicle {
            return Simulation::seated_endurance(
                fatigue, rules.endurance_regen, traits.recovery(), multiplier,
            );
        }
        let Some(gait) = self.gait else {
            return if self.heavy <= 1 {
                (1. - 0.85 * fatigue) * restore
            } else {
                0.
            };
        };
        let body = if traits.has_trait("athletic") {
            0.8
        } else if traits.has_trait("overweight") {
            2.9
        } else {
            1.4
        };
        let breath = if traits.has_trait("asthmatic") {
            1.
        } else {
            0.7
        };
        let sneak = if matches!(gait, Gait::Sneak) { 1.5 } else { 1. };
        let cost = body * breath * 0.5 * traits.pacing() * hyperthermia_cost(temperature)
            * multiplier * sneak;
        let run = 0.000052;
        if matches!(gait, Gait::Run | Gait::Sprint) {
            let rate = if matches!(gait, Gait::Sprint) {
                0.000455
            } else {
                run
            };
            let load = [1., 1.5, 1.9, 2.3, 2.8][self.heavy];
            return -rate * 2.3 * cost * load;
        }
        let mut delta = if self.heavy > 2 {
            -run * 1.5 * cost * if self.heavy == 3 { 1.9 } else { 2.3 }
        } else {
            0.
        };
        if reserve <= 0.5 {
            // This branch is per update in the stock dedicated loop.
            delta -= run / 7. * sneak * (multiplier / 4.8);
        } else if self.heavy <= 1 {
            delta += 0.25 * (1. - fatigue) * restore;
        }
        delta
    }
}

#[derive(Clone, Copy)]
pub(in crate::server) struct Rules {
    pub(super) minutes: f64,
    decrease: f32,
    pub(super) nutrition: bool,
    pub(super) mortality: u8,
    pub(super) transmission: u8,
    pub(super) severity: f32,
    pub(super) decay: u8,
    pub(super) zombies: bool,
    pub(super) sleep_allowed: bool,
    sleep_needed: bool,
    pub(super) endurance_regen: f32,
    pub(super) thermal_scale: f32,
}
impl Rules {
    pub(in crate::server) fn new(day: u32, decrease: u32, nutrition: bool) -> Option<Self> {
        let minutes = match day {
            1 => 15,
            2 => 30,
            3 => 60,
            4 => 90,
            5..=27 => (day - 3) * 60,
            _ => return None,
        };
        let decrease = match decrease {
            1 => 2.,
            2 => 1.6,
            3 => 1.,
            4 => 0.8,
            5 => 0.65,
            _ => return None,
        };
        Some(Self {
            minutes: minutes.into(),
            decrease,
            nutrition,
            mortality: 5,
            transmission: 1,
            severity: 1.,
            decay: 3,
            zombies: false,
            sleep_allowed: false,
            sleep_needed: false,
            endurance_regen: 1.,
            thermal_scale: 1.,
        })
    }
    pub(in crate::server) fn injuries(
        mut self,
        mortality: u8,
        transmission: u8,
        severity: u8,
    ) -> Option<Self> {
        if !(1..=7).contains(&mortality)
            || !(1..=4).contains(&transmission)
            || !(1..=3).contains(&severity)
        {
            return None;
        }
        self.mortality = mortality;
        self.transmission = transmission;
        self.severity = f32::from(severity) * 0.5;
        Some(self)
    }
    pub(in crate::server) fn exposure(mut self, decay: u8, zombies: bool) -> Option<Self> {
        if !(1..=5).contains(&decay) {
            return None;
        }
        self.decay = decay;
        self.zombies = zombies;
        Some(self)
    }
    pub(in crate::server) fn endurance(mut self, value: usize) -> Option<Self> {
        self.endurance_regen = *[1.8, 1.3, 1., 0.7, 0.4].get(value.checked_sub(1)?)?;
        Some(self)
    }
    pub(in crate::server) fn sleep(mut self, allowed: bool, needed: bool) -> Self {
        self.sleep_allowed = allowed;
        self.sleep_needed = allowed && needed;
        self
    }
}

impl Simulation {
    pub(in crate::server) fn seated_endurance(
        fatigue: f32, regen: f32, recovery: f32, multiplier: f32,
    ) -> f32 {
        let scale = 5. * (1. - 0.8 * fatigue) * multiplier;
        0.000031 * regen * recovery * scale
    }
}
#[derive(Clone)]
pub(super) struct Vitals {
    pub stats: [f32; STATS],
    pub nutrition: [f32; 4],
    pub weight: f64,
    pub(super) trend: Trend,
    pub cold: Cold,
    pub thermal: Thermal,
    pub model: Option<Box<thermal::Model>>,
    pub garments: Option<starter::Garments>,
    pub thermal_damage: f32,
    pub hours: f64,
    pub smoke: f32,
    pub reduce_infection: f32,
    pub health: [f32; PARTS],
    pub fed: f32,
    pub pain_reduction: f32,
    pub recovery: recovery::Settings,
    // Save order, not PlayerEffectsPacket order. The second value is
    // antidepressant onset delay, NOT the transient antidepressant delta.
    pub medication: [f32; 8],
    pub depress_delta: f32,
    // Live character timer in GameTime units. No player-save field.
    pub edible_buff_timer: f32,
    // Carry incomplete 100 ms intervals across ad hoc commits. This
    // belongs to the live admission and grants no progress while offline.
    pub exhausted_ms: u64,
    pub idle_square: f32,
    pub(super) moodle_sample: moodles::Sample,
}
impl Vitals {
    pub(super) fn nutrition_image(&self) -> [f32; 5] {
        let [calories, protein, lipids, carbs] = self.nutrition;
        [calories, protein, lipids, carbs, self.weight as f32]
    }
    pub(super) fn keep_precision(&mut self, previous: &Vitals) {
        if let (Some(model), Some(old)) = (&mut self.model, &previous.model) {
            model.keep_cache(old);
        }
        self.depress_delta = previous.depress_delta;
        self.edible_buff_timer = previous.edible_buff_timer;
        self.recovery = previous.recovery;
        self.exhausted_ms = previous.exhausted_ms;
        self.idle_square = previous.idle_square;
        self.moodle_sample = previous.moodle_sample;
        self.trend = previous.trend;
        if self.cold.sneeze as i32 == previous.cold.sneeze as i32 {
            self.cold.sneeze = previous.cold.sneeze;
        }
        // Relayout after a wardrobe or XP edit must not round away slow
        // weight changes. A genuine authoritative weight edit takes priority.
        if self.weight as f32 == previous.weight as f32 {
            self.weight = previous.weight;
        }
    }
    // Script effects and inventory consumption share the timer refresh
    // and stacking rules. The second save slot is the onset delay.
    pub(super) fn dose(&mut self, effect: u8, amount: f32) -> Option<()> {
        let [depress, delay, beta, bd, pain, pd, sleep, sd] = &mut self.medication;
        let (timer, duration, delta) = match effect {
            0 => {
                if *depress == 0. {
                    *delay = 10000.;
                }
                (depress, 6600., &mut self.depress_delta)
            }
            1 => (beta, 6600., bd),
            2 => (pain, 5400., pd),
            3 => (sleep, 6600., sd),
            _ => return None,
        };
        *timer = duration;
        *delta += amount;
        delta.is_finite().then_some(())
    }
    pub(super) fn set_effect(&mut self, field: u8, value: f32) -> Option<()> {
        if !value.is_finite() {
            return None;
        }
        match field {
            1 => self.depress_delta = value,
            0 | 2..=7 => self.medication[usize::from(field)] = value,
            8 => self.smoke = value.clamp(0., 10.),
            9 => self.pain_reduction = value,
            10 => self.cold.reduction = value,
            11 => self.cold.risk = value,
            12 => self.cold.strength = value,
            13 => self.cold.active = value != 0.,
            14 => self.cold.sneeze = f64::from(value),
            15 => self.fed = value,
            16 => self.model.as_mut()?.raise_target(value),
            17 => self.moodle_sample.sprint = value.clamp(0., 100.),
            18 => self.moodle_sample.blocked = value != 0.,
            19 => self.model.as_mut()?.reset_temperature(),
            20 if value == 1. => self.recovery.symptoms.requested = true,
            21 if value >= 0. => self.reduce_infection = value,
            _ => return None,
        }
        Some(())
    }
    // Only scripts with no OnEat hook or additional item effects reach here.
    pub(super) fn take_pill(&mut self, name: &str, vitamins: Option<[f32; 2]>) -> Option<()> {
        let drunk = self.stats[INTOXICATION] > 10.;
        if name == "PillsVitamins" {
            let [fatigue, stress] = vitamins?;
            let delta = if drunk { fatigue * 0.5 } else { fatigue };
            self.stats[FATIGUE] = (self.stats[FATIGUE] + delta).clamp(0., 1.);
            self.stats[STRESS] = (self.stats[STRESS] + stress).clamp(0., 1.);
            return Some(());
        }
        if vitamins.is_some() {
            return None;
        }
        let dose = if drunk { 0.15 } else { 0.3 };
        match name {
            "Pills" => self.dose(2, if drunk { 0.15 } else { 0.45 }),
            "PillsBeta" => self.dose(1, dose),
            "PillsAntiDep" => self.dose(0, dose),
            _ => None,
        }
    }
    // Applies to a private copy. A stale or failed inventory CAS discards it.
    fn edible_buff(
        &mut self,
        change: i32,
        share: f32,
        traits: &Progress,
    ) -> std::io::Result<()> {
        if change >= 0 || self.stats[FOOD_SICKNESS] <= 0. || self.edible_buff_timer > 0. {
            return Ok(());
        }
        use ring::rand::{SecureRandom, SystemRandom};
        let (min, max) = if traits.has_trait("irongut") {
            (80., 150.)
        } else if traits.has_trait("weakstomach") {
            (200., 280.)
        } else {
            (120., 230.)
        };
        let mut draw = [0_u8; 4];
        SystemRandom::new()
            .fill(&mut draw)
            .map_err(|_| std::io::Error::other("food effect random source"))?;
        let fraction = (u32::from_be_bytes(draw) >> 8) as f32 / 16_777_216.;
        self.edible_buff_timer = min + fraction * (max - min);
        let amount = -(change as f32) * share;
        for stat in [FOOD_SICKNESS, POISON] {
            self.stats[stat] = (self.stats[stat] - amount).max(0.);
        }
        Ok(())
    }
    // Fluid hunger always advances the food timer. The same unhappiness
    // channel changes boredom as well, independently of the food rules.
    pub(super) fn drink_beverage(&mut self, drink: crate::server::inventory::Beverage, ml: u32) {
        let litres = ml as f32 / 1000.;
        let [fatigue, hunger, stress, thirst, mood] = drink.effects;
        for (index, value) in [(THIRST, thirst), (HUNGER, hunger), (FATIGUE, fatigue), (STRESS, stress)] {
            self.stats[index] = (self.stats[index] + value / 100. * litres).clamp(0., 1.);
        }
        for index in [BOREDOM, UNHAPPINESS] {
            self.stats[index] = (self.stats[index] + mood * litres).clamp(0., 100.);
        }
        for (i, value) in drink.nutrients.into_iter().enumerate() {
            let (min, max) = if i == 0 { (-2200., 3700.) } else { (-500., 1000.) };
            self.nutrition[i] = (self.nutrition[i] + value * litres).clamp(min, max);
        }
        self.fed = (self.fed + (hunger / 100. * litres).abs() * 13000.) as i32 as f32;
    }

    pub(super) fn eat(
        &mut self,
        food: crate::server::inventory::Food,
        share: f32,
        utensil: bool,
        traits: &Progress,
        infected: bool,
    ) -> std::io::Result<()> {
        let hunger = food.effective_hunger() * share;
        for (stat, delta) in [
            (THIRST, food.effective_thirst() * share),
            (HUNGER, hunger),
            (ENDURANCE, food.effective_endurance() * share),
            (STRESS, food.effective_stress() * share),
            (FATIGUE, food.fatigue * share),
        ] {
            self.stats[stat] = (self.stats[stat] + delta).clamp(0., 1.);
        }
        for (i, value) in food.nutrients.into_iter().enumerate() {
            let (min, max) = if i == 0 {
                (-2200., 3700.)
            } else {
                (-500., 1000.)
            };
            let delta = value * share / if food.burnt { 5. } else { 1. };
            self.nutrition[i] = (self.nutrition[i] + delta).clamp(min, max);
        }
        for (stat, value) in [
            (BOREDOM, food.mood(food.boredom)),
            (UNHAPPINESS, food.effective_unhappy()),
        ] {
            let delta = value * share;
            let factor = if !utensil {
                1.
            } else if delta < 0. {
                1.25
            } else {
                0.75
            };
            self.stats[stat] = (self.stats[stat] + delta * factor).clamp(0., 100.);
        }
        if self.stats[HUNGER] == 0. {
            self.fed = Simulation::food_healing_time(self.fed, hunger, food.cooked);
        }
        self.edible_buff(food.food_sickness_change(), share, traits)?;
        if food.food_power() > 0 {
            let raw = f32::from(food.food_power()) * share;
            let mut amount = raw;
            if traits.has_trait("irongut") {
                amount *= 0.5;
            }
            if traits.has_trait("weakstomach") {
                amount *= 2.;
            }
            self.stats[POISON] = (self.stats[POISON] + amount).min(100.);
            self.stats[PAIN] = (self.stats[PAIN] + raw / 6.).min(100.);
        }
        if food.dangerous_uncooked && !food.cooked {
            self.fed = 0.;
            // Here the game's trait-adjusted integer is a positivity check.
            // Only Iron Gut on an egg reduces it to zero.
            if !infected && !food.burnt && !(food.egg && traits.has_trait("irongut")) {
                self.stats[POISON] = (self.stats[POISON] + 15. * share).min(100.);
            }
        }
        if food.stage() == 2 && !infected {
            use ring::rand::{SecureRandom, SystemRandom};
            let chance = traits.rot_chance(food);
            let mut bytes = [0; 4];
            SystemRandom::new()
                .fill(&mut bytes)
                .map_err(|_| std::io::Error::other("food illness random source"))?;
            let roll = (u64::from(u32::from_be_bytes(bytes)) * 100) >> 32;
            let scale = if roll < u64::from(chance) { 5. } else { 2. };
            self.stats[POISON] =
                (self.stats[POISON] + scale * (food.hunger * 10.).abs() * share).min(100.);
        }
        self.consume_wild_food(food, share);
        Ok(())
    }
    // RecipeCodeOnEat is evaluated on the staged pre-use item. Packet
    // retries and item corrections never enter the serving transaction.
    fn consume_wild_food(&mut self, food: crate::server::inventory::Food, share: f32) {
        if food.wild_power() > 0 {
            self.stats[FOOD_SICKNESS] = (self.stats[FOOD_SICKNESS] + 50. * share).min(100.);
        }
    }
    pub(super) fn valid(&self) -> bool {
        self.stats.iter().enumerate().all(|(i, v)| match i {
            1 | 2 | 6 | 9 | 12..=14 | 20..=23 => (0.0..=100.0).contains(v),
            5 => (-1.0..=1.0).contains(v),
            11 => (0.0..=0.51).contains(v),
            18 => (20.0..=40.0).contains(v),
            _ => (0.0..=1.0).contains(v),
        }) && self.health.iter().all(|v| (0.0..=100.0).contains(v))
            && (0.0..=1e9).contains(&self.hours)
            && (0.0..=10.0).contains(&self.smoke)
            && (-2200.0..=3700.0).contains(&self.nutrition[0])
            && self.nutrition[1..4]
                .iter()
                .all(|v| (-500.0..=1000.0).contains(v))
            && (35.0..=1000.0).contains(&self.weight)
            && self.cold.risk.is_finite()
            && self.cold.strength.is_finite()
            && self.cold.reduction.is_finite()
            && self.cold.sneeze.is_finite()
            && self.thermal_damage.is_finite()
            && self.medication.iter().all(|v| v.is_finite())
            && self.depress_delta.is_finite()
            && (0.0..=280.0).contains(&self.edible_buff_timer)
            && self.fed.is_finite()
            && self.reduce_infection.is_finite()
            && self.pain_reduction.is_finite()
    }
    pub(super) fn effects_frame(&self, id: i16) -> Vec<u8> {
        let mut out = crate::server::network_frame::PacketKind::PlayerEffects.start_packet();
        out.extend(id.to_be_bytes());
        let [depress, _, beta, bd, pain, pd, sleep, sd] = self.medication;
        // The third field is the transient count (a big-endian int).
        out.extend(sleep.to_be_bytes());
        out.extend(sd.to_be_bytes());
        out.extend(0i32.to_be_bytes());
        for n in [beta, bd, depress, self.depress_delta, pain, pd] {
            out.extend(n.to_be_bytes());
        }
        out
    }
    pub(super) fn advance(
        &mut self,
        rules: Rules,
        elapsed: u64,
        mut activity: Activity<'_>,
        noise: f32,
        layout: &Layout,
        indoors: Option<bool>,
        nearby: f32,
        air: Option<thermal::Air>,
        body: &mut [u8],
        ) -> (bool, bool) {
        let traits = &layout.progress;
        if elapsed > 0 && air.is_none() && let Some(model) = &mut self.model {
            model.clear_air_sample();
        }
        if !traits.has_trait("deaf") {
            self.stats[STRESS] = (self.stats[STRESS] + noise).min(1.);
        }
        let rates = [
            rules.decrease * traits.appetite(),
            rules.decrease * traits.thirst(),
            nearby,
        ];
        let mut left = elapsed;
        let mut thermal_wake = false;
        let mut strained = false;
        let heavy = usize::from(moodles::load_level(activity.load));
        // Even after a delayed tick, never integrate a long stall as one
        // giant damage/healing step or run an unbounded catch-up loop.
        let quantum = elapsed.div_ceil(600).max(100);
        while left > 0 && self.overall() > 0. {
            let asleep = activity.sleeping != 0;
            let (action, limit) = activity.work.sample(elapsed - left, left.min(quantum));
            let (gait, dt) = if asleep {
                let dt = limit.min(activity.sleeping);
                activity.sleeping -= dt;
                (None, dt)
            } else {
                activity.steps.take(limit)
            };
            let gait = gait.map(|g| g.with_endurance(self.stats[ENDURANCE]));
            let effort = Effort {
                gait,
                indoors,
                reading: action.reading,
                acting: activity.acting || action.heat > met::DEFAULT,
                combat: activity.combat,
                action,
                asleep,
                seated: activity.seated,
                vehicle: activity.vehicle,
                clothing: activity.clothing,
                heavy,
                stress: activity.stress,
                threat: activity.threat,
            };
            activity.threat.new = 0;
            let seconds = dt as f64 * 1.44 / rules.minutes;
            let multiplier = dt as f32 * 0.048;
            if !asleep && let Some(label) = action.handcraft {
                strained |= layout.mixing_strain(body, multiplier, label);
            }
            self.edible_buff_timer = (self.edible_buff_timer - 0.015 * multiplier).max(0.);
            self.moodle_sample.advance(dt, self.stats[PAIN], air.as_ref());
            let sample = &mut self.moodle_sample;
            // These counters advance with the same committed gait
            // segments as exertion, independently of packet rate.
            sample.moving_for = if gait.is_some() {
                (sample.moving_for + 1.25 * multiplier).min(70.)
            } else {
                (sample.moving_for - 0.625 * multiplier).max(0.)
            };
            sample.sprint = if matches!(gait, Some(Gait::Sprint)) {
                (sample.sprint + 1.25 * multiplier).min(100.)
            } else {
                0.
            };
            if !asleep && gait.is_none() && self.stats[ENDURANCE] < 0.25 {
                self.exhausted_ms = self.exhausted_ms.saturating_add(dt);
            }
            self.hours += seconds / 3600.;
            self.stats[FITNESS] = f32::from(traits.level("Fitness").min(10)) / 5. - 1.;
            if !rules.sleep_needed {
                self.stats[FATIGUE] = 0.;
            }
            let prior = (self.stats[18], self.stats[INTOXICATION]);
            if let Some(air) = air {
                self.regulate(air, multiplier, seconds as f32, effort.heat(), rules.thermal_scale);
            }
            self.update_temperature_state();
            if self.overall() <= 0. {
                break;
            }
            self.update_cold(layout, indoors, multiplier);
            self.step(rules, seconds as f32, multiplier, effort, rates, layout);
            // A rise to a severe moodle interrupts sleep. Stable
            // levels do not. Preserve the crossing even if
            // a delayed checkpoint includes a subsequent recovery.
            if asleep && self.temperature_interrupt(prior) {
                activity.sleeping = 0;
                thermal_wake = true;
            }
            left -= dt;
        }
        (thermal_wake, strained)
    }
    fn temperature_interrupt(&self, prior: (f32, f32)) -> bool {
        let core = self.stats[18];
        let heat = moodles::heat_level(core);
        let cold = super::exposure::hypothermia(core, self.stats[INTOXICATION]);
        (heat >= 3 && heat > moodles::heat_level(prior.0))
            || (cold >= 3 && cold > super::exposure::hypothermia(prior.0, prior.1))
    }
    fn update_temperature_state(&mut self) {
        if self.thermal_damage <= 0. {
            return;
        }
        let maximum = 100. - self.thermal_damage * 100.;
        if maximum <= 0. {
            self.health.fill(0.);
        } else {
            self.reduce(self.overall() - maximum);
        }
    }
    fn step(
        &mut self,
        rules: Rules,
        seconds: f32,
        multiplier: f32,
        effort: Effort,
        rates: [f32; 3],
        layout: &Layout,
    ) {
        let fed_time = self.fed.clamp(0., multiplier);
        let food_level = f32::from(self.fed_level());
        self.fed = (self.fed - multiplier).max(0.);
        let sickness = self.sick_level();
        self.mood(effort, multiplier, seconds, &layout.progress);
        let hunger = self.stats[HUNGER];
        let thirst = self.stats[THIRST];
        let hungry = self.hunger_level();
        let thirsty = self.thirst_level();
        let severe = hungry == 4 || thirsty == 4;
        let regen = if severe {
            0.
        } else if effort.asleep {
            self.recovery.asleep
        } else if hungry == 3 || thirsty == 3 || sickness == 3 {
            self.recovery.minimal
        } else if hungry == 2 || thirsty == 2 || sickness == 2 {
            self.recovery.reduced
        } else {
            self.recovery.standard
        };
        let injured = self.health.iter().filter(|&&h| h < 100.).count();
        if injured != 0 && !(effort.asleep && severe) {
            let share = (regen * multiplier + fed_time * self.recovery.fed_healing) / injured as f32;
            for h in &mut self.health {
                *h = (*h + share).min(100.);
            }
        }
        let mut damage = 0.;
        if hungry == 4 {
            damage += self.recovery.severe_loss / 50.;
        }
        if thirsty == 4 {
            damage += self.recovery.severe_loss / 10.;
        }
        if effort.threat.severe_bleeding {
            damage += self.recovery.severe_loss;
        }
        damage += self.poisoning(multiplier, sickness, food_level, rates[2]);
        // Wounds can account for an existing severe sickness penalty.
        // They neither generate a second penalty nor set the fever stat.
        if sickness == 4
            && self.stats[FOOD_SICKNESS].max(effort.threat.wound_level) > self.stats[INFECTION]
        {
            damage += self.recovery.severe_loss;
        }
        self.reduce(damage * multiplier);
        if self.overall() <= 0. {
            return;
        }
        let traits = &layout.progress;
        if effort.asleep {
            self.medication[2..4].fill(0.);
            self.medication[6..8].fill(0.);
        }
        self.effects(multiplier);
        self.panic_state(effort, multiplier / 1.6, traits);
        let s = &mut self.stats;
        s[INTOXICATION] = (s[INTOXICATION] - self.recovery.sober_rate * multiplier).max(0.);
        s[ANGER] = (s[ANGER] - 0.0001 * seconds).max(0.);
        let calm = if effort.asleep { 0. } else { 0.00003 };
        s[STRESS] = (s[STRESS] + (effort.stress - calm) * seconds).clamp(0., 1.);
        let relief = 0.5 - (s[STRESS] + s[WITHDRAWAL]).min(1.);
        if relief > 0. {
            s[MORALE] = (s[MORALE] + (0.5 + relief * 0.0001) * multiplier / 4.8).min(1.);
        }
        self.moodle_sample.last_endurance = Some(s[ENDURANCE]);
        let delta = effort.endurance_delta(
            traits, rules, s[FATIGUE], s[ENDURANCE], s[18], multiplier,
        );
        s[ENDURANCE] = (s[ENDURANCE] + delta).clamp(0., 1.);
        if !rules.sleep_needed {
            s[FATIGUE] = 0.;
        } else if effort.asleep {
            // Integrate both fatigue bands when a long tick crosses 0.3.
            // No claimed bed type, wake time or pillow bonus comes from
            // the prediction. Use the neutral server rate.
            let hours = multiplier / (120. * rules.minutes as f32) * traits.sleep_rate();
            let first = hours.min((s[FATIGUE] - 0.3).max(0.) * (5. / 0.7));
            s[FATIGUE] = (s[FATIGUE] - first * (0.7 / 5.) - (hours - first) * (0.3 / 7.)).max(0.);
        } else {
            let rate = 0.0000345
                * rules.decrease
                * (1. - s[ENDURANCE]).max(0.3)
                * traits.fatigue_rate()
                * self.thermal.fatigue();
            let rest = if effort.seated { 1.5 } else { 1. };
            s[FATIGUE] = (s[FATIGUE] + seconds * rate / rest).min(1.);
        }
        let exercise = matches!(effort.gait, Some(Gait::Run));
        let thirst_rate = if effort.asleep {
            0.000001
        } else {
            0.000008 * self.thermal.fluids()
        };
        s[THIRST] = (thirst + thirst_rate * seconds * rates[1]).min(1.);
        // The exercise branch uses one third of its rate when unfed.
        let fed_fraction = fed_time / multiplier;
        let appetite = if exercise {
            0.0000192 * (fed_fraction + (1. - fed_fraction) / 3.)
        } else {
            (if effort.asleep { 0.000001 } else { 0.0000096 }) * (1. - fed_fraction)
        };
        s[HUNGER] = hunger - (1. - hunger) * (-appetite * seconds * rates[0]).exp_m1();
        if rules.nutrition {
            self.metabolize(seconds, multiplier, effort, layout);
        }
    }
    pub(super) fn apparent_infection(&self) -> f32 {
        self.stats[FOOD_SICKNESS]
            .max(self.stats[INFECTION])
            .max(self.stats[FEVER])
    }
    pub(super) fn sick_level(&self) -> u8 {
        let total = self.stats[SICKNESS] + self.apparent_infection() / 100.;
        moodles::distress_level(total)
    }
    fn poisoning(&mut self, m: f32, sickness: u8, food_level: f32, nearby: f32) -> f32 {
        let poison = self.stats[POISON];
        if nearby > 0. {
            self.stats[FOOD_SICKNESS] = (self.stats[FOOD_SICKNESS] + nearby * m).min(100.);
        }
        if poison <= 0. {
            if nearby <= 0. {
                self.stats[FOOD_SICKNESS] = (self.stats[FOOD_SICKNESS] - 0.0015 * m).max(0.);
            }
            return 0.;
        }
        // The fed bonus is per server update, while the base clearance and
        // illness growth use GameTime units. Growth sees post-clearance poison.
        let bonus = 0.00015 * food_level * (m / 4.8);
        self.stats[POISON] = (poison - (0.001 * m + bonus)).max(0.);
        let growth = self.recovery.infection_growth * (2. + (self.stats[POISON] / 10.).round());
        self.stats[FOOD_SICKNESS] = (self.stats[FOOD_SICKNESS] + growth * m).min(100.);
        if poison > 10. && sickness > 0 {
            0.0035 * (poison / 10.).min(3.)
        } else {
            0.
        }
    }
    fn effects(&mut self, m: f32) {
        let ticks = m / 1.6;
        let [depress, delay, beta, bd, pain, pd, sleep, sd] = &mut self.medication;
        let active = (ticks - (*delay).max(0.)).max(0.).min((*depress).max(0.));
        if *delay > 0. || *depress > 0. {
            *delay = if *delay > ticks { *delay - ticks } else { -1. };
        }
        *depress = (*depress - active).max(0.);
        self.stats[UNHAPPINESS] = (self.stats[UNHAPPINESS] - 0.03 * active).max(0.);
        let drowsiness = -0.0016666667 * *sd;
        for (effect, delta, stat, rate) in [
            (beta, bd, PANIC, 0.6),
            (pain, pd, PAIN, 0.023333333),
            (sleep, sd, FATIGUE, drowsiness),
        ] {
            let remaining = (*effect).max(0.);
            let maximum = if stat == FATIGUE { 1. } else { 100. };
            self.stats[stat] = (self.stats[stat] - rate * remaining.min(ticks)).clamp(0., maximum);
            *effect = (remaining - ticks).max(0.);
            if *effect == 0. {
                *delta = 0.;
            }
        }
        self.pain_reduction = (self.pain_reduction - 0.005 * m).max(0.);
    }
    fn metabolize(&mut self, seconds: f32, m: f32, effort: Effort, layout: &Layout) {
        let (weight, trend) = Simulation::diet_step(
            &mut self.nutrition, self.weight, seconds, effort.calorie_rate(self.thermal.energy()),
            (layout.progress.has_trait("weightgain"), layout.progress.has_trait("weightloss")),
        );
        self.trend = Trend(trend);
        self.set_weight(weight, m);
    }
}
impl Simulation {
    pub(in crate::server) fn preview_diet(
        values: &mut [f32; 4], weight: f64, seconds: f32, motion: u8,
        asleep: bool, action: f32, energy: f32, traits: (bool, bool),
    ) -> Option<(f64, [bool; 3])> {
        let gait = match motion {
            0 => None,
            1 => Some(Gait::Walk),
            2 => Some(Gait::Run),
            3 => Some(Gait::Sprint),
            _ => return None,
        };
        if !values.iter().all(|v| v.is_finite()) || !weight.is_finite()
            || ![seconds, action, energy].into_iter().all(|v| v.is_finite() && v >= 0.)
        {
            return None;
        }
        let burn = Effort::calories(gait, asleep, action, energy);
        Some(Self::diet_step(values, weight, seconds, burn, traits))
    }
    fn diet_step(
        values: &mut [f32; 4], mut weight: f64, seconds: f32, burn: f32, (gain, loss): (bool, bool),
    ) -> (f64, [bool; 3]) {
        let [cal, protein, lipid, carbs] = values;
        *protein = (*protein - 0.00086 * seconds).max(-500.);
        *lipid = (*lipid - 0.00113 * seconds).max(-500.);
        *carbs = (*carbs - 0.0035 * seconds).max(-500.);
        *cal = (*cal - burn * (weight / 80.) as f32 * seconds).max(-2200.);
        let mut target = 1000.;
        if weight < 90. && gain {
            target = 700.;
        }
        if weight > 70. && loss {
            target = 1800.;
        }
        target += ((weight - 80.) * 40.) as f32;
        let trend = if *cal > target {
            let reserve = (*carbs).max(*lipid);
            let factor = if reserve > 700. {
                3.
            } else if reserve > 400. {
                2.
            } else {
                1.
            };
            weight += f64::from(0.000013 * factor * (*cal / 4000.).min(1.) * seconds);
            [true, factor > 1., false]
        } else if *cal < ((weight - 70.) * 30.).min(0.) as f32 {
            weight -= f64::from(0.0000085 * (cal.abs() / 2500.).min(1.) * seconds);
            [false, false, true]
        } else {
            [false; 3]
        };
        (weight, trend)
    }
}
