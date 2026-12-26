//! Bind furniture approaches and local exposure from temporary room
//! ownership masks. Keep level masks for ongoing supply queries.
use super::*;
use std::{collections::HashSet, io::Read, path::Path};
type Tile = (i32, i32, i32);
type Level = (Coord, i32);
#[derive(Default)]
struct Floor {
    inside: u64,
    derelict: u64,
    owners: Vec<(u64, u64)>,
}
#[derive(Default)]
pub(in crate::server) struct Services {
    known: HashSet<Coord>,
    floors: HashMap<Level, Floor>,
    roofs: HashMap<Level, u64>,
    rooms: Vec<RoomSpan>,
    // Stable stock room identity, indexed by the resident span ordinal.
    room_keys: Vec<u64>,
    exclusions: HashMap<Coord, [u64; 2]>,
}
// One retained entry per nonempty resolved mask on playable pages. The
// ordinal is local to this map; it is neither persisted nor sent on the wire.
struct RoomSpan {
    bits: u64,
    level: u32,
    ordinal_size: u32,
}
fn level_key(((x, y), z): Level) -> Option<u32> {
    if !(0..4096).contains(&x) || !(0..4096).contains(&y) || !(-32..32).contains(&z) {
        return None;
    }
    Some(((x << 18) | (y << 6) | (z + 32)) as u32)
}
fn locate((x, y, z): Tile) -> (Level, u64) {
    (
        ((x.div_euclid(8), y.div_euclid(8)), z),
        1u64 << (x.rem_euclid(8) + 8 * y.rem_euclid(8)),
    )
}
fn mask((x, y, w, h): (i32, i32, i32, i32)) -> u64 {
    let row = (1u64 << (x + w).clamp(0, 8)) - (1u64 << x.clamp(0, 8));
    (y.max(0)..(y + h).min(8)).fold(0, |v, n| v | (row << (n * 8)))
}
// Optional offline rectangle export. Never run a map's regions.lua on the host.
#[derive(Default)]
pub(in crate::server) struct Exclusions {
    cells: HashMap<Coord, [u64; 2]>,
    digest: Option<[u8; 32]>,
}
impl Exclusions {
    pub(in crate::server) fn load(base: &Path) -> io::Result<Self> {
        let path = base.join("stock-utilities.txt");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let bad = || io::Error::other("invalid utility exclusion export");
        let mut text = String::new();
        std::fs::File::open(path)?
            .take(262145)
            .read_to_string(&mut text)?;
        if text.len() > 262144 {
            return Err(bad());
        }
        let mut cells = HashMap::new();
        let mut budget = 65536usize;
        for line in text.lines() {
            let mut parts = line.split_ascii_whitespace();
            let kind = match parts.next() {
                Some("NoPower") => 1,
                Some("NoWater") => 2,
                Some("NoPowerOrWater") => 3,
                _ => return Err(bad()),
            };
            let mut n = || {
                parts
                    .next()?
                    .parse::<i32>()
                    .ok()
                    .filter(|v| (0..=32768).contains(v))
            };
            let (x, y, w, h) = (
                n().ok_or_else(bad)?,
                n().ok_or_else(bad)?,
                n().ok_or_else(bad)?,
                n().ok_or_else(bad)?,
            );
            if parts.next().is_some() || w == 0 || h == 0 || x + w > 32768 || y + h > 32768 {
                return Err(bad());
            }
            for cx in x / 8..=(x + w - 1) / 8 {
                for cy in y / 8..=(y + h - 1) / 8 {
                    budget = budget.checked_sub(1).ok_or_else(bad)?;
                    let bits = mask((x - 8 * cx, y - 8 * cy, w, h));
                    let entry = cells.entry((cx, cy)).or_insert([0; 2]);
                    if kind & 1 != 0 {
                        entry[0] |= bits;
                    }
                    if kind & 2 != 0 {
                        entry[1] |= bits;
                    }
                }
            }
        }
        if cells.is_empty() {
            return Err(bad());
        }
        Ok(Self {
            cells,
            digest: Some(
                digest(&SHA256, text.as_bytes())
                    .as_ref()
                    .try_into()
                    .unwrap(),
            ),
        })
    }
    pub(in crate::server) fn identity(&self, original: [u8; 32]) -> [u8; 32] {
        let Some(sha) = self.digest else {
            return original;
        };
        let mut hash = ring::digest::Context::new(&SHA256);
        hash.update(b"stock-utilities-v1");
        hash.update(&original);
        hash.update(&sha);
        hash.finish().as_ref().try_into().unwrap()
    }
}
impl Services {
    pub(in crate::server) fn room_key(&self, tile: Tile) -> Option<u64> {
        self.room_keys.get(self.room_span(tile)?.0 as usize).copied()
    }

