//! Optional structural lot compiler. Only the pinned tile definitions give
//! meaning to a sprite name. No saved world, Java or precomputed chunk table.
use super::*;
use std::collections::HashMap;
const DIGEST: [u8; 32] = [
    0x44, 0x24, 0xd4, 0x0d, 0xca, 0x19, 0xca, 0x4f, 0x19, 0x93, 0xfc, 0x32, 0xe0, 0xc4, 0x74, 0x6b,
    0xcb, 0xf2, 0x84, 0x04, 0x18, 0x11, 0xb0, 0xce, 0xb8, 0xcf, 0xea, 0x19, 0xc7, 0x4f, 0x08, 0xda,
];
fn line<'a>(bytes: &mut &'a [u8]) -> io::Result<&'a str> {
    let n = bytes
        .iter()
        .take(4096)
        .position(|&b| b == 10)
        .ok_or_else(bad)?;
    let s = std::str::from_utf8(&bytes[..n]).map_err(|_| bad())?;
    *bytes = &bytes[n + 1..];
    Ok(s.trim())
}
fn count(bytes: &mut &[u8], max: i32) -> io::Result<i32> {
    let n = number(bytes)?;
    if !(0..=max).contains(&n) {
        return Err(bad());
    }
    Ok(n)
}
#[derive(Default, Clone, Copy)]
struct Tile {
    id: u32,
    floor: bool,
    solid: bool,
    north: bool,
    west: bool,
    roof: bool,
    door: Option<bool>,
    window: Option<bool>,
    curtain: Option<bool>,
    appliance: Option<&'static str>,
    capacity: Option<u16>,
    freezer: bool,
    freezer_capacity: Option<u16>,
    double: u8,
    garage: u8,
    switch: bool,
    lamp: bool,
    rgb: [Option<u8>; 3],
    movable: bool,
    tree_size: u8,
    stair: Option<usize>,
    tall: [bool; 2],
    fence: [bool; 2],
    cant_climb: bool,
}
pub(super) struct Definitions(HashMap<String, Tile>, pub(super) Vec<String>);
impl Definitions {
    // The authenticated tile files are needed in full only during import.
    // Keep one shared dictionary for names actually present in these cells.
    pub(super) fn retain_headers<'a>(
        &mut self,
        headers: impl Iterator<Item = (Coord, &'a [u8])>,
    ) -> io::Result<Vec<Rect>> {
        // Scan room ownership and referenced definitions together. The full
        // decoded tile dictionary is built only for the current source cell.
        let mut names = std::collections::HashSet::new();
        let mut rectangles = Vec::new();
        for (coord, header) in headers {
            let mut bytes = header.strip_prefix(b"LOTH\x01\0\0\0").ok_or_else(bad)?;
            for _ in 0..count(&mut bytes, 65536)? {
                let name = line(&mut bytes)?;
                if self.0.contains_key(name) {
                    names.insert(name);
                }
            }
            let local = Cell::world_rectangles(bytes, coord)?;
            if rectangles.len() + local.len() > 262_144 {
                return Err(bad());
            }
            rectangles.extend(local);
        }
        self.0.retain(|s, _| names.contains(s.as_str()));
        self.0.shrink_to_fit();
        Ok(rectangles)
    }
    pub(super) fn floors(&self) -> std::collections::BTreeSet<u32> {
        self.0.values().filter(|t| t.floor).map(|t| t.id).collect()
    }
    pub(super) fn garages(&self) -> BTreeMap<u32, u8> {
        self.0
            .values()
            .filter(|t| (1..=6).contains(&t.garage))
            .map(|t| (t.id, t.garage))
            .collect()
    }
    pub(super) fn folding(&self) -> BTreeMap<u32, u8> {
        self.0
            .values()
            .filter(|t| (1..=8).contains(&t.double))
            .map(|t| (t.id, t.double))
            .collect()
    }
    pub(super) fn load(path: &Path, hash: &mut Context) -> io::Result<Option<Self>> {
        if !path.try_exists()? {
            return Ok(None);
        }
        let mut b = vec![];
        std::fs::File::open(path)?
            .take(4 << 20)
            .read_to_end(&mut b)?;
        if ring::digest::digest(&SHA256, &b).as_ref() != DIGEST {
            return Err(bad());
        }
        hash.update(b"architecture-v1");
        hash.update(&DIGEST);
        let mut defs = Self(HashMap::new(),Vec::new());
        defs.add(1, &b)?;
        // Same file ordinals and order as IsoWorld.LoadTileDefinitions.
        // Each optional source changes the enrollment identity, even when
        // it only supplies a handful of otherwise missing sprite names.
        for (file, name, pin) in [
            (
                2,
                "tiledefinitions_erosion.tiles",
                "b02fc044865be788f0980c1053b0bbff3429852a6ea58e185402869befa943e4",
            ),
            (
                6,
                "jumbo_trees_big.tiles",
                "a2e77617f4258e92aa3aca7daf3c52faaaa27ff1cd35aca91adfd7cc1044a445",
            ),
            (
                8,
                "jumbo_trees.tiles",
                "bef3781d01d28db1a5c59c5d3d0ec247826a3a34d6ce33b8f2d5ff9185246c29",
            ),
        ] {
            let extra = path.with_file_name(name);
            if !extra.try_exists()? {
                continue;
            }
            b.clear();
            std::fs::File::open(extra)?
                .take(128 << 10)
                .read_to_end(&mut b)?;
            let digest = ring::digest::digest(&SHA256, &b);
            if digest
                .as_ref()
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect::<String>()
                != pin
            {
                return Err(bad());
            }
            hash.update(&[file]);
            hash.update(digest.as_ref());
            defs.add(file, &b)?;
        }
        Ok(Some(defs))
    }
    fn add(&mut self, file: u8, b: &[u8]) -> io::Result<()> {
        self.add_with_properties(file, b, |_, _, _| {})
    }
    fn add_with_properties(
        &mut self,
        file: u8,
        b: &[u8],
        mut property: impl FnMut(u32, &str, &str),
    ) -> io::Result<()> {
        let mut bytes = b.strip_prefix(b"tdef\x01\0\0\0").ok_or_else(bad)?;
        let (base, stride) = if file == 1 {
            (0, 1024)
        } else {
            (1048576 + (i32::from(file) - 2) * 262144, 512)
        };
        for _ in 0..count(&mut bytes, stride)? {
            let name = line(&mut bytes)?;
            self.1.push(line(&mut bytes)?.to_owned());
            number(&mut bytes)?;
            number(&mut bytes)?;
            let sheet = count(&mut bytes, stride)?;
            if sheet == 0 {
                return Err(bad());
            }
            for n in 0..count(&mut bytes, stride)? {
                let mut t = Tile {
                    id: (base + (sheet - 1) * stride + n) as u32,
                    ..Tile::default()
                };
                for _ in 0..count(&mut bytes, 1024)? {
                    let k = line(&mut bytes)?;
                    let value = line(&mut bytes)?;
                    property(t.id, k, value);
                    match k {
                        "container" => {
                            t.appliance = match value {
                                "fridge" => Some("fridge"),
                                "freezer" => Some("freezer"),
                                "microwave" => Some("microwave"),
                                "stove" => Some("stove"),
                                "toaster" => Some("toaster"),
                                "coffeemaker" => Some("coffeemaker"),
                                "clothingwasher" => Some("clothingwasher"),
                                "clothingdryer" => Some("clothingdryer"),
                                _ => raw::storage_type(value.as_bytes()),
                            }
                        }
                        "ContainerCapacity" => t.capacity = value.parse().ok(),
                        "Freezer" => t.freezer = true,
                        "FreezerCapacity" => t.freezer_capacity = value.parse().ok(),
                        "solidfloor" => t.floor = true,
                        "BlockRain" => t.roof = true,
                        "CantClimb" => t.cant_climb = true,
                        "WallN" | "WallNTrans" | "collideN" | "HoppableN" | "TallHoppableN"
                        | "WindowN" => {
                            t.north = true;
                            t.tall[0] |= k == "TallHoppableN";
                            t.fence[0] |= k == "HoppableN";
                        }
                        "WallW" | "WallWTrans" | "collideW" | "HoppableW" | "TallHoppableW"
                        | "WindowW" => {
                            t.west = true;
                            t.tall[1] |= k == "TallHoppableW";
                            t.fence[1] |= k == "HoppableW";
                        }
                        "WallNW" | "WallNWTrans" => {
                            t.north = true;
                            t.west = true;
                        }
                        // WallSE is a cutaway corner, not a solid square.
                        "solid" | "solidtrans" | "water" => t.solid = true,
                        "tree" => {
                            t.solid = true;
                            t.tree_size = value.parse::<u8>().map_err(|_| bad())?.clamp(1, 8);
                        }
                        "doorN" | "doorW" => t.door = Some(k == "doorN"),
                        "windowN" | "windowW" => t.window = Some(k == "windowN"),
                        "curtainW" | "curtainE" | "curtainN" | "curtainS" => {
                            t.curtain = Some(matches!(k, "curtainN" | "curtainS"))
                        }
                        // The closed and folded sprite sets have distinct
                        // 1..4 and 5..8 member indices. Unknown values are
                        // still double panels, but confer no movement rights.
                        "DoubleDoor" => t.double = value.parse().unwrap_or(u8::MAX),
                        "GarageDoor" => t.garage = value.parse().unwrap_or(u8::MAX),
                        "lightswitch" if (34816..34824).contains(&t.id) => t.switch = true,
                        "lightswitch" => t.lamp = true,
                        "IsMoveAble" => t.movable = true,
                        "lightR" => t.rgb[0] = value.parse().ok(),
                        "lightG" => t.rgb[1] = value.parse().ok(),
                        "lightB" => t.rgb[2] = value.parse().ok(),
                        _ if k.starts_with("stairs") => {
                            t.stair = [
                                "stairsBN", "stairsMN", "stairsTN", "stairsBW", "stairsMW",
                                "stairsTW",
                            ]
                            .iter()
                            .position(|&s| s == k);
                            t.solid |= t.stair.is_none();
                        }
                        _ => (),
                    }
                }
                t.lamp &= t.movable
                    && t.rgb.iter().all(Option::is_some)
                    && crate::server::lamps::indoor(t.id);
                if let Some(north) = t.door.or(t.window) {
                    t.north |= north;
                    t.west |= !north;
                }
                self.0.insert(format!("{name}_{n}"), t);
            }
        }
        if !bytes.is_empty() {
            return Err(bad());
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub(super) struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    z: i32,
    id: u64,
    derelict: bool,
}
impl Rect {
    pub(super) fn owner(self) -> Coord {
        (((self.id >> 32) & 65535) as i32, (self.id >> 48) as i32)
    }
    pub(super) fn overlaps(self, (cx, cy): Coord) -> bool {
        self.x < cx * 256 + 256
            && self.x + self.w > cx * 256
            && self.y < cy * 256 + 256
            && self.y + self.h > cy * 256
    }
}
pub(super) struct Cell {
    tiles: Vec<Option<Tile>>,
    rooms: HashMap<(usize, i32), Vec<Rect>>,
}
impl Cell {
    pub(super) fn parse(
        b: &[u8],
        defs: &Definitions,
        coord: Coord,
    ) -> io::Result<(Self, Vec<Rect>)> {
        let (cell, tail) = Self::dictionary(b, defs)?;
        Ok((cell, Self::world_rectangles(tail, coord)?))
    }
    pub(super) fn dictionary<'a>(
        mut b: &'a [u8],
        defs: &Definitions,
    ) -> io::Result<(Self, &'a [u8])> {
        b = b.strip_prefix(b"LOTH\x01\0\0\0").ok_or_else(bad)?;
        let mut tiles = vec![];
        for _ in 0..count(&mut b, 65536)? {
            let name = line(&mut b)?;
            let t = defs.0.get(name).copied().or_else(|| {
                (name == "jumbo_tree_01_0").then_some(Tile {
                    id: JUMBO,
                    tree_size: 4,
                    solid: true,
                    ..Tile::default()
                })
            });
            tiles.push(t);
        }
        Ok((
            Self {
                tiles,
                rooms: HashMap::new(),
            },
            b,
        ))
    }
    fn world_rectangles(b: &[u8], (cx, cy): Coord) -> io::Result<Vec<Rect>> {
        // Header::parse validates the four dimensions before generation.
        let mut rects = Self::rectangles(b.get(16..).ok_or_else(bad)?, cx, cy)?;
        for r in &mut rects {
            r.x += cx * 256;
            r.y += cy * 256;
        }
        Ok(rects)
    }
    pub(super) fn cost(&self) -> usize {
        self.tiles.capacity() * size_of::<Option<Tile>>()
            + self.rooms.capacity() * size_of::<((usize, i32), Vec<Rect>)>()
            + self
                .rooms
                .values()
                .map(|v| v.capacity() * size_of::<Rect>())
                .sum::<usize>()
    }
    // IsoMetaGrid places owner-relative rectangles in world space. The
    // target chunk may be in another cell; its RoomID still names the owner.
    // Index once before generation so page faults need only one z bucket.
    pub(super) fn index_rooms(
        &mut self,
        (cx, cy): Coord,
        rects: &[Rect],
        budget: &mut usize,
    ) -> io::Result<()> {
        for mut r in rects.iter().copied() {
            r.x -= cx * 256;
            r.y -= cy * 256;
            let chunks = |p: i32, n: i32| p.max(0) / 8..((p + n).clamp(0, 256) + 7) / 8;
            for x in chunks(r.x, r.w) {
                for y in chunks(r.y, r.h) {
                    *budget = budget.checked_sub(1).ok_or_else(bad)?;
                    let bucket = self.rooms.entry(((x * 32 + y) as usize, r.z)).or_default();
                    if bucket.len() >= 256 {
                        return Err(bad());
                    }
                    bucket.push(r);
                }
            }
        }
        Ok(())
    }
    fn rectangles(b: &[u8], cx: i32, cy: i32) -> io::Result<Vec<Rect>> {
        Self::room_data(b, cx, cy, None)
    }
    fn room_data(
        mut b: &[u8],
        cx: i32,
        cy: i32,
        mut metadata: Option<&mut RoomData>,
    ) -> io::Result<Vec<Rect>> {
        let mut rooms = vec![];
        let cell_id = ((cy as u64) << 48) | ((cx as u64) << 32);
        let n = count(&mut b, 32768)?;
        for index in 0..n {
            let name = line(&mut b)?;
            let derelict = name.to_ascii_lowercase().contains("derelict");
            let z = number(&mut b)?;
            if !(-32..=31).contains(&z) {
                return Err(bad());
            }
            let id = cell_id | index as u64;
            if let Some(data) = metadata.as_deref_mut() {
                data.names.insert(id, name.to_owned());
            }
            for _ in 0..count(&mut b, 4096)? {
                let (x, y, w, h) = (
                    number(&mut b)?,
                    number(&mut b)?,
                    count(&mut b, 1024)?,
                    count(&mut b, 1024)?,
                );
                if x.abs_diff(0) > 1024
                    || y.abs_diff(0) > 1024
                    || w == 0
                    || h == 0
                    || rooms.len() >= 32768
                {
                    return Err(bad());
                }
                if name != "emptyoutside" {
                    rooms.push(Rect {
                        x,
                        y,
                        w,
                        h,
                        z,
                        id,
                        derelict,
                    });
                }
            }
            let objects = count(&mut b, 65536)? as usize;
            b = b.get(12 * objects..).ok_or_else(bad)?;
        }
        for local_index in 0..count(&mut b, 32768)? {
            let mut members = Vec::new();
            for _ in 0..count(&mut b, n)? {
                let index = count(&mut b, n - 1)?;
                if metadata.is_some() {
                    members.push(cell_id | index as u64);
                }
            }
            if let Some(data) = metadata.as_deref_mut() {
                let building = data.buildings.len();
                data.building_ids.push(cell_id | local_index as u64);
                for &room in &members {
                    data.building.insert(room, building);
                }
                data.buildings.push(members);
            }
        }
        if b.len() != 1024 {
            return Err(bad());
        }
        if let Some(data) = metadata {
            for (index, &density) in b.iter().enumerate() {
                data.intensity.insert(
                    (cx * 32 + index as i32 / 32, cy * 32 + index as i32 % 32),
                    density,
                );
            }
        }
        Ok(rooms)
    }
    pub(super) fn services(
        &self,
        index: usize,
        coord: Coord,
        services: &mut super::super::Services,
    ) {
        services.cover(coord);
        for z in -32..=31 {
            if let Some(bucket) = self.rooms.get(&(index, z)) {
                for r in bucket {
                    services.room(
                        coord,
                        z,
                        (
                            r.x - (index / 32 * 8) as i32,
                            r.y - (index % 32 * 8) as i32,
                            r.w,
                            r.h,
                        ),
                        r.id,
                        r.derelict,
                    );
                }
            }
        }
    }
    pub(super) fn exterior(&self, index: usize, dx: usize, dy: usize) -> bool {
        self.room(
            (index / 32 * 8 + dx) as i32,
            (index % 32 * 8 + dy) as i32,
            0,
        ) == u64::MAX
    }
    fn room(&self, x: i32, y: i32, z: i32) -> u64 {
        let index = ((x / 8) * 32 + y / 8) as usize;
        // IsoMetaChunk.getRoomAt prefers the last matching static room.
        self.rooms
            .get(&(index, z))
            .into_iter()
            .flatten()
            .rev()
            .find(|r| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y))
            .map_or(u64::MAX, |r| r.id)
    }
    pub(super) fn generate(
        &self,
        h: &Header,
        index: usize,
        mut b: &[u8],
    ) -> io::Result<Option<Generated>> {
        // LOTP is z/x/y. A network chunk is x/y, level mask, ascending z.
        let mut columns: [Vec<(i32, Vec<Tile>)>; 64] = std::array::from_fn(|_| vec![]);
        let mut p = 0;
        let end = 64 * (h.max - h.min + 1);
        while p < end {
            let n = number(&mut b)?;
            if n == -1 {
                let skip = count(&mut b, end - p)?;
                if skip == 0 {
                    return Err(bad());
                }
                p += skip;
                continue;
            }
            if !(0..=129).contains(&n) {
                return Err(bad());
            }
            if n > 1 {
                number(&mut b)?;
                let mut stack = Vec::new();
                for _ in 1..n {
                    let id = number(&mut b)?;
                    let Some(t) = *self.tiles.get(id as usize).ok_or_else(bad)? else {
                        return Ok(None);
                    };
                    stack.push(t);
                }
                columns[(p % 64) as usize].push((h.min + p / 64, stack));
            }
            p += 1;
        }
        if !b.is_empty() {
            return Err(bad());
        }
        let mut raw = vec![0; 36];
        raw[4] = 251;
        raw[17..22].copy_from_slice(&[0, 15, 0, 1, 31]);
        let (mut min, mut max) = (0i32, 0i32);
        let mut walk = 0;
        let mut walls = [0u64; 2];
        let mut climbing = Climbing::default();
        let mut floors = BTreeMap::<i32, levels::Level>::new();
        for (n, levels) in columns.into_iter().enumerate() {
            let (dx, dy) = (n / 8, n % 8);
            let bit = 1u64 << (dx + 8 * dy);
            let mask = levels
                .iter()
                .fold(0u64, |mask, (z, _)| mask | (1u64 << (z + 32)));
            if mask & (1u64 << 32) == 0 {
                return Ok(None);
            }
            raw.extend(mask.to_be_bytes());
            let roof = levels
                .iter()
                .rev()
                .find(|(_, s)| s.iter().any(|t| t.floor || t.roof))
                .map(|(z, _)| *z);
            for (z, stack) in levels {
                min = min.min(z);
                max = max.max(z);
                let floor = floors.entry(z).or_default();
                if stack.iter().any(|t| t.north) {
                    floor.walls[0] |= bit;
                }
                if stack.iter().any(|t| t.west) {
                    floor.walls[1] |= bit;
                }
                if !stack.iter().any(|t| t.solid) {
                    let mut stairs = stack.iter().filter_map(|t| t.stair);
                    if let Some(i) = stairs.next() {
                        if stairs.next().is_none() {
                            floor.steps[i] |= bit;
                        }
                    } else if stack.iter().any(|t| t.floor) {
                        floor.walk |= bit;
                    }
                }
                // A low fence is a blocked walking edge, not a gate. Bind
                // only a single static edge; the opposite floor is checked
                // after neighboring page recipes have also been compiled.
                if floor.walk & bit != 0 && !stack.iter().any(|t| t.cant_climb) {
                    for axis in 0..2 {
                        let mut edges = stack
                            .iter()
                            .filter(|t| if axis == 0 { t.north } else { t.west });
                        if let Some(t) = edges.next()
                            && edges.next().is_none()
                            && t.fence[axis]
                            && !t.tall[axis]
                            && t.window.is_none()
                            && t.door.is_none()
                        {
                            floor.fences[axis] |= bit;
                        }
                    }
                }
                if z == 0 {
                    walk = floor.walk;
                    walls = floor.walls;
                }
                // Both sides need clear open sky and a real walkable floor at
                // the same height, not just a wall sprite at ground level.
                if floor.walk & bit != 0
                    && mask.checked_shr((z + 33) as u32).unwrap_or(0) == 0
                    && self.room(
                        (index / 32 * 8 + dx) as i32,
                        (index % 32 * 8 + dy) as i32,
                        z,
                    ) == u64::MAX
                    && !stack.iter().any(|t| t.cant_climb || t.roof)
                {
                    let edges = if z == 0 {
                        &mut climbing
                    } else {
                        &mut floor.climbing
                    };
                    edges.exterior |= bit;
                    for axis in 0..2 {
                        let mut candidates = stack
                            .iter()
                            .filter(|t| if axis == 0 { t.north } else { t.west });
                        if let Some(t) = candidates.next()
                            && t.tall[axis]
                            && t.door.is_none()
                            && t.window.is_none()
                            && candidates.next().is_none()
                        {
                            edges.tall[axis] |= bit;
                        }
                    }
                }
                let size = stack.len();
                raw.push(0);
                raw.push(
                    (if roof.is_some_and(|r| r > z) { 32 } else { 0 })
                        | match size {
                            1 => 1,
                            2 => 3,
                            3 => 5,
                            _ => 9,
                        },
                );
                if size > 3 {
                    raw.extend((size as u16).to_be_bytes());
                }
                for t in stack {
                    let room = if t.switch || t.lamp {
                        self.room(
                            (index / 32 * 8 + dx) as i32,
                            (index % 32 * 8 + dy) as i32,
                            z,
                        )
                    } else {
                        u64::MAX
                    };
                    t.write(&mut raw, room);
                }
                raw.push(0);
            }
        }
        if raw.len() > (2 << 20) - 11 {
            return Ok(None);
        }
        raw[24..28].copy_from_slice(&max.to_be_bytes());
        raw[28..32].copy_from_slice(&min.to_be_bytes());
        let mut page = Generated::finish(raw, walk, walls, false)?;
        page.climbing = climbing;
        floors.retain(|&z, l| z != 0 || l.steps != [0; 6] || l.fences != [0; 2]);
        page.levels = levels::Packed::compile(floors);
        Ok(Some(page))
    }
}
/// Optional room metadata for the four cells of the expanded bake. These
/// pins grant same-room interaction approaches, never new walkable edges.
#[derive(Default)]
pub(in crate::server) struct RoomGeometry(Vec<Rect>, RoomData);
#[derive(Default)]
struct RoomData {
    names: HashMap<u64, String>,
    building: HashMap<u64, usize>,
    buildings: Vec<Vec<u64>>,
    building_ids: Vec<u64>,
    intensity: HashMap<Coord, u8>,
}
impl RoomGeometry {
    // These rectangles are immutable source geometry, independent of
    // which tiles or objects the host presently has in memory.
    pub(in crate::server) fn script_rooms(
        &self,
        id: u64,
    ) -> Option<(Option<u64>, Vec<(u64, &str, Vec<[i32; 5]>)>)> {
        self.room_name(id)?;
        let building = self.room_building(id);
        let members = building.map_or(std::slice::from_ref(&id), |i| self.1.buildings[i].as_slice());
        if members.len() > 500 { return None; }
        let mut remaining = 2048usize;
        let mut rooms = Vec::new();
        for &member in members {
            let name = self.room_name(member)?;
            if name.eq_ignore_ascii_case("emptyoutside") { continue; }
            let start = self.0.partition_point(|r| r.id < member);
            let mut spans = Vec::new();
            for rect in self.0[start..].iter().take_while(|r| r.id == member) {
                remaining = remaining.checked_sub(1)?;
                spans.push([rect.x, rect.y, rect.w, rect.h, rect.z]);
            }
            if spans.is_empty() { return None; }
            rooms.push((member, name, spans));
        }
        let key = building.map(|index| self.1.building_ids[index]);
        rooms.iter().any(|r| r.0==id).then_some((key, rooms))
    }
    pub(in crate::server) fn loot_room_names(&self) -> impl Iterator<Item = &str> {
        self.1.names.values().map(String::as_str)
    }

