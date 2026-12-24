//! First exploration uses a frozen set of stock distribution tables. No Lua
//! handles survive compilation, and a request never supplies a distribution.
mod configurator;
mod draws;
pub(in crate::server) use draws::{adjusted_chance,install_draws};
mod features;
mod geography;
pub(super) use nesting::fixed_issue;
mod nesting;
mod overlays;
mod rules;
mod tables;
use super::*;
use configurator::{Configurator, Label};
pub(super) use features::Features;
use features::Force;
pub(super) use overlays::Style;
use ring::rand::{SecureRandom, SystemRandom};
use rules::Rules;
pub(in crate::server) use rules::reveal_recipes;
pub(in crate::server) use rules::literature_cooldown;
pub(in crate::server) use rules::{day_night_cycle, sandbox_values};
pub(super) use rules::{Attributes, Respawn, fridge_factor};
use std::collections::{BTreeMap, HashSet};

pub(in crate::server) struct Picker {
    rules: Rules,
    listed: HashSet<u16>,
    rooms: HashMap<Label, Room>,
    bags: HashMap<u16, std::sync::Arc<Distribution>>,
    script_bags: BTreeMap<String, std::sync::Arc<Distribution>>,
    script_procedures: BTreeMap<String, u16>,
    no_fill: Option<HashSet<String>>,
    geography: geography::Geography,
    overlays: overlays::Index,
    // Stable order by procedural name, not VM iteration order. Index 0 is
    // reserved for a direct table or a layer with no selection.
    lists: Vec<Distribution>,
    tiles: bool,
    script_tiles: HashMap<u32, (String, Vec<(String, String)>)>,
}
impl Picker {
    pub(in crate::server) fn script_tile(&self, id: u32) -> Option<(&str, &[(String, String)])> {
        let (name, props) = self.script_tiles.get(&id)?;
        Some((name, props))
    }
}
#[derive(Default)]
struct Room {
    shop: bool,
    fill_rand: i32,
    info: Vec<(String, String)>,
    shops: HashSet<Label>,
    containers: HashMap<Label, Source>,
}
enum Source {
    Direct(Box<Distribution>),
    Procedural(Box<[Choice]>),
}
struct Choice {
    id: u16,
    name: Box<str>,
    predicates: Box<[(&'static str, String)]>,
    weight_chance: i32,
    min: i32,
    max: i32,
    weight: i32,
    force: Option<Force>,
    fallback: Option<Force>,
    hash: u32,
}
struct Distribution {
    junk: Option<Roll>,
    regular: Roll,
    ignore_density: bool,
    fill_rand: u32,
}
pub(in crate::server) struct Roll {
    count: usize,
    items: Box<[Candidate]>,
    // Script inspection keeps ungated names/chances, while the
    // draw iterates only eligible, pre-priced candidates.
    script_items: Box<[(Box<str>, f32)]>,
    script_rolls: i32,
    no_auto_age: bool,
    default_inventory_loot: bool,
    ignore_density: bool,
    fill_rand: u32,
    stash_chance: i32,
    only_one: bool,
    shop: bool,
    trash: bool,
    worn: bool,
    rotten: bool,
    cook: bool,
    can_burn: bool,
    max_map: usize,
    bags: Option<std::sync::Arc<Roll>>,
}
struct Candidate {
    registry: u16,
    empty_alias: bool,
    threshold: f32,
    density: bool,
    capacity: u64,
    wear: bool,
}
#[derive(Clone, Copy)]
pub(super) enum Parent {
    Generated(usize),
    Original(i32),
}
pub(super) struct OriginalBag {
    pub id: i32,
    pub registry: u16,
    pub slots: usize,
    pub room: u64,
    pub maps: usize,
    pub max_size: u64,
    pub acceptance: definitions::Acceptance,
    pub remaining_tree: usize,
}
pub(super) struct Spawn {
    pub parent: Option<Parent>,
    pub registry: u16,
    pub condition: u8,
    pub issue: Option<i64>,
    pub recording: Option<i16>,
    pub appearance: Option<u8>,
    pub fluid: Option<i64>,
    pub alarm: Option<definitions::Alarm>,
    pub padlock: Option<i32>,
    pub radio: Option<i64>,
    pub uses: Option<i32>,
    pub age: f32,
    pub remaining: Option<Food>,
}
#[derive(Default)]
pub(super) struct Draw {
    pub lists: [u16; 2],
    pub items: Vec<Spawn>,
    pub bag_fills: Vec<(Parent, Option<std::sync::Arc<Roll>>)>,
    weight: u64,
}
pub(super) type Counts = HashMap<(u64, u16), i32>;
#[derive(Clone, Copy)]
pub(super) struct Site {
    pub tile: (i32, i32, i32),
    pub room: Option<u64>,
    pub kind: &'static str,
    pub intensity: u8,
}
impl Site {
    fn human_inventory(self) -> bool {
        matches!(self.kind, "inventorymale" | "inventoryfemale")
    }
}

// Uniform half-open bounds. Batch entropy so large item lists don't issue a
// system call per entry. Recovery never depends on the entropy stream.
pub(super) struct Random {
    source: SystemRandom,
    bytes: [u8; 1024],
    left: usize,
}
impl Random {
    pub(super) fn new() -> Self {
        Self {
            source: SystemRandom::new(),
            bytes: [0; 1024],
            left: 0,
        }
    }
    pub(super) fn below(&mut self, bound: u32) -> io::Result<u32> {
        if bound <= 1 {
            return Ok(0);
        }
        let skip = bound.wrapping_neg() % bound;
        loop {
            if self.left == 0 {
                self.source
                    .fill(&mut self.bytes)
                    .map_err(|_| io::Error::other("loot entropy unavailable"))?;
                self.left = self.bytes.len();
            }
            self.left -= 4;
            let n = u32::from_le_bytes(self.bytes[self.left..self.left + 4].try_into().unwrap());
            if n >= skip {
                return Ok(n % bound);
            }
        }
    }
}
// The reference uses >= on cumulative weights, so even the order of equal
// weights matters. Reproduce ordinary Java String HashMap bucket iteration
// with insertion order inside each chain, not randomized Rust hash order.
#[derive(Default)]
struct Pool {
    entries: Vec<(u16, u32, i32)>,
    buckets: u32,
}
impl Pool {
    fn put(&mut self, c: &Choice, weight: i32) {
        self.put_named(c.id, c.hash, weight);
    }
    fn put_named(&mut self, id: u16, hash: u32, weight: i32) {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.0 == id) {
            existing.2 = weight;
            return;
        }
        self.entries.push((id, hash, weight));
        if self.entries.len() * 4 > self.buckets as usize * 3 {
            self.buckets = (self.buckets * 2).max(16);
        }
    }
    fn weighted(mut self, rng: &mut Random) -> io::Result<u16> {
        if self.entries.is_empty() {
            return Ok(0);
        }
        self.entries.sort_by_key(|e| e.1 & (self.buckets - 1));
        // Even a single positive weight takes its draw. Java uses
        // signed int totals and an inclusive cumulative threshold.
        let total = self.entries.iter().fold(0i32, |sum, e| sum.wrapping_add(e.2));
        if total == -1 {
            return Ok(rng.choose_from(&self.entries)?.0);
        }
        let draw = rng.signed(total)?;
        let mut current = 0i32;
        for (id, _, weight) in self.entries {
            current = current.wrapping_add(weight);
            if current >= draw {
                return Ok(id);
            }
        }
        Ok(0)
    }
}
fn choose(
    choices: &[Choice],
    site: Site,
    geometry: &terrain::RoomGeometry,
    features: &Features,
    geography: &geography::Geography,
    counts: &Counts,
    prior: u16,
    rng: &mut Random,
) -> io::Result<u16> {
    let room = site.room;
    let mut forced = Pool::default();
    let mut normal = Pool::default();
    for c in choices {
        let used = room
            .and_then(|id| counts.get(&(id, c.id)))
            .copied()
            .unwrap_or(0)
            + i32::from(prior == c.id);
        if let Some(force) = c.active_force(site, geometry) {
            let below_max = room.is_none() || used < c.max;
            if force.matches(site, geometry, features, geography, below_max) {
                forced.entries.clear();
                forced.put(c, -1);
            }
            continue;
        }
        if room.is_some() && c.min == 1 && used == 0 {
            forced.put(c, c.weight);
        } else if room.is_none() || used < c.max {
            normal.put(c, c.weight);
        }
    }
    if forced.entries.is_empty() {
        normal.weighted(rng)
    } else {
        forced.weighted(rng)
    }
}
impl Picker {
    // The static-body importer only admits unexplored human visuals
    // without a persisted outfit. Java looks up "Outfit_" + null.
    fn corpse_outfit(&self) -> Option<&Source> {
        let config = &self.geography.config;
        let all = self.rooms.get(&config.lookup("all")?)?;
        all.containers.get(&config.lookup("Outfit_null")?)
    }
    fn corpse_bag_override(
        &self, defs: &Definitions, registry: u16,
    ) -> Option<std::sync::Arc<Roll>> {
        let Source::Direct(outfit) = self.corpse_outfit()? else {
            return None;
        };
        let d = defs.loot_definition(registry)?;
        if !d.simple || d.bag?.restricted || d.tagged("base:bagsfillexception") {
            return None;
        }
        outfit.regular.bags.clone()
    }
    pub(super) fn corpse_kind(&self, kind: &str) -> bool {
        let config = &self.geography.config;
        let Some(room) = config.lookup("all").and_then(|id| self.rooms.get(&id)) else {
            return false;
        };
        match self.corpse_outfit() {
            Some(Source::Procedural(_)) => return false,
            Some(Source::Direct(dist)) if !dist.regular.default_inventory_loot => return true,
            _ => {}
        }
        matches!(
            config.lookup(kind).and_then(|id| room.containers.get(&id)),
            Some(Source::Direct(_))
        )
    }
    fn layers<'a>(
        &'a self,
        geometry: &terrain::RoomGeometry,
        site: Site,
    ) -> (&'a Room, [Option<&'a Source>; 2]) {
        let generic = rules::allows_generic(site.kind);
        let config = &self.geography.config;
        let all = config.lookup("all").expect("required generic distribution");
        let other = config.lookup("other").expect("registered generic kind");
        let kind = config.lookup(site.kind);
        if site.human_inventory() {
            let room = &self.rooms[&all];
            let outfit = self.corpse_outfit();
            let inventory = match outfit {
                Some(Source::Direct(dist)) if !dist.regular.default_inventory_loot => None,
                _ => kind.and_then(|key| room.containers.get(&key)),
            };
            return (room, [outfit, inventory]);
        }
        let specific = site
            .room
            .and_then(|id| geometry.room_name(id))
            .and_then(|name| config.lookup(name))
            .and_then(|id| self.rooms.get(&id));
        let room = specific
            .filter(|r| {
                kind.is_some_and(|key| r.containers.contains_key(&key))
                    || r.containers.contains_key(&all)
                    || (generic && r.containers.contains_key(&other))
            })
            .unwrap_or(&self.rooms[&all]);
        (
            room,
            [
                room.containers.get(&all),
                kind.and_then(|key| room.containers.get(&key)).or_else(|| {
                    if generic {
                        room.containers.get(&other)
                    } else {
                        None
                    }
                }),
            ],
        )
    }
    pub(super) fn accepts_lists(
        &self,
        geometry: &terrain::RoomGeometry,
        site: Site,
        lists: [u16; 2],
    ) -> bool {
        self.layers(geometry, site)
            .1
            .into_iter()
            .zip(lists)
            .all(|(layer, id)| {
                if id == 0 {
                    return true;
                }
                let Some(Source::Procedural(entries)) = layer else {
                    return false;
                };
                entries.iter().any(|c| {
                    c.id == id
                        && match c.active_force(site, geometry) {
                            Some(Force::Zones(names)) => self.geography.in_zone(site.tile, names),
                            _ => true,
                        }
                })
            })
    }
    pub(super) fn fills_bag(&self, defs: &Definitions, registry: u16) -> bool {
        self.bags.contains_key(&registry) || self.corpse_bag_override(defs, registry).is_some()
    }
    pub(super) fn draw(
        &self,
        w: &WorldHost<'_>,
        site: Site,
        counts: &Counts,
        features: &Features,
        capacity: u64,
        limit: usize,
        slots: usize,
        previous: &[OriginalBag],
    ) -> io::Result<Draw> {
        let geometry = &w.pack.room_geometry;
        let (room, layers) = self.layers(geometry, site);
        let name = site
            .room
            .and_then(|id| geometry.room_name(id))
            .unwrap_or("all");
        let shop = !site.human_inventory() && self.shop_distribution(name, Some(site.kind));
        let direct_fill = site.human_inventory() || !self
            .no_fill
            .as_ref()
            .is_some_and(|rooms| rooms.contains(name));
        let mut attempt = nesting::Attempt::new(self, w, limit, site);
        let mut target = nesting::Target::site(capacity, slots);
        for bag in previous {
            attempt.original_bag(bag, capacity)?;
        }
        for (i, layer) in layers.into_iter().enumerate() {
            let Some(layer) = layer else {
                continue;
            };
            let dist = match layer {
                Source::Direct(d) => d.as_ref(),
                Source::Procedural(entries) => {
                    let id = choose(
                        entries,
                        site,
                        geometry,
                        features,
                        &self.geography,
                        counts,
                        attempt.result.lists[0],
                        &mut attempt.rng,
                    )?;
                    if id == 0 {
                        continue;
                    }
                    attempt.result.lists[i] = id;
                    &self.lists[usize::from(id) - 1]
                }
            };
            // Procedural selectors return before reading direct-table flags.
            let density = if matches!(layer, Source::Direct(_)) && dist.ignore_density {
                0.
            } else {
                let raw = self.site_intensity(site);
                self.rules.intensity(raw, &mut attempt.rng)?
            };
            for roll in dist.junk.iter().chain(std::iter::once(&dist.regular)) {
                attempt.run(
                    roll,
                    &mut target,
                    nesting::Context {
                        density,
                        shop: !site.human_inventory() && !roll.trash
                            && (shop || room.shop || roll.shop),
                        clear_bags: !roll.trash && shop,
                        fill: direct_fill || matches!(layer, Source::Procedural(_)),
                    },
                )?;
            }
        }
        Ok(attempt.result)
    }
}
impl Roll {
    fn spawn(
        &self,
        item: &Candidate,
        definition: &definitions::Definition,
        parent: Option<Parent>,
        shop: bool,
        laundry: bool,
        mut age: f32,
        rng: &mut Random,
    ) -> io::Result<Spawn> {
        let max = u32::from(definition.maximum);
        let mut condition = definition.maximum;
        let nested = parent.is_some();
        if item.wear {
            if self.trash {
                condition = 1;
            } else if nested || !shop && rng.below(100)? < 40 {
                condition = rng.inclusive(0, max as i32)?.max(1) as u8;
            }
            if self.worn {
                condition = if rng.below(100)? < 25 {
                    1
                } else {
                    (1 + rng.below(max)?.min(rng.below(max)?).min(rng.below(max)?)) as u8
                };
            }
        }
        let mut remaining = None;
        if let Some(mut meal) = definition.food {
            meal.age = if !nested && self.no_auto_age { 0. } else { age };
            let cookable = meal.oven && meal.cookable && meal.opening_recipe.is_none()
                && meal.bake_into.is_none();
            if !nested && cookable && (self.cook || self.can_burn) {
                let burnt = self.can_burn && rng.below(100)? < 25;
                meal.spawn_cooked(burnt);
                // The cooked branch explicitly applies auto-age
                // again, independently of the first draw's flag.
                if !burnt {
                    meal.age = age;
                }
            }
            let vermin = definition.tagged("base:vermin");
            for (enabled, trash) in [(self.trash, true), (self.worn, false)] {
                if !enabled || meal.canned && meal.cant_eat {
                    continue;
                }
                let mut burnt = false;
                if !vermin && cookable && !(trash && meal.canned)
                    && rng.below(100)? < if trash { 75 } else { 50 }
                {
                    burnt = rng.below(100)? >= 50;
                    meal.spawn_cooked(burnt);
                }
                let damage = if trash { 95 } else { 75 };
                let mut spoiled = false;
                if meal.stage() != 2 && meal.rotten < 1_000_000_000 && rng.below(100)? < damage {
                    meal.age = meal.rotten as f32;
                    spoiled = true;
                } else if meal.stage() == 0
                    && meal.fresh < 1_000_000_000
                    && rng.below(100)? < damage
                {
                    meal.age = meal.fresh as f32;
                    spoiled = true;
                }
                let gross = spoiled && !rng.one_in(2)?;
                if vermin || burnt || meal.dangerous_uncooked && !meal.cooked || gross {
                    continue;
                }
                let roll = rng.below(100)?;
                if (trash && roll == 0) || (!trash && roll >= 75) {
                    continue;
                }
                let points = (-meal.base).min(-meal.effective_hunger()) * 100. + 0.1;
                let share = if points >= 4. {
                    match (trash, rng.below(8)?) {
                        (true, 0) | (false, 0..=2) => 0.75,
                        (true, 1..=2) | (false, 3..=4) => 0.5,
                        _ => 0.25,
                    }
                } else if points >= 2. {
                    0.5
                } else {
                    continue;
                };
                meal = meal
                    .with_portion(meal.portion().map(|v| v * share), 1)
                    .ok_or_else(invalid)?;
                remaining = Some(meal);
            }
            if !nested && self.rotten && !(meal.canned && meal.cant_eat)
                && meal.rotten < 1_000_000_000 && meal.stage() != 2
            {
                if rng.below(100)? < 75 {
                    meal.age = meal.rotten as f32;
                } else if meal.stage() == 0 && rng.below(100)? < 95 {
                    meal.age = meal.fresh as f32;
                }
            }
            // Journal the raw age. Restoring the immutable cooked
            // origin must apply the callback exactly once.
            age = meal.age;
            if cookable && definition.tagged("base:spawncooked") {
                meal.spawn_cooked(false);
                meal.preserve_contents();
            }
            if remaining.is_some() || meal.cooked || meal.burnt {
                remaining = Some(meal);
            }
        } else {
            age = 0.;
        }
        Ok(Spawn {
            parent,
            registry: item.registry,
            issue: None,
            recording: None,
            appearance: definition.appearance_draw(rng)?,
            fluid: None,
            alarm: definitions::Alarm::random(definition, rng)?,
            padlock: definition.padlock_serial(rng)?,
            radio: definitions::Radio::draw(definition, rng)?,
            condition,
            uses: self.drain_uses(definition, nested, shop, laundry, rng)?,
            age,
            remaining,
        })
    }
}
