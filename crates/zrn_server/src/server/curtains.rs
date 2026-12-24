//! Vanilla fixed curtains and removable, inventory-backed window sheets.
//! A removed baked curtain yields one Sheet. Rehanging it binds that exact
//! item to the window; later removals cannot manufacture another copy.
use super::*;
use std::collections::{BTreeMap, HashSet};
use terrain::Mount;
mod actions;
pub(super) use actions::Actions;
pub(super) type Site = ((i32, i32, i32), u8);
const EMPTY: i64 = -1;
const FIRST: i32 = 0x6200_0000;
pub(super) const MAX_SHEETS: usize = 32;
fn invalid() -> io::Error {
    io::Error::other("invalid curtain or sheet binding")
}
pub(super) fn object(closed: u32, north: bool, open: bool) -> Vec<u8> {
    let mut b = vec![1, 8];
    b.extend((closed + 4 * u32::from(open)).to_be_bytes());
    b.extend([32, open.into(), north.into()]);
    b.extend(1000i32.to_be_bytes());
    b.extend([0; 4]);
    b.extend((closed + 4 * u32::from(!open)).to_be_bytes());
    b
}
fn material(item: i32) -> Control {
    Control(12, item, 0)
}
fn sheet_key(c: &Controls, id: i32) -> Control {
    let stock = Control(23, id, inventory::materials::SHEET);
    if c.get(stock).is_some() {
        stock
    } else {
        material(id)
    }
}
fn carried(controls: &Controls, owner: i32) -> impl Iterator<Item = i32> + '_ {
    controls
        .entries()
        .filter_map(move |(Control(kind, id, _), value)| {
            (kind == 12 && value == i64::from(owner)).then_some(id)
        })
}
pub(super) fn sheet_group(id: i32) -> Vec<u8> {
    let mut group = 1i32.to_be_bytes().to_vec();
    group.extend(8i32.to_be_bytes());
    group.extend(3995i16.to_be_bytes());
    group.push(255);
    group.extend(id.to_be_bytes());
    group.push(0);
    group
}
pub(super) fn can_carry(controls: &Controls, owner: i32) -> bool {
    carried(controls, owner).count() < MAX_SHEETS
}
pub(super) fn issued(
    controls: &Controls,
    owner: OwnerId,
) -> BTreeMap<inventory::Issued, (i32, Vec<u8>)> {
    carried(controls, owner.0 as i32)
        .map(|id| (inventory::Issued::Sheet(id), (id, sheet_group(id))))
        .collect()
}
pub(super) fn transfer(
    controls: &Controls,
    items: &[(inventory::Issued, i32, i32)],
    changes: &mut Vec<(Control, i64)>,
) -> bool {
    let mut counts = HashMap::<i32, i32>::new();
    for &(token, from, to) in items {
        let inventory::Issued::Sheet(id) = token else {
            continue;
        };
        if controls.get(material(id)) != Some(from.into()) {
            return false;
        }
        *counts.entry(from).or_default() -= 1;
        *counts.entry(to).or_default() += 1;
        changes.push((material(id), to.into()));
    }
    counts
        .into_iter()
        .all(|(owner, delta)| carried(controls, owner).count() as i32 + delta <= MAX_SHEETS as i32)
}
impl Mount {
    fn key(self) -> Control {
        let ((x, y, z), slot) = self.site;
        Control(11, x * 65536 + y, (z + 32) * 128 + i32::from(slot))
    }
    pub(super) fn body(self, value: i64) -> Option<Vec<u8>> {
        let closed = if value > 1 {
            17424 + (self.closed & 3)
        } else {
            self.closed
        };
        (value != EMPTY).then(|| object(closed, closed & 2 != 0, value & 1 != 0))
    }
    fn sync(self, value: i64) -> Vec<u8> {
        let ((x, y, z), slot) = self.site;
        crate::server::terrain::object_sync_frame([x, y, z], slot, (value & 1) as u8)
    }
    fn can_reach(self, app: &Application, p: &Peer) -> bool {
        let Phase::Active { admission, .. } = p.phase else {
            return false;
        };
        let owner = p.active().unwrap().owner;
        let ((x, y, z), _) = self.site;
        if app.can_access(&admission, owner, (x, y, z)) {
            return true;
        }
        use crate::world::Direction::*;
        let dirs = match self.closed & 3 {
            0 => [North, South, West],
            1 => [North, South, East],
            2 => [West, East, North],
            _ => [West, East, South],
        };
        dirs.into_iter().any(|d| {
            let (dx, dy) = d.delta();
            app.can_access(&admission, owner, (x + dx, y + dy, z))
                && app.world().crossing_open(x, y, z, d) == Some(true)
        })
    }
}
struct Curtain {
    mount: Mount,
    board: Option<(i32, bool)>,
    state: i64,
    revision: u64,
}
impl Curtain {
    // A staged or pinned page can predate an insertion. Resolve the slot
    // against this receiver's projection, not the current global latch.
    fn wire(&self, p: &Peer) -> Mount {
        let mut mount = self.mount;
        if self
            .board
            .is_some_and(|key| p.downloads.seen_boards.get(&key).is_some_and(|s| s[0] != 0))
        {
            mount.site.1 += 1;
        }
        mount
    }
    fn publish(&self, index: usize, map: &mut Map, doors: Option<&doors::Doors>) {
        if let Some(key) = self.board {
            doors
                .unwrap()
                .publish_cover(map, key, (index, self.mount, self.state));
        } else {
            map.publish_curtain(index, self.mount, self.state, self.mount.body(self.state));
        }
    }
    fn update(&self, index: usize, peer: &mut Peer) {
        let Some(seen) = peer.downloads.seen_curtains.get_mut(&index) else {
            return;
        };
        let old = *seen;
        let state = self.state;
        if old == state {
            return;
        }
        *seen = state;
        let m = self.wire(peer);
        let ((x, y, z), slot) = m.site;
        if old >> 1 == state >> 1 {
            peer.notify(m.sync(state));
            return;
        }
        if old != EMPTY {
            peer.notify(crate::server::terrain::object_remove_frame([x,y,z],i16::from(slot)));
        }
        if let Some(body) = m.body(state) {
            let mut f = crate::server::network_frame::PacketKind::AddItemToMap.start_packet();
            f.extend(body);
            f.extend(crate::server::terrain::object_placement([x,y,z],i32::from(slot),true,false));
            peer.notify(f);
        }
    }
}
#[derive(Default)]
pub(super) struct Curtains {
    sites: Vec<Curtain>,
    by_site: HashMap<Site, usize>,
    by_window: HashMap<Site, Vec<usize>>,
    by_board: HashMap<(i32, bool), usize>,
    next: i32,
}
impl Curtains {
    pub(super) fn exclude_floors(&self, blocked: &mut doors::Reserved) {
        blocked.extend(self.sites.iter().map(|c| c.mount.site.0));
    }
    pub(super) fn cover(&self, key: (i32, bool)) -> Option<terrain::CoverEdit> {
        let &i = self.by_board.get(&key)?;
        let c = &self.sites[i];
        Some((i, c.mount, c.state))
    }
    fn lookup(&self, p: &Peer, site: Site) -> Option<usize> {
        let (tile, slot) = site;
        [Some(slot), slot.checked_sub(1)]
            .into_iter()
            .flatten()
            .find_map(|s| {
                let &i = self.by_site.get(&(tile, s))?;
                (self.sites[i].wire(p).site == site).then_some(i)
            })
    }
    pub(super) fn open(
        map: &mut Map,
        controls: &Controls,
        reserved: doors::Reserved,
        doors: Option<&doors::Doors>,
    ) -> io::Result<Self> {
        let mut result = Self {
            next: FIRST,
            ..Self::default()
        };
        let mut known = std::collections::BTreeSet::new();
        let mut hung = HashSet::new();
        let mut converted = 0;
        let mut covered = HashSet::new();
        for m in map.curtain_mounts(reserved) {
            let index = result.sites.len();
            if result.by_site.insert(m.site, index).is_some() || !known.insert(m.key()) {
                return Err(invalid());
            }
            let state = controls.get(m.key()).unwrap_or(m.initial());
            if let Some(window) = m.window {
                result.by_window.entry(window).or_default().push(index);
                if state != EMPTY && !covered.insert(window) {
                    return Err(invalid());
                }
            }
            if matches!(state, 0 | 1) {
                if m.baked.is_none() {
                    return Err(invalid());
                }
            } else {
                if m.window.is_none() {
                    return Err(invalid());
                }
                converted += i32::from(m.baked.is_some());
                if state != EMPTY {
                    let id = i32::try_from(state >> 1).map_err(|_| invalid())?;
                    if id <= 0
                        || !hung.insert(id)
                        || controls.get(sheet_key(controls, id)) != Some(0)
                    {
                        return Err(invalid());
                    }
                }
            }
            let board = doors.and_then(|d| d.curtain_board(m.site));
            if let Some(key) = board
                && (m.site.1 >= 127 || result.by_board.insert(key, index).is_some())
            {
                return Err(invalid());
            }
            let curtain = Curtain {
                mount: m,
                board,
                state,
                revision: 0,
            };
            curtain.publish(index, map, doors);
            result.sites.push(curtain);
        }
        let mut counts = HashMap::new();
        for (k, v) in controls.entries() {
            match k {
                Control(11, _, _) if !known.contains(&k) => return Err(invalid()),
                Control(23, id, inventory::materials::SHEET) if (v == 0) != hung.contains(&id) => {
                    return Err(invalid());
                }
                Control(12, id, slot) => {
                    if slot != 0
                        || id != result.next
                        || (v == 0) != hung.contains(&id)
                        || v > 64
                        || v == i64::MIN
                    // Negative locations are checked by the storage directory.
                    {
                        return Err(invalid());
                    }
                    result.next = result.next.checked_add(1).ok_or_else(invalid)?;
                    let count = counts.entry(v).or_insert(0);
                    *count += 1;
                    if v > 0 && *count > MAX_SHEETS {
                        return Err(invalid());
                    }
                }
                _ => (),
            }
        }
        if result.next - FIRST != converted {
            return Err(invalid());
        }
        Ok(result)
    }


