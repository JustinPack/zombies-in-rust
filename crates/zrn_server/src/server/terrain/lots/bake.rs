//! Offline PZCHNK02 compiler. Keep native LOTP generation and authenticated
//! v251 fallback columns on the same object, CRC and topology readers.
use super::super::{Audit, Map, Overlay, objects};
use super::{Coord, Direction, Lots, Recipe, SOURCE_CELLS};
use crate::{
    chunk_record::{MAX_COMPRESSED_LEN, MAX_RAW_LEN, MAX_STATE_LEN, parse_chunk_record},
    prepared_terrain::{
        FILE_LIMIT, MAGIC, PREPARED_SPAWN, TRAILER_LEN, bootstrap_prepared_world, patch_count,
    },
    server::{
        preparation::{publish_new, read_source, sha256},
        stock::Assets,
    },
};
use miniz_oxide::{deflate::compress_to_vec_zlib, inflate::decompress_to_vec_zlib_with_limit};
use std::{collections::BTreeMap, io, path::Path};

type Digest = [u8; 32];
pub(super) type Cells = BTreeMap<Coord, (Digest, Digest)>;
const DIRECTIONS: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

fn invalid() -> io::Error {
    io::Error::other("invalid terrain.txt for PZ-TERRAIN-251.1")
}

fn hex<const N: usize>(s: &str) -> io::Result<[u8; N]> {
    if s.len() != N * 2 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    Ok(std::array::from_fn(|i| {
        u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()
    }))
}

fn number(s: &str) -> io::Result<i32> {
    s.parse::<i32>()
        .ok()
        .filter(|n| n.to_string() == s)
        .ok_or_else(invalid)
}

#[derive(Clone, Copy)]
struct Collision {
    outgoing: [u8; 64],
    arrivals: [u8; 4],
}
impl Collision {
    fn parse_collision(s: &str) -> io::Result<Self> {
        let (edges, border) = s.split_once('/').ok_or_else(invalid)?;
        let packed = hex::<32>(edges)?;
        Ok(Self {
            outgoing: std::array::from_fn(|sq| {
                if sq % 2 == 0 {
                    packed[sq / 2] >> 4
                } else {
                    packed[sq / 2] & 15
                }
            }),
            arrivals: hex(border)?,
        })
    }
    // A directed edge entering through an outside face need not be open
    // in the reverse direction. Keep those facts separate at page seams.
    fn arrival(self, square: usize, side: Direction) -> bool {
        let bit = match side {
            Direction::North | Direction::South => square % 8,
            Direction::East | Direction::West => square / 8,
        };
        self.arrivals[side.index()] & (1 << bit) != 0
    }
}

pub(super) struct Inputs {
    world: Digest,
    side: i32,
    first: Coord,
    cells: Cells,
    chunks: BTreeMap<Coord, (Digest, Option<Collision>)>,
}
impl Inputs {
    fn parse_manifest(bytes: &[u8]) -> io::Result<Self> {
        let mut lines = std::str::from_utf8(bytes).map_err(|_| invalid())?.lines();
        if lines.next() != Some("PZ-TERRAIN-251.1") {
            return Err(invalid());
        }
        let world = hex(lines
            .next()
            .and_then(|s| s.strip_prefix("world\t"))
            .ok_or_else(invalid)?)?;
        let side = number(
            lines
                .next()
                .and_then(|s| s.strip_prefix("side\t"))
                .ok_or_else(invalid)?,
        )?;
        let count = patch_count(side).map_err(io::Error::other)?;
        let (x, y, _) = PREPARED_SPAWN;
        let first = (x / 8 - side / 2, y / 8 - side / 2);
        let mut cells = BTreeMap::new();
        let mut chunks = BTreeMap::new();
        for line in lines {
            let mut columns = line.split('\t');
            let kind = columns.next().ok_or_else(invalid)?;
            let x = number(columns.next().ok_or_else(invalid)?)?;
            let y = number(columns.next().ok_or_else(invalid)?)?;
            let digest = hex(columns.next().ok_or_else(invalid)?)?;
            let last = columns.next().ok_or_else(invalid)?;
            if columns.next().is_some() {
                return Err(invalid());
            }
            match kind {
                "cell" if (0..=127).contains(&x) && (0..=127).contains(&y) => {
                    if cells.insert((x, y), (digest, hex(last)?)).is_some()
                        || cells.len() > SOURCE_CELLS
                    {
                        return Err(invalid());
                    }
                }
                "chunk"
                    if (first.0..first.0 + side).contains(&x)
                        && (first.1..first.1 + side).contains(&y) =>
                {
                    let mask = if last == "plain" {
                        None
                    } else {
                        Some(Collision::parse_collision(last)?)
                    };
                    if chunks.insert((x, y), (digest, mask)).is_some() {
                        return Err(invalid());
                    }
                }
                _ => return Err(invalid()),
            }
        }
        if cells.is_empty() && chunks.len() != count {
            return Err(invalid());
        }
        Ok(Self {
            world,
            side,
            first,
            cells,
            chunks,
        })
    }
}

