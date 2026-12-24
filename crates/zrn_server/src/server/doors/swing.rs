//! One assembly owns the latch. Terrain, sparse state and receiver snapshots
//! belong to individual pages, including destinations with no closed leaves.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use terrain::{FoldId, FoldPage};
type Tile = (i32, i32, i32);
type Coord = (i32, i32);
type Edge = (Tile, Tile);
fn chunk((x, y, _): Tile) -> Coord {
    (x.div_euclid(8), y.div_euclid(8))
}
struct Pose {
    site: ObjectSite,
    body: Vec<u8>,
}
impl Pose {
    fn remove(&self) -> Vec<u8> {
        let ((x, y, z), slot) = self.site;
        crate::server::terrain::object_remove_frame([x,y,z],i16::from(slot))
    }
    fn add(&self) -> Vec<u8> {
        let ((x, y, z), slot) = self.site;
        let mut b = crate::server::network_frame::PacketKind::AddItemToMap.start_packet();
        b.extend(&self.body[1..]);
        b.extend(crate::server::terrain::object_placement([x,y,z],i32::from(slot),true,false));
        b
    }
}
struct Panel {
    number: usize,
    health: i32,
    poses: [Pose; 2],
    edge: Edge,
    folded: Edge,
}
impl Panel {
    fn hinge(&self) -> bool {
        matches!(self.number, 0 | 3)
    }
    fn frame(&self, open: bool, actor: i16) -> Vec<u8> {
        let ((x, y, z), slot) = self.poses[0].site;
        let mut f = crate::server::terrain::object_sync_frame([x, y, z], slot, 0);
        f.extend([u8::from(open), 0, 0, 0, 0]);
        f.extend(self.health.to_be_bytes());
        f.extend(actor.to_be_bytes());
        f.push(0);
        f
    }
}
pub(super) struct Plan {
    control: Control,
    north: bool,
    panels: Vec<Panel>,
    pages: BTreeMap<Coord, FoldPage>,
    edges: Vec<Edge>,
    sweep: Vec<Tile>,
    interior: Vec<Edge>,
}
struct Swing {
    plan: Plan,
    gates: Vec<GateRef>,
    open: bool,
}
#[derive(Default)]
pub(super) struct Catalog {
    groups: Vec<Swing>,
    by_control: BTreeMap<Control, usize>,
    by_site: HashMap<ObjectSite, (usize, usize)>,
}
impl Plan {
    fn build(map: &Map, (x, y, z): Tile, north: bool) -> Option<Self> {
        if !(0..32768).contains(&x) || !(0..32768).contains(&y) {
            return None;
        }
        let mut pages = BTreeMap::new();
        let mut panels = Vec::new();
        let mut sweep = Vec::with_capacity(8);
        let mut interior = Vec::with_capacity(8);
        let mut found = [false; 4];
        let mut family = None;
        for (i, present) in found.iter_mut().enumerate() {
            let closed = if north {
                (x + i as i32, y, z)
            } else {
                (x, y - i as i32, z)
            };
            let Some(leaf) = map.fold_leaf(closed, north, i)? else {
                continue;
            };
            let fixed = matches!(i, 0 | 3);
            let occupied = if i < 2 { 0 } else { 3 };
            let depth = i32::from(!fixed);
            let folded = if north {
                (x + occupied, y + depth, z)
            } else {
                (x + depth, y - occupied, z)
            };
            let original = u32::from_be_bytes(leaf.body[3..7].try_into().ok()?);
            // The tile directory identifies each member; do not join two
            // different sprite sheets just because their indices line up.
            let sheet = if original < 1048576 {
                original / 1024
            } else {
                original / 512 + 2048
            };
            if *family.get_or_insert(sheet) != sheet {
                return None;
            }
            let sprite = original
                + if north {
                    [5, 3, 4, 4][i]
                } else {
                    [4, 4, 5, 3][i]
                };
            let mut moved = leaf.body.clone();
            moved[3..7].copy_from_slice(&sprite.to_be_bytes());
            moved[leaf.payload] = 1;
            moved[leaf.payload + 19..leaf.payload + 23].copy_from_slice(&leaf.key);
            let page = pages.entry(chunk(closed)).or_default();
            let slot = if fixed {
                leaf.depart(page, Some(&moved));
                leaf.slot
            } else {
                leaf.depart(page, None);
                let target = map.fold_target(folded)?;
                target.append(pages.entry(chunk(folded)).or_default(), &moved, leaf.key);
                target.next()
            };
            let (a, b, _) = closed;
            let other = if north { (a, b - 1, z) } else { (a - 1, b, z) };
            // Each surviving hinge needs its complete two-by-two sweep,
            // even if that side has lost the attached center panel.
            if fixed {
                let (x0, y0) = if north {
                    (a - i32::from(i == 3), b)
                } else {
                    (a, b - i32::from(i == 0))
                };
                let corners = [
                    (x0, y0, z),
                    (x0 + 1, y0, z),
                    (x0 + 1, y0 + 1, z),
                    (x0, y0 + 1, z),
                ];
                sweep.extend(corners);
                for k in 0..4 {
                    interior.push((corners[k], corners[(k + 1) % 4]));
                }
            }
            let (a, b, _) = folded;
            let d = if i < 2 { -1 } else { 1 };
            let side = if north { (a + d, b, z) } else { (a, b - d, z) };
            *present = true;
            panels.push(Panel {
                number: i,
                health: leaf.health,
                edge: (closed, other),
                folded: (folded, side),
                poses: [
                    Pose {
                        site: (closed, leaf.slot),
                        body: leaf.body,
                    },
                    Pose {
                        site: (folded, slot),
                        body: moved,
                    },
                ],
            });
        }
        // A lost middle or a destroyed pair leaves a usable hinge. Never
        // materialize a missing leaf or move an orphaned center panel.
        if !(found[0] || found[3]) || (found[1] && !found[0]) || (found[2] && !found[3]) {
            return None;
        }
        let edges = panels.iter().map(|p| p.edge).collect();
        let control = Control(8, i32::MIN + x * 65536 + y, if z == 0 { 0 } else { z + 33 });
        Some(Self {
            control,
            north,
            panels,
            pages,
            edges,
            sweep,
            interior,
        })
    }
    fn id(&self, c: Coord) -> FoldId {
        (self.control.1, self.control.2, c)
    }
    fn tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        self.panels.iter().flat_map(|p| [p.edge.0, p.folded.0])
    }
    fn publish(&self, app: &mut Application, map: &mut Map, open: bool, initial: bool) {
        if open || !initial {
            for p in &self.panels {
                app.fold_edge(p.folded.0, p.folded.1, open);
            }
        }
        for (&c, page) in &self.pages {
            map.publish_fold(self.id(c), page, open);
        }
    }
    fn obstructed(&self, w: &crate::world::World) -> bool {
        use crate::world::Direction::{East, North, South, West};
        self.sweep
            .iter()
            .any(|&tile| w.occupied(tile) || w.on_stairs(tile))
            || self.interior.iter().any(|&((x, y, z), (a, b, _))| {
                let dir = match (a - x, b - y) {
                    (1, 0) => East,
                    (0, 1) => South,
                    (-1, 0) => West,
                    (0, -1) => North,
                    _ => unreachable!(),
                };
                // A second opening in the swing path still owns its edge even
                // when its live override happens to be open.
                w.edge_open(x, y, z, dir) != Some(true)
                    || w.edge_open(a, b, z, dir.opposite()) != Some(true)
                    || w.barrier((x, y, z), (a, b, z))
            })
    }
    fn visible(&self, p: &Peer, state: bool) -> bool {
        self.pages.keys().all(|&c| {
            p.downloads.received_chunk(c) && p.downloads.seen_folds.get(&self.id(c)) == Some(&state)
        })
    }
}
pub(super) fn directory(map: &Map) -> io::Result<Vec<Plan>> {
    let mut all = Vec::new();
    let mut reserved = Reserved::new();
    for (tile, north) in map.fold_anchors() {
        let Some(plan) = Plan::build(map, tile, north) else {
            continue;
        };
        if plan.tiles().any(|t| reserved.contains(&t)) {
            return Err(io::Error::other("overlapping folding gate squares"));
        }
        reserved.extend(plan.tiles());
        all.push(plan);
    }
    Ok(all)
}
pub(super) fn reserved(plans: &[Plan]) -> Reserved {
    plans.iter().flat_map(Plan::tiles).collect()
}
impl Catalog {
    pub(super) fn tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        self.groups.iter().flat_map(|s| s.plan.tiles())
    }
    pub(super) fn reconcile(&self, p: &mut Peer) {
        // Only coalesce plans for visible pages. An unloaded assembly has
        // neither update work nor a receiver-side generation.
        let stale: BTreeSet<_> = p
            .downloads
            .seen_folds
            .iter()
            .filter_map(|(&(key, level, _), &seen)| {
                let &i = self.by_control.get(&Control(8, key, level))?;
                (self.groups[i].open != seen).then_some(i)
            })
            .collect();
        for i in stale {
            self.groups[i].notify(p, -1, false);
        }
    }
}
pub(super) fn open(
    app: &mut Application,
    map: &mut Map,
    controls: &Controls,
    edges: &mut Edges,
    plans: Vec<Plan>,
) -> io::Result<Catalog> {
    let mut catalog = Catalog::default();
    for plan in plans {
        let index = catalog.groups.len();
        if catalog.by_control.insert(plan.control, index).is_some() {
            return Err(io::Error::other("duplicate gate control"));
        }
        let open = controls.get(plan.control) == Some(1);
        let mut gates = Vec::new();
        for (i, panel) in plan.panels.iter().enumerate() {
            bind_edge(app, edges, panel.edge.0, plan.north, true)?;
            if open {
                gates.push(app.prepared_door(panel.edge.0, plan.north, true)?);
            }
            for pose in &panel.poses {
                if catalog
                    .by_site
                    .insert(pose.site, (index, i))
                    .is_some_and(|prior| prior != (index, i))
                {
                    return Err(io::Error::other("ambiguous gate slot"));
                }
            }
        }
        plan.publish(app, map, open, true);
        catalog.groups.push(Swing { plan, gates, open });
    }
    Ok(catalog)
}
impl Swing {
    fn notify(&self, p: &mut Peer, actor: i16, force: bool) {
        let plan = &self.plan;
        // On a coherent complete assembly the stock hinge operation updates
        // every panel. A split/staged or partial view instead needs only the
        // slot changes on pages it actually received, removals before adds.
        if plan.visible(p, !self.open) || (force && plan.visible(p, self.open)) {
            let hinge = plan.panels.iter().find(|panel| panel.hinge()).unwrap();
            p.notify(hinge.frame(self.open, actor));
        } else {
            let stale = |pose: &Pose| {
                p.downloads
                    .seen_folds
                    .get(&plan.id(chunk(pose.site.0)))
                    .is_some_and(|&v| v != self.open)
            };
            let old = usize::from(!self.open);
            let new = usize::from(self.open);
            let mut frames = Vec::new();
            for panel in &plan.panels {
                if stale(&panel.poses[old]) {
                    frames.push(panel.poses[old].remove());
                }
            }
            for panel in &plan.panels {
                if stale(&panel.poses[new]) {
                    frames.push(panel.poses[new].add());
                }
            }
            for f in frames {
                p.notify(f);
            }
        }
        for &c in plan.pages.keys() {
            if let Some(seen) = p.downloads.seen_folds.get_mut(&plan.id(c)) {
                *seen = self.open;
            }
        }
    }
}
impl Doors {
    pub(in crate::server) fn has_swing(&self, key: i32, level: i32) -> bool {
        self.swings.by_control.contains_key(&Control(8, key, level))
    }
    pub(super) fn swing(&self, t: Tile, slot: u8) -> Option<(usize, usize)> {
        self.swings.by_site.get(&(t, slot)).copied()
    }
}
impl Host<'_> {
    pub(super) fn sync_swing(
        &mut self,
        i: usize,
        j: usize,
        part: usize,
        f: &[u8],
    ) -> io::Result<bool> {
        let p = &self.live[i];
        let Phase::Active { admission, .. } = p.phase else {
            return Ok(false);
        };
        let actor = p.active().unwrap().online();
        let w = &mut self.world;
        let s = &mut w.doors.swings.groups[j];
        let plan = &s.plan;
        let requested = &plan.panels[part];
        if !plan.visible(p, s.open) {
            if requested.hinge() && p.downloads.received_chunk(chunk(requested.edge.0)) {
                self.live[i].notify(requested.frame(s.open, -1));
            }
            return Ok(true);
        }
        if f == requested.frame(s.open, actor) {
            return Ok(true);
        }
        let next = !s.open;
        let mut access = Vec::new();
        for panel in &plan.panels {
            let (a, b) = panel.edge;
            access.extend([a, b]);
            if s.open {
                access.push(panel.folded.0);
            }
        }
        if !requested.hinge()
            || f != requested.frame(next, actor)
            || plan.obstructed(w.app.world())
            || !w.app.operate_panels(
                &admission,
                &mut s.gates,
                &plan.edges,
                &access,
                next,
                |store| w.controls.set(store, plan.control, next.into()),
            )?
        {
            s.notify(&mut self.live[i], -1, true);
            return Ok(true);
        }
        s.open = next;
        plan.publish(&mut w.app, &mut w.map, next, false);
        for peer in &mut self.live {
            if peer.climb.is_some_and(|c| c.touches(&plan.sweep)) {
                peer.climb = None;
            }
            if peer.active().is_some() {
                s.notify(peer, actor, true);
            }
        }
        Ok(true)
    }
}
