//! Compiled multi-floor navigation for the stock host. The archive is immutable;
//! gate and obstruction decisions always live above it. A planner may visit
//! cold cells but cannot pin a route's worth of decoded masks.
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
type Coord = (i32, i32);
const SIDE: i32 = 64;
const SIZE: usize = (SIDE * SIDE) as usize;
// Only pages with climbable edges have a tail. Four bits per square:
// low north/west, tall north/west. Never set ordinary walking bits.
const WITH_CLIMBS: usize = SIZE + SIZE / 2;
pub(super) type Masks = HashMap<super::Tile, [u64; 2]>;
// Base two-player budget; distant viewers can add one 3x3 halo each.
const LIMIT: usize = 18;
const MAX_DECODED: usize = (4 << 20) / WITH_CLIMBS;
type PageKey = (Coord, i32);
type Pages = VecDeque<(PageKey, Box<[u8]>)>;

/// Generated 8x8 masks are already dense. Stage them directly into the
/// archive's 64x64 pages instead of expanding every square to a hash entry.
#[derive(Default)]
pub(super) struct Staging(HashMap<PageKey, Vec<u8>>);
impl Staging {
    pub(super) fn insert(&mut self, (cx, cy): Coord, z: i32, mut walk: u64, mask: &[u8; 64]) {
        if walk == 0 {
            return;
        }
        let (x, y) = (cx * 8, cy * 8);
        let page = self
            .0
            .entry((cell(x, y), z))
            .or_insert_with(|| vec![0; SIZE]);
        while walk != 0 {
            let sq = walk.trailing_zeros() as usize;
            walk &= walk - 1;
            let at = offset(x + (sq % 8) as i32, y + (sq / 8) as i32);
            page[at] = 16 | (mask[sq] & 15);
        }
    }
    pub(super) fn tile(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        if self.0.is_empty() {
            return None;
        }
        let value = self.0.get(&(cell(x, y), z))?[offset(x, y)];
        (value != 0).then_some(value)
    }
    pub(super) fn edge(&mut self, x: i32, y: i32, z: i32, bit: u8, open: bool) {
        if let Some(page) = self.0.get_mut(&(cell(x, y), z)) {
            let value = &mut page[offset(x, y)];
            if *value != 0 {
                *value = (*value & !bit) | if open { bit } else { 0 };
            }
        }
    }
    pub(super) fn finish(
        self,
        tiles: &mut HashMap<super::Tile, [bool; 4]>,
        stairs: super::stairs::Stairs,
        climbs: [Masks; 2],
    ) -> Navigation {
        if self.0.is_empty() {
            Navigation::compile(tiles, stairs, climbs)
        } else {
            Navigation::merge(self, tiles, stairs, climbs)
        }
    }
}
#[derive(Default)]
pub(super) struct Navigation {
    archive: HashMap<PageKey, std::ops::Range<usize>>,
    packed: Box<[u8]>,
    decoded: Mutex<Pages>,
    target: AtomicUsize,
}
fn cell(x: i32, y: i32) -> Coord {
    (x.div_euclid(SIDE), y.div_euclid(SIDE))
}
fn offset(x: i32, y: i32) -> usize {
    (x.rem_euclid(SIDE) + y.rem_euclid(SIDE) * SIDE) as usize
}
impl Navigation {
    pub fn compile(
        tiles: &mut HashMap<super::Tile, [bool; 4]>,
        stairs: super::stairs::Stairs,
        climbs: [Masks; 2],
    ) -> Self {
        Self::merge(Staging::default(), tiles, stairs, climbs)
    }
    fn merge(
        Staging(mut cells): Staging,
        tiles: &mut HashMap<super::Tile, [bool; 4]>,
        stairs: super::stairs::Stairs,
        climbs: [Masks; 2],
    ) -> Self {
        for ((x, y, z), edges) in std::mem::take(tiles) {
            let page = cells
                .entry((cell(x, y), z))
                .or_insert_with(|| vec![0u8; SIZE]);
            // A clipped prepared edge may have inferred an empty neighbor
            // just beyond the bake. A generated page owns that coordinate.
            if page[offset(x, y)] != 0 {
                continue;
            }
            // Presence is separate: a sink may have no outgoing edges.
            page[offset(x, y)] = edges
                .into_iter()
                .enumerate()
                .fold(16, |bits, (i, open)| bits | (u8::from(open) << i));
        }
        for ((x, y, z), tag) in stairs.0 {
            let page = cells
                .get_mut(&(cell(x, y), z))
                .expect("verified stair terrain");
            let bits = &mut page[offset(x, y)];
            debug_assert!(*bits & 16 != 0 && (1..=7).contains(&tag));
            *bits |= tag << 5;
        }
        for (kind, masks) in climbs.into_iter().enumerate() {
            for ((cx, cy, z), axes) in masks {
                for (axis, mut mask) in axes.into_iter().enumerate() {
                    while mask != 0 {
                        let sq = mask.trailing_zeros() as i32;
                        mask &= mask - 1;
                        let (x, y) = (cx * 8 + sq % 8, cy * 8 + sq / 8);
                        let Some(page) = cells.get_mut(&(cell(x, y), z)) else {
                            continue;
                        };
                        let at = offset(x, y);
                        if page[at] & 0xf0 != 16 {
                            continue;
                        }
                        if page.len() == SIZE {
                            page.resize(WITH_CLIMBS, 0);
                        }
                        page[SIZE + at / 2] |= 1 << ((at % 2) * 4 + kind * 2 + axis);
                    }
                }
            }
        }
        let mut packed = Vec::new();
        let mut archive = HashMap::with_capacity(cells.len());
        for (key, page) in cells {
            let start = packed.len();
            packed.extend(compress_to_vec(page.as_slice(), 1));
            archive.insert(key, start..packed.len());
        }
        Self {
            archive,
            packed: packed.into_boxed_slice(),
            ..Self::default()
        }
    }
    pub fn tile(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        self.lookup(x, y, z, false)
    }
    pub(super) fn climbable(&self, (x, y, z): super::Tile, west: bool, tall: bool) -> bool {
        let bit = usize::from(west) + 2 * usize::from(tall);
        self.lookup(x, y, z, true)
            .is_some_and(|bits| bits & (1 << bit) != 0)
    }
    fn lookup(&self, x: i32, y: i32, z: i32, climb: bool) -> Option<u8> {
        let key = (cell(x, y), z);
        if self.archive.is_empty() {
            return None;
        }
        let mut pages = self.decoded.lock().expect("navigation cache");
        if pages.front().is_none_or(|(k, _)| *k != key) {
            let entry = if let Some(i) = pages.iter().position(|(k, _)| *k == key) {
                pages.remove(i).unwrap()
            } else {
                let packed = &self.packed[self.archive.get(&key)?.clone()];
                let bytes = decompress_to_vec_with_limit(packed, WITH_CLIMBS)
                    .expect("internally compiled navigation");
                if pages.len() >= self.target.load(Ordering::Relaxed).max(LIMIT) {
                    pages.pop_back();
                }
                (key, bytes.into_boxed_slice())
            };
            pages.push_front(entry);
        }
        let at = offset(x, y);
        let bytes = &pages[0].1;
        let bits = if climb {
            (*bytes.get(SIZE + at / 2)? >> (4 * (at % 2))) & 15
        } else {
            bytes[at]
        };
        (bits != 0).then_some(bits)
    }
    pub fn trim(&self, centers: &[Coord]) {
        let mut nearby = std::collections::HashSet::new();
        for &(x, y) in centers {
            let (a, b) = cell(x, y);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    nearby.insert((a + dx, b + dy));
                }
            }
        }
        let limit = nearby.len().clamp(LIMIT, MAX_DECODED);
        let mut pages = self.decoded.lock().expect("navigation cache");
        pages.retain(|&((coord, _), _)| nearby.contains(&coord));
        pages.truncate(limit);
        self.target.store(limit, Ordering::Relaxed);
    }
}