    pub(in crate::server) fn room_span(&self, tile: Tile) -> Option<(u32, u8)> {
        let (level, bit) = locate(tile);
        let key = level_key(level)?;
        let at = self.rooms.partition_point(|span| span.level < key);
        let packed = self.rooms[at..].iter()
            .take_while(|span| span.level == key)
            .find(|span| span.bits & bit != 0)?.ordinal_size;
        Some((packed >> 7, (packed & 127) as u8))
    }
    // IsoGridSquare v251 persists haveRoof independently of room ownership
    // and walkability. Keep the covered bits from the authenticated square
    // directories even when the host discards their inflated pages.
    pub(super) fn record_roofs(&mut self, coord: Coord, squares: impl Iterator<Item = i16>) {
        for sq in squares.map(i32::from) {
            let mask = self.roofs.entry((coord, sq.div_euclid(64))).or_default();
            *mask |= 1 << sq.rem_euclid(64);
        }
    }
    pub(in crate::server) fn roofed(&self, tile: Tile) -> bool {
        let (level, bit) = locate(tile);
        self.roofs.get(&level).is_some_and(|m| *m & bit != 0)
    }
    pub(super) fn cover(&mut self, c: Coord) {
        self.known.insert(c);
    }
    pub(super) fn room(
        &mut self,
        c: Coord,
        z: i32,
        rect: (i32, i32, i32, i32),
        id: u64,
        derelict: bool,
    ) {
        let bits = mask(rect);
        if bits == 0 {
            return;
        }
        let f = self.floors.entry((c, z)).or_default();
        f.inside |= bits;
        f.derelict = (f.derelict & !bits) | if derelict { bits } else { 0 };
        f.owners.push((bits, id));
    }
    fn owner(&self, tile: Tile) -> Option<u64> {
        let (key, bit) = locate(tile);
        self.floors
            .get(&key)?
            .owners
            .iter()
            .rev()
            .find_map(|&(bits, id)| (bits & bit != 0).then_some(id))
    }
    pub(in crate::server) fn inside(&self, tile: Tile) -> Option<bool> {
        let (key, bit) = locate(tile);
        self.known
            .contains(&key.0)
            .then(|| self.floors.get(&key).is_some_and(|f| f.inside & bit != 0))
    }
    fn eligible(&self, tile: Tile, kind: usize) -> bool {
        let (key, bit) = locate(tile);
        self.floors.get(&key).is_none_or(|f| f.derelict & bit == 0)
            && self
                .exclusions
                .get(&key.0)
                .is_none_or(|v| v[kind] & bit == 0)
    }
    pub(in crate::server) fn water(&self, tile: Tile) -> bool {
        self.eligible(tile, 1) && self.inside(tile) == Some(true)
    }
    pub(in crate::server) fn grid(&self, tile: Tile) -> bool {
        self.eligible(tile, 0)
    }
    pub(in crate::server) fn appliance_grid(&self, tile: Tile) -> bool {
        let (x, y, z) = tile;
        self.grid(tile)
            && (self.inside(tile) != Some(false)
                || [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|&(a, b)| self.inside((x + a, y + b, z)) == Some(true)))
    }
}
impl Map {
    pub(in crate::server) fn bind_services(&mut self, rooms: &RoomGeometry, zones: &Exclusions) {
        rooms.services(&mut self.2.services);
        self.2.services.exclusions.clone_from(&zones.cells);
    }
    pub(in crate::server) fn take_services(&mut self) -> Services {
        let mut result = std::mem::take(&mut self.2.services);
        // IsoMetaChunk prefers the last room at overlapping coordinates.
        // Count the union once, saturating at the claustrophobia cutoff.
        let mut sizes = HashMap::<u64, u32>::new();
        for (level, floor) in &mut result.floors {
            let mut claimed = 0u64;
            for (bits, id) in floor.owners.iter_mut().rev() {
                *bits &= !claimed;
                claimed |= *bits;
                if *bits != 0 {
                    let n = sizes.entry(*id).or_default();
                    *n = (*n + bits.count_ones()).min(70);
                }
            }
            if !self.0.contains_key(&level.0) || !result.known.contains(&level.0) {
                floor.owners = Vec::new();
            }
        }
        for (&level, floor) in &mut result.floors {
            let owners = std::mem::take(&mut floor.owners);
            let Some(level) = level_key(level) else { continue };
            for (bits, id) in owners {
                if bits != 0 {
                    // Only retain keys with playable coverage. The first
                    // tile assigns a one-based ordinal temporarily, so
                    // zero in the upper bits continues to mean unassigned.
                    let packed = sizes.get_mut(&id).expect("resolved room mask");
                    if *packed < 128 {
                        result.room_keys.push(id);
                        *packed |= (result.room_keys.len() as u32) << 7;
                    }
                    result.rooms.push(RoomSpan { bits, level, ordinal_size: *packed - 128 });
                }
            }
        }
        result.rooms.sort_unstable_by_key(|span| span.level);
        result.rooms.shrink_to_fit();
        result
    }
    pub(in crate::server) fn exposure_floors(
        &self,
    ) -> impl Iterator<Item = (Coord, i32, &[(u64, u64)])> {
        self.2.services.floors.iter().map(|(&(chunk, z), floor)| {
            (chunk, z, floor.owners.as_slice())
        })
    }
    pub(in crate::server) fn exposure_site(&self, tile: Tile) -> Option<Option<u64>> {
        if self.2.services.inside(tile)? {
            Some(Some(self.2.services.owner(tile)?))
        } else {
            Some(None)
        }
    }
    pub(in crate::server) fn corpses(&self) -> impl Iterator<Item = (Tile, raw::Corpse, &[u8])> {
        self.0
            .iter()
            .filter(|_| self.1 == Audit::Expanded || !self.2.storage_masks.is_empty())
            .filter_map(|(&xy, c)| Some((xy, c.overlay.as_ref()?)))
            .flat_map(|((cx,cy), o)| o.directory.corpses.iter().map(move |&c| {
                let n = i32::from(c.square);
                let sq = n.rem_euclid(64);
                ((cx * 8 + sq % 8, cy * 8 + sq / 8, n.div_euclid(64)), c, o.base.as_slice())
            }))
    }
    pub(in crate::server) fn furniture(
        &self,
    ) -> impl Iterator<Item = (Tile, raw::Object, &[u8], Vec<raw::Storage>)> {
        self.0
            .iter()
            .filter(|_| self.1 == Audit::Expanded || !self.2.storage_masks.is_empty())
            .filter_map(|(&coord, c)| Some((coord, c.overlay.as_ref()?)))
            .flat_map(|((cx, cy), o)| {
                o.directory
                    .objects
                    .iter()
                    .filter(|r| {
                        r.storage.is_some()
                            || o.directory
                                .storages
                                .contains_key(&(r.square, r.slot))
                            // Appliances (fridge/freezer/stove/microwave)
                            // register their sites through the cooling
                            // fallback in Storage::directory, which only
                            // runs for objects yielded here.
                            || r.appliance != 0
                    })
                    .map(move |&r| {
                        let n = i32::from(r.square);
                        let sq = n.rem_euclid(64);
                        (
                            (cx * 8 + sq % 8, cy * 8 + sq / 8, n.div_euclid(64)),
                            r,
                            o.base.as_slice(),
                            o.directory
                                .storages
                                .get(&(r.square, r.slot))
                                .cloned()
                                .unwrap_or_default(),
                        )
                    })
            })
    }
    pub(in crate::server) fn visit_surface_sprites(
        &self, (x, y, z): Tile, mut visit: impl FnMut(u32),
    ) -> Option<()> {
        let chunk = self.0.get(&(x.div_euclid(8), y.div_euclid(8)))?;
        let image = chunk.overlay.as_ref()?;
        if image.base.is_empty() { return None; }
        let offset = y.rem_euclid(8) * 8 + x.rem_euclid(8);
        let square = i16::try_from(i64::from(z) * 64 + i64::from(offset)).ok()?;
        image.directory.visit_selected_sprites(&image.base, Some(square), |_, id| visit(id))
    }
    pub(in crate::server) fn visit_loot_sprites(
        &self,
        mut visit: impl FnMut(Tile, u32),
    ) -> io::Result<()> {
        for &(tile, sprite) in &self.2.loot_decor {
            visit(tile, sprite);
        }
        for (&(cx, cy), chunk) in &self.0 {
            let Some(o) = &chunk.overlay else {
                continue;
            };
            if o.base.is_empty() {
                continue;
            }
            o.directory
                .visit_sprites(&o.base, |square, id| {
                    let n = i32::from(square);
                    let sq = n.rem_euclid(64);
                    visit((cx * 8 + sq % 8, cy * 8 + sq / 8, n.div_euclid(64)), id);
                })
                .ok_or_else(|| io::Error::other("invalid loot sprite extent"))?;
        }
        Ok(())
    }
    // Capture before take_services discards the transient room ownership masks.
    pub(in crate::server) fn furniture_room(&self, tile: Tile) -> Option<u64> {
        self.2.services.owner(tile)
    }
    pub(in crate::server) fn storage_faces(&self) -> impl Fn(Tile) -> Vec<Tile> + '_ {
        let original = (!self.2.storage_masks.is_empty()).then(|| Geometry {
            masks: self.2.storage_masks.clone(),
            ..Geometry::default()
        });
        move |tile| self.faces(tile, original.as_ref().unwrap_or(&self.2))
    }
    pub(in crate::server) fn machine_faces(&self, tile: Tile) -> Vec<Tile> {
        self.faces(tile, &self.2)
    }
    fn faces(&self, tile: Tile, geometry: &Geometry) -> Vec<Tile> {
        let (x, y, z) = tile;
        let room = self.2.services.owner(tile);
        [
            (0, 0, 0, 0),
            (1, 0, 2, 8),
            (-1, 0, 8, 2),
            (0, 1, 4, 1),
            (0, -1, 1, 4),
        ]
        .into_iter()
        .filter_map(|(dx, dy, forward, back)| {
            let face = (x + dx, y + dy, z);
            let dest = (face.0, face.1);
            let mask = geometry.floor_mask((x, y), z);
            (geometry.landing_at(dest, z)
                && (tile == face
                    || (mask & forward != 0 && geometry.floor_mask(dest, z) & back != 0)
                    || (mask == 0 && room.is_some() && room == self.2.services.owner(face))))
            .then_some(face)
        })
        .collect()
    }
}
