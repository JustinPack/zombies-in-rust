//! Character temperatures use the same admitted weather sample as packet
//! 191. Only complete v251 node tables are advanced. Unrecognized clothing
//! preserves the saved insulation and wind resistance on each part.
mod response;
mod wetness;
use super::*;
use body::PARTS;
use exposure::{SURFACE, Thermal, hypothermia};

const CORE: usize = 6;
pub(super) const UMBRELLA: [f32; PARTS] = [
    0.35, 0.35, 0.3, 0.3, 0.25, 0.25, 0.2, 0.25, 0.05, 0.1, 0.3, 0.55, 0.55, 0.75,
    0.75, 1., 1.,
];
pub(super) const DISTANCE: [f32; PARTS] = [
    0.8, 0.8, 0.6, 0.6, 0.3, 0.3, 0., 0.05, 0.05, 0.02, 0.3, 0.45, 0.45, 0.75, 0.75, 1., 1.,
];

#[derive(Clone, Copy)]
pub(super) struct Air {
    ambient: f32,
    felt: f32,
    humidity: f32,
    load: f32,
    rain: f32,
    umbrella: bool,
    worn: u8,
}
impl Air {
    pub(super) fn wind_chill(&self) -> f32 {
        (self.ambient - self.felt).max(0.)
    }
    pub(super) fn sample(
        host: &Host<'_>,
        owner: OwnerId,
        indoors: Option<bool>,
        tile: (i32, i32, i32),
        load: f32,
        worn: u8,
    ) -> Option<Self> {
        let weather = host.climate.conditions?;
        let inside = indoors?;
        let level = tile.2;
        let mut ambient = weather.temperature;
        let felt = if inside {
            if host.world.clock.grid() {
                ambient = 22.;
            } else {
                let mut factor = 0.4 + 0.2 * weather.daylight;
                if (ambient <= 22.) == (level >= 1) {
                    factor *= 0.85;
                } else if ambient > 22. {
                    factor += 0.2 * weather.night;
                }
                ambient += factor * (22. - ambient);
            }
            ambient
        } else {
            let speed = (weather.wind * 120.).powf(0.16);
            (13.12 + 0.6215 * ambient + speed * (0.3965 * ambient - 11.37)).min(ambient)
        };
        Some(Self {
            ambient,
            felt,
            humidity: weather.humidity,
            load: load.min(1.),
            rain: if inside || host.world.power.roofed(tile) { 0. } else { weather.rain },
            umbrella: host.world.inventory.is_none()
                && host.world.storage.held_rain_cover(
                    &host.world.pack.items,
                    &host.world.controls,
                    owner,
                ),
            worn,
        })
    }
}