    pub(super) fn reconcile(&self, p: &mut Peer) {
        let mut pending: Vec<_> = p
            .downloads
            .seen_curtains
            .iter()
            .filter_map(|(&i, &v)| (self.sites[i].state != v).then_some(i))
            .collect();
        pending.sort_unstable();
        for i in pending {
            self.sites[i].update(i, p);
        }
    }
}
impl Host<'_> {
    fn publish_curtain(&mut self, index: usize, state: i64) {
        let c = &mut self.world.curtains.sites[index];
        c.state = state;
        c.revision += 1;
        c.publish(index, &mut self.world.map, Some(&self.world.doors));
        for peer in &mut self.live {
            if peer.active().is_some() {
                c.update(index, peer);
            }
        }
    }
    pub(super) fn sync_curtain(&mut self, i: usize, f: &[u8]) -> io::Result<bool> {
        let read = |at| i32::from_be_bytes(f[at..at + 4].try_into().unwrap());
        let site = ((read(3), read(7), read(11)), f[15]);
        let Some(index) = self.world.curtains.lookup(&self.live[i], site) else {
            return self.sync_lamp(i, f);
        };
        let p = &mut self.live[i];
        if p.active().is_none() {
            return Ok(false);
        }
        let c = &self.world.curtains.sites[index];
        if c.state == EMPTY || p.downloads.seen_curtains.get(&index) != Some(&c.state) {
            return Ok(true);
        }
        let wire = c.wire(p);
        if f == wire.sync(c.state) {
            return Ok(true);
        }
        let next = c.state ^ 1;
        if f != wire.sync(next) || !c.mount.can_reach(&self.world.app, p) {
            p.notify(wire.sync(c.state));
            return Ok(true);
        }
        self.world
            .controls
            .set(self.world.app.store(), c.mount.key(), next)?;
        self.publish_curtain(index, next);
        Ok(true)
    }
}
