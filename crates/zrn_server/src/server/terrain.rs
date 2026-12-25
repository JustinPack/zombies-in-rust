//! Stock downloads page from the same verified file used for walk masks.
mod curtains;
mod folds;
mod ground;
pub(super) use ground::{FloorSlot, GroundView};
pub(super) use curtains::Mount;
pub(super) use folds::{FoldId, FoldPage};
mod lots;
pub use lots::prepare_terrain;
pub(super) use lots::{Lots, RoomGeometry};
mod objects;
mod pages;
mod raw;
pub(super) use raw::{CabinDirectory, CargoDoor, CargoSlot, PassengerWindow, StorageSprite};

mod pending;
mod reader;
mod services;
pub(super) use services::{Exclusions, Services};
mod view;
use crate::chunk_record::parse_chunk_record;
use crate::prepared_terrain::{HEADER_LEN, patch_count};
use miniz_oxide::{
    deflate::compress_to_vec_zlib,
    inflate::{
        TINFLStatus,
        core::{DecompressorOxide, decompress, inflate_flags},
    },
};
use pages::{Data, Pager};
pub(super) use reader::Reader;
use ring::digest::{SHA256, digest};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io;
use std::ops::Range;
use std::sync::Arc;

type Coord = (i32, i32);
/// The same physical ID can return to a cabinet after contents, portions or
/// preferences changed. Keep an immutable image index with the exact bytes
/// offered to a downloader, shared between the site, page and subscribers.
#[derive(Default)]
pub(super) struct StorageView {
    pub(super) rolled: bool,
    pub(super) revision: u64,
    pub(super) images: BTreeMap<i32, u64>,
    pub(super) overlay: Option<Arc<str>>,
}
/// All touched furniture on a chunk shares one projection and compression.
#[derive(Default)]
pub(super) struct StoragePage {
    pub(super) views: Vec<(u16, Arc<StorageView>)>,
    pub(super) ground: Vec<((i32, i32, i32), Arc<GroundView>)>,
    pub(super) edits: BTreeMap<usize, (usize, Vec<u8>)>,
}
const PART: usize = 1000;
const CHUNKS_PER_REQUEST: usize = 20;
const BATCH: usize = 1024;
const PENDING: usize = 4096;
// Discovery and validation are independent of the mutation allowlist.
const TERRAIN: [u8; 32] = [
    103, 181, 65, 211, 245, 9, 59, 105, 98, 88, 124, 216, 158, 2, 206, 254, 81, 77, 4, 9, 105, 224,
    126, 61, 58, 44, 244, 127, 226, 157, 207, 166,
];
// Separate audit: the larger private bake has two initially locked doors.
// It grants no access to the original inventory, switch or window catalogs.
const EXPANDED: [u8; 32] = [
    101, 36, 120, 137, 224, 223, 253, 115, 38, 130, 82, 241, 162, 141, 121, 109, 17, 181, 133, 211,
    186, 162, 247, 164, 218, 131, 55, 156, 223, 226, 144, 225,
];
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Audit {
    None,
    Original,
    Expanded,
}
use super::doors::Latch;
// Original-coordinate edits prevent a changing container size from moving
// the target of a later door update (or a door edit overwriting inventory).
struct Overlay {
    // Decoded at startup, then released. Runtime edits inflate only the
    // affected page from the original authenticated, immutable bytes.
    packed: Option<(Arc<[u8]>, usize)>,
    base: Vec<u8>,
    directory: raw::Directory,
    edits: BTreeMap<usize, (usize, Vec<u8>)>,
    projection: Projection,
}
// Placement uses four full integers, then two membership flags.
// Removal narrows height to a byte and object index to a short.
pub(in crate::server) fn object_placement(
    [x,y,z]: [i32;3], slot: i32, special: bool, world: bool,
) -> [u8;18] {
    let mut data = [0;18];
    for (dst, value) in data[..16].chunks_exact_mut(4).zip([x,y,z,slot]) {
        dst.copy_from_slice(&value.to_be_bytes());
    }
    data[16] = u8::from(special);
    data[17] = u8::from(world);
    data
}
pub(in crate::server) fn object_removal([x,y,z]: [i32;3], slot: i16) -> [u8;11] {
    let mut data = [0;11];
    data[..4].copy_from_slice(&x.to_be_bytes());
    data[4..8].copy_from_slice(&y.to_be_bytes());
    data[8] = z as u8;
    data[9..].copy_from_slice(&slot.to_be_bytes());
    data
}
pub(in crate::server) fn object_remove_frame(position: [i32;3], slot: i16) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::RemoveItemFromSquare.start_packet();
    frame.extend(object_removal(position,slot));
    frame
}
// Slots are unsigned in the wire representation. Each object kind
// appends its own payload after the square, slot, and two flags.
pub(in crate::server) fn object_sync_prefix(
    [x, y, z]: [i32; 3], slot: u8, state: u8,
) -> [u8; 15] {
    let mut prefix = [0; 15];
    prefix[..4].copy_from_slice(&x.to_be_bytes());
    prefix[4..8].copy_from_slice(&y.to_be_bytes());
    prefix[8..12].copy_from_slice(&z.to_be_bytes());
    prefix[12..].copy_from_slice(&[slot, 1, state]);
    prefix
}
pub(in crate::server) fn object_sync_frame(
    position: [i32; 3], slot: u8, state: u8,
) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::SyncIsoObject.start_packet();
    frame.extend(object_sync_prefix(position, slot, state));
    frame
}
// All v251 producers use an unsigned 32-bit size and a zero-extended
// CRC32 of the payload. Neither includes the CRC field in its hash.
pub(in crate::server) fn chunk_length_crc(len: u32, crc: u32) -> [u8; 12] {
    let mut fields = [0; 12];
    fields[..4].copy_from_slice(&len.to_be_bytes());
    fields[8..].copy_from_slice(&crc.to_be_bytes());
    fields
}
fn seal_chunk(raw: &mut [u8]) {
    let fields = chunk_length_crc(raw.len() as u32, crc32fast::hash(&raw[17..]));
    raw[5..17].copy_from_slice(&fields);
}
pub(in crate::server) fn inflate_chunk(z: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; limit];
    let flags = inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER
        | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let (status, consumed, written) =
        decompress(&mut DecompressorOxide::new(), z, &mut bytes, 0, flags);
    if status != TINFLStatus::Done || consumed != z.len() {
        return None;
    }
    bytes.truncate(written);
    Some(bytes)
}
impl Overlay {
    fn inflate(z: &[u8], len: usize) -> Option<Vec<u8>> {
        inflate_chunk(z, len).filter(|bytes| bytes.len() == len)
    }
    fn load(z: &[u8], crc: u32, raw_len: u32) -> io::Result<Self> {
        let bad = || io::Error::other("invalid compressed v251 chunk");
        if !(17..=crate::chunk_record::MAX_RAW_LEN).contains(&raw_len) {
            return Err(bad());
        }
        let base = Self::inflate(z, raw_len as usize).ok_or_else(bad)?;
        Self::checked(base, crc)
    }
    fn checked(base: Vec<u8>, crc: u32) -> io::Result<Self> {
        let bad = || io::Error::other("invalid v251 terrain extent");
        if base.len() < 17
            || base[..5] != [0, 0, 0, 0, 251]
            || base[5..9] != (base.len() as u32).to_be_bytes()
            || base[9..17] != u64::from(crc32fast::hash(&base[17..])).to_be_bytes()
            || crc32fast::hash(&base) != crc
        {
            return Err(bad());
        }
        Ok(Self {
            directory: raw::index(&base)?,
            packed: None,
            base,
            edits: BTreeMap::new(),
            projection: Projection::default(),
        })
    }
    fn render(&self) -> Vec<u8> {
        Self::apply(&self.base, &self.edits)
    }
    fn apply(base: &[u8], edits: &BTreeMap<usize, (usize, Vec<u8>)>) -> Vec<u8> {
        let mut raw = Vec::new();
        let mut at = 0;
        for (&start, (end, data)) in edits {
            raw.extend(&base[at..start]);
            raw.extend(data);
            at = *end;
        }
        raw.extend(&base[at..]);
        seal_chunk(&mut raw);
        raw
    }
}
// Immutable recipe identity is also the generation token for an in-flight
// worker read. Never let bytes from an evicted revision claim a newer CRC.
#[derive(Clone)]
struct Loaded {
    // Some only when a cold facility edit invalidated the old extent.
    rendered_crc: Option<u32>,
    current: Arc<[u8]>,
    original: Arc<[u8]>,
    state: Box<[u8]>,
}
struct Backing {
    original: Data,
    state: Option<Data>,
    door_offsets: Vec<usize>,
}
#[derive(Clone)]
struct Cold {
    original: Data,
    state: Option<Data>,
    doors: Vec<(usize, [u8; 3])>,
    raw_len: usize,
    verified: Option<(usize, u32)>,
    projection: Option<Box<Projection>>,
    edits: BTreeMap<usize, (usize, Vec<u8>)>,
}
impl Cold {
    fn budget(&self) -> usize {
        self.verified.map_or(
            crate::chunk_record::MAX_COMPRESSED_LEN as usize,
            |(len, _)| len,
        )
    }
    fn restore(&self) -> io::Result<Loaded> {
        let (original, mut state) = match &self.original {
            Data::Generated(recipe) => {
                let loaded = recipe.restore()?;
                (loaded.original, loaded.state)
            }
            other => (
                other.load()?,
                match &self.state {
                    Some(page) => page.load()?.as_ref().into(),
                    None => Box::<[u8]>::default(),
                },
            ),
        };
        // The source is authenticated on every cold miss (including LOTP
        // regeneration). New edits have no compressed extent until rendered.
        let mut rendered_crc = None;
        let current = if self.edits.is_empty() && self.verified.is_some() {
            original.clone()
        } else {
            let base = Overlay::inflate(&original, self.raw_len)
                .ok_or_else(|| io::Error::other("invalid unloaded terrain base"))?;
            let raw = if self.edits.is_empty() {
                base
            } else {
                Overlay::apply(&base, &self.edits)
            };
            let crc = crc32fast::hash(&raw);
            if let Some((_, expected)) = self.verified {
                if crc != expected {
                    return Err(io::Error::other("unloaded terrain CRC mismatch"));
                }
            } else {
                rendered_crc = Some(crc);
            }
            if self.edits.is_empty() {
                original.clone()
            } else {
                compress_to_vec_zlib(&raw, 1).into()
            }
        };
        if current.len() > crate::chunk_record::MAX_COMPRESSED_LEN as usize
            || self.verified.is_some_and(|(len, _)| current.len() != len)
        {
            return Err(io::Error::other("unloaded terrain extent mismatch"));
        }
        for &(at, flags) in &self.doors {
            state[at..at + 3].copy_from_slice(&flags);
        }
        Ok(Loaded {
            rendered_crc,
            current,
            original,
            state,
        })
    }
}
struct Chunk {
    data: Data,
    state: Box<[u8]>,
    objects: Box<[objects::Entry]>,
    overlay: Option<Box<Overlay>>,
    crc: u32,
}
impl Chunk {
    fn mutable(&self) -> bool {
        self.overlay.is_some() || matches!(&self.data,Data::Cold(c) if c.projection.is_some())
    }
    fn activate(&mut self, loaded: Loaded) {
        let Data::Cold(cold) = std::mem::replace(&mut self.data, Data::Resident(loaded.current))
        else {
            unreachable!()
        };
        let cold = Arc::unwrap_or_clone(cold);
        if let Some(crc) = loaded.rendered_crc {
            self.crc = crc;
        }
        self.state = loaded.state;
        if let Some(projection) = cold.projection {
            self.overlay = Some(Box::new(Overlay {
                packed: Some((loaded.original, cold.raw_len)),
                base: Vec::new(),
                directory: raw::Directory::default(),
                edits: cold.edits,
                projection: *projection,
            }));
        } else {
            self.data = cold.original;
        }
    }
    // Only for directory-verified non-sparse fields whose original bytes
    // were checked at import. Never infer offsets from a client packet.
    // Arc::make_mut invalidates every outstanding reader generation, while
    // an already accepted multipart stream is resident and stays pinned.
    fn facility(
        &mut self,
        change: impl FnOnce(&mut Projection, &mut BTreeMap<usize, (usize, Vec<u8>)>) -> bool,
    ) {
        if let Data::Cold(cold) = &mut self.data {
            let cold = Arc::make_mut(cold);
            if change(
                cold.projection.as_mut().expect("mutable facility"),
                &mut cold.edits,
            ) {
                cold.verified = None;
            }
        } else {
            self.edit(|o, _| change(&mut o.projection, &mut o.edits));
        }
    }
    fn edit(&mut self, change: impl FnOnce(&mut Overlay, &mut [u8]) -> bool) {
        debug_assert!(!matches!(self.data, Data::Cold(_)));
        let overlay = self.overlay.as_mut().expect("verified mutable chunk");
        if let Some((bytes, len)) = &overlay.packed {
            overlay.base =
                Overlay::inflate(bytes, *len).expect("same verified in-memory snapshot and extent");
        }
        if change(overlay, &mut self.state) {
            if let Some((bytes, _)) = &overlay.packed
                && overlay.edits.is_empty()
            {
                // Reverting the last edit also restores the exact original zlib stream.
                self.data = Data::Resident(bytes.clone());
                self.crc = crc32fast::hash(&overlay.base);
            } else {
                let raw = overlay.render();
                self.crc = crc32fast::hash(&raw);
                self.data = Data::Resident(compress_to_vec_zlib(&raw, 1).into());
            }
        }
        if overlay.packed.is_some() {
            overlay.base = Vec::new();
        }
    }
}
// Match both faces of an opening, including a neighbor across a chunk seam.
// Bits are N/E/S/W, not the sequence of IsoDirections ordinals.
#[derive(Default)]
struct Geometry {
    load_revision: u64,
    hot_revision: HashMap<Coord,u64>,
    ground: HashMap<Coord, ground::Surface>,
    services: Services,
    folding: BTreeMap<u32, u8>,
    garages: BTreeMap<u32, u8>,
    floors: std::collections::BTreeSet<u32>,
    folded: HashMap<Coord, folds::Changes>,
    generated: std::collections::HashSet<Coord>,
    tall: HashMap<(i32, i32, i32), [u64; 2]>,
    fences: HashMap<(i32, i32, i32), [u64; 2]>,
    masks: HashMap<Coord, [u8; 64]>,
    // Original-pack inventory approaches must not confer new traversal,
    // opening or appliance permissions on the old audited directory.
    storage_masks: HashMap<Coord, [u8; 64]>,
    loot_decor: Vec<((i32, i32, i32), u32)>,
    levels: HashMap<i32, HashMap<Coord, [u8; 64]>>,
    barriers: HashMap<Coord, u8>,
    plain: HashMap<Coord, u64>,
    backing: HashMap<Coord, (Data, Arc<[u8]>)>,
    paged: HashMap<Coord, Backing>,
    // Serial owner pushes only on a cold -> resident transition.
    hot: Vec<Coord>,
}
impl Geometry {
    fn floor_mask(&self, (x, y): Coord, z: i32) -> u8 {
        let masks = if z == 0 {
            &self.masks
        } else if let Some(m) = self.levels.get(&z) {
            m
        } else {
            return 0;
        };
        masks
            .get(&(x.div_euclid(8), y.div_euclid(8)))
            .map_or(0, |m| m[(x.rem_euclid(8) + 8 * y.rem_euclid(8)) as usize])
    }
    fn landing(&self, xy: Coord) -> bool {
        self.landing_at(xy, 0)
    }
    fn landing_at(&self, (x, y): Coord, z: i32) -> bool {
        let mask = self.floor_mask((x, y), z);
        [(0, -1, 1, 4), (1, 0, 2, 8), (0, 1, 4, 1), (-1, 0, 8, 2)]
            .into_iter()
            .any(|(dx, dy, bit, reverse)| {
                mask & bit != 0 && self.floor_mask((x + dx, y + dy), z) & reverse != 0
            })
    }

