//! Stock procedural predicates use the whole object stack on the target
//! square, or a same-storey search over the room's bounding rectangle.
use super::*;
use std::collections::{BTreeSet, HashSet};

type Tile = (i32, i32, i32);
pub(super) enum Force {
    Building(Vec<Label>),
    Zones(Vec<Label>),
    Square(Vec<u32>),
    Contents(Vec<u32>),
}
#[derive(Default)]
pub(in crate::server::inventory) struct Features {
    squares: HashMap<Tile, Vec<u32>>,
    contents: HashMap<(u32, i32), BTreeSet<(i32, i32)>>,
}
impl Picker {
    // Noninteractive pages can still contribute decorations to a room-wide
    // predicate. Ask the terrain importer to retain only those sprite hits.
    pub(in crate::server) fn room_decor(&self) -> HashSet<u32> {
        let mut ids = HashSet::new();
        for source in self.rooms.values().flat_map(|r| r.containers.values()) {
            if let Source::Procedural(entries) = source {
                for entry in entries {
                    if let Some(Force::Contents(sprites)) = &entry.force {
                        ids.extend(sprites.iter().copied());
                    }
                }
            }
        }
        ids
    }
    pub(in crate::server::inventory) fn features(&self, map: &Map) -> io::Result<Features> {
        let mut data = Features::default();
        if !self.tiles {
            return Ok(data);
        }
        let mut squares = HashSet::new();
        let contents = self.room_decor();
        for room in self.rooms.values() {
            for source in room.containers.values() {
                let Source::Procedural(entries) = source else {
                    continue;
                };
                for entry in entries {
                    if let Some(Force::Square(ids)) = entry.fallback.as_ref().or(entry.force.as_ref()) {
                        squares.extend(ids.iter().copied());
                    }
                }
            }
        }
        let mut budget = 262_144usize;
        map.visit_loot_sprites(|tile @ (x, y, z), sprite| {
            if budget == 0 {
                return;
            }
            if squares.contains(&sprite) {
                data.squares.entry(tile).or_default().push(sprite);
                budget -= 1;
            }
            if contents.contains(&sprite) {
                data.contents.entry((sprite, z)).or_default().insert((x, y));
                budget = budget.saturating_sub(1);
            }
        })?;
        if budget == 0 {
            return Err(io::Error::other("loot sprite directory full"));
        }
        Ok(data)
    }
}
impl Choice {
    pub(super) fn active_force(&self, site: Site, geometry: &terrain::RoomGeometry) -> Option<&Force> {
        // Only the availability of the room search selects the
        // secondary predicate. A valid search with zero hits
        // does not fall through to tiles, zones or rooms.
        if let Some(fallback) = &self.fallback
            && site.room.and_then(|id| geometry.search_bounds(id)).is_none()
        {
            return Some(fallback);
        }
        self.force.as_ref()
    }
}
impl Force {
    pub(super) fn matches(
        &self,
        site: Site,
        rooms: &terrain::RoomGeometry,
        data: &Features,
        geography: &geography::Geography,
        below_max: bool,
    ) -> bool {
        match self {
            Self::Zones(names) => below_max && geography.in_zone(site.tile, names),
            Self::Building(names) => site.room.is_some_and(|id| {
                names
                    .iter()
                    .any(|&name| rooms.building_contains(id, geography.config.resolve(name)))
            }),
            Self::Square(ids) => data
                .squares
                .get(&site.tile)
                .is_some_and(|sprites| sprites.iter().any(|s| ids.contains(s))),
            Self::Contents(ids) => {
                let Some((x, y, x2, y2)) = site.room.and_then(|id| rooms.search_bounds(id)) else {
                    return false;
                };
                ids.iter().any(|id| {
                    data.contents
                        .get(&(*id, site.tile.2))
                        .is_some_and(|coords| {
                            coords
                                .range((x, y)..(x2, i32::MIN))
                                .any(|&(_, sy)| (y..y2).contains(&sy))
                        })
                })
            }
        }
    }
}
