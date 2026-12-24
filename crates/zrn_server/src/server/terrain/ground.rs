//! Floor inventory is a suffix of a verified static square. No previously
//! indexed object changes slot. An ordinary page becomes a cold mutable page
//! before any part of it can be offered to a peer.
use super::*;

type Tile = (i32, i32, i32);
// LOTP pages retain a compact immutable directory even when their
// compressed image is generated on demand. The v251 raw extent is at
// most 2 MiB and each square ends before the chunk tail. Two 21-bit
// offsets, seven count bits, three flags and a signed square fit in u64.
#[derive(PartialEq, Eq)]
pub(super) struct Landings {
    len: usize,
    words: Arc<[u64]>,
    pub(super) roofs: Box<[i16]>,
}
struct Available {
    words: Arc<[u64]>,
    mask: Box<[u64]>,
}
impl Landings {
    pub(super) fn compile(raw: &[u8], directory: &raw::Directory) -> Self {
        let mut words = Vec::new();
        let mut roofs = Vec::new();
        let mut levels = directory.level_surfaces.iter().copied().peekable();
        for &(square, header, end, count) in &directory.squares {
            if raw[header] & 32 != 0 {
                roofs.push(square);
            }
            if (0..64).contains(&square) {
                if directory.drop_surfaces & (1u64 << square) == 0
                    || directory.initial_drops.iter().any(|d| d.0 == square as u8)
                {
                    continue;
                }
            } else if levels.peek() == Some(&square) {
                levels.next();
            } else {
                continue;
            }
            if end >= 1 << 21 || count >= 128 || (raw[header] & 8 != 0) != (count > 3) {
                continue;
            }
            let flags = u64::from((raw[header] & 0x70) >> 4);
            let key = (square + 2048) as u64;
            words.push(
                (key << 52)
                    | (flags << 49)
                    | ((count as u64) << 42)
                    | ((end as u64) << 21)
                    | header as u64,
            );
        }
        words.sort_unstable();
        Self {
            len: raw.len(),
            words: words.into(),
            roofs: roofs.into_boxed_slice(),
        }
    }
    fn bind_generated(
        &self,
        (wx, wy): Coord,
        geometry: &Geometry,
        reserved: &super::super::doors::Reserved,
    ) -> Option<Surface> {
        let mut mask = vec![0u64; self.words.len().div_ceil(64)];
        for (i, &word) in self.words.iter().enumerate() {
            let sq = (word >> 52) as i32 - 2048;
            let x = wx * 8 + sq.rem_euclid(8);
            let y = wy * 8 + sq.rem_euclid(64) / 8;
            let z = sq.div_euclid(64);
            if geometry.landing_at((x, y), z) && !reserved.contains(&(x, y, z)) {
                mask[i / 64] |= 1u64 << (i % 64);
            }
        }
        mask.iter().any(|n| *n != 0).then(|| Surface {
            len: self.len,
            slots: Vec::new(),
            sources: Vec::new(),
            generated: Some(Available {
                words: self.words.clone(),
                mask: mask.into_boxed_slice(),
            }),
        })
    }
}
impl Available {
    fn lookup(&self, square: u8, z: i32) -> Option<FloorSlot> {
        let key = ((z + 32) * 64 + i32::from(square)) as u64;
        let i = self
            .words
            .binary_search_by_key(&key, |word| *word >> 52)
            .ok()?;
        if self.mask[i / 64] & (1u64 << (i % 64)) == 0 {
            return None;
        }
        let word = self.words[i];
        let count = ((word >> 42) & 127) as u8;
        let end = ((word >> 21) & 0x1f_ffff) as u32;
        Some(FloorSlot {
            header: (word & 0x1f_ffff) as u32,
            header_len: if count > 3 { 3 } else { 1 },
            flags: (((word >> 49) & 7) as u8) << 4,
            start: end,
            end,
            count,
            initial: 0,
            square,
        })
    }
}
#[derive(Clone, Copy)]
pub(in crate::server) struct FloorSlot {
    header: u32,
    start: u32,
    end: u32,
    flags: u8,
    header_len: u8,
    pub(in crate::server) count: u8,
    pub(in crate::server) initial: u8,
    square: u8,
}
pub(super) struct Surface {
    len: usize,
    slots: Vec<FloorSlot>,
    sources: Vec<(u8, Box<[u8]>)>,
    generated: Option<Available>,
}
pub(in crate::server) struct GroundView {
    pub members: Vec<(i32, i64)>,
    pub alarms: BTreeMap<i32, i64>,
    pub poses: BTreeMap<i32, [u32; 6]>,
    // A dropped bag can stay in the same object slot while its contents
    // change. Record the first revision of each continuous child residency.
    pub revision: i64,
    pub bags: BTreeMap<i32, BTreeMap<i32, i64>>,
}
impl Surface {
    pub(super) fn bind(o: &Overlay, walk: &[u8; 64]) -> Option<Self> {
        let mut slots = Vec::new();
        let mut sources = Vec::new();
        for &(sq, header, end, count) in &o.directory.squares {
            if !(0..64).contains(&sq)
                || walk[sq as usize] == 0
                || o.directory.drop_surfaces & (1u64 << sq) == 0
            {
                continue;
            }
            let (prefix, start) = if let Some(&(_, slot, start)) = o
                .directory
                .initial_drops
                .iter()
                .find(|&&(n, _, _)| n == sq as u8)
            {
                sources.push((sq as u8, Box::from(&o.base[start..end])));
                (slot, start)
            } else {
                (count as u8, end)
            };
            slots.push(FloorSlot {
                header: header as u32,
                start: start as u32,
                end: end as u32,
                flags: o.base[header] & 0x70,
                header_len: if o.base[header] & 8 == 0 { 1 } else { 3 },
                count: prefix,
                initial: count as u8 - prefix,
                square: sq as u8,
            });
        }
        (!slots.is_empty()).then_some(Self {
            len: o.base.len(),
            slots,
            sources,
            generated: None,
        })
    }
}
impl FloorSlot {
    pub(in crate::server) fn project(
        self,
        page: &mut StoragePage,
        tile: Tile,
        view: Arc<GroundView>,
        bytes: Vec<u8>,
    ) {
        let n = usize::from(self.count);
        let header = self.header as usize;
        let end = self.end as usize;
        page.edits.insert(
            header,
            (
                header + usize::from(self.header_len),
                square_header(self.flags, n + view.members.len()),
            ),
        );
        page.edits.insert(self.start as usize, (end, bytes));
        page.ground.push((tile, view));
    }
}
impl Map {
    pub(in crate::server) fn floor_sources(
        &self,
    ) -> impl Iterator<Item = (Tile, FloorSlot, &[u8])> {
        self.2.ground.iter().flat_map(|(&(cx, cy), surface)| {
            surface.sources.iter().filter_map(move |(index, bytes)| {
                let slot = surface.slots.iter().find(|slot| slot.square == *index)?;
                let tile = (
                    8 * cx + i32::from(index % 8),
                    8 * cy + i32::from(index / 8),
                    0,
                );
                Some((tile, *slot, bytes.as_ref()))
            })
        })
    }
    pub(in crate::server) fn bind_surfaces(&mut self, reserved: &super::super::doors::Reserved) {
        self.2.ground.retain(|&(cx, cy), surface| {
            surface.slots.retain(|slot| {
                let index = i32::from(slot.square);
                !reserved.contains(&(cx * 8 + index % 8, cy * 8 + index / 8, 0))
            });
            !surface.slots.is_empty()
        });
        for coord in &self.2.generated {
            let source = self
                .2
                .backing
                .get(coord)
                .map(|v| &v.0)
                .or_else(|| self.0.get(coord).map(|c| &c.data));
            if let Some(Data::Generated(recipe)) = source
                && let Some(surface) = recipe.landings.bind_generated(*coord, &self.2, reserved)
            {
                self.2.ground.insert(*coord, surface);
            }
        }
    }
    pub(in crate::server) fn floor_slot(&self, (x, y, z): Tile) -> Option<FloorSlot> {
        if !(-32..=31).contains(&z) || !(0..32768).contains(&x) || !(0..32768).contains(&y) {
            return None;
        }
        let square = (x % 8 + 8 * (y % 8)) as u8;
        let surface = self.2.ground.get(&(x / 8, y / 8))?;
        if let Some(available) = &surface.generated {
            available.lookup(square, z)
        } else {
            surface
                .slots
                .iter()
                .find(|s| z == 0 && s.square == square)
                .copied()
        }
    }
    // Newly eligible, otherwise immutable pages retain neither compressed
    // bytes nor decoded state until the existing worker accepts a cold miss.
    pub(in crate::server) fn prepare_surface(&mut self, coord: Coord) {
        let Some(surface) = self.2.ground.get(&coord) else {
            return;
        };
        let chunk = self.0.get_mut(&coord).expect("indexed floor");
        if chunk.mutable() {
            return;
        }
        let backing = self.2.paged.entry(coord).or_insert_with(|| Backing {
            original: chunk.data.clone(),
            state: None,
            door_offsets: Vec::new(),
        });
        chunk.data = Data::Cold(Arc::new(Cold {
            original: backing.original.clone(),
            state: backing.state.clone(),
            doors: Vec::new(),
            raw_len: surface.len,
            verified: Some((chunk.data.len(), chunk.crc)),
            projection: Some(Box::default()),
            edits: BTreeMap::new(),
        }));
        chunk.state = Box::default();
    }
    pub(super) fn activate_surfaces(&mut self) {
        for surface in self.2.ground.values_mut() {
            surface.sources = Vec::new();
        }
        for coord in self.2.ground.keys().copied().collect::<Vec<_>>() {
            self.prepare_surface(coord);
        }
        self.2.hot.extend(
            self.2
                .paged
                .keys()
                .copied()
                .filter(|coord| !matches!(self.0[coord].data, Data::Cold(_))),
        );
    }
    // The unload pass keeps received, staged and partial downloads resident.
    // Once cold, an empty square no longer needs a revision or count edit.
    pub(in crate::server) fn release_floor(&mut self, tile: Tile, slot: FloorSlot) -> bool {
        // An empty replacement of a source suffix is a durable deletion.
        if slot.initial != 0 {
            return false;
        }
        let chunk = self
            .0
            .get_mut(&(tile.0 / 8, tile.1 / 8))
            .expect("ground page");
        let Data::Cold(cold) = &mut chunk.data else {
            return false;
        };
        // Do not invalidate an already submitted job for an active waiter.
        let Some(cold) = Arc::get_mut(cold) else {
            return false;
        };
        let projection = cold.projection.as_mut().expect("ground projection");
        projection.ground.retain(|(t, _)| *t != tile);
        cold.edits.remove(&(slot.header as usize));
        cold.edits.remove(&(slot.end as usize));
        cold.verified = None;
        true
    }
}
impl Downloads {
    pub(in crate::server) fn ground_visible(&self, coord: Coord) -> bool {
        self.received_chunk(coord)
            && !(self.refreshing(coord) && self.split.as_ref().is_some_and(|s| s.install.is_some()))
    }
    pub(in crate::server) fn subscriptions(&self) -> impl Iterator<Item = Coord> + '_ {
        self.received
            .keys()
            .copied()
            .filter(|&coord| self.ground_visible(coord))
    }
}