    fn clear_at(&self, xy: Coord, north: bool, z: i32) -> bool {
        let (x, y) = xy;
        let (other, facing, reverse) = if north {
            ((x, y - 1), 1, 4)
        } else {
            ((x - 1, y), 8, 2)
        };
        [(xy, facing), (other, reverse)]
            .into_iter()
            .all(|(tile, bit)| {
                self.floor_mask(tile, z) & bit == 0
                    && (z != 0 || self.barriers.get(&tile).copied().unwrap_or(0) & bit == 0)
                    && self.landing_at(tile, z)
            })
    }
}
pub struct Map(HashMap<Coord, Chunk>, Audit, Geometry);
// Each bit of readiness depends on membership in the pack directory,
// independent of which pages currently have resident contents.
fn cell_origin(x:i16,y:i16,range:u8)->(i32,i32,u8) {
    let width=range.clamp(12,20);
    let half=i32::from(width/2);
    let start=|n:i16|(i32::from(n).div_euclid(8)-half).div_euclid(8);
    (start(x),start(y),width)
}
#[derive(Default)]
pub(super) struct ClientCells {
    origin:Option<(i32,i32,u8)>,
    frame:Vec<u8>,
    pending:bool,
}
impl ClientCells {
    pub(super) fn entry(x:i16,y:i16,range:u8,frame:Vec<u8>)->Self {
        Self {origin:Some(cell_origin(x,y,range)),frame,pending:true}
    }
    pub(super) fn flags(&self)->&[u8] {self.frame.get(13..).unwrap_or_default()}
    pub(super) fn collect_ready_cells(&self, cells:&mut std::collections::HashSet<(i32,i32)>) {
        let Some((x,y,range))=self.origin else {return};
        let side=1+(i32::from(range)-1+7)/8;
        for (i,&ready) in self.flags().iter().enumerate() {
            if ready!=0 {
                let i=i as i32;
                cells.insert((x+i%side,y+i/side));
            }
        }
    }
    pub(super) fn recenter_cells(&mut self,map:&Map,x:i16,y:i16,range:u8) {
        if self.origin==Some(cell_origin(x,y,range)) {return}
        if let Some(frame)=map.readiness(x,y,range) {
            *self=Self::entry(x,y,range,frame);
        }
    }
    pub(super) fn enqueue_cells(&mut self,out:&mut std::collections::VecDeque<Vec<u8>>) {
        if self.pending && out.len()<crate::server::MAX_NOTIFICATIONS {
            out.push_back(self.frame.clone());
            self.pending=false;
        }
    }
}
pub(super) struct BoardEdit {
    pub site: BoardSite,
    pub key: (i32, bool),
    pub health: [u16; 4],
    pub object: Vec<u8>,
}
pub(super) type CoverEdit = (usize, Mount, i64);
#[derive(Clone, Copy)]
pub(super) struct BoardSite {
    flags: u8,
    header: usize,
    insert: usize,
    count: usize,
}
fn square_header(flags: u8, n: usize) -> Vec<u8> {
    debug_assert!(n <= 128);
    let mut head = vec![
        flags
            | match n {
                0 => 0,
                1 => 1,
                2 => 3,
                3 => 5,
                _ => 9,
            },
    ];
    if n > 3 {
        head.extend((n as u16).to_be_bytes());
    }
    head
}
fn word(data: &[u8]) -> u32 {
    u32::from_be_bytes(data[..4].try_into().unwrap())
}
// Mask import may create an otherwise absent endpoint. Never let that
// endpoint be a save position outside the downloadable stock grid.
fn contained_edges(coord: Coord, radius: i32, mask: &[u8; 64]) -> bool {
    let (x, y) = coord;
    let (cx, cy, _) = crate::prepared_terrain::PREPARED_SPAWN;
    let (cx, cy) = (cx / 8, cy / 8);
    !(y == cy - radius && mask[..8].iter().any(|v| v & 1 != 0)
        || x == cx + radius && mask[7..].iter().step_by(8).any(|v| v & 2 != 0)
        || y == cy + radius && mask[56..].iter().any(|v| v & 4 != 0)
        || x == cx - radius && mask.iter().step_by(8).any(|v| v & 8 != 0))
}
impl Map {

