//! A projection for the server's event scripts. No save offsets or live
//! mutation handles cross into the VM.
use super::*;

// Session totals span actor reconnects. Lua projections consume only
// differences and never advance the counters on a snapshot refresh.
#[derive(Default)]
pub(super) struct Travel {
    totals: [f64; 5],
    last_distance: f32,
}
impl Travel {
    pub(super) fn player_step(&mut self, gait: Gait, distance: f32) {
        if distance <= 0. { return; }
        let slot = match gait {
            Gait::Walk | Gait::Sneak => 0,
            Gait::Run => 1,
            Gait::Sprint => 2,
        };
        self.totals[slot] += f64::from(distance);
        self.last_distance = distance;
    }
}
impl Simulation {
    pub(in crate::server) fn zombie_step(&mut self, running: bool) {
        // Native steps are cardinal, with the stock half-tile cap
        // on each reported zombie movement sample.
        self.travel.totals[if running { 4 } else { 3 }] += 0.5;
    }
    pub(in crate::server) fn travel_totals(&self) -> ([f64; 5], f32) {
        (self.travel.totals, self.travel.last_distance)
    }
}
pub(in crate::server) struct Observation {
    pub stats: [f32; STATS],
    pub nutrition: [f32; 4],
    pub weight: f64,
    pub maximum: i32,
    pub nicotine_stress: f32,
    pub smoke: f32,
    pub reduce_infection: f32,
    pub sprint: f32,
    pub moving_for: f32,
    pub frame: u64,
    pub distance: f32,
    pub seen: bool,
    pub could_be_seen: bool,
    pub music: [u16; 5],
    pub last_seen_hours: f64,
    pub last_seen_ticks: i32,
    pub forward: [f32; 2],
    pub momentum: f32,
    pub blocked: bool,
    pub regen: f32,
    pub asleep: bool,
    pub asleep_hours: f32,
    pub wake_time: f32,
    pub only_asleep: bool,
    pub transmission: u8,
    pub sitting: bool,
    pub auto_drink: bool,
    pub exposure: f32,
    pub base_exposure: f32,
    pub health: f32,
    pub fed: f32,
    pub fed_healing: f32,
    pub fed_period: i32,
    pub cold_progress: f32,
    pub symptom_timers: [u32; 7],
    pub cold: bool,
    pub strength: f32,
    pub sneeze: f32,
}
impl Simulation {
    // The dead/zombie moodles only depend on the infection itself.
    // The transmission option independently determines the corpse timer.
    pub(super) fn reanimation_infection(fake: bool, level: f32) -> bool {
        !fake && level >= 0.001
    }
    pub(in crate::server) fn should_reanimate(mode: u8, fake: bool, level: f32) -> bool {
        match mode {
            1 | 2 => Self::reanimation_infection(fake, level),
            3 => true,
            _ => false,
        }
    }
    pub(in crate::server) fn recent_conditions(&self, owner: OwnerId) -> Option<[f32; 6]> {
        let life = self.lives.get(&owner)?;
        let (seen, near, chasing) = life.sight.counts();
        // The saved integer sneeze timer is time to the next symptom.
        // The short active animation window belongs only to this session.
        let ticks = life.next_symptom.saturating_sub(life.last).div_ceil(100);
        let active = if ticks > 0 { life.active_symptom } else { 0 };
        Some([
            f32::from(seen),
            f32::from(near),
            life.vitals.moodle_sample.last_endurance.unwrap_or(1.),
            f32::from(active),
            ticks as f32,
            f32::from(chasing),
        ])
    }

    pub(in crate::server) fn effect_values(&self, owner: OwnerId) -> Option<[f32; 14]> {
        let v = &self.lives.get(&owner)?.vitals;
        let [depress, _, beta, beta_delta, pain, pain_delta, sleep, sleep_delta] = v.medication;
        let thermal = v.model.as_ref().map(|_| &v.thermal);
        Some([
            depress, v.depress_delta, beta, beta_delta, pain, pain_delta, sleep, sleep_delta,
            (v.stats[4] - 0.6).max(0.) * 2.5,
            v.idle_square,
            thermal.map_or(1., |t| t.fluids()),
            thermal.map_or(1., |t| t.fatigue()),
            thermal.map_or(1., |t| t.action_time()),
            1., // Stock hunger multiplier, separate from the appetite traits.
        ])
    }

    pub(in crate::server) fn observation(&self, owner: OwnerId) -> Option<Observation> {
        let life = self.lives.get(&owner)?;
        let v = &life.vitals;
        let (seen, could_be_seen) = life.sight.spotted();
        let (music, last_seen_hours, last_seen_ticks) = life.sight.awareness();
        Some(Observation {
            stats: v.stats,
            nutrition: v.nutrition,
            weight: v.weight,
            maximum: life.maximum,
            nicotine_stress: (v.stats[17] + v.stats[11]).clamp(0., 1.),
            smoke: v.smoke,
            reduce_infection: v.reduce_infection,
            sprint: v.moodle_sample.sprint,
            moving_for: v.moodle_sample.moving_for,
            frame: life.last,
            distance: if life.observed_gait().is_some() { life.last_distance } else { 0. },
            seen,
            could_be_seen,
            music,
            last_seen_hours,
            last_seen_ticks,
            forward: life.forward,
            momentum: life.momentum_at(life.last),
            blocked: v.moodle_sample.blocked,
            regen: self.rules.endurance_regen,
            asleep: life.pose.asleep(),
            asleep_hours: life.pose.asleep_hours(life.last, self.rules.minutes),
            wake_time: life.wake_target.map_or(-1., |target| target.hour),
            only_asleep: life.pose.asleep() && !self.lives.iter().any(|(other, peer)| {
                *other != owner && peer.pose.asleep() && peer.vitals.overall() > 0.
            }),
            transmission: self.rules.transmission,
            sitting: life.pose == Pose::Ground,
            auto_drink: life.auto_drink,
            exposure: life.corpse_rate,
            base_exposure: life.base_exposure,
            health: v.overall(),
            fed: v.fed,
            fed_healing: v.recovery.fed_healing,
            fed_period: v.recovery.fed_period,
            cold_progress: v.recovery.cold_progress,
            symptom_timers: v.recovery.symptoms.timers,
            cold: v.cold.active,
            strength: if v.cold.active { v.cold.strength } else { 0. },
            sneeze: v.cold.sneeze as f32,
        })
    }
}