#[derive(Clone)]
pub(super) struct Model {
    readings: response::Readings,
    header: [f32; 9],
    nodes: [[f32; 9]; PARTS],
    cached_core: f32,
    core_change: f32,
    outside: f32,
    counter: f32,
}
fn index(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}
fn values(bytes: &[u8], at: usize) -> [f32; 9] {
    std::array::from_fn(|i| f32::from_bits(index(bytes, at + i * 4) as u32))
}
fn write(bytes: &mut [u8], at: usize, values: &[f32; 9]) {
    for (chunk, value) in bytes[at..at + 36].chunks_exact_mut(4).zip(values) {
        chunk.copy_from_slice(&value.to_be_bytes());
    }
}
impl Model {
    // Layout::parse checked each finite value, the node count, all indices
    // and uniqueness. Preserve the original save order even if noncanonical.
    pub(super) fn read(bytes: &[u8], at: usize) -> Option<Box<Self>> {
        let header = values(bytes, at);
        if !(-1.0..=10.3).contains(&header[1])
            || !(0.0..=1.0).contains(&header[6])
            || !(0.0..=1.0).contains(&header[7])
            || header[8] < 0.
        {
            return None;
        }
        let mut nodes = [[0.; 9]; PARTS];
        for slot in 0..PARTS {
            let pos = at + 40 * (slot + 1);
            let data = values(bytes, pos + 4);
            if !(0.0..=50.).contains(&data[0])
                || !(0.0..=50.).contains(&data[1])
                || data[3].abs() > 1.
                || data[4].abs() > 1.
                || data[5] < 0.
                || data[6] < 0.
            {
                return None;
            }
            nodes[index(bytes, pos)] = data;
        }
        if !(20.0..=42.).contains(&nodes[CORE][0]) {
            return None;
        }
        Some(Box::new(Self {
            readings: response::Readings::default(),
            header,
            nodes,
            cached_core: 37.,
            core_change: 0.,
            outside: 27.,
            counter: 0.,
        }))
    }
    pub(super) fn project(&self, bytes: &mut [u8], at: usize) {
        write(bytes, at, &self.header);
        for slot in 0..PARTS {
            let pos = at + 40 * (slot + 1);
            let id = index(bytes, pos);
            write(bytes, pos + 4, &self.nodes[id]);
        }
    }
    pub(super) fn keep_cache(&mut self, prior: &Self) {
        self.readings = prior.readings;
        self.cached_core = prior.cached_core;
        self.core_change = prior.core_change;
        self.outside = prior.outside;
        self.counter = prior.counter;
    }
    pub(super) fn raise_target(&mut self, target: f32) {
        if target >= 0. && target >= self.header[3] {
            self.header[3] = target.min(super::met::MAXIMUM);
        }
    }
    pub(super) fn reset_temperature(&mut self) {
        self.header[0] = 37.;
        self.header[1] = met::DEFAULT;
        self.header[3] = met::DEFAULT;
        self.header[4..7].fill(0.);
        for (slot, node) in self.nodes.iter_mut().enumerate() {
            node[0] = if slot == CORE { 37. } else { 35. };
            node[1] = 33.;
            node[2..5].fill(0.);
        }
    }
    fn metabolism(&mut self, air: Air, input: &Heat, effort: f32, ticks: f32) {
        let exercise = super::met::EXERCISE * (1. - input.endurance) * input.energy;
        let activity = effort.max(exercise).max(self.header[3]);
        let target = (activity * (1. + 0.35 * air.load.powi(2))).min(super::met::MAXIMUM);
        let rate = &mut self.header[1];
        let factor = input.scale * if target > *rate { response::RISE } else { response::FALL };
        *rate += (target - *rate) * (1. - (1. - factor).powf(ticks));
        let movement = thermal_movement(input.cold);
        self.header[2] = *rate * (0.2 + 0.8 * input.energy * movement);
        self.header[3] = -1.;
    }
    fn heat_flow(&mut self, air: Air, input: &Heat) -> f32 {
        let humidity = ((1. - air.humidity) * 2.).clamp(0., 1.);
        let evaporation = if air.felt <= input.set_point - 2. {
            1.
        } else {
            ((input.set_point + 2. - air.ambient) / 4.).clamp(0., 1.)
        };
        let fitness = 1. + 0.2 * input.fitness;
        let mut total = 0.;
        for (part, node) in self.nodes.iter_mut().enumerate() {
            let insulation = 1. + node[5];
            let external = air.ambient - (air.ambient - air.felt) / (1. + node[6]);
            let gradient = external - node[1];
            node[7] = input.wet;
            let transfer = if gradient <= 0. {
                1. + 0.75 * input.wet
            } else {
                1. / (1. + 3. * input.wet)
            };
            let mut heat = 0.3 * gradient * transfer / insulation;
            // Cooler parts conserve heat. Warmer parts dissipate heat with
            // two responses that depend on fluids and ambient humidity.
            for (response, scale, cooling, fuel) in [
                (
                    node[3],
                    0.8,
                    met::DEFAULT * (0.1 + 0.9 * evaporation) * humidity,
                    input.energy,
                ),
                (
                    node[4],
                    0.9,
                    met::MAXIMUM * 0.75 * (0.85 + 0.15 * humidity),
                    input.energy,
                ),
            ] {
                let contribution = if response > 0. {
                    -cooling * (1. - scale * input.thirst) * (1. - 0.2 * input.mass) / insulation
                } else {
                    met::DEFAULT * (1. - scale * (1. - fuel)) * (1. + 0.2 * input.mass)
                };
                heat += response.abs() * contribution * fitness;
            }
            node[2] = SURFACE[part] * heat;
            total += node[2];
        }
        // Sum the body parts first. Small contributions must not be lost
        // to rounding against a larger metabolic rate at each iteration.
        self.readings.flow = [total, total + self.header[2]];
        self.readings.flow[1]
    }
    fn core(&mut self, flow: f32, input: &Heat, ticks: f32) -> f32 {
        let prior = self.nodes[CORE][0];
        let scale = if flow < 0. {
            (prior - input.set_point).max(0.) / 2.
        } else {
            (input.set_point - prior).max(0.) / 4.
        };
        let delta = response::HEAT * input.scale * flow * (1. + scale);
        self.header[5] = delta;
        let mut current = (prior + delta * ticks).clamp(20., 42.);
        if (current - input.temperature).abs() > 0.001 {
            current = (current + input.temperature) / 2.;
        }
        self.nodes[CORE][0] = current;
        let gap = current - input.set_point;
        self.header[4] = if gap < -1. {
            -0.8 - 0.02 * (-gap - 1.).min(10.)
        } else if gap < 0. {
            gap * 0.8
        } else {
            gap.min(1.)
        };
        current
    }
    fn skin(&mut self, air: Air, core: f32, ticks: f32, scale: f32) -> Thermal {
        let mut totals = Thermal::default();
        let delta = self.header[4];
        for (i, node) in self.nodes.iter_mut().enumerate() {
            let distance = DISTANCE[i];
            let inner = 1. - 0.6 * distance;
            let primary = (delta
                * if delta < 0. {
                    1. + distance
                } else {
                    2. - distance
                })
            .clamp(-1., 1.);
            node[3] = primary;
            node[4] = primary.powi(3);
            let mut floor = (core - 20.).max(air.ambient);
            if air.ambient >= 33. {
                floor = (33. + (air.ambient - 33.) * (4. / 6.) * inner).min(air.ambient);
                if floor > core {
                    floor = core - 0.25;
                }
            }
            let protection = 1. + node[5];
            let adjustment = if primary < 0. {
                -12. * (0.4 + 0.6 * distance) / protection
            } else {
                (4. * inner * (0.5 * protection * inner).max(1.)).min(4.)
            };
            let influence = 0.5 * (1. - (primary * std::f32::consts::PI).cos());
            let target = (core - 4. + influence * adjustment).clamp(floor.min(core), core);
            let change = target - node[1];
            let factor = if change * (node[1] - 33.) < 0. {
                response::SKIN * 3.
            } else {
                response::SKIN
            };
            node[1] += change * (1. - (1. - scale * factor).powf(ticks));
            if i != CORE {
                node[0] = ((node[1] + core) / 2.).min(core);
            }
            totals.node(i, *node);
        }
        self.readings.reactions = totals.responses();
        totals
    }
    fn damage(&mut self, core: f32, cold: u8, heat: u8, air: Air, seconds: f32) -> f32 {
        let mut duration = self.header[8];
        let mut damage = self.header[6];
        let counter = self.header[7] + seconds;
        if counter > 1. {
            if cold == 4 && air.felt < 0. && core <= self.cached_core {
                let interval = 120. + 480. * (1. - (core - 20.) / 5.).clamp(0., 1.);
                duration += counter;
                damage =
                    ((damage + (-air.felt / 10.).min(1.) / interval) * 1.2).min(duration / 7200.);
            } else if heat == 4 && air.felt > 37. && core >= self.cached_core {
                let interval = 120. + 480. * (core - 41.);
                let factor = ((air.felt - 37.) / 8.).clamp(0., 1.);
                damage = (damage + factor / interval).min(0.3);
                duration = 0.;
            } else {
                duration = 0.;
                damage -= 1. / 90.;
            }
            self.header[7] = 0.;
            self.header[8] = duration;
            self.header[6] = damage.clamp(0., 1.);
        } else {
            self.header[7] = counter;
        }
        self.header[6]
    }
}