    pub(super) fn landing(&self, xy: Coord) -> bool {
        self.2.landing(xy)
    }
    pub(super) fn audit(&self) -> Audit {
        self.1
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
    /// Called after the bootstrap has validated all coordinates and masks.
    pub fn index(body: &[u8], file: std::fs::File) -> io::Result<Self> {
        Self::index_storage(body, file, false, &Default::default())
    }
    pub(super) fn index_storage(
        body: &[u8],
        file: std::fs::File,
        structural: bool,
        decor: &std::collections::HashSet<u32>,
    ) -> io::Result<Self> {
        let mut rest = body
            .get(HEADER_LEN..)
            .ok_or_else(|| io::Error::other("terrain header"))?;
        let side = word(&body[60..]) as i32;
        let count = patch_count(side).map_err(io::Error::other)?;
        let mut chunks = HashMap::with_capacity(count);
        let pager = Pager::new(file);
        let audit = match <[u8; 32]>::try_from(digest(&SHA256, body).as_ref()).unwrap() {
            TERRAIN => Audit::Original,
            EXPANDED => Audit::Expanded,
            _ => Audit::None,
        };
        let mut geometry = Geometry::default();
        let mut budget = 512usize << 20;
        for _ in 0..count {
            let c = parse_chunk_record(rest).map_err(io::Error::other)?;
            if !contained_edges((c.wx, c.wy), side / 2, c.walk_mask) {
                return Err(io::Error::other("walk mask leaves the prepared grid"));
            }
            budget = budget
                .checked_sub(c.raw_len as usize)
                .ok_or_else(|| io::Error::other("terrain inflation budget"))?;
            let raw = Overlay::load(c.compressed, c.crc, c.raw_len)
                .map_err(|e| io::Error::other(format!("chunk {},{}: {e}", c.wx, c.wy)))?;
            let objects = objects::index(c.object_state)?;
            objects::bind(&objects, c.object_state, &raw.base, &raw.directory)?;
            geometry.services.record_roofs(
                (c.wx, c.wy),
                raw.directory.squares.iter().filter_map(|&(sq, at, _, _)| {
                    (raw.base[at] & 32 != 0).then_some(sq)
                }),
            );
            if structural && audit != Audit::None
                && let Some(surface) = ground::Surface::bind(&raw, c.walk_mask)
            {
                geometry.ground.insert((c.wx, c.wy), surface);
            }
            // Discard decoded terrain after verification, except for the
            // small subset needed to compose authorized overlays.
            // The original switches and containers share opening chunks.
            // Retention is not an interaction grant: room validation and
            // grouping take place across the entire expanded map.
            if raw.directory.plain_ground != 0 {
                geometry
                    .plain
                    .insert((c.wx, c.wy), raw.directory.plain_ground);
            }
            let curtains = raw.directory.objects.iter().any(|o| o.class == 8);
            let mut candidate = curtains;
            if audit == Audit::Expanded {
                geometry.masks.insert((c.wx, c.wy), *c.walk_mask);
                for o in &raw.directory.objects {
                    candidate |= o.appliance != 0
                        || o.storage.is_some()
                        || (o.class == 29 && super::lamps::indoor(word(&raw.base[o.start + 3..])));
                    if !(0..64).contains(&o.square) {
                        continue;
                    }
                    let sq = i32::from(o.square);
                    let xy = (c.wx * 8 + sq % 8, c.wy * 8 + sq / 8);
                    if matches!(o.class, 22 | 29)
                        || (o.class == 17
                            && (117792..117888).contains(&word(&raw.base[o.start + 3..])))
                    {
                        candidate = true;
                    }
                    if o.class == 27 {
                        let bit = match raw.base[o.payload] {
                            0 => 1,
                            2 => 8,
                            4 => 4,
                            6 => 2,
                            _ => unreachable!(),
                        };
                        *geometry.barriers.entry(xy).or_default() |= bit;
                    } else if matches!(o.class, 17 | 26)
                        && o.payload == o.start + 8
                        && raw.base[o.payload] == 0
                    {
                        candidate = true;
                    }
                }
            }
            let original_storage = if structural && audit == Audit::Original {
                geometry.storage_masks.insert((c.wx, c.wy), *c.walk_mask);
                raw.directory.objects.iter().any(|obj| obj.storage.is_some())
            } else {
                false
            };
            let retain = original_storage
                || (structural && audit != Audit::None && !raw.directory.corpses.is_empty())
                || (audit == Audit::Original && curtains)
                || super::doors::Doors::covers(audit, (c.wx, c.wy))
                || (audit == Audit::Expanded
                    && (candidate
                        || super::power::touches((c.wx, c.wy))
                        || raw.directory.room_switches(&raw.base).next().is_some()));
            // A room may span chunks. Keep matching decorations even when
            // the page has no interactive objects and is about to go cold.
            if !retain && !decor.is_empty() && audit != Audit::None {
                raw.directory.visit_sprites(&raw.base, |square, sprite| {
                    if decor.contains(&sprite) && geometry.loot_decor.len() < 262_144 {
                        let n = i32::from(square);
                        let sq = n.rem_euclid(64);
                        let tile = (c.wx * 8 + sq % 8, c.wy * 8 + sq / 8, n.div_euclid(64));
                        geometry.loot_decor.push((tile, sprite));
                    }
                }).ok_or_else(|| io::Error::other("invalid room decoration extent"))?;
                if geometry.loot_decor.len() == 262_144 {
                    return Err(io::Error::other("room decoration directory full"));
                }
            }
            let page = || {
                pager.page(
                    body.len() - rest.len() + crate::chunk_record::HEADER_LEN,
                    c.compressed,
                )
            };
            if !c.object_state.is_empty() {
                let offset = body.len()
                    - c.rest.len()
                    - crate::chunk_record::WALK_MASK_LEN
                    - c.object_state.len();
                geometry.paged.insert(
                    (c.wx, c.wy),
                    Backing {
                        original: page(),
                        state: Some(pager.page(offset, c.object_state)),
                        door_offsets: Vec::new(),
                    },
                );
            }
            let data = if retain {
                let bytes: Arc<[u8]> = c.compressed.into();
                geometry
                    .backing
                    .insert((c.wx, c.wy), (page(), bytes.clone()));
                Data::Resident(bytes)
            } else {
                page()
            };
            chunks.insert(
                (c.wx, c.wy),
                Chunk {
                    data,
                    state: c.object_state.into(),
                    objects,
                    overlay: retain.then(|| Box::new(raw)),
                    crc: c.crc,
                },
            );
            rest = c.rest;
        }
        if !rest.is_empty() || chunks.len() != count {
            return Err(io::Error::other("invalid terrain index"));
        }
        Ok(Self(chunks, audit, geometry))
    }

    // Candidate slots need their raw bytes only while building catalogs.
    // Return every unclaimed chunk to the authenticated cold-page path.
    pub(super) fn finish_catalogs(&mut self) {
        let mut geometry = std::mem::take(&mut self.2);
        self.2.paged = geometry.paged;
        self.2.folded = geometry.folded;
        self.2.ground = geometry.ground;
        for (coord, (page, original)) in std::mem::take(&mut geometry.backing) {
            let chunk = self.0.get_mut(&coord).unwrap();
            let overlay = chunk.overlay.as_mut().unwrap();
            let projection = &overlay.projection;
            if projection.doors.is_empty()
                && projection.folds.is_empty()
                && projection.boards.is_empty()
                && projection.curtains.is_empty()
                && projection.lights.is_empty()
                && projection.loot.is_empty()
                    && projection.storage.is_empty()
                && projection.ground.is_empty()
                && !self.2.ground.contains_key(&coord)
                && projection.power.is_empty()
                && !(self.1 == Audit::Expanded && super::power::touches(coord))
            {
                chunk.overlay = None;
                chunk.data = page;
            } else {
                let backing = self.2.paged.entry(coord).or_insert_with(|| Backing {
                    original: page,
                    state: None,
                    door_offsets: Vec::new(),
                });
                backing.door_offsets = chunk
                    .objects
                    .iter()
                    .filter(|e| e.hash == objects::DOOR)
                    .map(|e| e.offset as usize)
                    .collect();
                overlay.packed = Some((original, overlay.base.len()));
                overlay.base = Vec::new();
                overlay.directory = raw::Directory::default();
            }
        }
        self.activate_surfaces();
        for chunk in self.0.values_mut() {
            chunk.objects = Box::default();
        }
    }
    // Test-only immediate inspection, bypassing the normal worker queue.

    pub(in crate::server) fn script_load_revision(&self)->u64 { self.2.load_revision }
    pub(in crate::server) fn script_residency(&self,coord:Coord)->Option<u64> {
        let chunk=self.0.get(&coord)?;
        if matches!(chunk.data,Data::Cold(_)) {return None}
        Some(self.2.hot_revision.get(&coord).copied().unwrap_or(0))
    }
    pub(super) fn unload(&mut self, peers: &[super::Peer]) {
        // Build the union once rather than walking the entire peer list
        // for each hot page. A pending read alone is not a residency pin.
        if self.2.hot.is_empty() {
            return;
        }
        let mut pinned = std::collections::HashSet::new();
        for peer in peers {
            let view = &peer.downloads;
            pinned.extend(view.received.keys().copied());
            pinned.extend(view.staged.keys().copied());
            if view.offset != 0 && let Some(id) = view.queue.front() {
                pinned.insert(view.ids[id].coord);
            }
        }
        self.2.hot.retain(|&coord| {
            if pinned.contains(&coord) {
                return true;
            }
            self.2.hot_revision.remove(&coord);
            let page = &self.2.paged[&coord];
            let chunk = self.0.get_mut(&coord).unwrap();
            debug_assert!(!matches!(chunk.data, Data::Cold(_)));
            let (raw_len, edits, projection) = if let Some(overlay) = chunk.overlay.take() {
                let (_, raw_len) = overlay.packed.expect("hot original");
                (raw_len, overlay.edits, Some(Box::new(overlay.projection)))
            } else {
                (0, BTreeMap::new(), None)
            };
            let doors = page
                .door_offsets
                .iter()
                .map(|&at| (at, chunk.state[at..at + 3].try_into().unwrap()))
                .collect();
            chunk.state = Box::default();
            chunk.data = Data::Cold(Arc::new(Cold {
                original: page.original.clone(),
                state: page.state.clone(),
                doors,
                raw_len,
                verified: Some((chunk.data.len(), chunk.crc)),
                projection,
                edits,
            }));
            false
        });
    }


    pub(super) fn base(&self, coord: Coord) -> Option<&[u8]> {
        let overlay = self.0.get(&coord)?.overlay.as_ref()?;
        (!overlay.base.is_empty()).then_some(overlay.base.as_slice())
    }
    pub(super) fn object(&self, xy: Coord, slot: u8) -> Option<raw::Object> {
        let overlay = self
            .0
            .get(&(xy.0.div_euclid(8), xy.1.div_euclid(8)))?
            .overlay
            .as_ref()?;
        let square = xy.0.rem_euclid(8) + xy.1.rem_euclid(8) * 8;
        overlay.directory.get(square as i16, slot.into()).copied()
    }
    pub(super) fn compact_navigation(&mut self, world: &mut crate::world::World) {
        world.compact_stock([
            std::mem::take(&mut self.2.fences),
            std::mem::take(&mut self.2.tall),
        ]);
    }
    pub(super) fn generated(&self, (x, y): Coord) -> bool {
        self.2.generated.contains(&(x / 8, y / 8))
    }
    // On the opening's own face, IsoBarricade inserts directly after
    // the opening. Do not shift any later addressable or sparse slots.
    pub(super) fn board_site(
        &self,
        (x, y, z): (i32, i32, i32),
        slot: u8,
        insert: usize,
        north: bool,
    ) -> Option<BoardSite> {
        let c = self.0.get(&(x / 8, y / 8))?;
        let o = c.overlay.as_ref()?;
        let sq = (x % 8 + y % 8 * 8 + z * 64) as i16;
        let &(_, header, end, count) = o.directory.squares.iter().find(|s| s.0 == sq)?;
        if count >= 128
            || insert > end
            || (insert == end) != (usize::from(slot) + 1 == count)
            || o.directory.objects.iter().any(|s| {
                s.square == sq
                    && (s.class == 27
                        || (s.slot > slot && !curtains::terminal(o, *s, end, north, false)))
            })
            || c.objects
                .iter()
                .any(|s| s.key.0 == sq as u16 && s.key.1 > u16::from(slot))
        {
            return None;
        }
        Some(BoardSite {
            flags: o.base[header] & 0x70,
            header,
            insert,
            count,
        })
    }
    pub(super) fn reverse_board_site(
        &self,
        (x, y, z): (i32, i32, i32),
        north: bool,
    ) -> Option<(BoardSite, u8)> {
        let c = self.0.get(&(x / 8, y / 8))?;
        let o = c.overlay.as_ref()?;
        let sq = (x % 8 + y % 8 * 8 + z * 64) as i16;
        let &(_, header, end, count) = o.directory.squares.iter().find(|s| s.0 == sq)?;
        if !(1..=126).contains(&count) || c.objects.iter().any(|s| s.key.0 == sq as u16) {
            return None;
        }
        let mut curtain = None;
        for &s in o.directory.objects.iter().filter(|s| s.square == sq) {
            if !curtains::terminal(o, s, end, north, true) {
                return None;
            }
            curtain = Some(s.start);
        }
        let start = header + if count > 3 { 3 } else { 1 };
        let (insert, slot) =
            raw::reverse_slot(&o.base, start..end, count, &self.2.floors, curtain)?;
        Some((
            BoardSite {
                flags: o.base[header] & 0x70,
                header,
                insert,
                count,
            },
            slot,
        ))
    }
    // Both attachments are addressed in the immutable source square. A
    // matching curtain and its board can have the same insertion byte.
    pub(super) fn publish_boards(
        &mut self,
        coord: Coord,
        board: BoardEdit,
        cover: Option<CoverEdit>,
    ) {
        let BoardEdit {
            site,
            key,
            health,
            object,
        } = board;
        self.0
            .get_mut(&coord)
            .unwrap()
            .facility(|projection, edits| {
                projection.boards.retain(|&(k, _)| k != key);
                projection.boards.push((key, health));
                let BoardSite {
                    flags,
                    header,
                    insert,
                    count,
                } = site;
                let mut dirty = edits.remove(&header).is_some();
                dirty |= edits.remove(&insert).is_some();
                let mut n = count;
                let mut special = Vec::new();
                if health[0] != 0 {
                    n += 1;
                    special.push(2);
                    special.extend(object);
                }
                let mut end = insert;
                if let Some((index, m, state)) = cover {
                    projection.curtains.retain(|&(id, _)| id != index);
                    projection.curtains.push((index, state));
                    debug_assert_eq!(m.header, header);
                    debug_assert!(m.start >= insert);
                    dirty |= edits.remove(&m.start).is_some();
                    let body = m.body(state);
                    n = n - usize::from(m.baked.is_some()) + usize::from(body.is_some());
                    if state != m.initial() {
                        let mut bytes = Vec::new();
                        if let Some(b) = body {
                            bytes.push(2);
                            bytes.extend(b);
                        }
                        let old_end = m.start + if m.baked.is_some() { 22 } else { 0 };
                        if m.start == insert {
                            special.extend(bytes);
                            end = old_end;
                        } else {
                            edits.insert(m.start, (old_end, bytes));
                            dirty = true;
                        }
                    }
                }
                if n != count {
                    edits.insert(
                        header,
                        (
                            header + if count > 3 { 3 } else { 1 },
                            square_header(flags, n),
                        ),
                    );
                    dirty = true;
                }
                if end != insert || !special.is_empty() {
                    edits.insert(insert, (end, special));
                    dirty = true;
                }
                dirty
            });
    }
    pub(super) fn portable_lights(&self) -> impl Iterator<Item = (Coord, raw::Object, &[u8])> {
        self.0
            .iter()
            .filter_map(|(&coord, c)| Some((coord, c.overlay.as_ref()?)))
            .flat_map(|((cx, cy), overlay)| {
                overlay
                    .directory
                    .objects
                    .iter()
                    .filter(|o| {
                        o.class == 29
                            && overlay.base[o.payload] == 0
                            && overlay.base[o.payload + 10] == 1
                    })
                    .map(move |&o| {
                        let sq = i32::from(o.square).rem_euclid(64);
                        (
                            (cx * 8 + sq % 8, cy * 8 + sq / 8),
                            o,
                            overlay.base.as_slice(),
                        )
                    })
            })
    }
    pub(super) fn room_switches(&self) -> impl Iterator<Item = (Coord, raw::Object, &[u8])> {
        self.0
            .iter()
            .filter_map(|(&coord, c)| Some((coord, c.overlay.as_ref()?)))
            .flat_map(move |((wx, wy), overlay)| {
                let generated = self.2.generated.contains(&(wx, wy));
                overlay
                    .directory
                    .objects
                    .iter()
                    .copied()
                    .filter(move |o| {
                        o.class == 29
                            && (generated || (0..64).contains(&o.square))
                            && overlay.base[o.payload] == 1
                    })
                    .map(move |o| {
                        let sq = i32::from(o.square).rem_euclid(64);
                        (
                            (wx * 8 + sq % 8, wy * 8 + sq / 8),
                            o,
                            overlay.base.as_slice(),
                        )
                    })
            })
    }
    pub(super) fn garage_member(&self, sprite: u32) -> Option<u8> {
        let n = *self.2.garages.get(&sprite)?;
        ((1..=3).contains(&n) && self.2.garages.get(&sprite.checked_add(8)?) == Some(&(n + 3)))
            .then_some(n)
    }
    pub(super) fn generated_cells(&self) -> Vec<Coord> {
        let mut cells: Vec<_> = self
            .2
            .generated
            .iter()
            .map(|&(x, y)| (x / 32, y / 32))
            .collect();
        cells.sort_unstable();
        cells.dedup();
        cells
    }
    pub(super) fn opening_sites(&self) -> impl Iterator<Item = (Coord, raw::Object, u32)> {
        self.sites(false)
    }
    pub(super) fn sites(&self, generated: bool) -> impl Iterator<Item = (Coord, raw::Object, u32)> {
        self.0
            .iter()
            .filter(move |(coord, _)| self.2.generated.contains(coord) == generated)
            .filter_map(|(&coord, c)| Some((coord, c.overlay.as_ref()?)))
            .flat_map(move |((wx, wy), overlay)| {
                overlay.directory.objects.iter().filter_map(move |&o| {
                    if (!generated && !(0..64).contains(&o.square))
                        || !matches!(o.class, 17 | 26)
                        || o.payload != o.start + 8
                    {
                        return None;
                    }
                    let sq = i32::from(o.square).rem_euclid(64);
                    let z = i32::from(o.square).div_euclid(64);
                    let xy = (wx * 8 + sq % 8, wy * 8 + sq / 8);
                    let sprite = word(&overlay.base[o.start + 3..]);
                    let north = if o.class == 17 {
                        overlay.base[o.payload + 2] == 1
                    } else {
                        if generated {
                            overlay.base[o.payload + 1] == 1
                        } else {
                            sprite & 1 != 0
                        }
                    };
                    if generated {
                        // The bake cut masks off at its boundary. Only allow
                        // edges between actual lot pages, not clipped seams.
                        let other = if north {
                            (xy.0, xy.1 - 1)
                        } else {
                            (xy.0 - 1, xy.1)
                        };
                        if !self
                            .2
                            .generated
                            .contains(&(other.0.div_euclid(8), other.1.div_euclid(8)))
                        {
                            return None;
                        }
                    }
                    self.2.clear_at(xy, north, z).then_some((xy, o, sprite))
                })
            })
    }
    pub(super) fn lock_code(&self, xy: Coord, index: u8) -> Option<(usize, i32)> {
        let chunk = self.0.get(&(xy.0 / 8, xy.1 / 8))?;
        let key = ((xy.0 % 8 + xy.1 % 8 * 8) as u16, u16::from(index));
        let entry = &chunk.objects[chunk.objects.binary_search_by_key(&key, |e| e.key).ok()?];
        let at = entry.offset as usize;
        (entry.hash == objects::DOOR).then(|| (at, word(&chunk.state[at + 3..]) as i32))
    }
    pub(super) fn empty_supply_list(&self, coord: Coord) -> Option<usize> {
        let overlay = self.0.get(&coord)?.overlay.as_ref()?;
        let at = overlay.directory.generator_list;
        (overlay.base[at..at + 2] == [0, 0]).then_some(at)
    }
    pub(super) fn publish_supply(
        &mut self,
        coord: Coord,
        at: usize,
        sites: impl Iterator<Item = Coord>,
    ) {
        let mut bytes = vec![0, 0];
        for (x, y) in sites {
            bytes[1] += 1;
            bytes.extend(x.to_be_bytes());
            bytes.extend(y.to_be_bytes());
            bytes.push(0);
        }
        self.0
            .get_mut(&coord)
            .expect("supply page")
            .facility(|_, edits| {
                if bytes.len() == 2 {
                    return edits.remove(&at).is_some();
                }
                edits.insert(at, (at + 2, bytes));
                true
            });
    }
    // Negative projection IDs are appliances and lamps, positive IDs generators.
    pub(super) fn publish_power(
        &mut self,
        coord: Coord,
        key: i32,
        value: i64,
        original: Range<usize>,
        bytes: Option<Vec<u8>>,
    ) {
        self.0
            .get_mut(&coord)
            .unwrap()
            .facility(|projection, edits| {
                projection.power.retain(|(k, _)| *k != key);
                projection.power.push((key, value));
                if let Some(bytes) = bytes {
                    projection.power_ranges.insert(original.start, (original.end, key));
                    edits.insert(original.start, (original.end, bytes));
                    true
                } else {
                    projection.power_ranges.remove(&original.start);
                    edits.remove(&original.start).is_some()
                }
            });
    }
    pub(super) fn closed_door(
        &self,
        coord: Coord,
        square: u16,
        index: u8,
        locked: bool,
    ) -> Option<usize> {
        let chunk = self.0.get(&coord)?;
        let key = (square, u16::from(index));
        let at = chunk.objects.binary_search_by_key(&key, |e| e.key).ok()?;
        let entry = &chunk.objects[at];
        let offset = entry.offset as usize;
        (entry.hash == objects::DOOR && chunk.state[offset..offset + 3] == [0, u8::from(locked), 0])
            .then_some(offset)
    }
    pub(super) fn unlocked_window(&self, coord: Coord, square: u16, index: u8) -> bool {
        let Some(chunk) = self.0.get(&coord) else {
            return false;
        };
        let key = (square, u16::from(index));
        chunk
            .objects
            .binary_search_by_key(&key, |e| e.key)
            .ok()
            .is_some_and(|at| {
                let e = &chunk.objects[at];
                e.hash == objects::WINDOW && chunk.state[e.offset as usize] == 0
            })
    }

    /// Bound the final overlay without paging in an unloaded region. Count
    /// replacements only once and leave room for zlib and other fixtures.
    fn editable_page(
        &self,
        coord: Coord,
    ) -> Option<(usize, &BTreeMap<usize, (usize, Vec<u8>)>, &Projection)> {
        let chunk = self.0.get(&coord)?;
        Some(match &chunk.data {
            Data::Cold(c) => (c.raw_len, &c.edits, c.projection.as_deref()?),
            _ => {
                let o = chunk.overlay.as_ref()?;
                let len = o.packed.as_ref().map_or(o.base.len(), |(_, len)| *len);
                (len, &o.edits, &o.projection)
            }
        })
    }
    pub(super) fn power_fits(
        &self,
        coord: Coord,
        key: i32,
        original: Range<usize>,
        payload: usize,
    ) -> bool {
        let Some((len, edits, projection)) = self.editable_page(coord) else {
            return false;
        };
        if original.start >= original.end || original.end > len {
            return false;
        }
        let mut size = len;
        let mut at = 0;
        for (&start, (end, bytes)) in edits {
            if start < at || start > *end || *end > len {
                return false;
            }
            at = *end;
            let power = projection.power_ranges.get(&start);
            if start == original.start {
                if power != Some(&(original.end, key)) || *end != original.end {
                    return false;
                }
                continue;
            }
            if start < original.end && *end > original.start
                || power.is_some_and(|&(_, owner)| owner == key)
            {
                return false;
            }
            let width = *end - start;
            // An empty socket must be able to regain its original bulb.
            // Reserve any larger active image as well, only once.
            let used = if power.is_some() { bytes.len().max(width) } else { bytes.len() };
            size = size - width + used;
        }
        let limit = crate::chunk_record::MAX_RAW_LEN.min(crate::chunk_record::MAX_COMPRESSED_LEN);
        size.saturating_add(payload.saturating_sub(original.len())) <= limit as usize - (64 << 10)
    }
    pub(super) fn storage_fits(&self, coord: Coord, page: &StoragePage) -> bool {
        let Some((len, edits, projection)) = self.editable_page(coord) else {
            return false;
        };
        if page.edits.is_empty() {
            return true;
        }
        if page.edits.iter().any(|(&start, (end, _))| {
            projection.power_ranges.range(..(*end).max(start.saturating_add(1))).next_back()
                .is_some_and(|(&power, &(stop, _))| power == start || stop > start)
        }) {
            return false;
        }
        let mut size = len;
        let prior = edits.iter().filter(|(k, _)| !page.edits.contains_key(k));
        for (&start, (end, bytes)) in prior.chain(&page.edits) {
            if start > *end || *end > len || end - start > size {
                return false;
            }
            let width = *end - start;
            let used = if projection.power_ranges.contains_key(&start) {
                bytes.len().max(width)
            } else {
                bytes.len()
            };
            size = size - width + used;
        }
        let limit = crate::chunk_record::MAX_RAW_LEN.min(crate::chunk_record::MAX_COMPRESSED_LEN);
        size <= limit as usize - (64 << 10)
    }
    pub(super) fn publish_storage(&mut self, coord: Coord, page: StoragePage) {
        self.0
            .get_mut(&coord)
            .expect("storage page")
            .facility(|projection, edits| {
                let dirty = !page.edits.is_empty();
                projection.storage.retain(|(key, _)| {
                    page.views.binary_search_by_key(key, |v| v.0).is_err()
                });
                projection.storage.extend(page.views);
                for (tile, view) in page.ground {
                    if let Some((_, prior)) = projection.ground.iter_mut().find(|(k, _)| *k == tile) {
                        *prior = view;
                    } else {
                        projection.ground.push((tile, view));
                    }
                }
                edits.extend(page.edits);
                dirty
            });
    }
    pub(super) fn publish_loot(
        &mut self,
        coord: Coord,
        loot: Vec<(u16, Vec<i32>)>,
        changes: Vec<(Range<usize>, Vec<u8>)>,
    ) {
        self.0
            .get_mut(&coord)
            .expect("indexed chunk")
            .facility(|projection, edits| {
                // Before first loot there are no byte edits. Recompressing
                // just to install a projection would record a different
                // extent from the original stream restored after eviction.
                let dirty = !changes.is_empty();
                for (range, bytes) in changes {
                    edits.insert(range.start, (range.end, bytes));
                }
                projection.loot = loot;
                dirty
            });
    }
    pub(super) fn publish_opening(
        &mut self,
        coord: Coord,
        key: i32,
        at: usize,
        door_state_at: Option<usize>,
        sprite: u32,
        latch: Latch,
    ) {
        self.0
            .get_mut(&coord)
            .expect("indexed door chunk")
            .edit(|overlay, state| {
                overlay.projection.doors.retain(|(id, _)| *id != key);
                overlay.projection.doors.push((key, latch));
                let open = latch == Latch::Open;
                // A window's sparse record stores its lock only, never its sash.
                let mut unlocked = false;
                if let Some(state_at) = door_state_at {
                    state[state_at] = u8::from(open);
                    // Both lock flags are independent of the sprite range.
                    for (offset, state_index, value) in [
                        (
                            at + 6,
                            state_at + 1,
                            u8::from(matches!(latch, Latch::Locked | Latch::Keyed)),
                        ),
                        (at + 28, state_at + 2, u8::from(latch == Latch::Keyed)),
                    ] {
                        state[state_index] = value;
                        if overlay.base[offset] == value {
                            unlocked |= overlay.edits.remove(&offset).is_some();
                        } else if overlay
                            .edits
                            .get(&offset)
                            .is_none_or(|(_, v)| v != &[value])
                        {
                            overlay.edits.insert(offset, (offset + 1, vec![value]));
                            unlocked = true;
                        }
                    }
                }
                if open {
                    let mut replacement = sprite.to_be_bytes().to_vec();
                    replacement.extend([overlay.base[at + 4], 1]);
                    overlay.edits.insert(at, (at + 6, replacement));
                } else if overlay.edits.remove(&at).is_none() && !unlocked {
                    return false;
                }
                true
            });
    }
    // A room can have multiple sites in one chunk. Apply all their edits
    // before recompressing once. Subscriptions track sites, not room IDs.
    pub(super) fn publish_lights(
        &mut self,
        coord: Coord,
        sites: impl Iterator<Item = (i32, usize)>,
        on: bool,
        baked: bool,
    ) {
        self.0
            .get_mut(&coord)
            .expect("indexed switch chunk")
            .facility(|projection, edits| {
                let mut dirty = false;
                for (site, at) in sites {
                    projection.lights.retain(|(id, _)| *id != site);
                    projection.lights.push((site, on));
                    if baked == on {
                        dirty |= edits.remove(&at).is_some();
                    } else {
                        edits.insert(at, (at + 1, vec![u8::from(on)]));
                        dirty = true;
                    }
                }
                dirty
            });
    }
    pub fn readiness(&self, x: i16, y: i16, range: u8) -> Option<Vec<u8>> {
        if !(5..=19).contains(&range) || range.is_multiple_of(2) {
            return None;
        }
        // The actual client grid differs from clamped server cell coverage.
        let (left,top,range)=cell_origin(x,y,range);
        let side = 1 + (i32::from(range) - 1 + 7) / 8;
        let mut f=crate::server::network_frame::PacketKind::ServerMap.start_packet();
        f.push(0);
        f.extend(i32::from(x).to_be_bytes());
        f.extend(i32::from(y).to_be_bytes());
        f.push(range);
        for cy in top..top+side {
            for cx in left..left+side {
                f.push(u8::from((0..8).all(|dx| {
                    (0..8).all(|dy| self.0.contains_key(&(cx * 8 + dx, cy * 8 + dy)))
                })));
            }
        }
        Some(f)
    }

    pub(super) fn objects(&self, downloads: &mut Downloads, data: &[u8]) -> bool {
        if data.len() < 4
            || word(data) as usize > BATCH * 2
            || !word(data).is_multiple_of(2)
            || data.len() != 4 + word(data) as usize * 2
        {
            return false;
        }
        let Some(view)=downloads.view else {return false};
        // Bound duplicates and prefetches to the current one-strip window.
        // A request alone cannot grant a subscription.
        let mut seen:std::collections::HashSet<_>=downloads.object_requests.iter().copied().collect();
        for pair in data[4..].as_chunks::<4>().0 {
            let x = i16::from_be_bytes([pair[0], pair[1]]);
            let y = i16::from_be_bytes([pair[2], pair[3]]);
            let coord = (x.into(), y.into());
            if view.permits(coord) && self.0.contains_key(&coord) && seen.insert(coord) {
                downloads.object_requests.push_back(coord);
            }
        }
        true
    }
    pub(super) fn pending_object_frame(&self,downloads:&mut Downloads)->Result<Option<Vec<u8>>,()> {
        for _ in 0..downloads.object_requests.len() {
            let coord=downloads.object_requests[0];
            if !downloads.received_chunk(coord) || downloads.refreshing(coord) {
                downloads.object_requests.rotate_left(1);
                continue
            }
            let chunk=self.0.get(&coord).ok_or(())?;
            let merged;
            let state=if let Some(changes)=self.2.folded.get(&coord) {
                merged=folds::state(&chunk.state,changes).ok_or(())?;
                merged.as_slice()
            } else {chunk.state.as_ref()};
            if state.is_empty() {
                downloads.object_requests.pop_front();
                continue
            }
            if state.len()+7>1<<20 {return Err(())}
            let mut f=crate::server::network_frame::PacketKind::ChunkObjectStateResponse.start_packet();
            f.extend((coord.0 as i16).to_be_bytes());
            f.extend((coord.1 as i16).to_be_bytes());
            f.extend_from_slice(state);
            return Ok(Some(f))
        }
        Ok(None)
    }
}

#[derive(Clone, Default)]
struct Projection {
    folds: Vec<(FoldId, bool)>,
    curtains: Vec<(usize, i64)>,
    boards: Vec<((i32, bool), [u16; 4])>,
    loot: Vec<(u16, Vec<i32>)>,
    storage: Vec<(u16, Arc<StorageView>)>,
    ground: Vec<((i32, i32, i32), Arc<GroundView>)>,
    doors: Vec<(i32, Latch)>,
    lights: Vec<(i32, bool)>,
    power: Vec<(i32, i64)>,
    // Original intervals of active power replacements. Retained through
    // cold/resident transitions and never sent to the viewer.
    power_ranges: BTreeMap<usize, (usize, i32)>,
}
impl Projection {
    fn install(self, d: &mut Downloads) {
        d.seen_folds.extend(self.folds);
        d.seen_curtains.extend(self.curtains);
        d.seen_boards.extend(self.boards);
        d.seen_loot.extend(self.loot);
        d.seen_storage.extend(self.storage);
        d.seen_ground.extend(self.ground);
        d.seen_doors.extend(self.doors);
        d.seen_lights.extend(self.lights);
        d.seen_power.extend(self.power);
    }
    // A loading client can enter during a repeat download. Suspend its
    // previous view until the new snapshot completes or is cancelled.
    fn withdraw(&self, d: &mut Downloads) -> Self {
        fn take<K: Copy + Eq + std::hash::Hash, V>(
            keys: &[(K, V)],
            map: &mut HashMap<K, V>,
        ) -> Vec<(K, V)> {
            keys.iter()
                .filter_map(|(k, _)| map.remove(k).map(|v| (*k, v)))
                .collect()
        }
        Self {
            folds: take(&self.folds, &mut d.seen_folds),
            curtains: take(&self.curtains, &mut d.seen_curtains),
            boards: take(&self.boards, &mut d.seen_boards),
            loot: take(&self.loot, &mut d.seen_loot),
            storage: take(&self.storage, &mut d.seen_storage),
            ground: take(&self.ground, &mut d.seen_ground),
            doors: take(&self.doors, &mut d.seen_doors),
            lights: take(&self.lights, &mut d.seen_lights),
            power: take(&self.power, &mut d.seen_power),
            power_ranges: self.power_ranges.clone(),
        }
    }
}
// Only the front request can own a split snapshot. Never copy the pending
// queue, pin an immutable chunk or hold up another connection's simulation.
struct Split {
    bytes: Arc<[u8]>,
    crc: u32,
    install: Option<Projection>,
    cancelled: Projection,
}
#[derive(Clone, Copy)]
struct Request {
    coord: Coord,
    crc: u32,
    expired: bool,
}
impl Request {
    fn unpack_chunk(bytes: &[u8], view: view::View) -> Option<(u32, Self)> {
        let coord = (word(&bytes[4..]) as i32, word(&bytes[8..]) as i32);
        // The protocol uses a long for an unsigned CRC32.
        if word(&bytes[12..]) != 0 { return None; }
        Some((word(bytes), Self {
            coord, crc: word(&bytes[16..]), expired: !view.permits(coord),
        }))
    }
}

struct ChunkFragment<'a> {
    request: u32,
    image: &'a [u8],
    offset: usize,
}
impl ChunkFragment<'_> {
    fn has_data(&self) -> bool { self.offset < self.image.len() }

    fn encode_fragment(self) -> io::Result<Vec<u8>> {
        if !self.has_data() || self.offset % PART != 0 {
            return Err(io::Error::other("invalid terrain fragment offset"));
        }
        let size = self.image.len();
        let n = PART.min(size - self.offset);
        let mut frame = crate::server::network_frame::PacketKind::SentChunk.start_packet();
        frame.extend(self.request.to_be_bytes());
        for field in [size.div_ceil(PART), self.offset / PART, size, self.offset, n] {
            frame.extend((field as u32).to_be_bytes());
        }
        frame.extend(&self.image[self.offset..self.offset+n]);
        Ok(frame)
    }
}
#[derive(Default)]
pub struct Downloads {
    queue: VecDeque<u32>,
    ids: HashMap<u32, Request>,
    pending: pending::Waiting,
    reads: HashMap<Coord, reader::Ticket>,
    offset: usize,
    split: Option<Box<Split>>,
    view: Option<view::View>,
    received: HashMap<Coord, u32>,
    pub(super) object_requests:VecDeque<Coord>,
    staged: HashMap<Coord, view::Staged>,
    pub completed: u64,
    pub matching_crcs: u64,
    pub(super) seen_loot: HashMap<u16, Vec<i32>>,
    pub(super) seen_storage: HashMap<u16, Arc<StorageView>>,
    pub(super) seen_ground: HashMap<(i32, i32, i32), Arc<GroundView>>,
    pub(super) seen_power: HashMap<i32, i64>,
    pub(super) seen_boards: HashMap<(i32, bool), [u16; 4]>,
    pub(super) seen_folds: HashMap<FoldId, bool>,
    pub(super) seen_curtains: HashMap<usize, i64>,
    pub(super) seen_doors: HashMap<i32, Latch>,
    pub(super) seen_lights: HashMap<i32, bool>,
}
fn records(body: &[u8], width: usize) -> Option<std::slice::ChunksExact<'_, u8>> {
    let (count, rest) = body.split_at_checked(4)?;
    let count = word(count) as usize;
    (count <= BATCH && rest.len() == count * width).then(|| rest.chunks_exact(width))
}

