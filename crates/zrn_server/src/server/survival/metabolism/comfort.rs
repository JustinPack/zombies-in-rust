//! Only admitted conditions contribute. The seated flag alone gives no
//! evidence of a bed type, a pillow, or a corpse being dragged.
use super::*;
use crate::server::survival::exposure::hypothermia;

const DISCOMFORT: usize = 2;

impl Effort {
    fn vehicle_discomfort(self) -> f32 {
        if self.vehicle {
            self.heavy as f32 * 0.25
        } else {
            0.
        }
    }
}

impl Vitals {
    pub(super) fn update_discomfort(&mut self, effort: Effort, multiplier: f32, seconds: f32) {
        let s = &mut self.stats;
        let cold = hypothermia(s[18], s[INTOXICATION]);
        let heat = moodles::heat_level(s[18]);
        let wet = moodles::wet_level(s[21]);
        let mut strain = effort.clothing;
        for level in [cold, heat, wet] {
            strain += f32::from(level) * 0.1;
        }
        strain += effort.vehicle_discomfort();
        strain *= 1. - 0.5 * (s[INTOXICATION] / 100.);
        let target = strain.clamp(0., 1.) * 100.;
        let prior = s[DISCOMFORT];
        let rate = if target > prior { 0.005 * 0.025 } else { 0.005 };
        // Long delayed updates already run in bounded quanta. Do not let a
        // single interpolation step overshoot the target after a stall.
        let step = (rate * multiplier).min(1.);
        s[DISCOMFORT] = if effort.asleep || (target - prior).abs() < step {
            target
        } else {
            prior + (target - prior) * step
        };
        if moodles::discomfort_level(s[DISCOMFORT]) > 0 && s[STRESS] < 1. {
            // The stress factor retains over-cap load and the raw scaled
            // elapsed time (multiplier times the day-length adjustment).
            let penalty = 3. + (strain - 1.).max(0.) * 9.;
            s[STRESS] = (s[STRESS] + 0.00000013 * s[DISCOMFORT] * penalty * seconds).min(1.);
        }
    }
}
