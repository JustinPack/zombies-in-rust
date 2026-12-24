//! Packet 136 carries heat and the frozen flag, without absolute age or
//! freezing progress. Keep a per-connection record of visible changes only.
//! Full item publication, movement and ownership are authoritative elsewhere.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Thermal {
    frozen: bool,
    stage: u8,
    heat: u8,
    cooking: u32,
}
impl Thermal {
    fn of(f: Food) -> Self {
        Self {
            frozen: f.frozen,
            stage: f.stage(),
            cooking: f.cooking_time.to_bits(),
            // Coalesce intermediate heat changes while retaining arrival
            // at cold and ambient temperature as separate observations.
            heat: if f.heat <= 0.2 {
                0
            } else if f.heat < 1. {
                1
            } else if f.heat == 1. {
                2
            } else {
                3 + (f.heat * 10.) as u8
            },
        }
    }
}

#[derive(Clone, Copy)]
struct Seen {
    epoch: u64,
    address: Address<'static>,
    binding: [i64; 6],
    sent: Thermal,
}
// The stored offsets only schedule work. Each pass binds the current page
// and verifies physical membership again, including when resuming a bag.
#[derive(Default)]
struct Cursor {
    site: usize,
    root: usize,
    child: usize,
}
impl Cursor {
    fn advance(&mut self) {
        self.site += 1;
        self.root = 0;
        self.child = 0;
    }
}

#[derive(Default)]
pub(in crate::server) struct FoodSync {
    furniture: Cursor,
    ground: Cursor,
    cargo: Cursor,
    personal: usize,
    complete: u8,
    epoch: u64,
    notices: BTreeMap<i32, Seen>,
}
impl FoodSync {
    // Full wire images carry saved heat. A completed refresh supersedes
    // previously delivered projections even when no item control changed.
    pub(in crate::server) fn replace_chunk(&mut self, coord: (i32, i32)) {
        self.notices.retain(|_, seen| match seen.address {
            Address::Floor((x, y, _), _)
            | Address::GroundItem((x, y, _), _)
            | Address::Corpse((x, y, _), _)
            | Address::Furniture((x, y, _), _, _) => (x / 8, y / 8) != coord,
            _ => true,
        });
    }
    pub(in crate::server) fn replace_vehicle(&mut self, vehicle: i16) {
        self.notices.retain(|_, seen| match seen.address {
            Address::Vehicle(_, car, _) | Address::VehicleBag(_, car, _, _) => car != vehicle,
            _ => true,
        });
    }

    fn observe(
        &mut self,
        w: &WorldHost<'_>,
        root: &Stored,
        item: &Stored,
        address: Address<'static>,
        key: Option<u16>,
    ) -> Option<Vec<u8>> {
        let Control(23, id, kind) = item.control else {
            return None;
        };
        if kind < food::FOOD || item.bag.is_some() {
            return None;
        }
        let state = w.pack.items.describe(&item.group[8..])?;
        let saved = state.food.filter(|f| f.thermal)?;
        let (projected, _) = w.storage.observed_food(w, key, saved);
        if !projected.valid() || w.storage.expired(projected) {
            return None;
        }
        let binding = [
            i64::from(root.control.1),
            w.controls.revision(root.control),
            w.controls.revision(bags::marker(root.control.1)),
            w.controls.revision(item.control),
            w.controls.revision(Control(28, id, 0)),
            w.controls.revision(Control(62, id, 0)),
        ];
        let sent = Thermal::of(projected);
        if self
            .notices
            .get(&id)
            .is_some_and(|s| s.binding != binding || s.address != address)
        {
            self.notices.remove(&id);
        }
        let prior = self
            .notices
            .get(&id)
            .map_or_else(|| Thermal::of(saved), |s| s.sent);
        if sent == prior {
            if let Some(record) = self.notices.get_mut(&id) {
                record.epoch = self.epoch;
            }
            return None;
        }
        if self.notices.len() >= 4096 && !self.notices.contains_key(&id) {
            return None;
        }
        self.notices.insert(
            id,
            Seen {
                epoch: self.epoch,
                address,
                binding,
                sent,
            },
        );
        Some(portions::food_stats_at(address, id, &state, projected))
    }