#[cfg(test)]
mod request_tests {
    use super::*;

    fn request(id: u32, x: i32, y: i32, crc: u64) -> Vec<u8> {
        let mut b = id.to_be_bytes().to_vec();
        b.extend(x.to_be_bytes());
        b.extend(y.to_be_bytes());
        b.extend(crc.to_be_bytes());
        b
    }
    fn batch(rows: &[Vec<u8>]) -> Vec<u8> {
        let mut b = (rows.len() as u32).to_be_bytes().to_vec();
        for row in rows { b.extend(row); }
        b
    }
    fn downloads() -> Downloads {
        let mut d = Downloads::default();
        d.loading(super::super::Position { x: 100, y: 200, z: 0.0 });
        d
    }

    #[test]
    fn conflicting_chunk_ids_do_not_partially_enqueue() {
        let mut d = downloads();
        let first = request(7, 12, 25, 0);
        assert_eq!(d.request(&batch(&[first.clone(), first.clone()])), Some(vec![]));
        assert_eq!(d.queue.len(), 1);
        assert_eq!(d.ids.len(), 1);
        let conflict = batch(&[request(8, 12, 26, 0), request(7, 13, 25, 0)]);
        assert!(d.request(&conflict).is_none());
        assert_eq!(d.queue.iter().copied().collect::<Vec<_>>(), [7]);
        assert!(!d.ids.contains_key(&8));
    }

