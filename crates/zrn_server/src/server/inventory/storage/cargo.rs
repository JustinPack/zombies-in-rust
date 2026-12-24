//! Parked vehicle inventories are independent of the terrain stream.
//! Part indices order the variable-length replacements within a shared,
//! immutable vehicle image. Space is reserved across the whole vehicle.
use super::*;
use crate::server::fleet::{Cargo, Fleet, door_marker};

pub(super) struct Compartment {
    pub(super) id: i16,
    pub(super) previous: Arc<terrain::StorageView>,
    center: [f32; 2],
    initial_looted: bool,
    body_len: usize,
    glove_box: bool,
    // Passenger index, outside interaction point and incoming switch mask.
    seat: Option<(usize, [f32; 2], u16)>,
    outside: bool,
    enterable: bool,
    latch: Option<u8>,
    payload: Option<Vec<u8>>,
}
pub(super) struct Image {
    view: Arc<terrain::StorageView>,
    payload: Option<Vec<u8>>,
}
impl Compartment {
    pub(super) fn seat_index(&self) -> Option<usize> {
        self.seat.map(|s| s.0)
    }
    pub(super) fn access(
        &self,
        tile: Tile,
        p: &Peer,
        w: &WorldHost<'_>,
        seat: Option<(i16, usize)>,
    ) -> bool {
        w.permits_loot(p,tile) && self.reachable(tile, p, w, seat, false)
    }
    fn reachable(
        &self,
        tile: Tile,
        p: &Peer,
        w: &WorldHost<'_>,
        seat: Option<(i16, usize)>,
        entering: bool,
    ) -> bool {
        let Phase::Active { admission, .. } = p.phase else {
            return false;
        };
        let Some((who, pos, _)) = w.viewer(p) else {
            return false;
        };
        let here = pos.tile();
        let [x, y, z] = pos.center();
        if z != 0.
            || !p.parked_ready(self.id)
            || (x - self.center[0]).hypot(y - self.center[1]) > 5.
            || !w.app.can_access(&admission, who.owner, here)
            || !p.downloads.ground_visible((here.0 / 8, here.1 / 8))
        {
            return false;
        }
        // The passenger lease is authoritative even while the user's
        // last on-foot position is still the outside entry point.
        if let Some((vehicle, index)) = seat {
            return vehicle == self.id
                && (index < 2 && self.glove_box
                    || self
                        .seat
                        .is_some_and(|(_, _, from)| from & (1 << index) != 0));
        }
        let accessible = if entering {
            self.enterable
        } else {
            self.latch
                .and_then(|part| w.controls.get(door_marker(self.id, part)))
                .map_or(self.outside, |value| value != 0)
        };
        if !accessible
            || self
                .seat
                .is_some_and(|(_, [a, b], _)| (x - a).hypot(y - b) > 1.5)
        {
            return false;
        }
        // Check all intervening edges on the direct approach, including
        // both sides of a diagonal. A parked car never grants wall access.
        let (dx, dy) = (tile.0 - here.0, tile.1 - here.1);
        let steps = dx.abs().max(dy.abs()).max(1);
        let mut a = here;
        for n in 1..=steps {
            let project = |d: i32| (d * n + d.signum() * (steps / 2)) / steps;
            let b = (here.0 + project(dx), here.1 + project(dy), 0);
            if !floor::reachable(w, p, a, b) {
                return false;
            }
            a = b;
        }
        true
    }
}
impl BoxSite {
    pub(super) fn cargo_image(
        &self,
        items: &BTreeMap<i32, Stored>,
        looted: bool,
        touched: bool,
    ) -> Option<Image> {
        let part = self.vehicle.as_ref()?;
        let payload = if touched {
            let mut buf = vec![1];
            groups::encode(&mut buf, items.values().map(|m| m.group.as_slice()));
            buf.push(u8::from(looted || part.initial_looted));
            if buf.len() > 40_000 {
                return None;
            }
            Some(buf)
        } else {
            None
        };
        Some(Image {
            view: self.snapshot(items, true, None),
            payload,
        })
    }
    pub(super) fn install_cargo(&mut self, image: Image) {
        let part = self
            .vehicle
            .as_mut()
            .expect("validated vehicle compartment");
        part.previous = std::mem::replace(&mut self.view, image.view);
        part.payload = image.payload;
    }
}
fn compartment(
    car: &Cargo<'_>,
    defs: &Definitions,
    ids: &mut BTreeSet<i32>,
) -> Option<(BoxSite, BTreeMap<i32, Stored>)> {
    let slot = car.slot;
    let mut nested = BTreeMap::new();
    let mut site = BoxSite {
        tile: car.tile,
        slot: slot.index,
        compartment: 0,
        range: slot.start..slot.end,
        original_groups: 0,
        sources: Vec::new(),
        capacity: slot.capacity,
        clothing_rack: false,
        faces: Vec::new(),
        items: BTreeMap::new(),
        looted: false,
        distribution: None,
        rolled: false,
        view: Arc::default(),
        zone: None,
        sprite_id: None,
        overlay: None,
        corpse: None,
        vehicle: Some(Compartment {
            id: car.id,
            center: car.center,
            initial_looted: car.body[slot.end - 1] != 0,
            body_len: car.body.len(),
            glove_box: slot.glove_box,
            seat: car.seat_access(),
            enterable: slot.enterable,
            outside: slot.outside,
            latch: slot.door.map(|door| door.part),
            previous: Arc::default(),
            payload: None,
        }),
    };
    if site.populated() {
        site.import(
            &car.body[slot.start..slot.end],
            defs,
            None,
            ids,
            &mut nested,
        )?;
    }
    (site.writable() && (site.fits(0) || site.single_seat_load(&site.items)))
        .then_some((site, nested))
}
impl Storage {
    pub(in crate::server) fn vehicle_delta(frame: &[u8]) -> Option<i16> {
        let [134, 0, 125 | 126 | 127 | 136, rest @ ..] = frame else {
            return None;
        };
        let mut body = rest;
        match Address::read(&mut body)? {
            Address::Vehicle(_, car, _) | Address::VehicleBag(_, car, _, _) => Some(car),
            _ => None,
        }
    }
    // A changed catalog must not silently rebind a durable part location.
    // Hash each vehicle once, even when both compartments are usable.
    pub(in crate::server) fn cargo_identity(pack: &Prepared, base: [u8; 32]) -> [u8; 32] {
        if !pack.items.enabled() || pack.assets.settings.fleet.is_none() {
            return base;
        }
        let Ok(fleet) = Fleet::open(pack) else {
            return base;
        };
        let mut context = ring::digest::Context::new(&ring::digest::SHA256);
        context.update(b"parked cargo v251");
        context.update(&base);
        let mut last = None;
        for car in fleet.cargo() {
            if compartment(&car, &pack.items, &mut BTreeSet::new()).is_none() {
                continue;
            }
            if last != Some(car.id) {
                last = Some(car.id);
                context.update(&car.id.to_be_bytes());
                context.update(&(car.body.len() as u32).to_be_bytes());
                context.update(car.body);
            }
            if car.slot.glove_box || car.slot.seat == Some(0) {
                car.bind_cabin(&mut context);
            }
        }
        if last.is_none() {
            return base;
        }
        context.finish().as_ref().try_into().expect("SHA-256")
    }
    pub(super) fn import_cargo(&mut self, pack: &Prepared, budget: &mut usize) -> io::Result<()> {
        let fleet = Fleet::open(pack)?;
        for car in fleet.cargo() {
            let mut ids = BTreeSet::new();
            let Some((site, nested)) = compartment(&car, &pack.items, &mut ids) else {
                // A mapped seat cannot retain its passenger lease while its
                // cargo is opaque or its occupancy cannot be reconstructed.
                if car.slot.seat.is_some() || car.trailer() {
                    return Err(invalid());
                }
                continue;
            };
            if self.sites.len() > usize::from(u16::MAX - FIRST) {
                return Err(invalid());
            }
            self.source_ids.extend(ids);
            for (id, item) in nested {
                *budget = budget
                    .checked_sub(item.group.len() + 384)
                    .ok_or_else(invalid)?;
                if self.materials.insert(id, item).is_some() {
                    return Err(invalid());
                }
            }
            for item in site.items.values() {
                *budget = budget
                    .checked_sub(2 * item.group.len() + 256)
                    .ok_or_else(invalid)?;
            }
            self.sites.push(site);
        }
        Ok(())
    }
    pub(in crate::server) fn cabin_contents<'a>(
        &self, world: &'a WorldHost<'_>, vehicle: i16, part: u8,
        seated: &[(&Peer, usize)],
    ) -> Option<(u16, bool, InventoryView<'a>)> {
        let key = *self.compartments.get(&(vehicle, part))?;
        let site = self.site(key).filter(|site| site.writable())?;
        let compartment = site.vehicle.as_ref()?;
        if !seated.iter().any(|&(peer, seat)| {
            compartment.access(site.tile, peer, world, Some((vehicle, seat)))
        }) {
            return None;
        }
        let mut items = Vec::new();
        for item in site.items.values() {
            self.snapshot_item(&world.pack.items, item.group.get(8..)?, None, &mut items)?;
        }
        let load = site.items.values().map(Stored::weight).sum::<u64>() as f32 / 1000.;
        Some((key, site.looted || compartment.initial_looted, InventoryView {
            items, hands: [None; 2], worn: 0, worn_bags: Default::default(),
            capacity: u32::from(site.capacity), load, contents: load,
        }))
    }
    pub(in crate::server) fn can_enter_seat(
        &self,
        car: i16,
        part: u8,
        peers: &[Peer],
        entrant: Option<(&WorldHost<'_>, &Peer)>,
    ) -> bool {
        let Some(&key) = self.compartments.get(&(car, part)) else {
            return false;
        };
        let Some(site) = self.site(key) else {
            return false;
        };
        // Defer a change of occupied capacity until all already quoted
        // content edits for this precise part have settled.
        site.vehicle.as_ref().is_some_and(|v| {
            v.seat_index().is_some()
                && entrant.is_none_or(|(w, p)| v.reachable(site.tile, p, w, None, true))
        }) && site.items.values().map(Stored::weight).sum::<u64>() * 4
            <= u64::from(site.capacity) * 1000
            && !peers.iter().any(|p| p.transactions.touches_site(key))
    }
    pub(in crate::server) fn door_bound(&self, id: i16, part: u8) -> bool {
        self.compartments
            .range((id, 0)..=(id, u8::MAX))
            .any(|(_, &key)| {
                self.site(key)
                    .and_then(|s| s.vehicle.as_ref())
                    .and_then(|v| v.latch)
                    == Some(part)
            })
    }
    pub(in crate::server) fn can_move_door(
        &self,
        w: &WorldHost<'_>,
        peers: &[Peer],
        p: &Peer,
        seat: Option<(i16, usize)>,
        id: i16,
        part: u8,
    ) -> bool {
        if p.transactions.busy() {
            return false;
        }
        let mut reachable = false;
        for (_, &key) in self.compartments.range((id, 0)..=(id, u8::MAX)) {
            let Some(site) = self.site(key) else {
                return false;
            };
            let Some(cargo) = &site.vehicle else {
                return false;
            };
            if cargo.latch != Some(part) {
                continue;
            }
            // A shared door can serve multiple seats. A pending transfer
            // through any of them keeps its before-image until completion.
            if peers
                .iter()
                .any(|other| other.transactions.touches_site(key))
            {
                return false;
            }
            let coord = (site.tile.0.div_euclid(8), site.tile.1.div_euclid(8));
            reachable |= p.downloads.ground_visible(coord)
                && !p.downloads.refreshing(coord)
                && seat.is_none_or(|(car, index)| car == id && cargo.seat_index() == Some(index))
                && cargo.reachable(site.tile, p, w, seat, true);
        }
        reachable
    }
    pub(in crate::server::inventory) fn lookup_vehicle(
        &self,
        pos: (i32, i32, i8),
        id: i16,
        slot: i16,
    ) -> Option<u16> {
        let key = *self.compartments.get(&(id, u8::try_from(slot).ok()?))?;
        (self.address(key) == Address::Vehicle(pos, id, slot)).then_some(key)
    }
    pub(in crate::server::inventory) fn vehicle_bag(
        &self,
        key: u16,
        root: i32,
    ) -> Option<Address<'static>> {
        let Address::Vehicle(pos, id, slot) = self.address(key) else {
            return None;
        };
        Some(Address::VehicleBag(pos, id, slot, root))
    }
    pub(super) fn cargo_fits(
        &self,
        changed: &BTreeMap<u16, Image>,
        held: &transfer::Reservations,
    ) -> Option<()> {
        // Recovery visits the complete fleet. A live change only needs
        // sibling ranges and reservations on its affected vehicles.
        let mut cars = BTreeSet::new();
        if changed.is_empty() {
            cars.extend(self.compartments.keys().map(|&(id, _)| id));
        } else {
            for &key in changed.keys() {
                cars.insert(self.site(key)?.vehicle.as_ref()?.id);
            }
        }
        for id in cars {
            let mut total = None;
            for (_, &key) in self.compartments.range((id, 0)..=(id, u8::MAX)) {
                let site = self.site(key)?;
                let part = site.vehicle.as_ref()?;
                let size = total.get_or_insert(part.body_len);
                let replacement = changed
                    .get(&key)
                    .map_or(&part.payload, |image| &image.payload);
                if let Some(data) = replacement {
                    *size = size
                        .checked_sub(site.range.len())?
                        .checked_add(data.len())?;
                }
                if let Some(reservation) = held.get(&key) {
                    *size = size.checked_add(reservation.bytes)?;
                }
            }
            if total? > 40_000 {
                return None;
            }
        }
        Some(())
    }
    pub(in crate::server) fn write_vehicle_body(
        &self, id:i16, body:&[u8], mut battery:Option<(usize,usize,&[u8])>, out:&mut Vec<u8>,
    ) {
        let mut prior = 0;
        for (_, &key) in self.compartments.range((id, 0)..=(id, u8::MAX)) {
            let site = self.site(key).expect("bound vehicle compartment");
            let Some(data) = site.vehicle.as_ref().and_then(|p| p.payload.as_ref()) else {
                continue;
            };
            // Keep all offsets in the enrolled image. A replacement
            // battery can gain or lose a uses or custom weight field.
            if let Some((at,end,bytes))=battery && end<=site.range.start {
                out.extend(&body[prior..at]);
                out.extend(bytes);
                prior=end;
                battery=None;
            }
            out.extend(&body[prior..site.range.start]);
            out.extend(data);
            prior = site.range.end;
        }
        if let Some((at,end,bytes))=battery {
            out.extend(&body[prior..at]);
            out.extend(bytes);
            prior=end;
        }
        out.extend(&body[prior..]);
    }
}