struct Heat {
    scale: f32,
    temperature: f32,
    set_point: f32,
    cold: u8,
    endurance: f32,
    fitness: f32,
    energy: f32,
    thirst: f32,
    wet: f32,
    mass: f32,
}
pub(super) fn thermal_movement(severity: u8) -> f32 {
    [1., 1., 0.66, 0.33, 0.][usize::from(severity)]
}
fn energy_reserve(stats: &[f32; STATS]) -> f32 {
    let reserve = |value: f32| 1. - value * (0.4 + 0.6 * value);
    0.6 * reserve(stats[7]) + 0.4 * reserve(stats[4])
}
impl Vitals {
    pub(super) fn regulate(&mut self, air: Air, multiplier: f32, seconds: f32, effort: f32, scale: f32) {
        let Some(model) = &mut self.model else { return };
        if let Some(kit) = self.garments.as_mut() {
            self.stats[21] = model.moisture(air, kit, self.stats[21], multiplier, seconds);
        }
        self.thermal = model.advance_heat(
            &mut self.stats, self.weight, air, multiplier, seconds, effort, scale,
        );
        self.thermal_damage = model.header[6];
    }
}
impl Model {
    fn advance_heat(
        &mut self, stats: &mut [f32; STATS], weight: f64, air: Air,
        multiplier: f32, seconds: f32, effort: f32, scale: f32,
    ) -> Thermal {
        let input = Heat {
            scale,
            temperature: stats[18],
            set_point: 37. + 2. * stats[16],
            cold: hypothermia(stats[18], stats[9]),
            endurance: stats[3],
            fitness: stats[5],
            energy: energy_reserve(stats),
            thirst: stats[THIRST],
            wet: stats[21] / 100.,
            mass: (((weight / 75. - 0.5) * 0.666).clamp(0., 1.) * 2. - 1.) as f32,
        };
        self.header[0] = input.set_point;
        self.outside = air.ambient;
        self.readings.sample = Some([air.ambient, air.felt]);
        self.counter += multiplier;
        if self.counter > 100. {
            self.core_change = self.nodes[CORE][0] - self.cached_core;
            self.cached_core = self.nodes[CORE][0];
            self.counter = 0.;
        }
        let ticks = multiplier / 4.8;
        self.metabolism(air, &input, effort, ticks);
        let flow = self.heat_flow(air, &input);
        let current = self.core(flow, &input, ticks);
        stats[18] = current.clamp(20., 40.);
        let thermal = self.skin(air, current, ticks, scale);
        self.damage(current, input.cold, moodles::heat_level(input.temperature), air, seconds);
        thermal
    }
}

