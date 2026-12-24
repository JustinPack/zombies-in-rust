//! Read the last committed v251 thermal nodes for the effects that depend
//! on them. No client-supplied temperature, wetness or shelter is accepted.
use super::*;

pub(super) const COLD_PROGRESS: f32 = 0.0112;
const SMOKER: [u32; 2] = [43_200, 129_600];
const MILD: [u32; 2] = [600, 800];
const MODERATE: [u32; 2] = [300, 600];
const SEVERE: [u32; 2] = [200, 300];
pub(super) const SYMPTOM_TICKS: u8 = 25;

#[derive(Clone, Copy)]
pub(super) struct SymptomSchedule {
    pub timers: [u32; 7],
    pub requested: bool,
}
impl Default for SymptomSchedule {
    fn default() -> Self {
        Self {
            timers: [
                MILD[0], MILD[1], MODERATE[0], MODERATE[1], SEVERE[0], SEVERE[1],
                u32::from(SYMPTOM_TICKS),
            ],
            requested: false,
        }
    }
}

pub(super) const SURFACE: [f32; body::PARTS] = [
    0.01, 0.01, 0.035, 0.035, 0.045, 0.045, 0.18, 0.12, 0.08, 0.02, 0.06, 0.09, 0.09, 0.07, 0.07,
    0.02, 0.02,
];

#[derive(Default, Clone, Copy)]
pub(super) struct Thermal {
    primary: f32,
    secondary: f32,
    cold: f32,
    action_penalty: f32,
}
impl Thermal {
    pub(super) fn responses(&self) -> [f32; 2] {
        [self.primary, self.secondary]
    }
    pub(super) fn node(&mut self, part: usize, values: [f32; 9]) {
        let [_, skin, _, primary, secondary, _, _, body_wet, clothing_wet] = values;
        let surface = SURFACE[part];
        self.primary += primary.clamp(-1., 1.) * surface;
        self.secondary += secondary.clamp(-1., 1.) * surface;
        let cold = 1. - (skin.clamp(20., 33.) - 20.) / 13.;
        let penalty = 0.25 * (cold * cold) * surface;
        self.action_penalty += match part {
            0 | 1 => 0.3,
            2 | 3 => 0.15,
            4 | 5 => 0.1,
            _ => 0.,
        } * penalty;
        let exposed = match part {
            6 => 16.,
            8 => 4.,
            9 => 8.,
            _ => 1.,
        };
        self.cold +=
            penalty * (1. + body_wet.clamp(0., 1.)) * (2. * clothing_wet).clamp(1., 2.) * exposed;
    }
    pub(super) fn action_time(&self) -> f32 {
        1. + self.action_penalty
    }
    pub(super) fn cold_delta(&self, level: u8) -> f32 {
        self.cold * f32::from(level.max(1))
    }
    pub(super) fn energy(&self) -> f32 {
        1. + 0.05 * self.primary.min(0.).powi(2) + 0.1 * self.secondary.min(0.).powi(2)
    }
    pub(super) fn fluids(&self) -> f32 {
        1. + 0.25 * self.primary.max(0.).powi(2) + 3.75 * self.secondary.max(0.).powi(2)
    }
    pub(super) fn fatigue(&self) -> f32 {
        let secondary = if self.secondary > 0. { 1.75 } else { 0.75 };
        1. + 0.25 * self.primary.powi(2) + secondary * self.secondary.powi(2)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Cold {
    pub risk: f32,
    pub active: bool,
    pub strength: f32,
    pub reduction: f32,
    pub sneeze: f64,
}

pub(super) struct Symptom {
    cough: bool,
    alternate: bool,
}
impl Symptom {
    pub(super) fn active_code(&self, muffled: bool) -> u8 {
        // BodyDamage stores 1/2 for a sneeze/cough and 3/4 if muffled.
        1 + u8::from(self.cough) + 2 * u8::from(muffled)
    }
    fn frame(&self, online: i16, muffled: bool) -> Vec<u8> {
        let mut packet = crate::server::network_frame::PacketKind::SneezeCough.start_packet();
        packet.extend(online.to_be_bytes());
        packet.push((self.active_code(muffled) - 1) | (u8::from(self.alternate) << 2));
        packet
    }
}
impl Cold {
    // Cold timers count dedicated updates. A smoker's timer counts world
    // seconds instead. Retain the fraction until the v251 integer projection.
    pub(super) fn symptom(
        &mut self,
        elapsed: u64,
        minutes: f64,
        smoker: bool,
        ready: bool,
        schedule: &mut SymptomSchedule,
    ) -> io::Result<Option<Symptom>> {
        use ring::rand::{SecureRandom, SystemRandom};
        // Requests coalesce until a real simulation advance. The
        // caller stages a private Vitals copy, so an unsuccessful
        // save cannot consume the request or emit the symptom.
        let requested = std::mem::take(&mut schedule.requested);
        let strength = if self.active { self.strength } else { 0. };
        let smoker_cough = smoker && strength <= 20.;
        if !requested {
            if self.active {
                if strength <= 40. || self.sneeze < 0. {
                    return Ok(None);
                }
                self.sneeze = (self.sneeze - elapsed as f64 / 100.).max(0.);
            } else if !smoker {
                return Ok(None);
            } else if self.sneeze >= 0. {
                self.sneeze = (self.sneeze - elapsed as f64 * 1.44 / minutes).max(0.);
            }
        }
        if !ready || !requested && self.sneeze > 0. {
            return Ok(None);
        }
        let initial = !requested && self.sneeze < 0.;
        let [m0, m1, c0, c1, n0, n1, _] = schedule.timers;
        let interval = if strength > 75. {
            Some([n0, n1])
        } else if strength > 60. {
            Some([c0, c1])
        } else if strength > 40. {
            Some([m0, m1])
        } else {
            smoker_cough.then_some(SMOKER)
        };
        let mut bytes = [0; 12];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| io::Error::other("cold symptom random source"))?;
        let sample = |at: usize, range: u32| {
            let word = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
            ((u64::from(word) * u64::from(range)) >> 32) as u32
        };
        if let Some([low, high]) = interval {
            self.sneeze = f64::from(low + sample(0, high.saturating_sub(low)));
        }
        if initial {
            return Ok(None);
        }
        let force_sneeze = strength > 40. && strength <= 60.;
        let cough = smoker_cough || !force_sneeze && sample(4, 100) <= 50;
        Ok(Some(Symptom {
            cough,
            alternate: !cough && sample(8, 2) == 1,
        }))
    }
}
impl Host<'_> {
    // The timer has already been checkpointed. Muffle only after consuming
    // a real hand item. A conflicting transfer leaves the symptom audible.
    pub(super) fn emit_symptom(&mut self, i: usize, event: Symptom, ms: u64) -> io::Result<()> {
        let Some((id, pos, _)) = self.world.viewer(&self.live[i]) else {
            return Ok(());
        };
        let muffled = self.use_tissue(i)?;
        let (radius, volume) = if event.cough { (35, 40) } else { (20, 25) };
        if muffled {
            let life = self.survival.lives.get_mut(&id.owner).ok_or_else(invalid)?;
            life.active_symptom = event.active_code(true);
        } else {
            self.population.hear_symptom(pos.tile(), radius, volume, ms);
        }
        let packet = event.frame(id.online(), muffled);
        for (j, peer) in self.live.iter_mut().enumerate() {
            if peer.out.len() >= MAX_NOTIFICATIONS / 2 {
                continue;
            }
            if i == j
                || self
                    .world
                    .viewer(peer)
                    .is_some_and(|(_, other, width)| other.relevant(pos, width))
            {
                peer.notify(packet.clone());
            }
        }
        if !muffled {
            self.script_world_sound(id, pos.tile(), i32::from(radius), i32::from(volume));
        }
        Ok(())
    }
}