    #[test]
    fn malformed_chunk_batches_and_crc_high_bits_are_rejected() {
        let mut d = downloads();
        let valid = batch(&[request(7, 12, 25, 0)]);
        for n in 0..valid.len() { assert!(d.request(&valid[..n]).is_none()); }
        assert!(d.queue.is_empty());
        assert!(d.request(&batch(&[request(7, 12, 25, 1 << 32)])).is_none());
        assert!(d.request(&u32::MAX.to_be_bytes()).is_none());
        let mut trailing = valid;
        trailing.push(0);
        assert!(d.request(&trailing).is_none());
        assert!(d.ids.is_empty());
    }

    #[test]
    fn malformed_cancel_leaves_the_original_queue_intact() {
        let mut d = downloads();
        d.request(&batch(&[request(7, 12, 25, 0)])).unwrap();
        assert!(d.cancel(&[0, 0, 0, 2, 0, 0, 0, 7]).is_none());
        assert_eq!(d.queue.front(), Some(&7));
        d.cancel(&[0, 0, 0, 1, 0, 0, 0, 7]).unwrap();
        assert!(d.queue.is_empty());
        assert!(d.ids.is_empty());
    }
}
impl Downloads {
    fn unpack_requests(&self, body: &[u8]) -> Option<Vec<(u32, Request)>> {
        let view = self.view?;
        let items = records(body, 20)?;
        let mut pending = HashMap::with_capacity(items.len());
        let mut ordered = Vec::with_capacity(items.len());
        for r in items {
            let (id, request) = Request::unpack_chunk(r, view)?;
            if let Some(old) = self.ids.get(&id).or_else(|| pending.get(&id)) {
                if old.coord != request.coord || old.crc != request.crc {
                    return None;
                }
            } else {
                pending.insert(id, request);
                ordered.push((id, request));
            }
        }
        Some(ordered)
    }
    pub fn request(&mut self, body: &[u8]) -> Option<Vec<u32>> {
        // Validate the entire input before accepting any group. Pressure
        // can refuse a suffix, never admitting a conflicting request ID.
        let ordered = self.unpack_requests(body)?;
        let mut refused = Vec::new();
        for group in ordered.chunks(CHUNKS_PER_REQUEST) {
            let take = group.len().min(PENDING.saturating_sub(self.ids.len()));
            self.queue.extend(group[..take].iter().map(|&(id, _)| id));
            self.ids.extend(group[..take].iter().copied());
            refused.extend(group[take..].iter().map(|&(id, _)| id));
        }
        Some(refused)
    }
    fn control_count(&self, map: &Map, code: u8) -> usize {
        self.queue.iter().take(CHUNKS_PER_REQUEST)
            .take_while(|&&id| self.control(map, id) == Some(code)).count()
    }
    fn control_reply(&self, map: &Map, code: u8) -> Vec<u8> {
        let count = self.control_count(map, code);
        let mut frame = vec![0x86, 0, code];
        frame.extend((count as u32).to_be_bytes());
        for id in self.queue.iter().take(count) {
            frame.extend(id.to_be_bytes());
            if code == 42 {
                frame.push(1); // sameOnServer, never delete a client file
            }
        }
        frame
    }
    pub fn cancel(&mut self, body: &[u8]) -> Option<()> {
        for id in records(body, 4)?.map(word) {
            if Some(&id) == self.queue.front() {
                self.offset = 0;
                if let Some(split) = self.split.take() {
                    split.cancelled.install(self);
                }
            }
            self.ids.remove(&id);
        }
        self.queue.retain(|id| self.ids.contains_key(id));
        self.pending.held.retain(|(id, _)| self.ids.contains_key(id));
        self.pending.changed = true;
        Some(())
    }
    // Re-check every offer: a deferred send can outlive a move or edit.
    // A client CRC alone must never establish a subscription.
    fn control(&self, map: &Map, id: u32) -> Option<u8> {
        if self.offset != 0 && self.queue.front() == Some(&id) {
            return None;
        }
        let req = self.ids[&id];
        if req.expired || !self.view?.permits(req.coord) {
            return Some(44);
        }
        let Some(chunk) = map.0.get(&req.coord) else {
            return Some(44);
        };
        (req.crc != 0
            && !matches!(chunk.data, Data::Cold(_))
            && req.crc == chunk.crc
            && self.received.get(&req.coord) == Some(&req.crc))
        .then_some(42)
    }
    pub(super) fn ordered(&self, map: &Map) -> bool {
        self.queue.front().is_some_and(|id| {
            self.control(map, *id).is_some() || map.0[&self.ids[id].coord].mutable()
        })
    }
    pub(super) fn pinned(&self) -> bool {
        self.split.is_some()
    }
    // A room update addressed to an already visible switch also applies
    // to its sibling whose first download will finish *before* that ordered
    // update. Fold it into the eventual projection, not the pinned bytes,
    // CRC, cancellation rollback or a staged prefetch outside the view.
    pub(super) fn ordered_light(&mut self, coord: Coord, site: i32, on: bool) {
        if self.refreshing(coord)
            && self.view.is_some_and(|v| v.contains(coord))
            && let Some(projection) = self.split.as_mut().and_then(|s| s.install.as_mut())
            && let Some((_, seen)) = projection.lights.iter_mut().find(|(id, _)| *id == site)
        {
            *seen = on;
        }
    }
    pub(super) fn refreshing(&self, coord: Coord) -> bool {
        self.pinned()
            && self
                .queue
                .front()
                .is_some_and(|id| self.ids[id].coord == coord)
    }
    pub(super) fn offered_coord(&self) -> Option<Coord> {
        Some(self.ids.get(self.queue.front()?)?.coord)
    }