    fn carried(&mut self, w: &WorldHost<'_>, p: &mut Peer, who: Identity, stop: usize) {
        let n = p.known_keys.len();
        if n == 0 {
            self.complete |= 1;
        }
        for _ in 0..n.min(32) {
            self.personal %= n;
            let id = p.known_keys[self.personal];
            self.personal += 1;
            if self.personal >= n {
                self.complete |= 1;
            }
            let Some(root) = w.storage.materials.get(&id) else {
                continue;
            };
            if w.controls.get(root.control) != Some(who.owner.0 as i64) {
                continue;
            }
            let mut pending = vec![(root, Address::Player(who.online()))];
            while let Some((item, address)) = pending.pop() {
                if let Some(bag) = &item.bag {
                    for child in bag.contents() {
                        if w.storage.parents.get(&child) == Some(&item.control.1)
                            && let Some(record) = w.storage.materials.get(&child)
                        {
                            pending.push((record, Address::Bag(who.online(), item.control.1)));
                        }
                    }
                } else if let Some(frame) = self.observe(w, root, item, address, None) {
                    p.notify(frame);
                    if p.out.len() >= stop {
                        return;
                    }
                }
            }
        }
    }

    fn world_members<'a>(
        &mut self,
        w: &WorldHost<'_>,
        p: &mut Peer,
        cursor: &mut Cursor,
        remaining: &mut usize,
        stop: usize,
        key: Option<u16>,
        address: Address<'static>,
        roots: impl Iterator<Item = &'a Stored>,
    ) -> bool {
        for root in roots.skip(cursor.root) {
            if *remaining == 0 || p.out.len() >= stop {
                return false;
            }
            *remaining -= 1;
            let id = root.control.1;
            let direct_bag = match address {
                Address::Floor(pos, _) => Some(Address::GroundItem(pos, id)),
                Address::Vehicle(..) => key.and_then(|key| w.storage.vehicle_bag(key, id)),
                _ => None,
            };
            // ContainerID has no inner bag form for furniture or bodies.
            // Floor and vehicle bags can address one level of children.
            if let (Some(bag), Some(parent)) = (&root.bag, direct_bag) {
                for child in bag.contents().skip(cursor.child) {
                    if *remaining == 0 || p.out.len() >= stop {
                        return false;
                    }
                    cursor.child += 1;
                    *remaining -= 1;
                    if w.storage.parents.get(&child) == Some(&id)
                        && let Some(item) = w.storage.materials.get(&child)
                        && let Some(frame) = self.observe(w, root, item, parent, key)
                    {
                        p.notify(frame);
                    }
                }
            } else if let Some(frame) = self.observe(w, root, root, address, key) {
                p.notify(frame);
            }
            cursor.root += 1;
            cursor.child = 0;
        }
        true
    }

    fn floors(&mut self, w: &WorldHost<'_>, p: &mut Peer, stop: usize) {
        let mut cursor = std::mem::take(&mut self.ground);
        let tiles: Vec<_> = p
            .downloads
            .seen_ground
            .keys()
            .copied()
            .skip(cursor.site)
            .take(16)
            .collect();
        let mut remaining = 128;
        for tile @ (x, y, z) in tiles {
            if let Some(roots) = w.storage.ground.delivered_roots(w, p, tile)
                && !self.world_members(
                    w,
                    p,
                    &mut cursor,
                    &mut remaining,
                    stop,
                    None,
                    Address::Floor((x, y, z as i8), &[]),
                    roots,
                )
            {
                break;
            }
            cursor.advance();
        }
        if cursor.site >= p.downloads.seen_ground.len() {
            self.complete |= 2;
        } else {
            self.ground = cursor;
        }
    }

    fn sites(
        &mut self,
        w: &WorldHost<'_>,
        p: &mut Peer,
        seat: Option<(i16, usize)>,
        vehicles: bool,
        stop: usize,
    ) {
        let mut cursor = if vehicles {
            std::mem::take(&mut self.cargo)
        } else {
            std::mem::take(&mut self.furniture)
        };
        // Collect one extra key so the end of a scan is known without a
        // second traversal or a walk of the global parked vehicle catalog.
        let keys: Vec<_> = if vehicles {
            p.cars
                .iter()
                .flat_map(|&id| {
                    w.storage
                        .compartments
                        .range((id, 0)..=(id, u8::MAX))
                        .map(|(_, &key)| key)
                })
                .skip(cursor.site)
                .take(33)
                .collect()
        } else {
            p.downloads
                .seen_storage
                .keys()
                .copied()
                .skip(cursor.site)
                .take(33)
                .collect()
        };
        let end = cursor.site + keys.len();
        let mut remaining = 128;
        for key in keys.into_iter().take(32) {
            if let Some(site) = w.storage.site(key) {
                let coord = (site.tile.0 / 8, site.tile.1 / 8);
                let ready = match &site.vehicle {
                    Some(part) => vehicles && part.access(site.tile, p, w, seat),
                    None => {
                        !vehicles
                            && seat.is_none()
                            && w.storage.food_site(site)
                            && site.access(key, p, w)
                    }
                };
                if ready && p.downloads.received_chunk(coord) && !p.downloads.refreshing(coord) {
                    let roots = site.items.iter().filter_map(|(id, item)| {
                        let root = w.storage.materials.get(id)?;
                        (!w.storage.parents.contains_key(id) && root.group == item.group)
                            .then_some(root)
                    });
                    if !self.world_members(
                        w,
                        p,
                        &mut cursor,
                        &mut remaining,
                        stop,
                        Some(key),
                        w.storage.address(key),
                        roots,
                    ) {
                        break;
                    }
                }
            }
            cursor.advance();
        }
        if cursor.site >= end {
            self.complete |= if vehicles { 4 } else { 8 };
        } else if vehicles {
            self.cargo = cursor;
        } else {
            self.furniture = cursor;
        }
    }

    fn tick(&mut self, w: &WorldHost<'_>, p: &mut Peer, who: Identity, seat: Option<(i16, usize)>) {
        // A published view can precede its wire image in the ordered queue.
        // Don't mark any world observation delivered during that interval.
        let pending = p
            .out
            .iter()
            .any(|frame| matches!(frame.as_slice(), [134, 0, 125..=127 | 129 | 132, ..]));
        let stop = p.out.len() + 8;
        if !pending {
            self.floors(w, p, stop - 6);
            self.sites(w, p, seat, true, stop - 4);
        }
        self.carried(w, p, who, if pending { stop } else { stop - 2 });
        if !pending {
            self.sites(w, p, seat, false, stop);
        }
        if self.complete == 15 {
            self.complete = 0;
            self.epoch = self.epoch.wrapping_add(1);
            self.notices
                .retain(|_, seen| self.epoch.wrapping_sub(seen.epoch) <= 2);
        }
    }
}

impl Host<'_> {
    pub(super) fn publish_food_changes(&mut self) {
        let w = &self.world;
        if w.inventory.is_some() || w.pack.items.cooling.is_none() {
            return;
        }
        for p in &mut self.live {
            let Some(who) = p.active() else { continue };
            if p.overflow || p.out.len() > 48 || p.transactions.busy() || !meals::delivered(p) {
                continue;
            }
            let mut state = std::mem::take(&mut p.food_sync);
            let seat = self.fleet.occupied(p.link);
            state.tick(w, p, who, seat);
            p.food_sync = state;
        }
    }
}
