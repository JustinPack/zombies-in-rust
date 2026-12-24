//! Short-range panic observations. Population relevance alone cannot
//! establish visibility. Only active, same-level native actors with a clear
//! path through the committed map contribute to this observer.
use super::*;
use crate::world::Direction;

type Tile = (i32, i32, i32);

#[derive(Clone, Copy)]
pub(super) struct Threat {
    pub(super) room: Option<u8>,
    pub(super) bleeding: u8,
    pub(super) severe_bleeding: bool,
    pub(super) wound_level: f32,
    pub(super) new: u16,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Sight {
    // Stable actor slots, capped at 128 by the native population setting.
    known: u128,
    prior: u16,
    very_close: u16,
    chasing: u16,
    until_clear: u64,
    seen: bool,
    could_be_seen: bool,
    // Visible total followed by nearby/distant pairs, stationary then moving.
    music: [u16; 5],
    last_seen_hours: Option<f64>,
    last_seen_ticks: Option<i32>,
}
pub(in crate::server) struct Subject {
    id: Identity,
    link: Connection,
    pub(in crate::server) online: i16,
    pub(in crate::server) at: Tile,
    pub(in crate::server) sneaking: bool,
    pub(in crate::server) motion: f32,
    pub(in crate::server) concealment: f32,
    pub(in crate::server) subtle: bool,
    pub(in crate::server) conspicuous: bool,
    pub(in crate::server) shelter: [f32; 4],
    pub(in crate::server) seen: bool,
    pub(in crate::server) could_be_seen: bool,
    pub(in crate::server) observed: bool,
}
impl Simulation {
    pub(in crate::server) fn sight_subject(
        &self, id: Identity, link: Connection, at: Tile, previous: u64, ms: u64, on_foot: bool,
    ) -> Option<Subject> {
        let life = self.lives.get(&id.owner)?;
        if life.link != link || life.vitals.overall() <= 0. { return None; }
        let motion = life.observed_gait().filter(|_| on_foot && life.last_step
            .is_some_and(|step| step > previous && ms.saturating_sub(step) <= 400));
        let progress = &life.layout.progress;
        Some(Subject {
            id, link, online: id.online(), at,
            sneaking: matches!(motion, Some(Gait::Sneak)),
            motion: if motion.is_some() { life.last_distance } else { 0. },
            concealment: metabolism::concealment(progress.level("Sneak")),
            subtle: progress.has_trait("inconspicuous"),
            conspicuous: progress.has_trait("conspicuous"),
            shelter: [1.; 4], seen: false, could_be_seen: false, observed: false,
        })
    }
    pub(in crate::server) fn apply_sighting(
        &mut self, subject: Subject, ms: u64, elapsed: f32, rng: &mut climate::WeatherRandom,
    ) {
        let Some(life) = self.lives.get_mut(&subject.id.owner) else { return };
        if life.link != subject.link { return; }
        life.sight.seen = subject.seen;
        life.sight.could_be_seen = subject.could_be_seen;
        if subject.observed && !subject.seen && !subject.could_be_seen
            && subject.sneaking && subject.motion > 0. {
            life.practice.hidden_step(ms, elapsed, rng);
        }
    }
}

fn edge(host: &WorldHost<'_>, (x, y, z): Tile, dx: i32, dy: i32) -> bool {
    let dir = match (dx, dy) {
        (1, 0) => Direction::East,
        (-1, 0) => Direction::West,
        (0, 1) => Direction::South,
        (0, -1) => Direction::North,
        _ => return false,
    };
    let world = host.app.world();
    world.tile_exists(x + dx, y + dy, z)
        && world.crossing_open(x, y, z, dir) == Some(true)
        && world.crossing_open(x + dx, y + dy, z, dir.opposite()) == Some(true)
}

pub(in crate::server) fn clear_line(host: &WorldHost<'_>, from: Tile, to: Tile) -> bool {
    if from.2 != to.2 || !host.app.world().tile_exists(from.0, from.1, from.2)
        || !host.app.world().tile_exists(to.0, to.1, to.2) {
        return false;
    }
    // Center-to-center line on the dominant axis. Require both routes
    // around a diagonal corner. No inference through a closed edge or
    // missing square, even if its client visual appears transparent.
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let count = dx.abs().max(dy.abs());
    let mut tile = from;
    for i in 1..=count {
        let step = |d: i32| (2 * d * i + count).div_euclid(2 * count);
        let x = from.0 + step(dx);
        let y = from.1 + step(dy);
        let (a, b) = (x - tile.0, y - tile.1);
        if a != 0 && !edge(host, tile, a, 0)
            || b != 0 && !edge(host, tile, 0, b)
            || a != 0
                && b != 0
                && (!edge(host, (x, tile.1, tile.2), 0, b)
                    || !edge(host, (tile.0, y, tile.2), a, 0))
        {
            return false;
        }
        tile = (x, y, tile.2);
    }
    true
}

pub(in crate::server) fn visible(host: &Host<'_>, from: Tile, to: Tile, distance: f32) -> bool {
    let Some(light) = host.climate.conditions else {
        return false;
    };
    if distance > light.view || !clear_line(&host.world, from, to) {
        return false;
    }
    // No client lighting or facing direction is authority. Use the shared
    // climate ambient and the minimum directional factor. Local lamps and
    // changing cell light fields are outside this visibility calculation.
    let mut brightness = if light.ambient > 0.6 {
        1.
    } else {
        light.ambient
    };
    let mut range = 1. - distance / light.view;
    if brightness == 1. && range > 0.3 {
        range = 1.;
    }
    if distance <= 1. {
        range = 1.;
        brightness *= 2.;
    }
    brightness * 0.5 * range * 100. > 0.025
}

impl Sight {
    pub(super) fn spotted(&self) -> (bool, bool) {
        (self.seen, self.could_be_seen)
    }
    pub(super) fn counts(&self) -> (u16, u16, u16) {
        (self.prior, self.very_close, self.chasing)
    }
    pub(super) fn awareness(&self) -> ([u16; 5], f64, i32) {
        (self.music, self.last_seen_hours.unwrap_or(2.), self.last_seen_ticks.unwrap_or(9_999_999))
    }
    pub(super) fn in_combat(&self) -> bool {
        self.very_close > 0 || self.chasing >= 3
    }
    pub(super) fn observe(
        &mut self,
        host: &Host<'_>,
        online: i16,
        at: Tile,
        asleep: bool,
        elapsed: u64,
    ) -> u16 {
        if elapsed == 0 {
            return 0;
        }
        // Only the server population knows targets. A pursuer can be
        // behind the observer or outside this particular sight cone.
        self.chasing = host.population.pursuing(online);
        let room = |tile| match host.world.power.indoors(tile)? {
            true => Some(Some(host.world.power.room_span(tile)?.0)),
            false => Some(None),
        };
        let mut current = 0u128;
        self.music = [0; 5];
        let mut count = 0u16;
        let mut close = 0u16;
        let mut very_close = 0u16;
        if !asleep && let Some(here) = room(at) {
            for (slot, (tile, targeting, moving)) in host.population.observations(online).take(128).enumerate() {
                if tile.2 != at.2 {
                    continue;
                }
                let d2 = i64::from(tile.0 - at.0).pow(2) + i64::from(tile.1 - at.1).pow(2);
                if !visible(host, at, tile, (d2 as f32).sqrt()) {
                    continue;
                }
                let id = 1u128 << slot;
                current |= id;
                self.music[0] += 1;
                if targeting {
                    self.music[1 + usize::from(d2 >= 100) + 2 * usize::from(moving)] += 1;
                }
                if d2 >= 49 { continue; }
                very_close += u16::from(d2 < 9);
                if room(tile) == Some(here) {
                    count += 1;
                }
                if (count + close > 4 || d2 < 16) && self.known & id == 0 {
                    close += 2;
                }
            }
        }
        self.known |= current;
        self.last_seen_hours = Some(if current != 0 { 0. } else {
            self.last_seen_hours.unwrap_or(2.) + elapsed as f64 / (2500. * host.survival.rules.minutes)
        });
        self.last_seen_ticks = Some(if count != 0 { 0 } else {
            self.last_seen_ticks.unwrap_or(9_999_999)
                .saturating_add(elapsed.div_ceil(100).min(i32::MAX as u64) as i32)
        });
        if current == 0 && self.until_clear == 0 {
            self.known = 0;
            self.until_clear = 1000 * 100;
        } else {
            self.until_clear = self.until_clear.saturating_sub(elapsed);
        }
        let increase = (count + close).saturating_sub(self.prior);
        // The first-sighting bonus lasts one nominal update. A delayed
        // commit may include several updates but awards that bonus once.
        self.prior = if elapsed > 100 { count } else { count + close };
        self.very_close = very_close;
        increase
    }
}