pub(super) fn hypothermia(temperature: f32, intoxication: f32) -> u8 {
    if temperature < 25. {
        4
    } else if temperature < 30. {
        3
    } else if temperature < 35. && intoxication <= 70. {
        2
    } else if temperature < 36.5 && intoxication <= 30. {
        1
    } else {
        0
    }
}
impl Vitals {
    pub(super) fn update_cold(&mut self, layout: &Layout, indoors: Option<bool>, m: f32) {
        let traits = &layout.progress;
        let prone = traits.has_trait("pronetoillness");
        let resilient = traits.has_trait("resilient");
        let level = hypothermia(self.stats[18], self.stats[9]);
        let mut risk = self.thermal.cold_delta(level);
        let cold = &mut self.cold;
        if !cold.active && risk > 0.1 {
            if prone {
                risk *= 1.7;
            }
            if resilient {
                risk *= 0.45;
            }
            if traits.has_trait("outdoorsman") {
                risk *= 0.25;
            }
            cold.risk += 0.003 * risk * m;
            if cold.risk >= 100. {
                cold.risk = 0.;
                cold.active = true;
                cold.strength = 20.;
                cold.sneeze = 0.;
            }
        }
        // Decrease is a fixed amount per server update. At the dedicated
        // 10 Hz target, one update corresponds to 4.8 multiplier units.
        if risk <= 0.1 {
            cold.risk = (cold.risk - 0.175 * m / 4.8).max(0.);
        }
        if !cold.active {
            return;
        }
        let treated = cold.reduction > 0.;
        let rested = self.stats[21] <= 15.
            && level == 0
            && self.stats[4] <= 0.5
            && self.stats[7] <= 0.25
            && self.stats[THIRST] <= 0.25;
        if treated {
            cold.reduction = (cold.reduction - 0.005 * m).max(0.);
        } else if rested && indoors.is_none() {
            // An unindexed square is not evidence for either room state.
            return;
        }
        if treated || rested && indoors == Some(true) {
            let rate = if resilient {
                1.5
            } else if prone {
                0.5
            } else {
                1.
            };
            cold.strength -= self.recovery.cold_progress * rate * m * if cold.reduction > 0. { 2. } else { 1. };
            if cold.strength < 0. {
                cold.active = false;
                cold.strength = 0.;
                cold.risk = 0.;
            }
        } else {
            let rate = if resilient {
                0.8
            } else if prone {
                1.2
            } else {
                1.
            };
            cold.strength = (cold.strength + self.recovery.cold_progress * rate * m).min(100.);
        }
    }
}

impl Simulation {
    pub(in crate::server) fn cold_settings() -> [f32; 10] {
        [
            COLD_PROGRESS,
            SMOKER[0] as f32, SMOKER[1] as f32,
            MILD[0] as f32, MILD[1] as f32,
            MODERATE[0] as f32, MODERATE[1] as f32,
            SEVERE[0] as f32, SEVERE[1] as f32,
            f32::from(SYMPTOM_TICKS),
        ]
    }
}