    // Use the same pinned base tile dictionary as LOTP, without requiring
    // procedural terrain or importing any optional secondary tile files.
    pub(in crate::server) fn loot_sprites(
        base: &Path,
        script_tiles: &mut HashMap<u32, (String, Vec<(String, String)>)>,
    ) -> io::Result<Option<HashMap<String, u32>>> {
        let path = base.join("newtiledefinitions.tiles");
        if !path.try_exists()? {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take((4 << 20) + 1)
            .read_to_end(&mut bytes)?;
        if ring::digest::digest(&SHA256, &bytes).as_ref() != DIGEST {
            return Err(io::Error::other("wrong stock-loot tile definitions"));
        }
        let mut defs = Definitions(HashMap::new(),Vec::new());
        // Preserve property order from the same signed dictionary the
        // picker already consumed. Ambiguous IDs have no script view.
        let mut attrs = HashMap::<u32, Vec<(String, String)>>::new();
        defs.add_with_properties(1, &bytes, |id, key, value| {
            attrs.entry(id).or_default().push((key.to_owned(), value.to_owned()));
        })?;
        let mut seen = std::collections::HashSet::new();
        for (name, tile) in &defs.0 {
            if seen.insert(tile.id) {
                let props = attrs.remove(&tile.id).unwrap_or_default();
                script_tiles.insert(tile.id, (name.clone(), props));
            } else {
                script_tiles.remove(&tile.id);
            }
        }
        Ok(Some(
            defs.0
                .into_iter()
                .map(|(name, tile)| (name, tile.id))
                .collect(),
        ))
    }
    pub(in crate::server) fn search_bounds(&self, id: u64) -> Option<(i32, i32, i32, i32)> {
        let building = *self.1.building.get(&id)?;
        if self.1.buildings[building].len() > 500 {
            return None;
        }
        let start = self.0.partition_point(|r| r.id < id);
        self.0[start..]
            .iter()
            .take_while(|r| r.id == id)
            .map(|r| (r.x, r.y, r.x + r.w, r.y + r.h))
            .reduce(|(a, b, c, d), (x, y, w, h)| (a.min(x), b.min(y), c.max(w), d.max(h)))
    }
    pub(in crate::server) fn loot_intensity(&self, coord: Coord) -> Option<u8> {
        self.1.intensity.get(&coord).copied()
    }
    pub(in crate::server) fn room_name(&self, id: u64) -> Option<&str> {
        self.1.names.get(&id).map(String::as_str)
    }
    // Count emptyoutside spans in the bounding box, even though these
    // rooms are not indoor interaction targets.
    pub(in crate::server) fn claim_bounds(&self, id:u64)->Option<(u64,[i32;4],bool)> {
        let group=self.room_building(id)?;
        let rooms=self.1.buildings.get(group)?;
        let key=*self.1.building_ids.get(group)?;
        let (mut x,mut y,mut right,mut bottom)=(i32::MAX,i32::MAX,i32::MIN,i32::MIN);
        let (mut living,mut residential)=(false,true);
        for &room in rooms {
            let name=self.room_name(room)?;
            living|=matches!(name,"bedroom"|"livingroom");
            residential&=matches!(name,"bathroom"|"bedroom"|"closet"|"fishingstorage"|"garage"|
                "hall"|"kidsbedroom"|"kitchen"|"laundry"|"livingroom"|"diningroom"|"sewingroom"|
                "office"|"emptyoutside"|"empty");
            let start=self.0.partition_point(|r| r.id<room);
            if self.0.get(start)?.id!=room {return None}
            for r in self.0[start..].iter().take_while(|r|r.id==room) {
                x=x.min(r.x);
                y=y.min(r.y);
                right=right.max(r.x.checked_add(r.w)?);
                bottom=bottom.max(r.y.checked_add(r.h)?);
            }
        }
        (x<right && y<bottom).then_some((key,[x,y,right,bottom],living && residential))
    }
    pub(in crate::server) fn room_building(&self, id: u64) -> Option<usize> {
        self.1.building.get(&id).copied()
    }
    pub(in crate::server) fn building_room_names(&self, id: u64) -> Option<Vec<&str>> {
        let rooms = self.1.buildings.get(self.room_building(id)?)?;
        Some(rooms.iter().filter_map(|&room| self.room_name(room)).collect())
    }
    pub(in crate::server) fn building_contains(&self, id: u64, name: &str) -> bool {
        self.1.building.get(&id).is_some_and(|&i| {
            self.1.buildings[i]
                .iter()
                .any(|&room| self.room_name(room) == Some(name))
        })
    }
    pub(in crate::server) fn load(base: &Path, loot: bool) -> io::Result<Self> {
        let path = base.join("stock-rooms");
        if !path.try_exists()? {
            // Without the offline lot bake there is no room geometry;
            // the picker still rolls procedural distributions, just
            // without zone/room forcing. `loot` no longer gates this.
            let _ = loot;
            return Ok(Self::default());
        }
        let mut metadata = RoomData::default();
        let mut all = vec![];
        for (cx, cy, pin) in [
            (
                41,
                39,
                "28b8d3051ee92a54271e38a0d6469cedfd8edd6938cf08fc65043522992585d9",
            ),
            (
                41,
                40,
                "10e4a3319c831ac6f495ab75898147084b0fbdaa93a93cf39b6024b6876d9a09",
            ),
            (
                42,
                39,
                "292ae7381cdc44ecc5777c702678ff67e5f4954503bd77ec00defdf746d3b157",
            ),
            (
                42,
                40,
                "b0a098cec259a36054a225e46246d234fc5e7d1c7f7e39478bae6072fefe16bf",
            ),
        ] {
            let mut data = vec![];
            std::fs::File::open(path.join(format!("{cx}_{cy}.lotheader")))?
                .take(4 << 20)
                .read_to_end(&mut data)?;
            let sha = ring::digest::digest(&SHA256, &data);
            if sha
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
                != pin
            {
                return Err(io::Error::other("wrong expanded room metadata"));
            }
            let mut bytes = data.strip_prefix(b"LOTH\x01\0\0\0").ok_or_else(bad)?;
            for _ in 0..count(&mut bytes, 65536)? {
                line(&mut bytes)?;
            }
            for _ in 0..4 {
                number(&mut bytes)?;
            }
            for mut r in Cell::room_data(bytes, cx, cy, Some(&mut metadata))? {
                r.x += cx * 256;
                r.y += cy * 256;
                all.push(r);
            }
        }
        all.sort_by_key(|r| r.id);
        if !loot {
            // The exposure index needs only the opaque room-to-building
            // keys. Keep loot-specific metadata absent in a non-loot pack.
            metadata.names = HashMap::new();
            metadata.intensity = HashMap::new();
        }
        Ok(Self(all, metadata))
    }
    pub(in crate::server) fn services(&self, services: &mut super::super::Services) {
        if self.0.is_empty() {
            return;
        }
        for cx in 41 * 32..43 * 32 {
            for cy in 39 * 32..41 * 32 {
                services.cover((cx, cy));
            }
        }
        for r in &self.0 {
            for cx in r.x.div_euclid(8)..=(r.x + r.w - 1).div_euclid(8) {
                for cy in r.y.div_euclid(8)..=(r.y + r.h - 1).div_euclid(8) {
                    services.room(
                        (cx, cy),
                        r.z,
                        (r.x - cx * 8, r.y - cy * 8, r.w, r.h),
                        r.id,
                        r.derelict,
                    );
                }
            }
        }
    }
    pub(in crate::server) fn contains(&self, id: u64, (x, y): Coord) -> bool {
        let start = self.0.partition_point(|r| r.id < id);
        self.0[start..]
            .iter()
            .take_while(|r| r.id == id)
            .any(|r| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y))
    }
}
impl Tile {
    // Emit v251 containers without inventing contents. Loot generation and
    // transfers are separate authorities; the appliance owns its state only.
    fn container_object(self, out: &mut Vec<u8>) {
        let class = match self.appliance {
            Some("stove" | "toaster" | "coffeemaker" | "microwave") => 16,
            Some("clothingwasher") => 14,
            Some("clothingdryer") => 13,
            _ => 0,
        };
        out.extend([0, 1, class]);
        out.extend(self.id.to_be_bytes());
        let secondary = self.freezer && self.appliance != Some("freezer");
        out.extend([
            0x60,
            0,
            2,
            u8::from(self.appliance.is_some()) + u8::from(secondary),
        ]);
        let mut container = |name: &str, capacity: u16| {
            out.extend((name.len() as u16).to_be_bytes());
            out.extend(name.as_bytes());
            out.extend([0; 4]); // not explored, no groups, not looted
            out.extend(i32::from(capacity).to_be_bytes());
        };
        if let Some(kind) = self.appliance {
            container(kind, self.capacity.unwrap_or(50));
        }
        if secondary {
            container("freezer", self.freezer_capacity.unwrap_or(15));
        }
        match class {
            16 => {
                out.push(0);
                out.extend((-1i32).to_be_bytes());
                out.extend(0f32.to_be_bytes());
                out.extend([1, 0]);
            }
            14 => {
                out.push(0);
                out.extend((-1f32).to_be_bytes());
            }
            13 => out.push(0),
            _ => (),
        }
    }
    fn write(self, out: &mut Vec<u8>, room: u64) {
        let id = self.id;
        if let Some(north) = self.curtain {
            // CellLoader normalizes either half of each group of eight
            // to an initially open IsoCurtain with an alternate sprite.
            out.push(2);
            out.extend(crate::server::curtains::object(id & !4, north, true));
            return;
        }
        if self.appliance.is_some() || self.freezer {
            self.container_object(out);
            return;
        }
        let class = if self.door.is_some() {
            17
        } else if self.window.is_some() {
            26
        } else if self.switch || self.lamp {
            29
        } else if self.tree_size > 0 {
            28
        } else {
            0
        };
        out.extend([if matches!(class, 17 | 26) { 2 } else { 0 }, 1, class]);
        out.extend(id.to_be_bytes());
        out.push(if class == 17 { 32 } else { 0 });
        if let Some(north) = self.door {
            out.extend([0, 0, north.into()]);
            let hp = if self.double != 0 { 100i32 } else { 500 };
            out.extend(hp.to_be_bytes());
            out.extend(hp.to_be_bytes());
            out.extend(id.to_be_bytes());
            let offset = if self.garage != 0 {
                8
            } else if self.double != 0 {
                4
            } else {
                2
            };
            out.extend((id + offset).to_be_bytes());
            out.extend((-1i32).to_be_bytes());
            out.extend([0, 0]);
        } else if let Some(north) = self.window {
            out.extend([0, north.into()]);
            out.extend(50i32.to_be_bytes());
            out.extend([0; 4]);
            for i in [2, 0, 4, 6] {
                out.push(1);
                out.extend((id + i).to_be_bytes());
            }
            out.extend(50i32.to_be_bytes());
        } else if self.lamp {
            out.push(0);
            out.extend(room.to_be_bytes());
            out.extend([1, 1, 0, 0, 1, 0, 14]);
            out.extend(b"Base.LightBulb");
            out.extend(0f32.to_be_bytes());
            out.extend(0.00025f32.to_be_bytes());
            for c in self.rgb {
                out.extend((f32::from(c.unwrap()) / 255.).to_be_bytes());
            }
            out.extend([255; 12]);
        } else if self.switch {
            out.push(1);
            out.extend(room.to_be_bytes());
            out.extend([0, 0]);
            out.extend([255; 12]);
        } else if self.tree_size > 0 {
            // IsoTree initializes yield by size, then saves damage / 10.
            let logs = [1u8, 1, 2, 3, 4, 5, 6, 8][usize::from(self.tree_size - 1)];
            out.extend([logs, ((logs - 1) * 8).max(4)]);
        }
    }
}
