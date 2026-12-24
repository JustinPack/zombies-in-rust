//! Static bodies in prepared overlay chunks remain at the same square even
//! after their gear is removed. Count them once, separately from live actors.
use super::*;

type Tile = (i32, i32, i32);
type Level = ((i32, i32), i32);
type Building = Option<usize>;
const MAX_COUNT: u8 = 25;

fn level((x, y, z): Tile) -> Level {
    ((x.div_euclid(8), y.div_euclid(8)), z)
}

#[derive(Default)]
pub(super) struct Exposure {
    counts: HashMap<(Level, Building), u8>,
    rooms: HashMap<Level, Vec<(u64, Building)>>,
}

impl Simulation {
    // Run before Power takes the compact services directory. Without live
    // zombie exposure we only need to retain rooms around indoor bodies.
    pub(in crate::server) fn index_exposure(&mut self, map: &Map, rooms: &terrain::RoomGeometry) {
        if self.rules.decay == 1 {
            return;
        }
        let mut needed = std::collections::HashSet::new();
        let mut exposure = Exposure::default();
        for (tile, _, _) in map.corpses() {
            let building = match map.exposure_site(tile) {
                Some(Some(id)) => {
                    let Some(building) = rooms.room_building(id) else {
                        continue;
                    };
                    let ((x, y), z) = level(tile);
                    for dx in -1..=1 {
                        for dy in -1..=1 {
                            needed.insert(((x + dx, y + dy), z));
                        }
                    }
                    Some(building)
                }
                Some(None) => None,
                None => continue,
            };
            let count = exposure.counts.entry((level(tile), building)).or_default();
            *count = (*count + 1).min(MAX_COUNT);
        }
        if self.rules.zombies || !needed.is_empty() {
            for (chunk, z, masks) in map.exposure_floors() {
                if self.rules.zombies || needed.contains(&(chunk, z)) {
                    exposure.rooms.insert(
                        (chunk, z),
                        masks
                            .iter()
                            .map(|&(mask, id)| (mask, rooms.room_building(id)))
                            .collect(),
                    );
                }
            }
        }
        self.exposure = exposure;
    }
}
impl Exposure {
    // An unknown tile is distinct from a known outdoor square. An indoor
    // room with no building key cannot share an exposure group by accident.
    fn building(&self, world: &WorldHost<'_>, tile: Tile) -> Option<Building> {
        if !world.power.indoors(tile)? {
            return Some(None);
        }
        let bit = 1u64 << (tile.0.rem_euclid(8) + 8 * tile.1.rem_euclid(8));
        let (_, building) = self
            .rooms
            .get(&level(tile))?
            .iter()
            .rev()
            .find(|(mask, _)| *mask & bit != 0)?;
        building.map(Some)
    }
    fn count(&self, host: &Host<'_>, tile: Tile) -> u8 {
        let Some(group) = self.building(&host.world, tile) else {
            return 0;
        };
        let ((x, y), z) = level(tile);
        let mut count = 0u8;
        for dx in -1..=1 {
            for dy in -1..=1 {
                let neighbor = ((x + dx, y + dy), z);
                if let Some(&amount) = self.counts.get(&(neighbor, group)) {
                    count += amount;
                    if count >= MAX_COUNT {
                        return MAX_COUNT;
                    }
                }
            }
        }
        if host.survival.rules.zombies {
            // Stock centers this optional search on the origin of the
            // player's current chunk, not the exact player position.
            for other in host.population.occupied_tiles() {
                if other.2 == z
                    && other.0.abs_diff(x * 8) <= 12
                    && other.1.abs_diff(y * 8) <= 12
                    && self.building(&host.world, other) == Some(group)
                {
                    count += 1;
                    if count >= MAX_COUNT {
                        break;
                    }
                }
            }
        }
        count
    }
    pub(super) fn rate(
        &self, host: &Host<'_>, tile: Tile, traits: &progression::Progress, defense: f32,
    ) -> (f32, f32) {
        let rules = host.survival.rules;
        if rules.decay == 1 || !rules.zombies && self.counts.is_empty() {
            return (0., 0.);
        }
        let base = Simulation::base_sickness(i32::from(self.count(host, tile)), rules.decay);
        let susceptibility = if traits.has_trait("resilient") {
            0.75
        } else if traits.has_trait("pronetoillness") {
            1.25
        } else {
            1.
        };
        let unprotected = (1. - defense / 100.).max(0.);
        (base, base * unprotected * susceptibility)
    }
}
impl Simulation {
    pub(in crate::server) fn base_sickness(count: i32, decay: u8) -> f32 {
        let factor = match decay {
            2 => 0.01,
            3 => 0.07,
            4 => 0.11,
            5 => 1.,
            _ => return 0.,
        };
        0.0015 * factor * (count.clamp(5, i32::from(MAX_COUNT)) - 5) as f32
    }
}
