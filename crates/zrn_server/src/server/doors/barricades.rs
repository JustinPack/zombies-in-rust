//! A plank stack belongs to one physical face. Both faces block the same
//! edge. Never take health, inventory bodies or a new object slot on trust.
use super::*;
use inventory::materials::Supplies;
type Stack = [u16; 4];
const EXTENDED: i64 = 1 << 40;
fn simple(total: u16) -> Stack {
    std::array::from_fn(|i| total.saturating_sub(i as u16 * 1000).min(1000))
}
fn encode(h: Stack) -> i64 {
    let total = h.iter().sum();
    if simple(total) == h {
        return i64::from(total);
    }
    h.into_iter()
        .enumerate()
        .fold(EXTENDED, |bits, (i, n)| bits | (i64::from(n) << (10 * i)))
}
fn decode(v: i64) -> Option<Stack> {
    if (0..=4000).contains(&v) {
        return Some(simple(v as u16));
    }
    let h = std::array::from_fn(|i| ((v >> (10 * i)) & 1023) as u16);
    (h.iter().all(|n| *n <= 1000) && !h.windows(2).any(|w| w[0] == 0 && w[1] > 0) && encode(h) == v)
        .then_some(h)
}
#[derive(Clone, Copy)]
pub(super) struct Boards {
    site: terrain::BoardSite,
    reverse: bool,
    pub(super) slot: u8,
    health: Stack,
}
impl Boards {
    pub(super) fn open(
        map: &mut Map,
        l: Layout,
        controls: &Controls,
        reverse: bool,
    ) -> Option<Self> {
        let (site, slot) = if reverse {
            map.reverse_board_site(l.other(), l.north())?
        } else {
            (
                map.board_site(l.tile(), l.index, l.offset + l.expected().len(), l.north())?,
                l.index + 1,
            )
        };
        let health = decode(
            controls
                .get(Control(10, l.key, reverse.into()))
                .unwrap_or(0),
        )?;
        let b = Self {
            site,
            reverse,
            health,
            slot,
        };
        b.publish(map, l, None);
        Some(b)
    }
    fn tile(self, l: Layout) -> (i32, i32, i32) {
        if self.reverse { l.other() } else { l.tile() }
    }
    fn object(self, l: Layout) -> Vec<u8> {
        let dir = match (l.north(), self.reverse) {
            (true, false) => 0,
            (false, false) => 2,
            (true, true) => 4,
            (false, true) => 6,
        };
        let mut b = vec![1, 27, dir, 4];
        for n in self.health {
            b.extend(n.to_be_bytes());
        }
        b.extend([0; 4]);
        b
    }
    fn publish(self, map: &mut Map, l: Layout, cover: Option<terrain::CoverEdit>) {
        let (x, y, _) = self.tile(l);
        let edit = terrain::BoardEdit {
            site: self.site,
            key: (l.key, self.reverse),
            health: self.health,
            object: self.object(l),
        };
        map.publish_boards((x / 8, y / 8), edit, cover);
    }
    fn notify(self, l: Layout, p: &mut Peer) {
        let Some(old) = p.downloads.seen_boards.get_mut(&(l.key, self.reverse)) else {
            return;
        };
        if *old == self.health {
            return;
        }
        let remove = old[0] != 0;
        *old = self.health;
        let (x, y, z) = self.tile(l);
        if remove {
            p.notify(crate::server::terrain::object_remove_frame([x,y,z],i16::from(self.slot)));
        }
        if self.health[0] != 0 {
            let mut b = crate::server::network_frame::PacketKind::AddItemToMap.start_packet();
            b.extend(self.object(l));
            b.extend(crate::server::terrain::object_placement([x,y,z],self.slot.into(),true,false));
            p.notify(b);
        }
    }
}
impl Doors {
    pub(in crate::server) fn plank_health(&self, key: i32) -> Option<u16> {
        let faces = &self.openings[*self.by_key.get(&key)?].boards;
        faces
            .iter()
            .any(Option::is_some)
            .then(|| faces.iter().flatten().flat_map(|b| b.health).sum())
    }
    pub(in crate::server) fn bound_face(&self, key: i32, face: i32) -> bool {
        self.by_key.get(&key).is_some_and(|&i| {
            self.openings[i]
                .boards
                .get(face as usize)
                .is_some_and(Option::is_some)
        })
    }
    // A curtain retains its durable identity when a board is inserted in
    // front of it. Its wire index, unlike the control key, then moves by one.
    pub(in crate::server) fn curtain_board(
        &self,
        (tile, slot): curtains::Site,
    ) -> Option<(i32, bool)> {
        let &(index, reverse) = self.board_sites.get(&tile)?;
        let d = &self.openings[index];
        (d.boards[usize::from(reverse)]?.slot <= slot).then_some((d.layout.key, reverse))
    }
    pub(in crate::server) fn publish_cover(
        &self,
        map: &mut Map,
        (key, reverse): (i32, bool),
        cover: terrain::CoverEdit,
    ) {
        let d = &self.openings[self.by_key[&key]];
        d.boards[usize::from(reverse)]
            .unwrap()
            .publish(map, d.layout, Some(cover));
    }
    // A reverse landing can fall in a different download than its opening.
    // Clear departed boards before curtain reconciliation and add them after.
    pub(in crate::server) fn reconcile_boards(&self, p: &mut Peer, add: bool) {
        let mut stale = Vec::new();
        for (&(key, reverse), &seen) in &p.downloads.seen_boards {
            let Some(&index) = self.by_key.get(&key) else {
                continue;
            };
            let b = self.openings[index].boards[usize::from(reverse)].unwrap();
            if b.health != seen && (b.health[0] != 0) == add {
                stale.push((index, reverse));
            }
        }
        stale.sort_unstable();
        for (i, reverse) in stale {
            let d = &self.openings[i];
            d.boards[usize::from(reverse)].unwrap().notify(d.layout, p);
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(in crate::server) enum Work {
    Build,
    Legacy,
    Remove,
}
#[derive(Clone, Copy, PartialEq)]
pub(in crate::server) struct Plan {
    index: usize,
    face: usize,
    opening_revision: i64,
    stack_revision: i64,
    supplies: Supplies,
    next: Stack,
    remove: bool,
}
impl WorldHost<'_> {
    pub(in crate::server) fn board_plan(
        &self,
        p: &Peer,
        site: curtains::Site,
        work: Work,
    ) -> Option<Plan> {
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let owner = p.active()?.owner;
        let (index, reverse) = if work == Work::Build {
            // Build cursor encodes W,N,E,S as 1..4 at the *landing*, not
            // the opening. The sprite/recipe decoder verified the rotation.
            let (tile, dir) = site;
            let north = matches!(dir, 2 | 4);
            let reverse = dir > 2;
            let index = *self.doors.build_sites.get(&(tile, north, reverse))?;
            (index, reverse)
        } else {
            let index = *self.doors.by_site.get(&site)?;
            (
                index,
                self.app
                    .can_access(&admission, owner, self.doors.openings[index].layout.other()),
            )
        };
        let d = &self.doors.openings[index];
        let l = d.layout;
        let face = usize::from(reverse);
        let b = d.boards[face]?;
        let tile = b.tile(l);
        let control = Control(10, l.key, reverse.into());
        if d.state.open()
            || p.downloads.seen_doors.get(&l.key) != Some(&d.latch())
            || p.downloads.seen_boards.get(&(l.key, reverse)) != Some(&b.health)
            || !self.app.can_access(&admission, owner, tile)
            || !p.downloads.received_chunk(l.chunk())
            || !p.downloads.received_chunk((tile.0 / 8, tile.1 / 8))
        {
            return None;
        }
        let mut next = b.health;
        let remove = work == Work::Remove;
        let n = next.iter().take_while(|&&v| v != 0).count();
        let condition = if remove {
            Some(std::mem::take(&mut next[n.checked_sub(1)?]))
        } else {
            None
        };
        let supplies = self.supplies(p, condition, work == Work::Legacy)?;
        if !remove {
            *next.get_mut(n)? = supplies.plank.2 as u16 * 100;
        }
        Some(Plan {
            index,
            face,
            opening_revision: d.state.revision,
            stack_revision: self.controls.revision(control),
            supplies,
            next,
            remove,
        })
    }
}
impl Host<'_> {
    fn publish_stack(&mut self, index: usize, face: usize, next: Stack) {
        let w = &mut self.world;
        let d = &mut w.doors.openings[index];
        let l = d.layout;
        let b = d.boards[face].as_mut().unwrap();
        b.health = next;
        b.publish(&mut w.map, l, w.curtains.cover((l.key, b.reverse)));
        let b = *b;
        let blocked = d.boards.iter().flatten().any(|s| s.health[0] != 0)
            || w.controls.get(Control(3, l.key, 0)) == Some(1);
        w.app.obstruct_opening(l.tile(), l.other(), blocked);
        for p in &mut self.live {
            if p.climb.is_some_and(|c| c.uses(l.key)) {
                p.climb = None;
            }
            if p.active().is_some() {
                b.notify(l, p);
            }
        }
    }
    pub(in crate::server) fn finish_boards(&mut self, i: usize, plan: Plan) -> io::Result<()> {
        let id = self.live[i].active().unwrap();
        let owner = id.owner.0 as i32;
        let w = &mut self.world;
        let l = w.doors.openings[plan.index].layout;
        let s = plan.supplies;
        let mut changes = vec![
            (Control(10, l.key, plan.face as i32), encode(plan.next)),
            (s.plank, if plan.remove { i64::from(owner) } else { 0 }),
        ];
        changes.extend(s.nails.into_iter().flatten().map(|k| (k, 0)));
        if !plan.remove {
            let tile = if plan.face == 0 { l.tile() } else { l.other() };
            changes.extend(w.built_zone(tile));
        }
        let released = w.release_supplies(id.owner, &mut changes);
        w.controls.set_many(w.app.store(), &changes)?;
        if plan.remove {
            w.storage.register_plank(s.plank.1, s.plank.2);
        }
        if released {
            w.publish_hands(id, &mut self.live);
        }
        if !plan.remove {
            w.sync_issued(&mut self.live[i]);
        }
        self.publish_stack(plan.index, plan.face, plan.next);
        if plan.remove {
            self.world.sync_issued(&mut self.live[i]);
        }
        Ok(())
    }
    pub(in crate::server) fn boards(&mut self, action: &str, args: &[&str]) -> io::Result<bool> {
        let (x, y, z, slot, n) = match args {
            [x, y, s, n] => (*x, *y, "0", *s, *n),
            [x, y, z, s, n] => (*x, *y, *z, *s, *n),
            _ => return Ok(false),
        };
        let (Ok(x), Ok(y), Ok(z), Ok(slot), Ok(n)) = (
            x.parse(),
            y.parse(),
            z.parse(),
            slot.parse(),
            n.parse::<u16>(),
        ) else {
            return Ok(false);
        };
        let w = &mut self.world;
        let Some(&i) = w.doors.by_site.get(&((x, y, z), slot)) else {
            return Ok(false);
        };
        let d = &w.doors.openings[i];
        let Some(b) = d.boards[0] else {
            return Ok(false);
        };
        let next = match action {
            "barricade" if n <= 4 && !d.state.open() => simple(n * 1000),
            "damage-barricade" if n > 0 && b.health[0] != 0 => {
                let mut next = b.health;
                let last = next.iter_mut().rfind(|v| **v != 0).unwrap();
                *last = last.saturating_sub(n);
                next
            }
            _ => return Ok(false),
        };
        if next != b.health {
            let mut edits = vec![(Control(10, d.layout.key, 0), encode(next))];
            if action == "barricade" && n != 0 {
                edits.extend(w.built_zone(d.layout.tile()));
            }
            w.controls.set_many(w.app.store(), &edits)?;
            self.publish_stack(i, 0, next);
        }
        Ok(true)
    }
}
