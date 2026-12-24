//! Moving leaves touch two distinct directories: raw square slots and the
//! sparse z/y/x state stream. Keep the latter in original coordinates until
//! a state request, so unrelated ordinary door offsets remain stable.
use super::*;
use std::collections::BTreeSet;
type Tile = (i32, i32, i32);
type Slot = (u16, u16);
pub(super) type Changes = BTreeMap<Slot, Option<[u8; 7]>>;
pub(in crate::server) type FoldId = (i32, i32, Coord);
#[derive(Default)]
pub(in crate::server) struct FoldPage {
    edits: Vec<(usize, usize, Vec<u8>)>,
    states: Changes,
}
#[derive(Clone, Copy)]
pub(in crate::server) struct Square {
    header: usize,
    flags: u8,
    end: usize,
    count: usize,
    sparse: Option<u16>,
}
pub(in crate::server) struct Leaf {
    pub square: Square,
    pub slot: u8,
    pub start: usize,
    pub payload: usize,
    pub body: Vec<u8>,
    pub key: [u8; 4],
    pub health: i32,
}
impl Square {
    pub(in crate::server) fn next(self) -> u8 {
        self.count as u8
    }
    fn count_edit(self, page: &mut FoldPage, n: usize) {
        let head = square_header(self.flags, n);
        page.edits.push((
            self.header,
            self.header + if self.count > 3 { 3 } else { 1 },
            head,
        ));
    }
    pub(in crate::server) fn append(self, page: &mut FoldPage, bytes: &[u8], key: [u8; 4]) {
        self.count_edit(page, self.count + 1);
        page.edits.push((self.end, self.end, bytes.to_vec()));
        self.add_state(page, self.next(), key);
    }
    fn add_state(self, page: &mut FoldPage, slot: u8, key: [u8; 4]) {
        if let Some(sq) = self.sparse {
            let mut record = [1, 0, 0, 0, 0, 0, 0];
            record[3..].copy_from_slice(&key);
            page.states.insert((sq, slot.into()), Some(record));
        }
    }
}
impl Leaf {
    pub(in crate::server) fn depart(&self, page: &mut FoldPage, hinge: Option<&[u8]>) {
        let end = self.start + self.body.len();
        if let Some(bytes) = hinge {
            page.edits.push((self.start, end, bytes.to_vec()));
            self.square.add_state(page, self.slot, self.key);
        } else {
            self.square.count_edit(page, self.square.count - 1);
            page.edits.push((self.start, end, Vec::new()));
            if let Some(sq) = self.square.sparse {
                page.states.insert((sq, self.slot.into()), None);
            }
        }
    }
}
fn coord((x, y, _): Tile) -> Coord {
    (x.div_euclid(8), y.div_euclid(8))
}
fn square((x, y, z): Tile) -> i16 {
    (x.rem_euclid(8) + 8 * y.rem_euclid(8) + 64 * z) as i16
}
fn number(b: &[u8]) -> i32 {
    word(b) as i32
}
impl Map {
    fn member(&self, id: u32, north: bool) -> Option<u8> {
        // This pinned prepared sprite bank is also usable without LOTP
        // definitions. Other families require both indexed sprite states.
        if (117792..117888).contains(&id) {
            let parts = if north { [2, 3, 10, 11] } else { [8, 9, 0, 1] };
            return parts
                .iter()
                .position(|&n| n == id % 16)
                .map(|i| i as u8 + 1);
        }
        let n = *self.2.folding.get(&id)?;
        if !(1..=4).contains(&n) {
            return None;
        }
        let offset = if north { [5, 3, 4, 4] } else { [4, 4, 5, 3] };
        (self.2.folding.get(&(id + offset[usize::from(n - 1)])) == Some(&(n + 4))).then_some(n)
    }
    pub(in crate::server) fn fold_anchors(&self) -> BTreeSet<(Tile, bool)> {
        let mut anchors = BTreeSet::new();
        if self.audit() != Audit::Expanded {
            return anchors;
        }
        for (&(cx, cy), c) in &self.0 {
            let Some(o) = c.overlay.as_ref() else {
                continue;
            };
            for d in o.directory.objects.iter().filter(|d| d.class == 17) {
                let north = o.base[d.payload + 2] == 1;
                let id = word(&o.base[d.start + 3..]);
                let Some(part @ (1 | 4)) = self.member(id, north) else {
                    continue;
                };
                let sq = i32::from(d.square);
                let z = sq.div_euclid(64);
                if z != 0 && !self.2.generated.contains(&(cx, cy)) {
                    continue;
                }
                let x = cx * 8 + sq.rem_euclid(8);
                let y = cy * 8 + sq.rem_euclid(64) / 8;
                let i = i32::from(part - 1);
                anchors.insert((if north { (x - i, y, z) } else { (x, y + i, z) }, north));
            }
        }
        anchors
    }
    // An otherwise plain landing on the far side of a chunk boundary has
    // no fixture catalog. Promote just these candidates during binding.
    pub(in crate::server) fn prepare_landings(&mut self) -> io::Result<()> {
        if self.audit() != Audit::Expanded {
            return Ok(());
        }
        let mut extra = BTreeSet::new();
        // Also retain plain reverse faces across a page boundary for the
        // board and curtain directories. Unclaimed pages are released.
        for ((x, y), o, _) in self.sites(false).chain(self.sites(true)) {
            let raw = self.base((x / 8, y / 8)).unwrap();
            let north = raw[o.payload + if o.class == 17 { 2 } else { 1 }] == 1;
            extra.insert(if north {
                (x / 8, (y - 1).div_euclid(8))
            } else {
                ((x - 1).div_euclid(8), y / 8)
            });
        }
        for ((x, y, z), north) in self.fold_anchors() {
            for i in 0..4 {
                for d in 0..2 {
                    extra.insert(coord(if north {
                        (x + i, y + d, z)
                    } else {
                        (x + d, y - i, z)
                    }));
                }
            }
        }
        let mut budget = 32usize << 20;
        for xy in extra {
            let Some(c) = self.0.get_mut(&xy) else {
                continue;
            };
            if c.overlay.is_some() {
                continue;
            }
            let compressed = c.data.load()?;
            let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
                &compressed,
                crate::chunk_record::MAX_RAW_LEN as usize,
            )
            .map_err(|_| io::Error::other("invalid opening landing"))?;
            budget = budget
                .checked_sub(raw.len())
                .ok_or_else(|| io::Error::other("opening landing budget"))?;
            let overlay = Overlay::checked(raw, c.crc)?;
            objects::bind(&c.objects, &c.state, &overlay.base, &overlay.directory)?;
            self.2
                .backing
                .insert(xy, (c.data.clone(), compressed.clone()));
            c.data = Data::Resident(compressed);
            c.overlay = Some(Box::new(overlay));
        }
        Ok(())
    }
    fn fold_square(&self, t: Tile) -> Option<(&Chunk, &Overlay, Square)> {
        let (x, y, z) = t;
        let c = self.0.get(&coord(t))?;
        let o = c.overlay.as_ref()?;
        let sq = square(t);
        let &(_, header, end, count) = o.directory.squares.iter().find(|s| s.0 == sq)?;
        if !(1..=128).contains(&count)
            || !self.2.landing_at((x, y), z)
            || o.directory
                .objects
                .iter()
                .any(|v| v.square == sq && matches!(v.class, 8 | 18 | 26 | 27))
        {
            return None;
        }
        let sparse = (z >= 0 && z < number(&o.base[24..])).then_some(sq as u16);
        Some((
            c,
            o,
            Square {
                header,
                flags: o.base[header] & 0x70,
                end,
                count,
                sparse,
            },
        ))
    }
    pub(in crate::server) fn fold_target(&self, t: Tile) -> Option<Square> {
        let (c, o, s) = self.fold_square(t)?;
        let sq = square(t);
        (s.count < 128
            && !o
                .directory
                .objects
                .iter()
                .any(|v| v.square == sq && v.class == 17)
            && !c
                .objects
                .iter()
                .any(|e| e.key.0 == sq as u16 && usize::from(e.key.1) >= s.count))
        .then_some(s)
    }
    pub(in crate::server) fn fold_leaf(
        &self,
        t: Tile,
        north: bool,
        i: usize,
    ) -> Option<Option<Leaf>> {
        let (x, y, z) = t;
        let (c, o, s) = self.fold_square(t)?;
        let raw = &o.base;
        let sq = square(t);
        let opposing = coord(if north { (x, y - 1, z) } else { (x - 1, y, z) });
        if self.2.generated.contains(&coord(t)) != self.2.generated.contains(&opposing) {
            return None;
        }
        let mut doors = o
            .directory
            .objects
            .iter()
            .filter(|v| v.square == sq && v.class == 17);
        let Some(d) = doors.next() else {
            // A missing leaf must already be a passable opening, never a
            // standing wall or a clipped map edge. No gate is created there.
            let (a, b, dir, back) = if north {
                (x, y - 1, 1, 4)
            } else {
                (x - 1, y, 8, 2)
            };
            return (self.2.floor_mask((x, y), z) & dir != 0
                && self.2.floor_mask((a, b), z) & back != 0)
                .then_some(None);
        };
        let sprite = word(&raw[d.start + 3..]);
        let end = d.payload + 25;
        let b = &raw[d.payload..end];
        let hp = number(&b[3..]);
        let max = number(&b[7..]);
        if doors.next().is_some()
            || !self.2.clear_at((x, y), north, z)
            || self.member(sprite, north) != Some(i as u8 + 1)
            || d.containers != 0
            || raw[d.start] != 2
            || b[..3] != [0, 0, u8::from(north)]
            || !(1..=max).contains(&hp)
            || !matches!(max, 100 | 500)
            || word(&b[11..]) != sprite
            || word(&b[15..]) != sprite + 4
            || b[23..] != [0, 0]
            || end - d.start > 1024
        {
            return None;
        }
        // A fixed hinge may have later objects. A moving panel must be
        // terminal so its removal cannot retarget other object references.
        if matches!(i, 1 | 2)
            && (end != s.end
                || usize::from(d.slot) + 1 != s.count
                || s.count < 2
                || c.objects
                    .iter()
                    .any(|e| e.key.0 == sq as u16 && e.key.1 > u16::from(d.slot)))
        {
            return None;
        }
        let mut key = b[19..23].try_into().ok()?;
        let sparse = c
            .objects
            .iter()
            .find(|e| e.key == (sq as u16, d.slot.into()));
        if let Some(e) = sparse {
            let at = e.offset as usize;
            if e.hash != objects::DOOR || c.state[at..at + 3] != [0; 3] {
                return None;
            }
            key = c.state[at + 3..at + 7].try_into().ok()?;
        }
        let square = Square {
            sparse: sparse.map(|e| e.key.0),
            ..s
        };
        Some(Some(Leaf {
            square,
            slot: d.slot,
            start: d.start,
            payload: d.payload - d.start,
            body: raw[d.start..end].to_vec(),
            key,
            health: hp,
        }))
    }
    pub(in crate::server) fn publish_fold(&mut self, id: FoldId, page: &FoldPage, open: bool) {
        let xy = id.2;
        self.0
            .get_mut(&xy)
            .expect("bound fold page")
            .facility(|projection, edits| {
                projection.folds.retain(|(key, _)| *key != id);
                projection.folds.push((id, open));
                let mut dirty = false;
                for (start, end, bytes) in &page.edits {
                    if open {
                        edits.insert(*start, (*end, bytes.clone()));
                        dirty = true;
                    } else {
                        dirty |= edits.remove(start).is_some();
                    }
                }
                dirty
            });
        if open && !page.states.is_empty() {
            self.2.folded.entry(xy).or_default().extend(&page.states);
        } else if let Some(s) = self.2.folded.get_mut(&xy) {
            for k in page.states.keys() {
                s.remove(k);
            }
            if s.is_empty() {
                self.2.folded.remove(&xy);
            }
        }
    }
}
// Sparse addresses may move into or out of a page. Merge only those keys;
// the original door offsets and opaque radio/television records do not move
// in the durable backing, including while the chunk is unloaded.
pub(super) fn state(base: &[u8], changes: &Changes) -> Option<Vec<u8>> {
    let entries = objects::index(base).ok()?;
    let mut out = Vec::with_capacity(base.len());
    let mut rest = changes.iter().peekable();
    let append = |out: &mut Vec<u8>, (&(sq, slot), body): (&Slot, &Option<[u8; 7]>)| {
        if let Some(body) = body {
            out.extend(sq.to_be_bytes());
            out.extend(slot.to_be_bytes());
            out.extend(objects::DOOR.to_be_bytes());
            out.extend(7u16.to_be_bytes());
            out.extend(body);
        }
    };
    for e in &entries {
        while let Some(change) = rest.next_if(|(key, _)| **key < e.key) {
            append(&mut out, change);
        }
        if let Some(change) = rest.next_if(|(key, _)| **key == e.key) {
            append(&mut out, change);
        } else {
            let at = e.offset as usize;
            let n = u16::from_be_bytes(base[at - 2..at].try_into().ok()?) as usize;
            out.extend(&base[at - 10..at + n]);
        }
    }
    for change in rest {
        append(&mut out, change);
    }
    if !out.is_empty() {
        out.extend([255; 2]);
    }
    (out.len() <= crate::chunk_record::MAX_STATE_LEN as usize).then_some(out)
}
