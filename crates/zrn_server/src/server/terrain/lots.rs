//! Optional private LOTP v1 cells. Read-only source ranges, never generated
//! saves. Unsupported square stacks make the entire chunk unavailable.
mod bake;
pub use bake::prepare_terrain;
mod buildings;
mod import;
mod levels;
mod regions;
use super::{Arc, Chunk, Coord, Data, Map, Pager, compress_to_vec_zlib, io, raw};
use crate::world::{Direction, World};
pub(in crate::server) use buildings::RoomGeometry;
use ring::digest::{Context, SHA256};
use std::{collections::BTreeMap, io::Read, path::Path};

// Each group of eight needs one free 26-bit opening bank. Even if
// every cell occupies a distinct ground bank, 24 leave at least eight.
const SOURCE_CELLS: usize = 24;

fn bad() -> io::Error {
    io::Error::other("invalid or unsupported private LOTP cell")
}
fn number(input: &mut &[u8]) -> io::Result<i32> {
    let (a, b) = input.split_at_checked(4).ok_or_else(bad)?;
    *input = b;
    Ok(i32::from_le_bytes(a.try_into().unwrap()))
}
// Audited non-solid exterior layers in newtiledefinitions.tiles, build 42.22.2.
// Do not treat a missing sprite, tree or piece of furniture as walkable grass.
pub(super) fn allowed(sprite: u32, floor: bool) -> bool {
    let sheet = sprite / 1024 + 1;
    let n = sprite % 1024;
    if floor {
        return matches!(sheet, 125 | 126)
            && n < 112
            && matches!(n % 16, 0 | 5 | 6 | 7)
            && !(sheet == 126 && n < 32 && n % 16 >= 6);
    }
    match sheet {
        125 => n < 128 && (n >= 112 || !matches!(n % 16, 0 | 5 | 6 | 7)),
        126 => n < 112 && matches!(n%16,1..=4|8..=11),
        155 => n < 63 && !matches!(n, 28..=31 | 47 | 55),
        59 => n < 90 && !matches!(n, 43 | 45..=47 | 86 | 87),
        67 => matches!(n,0..=5|8..=14),
        138 => n < 72 && n % 8 < 6,
        64 => n <= 38 || (40..=49).contains(&n),
        68 => n <= 6 || (8..=46).contains(&n),
        _ => false,
    }
}
const JUMBO: u32 = 7 * 512 * 512 + 6144;
fn tree(sprite: u32) -> Option<[u8; 2]> {
    match sprite {
        JUMBO => Some([3, 16]),
        71688..=71691 | 71693..=71695 | 71697 => Some([1, 4]),
        _ => None,
    }
}
fn sprite(name: &str) -> Option<u32> {
    let (base, num) = name.rsplit_once('_')?;
    let n = num.parse::<u32>().ok()?;
    let sheet = match base {
        "blends_natural_01" => 125,
        "blends_street_01" => 126,
        "blends_grassoverlays_01" => 138,
        "street_trafficlines_01" => 64,
        "vegetation_groundcover_01" => 68,
        "vegetation_foliage_01" => 67,
        "vegetation_trees_01" => 71,
        "jumbo_tree_01" if n == 0 => return Some(JUMBO),
        "street_curbs_01" => 155,
        "overlay_grime_floor_01" => 59,
        _ => return None,
    };
    if n >= 1024 {
        return None;
    }
    Some((sheet - 1) * 1024 + n)
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Climbing {
    exterior: u64,
    tall: [u64; 2],
}
struct Generated {
    levels: levels::Packed,
    landings: super::ground::Landings,
    state: Box<[u8]>,
    climbing: Climbing,
    bytes: Vec<u8>,
    fixtures: Option<u32>,
    crc: u32,
    walk: u64,
    walls: [u64; 2],
}
struct Header {
    cell: Option<buildings::Cell>,
    tiles: Vec<Option<u32>>,
    min: i32,
    max: i32,
}
impl Header {
    fn parse(mut input: &[u8]) -> io::Result<Self> {
        input = input.strip_prefix(b"LOTH\x01\0\0\0").ok_or_else(bad)?;
        let n = number(&mut input)?;
        if !(1..=65536).contains(&n) {
            return Err(bad());
        }
        let mut tiles = Vec::new();
        for _ in 0..n {
            let at = input
                .iter()
                .take(256)
                .position(|&b| b == 10)
                .ok_or_else(bad)?;
            tiles.push(sprite(
                std::str::from_utf8(&input[..at]).map_err(|_| bad())?.trim(),
            ));
            input = &input[at + 1..];
        }
        if number(&mut input)? != 8 || number(&mut input)? != 8 {
            return Err(bad());
        }
        let min = number(&mut input)?;
        let max = number(&mut input)?;
        if !(-32..=0).contains(&min) || !(0..=31).contains(&max) {
            return Err(bad());
        }
        Ok(Self {
            tiles,
            min,
            max,
            cell: None,
        })
    }
    fn page(&self, index: usize, b: &[u8]) -> io::Result<Option<Generated>> {
        match (self.generate(b)?, &self.cell) {
            (None, Some(cell)) => cell.generate(self, index, b),
            (Some(mut page), Some(cell)) => {
                for sq in 0..64 {
                    if page.walk & (1 << sq) != 0 && cell.exterior(index, sq % 8, sq / 8) {
                        page.climbing.exterior |= 1 << sq;
                    }
                }
                Ok(Some(page))
            }
            (result, _) => Ok(result),
        }
    }
    fn generate(&self, mut input: &[u8]) -> io::Result<Option<Generated>> {
        let mut walk = u64::MAX;
        let mut raw = vec![0; 36];
        raw[4] = 251;
        raw[17..22].copy_from_slice(&[0, 15, 0, 1, 31]);
        let end = (self.max - self.min + 1) * 64;
        let mut pos = 0;
        let mut eligible = true;
        while pos < end {
            let count = number(&mut input)?;
            if count == -1 {
                let skipped = number(&mut input)?;
                if !(1..=end - pos).contains(&skipped) {
                    return Err(bad());
                }
                if pos < 64 * (1 - self.min) && pos + skipped > -64 * self.min {
                    eligible = false;
                }
                pos += skipped;
                continue;
            }
            if !(0..=129).contains(&count) {
                return Err(bad());
            }
            let ground = pos / 64 + self.min == 0;
            pos += 1;
            if count <= 1 {
                eligible &= !ground;
                continue;
            }
            let room = number(&mut input)?;
            eligible &= ground && room == -1 && count <= 9;
            raw.extend((1u64 << 32).to_be_bytes());
            raw.push(0); // no erosion state
            match count - 1 {
                1 => raw.push(1),
                2 => raw.push(3),
                3 => raw.push(5),
                n => {
                    raw.push(9);
                    raw.extend((n as u16).to_be_bytes());
                }
            }
            let mut natural = false;
            let mut wooded = false;
            for slot in 0..count - 1 {
                let id = number(&mut input)?;
                let Some(tile) = *self.tiles.get(id as usize).ok_or_else(bad)? else {
                    eligible = false;
                    continue;
                };
                if slot == 0 {
                    natural = tile / 1024 == 124;
                }
                if let Some(payload) = tree(tile) {
                    eligible &= slot > 0 && natural && !wooded;
                    wooded = true;
                    // LOTP columns are x-major. Collision page bits are y-major.
                    let cell = (pos - 1) % 64;
                    walk &= !(1u64 << (cell / 8 + (cell % 8) * 8));
                    raw.extend([0, 1, 28]);
                    raw.extend(tile.to_be_bytes());
                    raw.push(0);
                    raw.extend(payload);
                } else {
                    eligible &= allowed(tile, slot == 0);
                    raw.extend([0, 1, 0]);
                    raw.extend(tile.to_be_bytes());
                    raw.push(0);
                }
            }
            raw.push(0);
        }
        if !input.is_empty() {
            return Err(bad());
        }
        if !eligible {
            return Ok(None);
        }
        Generated::finish(raw, walk, [0; 2], true).map(Some)
    }
}
impl Generated {
    fn finish(mut raw: Vec<u8>, walk: u64, walls: [u64; 2], plain: bool) -> io::Result<Self> {
        // Empty erosion, generator, vehicle and spawned-room lists, no loot tick.
        raw.extend([0, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0]);
        if raw.len() > crate::chunk_record::MAX_RAW_LEN as usize {
            return Err(bad());
        }
        let len = raw.len() as u32;
        crate::server::terrain::seal_chunk(&mut raw);
        let directory = raw::index(&raw)?;
        if plain && directory.plain_ground != walk {
            return Err(bad());
        }
        let crc = crc32fast::hash(&raw);
        Ok(Self {
            levels: levels::Packed::default(),
            landings: super::ground::Landings::compile(&raw, &directory),
            state: super::objects::generate(&raw, &directory)?,
            climbing: Climbing::default(),
            bytes: compress_to_vec_zlib(&raw, 1),
            fixtures: (!plain
                && directory.objects.iter().any(|o| {
                    o.storage.is_some() || o.appliance != 0 || matches!(o.class, 8 | 17 | 26 | 29)
                }))
            .then_some(len),
            crc,
            walk,
            walls,
        })
    }
}
pub(super) struct Recipe {
    levels: levels::Packed,
    pub(super) landings: super::ground::Landings,
    climbing: Climbing,
    region: Arc<regions::Region>,
    index: usize,
    walls: [u64; 2],
    source: Data,
    pub len: usize,
    pub state_len: usize,
    fixtures: Option<u32>,
    walk: u64,
    crc: u32,
}
impl Recipe {
    fn wall(&self, sq: i32, dir: Direction) -> bool {
        match dir {
            Direction::North => self.walls[0] & (1u64 << sq) != 0,
            Direction::West => self.walls[1] & (1u64 << sq) != 0,
            _ => false,
        }
    }
    pub fn load(&self) -> io::Result<Arc<[u8]>> {
        Ok(self.restore()?.original)
    }
    pub(super) fn restore(&self) -> io::Result<super::Loaded> {
        let header = self.region.header()?;
        self.restore_with(&header)
    }
    fn restore_with(&self, header: &Header) -> io::Result<super::Loaded> {
        let Generated {
            levels,
            landings,
            state,
            bytes,
            crc,
            walk,
            walls,
            fixtures,
            climbing,
        } = header
            .page(self.index, &self.source.load()?)?
            .ok_or_else(bad)?;
        if crc != self.crc
            || bytes.len() != self.len
            || state.len() != self.state_len
            || walk != self.walk
            || walls != self.walls
            || fixtures != self.fixtures
            || climbing != self.climbing
            || levels != self.levels
            || landings != self.landings
        {
            return Err(bad());
        }
        let original: Arc<[u8]> = bytes.into();
        Ok(super::Loaded {
            rendered_crc: None,
            current: original.clone(),
            original,
            state,
        })
    }
}
#[derive(Default)]
pub(in crate::server) struct Lots {
    pages: BTreeMap<Coord, Arc<Recipe>>,
    pub(in crate::server) tile_images: Vec<String>,
    folding: BTreeMap<u32, u8>,
    garages: BTreeMap<u32, u8>,
    floors: std::collections::BTreeSet<u32>,
    sources: Vec<(Coord, Pager)>,
    cache: Arc<regions::Cache>,
    identity: Option<[u8; 32]>,
    prepared: Option<bake::Inputs>,
}
impl Lots {
    pub(in crate::server) fn discard_cached_sources(&self) {
        self.cache.trim(&[]);
        for (_, source) in &self.sources {
            source.clear();
        }
    }
    pub(in crate::server) fn trim(&self, centers: &[Coord]) {
        self.cache.trim(centers);
        for (coord, source) in &self.sources {
            if !regions::near(*coord, centers) {
                source.trim();
            }
        }
    }
    pub(in crate::server) fn identity(&self, world: [u8; 32]) -> [u8; 32] {
        self.identity.unwrap_or(world)
    }
    pub(in crate::server) fn load(dir: &Path, world: [u8; 32], terrain: &[u8]) -> io::Result<Self> {
        let path = dir.join("stock-lots").join("prepared-terrain.txt");
        if path.try_exists()? {
            return Self::load_prepared(dir, &path, world, terrain);
        }
        Self::load_inputs(dir, world, terrain, None)
    }
    fn load_inputs(
        dir: &Path,
        world: [u8; 32],
        terrain: &[u8],
        pins: Option<&bake::Cells>,
    ) -> io::Result<Self> {
        let dir = dir.join("stock-lots");
        if !dir.try_exists()? {
            return if pins.is_none() { Ok(Self::default()) } else { Err(bad()) };
        }
        let mut cells = Vec::new();
        for file in std::fs::read_dir(&dir)? {
            let path = file?.path();
            if path.extension().is_none_or(|s| s != "lotheader") {
                continue;
            }
            let stem = path.file_stem().and_then(|v| v.to_str()).ok_or_else(bad)?;
            let (x, y) = stem.split_once('_').ok_or_else(bad)?;
            let parse = |s: &str| {
                s.parse::<i32>()
                    .ok()
                    .filter(|n| (0..=127).contains(n) && n.to_string() == s)
                    .ok_or_else(bad)
            };
            cells.push((parse(x)?, parse(y)?));
            if cells.len() > SOURCE_CELLS {
                return Err(bad());
            }
        }
        if cells.is_empty() {
            return Err(bad());
        }
        cells.sort_unstable();
        if pins.is_some_and(|p| !p.keys().eq(cells.iter())) {
            return Err(bad());
        }
        let mut hash = Context::new(&SHA256);
        hash.update(b"rustoid-lot-v1");
        hash.update(&world);
        hash.update(terrain);
        let mut definitions =
            buildings::Definitions::load(&dir.join("newtiledefinitions.tiles"), &mut hash)?;
        let mut pages = BTreeMap::new();
        let mut sources = Vec::new();
        let read = |path: std::path::PathBuf, limit: u64| -> io::Result<_> {
            let mut file = std::fs::File::open(path)?;
            let mut v = Vec::new();
            (&mut file).take(limit + 1).read_to_end(&mut v)?;
            if v.len() > limit as usize {
                return Err(bad());
            }
            Ok((file, v))
        };
        let mut headers = Vec::new();
        // Preserve the earlier aggregate input limits as the directory grows.
        let mut header_budget = 32usize << 20;
        let mut source_budget = 256usize << 20;
        if definitions.is_some() && cells.len() > 1 {
            hash.update(b"shared-lot-rooms-v1");
        }
        for (cx, cy) in cells {
            let (file, h) = read(dir.join(format!("{cx}_{cy}.lotheader")), 4 << 20)?;
            if let Some(pins) = pins
                && crate::server::preparation::sha256(&h) != pins[&(cx, cy)].0
            {
                return Err(io::Error::other("lotheader SHA-256 mismatch"));
            }
            header_budget = header_budget.checked_sub(h.len()).ok_or_else(bad)?;
            // Only keep the bounded source bytes here, not every decoded
            // tile table and room index across all regions at once.
            headers.push(((cx, cy), file, h));
        }
        let floors = definitions
            .as_ref()
            .map(buildings::Definitions::floors)
            .unwrap_or_default();
        let garages = definitions
            .as_ref()
            .map(buildings::Definitions::garages)
            .unwrap_or_default();
        let folding = definitions
            .as_ref()
            .map(buildings::Definitions::folding)
            .unwrap_or_default();
        let tile_images=definitions.as_mut().map(|defs| std::mem::take(&mut defs.1)).unwrap_or_default();
        let rectangles = match &mut definitions {
            Some(defs) => defs.retain_headers(
                headers.iter().map(|(coord, _, h)| (*coord, h.as_slice())),
            )?,
            None => Vec::new(),
        };
        let definitions = definitions.map(Arc::new);
        let cache = Arc::new(regions::Cache::default());
        let mut room_budget = 1 << 20;
        for ((cx, cy), header_file, h) in headers {
            let mut header = Header::parse(&h)?;
            if let Some(defs) = &definitions {
                let (mut cell, _) = buildings::Cell::dictionary(&h, defs)?;
                cell.index_rooms((cx, cy), &rectangles, &mut room_budget)?;
                header.cell = Some(cell);
            }
            let (file, b) = read(dir.join(format!("world_{cx}_{cy}.lotpack")), 32 << 20)?;
            if let Some(pins) = pins
                && crate::server::preparation::sha256(&b) != pins[&(cx, cy)].1
            {
                return Err(io::Error::other("lotpack SHA-256 mismatch"));
            }
            source_budget = source_budget.checked_sub(b.len()).ok_or_else(bad)?;
            for n in [cx, cy, h.len() as i32, b.len() as i32] {
                hash.update(&n.to_le_bytes());
            }
            hash.update(&h);
            hash.update(&b);
            let region = Arc::new(regions::Region::new(
                (cx, cy),
                header_file,
                &h,
                &rectangles,
                definitions.clone(),
                cache.clone(),
            ));
            let pager = Pager::new(file);
            sources.push(((cx, cy), pager.clone()));
            pages.extend(import::compile(&header, (cx, cy), region, &pager, &b)?);
        }
        Ok(Self {
            pages,
            tile_images,
            floors,
            garages,
            folding,
            cache,
            sources,
            identity: Some(hash.finish().as_ref().try_into().unwrap()),
            prepared: None,
        })
    }
    pub(in crate::server) fn attach(&self, map: &mut Map, world: &mut World) -> io::Result<()> {
        if self.identity.is_none() {
            return Ok(());
        }
        map.2.folding.clone_from(&self.folding);
        map.2.garages.clone_from(&self.garages);
        map.2.floors.clone_from(&self.floors);
        let mut pending = self.pages.clone();
        let matching = self.prepared.is_some();
        if matching {
            // bind_prepared accepts only exact generated columns on a new
            // private image. Never admit a fallback column or add a seam.
            pending.retain(|coord, _| map.2.generated.contains(coord));
            if pending.is_empty() || pending.len() != map.2.generated.len() {
                return Err(bad());
            }
        } else {
            pending.retain(|coord, _| !map.0.contains_key(coord));
        }
        let mut seams = 0;
        let mut budget = 128usize << 20;
        // Group binding by source cell instead of alternating headers on
        // every x stripe. This also bounds the working set during wake.
        let mut order: Vec<_> = pending.iter().collect();
        order.sort_unstable_by_key(|&(&(wx, wy), r)| (wx / 32, wy / 32, r.index));
        let mut current = None;
        for (&(wx, wy), recipe) in order {
            let cell_coord = (wx / 32, wy / 32);
            if current.as_ref().is_none_or(|(c, _)| *c != cell_coord) {
                current = Some((cell_coord, recipe.region.header()?));
            }
            let header = &current.as_ref().unwrap().1;
            if let Some(cell) = &header.cell {
                cell.services(recipe.index, (wx, wy), &mut map.2.services);
                map.2.services.record_roofs((wx, wy), recipe.landings.roofs.iter().copied());
            }
            let mut mask = [0u8; 64];
            let mut seam_mask = [0u8; 64];
            if matching {
                mask = *map.2.masks.get(&(wx, wy)).ok_or_else(bad)?;
            } else {
                for dy in 0..8 {
                    for dx in 0..8 {
                        let (x, y) = (wx * 8 + dx, wy * 8 + dy);
                        if recipe.walk & (1u64 << (dx + 8 * dy)) == 0 {
                            continue;
                        }
                        for dir in [
                            Direction::North,
                            Direction::East,
                            Direction::South,
                            Direction::West,
                        ] {
                            let (mx, my) = dir.delta();
                            let (nx, ny) = (x + mx, y + my);
                            let sq = dx + dy * 8;
                            if matches!(dir, Direction::North | Direction::West)
                                && map.audit() != super::Audit::None
                            {
                                let axis = usize::from(dir == Direction::West);
                                let bit = 1u64 << sq;
                                let before = (nx.div_euclid(8), ny.div_euclid(8));
                                let other = 1u64 << (nx.rem_euclid(8) + 8 * ny.rem_euclid(8));
                                if recipe.climbing.tall[axis] & recipe.climbing.exterior & bit != 0
                                    && pending
                                        .get(&before)
                                        .is_some_and(|p| p.climbing.exterior & other != 0)
                                {
                                    map.2.tall.entry((wx, wy, 0)).or_default()[axis] |= bit;
                                }
                            }
                            if nx < 0 || ny < 0 || recipe.wall(sq, dir) {
                                continue;
                            }
                            let other = (nx / 8, ny / 8);
                            let sq = nx % 8 + ny % 8 * 8;
                            let neighbor = if other == (wx, wy) {
                                Some(recipe)
                            } else {
                                pending.get(&other)
                            };
                            if let Some(neighbor) = neighbor {
                                if neighbor.walk & (1u64 << sq) != 0
                                    && !neighbor.wall(sq, dir.opposite())
                                {
                                    mask[(dx + 8 * dy) as usize] |= 1 << dir.index();
                                }
                                continue;
                            }
                            // Only reopen a clipped, plain perimeter square which has
                            // all three other exits. Never bridge an interior wall.
                            if map
                                .2
                                .plain
                                .get(&other)
                                .is_some_and(|bits| bits & (1u64 << sq) != 0)
                                && world.edge_open(nx, ny, 0, dir.opposite()) == Some(false)
                                && [
                                    Direction::North,
                                    Direction::East,
                                    Direction::South,
                                    Direction::West,
                                ]
                                .into_iter()
                                .filter(|d| *d != dir.opposite())
                                .all(|d| world.edge_open(nx, ny, 0, d) == Some(true))
                            {
                                world.set_edge_open(nx, ny, 0, dir.opposite(), true);
                                seam_mask[(dx + 8 * dy) as usize] |= 1 << dir.index();
                                seams += 1;
                            }
                        }
                    }
                }
            }
            let coord = (wx, wy);
            let mut chunk = Chunk {
                data: Data::Generated(recipe.clone()),
                crc: recipe.crc,
                state: Box::default(),
                objects: Box::default(),
                overlay: None,
            };
            // A stitch is a walking permission, not evidence of a clear
            // fixture landing. Keep it out of geometry discovery masks.
            map.2.masks.insert(coord, mask);
            for (edges, seam) in mask.iter_mut().zip(seam_mask) {
                *edges |= seam;
            }
            if !matching {
                world.stage_stock_chunk(coord, 0, recipe.walk, &mask);
            }
            map.2.generated.insert(coord);
            if let Some(len) = recipe.fixtures {
                budget = budget.checked_sub(len as usize).ok_or_else(bad)?;
                let super::Loaded {
                    original, state, ..
                } = recipe.restore_with(header)?;
                let overlay = super::Overlay::load(&original, recipe.crc, len)?;
                chunk.state = state;
                chunk.objects = super::objects::index(&chunk.state)?;
                super::objects::bind(
                    &chunk.objects,
                    &chunk.state,
                    &overlay.base,
                    &overlay.directory,
                )?;
                if !chunk.state.is_empty() {
                    map.2.paged.insert(
                        coord,
                        super::Backing {
                            original: chunk.data.clone(),
                            // The authenticated recipe regenerates sparse state
                            // with the terrain, not a second resident snapshot.
                            state: None,
                            door_offsets: Vec::new(),
                        },
                    );
                }
                map.2
                    .backing
                    .insert(coord, (chunk.data.clone(), original.clone()));
                chunk.data = Data::Resident(original);
                chunk.overlay = Some(Box::new(overlay));
            }
            map.0.insert(coord, chunk);
        }
        levels::attach(&pending, world, map)?;
        if !matching && seams == 0 {
            return Err(io::Error::other(
                "no verified walkable LOTP connection to prepared terrain",
            ));
        }
        Ok(())
    }
}
