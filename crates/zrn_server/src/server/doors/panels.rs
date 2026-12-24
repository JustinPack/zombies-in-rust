//! Keyed prepared entrances and roll-up panels. Generated complete runs
//! have no implicit building keys; their identity comes from the lot set.
use super::*;
use std::collections::BTreeMap;
type Tile = (i32, i32, i32);
pub(super) struct Run {
    parts: Vec<Layout>,
    code: i32,
    initial: Latch,
}
pub(super) struct Assembly {
    run: Run,
    gates: Vec<GateRef>,
    pub(super) state: Latch,
}
const KEYED: i64 = 3;
fn control(run: &Run) -> Control {
    Control(1, run.parts[0].key, 0)
}
fn grant(code: i32, owner: OwnerId) -> Control {
    Control(2, code, owner.0 as i32)
}
fn invalid() -> io::Error {
    io::Error::other("invalid linked door or lock state")
}
fn along((x, y, z): Tile, north: bool, i: i32) -> Tile {
    if north { (x + i, y, z) } else { (x, y - i, z) }
}

pub(super) fn directory(map: &Map) -> io::Result<Vec<Run>> {
    if map.audit() != terrain::Audit::Expanded {
        return Ok(vec![]);
    }
    let mut parts = BTreeMap::new();
    let mut runs = Vec::new();
    for (xy, obj, sprite) in map.opening_sites() {
        if obj.class != 17 || obj.containers != 0 {
            continue;
        }
        let Some((at, code)) = map.lock_code(xy, obj.slot) else {
            continue;
        };
        if code <= 0 {
            continue;
        }
        let north = map.base((xy.0 / 8, xy.1 / 8)).unwrap()[obj.payload + 2] == 1;
        let layout = Layout {
            lot: None,
            key: -(xy.0 * 65536 + xy.1 * 2 + i32::from(north)),
            xy,
            z: 0,
            index: obj.slot,
            sprite,
            offset: obj.start,
            initially_locked: true,
            door: true,
            door_state_at: Some(at),
        };
        let mut expected = layout.expected();
        let bytes = &map.base(layout.chunk()).unwrap()[obj.start..];
        if layout.garage() {
            if !bytes.starts_with(&expected) {
                continue;
            }
            if parts
                .insert((layout.tile(), layout.north()), (layout, code))
                .is_some()
            {
                return Err(invalid());
            }
        } else if matches!(
            sprite,
            0x2c00
                | 0x2c01
                | 0x2c04
                | 0x2c05
                | 0x2c2c
                | 0x2c2d
                | 0x2c38
                | 0x2c39
                | 0x1f801
                | 0x1f804
                | 0x1f805
        ) {
            expected[31] = 1;
            if bytes.starts_with(&expected) {
                runs.push(Run {
                    parts: vec![layout],
                    code,
                    initial: Latch::Keyed,
                });
            }
        }
    }
    for (&(tile, north), &(first, code)) in &parts {
        if !(first.sprite % 16).is_multiple_of(3) {
            continue;
        }
        let mut group = vec![first];
        for i in 1..8 {
            let Some(&(next, key)) = parts.get(&(along(tile, north, i), north)) else {
                break;
            };
            if key != code {
                break;
            }
            if next.sprite == first.sprite + 1 {
                group.push(next);
                continue;
            }
            if next.sprite == first.sprite + 2 && i >= 2 {
                group.push(next);
                runs.push(Run {
                    parts: group,
                    code,
                    initial: Latch::Locked,
                });
            }
            break;
        }
    }
    if runs.len() != 79 || runs.iter().filter(|r| r.parts.len() > 1).count() != 33 {
        return Err(invalid());
    }
    runs.sort_by_key(|r| r.parts[0].key);
    if !runs
        .windows(2)
        .all(|r| r[0].parts[0].key < r[1].parts[0].key)
    {
        return Err(invalid());
    }
    // Append, never reorder the prepared assemblies: their ordinal is
    // embedded in historical issued-key identities. Part 2 may repeat.
    let lots: BTreeMap<_, _> = generated(map)
        .filter(|p| p.garage())
        .map(|p| ((p.tile(), p.north()), p))
        .collect();
    for (&(tile, north), &first) in &lots {
        if first.lot != Some((north, 1)) {
            continue;
        }
        let mut group = vec![first];
        for i in 1..8 {
            let Some(&next) = lots.get(&(along(tile, north, i), north)) else {
                break;
            };
            if next.lot == Some((north, 2)) && next.sprite == first.sprite + 1 {
                group.push(next);
                continue;
            }
            if next.lot == Some((north, 3)) && next.sprite == first.sprite + 2 && i >= 2 {
                group.push(next);
                runs.push(Run {
                    parts: group,
                    code: 0,
                    initial: Latch::Closed,
                });
            }
            break;
        }
    }
    Ok(runs)
}
pub(super) fn open(
    app: &mut Application,
    map: &mut Map,
    controls: &Controls,
    edges: &mut Edges,
) -> io::Result<Vec<Assembly>> {
    let mut out = vec![];
    for run in directory(map)? {
        let state = match controls.get(control(&run)) {
            None => run.initial,
            Some(0) => Latch::Closed,
            Some(1) => Latch::Open,
            Some(KEYED) if run.code > 0 => Latch::Keyed,
            _ => return Err(invalid()),
        };
        let mut gates = vec![];
        for layout in &run.parts {
            bind_edge(app, edges, layout.tile(), layout.north(), true)?;
            if state == Latch::Open {
                gates.push(app.prepared_door(layout.tile(), layout.north(), true)?);
            }
            layout.publish(map, state);
        }
        out.push(Assembly { run, gates, state });
    }
    Ok(out)
}
impl Assembly {
    pub(super) fn parts(&self) -> impl Iterator<Item = &Layout> {
        self.run.parts.iter()
    }
    fn frame(
        &self,
        selected: usize,
        state: Latch,
        actor: i16,
        view: Option<&Downloads>,
    ) -> Vec<u8> {
        let parts = &self.run.parts;
        let mut f = parts[selected].frame(state, actor);
        if parts.len() == 1 {
            return f;
        }
        f[29] = 1;
        f.push(0);
        for idx in (0..=selected).rev().chain(selected + 1..parts.len()) {
            let p = parts[idx];
            if view.is_some_and(|v| !v.seen_doors.contains_key(&p.key)) {
                continue;
            }
            f[30] += 1;
            f.extend([1, 0, p.index]);
            f.extend(p.xy.0.to_be_bytes());
            f.extend(p.xy.1.to_be_bytes());
            f.push(p.z as u8);
        }
        f
    }
    pub(super) fn reconcile(&self, peer: &mut Peer) {
        if let Some(i) = self.run.parts.iter().position(|p| {
            peer.downloads
                .seen_doors
                .get(&p.key)
                .is_some_and(|s| *s != self.state)
        }) {
            self.notify(peer, i, -1);
        }
    }
    fn notify(&self, peer: &mut Peer, i: usize, actor: i16) {
        let f = self.frame(i, self.state, actor, Some(&peer.downloads));
        for p in &self.run.parts {
            if let Some(s) = peer.downloads.seen_doors.get_mut(&p.key) {
                *s = self.state;
            }
        }
        peer.notify(f);
    }
}
impl Doors {
    pub(super) fn find_panel(&self, tile: Tile, slot: u8) -> Option<(usize, usize)> {
        self.panel_sites.get(&(tile, slot)).copied()
    }
    // One stock Key per distinct building, never one per panel. Project
    // into a copy so no grant can change the issued starter checkpoint.
    pub(in crate::server) fn key_group(&self, code: i32, serial: i32) -> Option<(i32, Vec<u8>)> {
        if code <= 0 {
            return None;
        }
        let index = self.panels.iter().position(|a| a.run.code == code)?;
        if !(1..=64).contains(&serial) || index >= 256 {
            return None;
        }
        let id = 0x6100_0000i32 + serial * 256 + index as i32;
        let mut group = 1u32.to_be_bytes().to_vec();
        group.extend(13u32.to_be_bytes());
        group.extend(1097u16.to_be_bytes());
        group.push(255);
        group.extend(id.to_be_bytes());
        group.push(0);
        group.extend(code.to_be_bytes());
        group.push(0);
        Some((id, group))
    }
    pub(in crate::server) fn key_items(
        &self,
        controls: &Controls,
        owner: OwnerId,
    ) -> BTreeMap<inventory::Issued, (i32, Vec<u8>)> {
        let mut groups = BTreeMap::new();
        for assembly in &self.panels {
            let code = assembly.run.code;
            let key = inventory::Issued::Key(code);
            if code <= 0 || controls.get(grant(code, owner)) != Some(1) || groups.contains_key(&key)
            {
                continue;
            }
            // Closed owner range 1..=64 and <256 audited assemblies. IDs
            // are disjoint from the worn items and stable across reconnect.
            let serial = controls
                .get(Control(7, code, owner.0 as i32))
                .unwrap_or_default();
            let serial = if serial == 0 {
                owner.0 as i32
            } else {
                serial as i32
            };
            if let Some(group) = self.key_group(code, serial) {
                groups.insert(key, group);
            }
        }
        groups
    }
    pub(in crate::server) fn code(&self, key: i32) -> Option<i32> {
        self.panels
            .iter()
            .find(|g| g.run.parts.iter().any(|p| p.key == key))
            .map(|g| g.run.code)
            .filter(|&code| code > 0)
    }
    pub(in crate::server) fn has_code(&self, code: i32) -> bool {
        code > 0 && self.panels.iter().any(|g| g.run.code == code)
    }
    fn layouts(&self) -> impl Iterator<Item = Layout> + '_ {
        self.openings
            .iter()
            .map(|o| o.layout)
            .chain(self.panels.iter().flat_map(|g| g.run.parts.iter().copied()))
    }
    pub(in crate::server) fn site(&self, x: i32, y: i32, slot: u8) -> Option<i32> {
        self.layouts()
            .find(|l| l.z == 0 && l.xy == (x, y) && l.index == slot)
            .map(|l| l.key)
    }
    pub(in crate::server) fn edge(&self, key: i32) -> Option<(Tile, Tile)> {
        self.layouts()
            .find(|l| l.key == key)
            .map(|l| (l.tile(), l.other()))
    }
    pub(in crate::server) fn has_group(&self, id: i32) -> bool {
        self.panels.iter().any(|g| g.run.parts[0].key == id)
    }
}
impl Host<'_> {
    pub(super) fn sync_panels(
        &mut self,
        i: usize,
        g: usize,
        selected: usize,
        frame: &[u8],
    ) -> io::Result<bool> {
        let p = &self.live[i];
        let Some(id) = p.active() else {
            return Ok(false);
        };
        let Phase::Active { admission, .. } = p.phase else {
            return Ok(false);
        };
        let group = &mut self.world.doors.panels[g];
        let part = group.run.parts[selected];
        if !p.downloads.seen_doors.contains_key(&part.key) {
            return Ok(true);
        }
        let actor = id.online();
        let desired = match &frame[18..21] {
            [1, 0, 0] => Latch::Open,
            [0, 0, 0] => Latch::Closed,
            [0, 1, 1] => Latch::Keyed,
            _ => Latch::Locked,
        };
        if frame == group.frame(selected, group.state, actor, None) {
            return Ok(true);
        }
        // A physical prepared key is not a duplicate administrative grant.
        // Permissions follow its current holder, never its original container.
        let owns = self.world.controls.get(grant(group.run.code, id.owner)) == Some(1)
            || self
                .world
                .storage
                .has_key(&self.world.controls, id.owner, group.run.code);
        let valid = desired != Latch::Locked
            && desired != group.state
            && !(group.state == Latch::Open && desired == Latch::Keyed)
            && (owns
                || (matches!(group.state, Latch::Open | Latch::Closed) && desired != Latch::Keyed))
            && group
                .run
                .parts
                .iter()
                .all(|s| p.downloads.seen_doors.get(&s.key) == Some(&group.state))
            && frame == group.frame(selected, desired, actor, None)
            && group.run.parts.iter().all(|s| {
                let w = self.world.app.world();
                if s.garage() {
                    !w.vehicle_across(s.tile(), s.other())
                } else {
                    !w.shadow_at(s.tile())
                }
            });
        let edges: Vec<_> = group
            .parts()
            .map(|part| (part.tile(), part.other()))
            .collect();
        debug_assert_eq!(group.state == Latch::Open, !group.gates.is_empty());
        let value = match desired {
            Latch::Keyed => KEYED,
            Latch::Open => 1,
            _ => 0,
        };
        let key = control(&group.run);
        if !valid
            || !self.world.app.operate_panels(
                &admission,
                &mut group.gates,
                &edges,
                &[edges[selected].0, edges[selected].1],
                desired == Latch::Open,
                |store| self.world.controls.set(store, key, value),
            )?
        {
            group.notify(&mut self.live[i], selected, -1);
            return Ok(true);
        }
        group.state = desired;
        for part in &group.run.parts {
            part.publish(&mut self.world.map, desired);
        }
        for peer in &mut self.live {
            if peer.active().is_none() {
                continue;
            }
            let visible = |n: usize| {
                peer.downloads
                    .seen_doors
                    .contains_key(&group.run.parts[n].key)
            };
            if let Some(at) = std::iter::once(selected)
                .chain(0..group.run.parts.len())
                .find(|&n| visible(n))
            {
                group.notify(peer, at, actor);
            }
        }
        Ok(true)
    }
}
