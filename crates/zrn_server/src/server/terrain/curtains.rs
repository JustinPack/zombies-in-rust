//! Sheet actions own a square header and its final slot, never a slot
//! followed by another object. All edit ranges refer to the original page.
use super::*;
use crate::server::{
    curtains::{Site, object},
    doors::Reserved,
};
type Tile = (i32, i32, i32);
#[derive(Clone, Copy)]
pub(in crate::server) struct Mount {
    pub site: Site,
    pub window: Option<Site>,
    pub closed: u32,
    pub baked: Option<bool>,
    pub(super) start: usize,
    pub(super) header: usize,
    flags: u8,
}
impl Mount {
    pub(in crate::server) fn initial(self) -> i64 {
        self.baked.map_or(-1, i64::from)
    }
    pub(in crate::server) fn edge(self) -> (Tile, Tile) {
        let ((x, y, z), _) = self.site;
        let (dx, dy) = [(-1, 0), (1, 0), (0, -1), (0, 1)][(self.closed & 3) as usize];
        ((x, y, z), (x + dx, y + dy, z))
    }
}
fn coords(cx: i32, cy: i32, sq: i16) -> Tile {
    let n = i32::from(sq);
    (
        cx * 8 + n.rem_euclid(8),
        cy * 8 + n.rem_euclid(64) / 8,
        n.div_euclid(64),
    )
}
fn recognized(o: &Overlay, c: raw::Object) -> Option<(u32, bool)> {
    if c.class != 8 || c.payload != c.start + 8 {
        return None;
    }
    let sprite = word(&o.base[c.start + 3..]);
    let raw = &o.base[c.start..c.payload + 14];
    let closed = sprite & !4;
    let baked = raw[8] == 1;
    (matches!(sprite,17408..=17503|94208..=94239|195584..=195599)
        && raw[0] == 2
        && raw[1..] == object(closed, closed & 2 != 0, baked))
    .then_some((closed, baked))
}
pub(super) fn terminal(
    o: &Overlay,
    c: raw::Object,
    end: usize,
    north: bool,
    reverse: bool,
) -> bool {
    c.start + 22 == end
        && recognized(o, c)
            .is_some_and(|(closed, _)| closed & 3 == u32::from(north) * 2 + u32::from(reverse))
}
impl Map {
    fn curtain_square(&self, (x, y, z): Tile) -> Option<(&Overlay, i16, usize, usize, usize)> {
        let o = self
            .0
            .get(&(x.div_euclid(8), y.div_euclid(8)))?
            .overlay
            .as_deref()?;
        let sq = (x.rem_euclid(8) + y.rem_euclid(8) * 8 + z * 64) as i16;
        let &(_, header, end, n) = o.directory.squares.iter().find(|s| s.0 == sq)?;
        Some((o, sq, header, end, n))
    }
    pub(in crate::server) fn curtain_mounts(&self, mut reserved: Reserved) -> Vec<Mount> {
        let mut mounts = Vec::new();
        if self.audit() == Audit::None {
            return mounts;
        }
        // Bind both faces of every unique physical window. A nonstandard
        // curtain still occupies its edge even if it cannot be toggled.
        let mut occupied = HashMap::new();
        let mut windows = BTreeMap::new();
        for (&(cx, cy), chunk) in &self.0 {
            let Some(o) = chunk.overlay.as_deref() else {
                continue;
            };
            for c in &o.directory.objects {
                if !matches!(c.class, 8 | 26) {
                    continue;
                }
                let tile = coords(cx, cy, c.square);
                let site = (tile, c.slot);
                if c.class == 26 {
                    if self.audit() == Audit::Expanded
                        && o.base[c.payload + 1] <= 1
                        && c.containers == 0
                    {
                        let north = o.base[c.payload + 1] == 1;
                        windows
                            .entry((tile, north))
                            .and_modify(|slot| *slot = None)
                            .or_insert(Some(site));
                    }
                    continue;
                }
                let sprite = word(&o.base[c.start + 3..]);
                let face = (tile, sprite & 3);
                let entry = occupied
                    .entry(face)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(mounts.len()));
                let Some((closed, baked)) = recognized(o, *c) else {
                    *entry = None;
                    continue;
                };
                let (_, _, header, _, _) = self.curtain_square(tile).unwrap();
                mounts.push(Mount {
                    site,
                    window: None,
                    closed,
                    baked: Some(baked),
                    start: c.start,
                    header,
                    flags: o.base[header] & 0x70,
                });
            }
        }
        // Stable order also resolves bare corner squares with two candidate
        // windows but only one free final slot. Never move an existing slot.
        for (((x, y, z), north), window) in windows {
            let Some(window) = window else { continue };
            let other = if north { (x, y - 1, z) } else { (x - 1, y, z) };
            let dir = u32::from(north) * 2;
            let faces = [((x, y, z), dir), (other, dir + 1)];
            if faces
                .iter()
                .any(|&(tile, _)| self.curtain_square(tile).is_none())
            {
                continue;
            }
            let mut found = faces.iter().filter_map(|face| occupied.get(face));
            if let Some(&first) = found.next() {
                let Some(index) = first else { continue };
                if found.next().is_some() {
                    continue;
                }
                let m = &mut mounts[index];
                let (o, sq, _, end, n) = self.curtain_square(m.site.0).unwrap();
                // A supported barricade can precede the final curtain.
                // This remains its durable slot before the insertion.
                if n >= 2
                    && usize::from(m.site.1) + 1 == n
                    && m.start + 22 == end
                    && !o
                        .directory
                        .objects
                        .iter()
                        .any(|c| c.square == sq && matches!(c.class, 17 | 27))
                {
                    m.window = Some(window);
                }
                continue;
            }
            for (tile, face) in faces {
                if reserved.contains(&tile) {
                    continue;
                }
                let (o, sq, header, end, n) = self.curtain_square(tile).unwrap();
                if !(1..128).contains(&n)
                    || o.directory
                        .objects
                        .iter()
                        .any(|c| c.square == sq && matches!(c.class, 8 | 17 | 27))
                {
                    continue;
                }
                reserved.insert(tile);
                mounts.push(Mount {
                    site: (tile, n as u8),
                    window: Some(window),
                    closed: 17424 + face,
                    baked: None,
                    start: end,
                    header,
                    flags: o.base[header] & 0x70,
                });
            }
        }
        mounts.sort_unstable_by_key(|s| s.site);
        mounts
    }
    pub(in crate::server) fn publish_curtain(
        &mut self,
        index: usize,
        m: Mount,
        state: i64,
        body: Option<Vec<u8>>,
    ) {
        let ((x, y, _), slot) = m.site;
        self.0
            .get_mut(&(x / 8, y / 8))
            .unwrap()
            .facility(|projection, edits| {
                let first = !projection.curtains.iter().any(|&(id, _)| id == index);
                projection.curtains.retain(|&(id, _)| id != index);
                projection.curtains.push((index, state));
                // A pristine bare mount can share a final slot with a restored
                // reverse barricade. Its projection must not erase that edit.
                if first && state == m.initial() {
                    return false;
                }
                let dirty = m.window.is_some() && edits.remove(&m.header).is_some();
                if state == m.initial() {
                    return edits.remove(&m.start).is_some() || dirty;
                }
                let old = usize::from(slot) + usize::from(m.baked.is_some());
                let new = usize::from(slot) + usize::from(body.is_some());
                if old != new {
                    assert!(m.window.is_some());
                    let header = square_header(m.flags, new);
                    edits.insert(m.header, (m.header + if old > 3 { 3 } else { 1 }, header));
                }
                let mut bytes = Vec::new();
                if let Some(body) = body {
                    bytes.push(2);
                    bytes.extend(body);
                }
                edits.insert(
                    m.start,
                    (m.start + if m.baked.is_some() { 22 } else { 0 }, bytes),
                );
                true
            });
    }
}