pub(in crate::server) struct ThermalView<'a> {
    pub readings: [f32; 4],
    pub air_sample: Option<[f32; 2]>,
    pub nodes: &'a [[f32; 9]; PARTS],
    pub header: &'a [f32],
    pub counters: [f32; 2],
    pub change: f32,
    pub chevrons: u8,
    pub outside: f32,
    pub energy: f32,
    pub fluids: f32,
    pub movement: f32,
    pub action_time: f32,
    pub cold_delta: f32,
    pub energy_cost: f32,
    pub fluid_cost: f32,
    pub fatigue_cost: f32,
}

impl Simulation {
    pub(in crate::server) fn thermal_view(&self, owner: OwnerId) -> Option<ThermalView<'_>> {
        let v = &self.lives.get(&owner)?.vitals;
        Some(v.model.as_ref()?.readings_for(&v.stats, &v.thermal))
    }
    pub(in crate::server) fn preview_regulator(
        header: [f32; 9], nodes: [[f32; 9]; PARTS], cache: [f32; 3],
        mut stats: [f32; STATS], weight: f64, conditions: [f32; 4], step: [f32; 4],
    ) -> Option<ThermalPreview> {
        if !header.iter().chain(nodes.iter().flatten()).chain(cache.iter())
            .chain(stats.iter()).chain(conditions.iter()).chain(step.iter()).all(|n| n.is_finite())
            || !weight.is_finite() || nodes.iter().any(|n| n[5] < 0. || n[6] < 0.)
        {
            return None;
        }
        let [ambient, felt, humidity, load] = conditions;
        let [multiplier, seconds, motion, scale] = step;
        if !matches!(motion as i32, 0..=4) || multiplier < 0. || seconds < 0. {
            return None;
        }
        let effort = [met::DEFAULT, met::WALK, met::RUN, met::SPRINT, met::SLOW][motion as usize];
        // Insulation and dampness already belong to these detached
        // nodes. No wardrobe update or active profile handle enters.
        let air = Air { ambient, felt, humidity, load: load.clamp(0., 1.), rain: 0., umbrella: false, worn: 0 };
        let mut model = Model {
            header, nodes, readings: Default::default(), outside: ambient,
            counter: cache[0], cached_core: cache[1], core_change: cache[2],
        };
        let thermal = model.advance_heat(
            &mut stats, weight, air, multiplier, seconds, effort, Self::thermal_scale(scale)?,
        );
        if !model.nodes.iter().flatten().chain(model.header.iter()).all(|n| n.is_finite()) {
            return None;
        }
        Some(ThermalPreview { model, stats, thermal })
    }
}
pub(in crate::server) struct ThermalPreview {
    model: Model,
    stats: [f32; STATS],
    thermal: Thermal,
}
impl ThermalPreview {
    pub(in crate::server) fn view(&self) -> ThermalView<'_> {
        self.model.readings_for(&self.stats, &self.thermal)
    }
    pub(in crate::server) fn cache(&self) -> [f32; 4] {
        [self.model.counter, self.model.cached_core, self.model.core_change, self.stats[18]]
    }
}
impl Model {
    fn readings_for(&self, stats: &[f32; STATS], response: &Thermal) -> ThermalView<'_> {
        let temperature = stats[18];
        let cold = hypothermia(temperature, stats[9]);
        let heat = moodles::heat_level(temperature);
        let [raw, total] = self.readings.flow;
        let [primary, secondary] = self.readings.reactions;
        ThermalView {
            readings: [raw, total, primary, secondary],
            air_sample: self.readings.sample,
            nodes: &self.nodes,
            // The final two counters are private to the damage integrator.
            header: &self.header[..7],
            counters: [self.header[7], self.header[8]],
            change: self.core_change,
            chevrons: [0.0001, 0.001, 0.01]
                .into_iter()
                .filter(|&threshold| self.core_change.abs() > threshold)
                .count() as u8,
            outside: self.outside,
            energy: energy_reserve(stats),
            fluids: 1. - stats[THIRST],
            movement: thermal_movement(cold.max(heat)),
            action_time: response.action_time(),
            cold_delta: response.cold_delta(cold),
            energy_cost: response.energy(),
            fluid_cost: response.fluids(),
            fatigue_cost: response.fatigue(),
        }
    }
}
