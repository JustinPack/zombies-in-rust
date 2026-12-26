//! Server-owned zombies: no player receives simulation authority. Distinct
//! wire IDs, durable positions, and one bounded reverse search per stimulus
//! class, independent of population size.
use super::*;
use crate::application::ActorHandle;
use crate::persistence::runtime::Snapshot;
use crate::world::Direction;
use std::collections::{BTreeSet, HashSet};
type Tile = (i32, i32, i32);
const DIRS: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];
#[derive(Clone, Copy)]
struct Activity {
    speed: u8,
    sprinters: u8,
    schedule: u8,
    cycle: u8,
    memory: u8,
    sight: u8,
    hearing: u8,
    spotted_logic: bool,
    rally: RallyRules,
}
impl Activity {
    fn from_sandbox(data: &[u8]) -> Option<Self> {
        let settings = inventory::sandbox_values(data)?;
        let read = |key: &str, default: u8, low: u8, high: u8| {
            let Some(raw) = settings.get(key) else { return Some(default) };
            let n = std::str::from_utf8(raw).ok()?.parse::<u8>().ok()?;
            (low..=high).contains(&n).then_some(n)
        };
        Some(Self {
            speed: read("ZombieLore.Speed", 2, 1, 4)?,
            sprinters: read("ZombieLore.SprinterPercentage", 33, 0, 100)?,
            schedule: read("ZombieLore.ActiveOnly", 1, 1, 3)?,
            cycle: inventory::day_night_cycle(data)?,
            memory: read("ZombieLore.Memory", 2, 1, 6)?,
            sight: read("ZombieLore.Sight", 2, 1, 5)?,
            hearing: read("ZombieLore.Hearing", 2, 1, 5)?,
            rally: RallyRules {
                size: match settings.get("ZombieConfig.RallyGroupSize") {
                    None => 20,
                    Some(s) => {
                        let n = std::str::from_utf8(s).ok()?.parse::<u16>().ok()?;
                        if n > 1000 { return None; }
                        n
                    }
                },
                variance: read("ZombieConfig.RallyGroupSizeVariance", 50, 0, 100)?,
                travel: read("ZombieConfig.RallyTravelDistance", 20, 5, 50)?,
                separation: read("ZombieConfig.RallyGroupSeparation", 15, 5, 25)?,
                radius: read("ZombieConfig.RallyGroupRadius", 3, 1, 10)?,
            },
            spotted_logic: match settings.get("ZombieLore.SpottedLogic") {
                None => true,
                Some(s) if s.eq_ignore_ascii_case(b"true") => true,
                Some(s) if s.eq_ignore_ascii_case(b"false") => false,
                _ => return None,
            },
        })
    }
    fn inactive(self, clock: &clock::Clock, weather: &[(&str, f32)]) -> Option<bool> {
        if self.schedule == 1 { return Some(false); }
        let value = |key| weather.iter().find_map(|&(k, v)| (k == key).then_some(v));
        let hour = clock.script_time().into_iter()
            .find_map(|(k, v)| (k == "TimeOfDay").then_some(v as f32))?;
        let day = self.cycle == 2 || (hour >= value("SeasonDawn")? && hour <= value("SeasonDusk")?);
        let night = self.cycle == 3 || !day;
        Some(if self.schedule == 2 { !night } else { !day })
    }
    fn determine_speed(self, inactive: bool, rng: &mut climate::WeatherRandom) -> u8 {
        if inactive { return 3; }
        if self.speed != 4 { return self.speed; }
        if rng.next_int(100) < u32::from(self.sprinters) { 1 }
        else { 2 + rng.next_int(2) as u8 }
    }
}

// The gait is a stable property of the server's population slot. Use
// a separate Java-random stream so weather draws and the original
// position-only save remain independent of animation selection.
#[derive(Clone, Copy)]
struct Walk {
    kind: u8,
    ordinal: u8,
    speed: i16,
    lunger: bool,
}
impl Walk {
    fn choose(rules: Activity, inactive: bool, rng: &mut climate::WeatherRandom) -> Self {
        let kind = rules.determine_speed(inactive, rng);
        let lunger = kind != 3 && rng.next_int(3) == 0;
        let base = if lunger { 0.85_f32 } else { 0.55_f32 };
        let modifier = base + rng.next_int(1500) as f32 / 10000.;
        let ordinal = match kind {
            1 => 5 + rng.next_int(5) as u8,   // WTSprint1 .. WTSprint5
            3 => 10 + rng.next_int(3) as u8,  // WTSlow1 .. WTSlow3
            _ => rng.next_int(5) as u8,       // WT1 .. WT5
        };
        Self { kind, ordinal, speed: (modifier * 1000.) as i16, lunger }
    }
}
#[derive(Clone, Copy)]
struct Perception {
    memory: u16,
    sight: u8,
    hearing: u8,
}
impl Perception {
    fn choose_senses(rules: Activity, rng: &mut climate::WeatherRandom) -> Self {
        let memory = match rules.memory {
            5 => 1 + rng.next_int(4) as u8,
            6 => 2 + rng.next_int(3) as u8,
            value => value,
        };
        let mut sense = |choice| match choice {
            4 => 1 + rng.next_int(3) as u8,
            5 => 2 + rng.next_int(2) as u8,
            value => value,
        };
        Self {
            memory: [1250, 800, 500, 25][usize::from(memory - 1)],
            sight: sense(rules.sight),
            hearing: sense(rules.hearing),
        }
    }
    fn vision_radius(self, weather: climate::Conditions, fog: f32) -> f32 {
        let dark = (1. - weather.daylight.min(weather.ambient)) * 5.;
        let distance = 20. - dark.max(weather.rain * 2.5 + fog * 7.);
        let adjustment = match self.sight { 1 => 1.75, 3 => 0.35, _ => 1. };
        (distance * adjustment).clamp(10., 20.)
    }
    fn hearing_multiplier(self, rain: f32, fog: f32) -> f32 {
        let sense = match self.hearing { 1 => 3., 3 => 0.45, _ => 1. };
        sense * (1. - rain * 0.33 - fog * 0.1)
    }
}
#[derive(Clone)]
struct Zombie {
    actor: ActorHandle,
    tile: Tile,
    angle: f32,
    target: i16,
    state: u8,
    walks: [Walk; 2],
    inactive: bool,
    senses: Perception,
    last_seen: Option<Tile>,
    unseen: f32,
    bonus: f32,
    path_next: Option<Tile>,
    sound_goal: Option<(Tile, u16)>,
    attraction: f32,
    attraction_left: f32,
    sound_age: f32,
    wander: Option<Tile>,
    wander_radius: u16,
    wander_delay: f32,
    indoor_spawn: bool,
    health: f32,
}
struct Noise {
    at: Tile,
    range: u16,
    volume: u16,
    ignore: f32,
    repeating: bool,
    until: u64,
}
pub(super) struct Population {
    actors: Vec<Zombie>,
    last_step: u64,
    completed_cycles: u64,
    actor_updates: u64,
    noises: VecDeque<Noise>,
    footsteps: Vec<(i16, Noise)>,
    rally: Rally,
    save: Option<Snapshot>,
    activity: Option<Activity>,
}
#[derive(Clone, Copy)]
struct Route {
    dist: u16,
    radius: u16,
    dir: Option<Direction>,
}
fn invalid() -> io::Error {
    io::Error::other("invalid zombie population or unsupported spawn")
}
// Keep one bounded queue per stimulus class. A square may have
// different first steps for separate goals, but never redirect an
// actor toward a closer source it could not hear or see.
fn paths(app: &Application, seeds: impl Iterator<Item = (Tile, u16)>) -> HashMap<(Tile, Tile), Route> {
    let mut field = HashMap::new();
    let mut queue = VecDeque::new();
    for (tile, radius) in seeds {
        if !app.world().tile_exists(tile.0, tile.1, tile.2) {
            continue;
        }
        field.entry((tile, tile)).and_modify(|r: &mut Route| r.radius = r.radius.max(radius)).or_insert_with(|| {
            queue.push_back((tile, tile));
            Route {
                dist: 0,
                radius,
                dir: None,
            }
        });
    }
    while let Some((goal, at)) = queue.pop_front() {
        let r = field[&(goal, at)];
        if r.dist >= r.radius {
            continue;
        }
        for dir in DIRS {
            if field.len() >= 8192 {
                return field;
            }
            let (dx, dy) = dir.delta();
            let n = (at.0 - dx, at.1 - dy, at.2);
            if field.contains_key(&(goal, n))
                || !app.world().tile_exists(n.0, n.1, n.2)
                || app.world().crossing_open(n.0, n.1, n.2, dir) != Some(true)
            {
                continue;
            }
            field.insert(
                (goal, n),
                Route {
                    dist: r.dist + 1,
                    dir: Some(dir),
                    ..r
                },
            );
            queue.push_back((goal, n));
        }
    }
    field
}
impl Population {
    pub(super) fn activity_totals(&self) -> (u64, u64) {
        (self.completed_cycles, self.actor_updates)
    }

