//! Base rates for one nominal update. The optional server script can
//! scale the heat response without changing the calendar or wetness.
use super::*;

const SPEED: f32 = 1.;
pub(super) const RISE: f32 = 0.001 * SPEED;
pub(super) const FALL: f32 = 0.0004 * SPEED;
pub(super) const HEAT: f32 = 0.00025 * SPEED;
pub(super) const SKIN: f32 = 0.0025 * SPEED;

#[derive(Clone, Copy, Default)]
pub(super) struct Readings {
    pub(super) flow: [f32; 2],
    pub(super) reactions: [f32; 2],
    pub(super) sample: Option<[f32; 2]>,
}
impl Model {
    pub(in crate::server::survival) fn clear_air_sample(&mut self) {
        self.readings.sample = None;
    }
}
impl Simulation {
    pub(in crate::server) fn thermal_scale(speed: f32) -> Option<f32> {
        // The fastest skin response uses three times the base
        // coefficient. Fractional ticks require a nonnegative base.
        (speed >= 0. && speed * (3. * SKIN) <= 1.).then_some(speed)
    }
    pub(in crate::server) fn set_thermal_scale(&mut self, speed: f32) {
        self.rules.thermal_scale = speed;
    }
    pub(in crate::server) fn thermal_rates() -> [f32; 10] {
        [
            SPEED,
            RISE,
            FALL,
            HEAT,
            0.00005 * SPEED,
            0.0005 * SPEED,
            SKIN,
            0.005 * SPEED,
            0.0005 * SPEED,
            0.00025 * SPEED,
        ]
    }
}