struct Page {
    offset: usize,
    walk: u64,
    walls: [u64; 2],
    fixed: Option<Collision>,
}
impl Page {
    fn from_saved(overlay: &Overlay, fixed: Option<Collision>) -> io::Result<Self> {
        if fixed.is_none() && overlay.directory.plain_ground != u64::MAX {
            return Err(io::Error::other(
                "non-plain chunk requires directed collision evidence",
            ));
        }
        let mut walk = 0u64;
        for &(square, ..) in &overlay.directory.squares {
            if (0..64).contains(&square) {
                walk |= 1u64 << square;
            }
        }
        Ok(Self {
            offset: 0,
            walk,
            walls: [0; 2],
            fixed,
        })
    }
    fn from_recipe(recipe: &Recipe) -> Self {
        Self {
            offset: 0,
            walk: recipe.walk,
            walls: recipe.walls,
            fixed: None,
        }
    }
    fn allows(&self, square: usize, direction: Direction) -> bool {
        let bit = 1u64 << square;
        let wall = match direction {
            Direction::North => self.walls[0],
            Direction::West => self.walls[1],
            _ => 0,
        };
        self.walk & !wall & bit != 0
    }
}

fn seam() -> io::Error {
    io::Error::other("collision edge leaves the patch or contradicts a neighboring column")
}

fn connect(body: &mut [u8], pages: &BTreeMap<Coord, Page>) -> io::Result<()> {
    for (&coord, page) in pages {
        for square in 0..64 {
            let x = 8 * coord.0 + square as i32 % 8;
            let y = 8 * coord.1 + square as i32 / 8;
            for d in DIRECTIONS {
                let outgoing = page
                    .fixed
                    .map(|f| f.outgoing[square] & (1 << d.index()) != 0);
                let (dx, dy) = d.delta();
                let (nx, ny) = (x + dx, y + dy);
                let neighbor = (nx / 8, ny / 8);
                let Some(other) = pages.get(&neighbor) else {
                    if outgoing == Some(true) || page.fixed.is_some_and(|f| f.arrival(square, d)) {
                        return Err(seam());
                    }
                    continue;
                };
                let dest = (nx % 8 + 8 * (ny % 8)) as usize;
                let incoming = other
                    .fixed
                    .filter(|_| neighbor != coord)
                    .map(|f| f.arrival(dest, d.opposite()));
                if outgoing.zip(incoming).is_some_and(|(a, b)| a != b) {
                    return Err(seam());
                }
                let possible = page.allows(square, d) && other.allows(dest, d.opposite());
                match outgoing.or(incoming) {
                    Some(true) if !possible => return Err(seam()),
                    Some(false) => continue,
                    _ if possible => body[page.offset + square] |= 1 << d.index(),
                    _ => (),
                }
            }
        }
    }
    let (x, y, _) = PREPARED_SPAWN;
    let start = &pages[&(x / 8, y / 8)];
    if body[start.offset + (x % 8 + 8 * (y % 8)) as usize] == 0 {
        return Err(io::Error::other("prepared spawn is blocked"));
    }
    Ok(())
}

struct Writer {
    body: Vec<u8>,
    pages: BTreeMap<Coord, Page>,
    remaining: usize,
}
impl Writer {
    fn new(inputs: &Inputs) -> Self {
        let mut body = MAGIC.to_vec();
        body.extend(inputs.world);
        let (x, y, z) = PREPARED_SPAWN;
        for value in [x, y, z, inputs.first.0, inputs.first.1, inputs.side] {
            body.extend(value.to_be_bytes());
        }
        Self {
            body,
            pages: BTreeMap::new(),
            remaining: 512 << 20,
        }
    }

