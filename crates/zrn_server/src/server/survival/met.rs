//! Measured in metabolic equivalents. The script tokens and the host's
//! admitted action targets share the same native single-precision values.
pub(in crate::server) const DEFAULT: f32 = 1.5;
pub(in crate::server) const LIGHT_DOMESTIC: f32 = 1.6;
pub(in crate::server) const HEAVY_DOMESTIC: f32 = 2.;
pub(in crate::server) const EXERCISE: f32 = 3.;
pub(in crate::server) const LIGHT_WORK: f32 = 3.2;
pub(in crate::server) const MEDIUM_WORK: f32 = 3.9;
pub(in crate::server) const SLOW: f32 = 1.9;
pub(in crate::server) const WALK: f32 = 3.1;
pub(in crate::server) const RUN: f32 = 6.9;
pub(in crate::server) const SPRINT: f32 = 9.5;
pub(in crate::server) const FITNESS: f32 = 6.;
pub(in crate::server) const HEAVY_FITNESS: f32 = 9.;
pub(in crate::server) const MAXIMUM: f32 = 10.3;

pub(in crate::server) const VALUES: [(&str, f32); 24] = [
    ("Sleeping", 0.8),
    ("SeatedResting", 1.),
    ("StandingAtRest", 1.1),
    ("SedentaryActivity", 1.2),
    ("Default", DEFAULT),
    ("DrivingCar", 1.4),
    ("LightDomestic", LIGHT_DOMESTIC),
    ("HeavyDomestic", HEAVY_DOMESTIC),
    ("DefaultExercise", EXERCISE),
    ("UsingTools", 2.5),
    ("LightWork", LIGHT_WORK),
    ("MediumWork", MEDIUM_WORK),
    ("DiggingSpade", 5.5),
    ("HeavyWork", 6.),
    ("ForestryAxe", 8.),
    ("Walking2kmh", SLOW),
    ("Walking5kmh", WALK),
    ("Running10kmh", RUN),
    ("Running15kmh", SPRINT),
    ("JumpFence", 4.),
    ("ClimbRope", 8.),
    ("Fitness", FITNESS),
    ("FitnessHeavy", HEAVY_FITNESS),
    ("MAX", MAXIMUM),
];

pub(in crate::server) fn watts_per_area(met: f32) -> f32 {
    met * 58.
}
pub(in crate::server) fn watts(met: f32) -> f32 {
    watts_per_area(met) * 1.8
}
pub(in crate::server) fn btu_per_hour(met: f32) -> f32 {
    met * 356.
}
