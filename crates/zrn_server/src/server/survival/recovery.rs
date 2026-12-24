//! BodyDamage defaults shared by live updates and the admitted Lua view.
//! The wound aggregate is distinct from apparent infection and fever.
use super::*;

pub(super) const STANDARD: f32 = 0.002;
pub(super) const REDUCED: f32 = 0.0013;
pub(super) const MINIMAL: f32 = 0.0008;
pub(super) const ASLEEP: f32 = 0.02;
pub(super) const SEVERE_LOSS: f32 = 0.0165;
pub(super) const INFECTION_GROWTH: f32 = 0.001;
pub(super) const SIGHT_PANIC: f32 = 7.;
pub(super) const PANIC_RECOVERY: f32 = 0.06;
pub(super) const THUMP_PAIN: f32 = 14.;
pub(super) const SCRATCH_PAIN: f32 = 18.;
pub(super) const BITE_PAIN: f32 = 25.;
pub(super) const WOUND_PAIN: f32 = 80.;
pub(super) const PAIN_INCREASE: f32 = 0.001;
pub(super) const MEDICATION_RELIEF: f32 = 30.;
pub(super) const WELL_RELIEF: f32 = 0.01;
pub(super) const DRINK_GAIN: f32 = 400.;
pub(super) const SOBER_RATE: f32 = 0.0042;

// These knobs live on each BodyDamage instance. They are kept
// across profile relayouts but never serialized in the save.
#[derive(Clone, Copy)]
pub(super) struct Settings {
    pub standard: f32,
    pub reduced: f32,
    pub minimal: f32,
    pub asleep: f32,
    pub severe_loss: f32,
    pub infection_growth: f32,
    pub sight_panic: f32,
    pub panic_recovery: f32,
    pub reading: f32,
    pub thump_pain: f32,
    pub scratch_pain: f32,
    pub bite_pain: f32,
    pub wound_pain: f32,
    pub pain_increase: f32,
    pub medication_relief: f32,
    pub well_relief: f32,
    pub drink_gain: f32,
    pub sober_rate: f32,
    pub fed_healing: f32,
    pub fed_period: i32,
    pub cold_progress: f32,
    pub symptoms: exposure::SymptomSchedule,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            standard: STANDARD,
            reduced: REDUCED,
            minimal: MINIMAL,
            asleep: ASLEEP,
            severe_loss: SEVERE_LOSS,
            infection_growth: INFECTION_GROWTH,
            sight_panic: SIGHT_PANIC,
            panic_recovery: PANIC_RECOVERY,
            reading: 0.5,
            thump_pain: THUMP_PAIN,
            scratch_pain: SCRATCH_PAIN,
            bite_pain: BITE_PAIN,
            wound_pain: WOUND_PAIN,
            pain_increase: PAIN_INCREASE,
            medication_relief: MEDICATION_RELIEF,
            well_relief: WELL_RELIEF,
            drink_gain: DRINK_GAIN,
            sober_rate: SOBER_RATE,
            fed_healing: moodles::FED_HEALING,
            fed_period: i32::from(moodles::FED_PERIOD),
            cold_progress: exposure::COLD_PROGRESS,
            symptoms: Default::default(),
        }
    }
}
impl Settings {
    pub(super) fn assign(&mut self, field: u8, number: f64) -> Option<()> {
        let value = number as f32;
        if !value.is_finite() || number < 0. {
            return None;
        }
        match field {
            0 => self.standard = value,
            1 => self.reduced = value,
            2 => self.minimal = value,
            3 => self.asleep = value,
            4 => self.severe_loss = value,
            5 => self.infection_growth = value,
            6 => self.sight_panic = value,
            7 => self.panic_recovery = value,
            9 => self.reading = value,
            11 => self.thump_pain = value,
            12 => self.scratch_pain = value,
            13 => self.bite_pain = value,
            14 => self.wound_pain = value,
            15 => self.pain_increase = value,
            16 => self.medication_relief = value,
            17 => self.well_relief = value,
            18 => self.drink_gain = value,
            19 => self.sober_rate = value,
            20 => self.fed_healing = value,
            21 if number.fract() == 0. && number <= f64::from(i32::MAX) => {
                self.fed_period = number as i32;
            }
            22 => self.cold_progress = value,
            23..=29 if number.fract() == 0. && number <= f64::from(i32::MAX) => {
                self.symptoms.timers[usize::from(field - 23)] = number as u32;
            }
            _ => return None,
        }
        Some(())
    }
}

impl Simulation {
    pub(in crate::server) fn recovery_view(
        &self,
        owner: OwnerId,
        body: &[u8],
    ) -> Option<[f32; 20]> {
        let life = self.lives.get(&owner)?;
        let rates = life.vitals.recovery;
        Some(Self::recovery_values(rates, life.layout.wound_level(body, life.wound_factor)))
    }

    pub(in crate::server) fn detached_recovery() -> ([f32; 20], f32, i32, f32) {
        let rates = Settings::default();
        (Self::recovery_values(rates, 0.), rates.fed_healing, rates.fed_period, rates.cold_progress)
    }

    fn recovery_values(rates: Settings, wound_level: f32) -> [f32; 20] {
        [
            rates.standard,
            rates.reduced,
            rates.minimal,
            rates.asleep,
            rates.severe_loss,
            rates.infection_growth,
            rates.sight_panic,
            rates.panic_recovery,
            0.035,
            rates.reading,
            wound_level,
            rates.thump_pain,
            rates.scratch_pain,
            rates.bite_pain,
            rates.wound_pain,
            rates.pain_increase,
            rates.medication_relief,
            rates.well_relief,
            rates.drink_gain,
            rates.sober_rate,
        ]
    }
}