    fn record(
        &mut self,
        coord: Coord,
        overlay: Overlay,
        compressed: &[u8],
        mut page: Page,
    ) -> io::Result<()> {
        let raw = &overlay.base;
        self.remaining = self
            .remaining
            .checked_sub(raw.len())
            .ok_or_else(|| io::Error::other("terrain expansion budget exceeded"))?;
        let state = objects::generate(raw, &overlay.directory)?;
        let objects = objects::index(&state)?;
        objects::bind(&objects, &state, raw, &overlay.directory)?;
        if state.len() > MAX_STATE_LEN as usize
            || compressed.len() > MAX_COMPRESSED_LEN as usize
            || self.body.len() + compressed.len() + state.len() + 88 > FILE_LIMIT - TRAILER_LEN
        {
            return Err(io::Error::other(
                "native terrain exceeds packed size limits",
            ));
        }
        self.body.extend(coord.0.to_be_bytes());
        self.body.extend(coord.1.to_be_bytes());
        for n in [
            raw.len() as u32,
            crc32fast::hash(raw),
            compressed.len() as u32,
        ] {
            self.body.extend(n.to_be_bytes());
        }
        self.body.extend_from_slice(compressed);
        self.body.extend((state.len() as u32).to_be_bytes());
        self.body.extend_from_slice(&state);
        page.offset = self.body.len();
        self.body.extend([0u8; 64]);
        self.pages.insert(coord, page);
        Ok(())
    }

    fn saved(
        &mut self,
        source: &Path,
        coord: Coord,
        digest: Digest,
        fixed: Option<Collision>,
    ) -> io::Result<()> {
        let path = source
            .join("map")
            .join(coord.0.to_string())
            .join(format!("{}.bin", coord.1));
        let raw = read_source(&path, MAX_RAW_LEN as usize)?;
        if sha256(&raw) != digest {
            return Err(io::Error::other("raw chunk SHA-256 mismatch"));
        }
        let crc = crc32fast::hash(&raw);
        let overlay = Overlay::checked(raw, crc)?;
        let page = Page::from_saved(&overlay, fixed)?;
        let compressed = compress_to_vec_zlib(&overlay.base, 6);
        self.record(coord, overlay, &compressed, page)
    }

    fn generated(&mut self, coord: Coord, recipe: &Recipe) -> io::Result<()> {
        let compressed = recipe.load()?;
        let raw = decompress_to_vec_zlib_with_limit(&compressed, MAX_RAW_LEN as usize)
            .map_err(|_| io::Error::other("invalid generated terrain image"))?;
        let overlay = Overlay::checked(raw, recipe.crc)?;
        self.record(coord, overlay, &compressed, Page::from_recipe(recipe))
    }

    fn finish(mut self, world: Digest, target: &Path) -> io::Result<Digest> {
        connect(&mut self.body, &self.pages)?;
        drop(self.pages);
        bootstrap_prepared_world(&self.body, &world).map_err(io::Error::other)?;
        let trailer = sha256(&self.body);
        self.body.extend(trailer);
        publish_new(target, &self.body)
    }
}

// Optional enrollment binding. Supplying the compiler manifest alongside
// the cell sources changes the identity. It cannot override an audited
// image, expand this patch, or assert that a raw fallback was generated.
impl Lots {
    pub(super) fn load_prepared(
        dir: &Path,
        path: &Path,
        world: Digest,
        terrain: &[u8],
    ) -> io::Result<Self> {
        let manifest = read_source(path, 4 << 20)?;
        let inputs = Inputs::parse_manifest(&manifest)?;
        if inputs.world != world || inputs.cells.is_empty() {
            return Err(invalid());
        }
        let mut lots = Self::load_inputs(dir, world, terrain, Some(&inputs.cells))?;
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        hash.update(b"native-prepared-LOTS-251.1");
        hash.update(&lots.identity(world));
        hash.update(&sha256(&manifest));
        lots.identity = Some(hash.finish().as_ref().try_into().unwrap());
        lots.prepared = Some(inputs);
        Ok(lots)
    }

