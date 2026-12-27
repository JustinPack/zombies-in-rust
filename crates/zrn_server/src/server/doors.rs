//! Ordinary doors and intact, unlocked windows. Both use desired-state
//! SyncIsoObject, but only doors own gates. The raw and sparse directories
//! must agree before an audited site can become interactive.
use super::*;
mod barricades;
pub(super) use barricades::{Plan as BoardPlan, Work};
mod panels;
mod swing;
use crate::application::GateRef;
use crate::persistence::objects::DoorState;

// x, y, slot, closed sprite. These are permissions, not serialization offsets.
// The selected sprites form west/north pairs (even/odd) with open sprite +2.
// The original bake uses all sites unlocked. On the expanded bake only
// the two indoor spawn sites start locked, without key-only locks.
type Site = (i32, i32, u8, u32);
const SITES: [Site; 26] = [
    (10768, 10267, 3, 0x2c2d),
    (10771, 10269, 3, 0x2c05),
    (10743, 10294, 3, 0x4019),
    (10746, 10297, 3, 0x2c00),
    (10747, 10296, 3, 0x2c01),
    (10748, 10267, 3, 0x1f804),
    (10749, 10246, 3, 0x1f805),
    (10749, 10276, 2, 0x4019),
    (10753, 10268, 3, 0x2c05),
    (10753, 10276, 2, 0x4019),
    (10756, 10247, 3, 0x2c04),
    (10756, 10265, 3, 0x4019),
    (10758, 10247, 2, 0x4010),
    (10766, 10264, 2, 0x2c39),
    (10769, 10251, 2, 0x4019),
    (10772, 10251, 2, 0x4019),
    (10772, 10277, 3, 0x4019),
    (10773, 10247, 3, 0x2c00),
    (10774, 10250, 3, 0x2c00),
    (10774, 10275, 2, 0x4018),
    (10776, 10242, 2, 0x4018),
    (10776, 10247, 3, 0x9c41),
    (10778, 10248, 2, 0x4018),
    (10780, 10296, 3, 0x2c00),
    (10783, 10293, 3, 0x4018),
    (10783, 10299, 2, 0x4018),
];
// Separately audited, single-panel entrances on the expanded terrain.
const EXPANDED: [Site; 8] = [
    SITES[0],
    SITES[1],
    (10617, 10308, 3, 0x2c38),
    (10654, 10313, 6, 0x2c2c),
    (10709, 10051, 3, 0x2c2d),
    (10712, 10057, 3, 0x1f805),
    (10723, 10401, 3, 0x2c2c),
    (10766, 10170, 3, 0x1f801),
];
fn sites(audit: terrain::Audit) -> &'static [Site] {
    match audit {
        terrain::Audit::Original => &SITES,
        terrain::Audit::Expanded => &EXPANDED,
        terrain::Audit::None => &[],
    }
}
// Preserve both existing durable keys. Additional keys encode the absolute
// tile, never the order in which a chunk was loaded or an object was found.
pub(super) const KEYS: [i32; SITES.len()] = catalog_keys(SITES);
pub(super) const EXPANDED_KEYS: [i32; EXPANDED.len()] = catalog_keys(EXPANDED);
const fn catalog_keys<const N: usize>(sites: [Site; N]) -> [i32; N] {
    let mut keys = [0; N];
    keys[0] = 24;
    keys[1] = 43;
    let mut i = 2;
    while i < N {
        keys[i] = sites[i].0 * 100_000 + sites[i].1;
        assert!(keys[i] > keys[i - 1]);
        i += 1;
    }
    keys
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Latch {
    Keyed,
    Locked,
    Closed,
    Open,
}
impl Latch {
    pub(super) fn unlocked(open: bool) -> Self {
        if open { Self::Open } else { Self::Closed }
    }
}
#[derive(Clone, Copy)]
struct Layout {
    // Generated orientation and garage index come from pinned properties,
    // not the even/odd convention of the prepared ordinary sprite set.
    lot: Option<(bool, u8)>,
    initially_locked: bool,
    key: i32,
    xy: (i32, i32),
    z: i32,
    index: u8,
    offset: usize,
    sprite: u32,
    // A ground door in a single-level chunk has no sparse entry.
    door: bool,
    door_state_at: Option<usize>,
}
impl Layout {
    fn garage(self) -> bool {
        if let Some((_, member)) = self.lot {
            return member != 0;
        }
        matches!(
            self.sprite & !15,
            0x14800 | 0x14810 | 0x14830 | 0x1ec00 | 0x1ec30
        ) && self.sprite % 16 <= 5
    }
    fn north(self) -> bool {
        if let Some((north, _)) = self.lot {
            return north;
        }
        if self.garage() {
            self.sprite % 16 >= 3
        } else {
            self.sprite & 1 != 0
        }
    }
    fn open_sprite(self) -> u32 {
        self.sprite + if self.garage() { 8 } else { 2 }
    }
    fn other(self) -> (i32, i32, i32) {
        let (x, y, z) = self.tile();
        if self.north() {
            (x, y - 1, z)
        } else {
            (x - 1, y, z)
        }
    }
    fn tile(self) -> (i32, i32, i32) {
        (self.xy.0, self.xy.1, self.z)
    }
    fn chunk(self) -> (i32, i32) {
        (self.xy.0 / 8, self.xy.1 / 8)
    }
    fn frame(self, latch: Latch, actor: i16) -> Vec<u8> {
        let (x, y, z) = self.tile();
        let mut f = crate::server::terrain::object_sync_frame([x, y, z], self.index, 0);
        f.extend([
            u8::from(latch == Latch::Open),
            u8::from(matches!(latch, Latch::Locked | Latch::Keyed)),
            u8::from(latch == Latch::Keyed),
            0,
            0,
        ]);
        if self.door {
            f.extend(500i32.to_be_bytes());
            f.extend(actor.to_be_bytes());
            f.push(0);
        } else {
            f.extend(50i32.to_be_bytes());
        }
        f
    }
    fn publish(self, map: &mut Map, latch: Latch) {
        map.publish_opening(
            self.chunk(),
            self.key,
            self.offset + 3,
            self.door_state_at,
            self.open_sprite(),
            latch,
        );
    }
    fn expected(self) -> Vec<u8> {
        let door = self.door;
        let mut b = vec![2, 1, if door { 17 } else { 26 }];
        b.extend(self.sprite.to_be_bytes());
        if door {
            b.extend([
                0x20,
                0,
                u8::from(self.initially_locked),
                u8::from(self.north()),
            ]);
            b.extend(500i32.to_be_bytes());
            b.extend(500i32.to_be_bytes());
            b.extend(self.sprite.to_be_bytes());
            b.extend(self.open_sprite().to_be_bytes());
            b.extend((-1i32).to_be_bytes());
            b.extend([0, 0]);
        } else {
            b.extend([0, 0, u8::from(self.north())]);
            b.extend(50i32.to_be_bytes());
            b.extend([0; 4]);
            for delta in [2, 0, 4, 6] {
                b.push(1);
                b.extend((self.sprite + delta).to_be_bytes());
            }
            b.extend(50i32.to_be_bytes());
        }
        b
    }
}
fn keys(map: &Map) -> &'static [i32] {
    match map.audit() {
        terrain::Audit::Original => &KEYS,
        terrain::Audit::Expanded => &EXPANDED_KEYS,
        terrain::Audit::None => &[],
    }
}
fn directory(map: &Map) -> io::Result<Vec<Layout>> {
    let mut result = Vec::new();
    for (&key, &(x, y, index, sprite)) in keys(map).iter().zip(sites(map.audit())) {
        let initially_locked = map.audit() == terrain::Audit::Expanded && matches!(key, 24 | 43);
        let invalid = || io::Error::other(format!("invalid opening ({x},{y},0) slot {index}"));
        let coord = (x / 8, y / 8);
        let square = (x % 8 + y % 8 * 8) as u16;
        let obj = map
            .object((x, y), index)
            .filter(|o| o.payload == o.start + 8 && o.containers == 0)
            .ok_or_else(invalid)?;
        let door_state_at = match (sprite, obj.class) {
            (0x4010 | 0x4018 | 0x4019, 26) if map.unlocked_window(coord, square, index) => None,
            (_, 17) => Some(
                map.closed_door(coord, square, index, initially_locked)
                    .ok_or_else(invalid)?,
            ),
            _ => return Err(invalid()),
        };
        let layout = Layout {
            lot: None,
            initially_locked,
            key,
            z: 0,
            xy: (x, y),
            index,
            offset: obj.start,
            sprite,
            door: obj.class == 17,
            door_state_at,
        };
        if !map
            .base(coord)
            .and_then(|b| b.get(obj.start..))
            .is_some_and(|b| b.starts_with(&layout.expected()))
        {
            return Err(invalid());
        }
        result.push(layout);
    }
    if map.audit() == terrain::Audit::Expanded {
        // Only exact single-panel layouts already exercised on these packs.
        // Exclude key-only doors, locked windows, damaged, decorated and
        // ambiguous objects. A raw slot by itself cannot authorize a gate.
        let mut candidates = std::collections::BTreeMap::new();
        for ((x, y), obj, sprite) in map.opening_sites() {
            if EXPANDED.iter().any(|&(a, b, _, _)| (x, y) == (a, b)) || obj.containers != 0 {
                continue;
            }
            let coord = (x / 8, y / 8);
            let square = (x % 8 + y % 8 * 8) as u16;
            let index = obj.slot;
            let door_state_at = match (obj.class, sprite) {
                (
                    17,
                    0x2c00 | 0x2c01 | 0x2c04 | 0x2c05 | 0x2c2c | 0x2c2d | 0x2c38 | 0x2c39 | 0x1f801
                    | 0x1f804 | 0x1f805 | 0x9c41,
                ) => {
                    let Some(at) = map.closed_door(coord, square, index, false) else {
                        continue;
                    };
                    Some(at)
                }
                (26, 0x4010 | 0x4018 | 0x4019) if map.unlocked_window(coord, square, index) => None,
                _ => continue,
            };
            let key =
                crate::persistence::objects::SITE_BASE + x * 65536 + y * 2 + (sprite & 1) as i32;
            let layout = Layout {
                lot: None,
                initially_locked: false,
                key,
                z: 0,
                xy: (x, y),
                index,
                offset: obj.start,
                sprite,
                door: obj.class == 17,
                door_state_at,
            };
            if !map.base(coord).unwrap()[obj.start..].starts_with(&layout.expected()) {
                continue;
            }
            candidates
                .entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(layout));
        }
        result.extend(candidates.into_values().flatten());
        if result.len() != 173 || result.iter().filter(|o| o.door).count() != 127 {
            return Err(io::Error::other("expanded opening directory mismatch"));
        }
    }
    if map.audit() != terrain::Audit::None {
        result.extend(generated(map).filter(|s| !s.garage()));
    }
    Ok(result)
}
// Generated pages are bound to the account fingerprint. Use their actual
// v251 slots, never a coordinate allowlist or a sprite search in raw bytes.
fn generated(map: &Map) -> impl Iterator<Item = Layout> {
    let mut entries = std::collections::BTreeMap::new();
    // Keep historical ground IDs. A free 26-bit bank accommodates eight
    // authenticated cells, 64 levels, local x/y and the orientation bit.
    let cells = map.generated_cells();
    // Allocate in ascending order so the original <=8-cell assignment
    // remains byte-identical. No bank may alias any ground X coordinate.
    let banks: Vec<i32> = (0..32)
        .filter(|&n| cells.iter().all(|&(cx, _)| cx / 4 != n))
        .take(cells.len().div_ceil(8))
        .collect();
    for ((x, y), obj, sprite) in map.sites(true) {
        let coord = (x / 8, y / 8);
        let raw = map.base(coord).unwrap();
        let door = obj.class == 17;
        let north = raw[obj.payload + if door { 2 } else { 1 }] == 1;
        let z = i32::from(obj.square).div_euclid(64);
        let key = if z == 0 {
            i32::MIN | (x << 16) | (y << 1) | i32::from(north)
        } else {
            let cell = cells.binary_search(&(x / 256, y / 256)).unwrap();
            i32::MIN
                | (banks[cell / 8] << 26)
                | (((cell % 8) as i32) << 23)
                | ((z + 32) << 17)
                | ((x % 256) << 9)
                | ((y % 256) << 1)
                | i32::from(north)
        };
        let slot = entries.entry(key);
        if let std::collections::btree_map::Entry::Occupied(mut previous) = slot {
            previous.insert(None);
            continue;
        }
        let sparse = z >= 0 && z < i32::from_be_bytes(raw[24..28].try_into().unwrap());
        let square = obj.square as u16;
        let layout = Layout {
            lot: Some((
                north,
                if door {
                    map.garage_member(sprite).unwrap_or(0)
                } else {
                    0
                },
            )),
            initially_locked: false,
            key,
            z,
            xy: (x, y),
            index: obj.slot,
            offset: obj.start,
            sprite,
            door,
            door_state_at: if door {
                map.closed_door(coord, square, obj.slot, false)
            } else {
                None
            },
        };
        // Negative projection keys are also used by prepared garage
        // panels (-packed) and folding gates (MIN + x*65536 + y).
        // Never alias a separate site, even in distant optional cells.
        let panel = key.wrapping_neg() as u32;
        let panel_xy = ((panel >> 16) as i32, ((panel & 0xffff) >> 1) as i32);
        let hinge_xy = ((key & i32::MAX) >> 16, key & 0xffff);
        let valid = ![panel_xy, hinge_xy]
            .into_iter()
            .any(|(a, b)| !map.generated((a, b)) && map.base((a / 8, b / 8)).is_some())
            && obj.containers == 0
            && (!sparse
                || if door {
                    layout.door_state_at.is_some()
                } else {
                    map.unlocked_window(coord, square, obj.slot)
                })
            && raw[obj.start..].starts_with(&layout.expected());
        slot.or_insert(valid.then_some(layout));
    }
    entries.into_values().flatten()
}
struct Opening {
    boards: [Option<barricades::Boards>; 2],
    layout: Layout,
    gate: Option<GateRef>,
    state: DoorState,
}
impl Opening {
    fn latch(&self) -> Latch {
        if self.layout.initially_locked && self.state.revision == 0 {
            Latch::Locked
        } else {
            Latch::unlocked(self.state.open())
        }
    }
}
type Edges = std::collections::HashSet<((i32, i32, i32), bool)>;
fn bind_edge(
    app: &Application,
    edges: &mut Edges,
    (x, y, z): (i32, i32, i32),
    north: bool,
    door: bool,
) -> io::Result<()> {
    use crate::world::Direction::{North, West};
    let dir = if north { North } else { West };
    let (dx, dy) = dir.delta();
    if !edges.insert(((x, y, z), north))
        || (door
            && (app.world().edge_open(x, y, z, dir) != Some(false)
                || app.world().edge_open(x + dx, y + dy, z, dir.opposite()) != Some(false)))
    {
        return Err(io::Error::other("invalid or duplicate opening edge"));
    }
    Ok(())
}
type ObjectSite = ((i32, i32, i32), u8);
type BuildSite = ((i32, i32, i32), bool, bool); // landing, north axis, reverse face
pub(super) type Reserved = std::collections::HashSet<(i32, i32, i32)>;
pub(super) struct Doors {
    climbs: crate::world::ClimbMap,
    openings: Vec<Opening>,
    by_site: HashMap<ObjectSite, usize>,
    board_sites: HashMap<(i32, i32, i32), (usize, bool)>,
    build_sites: HashMap<BuildSite, usize>,
    by_key: HashMap<i32, usize>,
    panels: Vec<panels::Assembly>,
    panel_keys: HashMap<i32, usize>,
    panel_sites: HashMap<ObjectSite, (usize, usize)>,
    swings: swing::Catalog,
    pub(super) keys: Vec<i32>,
}
impl Doors {
    pub(super) fn covers(audit: terrain::Audit, coord: (i32, i32)) -> bool {
        sites(audit)
            .iter()
            .any(|&(x, y, _, _)| (x / 8, y / 8) == coord)
    }
    // A folding leaf or a plank can change a square's count. No second
    // independent overlay may own that header, even while both are empty.
    pub(super) fn verify(map: &Map) -> io::Result<Reserved> {
        let mut reserved = swing::reserved(&swing::directory(map)?);
        reserved.extend(directory(map)?.iter().map(|l| l.tile()));
        panels::directory(map)?;
        Ok(reserved)
    }
    pub(super) fn reserved(&self) -> Reserved {
        self.openings
            .iter()
            .map(|o| o.layout.tile())
            .chain(self.swings.tiles())
            .collect()
    }
    pub(super) fn floor_exclusions(&self) -> Reserved {
        let mut blocked = self.reserved();
        blocked.extend(self.board_sites.keys().copied());
        blocked
    }
    pub(super) fn open(
        app: &mut Application,
        map: &mut Map,
        controls: &Controls,
    ) -> io::Result<Self> {
        let entries = directory(map)?;
        let keys: Vec<_> = entries.iter().map(|layout| layout.key).collect();
        let states = app
            .store()
            .doors(&keys)
            .map_err(|e| io::Error::other(format!("opening restore: {e:?}")))?;
        let mut doors = Vec::new();
        let mut edges = std::collections::HashSet::new();
        let plans = swing::directory(map)?;
        let mut reserved = swing::reserved(&plans);
        reserved.extend(entries.iter().map(|l| l.tile()));
        let mut board_sites = HashMap::new();
        let mut build_sites = HashMap::new();
        for (layout, state) in entries.into_iter().zip(states) {
            // A closed ordinary door already has two closed baked edges.
            // Validate the binding now but allocate a live gate only for an
            // open override. Dormant doors never participate in gate scans.
            bind_edge(app, &mut edges, layout.tile(), layout.north(), layout.door)?;
            let gate = if layout.door && state.open() {
                Some(app.prepared_door(layout.tile(), layout.north(), state.open())?)
            } else {
                None
            };
            let own = if board_sites.contains_key(&layout.tile()) {
                None
            } else {
                barricades::Boards::open(map, layout, controls, false)
            };
            let other = layout.other();
            let reverse = if map.audit() == terrain::Audit::Expanded && !reserved.contains(&other) {
                barricades::Boards::open(map, layout, controls, true)
            } else {
                None
            };
            if reverse.is_some() {
                reserved.insert(other);
            }
            let boards = [own, reverse];
            for (face, b) in boards.iter().enumerate() {
                if controls
                    .get(Control(10, layout.key, face as i32))
                    .is_some_and(|v| b.is_none() || (v != 0 && state.open()))
                {
                    return Err(io::Error::other("invalid barricade binding"));
                }
                if b.is_some() {
                    let tile = if face == 0 { layout.tile() } else { other };
                    board_sites.insert(tile, (doors.len(), face == 1));
                    build_sites.insert((tile, layout.north(), face == 1), doors.len());
                }
            }
            let door = Opening {
                boards,
                layout,
                gate,
                state,
            };
            layout.publish(map, door.latch());
            doors.push(door);
        }
        let panels = if doors.is_empty() {
            Vec::new()
        } else {
            panels::open(app, map, controls, &mut edges)?
        };
        let swings = swing::open(app, map, controls, &mut edges, plans)?;
        let mut by_site = HashMap::with_capacity(doors.len());
        let mut by_key = HashMap::with_capacity(doors.len());
        for (i, d) in doors.iter().enumerate() {
            if by_site
                .insert((d.layout.tile(), d.layout.index), i)
                .is_some()
                || by_key.insert(d.layout.key, i).is_some()
            {
                return Err(io::Error::other("duplicate opening identity"));
            }
        }
        let mut panel_sites = HashMap::new();
        let mut panel_keys = HashMap::new();
        for (g, group) in panels.iter().enumerate() {
            for (i, part) in group.parts().enumerate() {
                let site = (part.tile(), part.index);
                if by_site.contains_key(&site)
                    || by_key.contains_key(&part.key)
                    || panel_sites.insert(site, (g, i)).is_some()
                    || panel_keys.insert(part.key, g).is_some()
                {
                    return Err(io::Error::other("duplicate linked opening identity"));
                }
            }
        }
        Ok(Self {
            by_site,
            board_sites,
            build_sites,
            by_key,
            panel_sites,
            panel_keys,
            climbs: app.world().climb_map(),
            swings,
            panels,
            openings: doors,
            keys,
        })
    }
    pub(super) fn climbable_edge(
        &self,
        step: crate::player::SillStep,
        view: &Downloads,
        tall: bool,
    ) -> bool {
        let (a, b) = step.from;
        let (c, d) = step.to;
        if !matches!((a.abs_diff(c), b.abs_diff(d)), (1, 0) | (0, 1))
            || ![step.from, step.to]
                .into_iter()
                .all(|(x, y)| view.received_chunk((x.div_euclid(8), y.div_euclid(8))))
        {
            return false;
        }
        let (x, y) = (a.max(c), b.max(d));
        self.climbs.allows((x, y, step.z), a != c, tall)
    }
    /// Resolve the directed endpoints from the server's directory, never
    /// from the claimed landing in a character-state message. Seeing one
    /// side must not permit a climb into undelivered terrain.
    pub(super) fn sill(
        &self,
        window: (i32, i32),
        slot: u8,
        from: (i32, i32),
        z: i32,
        view: &Downloads,
    ) -> Option<(DoorState, crate::player::SillStep)> {
        let opening = &self.openings[*self.by_site.get(&((window.0, window.1, z), slot))?];
        if opening.layout.door {
            return None;
        }
        let other = if opening.layout.north() {
            (window.0, window.1 - 1)
        } else {
            (window.0 - 1, window.1)
        };
        let to = if from == window {
            other
        } else if from == other {
            window
        } else {
            return None;
        };
        if !opening.state.open()
            || view.seen_doors.get(&opening.layout.key) != Some(&Latch::Open)
            || !view.received_chunk((other.0 / 8, other.1 / 8))
        {
            return None;
        }
        Some((opening.state, crate::player::SillStep { from, to, z }))
    }
    pub(super) fn reconcile(&self, peer: &mut Peer) {
        self.swings.reconcile(peer);
        let mut groups = Vec::new();
        for (key, seen) in &peer.downloads.seen_doors {
            if let Some(&group) = self.panel_keys.get(key)
                && self.panels[group].state != *seen
            {
                groups.push(group);
            }
        }
        groups.sort_unstable();
        groups.dedup();
        for g in groups {
            self.panels[g].reconcile(peer);
        }
        // Reconcile just subscribed sites in catalog order. A cold region
        // never adds an opening scan to an unrelated fragment completion.
        let mut stale = Vec::new();
        for (key, seen) in &mut peer.downloads.seen_doors {
            if let Some(&i) = self.by_key.get(key) {
                let open = self.openings[i].latch();
                if *seen != open {
                    *seen = open;
                    stale.push(i);
                }
            }
        }
        stale.sort_unstable();
        for i in stale {
            let door = &self.openings[i];
            peer.notify(door.layout.frame(door.latch(), -1));
        }
        self.reconcile_boards(peer, false);
    }
}
impl Host<'_> {
    pub(super) fn toggle_context_door(&mut self, i: usize, site: ((i32, i32, i32), u8)) -> io::Result<bool> {
        let Some(who) = self.live[i].active() else { return Ok(false) };
        let Some(&index) = self.world.doors.by_site.get(&site) else { return Ok(false) };
        let door = &self.world.doors.openings[index];
        if !door.layout.door { return Ok(false) }
        let desired = Latch::unlocked(!door.state.open());
        let frame = door.layout.frame(desired, who.online());
        self.sync_door(i, &frame)?;
        let changed = self.world.doors.openings[index].latch() == desired;
        if changed { self.live[i].notify(frame); }
        Ok(changed)
    }
    pub(super) fn sync_door(&mut self, i: usize, frame: &[u8]) -> io::Result<bool> {
        let peer = &self.live[i];
        let Phase::Active { admission, .. } = peer.phase else {
            return Ok(false);
        };
        if !matches!(frame.len(), 27 | 30) && !(31..=127).contains(&frame.len()) {
            return Ok(false);
        }
        let coord = |at| i32::from_be_bytes(frame[at..at + 4].try_into().unwrap());
        let tile = (coord(3), coord(7), coord(11));
        if let Some((j, part)) = self.world.doors.swing(tile, frame[15]) {
            return self.sync_swing(i, j, part, frame);
        }
        if let Some((group, member)) = self.world.doors.find_panel(tile, frame[15]) {
            return self.sync_panels(i, group, member, frame);
        }
        let Some(&site) = self.world.doors.by_site.get(&(tile, frame[15])) else {
            eprintln!("Door sync ignored: unknown site tile={tile:?} index={}", frame[15]);
            return Ok(true);
        };
        let door = &mut self.world.doors.openings[site];
        let layout = door.layout;
        if !peer.downloads.seen_doors.contains_key(&layout.key) {
            eprintln!("Door sync denied: key={} tile={tile:?} reason=seen_doors", layout.key);
            return Ok(true);
        }
        let keys = &self.world.doors.keys;
        let id = peer.active().unwrap();
        let actor = id.online();
        let desired = Latch::unlocked(frame[18] == 1);
        let prior = door.latch();
        // Both endpoints of the bathroom door are indoors. Only the south
        // endpoint of the exterior door belongs to the house. Never take a
        // client's lock bits or reported coordinates as authority.
        let outside = prior == Latch::Locked
            && layout.key == 24
            && !self
                .world
                .app
                .can_access(&admission, id.owner, layout.tile());
        let next = if outside
            || (desired == Latch::Open) == door.state.open()
            || frame != layout.frame(desired, actor)
        {
            if frame != layout.frame(desired, actor) {
                eprintln!(
                    "Door sync denied: key={} tile={tile:?} reason=frame_mismatch desired={desired:?} actor={actor}",
                    layout.key
                );
            }
            None
        } else if layout.door {
            self.world.app.change_door(
                &admission,
                &mut door.gate,
                [tile, layout.other()],
                keys,
                door.state,
            )?
        } else {
            self.world
                .app
                .change_window(&admission, [tile, layout.other()], keys, door.state)?
        };
        if next.is_none() && frame == layout.frame(desired, actor) && !outside {
            eprintln!(
                "Door sync denied: key={} tile={tile:?} reason=change_refused (endpoint/obstacle)",
                layout.key
            );
        }
        if let Some(next) = next {
            door.state = next;
            layout.publish(&mut self.world.map, desired);
            for (j, recipient) in self.live.iter_mut().enumerate() {
                if recipient.active().is_some()
                    && let Some(seen) = recipient.downloads.seen_doors.get_mut(&layout.key)
                {
                    *seen = desired;
                    // An inside toggle can send a speculative unlock first.
                    // Confirm the final state after any private correction.
                    if i != j
                        || prior == Latch::Locked
                        || recipient.downloads.refreshing(layout.chunk())
                    {
                        recipient.notify(layout.frame(desired, actor));
                    }
                }
            }
        } else if frame != layout.frame(prior, actor) {
            self.live[i].notify(layout.frame(prior, -1));
        }
        Ok(true)
    }
}