    pub(super) fn open(world: &mut WorldHost<'_>) -> io::Result<Self> {
        let count = world.pack.assets.settings.zombies as usize;
        let mut pop = Self {
            actors: Vec::new(),
            last_step: 0,
            completed_cycles: 0,
            actor_updates: 0,
            noises: VecDeque::new(),
            footsteps: Vec::new(),
            rally: Rally { tick: 30., active: Vec::new(), free: Vec::new() },
            save: None,
            activity: None,
        };
        if count == 0 {
            return Ok(pop);
        }
        let activity = Activity::from_sandbox(world.pack.assets.sandbox()).ok_or_else(invalid)?;
        pop.activity = Some(activity);
        let seed = i64::from_be_bytes(world.pack.fingerprint[..8].try_into().unwrap());
        let mut save = Snapshot::open(world.app.store(), format!("zombies-v1:{count}"))?;
        let tiles = if save.image().is_empty() {
            let field = paths(&world.app, std::iter::once((PREPARED_SPAWN, 48)));
            let mut options = field
                .into_iter()
                .filter_map(|((_, tile), r)| {
                    (r.dist >= 12 && world.app.world().standing_z(tile) == tile.2 as f32)
                        .then_some(tile)
                })
                .collect::<Vec<_>>();
            let seed = u32::from_be_bytes(world.pack.fingerprint[..4].try_into().unwrap());
            options.sort_unstable_by_key(|&t| {
                (
                    (t.0 as u32).wrapping_mul(0x8da6b343)
                        ^ (t.1 as u32).wrapping_mul(0xd8163841)
                        ^ seed,
                    t,
                )
            });
            options.truncate(count);
            options
        } else {
            if save.image().len() != count * 12 {
                return Err(invalid());
            }
            save.image()
                .chunks_exact(12)
                .map(|b| {
                    let v = |i| i32::from_be_bytes(b[i..i + 4].try_into().unwrap());
                    (v(0), v(4), v(8))
                })
                .collect()
        };
        let mut used = HashSet::new();
        if tiles.len() != count {
            return Err(invalid());
        }
        for &tile in &tiles {
            position(tile)?;
            if !used.insert(tile) || !world.app.world().tile_exists(tile.0, tile.1, tile.2) {
                return Err(invalid());
            }
        }
        save.save(world.app.store(), Self::image(tiles.iter().copied()))?;
        for (slot, tile) in tiles.into_iter().enumerate() {
            let actor = world.app.spawn_actor(tile).map_err(|_| invalid())?;
            let mut rng = climate::WeatherRandom::seeded(seed ^ (slot as i64).wrapping_mul(0x9e3779b9));
            let walks = [Walk::choose(activity, false, &mut rng), Walk::choose(activity, true, &mut rng)];
            let senses = Perception::choose_senses(activity, &mut rng);
            pop.actors.push(Zombie {
                actor,
                tile,
                angle: (rng.next_int(8) as f32 - 4.) * std::f32::consts::FRAC_PI_4,
                target: -1,
                state: 0,
                walks,
                inactive: false,
                senses,
                last_seen: None,
                unseen: 100000.,
                bonus: 0.,
                path_next: None,
                sound_goal: None,
                attraction: 0.,
                attraction_left: 0.,
                sound_age: 1_000_000.,
                wander: None,
                wander_radius: 12,
                wander_delay: 0.,
                indoor_spawn: world.power.room_key(tile).is_some(),
                health: 1.0,
            });
        }
        pop.save = Some(save);
        Ok(pop)
    }
    fn image(tiles: impl ExactSizeIterator<Item = Tile>) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 * tiles.len());
        for tile in tiles {
            for n in [tile.0, tile.1, tile.2] {
                out.extend(n.to_be_bytes());
            }
        }
        out
    }
    pub(super) fn occupied_tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        self.actors.iter().map(|actor| actor.tile)
    }
    pub(super) fn observations(&self, online: i16) -> impl Iterator<Item = (Tile, bool, bool)> + '_ {
        self.actors.iter().map(move |z| (z.tile, z.target == online, z.state == 1))
    }
    // The population is capped at 128 actors. Sound routes have target -1.
    pub(super) fn pursuing(&self, online: i16) -> u16 {
        self.actors.iter().filter(|z| z.target == online).count() as u16
    }
    pub(super) fn hear(&mut self, at: Tile, radius: u16, ms: u64) {
        // AlarmClock and AlarmClockClothing use the same volume.
        self.hear_world(at, radius, 3, 0., true, ms);
    }
    pub(super) fn hear_symptom(&mut self, at: Tile, radius: u16, volume: u16, ms: u64) {
        self.hear_world(at, radius, volume, 0., false, ms);
    }
    pub(super) fn hear_world(&mut self, at: Tile, radius: u16, volume: u16, ignore: f32, repeating: bool, ms: u64) {
        self.push_noise(at, radius.min(48), volume, ignore, repeating, ms);
    }
    // Keep a single fresh footfall per admitted actor, independent
    // of the alarm/vehicle queue and its longer retention interval.
    pub(super) fn hear_step(&mut self, online: i16, at: Tile, radius: u16, ms: u64) {
        if self.save.is_none() || radius == 0 { return; }
        self.footsteps.retain(|(id, _)| *id != online);
        self.footsteps.push((online, Noise {
            at, range: radius, volume: radius, ignore: 0., repeating: false,
            until: ms.saturating_add(2000),
        }));
    }
    pub(super) fn hear_vehicle(&mut self, at: Tile, radius: u16, ms:u64) {
        let siren = radius == 100;
        self.push_noise(at, radius.min(150), if siren { 60 } else { 150 }, 0., siren, ms);
    }
    fn push_noise(&mut self, at: Tile, radius: u16, volume: u16, ignore: f32, repeating: bool, ms: u64) {
        if self.save.is_none() || radius == 0 || volume == 0 {
            return;
        }
        self.noises.retain(|n| n.at != at || n.volume != volume || n.ignore != ignore || n.repeating != repeating);
        if self.noises.len() >= 32 {
            self.noises.pop_front();
        }
        self.noises.push_back(Noise {
            at,
            range: radius,
            volume,
            ignore,
            repeating,
            until: ms.saturating_add(12000),
        });
    }
}
pub(in crate::server) fn close_sneak_bonus(name: &str, facing: &str) -> Option<f32> {
    let (directions, amount) = match name {
        "trashcontainers_01_08" | "trashcontainers_01_09" | "trashcontainers_01_10"
        | "trashcontainers_01_11" | "trashcontainers_01_12" | "trashcontainers_01_13"
        | "trashcontainers_01_14" | "trashcontainers_01_15" | "f_bushes_1_96"
        | "f_bushes_1_97" | "f_bushes_1_98" | "f_bushes_1_99"
        | "f_bushes_1_100" | "f_bushes_1_101" | "f_bushes_1_102"
        | "f_bushes_1_103" | "f_bushes_1_104" | "f_bushes_1_105"
        | "f_bushes_1_106" | "f_bushes_1_107" | "f_bushes_1_108"
        | "f_bushes_1_109" | "f_bushes_1_110" | "f_bushes_1_111"
        | "f_bushes_2_0" | "f_bushes_2_1" | "f_bushes_2_2"
        | "f_bushes_2_3" | "f_bushes_2_4" | "f_bushes_2_5"
        | "f_bushes_2_6" | "f_bushes_2_7" | "f_bushes_2_10"
        | "f_bushes_2_11" | "f_bushes_2_12" | "f_bushes_2_13"
        | "f_bushes_2_14" | "f_bushes_2_15" | "f_bushes_2_16"
        | "f_bushes_2_17" | "vegetation_ornamental_01_0" | "vegetation_ornamental_01_1"
        | "vegetation_ornamental_01_2" | "vegetation_ornamental_01_3" | "vegetation_ornamental_01_4"
        | "vegetation_ornamental_01_5" | "vegetation_ornamental_01_6" | "vegetation_ornamental_01_7"
        | "vegetation_ornamental_01_10" | "vegetation_ornamental_01_11" | "vegetation_ornamental_01_12"
        | "vegetation_ornamental_01_13" | "fencing_01_96" | "fencing_01_98"
        | "fencing_01_100" | "fencing_01_102" => ("NWSE", 1.0_f32),
        "fencing_01_32" | "fencing_01_33" | "carpentry_02_41"
        | "carpentry_02_45" | "carpentry_02_49" | "fixtures_doors_fences_01_98"
        | "fixtures_doors_fences_01_99" | "fixtures_doors_fences_01_106" | "fixtures_doors_fences_01_107"
        | "fixtures_doors_fences_01_50" | "fixtures_doors_fences_01_51" | "fixtures_doors_fences_01_58"
        | "fixtures_doors_fences_01_59" | "fixtures_doors_fences_01_9" | "fixtures_doors_fences_01_13"
        | "fixtures_doors_fences_01_5" => ("N", 1.0_f32),
        "fencing_01_34" | "fencing_01_35" | "carpentry_02_40"
        | "carpentry_02_44" | "carpentry_02_48" | "fixtures_doors_fences_01_104"
        | "fixtures_doors_fences_01_105" | "fixtures_doors_fences_01_96" | "fixtures_doors_fences_01_97"
        | "fixtures_doors_fences_01_48" | "fixtures_doors_fences_01_49" | "fixtures_doors_fences_01_56"
        | "fixtures_doors_fences_01_57" | "fixtures_doors_fences_01_8" | "fixtures_doors_fences_01_12"
        | "fixtures_doors_fences_01_4" => ("W", 1.0_f32),
        "fencing_01_36" | "carpentry_02_42" | "carpentry_02_46"
        | "carpentry_02_50" => ("NW", 1.0_f32),
        "fencing_01_4" => ("W", 0.6_f32),
        "fencing_01_5" => ("N", 0.6_f32),
        "fencing_01_6" => ("NW", 0.6_f32),
        _ => return None,
    };
    (facing.len() == 1 && directions.contains(facing)).then_some(amount)
}
fn shelter_for(world: &WorldHost<'_>, tile: Tile) -> [f32; 4] {
    let mut shelter = [1.; 4];
    let Some(picker) = world.pack.picker.as_ref() else { return shelter };
    let cover = |at, direction| {
        let mut coefficient = None;
        world.map.visit_surface_sprites(at, |id| {
            if coefficient.is_none() && let Some((name, _)) = picker.script_tile(id) {
                coefficient = close_sneak_bonus(name, direction);
            }
        })?;
        coefficient
    };
    for (i, dir) in DIRS.iter().enumerate() {
        let (dx, dy) = dir.delta();
        let near = (tile.0 + dx, tile.1 + dy, tile.2);
        let facing = ["N", "E", "S", "W"][i];
        let opposite = ["N", "W", "N", "W"][i];
        if let Some(coefficient) = cover(tile, facing).or_else(|| cover(near, opposite)) {
            shelter[i] -= coefficient;
        }
    }
    shelter
}
fn squared_distance(a: Tile, b: Tile) -> f32 {
    let dx = (a.0 - b.0) as f32;
    let dy = (a.1 - b.1) as f32;
    dx * dx + dy * dy
}
impl Noise {
    fn sound_attraction(&self, world: &WorldHost<'_>, tile: Tile, radius: f32, distance: f32) -> f32 {
        if tile.2 != self.at.2 || radius <= 0. { return 0.; }
        if distance >= radius * radius || distance < self.ignore * self.ignore { return 0.; }
        let from = world.power.room_key(self.at);
        let to = world.power.room_key(tile);
        let mut delta = distance / (radius * radius);
        if from != to {
            delta *= 1.2;
            if from.is_none() || to.is_none() { delta *= 1.4; }
        }
        f32::from(self.volume) * (1. - delta).clamp(0., 1.)
    }
    fn distance_from_center(&self, at: Tile) -> f32 {
        let dx = (at.0 - self.at.0) as f32 + 0.5;
        let dy = (at.1 - self.at.1) as f32 + 0.5;
        dx * dx + dy * dy
    }
}
impl Zombie {
    fn angle_factor(&self, at: Tile, distance: f32) -> f32 {
        if distance <= 0.5 { return 1.; }
        let dx = (at.0 - self.tile.0) as f32;
        let dy = (at.1 - self.tile.1) as f32;
        let (y, x) = self.angle.sin_cos();
        let dot = (x * dx + y * dy) / distance;
        if dot < -0.4 { 0. }
        else if dot < -0.2 { 0.125 }
        else if dot < 0. { 0.25 }
        else if dot < 0.2 { 0.5 }
        else if dot <= 0.4 { 2. }
        else if dot <= 0.6 { 8. }
        else if dot <= 0.8 { 16. }
        else { 32. }
    }
    fn spotting_chance(
        &self, world: &WorldHost<'_>, person: &survival::encounters::Subject,
        weather: climate::Conditions, distance: f32, modern: bool, elapsed: f32,
    ) -> f32 {
        // The retained host has ambient weather but no per-viewer RGB
        // light buffer. Never substitute reported client lighting.
        let light = weather.ambient.clamp(0., 1.);
        let range = distance * 1.1;
        let angle = self.angle_factor(person.at, distance);
        let mut chance = if modern {
            let movement = if person.motion == 0.5 { 1. } else if person.motion == 1. { 1.5 }
                else if person.motion == 1.5 { 2. } else { 0.8 };
            100. * light * angle * movement
        } else {
            let here = world.power.room_key(self.tile);
            let there = world.power.room_key(person.at);
            let base = if here == there { 200. }
                else if here.is_some() && there.is_some() { 50. }
                else if person.sneaking { if light < 0.4 { 0. } else { 10. } }
                else if person.motion <= 0.04 && light < 0.4 { 10. }
                else { 20. };
            let falloff = 1. - (range / weather.view).clamp(0., 1.);
            let close = 1. + (1. - (range / 10.).clamp(0., 1.)) * 10.;
            let movement = if person.motion < 0.01 { 0.5 } else if person.sneaking { 0.4 }
                else if person.motion < 0.06 { 0.8 } else { 2.4 };
            base * angle * (1. - (light - light * light * light)) * falloff * falloff * falloff * close * movement
        };
        if range < 5. && !person.sneaking { chance *= 3.; }
        if !modern && self.target == person.online && self.unseen < 120. { chance = 1000.; }
        if !modern || person.sneaking { chance *= person.concealment; }
        if !modern { chance *= light.max(0.2) * 0.3; }
        if self.bonus > 0. { chance = if modern { chance * 5. } else { 1_000_000. }; }
        if !modern { chance *= 1.2; }
        chance *= match self.senses.sight { 1 => 2.5, 3 => 0.45, _ => 1. };
        if self.inactive { chance *= 0.25; }
        if modern {
            if person.conspicuous { chance *= 1.2; }
            else if person.subtle { chance *= 0.8; }
            if person.sneaking && self.tile != person.at {
                let dx = self.tile.0 - person.at.0;
                let dy = self.tile.1 - person.at.1;
                let side = if dx.abs() > dy.abs() { if dx > 0 { 1 } else { 3 } }
                    else if dy > 0 { 2 } else { 0 };
                chance *= person.shelter[side];
            }
        } else {
            chance *= 0.25;
            if person.subtle { chance *= 0.5; }
            if person.conspicuous { chance *= 2.; }
            chance *= 1.6;
        }
        let base = (chance.floor() / 400.).clamp(0., 1.);
        (1. - f64::from(1. - base).powf(f64::from(elapsed))) as f32 * 100.
    }
    fn observe_players(
        &mut self, world: &WorldHost<'_>, players: &mut [survival::encounters::Subject],
        weather: Option<climate::Conditions>, fog: f32, modern: bool, elapsed: f32,
        rng: &mut climate::WeatherRandom,
    ) {
        self.unseen += elapsed;
        self.bonus = (self.bonus - elapsed).max(0.);
        let memory = if self.inactive { 25. } else { f32::from(self.senses.memory) };
        let mut nearest = None;
        let mut best = f32::INFINITY;
        let mut present = false;
        let locked = players.iter().any(|p| p.online == self.target && squared_distance(self.tile, p.at) < 16.);
        for p in players {
            let (at, id) = (p.at, p.online);
            if self.tile.2 != at.2 { continue; }
            if self.target == id { present = true; }
            if locked && self.target != id { continue; }
            let Some(light) = weather else { continue };
            let radius = self.senses.vision_radius(light, fog).min(light.view);
            let d = squared_distance(self.tile, at);
            if radius <= 0. || d > radius * radius || d >= best
                || !survival::encounters::clear_line(world, self.tile, at) {
                continue;
            }
            let chance = self.spotting_chance(world, p, light, d.sqrt(), modern, elapsed);
            p.observed = true;
            if rng.next_int(10_000) as f32 / 100. >= chance {
                if chance > 20. && d.sqrt() * 1.1 < 15. { p.could_be_seen = true; }
                continue;
            }
            p.seen = true;
            nearest = Some((at, id));
            best = d;
        }
        if let Some((at, id)) = nearest {
            self.target = id;
            self.last_seen = Some(at);
            self.unseen = 0.;
            self.bonus = if modern { 720. } else { 120. };
        } else if !present || self.unseen > memory {
            self.target = -1;
            self.last_seen = None;
            self.bonus = 0.;
        }
    }
    fn listen(&mut self, world: &WorldHost<'_>, pop: &Population, ms: u64, hearing: f32, elapsed: f32) {
        self.sound_age += elapsed / 1.6;
        let previous = self.sound_goal.take();
        if self.target >= 0 || self.unseen <= 240. {
            self.attraction_left = 0.;
            return;
        }
        self.attraction_left = (self.attraction_left - elapsed / 1.6).max(0.);
        let mut current = None;
        let mut strongest = None;
        let mut loudest = 0.;
        let sources = pop.noises.iter().rev().chain(pop.footsteps.iter().rev().map(|(_, n)| n));
        for n in sources.filter(|n| n.until > ms) {
            let radius = f32::from(n.range) * hearing;
            let attract = n.sound_attraction(world, self.tile, radius, squared_distance(self.tile, n.at));
            if attract <= 0. { continue; }
            let goal = (n.at, radius.ceil() as u16);
            if previous.is_some_and(|(at, _)| at == n.at) && current.is_none() {
                let held = n.sound_attraction(world, self.tile, radius, n.distance_from_center(self.tile));
                if held > 0. { current = Some((n, goal, held)); }
            }
            if attract > loudest {
                strongest = Some((n, goal));
                loudest = attract;
            }
        }
        if let Some((_, _, level)) = current {
            self.attraction = level;
            self.attraction_left = 60.;
        }
        let choice = if self.attraction_left > 0. && self.attraction * 2. >= loudest {
            current
        } else {
            strongest.map(|(n, goal)| (n, goal, loudest))
        };
        if let Some((n, goal, level)) = choice {
            if n.repeating && n.distance_from_center(self.tile) < 25.
                && survival::encounters::clear_line(world, self.tile, n.at) {
                self.attraction_left = 0.;
                return;
            }
            self.attraction = level;
            self.sound_age = 0.;
            self.sound_goal = Some(goal);
        } else if self.state == 1 && previous.is_some_and(|(at, _)| at != self.tile) {
            // A one-shot sound can expire before path following ends.
            self.sound_goal = previous;
        } else {
            self.attraction_left = 0.;
        }
    }
    fn wander_interval(rain: f32, rng: &mut climate::WeatherRandom) -> f32 {
        let base = 400. + rng.next_int(600) as f32;
        if rain > 0. { base } else { base * 1.5 }
    }
    fn idle(
        &mut self, world: &WorldHost<'_>, occupied: &HashSet<Tile>,
        rain: f32, elapsed: f32, rng: &mut climate::WeatherRandom,
    ) {
        if self.target >= 0 || self.sound_goal.is_some() {
            self.wander = None;
            self.wander_delay = 0.;
            return;
        }
        if let Some(goal) = self.wander {
            if self.state == 1 && self.tile != goal { return; }
            self.wander = None;
            self.wander_delay = 0.;
        }
        if self.indoor_spawn { return; }
        if self.wander_delay <= 0. {
            self.wander_delay = Self::wander_interval(rain, rng);
        }
        self.wander_delay -= elapsed / 1.6;
        if self.wander_delay > 0. { return; }
        self.wander_delay = Self::wander_interval(rain, rng);
        let (x, y, z) = self.tile;
        let Some(x) = x.checked_add(rng.next_int(8) as i32 - 4) else { return };
        let Some(y) = y.checked_add(rng.next_int(8) as i32 - 4) else { return };
        let candidate = (x, y, z);
        let map = world.app.world();
        if !occupied.contains(&candidate) && map.tile_exists(x, y, z)
            && position(candidate).is_ok() && map.standing_z(candidate) == z as f32 {
            self.wander = Some(candidate);
            self.wander_radius = 12;
        }
    }
    fn goal(&self) -> Option<(Tile, u16)> {
        self.last_seen.map(|at| (at, 20)).or(self.sound_goal).or_else(|| self.wander.map(|at| (at, self.wander_radius)))
    }
    fn variables(&self, walk: Walk) -> u16 {
        const LUNGER: u16 = 1 << 1;
        const RUNNING: u16 = 1 << 2;
        const CAN_WALK: u16 = 1 << 10;
        let mut flags = CAN_WALK;
        if walk.lunger { flags |= LUNGER; }
        if self.state == 1 && walk.kind == 1 { flags |= RUNNING; }
        flags
    }
    fn predict_leg(&mut self, app: &Application, occupied: &HashSet<Tile>, route: Route) {
        let Some(dir) = route.dir else { return };
        if self.target >= 0 && self.unseen < 1. && route.dist <= 1 { return; }
        let Ok(next) = app.world().cardinal_target(self.tile, dir) else { return };
        if occupied.contains(&next) || position(next).is_err()
            || app.world().standing_z(next) != next.2 as f32 { return; }
        self.path_next = Some(next);
    }
    fn write_goal(&self, out: &mut Vec<u8>) {
        if self.target >= 0 && self.unseen < 1. {
            out.push(1); // PathFindBehavior2.Goal.Character
            out.extend(self.target.to_be_bytes());
        } else if let Some((at, _)) = self.goal() {
            // Location for remembered and idle goals, Sound for an audible source.
            out.push(if self.sound_goal.is_some() { 3 } else { 2 });
            out.extend((at.0 as f32 + 0.5).to_be_bytes());
            out.extend((at.1 as f32 + 0.5).to_be_bytes());
            out.extend((at.2 as f32).to_be_bytes());
        }
    }
    fn write(&self, id: i16, out: &mut Vec<u8>) {
        let walk = self.walks[usize::from(self.inactive)];
        let predicted = self.path_next.unwrap_or(self.tile);
        let goal = self.state == 1 && self.goal().is_some();
        let flags = 8
            | if self.tile.2 != 0 { 64 } else { 0 }
            | if goal { 16 } else { 0 }
            | if self.path_next.is_some() { 4 } else { 0 }
            | if self.target >= 0 { 2 } else { 0 }
            | if self.state != 0 { 1 } else { 0 };
        out.extend(id.to_be_bytes());
        out.push(flags);
        out.extend((predicted.0 as f32 + 0.5).to_be_bytes());
        out.extend((predicted.1 as f32 + 0.5).to_be_bytes());
        out.extend(0i32.to_be_bytes()); // stock client selects its zone outfit
        out.extend(1000i16.to_be_bytes());
        out.push(walk.ordinal);
        out.extend(self.variables(walk).to_be_bytes());
        if flags & 64 != 0 {
            out.push(self.tile.2 as u8);
        }
        if flags & 2 != 0 {
            out.extend(self.target.to_be_bytes());
            out.extend((self.unseen as i16).to_be_bytes());
            out.extend(0i16.to_be_bytes());
        }
        out.extend(self.angle.to_be_bytes());
        if flags & 4 != 0 {
            out.extend(walk.speed.to_be_bytes());
            out.push(7); // WalkToward with a concrete next leg.
            out.extend((self.tile.0 as f32 + 0.5).to_be_bytes());
            out.extend((self.tile.1 as f32 + 0.5).to_be_bytes());
            out.push(self.tile.2 as u8);
        }
        if flags & 1 != 0 {
            out.push(self.state);
        }
        if goal { self.write_goal(out); }
        out.extend(0i32.to_be_bytes());
    }
}
#[derive(Clone, Copy)]
struct RallyRules {
    size: u16,
    variance: u8,
    travel: u8,
    separation: u8,
    radius: u8,
}
#[derive(Clone)]
struct RallyGroup {
    slots: Vec<usize>,
    variance: u32,
    factor: f32,
    last_spread: f32,
}
#[derive(Clone)]
struct Rally {
    tick: f32,
    active: Vec<RallyGroup>,
    free: Vec<RallyGroup>,
}
impl Rally {
    fn on_ground(world: &WorldHost<'_>, actor: &Zombie) -> bool {
        let (x, y, z) = actor.tile;
        actor.target < 0 && z == 0 && world.power.room_key(actor.tile).is_none()
            && world.pack.picker.as_ref().is_some_and(|picker| picker.rally_ground(x, y))
    }
    fn recycle(&mut self, rules: RallyRules, rng: &mut climate::WeatherRandom) -> RallyGroup {
        if let Some(mut group) = self.free.pop() {
            let offset = rng.next_int(group.variance.max(1)) as f32 * if rng.next_int(2) == 0 { -1. } else { 1. };
            group.factor = (1. + offset / 100.).max(0.01);
            group.last_spread = -1.;
            group
        } else {
            RallyGroup {
                slots: Vec::new(), variance: rng.next_int(u32::from(rules.variance).max(1)),
                factor: 1., last_spread: 0.,
            }
        }
    }
    fn nearest(&self, actors: &[Zombie], tile: Tile, rules: RallyRules) -> Option<usize> {
        let mut limit = f32::from(rules.travel).powi(2);
        let mut nearest = None;
        for (i, group) in self.active.iter().enumerate() {
            let leader = actors[group.slots[0]].tile;
            let capacity = (f32::from(rules.size) * group.factor) as usize;
            if leader.2 != tile.2 || group.slots.len() >= capacity.max(1) { continue; }
            let distance = squared_distance(tile, leader);
            if distance < limit {
                nearest = Some(i);
                limit = distance;
            }
        }
        nearest
    }
    fn spread(&mut self, world: &WorldHost<'_>, actors: &[Zombie], i: usize, rules: RallyRules) -> Option<Tile> {
        let age = world.clock.script_age();
        let group = &mut self.active[i];
        group.last_spread = group.last_spread.min(age);
        if group.last_spread + 0.083333336 > age { return None; }
        group.last_spread = age;
        let tile = actors[group.slots[0]].tile;
        let (mut dx, mut dy) = (0i32, 0i32);
        for other in &self.active {
            let center = actors[other.slots[0]].tile;
            if center.2 == tile.2 && squared_distance(center, tile) <= f32::from(rules.separation).powi(2) {
                dx += tile.0 - center.0;
                dy += tile.1 - center.1;
            }
        }
        // Stop at the first impassable edge, or ten samples from the leader.
        let count = dx.abs().max(dy.abs());
        let mut last = tile;
        for n in 1..=count.min(10) {
            let step = |d: i32| (2 * d * n + count).div_euclid(count * 2);
            let next = (tile.0.checked_add(step(dx))?, tile.1.checked_add(step(dy))?, tile.2);
            if !survival::encounters::clear_line(world, last, next) { break; }
            last = next;
        }
        (last != tile).then_some(last)
    }
    fn plan_rally(
        &mut self, world: &WorldHost<'_>, actors: &mut [Zombie], rules: RallyRules,
        elapsed: f32, occupied: &HashSet<Tile>, rng: &mut climate::WeatherRandom,
    ) {
        if rules.size < 2 { return; }
        self.tick += elapsed / 1.6;
        if self.tick >= 30. { self.tick = 0.; }
        let eligible: Vec<_> = actors.iter().map(|z| Self::on_ground(world, z)).collect();
        let mut membership = vec![None; actors.len()];
        let mut i = 0;
        while i < self.active.len() {
            let mut leader = None;
            self.active[i].slots.retain(|&slot| {
                if !eligible[slot] { return false; }
                let at = actors[slot].tile;
                let origin = *leader.get_or_insert(at);
                if squared_distance(at, origin) > f32::from(rules.travel).powi(2) { return false; }
                membership[slot] = Some(i);
                true
            });
            if self.active[i].slots.is_empty() {
                self.free.push(self.active.remove(i));
            } else { i += 1; }
        }
        if self.tick != 0. { return; }
        for slot in 0..actors.len() {
            let actor = &actors[slot];
            if !eligible[slot] || actor.unseen <= 2000. || actor.sound_age <= 2000. { continue; }
            let at = actor.tile;
            let i = if let Some(i) = membership[slot] {
                i
            } else if let Some(i) = self.nearest(actors, at, rules) {
                self.active[i].slots.push(slot);
                i
            } else {
                let mut group = self.recycle(rules, rng);
                group.slots.push(slot);
                self.active.push(group);
                continue;
            };
            if actor.state != 0 || actor.sound_goal.is_some() || actor.wander.is_some() { continue; }
            let leader = self.active[i].slots[0];
            let goal = if leader == slot {
                let Some(dest) = self.spread(world, actors, i, rules) else { continue };
                dest
            } else {
                let origin = actors[leader].tile;
                let radius = i32::from(rules.radius);
                if squared_distance(at, origin) < (radius * radius) as f32 { continue; }
                let mut offset = || rng.next_int(2 * radius as u32) as i32 - radius;
                let Some(x) = origin.0.checked_add(offset()) else { continue };
                let Some(y) = origin.1.checked_add(offset()) else { continue };
                (x, y, origin.2)
            };
            let map = world.app.world();
            if goal.0 < 0 || goal.1 < 0 || occupied.contains(&goal) || position(goal).is_err()
                || !map.tile_exists(goal.0, goal.1, goal.2) || map.standing_z(goal) != goal.2 as f32 {
                continue;
            }
            actors[slot].wander = Some(goal);
            actors[slot].wander_radius = (at.0.abs_diff(goal.0) + at.1.abs_diff(goal.1) + 12) as u16;
        }
    }
}
impl Host<'_> {
    pub(super) fn population_tick(&mut self, ms: u64) -> io::Result<()> {
        let pop = &mut self.population;
        if pop.actors.is_empty() || ms.saturating_sub(pop.last_step) < 1000 {
            return Ok(());
        }
        let rules = pop.activity.ok_or_else(invalid)?;
        let modern = rules.spotted_logic;
        let mut players = self
            .live
            .iter()
            .filter_map(|p| {
                let (id, pos, _) = self.world.viewer(p)?;
                let on_foot = self.fleet.occupied(p.link).is_none() && p.climb.is_none();
                let mut subject = self.survival.sight_subject(id, p.link, pos.tile(), pop.last_step, ms, on_foot)?;
                if subject.sneaking && modern { subject.shelter = shelter_for(&self.world, subject.at); }
                Some(subject)
            })
            .collect::<Vec<_>>();
        if players.is_empty() {
            pop.last_step = ms;
            return Ok(());
        }
        let mut contacts = HashMap::<i16, u8>::new();
        use ring::rand::{SecureRandom, SystemRandom};
        let mut seed = [0; 8];
        SystemRandom::new().fill(&mut seed).map_err(|_| io::Error::other("population random source"))?;
        let mut rng = climate::WeatherRandom::seeded(i64::from_be_bytes(seed));
        let mut next = pop.actors.clone();
        let inactive = pop.activity.and_then(|a| a.inactive(&self.world.clock, &self.climate.script));
        let fog = self.climate.script.iter().find_map(|&(name, value)| (name == "FogIntensity").then_some(value)).unwrap_or(0.);
        let weather = self.climate.conditions;
        let elapsed = ms.saturating_sub(pop.last_step) as f32 * 0.048 * f32::from(self.world.clock.speed());
        let mut occupied = next.iter().map(|z| z.tile).collect::<HashSet<_>>();
        occupied.extend(players.iter().map(|p| p.at));
        for z in &mut next {
            if let Some(value) = inactive { z.inactive = value; }
            let rain = weather.map_or(0., |w| w.rain);
            let hearing = z.senses.hearing_multiplier(rain, fog);
            z.observe_players(&self.world, &mut players, weather, fog, modern, elapsed, &mut rng);
            z.listen(&self.world, pop, ms, hearing, elapsed);
            z.idle(&self.world, &occupied, rain, elapsed, &mut rng);
        }
        // Group membership, spread timers and the candidate routes remain provisional until the save.
        let mut rally = pop.rally.clone();
        rally.plan_rally(&self.world, &mut next, rules.rally, elapsed, &occupied, &mut rng);
        let targets = paths(&self.world.app, next.iter().filter(|z| z.target >= 0).filter_map(Zombie::goal));
        let sounds = paths(&self.world.app, next.iter().filter_map(|z| z.sound_goal));
        // The small idle routes cannot consume the pursuit or hearing budgets.
        let idle = paths(&self.world.app, next.iter().filter(|z| z.wander.is_some()).filter_map(Zombie::goal));
        let routes = |z: &Zombie| {
            if z.target >= 0 { &targets } else if z.sound_goal.is_some() { &sounds } else { &idle }
        };
        let mut moves = Vec::with_capacity(next.len());
        for z in &mut next {
            z.path_next = None;
            z.state = 0;
            let Some((goal, radius)) = z.goal() else { continue };
            let field = routes(z);
            let Some(route) = field.get(&(goal, z.tile)) else { continue };
            if route.dist > radius { continue; }
            if z.target >= 0 && z.unseen < 1. && route.dist <= 1
                && players.iter().any(|p| p.at == goal && p.online == z.target) {
                let count = contacts.entry(z.target).or_default();
                *count = count.saturating_add(1);
                z.state = 10; // Attack
                if let Some(dir) = route.dir {
                    let (dx, dy) = dir.delta();
                    z.angle = (dy as f32).atan2(dx as f32);
                }
                continue;
            }
            let Some(dir) = route.dir else {
                continue;
            };
            let (dx, dy) = dir.delta();
            z.angle = (dy as f32).atan2(dx as f32);
            let dest = (z.tile.0 + dx, z.tile.1 + dy, z.tile.2);
            if occupied.contains(&dest)
                || players.iter().any(|p| p.at == dest)
                || position(dest).is_err()
                || self.world.app.world().standing_z(dest) != dest.2 as f32
            {
                continue;
            }
            if let Some(tile) = self.world.app.plan_npc_step(z.actor, z.tile, dir) {
                if tile != dest { return Err(invalid()); }
                moves.push((z.actor, dir, tile));
                occupied.remove(&z.tile);
                occupied.insert(tile);
                z.tile = tile;
                z.state = 1;
            }
        }
        occupied.extend(players.iter().map(|p| p.at));
        for z in &mut next {
            if z.state != 1 { continue; }
            let field = routes(z);
            if let Some((goal, _)) = z.goal()
                && let Some(&r) = field.get(&(goal, z.tile)) {
                z.predict_leg(&self.world.app, &occupied, r);
            }
        }
        let image = Population::image(next.iter().map(|z| z.tile));
        pop.save
            .as_mut()
            .unwrap()
            .save(self.world.app.store(), image)?;
        // step_npc publishes to the observer history. The snapshot,
        // including earlier reservations and vacated tiles, is now
        // durable and no terrain or actor mutation intervened.
        for (actor, dir, expected) in moves {
            if self.world.app.step_npc(actor, dir) != Some(expected) {
                return Err(invalid());
            }
        }
        pop.actors = next;
        pop.rally = rally;
        for player in players {
            self.survival.apply_sighting(player, ms, elapsed, &mut rng);
        }
        for z in &pop.actors {
            if z.state == 1 {
                let gait = z.walks[usize::from(z.inactive)];
                self.survival.zombie_step(gait.kind == 1);
            }
        }
        pop.last_step = ms;
        pop.noises.retain(|n| n.until > ms);
        pop.footsteps.clear();
        // Count committed simulation work, including stationary actors.
        pop.completed_cycles = pop.completed_cycles.saturating_add(1);
        pop.actor_updates = pop.actor_updates.saturating_add(pop.actors.len() as u64);
        for i in 0..self.live.len() {
            if let Some(id) = self.live[i].active()
                && let Some(&near) = contacts.get(&id.online())
                && self.fleet.occupied(self.live[i].link).is_none()
            {
                self.survival.contact(id.owner, near, ms);
            }
            self.send_population(i, None);
        }
        Ok(())
    }
    // Authoritative melee target checks. None means the actor id is stale;
    // Some(false) means it exists but is outside the weapon's reach.
    pub(super) fn zombie_reach(&self, id: i16, pos: Position) -> Option<bool> {
        let index = id.checked_sub(1)?;
        if index < 0 { return None; }
        let zombie = self.population.actors.get(index as usize)?;
        let (x, y, z) = pos.tile();
        Some(zombie.tile.2 == z
            && zombie.tile.0.abs_diff(x) <= 2
            && zombie.tile.1.abs_diff(y) <= 2)
    }
    // Returns true when this hit killed the actor. Dead actors are removed
    // from the live simulation and their handle retired from the world.
    pub(super) fn damage_zombie(&mut self, id: i16, amount: f32) -> bool {
        if !amount.is_finite() || amount <= 0. { return false; }
        let Some(index) = id.checked_sub(1).filter(|&v| v >= 0) else { return false; };
        let index = index as usize;
        let Some(zombie) = self.population.actors.get_mut(index) else { return false; };
        zombie.health = (zombie.health - amount).max(0.);
        if zombie.health > 0. { return false; }
        let zombie = self.population.actors.remove(index);
        let _ = self.world.app.retire_actor(zombie.actor);
        true
    }
    pub(super) fn population_after_hit(&mut self, i: usize, _ms: u64) {
        let active: Vec<_> = self
            .live
            .iter()
            .enumerate()
            .filter_map(|(index, p)| p.active().map(|_| index))
            .collect();
        for index in active {
            if self.live[index].active().is_some() {
                self.send_population(index, None);
            }
        }
        let _ = i;
    }
    pub(super) fn forget_target(&mut self, online: i16) {
        self.population.footsteps.retain(|(id, _)| *id != online);
        for z in &mut self.population.actors {
            if z.target == online {
                z.target = -1;
                z.last_seen = None;
                z.unseen = 100000.;
                z.bonus = 0.;
                z.state = 0;
                z.path_next = None;
                z.sound_goal = None;
                z.attraction_left = 0.;
                z.wander = None;
                z.wander_delay = 0.;
            }
        }
    }
    pub(super) fn zombie_packet(&mut self, i: usize, kind: u8, b: &[u8], ms: u64) -> bool {
        if self.live[i].active().is_none() {
            return false;
        }
        let [hi, lo, tail @ ..] = b else {
            return false;
        };
        let count = u16::from_be_bytes([*hi, *lo]) as usize;
        // We have not delegated any actors; never install a client simulation.
        if kind != 51 {
            return count == 0 && tail.is_empty();
        }
        if count > 256 || tail.len() != count * 2 {
            return false;
        }
        if ms >= self.live[i].next_population {
            self.live[i].next_population = ms.saturating_add(500);
            let requested = tail
                .chunks_exact(2)
                .map(|b| i16::from_be_bytes([b[0], b[1]]))
                .collect();
            self.send_population(i, Some(&requested));
        }
        true
    }
    pub(super) fn send_population(&mut self, i: usize, requested: Option<&BTreeSet<i16>>) {
        let Some((_, pos, width)) = self.world.viewer(&self.live[i]) else {
            return;
        };
        let neighbors = self.live.iter().enumerate().any(|(j, p)| {
            i != j
                && self
                    .world
                    .viewer(p)
                    .is_some_and(|(_, other, _)| pos.relevant(other, width))
        });
        let p = &mut self.live[i];
        let mut visible = BTreeSet::new();
        let mut update = Vec::new();
        for (n, z) in self.population.actors.iter().enumerate() {
            let id = n as i16 + 1;
            if position(z.tile).is_ok_and(|at| pos.relevant(at, width)) {
                visible.insert(id);
                if !p.zombies.contains(&id) || requested.is_none_or(|set| set.contains(&id)) {
                    update.push((id, z));
                }
            }
        }
        let removed = p.zombies.difference(&visible).copied().collect::<Vec<_>>();
        if !removed.is_empty() {
            let mut out = crate::server::network_frame::PacketKind::ZombieDeleteOnClient.start_packet();
            out.extend((removed.len() as u16).to_be_bytes());
            for id in removed {
                out.extend(id.to_be_bytes());
            }
            p.notify(out);
        }
        p.zombies = visible;
        for batch in update.chunks(24) {
            let mut out = crate::server::network_frame::PacketKind::ZombieSynchronizationReliable.start_packet();
            out.push(u8::from(neighbors));
            out.extend((batch.len() as u16).to_be_bytes());
            for (id, z) in batch {
                z.write(*id, &mut out);
            }
            p.notify(out);
        }
    }
}