    pub(in crate::server) fn bind_prepared(&self, body: &[u8], map: &mut Map) -> io::Result<bool> {
        let Some(inputs) = &self.prepared else {
            return Ok(false);
        };
        let mismatch = || io::Error::other("prepared terrain differs from its source manifest");
        if map.audit() != Audit::None || !map.2.generated.is_empty() {
            return Err(mismatch());
        }
        let header = Writer::new(inputs).body;
        let mut rest = body.strip_prefix(header.as_slice()).ok_or_else(mismatch)?;
        let mut pages = BTreeMap::new();
        let mut actual = Vec::new();
        let mut matched = Vec::new();
        for row in 0..inputs.side {
            for column in 0..inputs.side {
                let coord = (inputs.first.0 + column, inputs.first.1 + row);
                let record = parse_chunk_record(rest).map_err(io::Error::other)?;
                if (record.wx, record.wy) != coord {
                    return Err(mismatch());
                }
                rest = record.rest;
                let mut page = if let Some(&(digest, fixed)) = inputs.chunks.get(&coord) {
                    let overlay = Overlay::load(record.compressed, record.crc, record.raw_len)?;
                    if sha256(&overlay.base) != digest
                        || objects::generate(&overlay.base, &overlay.directory)?.as_ref()
                            != record.object_state
                    {
                        return Err(mismatch());
                    }
                    Page::from_saved(&overlay, fixed)?
                } else {
                    let recipe = self.pages.get(&coord).ok_or_else(mismatch)?;
                    let generated = recipe.restore()?;
                    if generated.original.as_ref() != record.compressed
                        || generated.state.as_ref() != record.object_state
                        || recipe.crc != record.crc
                        || map.0.get(&coord).is_none_or(|page| page.overlay.is_some())
                    {
                        return Err(mismatch());
                    }
                    matched.push((coord, *record.walk_mask));
                    Page::from_recipe(recipe)
                };
                page.offset = actual.len();
                actual.extend_from_slice(record.walk_mask);
                pages.insert(coord, page);
            }
        }
        if !rest.is_empty() || matched.is_empty() {
            return Err(mismatch());
        }
        let mut expected = vec![0; actual.len()];
        connect(&mut expected, &pages)?;
        if expected != actual {
            return Err(mismatch());
        }
        for (coord, mask) in matched {
            map.2.generated.insert(coord);
            map.2.masks.insert(coord, mask);
        }
        Ok(true)
    }
}

/// Compile a new private patch from authenticated native cell sources and
/// explicit supported raw columns. The manifest must cover the entire grid.
pub fn prepare_terrain(source: &Path, pin: Digest, dir: &Path) -> io::Result<Digest> {
    let target = dir.join("stock-terrain.data");
    if target.try_exists()? {
        return Err(io::Error::other("terrain already exists"));
    }
    let manifest = read_source(&source.join("terrain.txt"), 4 << 20)?;
    if sha256(&manifest) != pin {
        return Err(io::Error::other("terrain.txt SHA-256 mismatch"));
    }
    let inputs = Inputs::parse_manifest(&manifest)?;
    let assets = Assets::load(dir, &inputs.world)?;
    let (x, y, z) = PREPARED_SPAWN;
    if assets.spawn_tile() != [x, y, z] {
        return Err(io::Error::other(
            "terrain requires the fixed prepared spawn",
        ));
    }
    assets.verify_key_dictionary(Audit::Expanded)?;
    let lots = if inputs.cells.is_empty() {
        Lots::default()
    } else {
        Lots::load_inputs(source, inputs.world, &pin, Some(&inputs.cells))?
    };
    let mut writer = Writer::new(&inputs);
    for row in 0..inputs.side {
        for column in 0..inputs.side {
            let coord = (inputs.first.0 + column, inputs.first.1 + row);
            if let Some(&(digest, mask)) = inputs.chunks.get(&coord) {
                writer.saved(source, coord, digest, mask)?;
            } else if let Some(recipe) = lots.pages.get(&coord) {
                writer.generated(coord, recipe)?;
            } else {
                return Err(io::Error::other(format!(
                    "unsupported or missing terrain column {},{}",
                    coord.0, coord.1
                )));
            }
        }
    }
    drop(lots);
    writer.finish(inputs.world, &target)
}