    /// Pending bytes are not a failed offer. Only an accepted fragment
    /// advances the request, even when the underlying read has completed.
    pub(super) fn offer(
        &mut self,
        map: &Map,
        reader: Option<&Reader>,
    ) -> io::Result<Option<Vec<u8>>> {
        if reader.is_some() {
            self.select_ready(map);
        }
        let Some(&id) = self.queue.front() else {
            return Ok(None);
        };
        if let Some(code) = self.control(map, id) {
            return Ok(Some(self.control_reply(map, code)));
        }
        let coord = self.ids[&id].coord;
        if reader.is_none()
            && let Data::Cold(c) = &map.0[&coord].data
        {
            self.reads.insert(coord, reader::Ticket::immediate(c)?);
        }
        let data = match (&self.split, &map.0[&coord].data) {
            (Some(split), _) => split.bytes.clone(),
            (_, Data::Resident(bytes)) => bytes.clone(),
            (_, data) if reader.is_none() && !matches!(data, Data::Cold(_)) => data.load()?,
            _ => {
                let Some(ticket) = self.reads.get(&coord) else {
                    return Ok(None);
                };
                if !ticket.matches(&map.0[&coord].data) {
                    return Ok(None);
                }
                let Some(bytes) = ticket.poll()? else {
                    return Ok(None);
                };
                bytes
            }
        };
        ChunkFragment { request: id, image: &data, offset: self.offset }
            .encode_fragment().map(Some)
    }
    /// Returns true if an older view was installed and needs reconciliation.
    pub fn committed(&mut self, map: &Map, active: bool) -> bool {
        let id = *self.queue.front().expect("only commit an offered fragment");
        if let Some(code) = self.control(map, id) {
            // A deferred offer changes nothing. On an accepted control
            // reply the queue and map still match the offered snapshot.
            let count = self.control_count(map, code);
            for id in self.queue.drain(..count) {
                self.ids.remove(&id);
            }
            if code == 42 {
                self.matching_crcs += count as u64;
            }
            return false;
        }
        let coord = self.ids[&id].coord;
        let chunk = &map.0[&coord];
        let len = self
            .split
            .as_ref()
            .map_or_else(|| chunk.data.len(), |s| s.bytes.len());
        if self.offset + PART < len {
            if self.offset == 0
                && let Some(overlay) = &chunk.overlay
            {
                // During a live refresh the existing view continues receiving
                // deltas, queued behind these bytes. Don't overwrite it later.
                let install = (!active || !self.received.contains_key(&coord))
                    .then(|| overlay.projection.clone());
                let cancelled = if active {
                    Projection::default()
                } else {
                    overlay.projection.withdraw(self)
                };
                self.split = Some(Box::new(Split {
                    bytes: chunk.data.load().expect("mutable overlays are resident"),
                    crc: chunk.crc,
                    install,
                    cancelled,
                }));
            }
            self.offset += PART;
            return false;
        }
        self.queue.pop_front();
        self.ids.remove(&id);
        self.offset = 0;
        self.completed += 1;
        if let Some(split) = self.split.take() {
            let reconcile = split.install.is_some();
            self.install(coord, split.crc, split.install);
            return reconcile;
        }
        self.install(
            coord,
            chunk.crc,
            chunk.overlay.as_ref().map(|o| o.projection.clone()),
        );
        false
    }
}
