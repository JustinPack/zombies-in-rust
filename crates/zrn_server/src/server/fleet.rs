//! Authenticated v251 parked vehicles. Keep static vehicle saves distinct
//! from the live passenger lease and network interpolation envelope.
use super::*;
use std::collections::BTreeMap;
mod lighting;
mod cargo_doors;
pub(super) use cargo_doors::{DoorActions, door_marker};
mod requests;
pub(super) use requests::Requests;
impl Peer {
    // A car enters the subscription set when its full image is composed.
    // Do not authorize interaction with a door, seat or cargo member while
    // an earlier structural image is still waiting for the ordered lane.
    pub(super) fn parked_ready(&self, id: i16) -> bool {
        self.cars.contains(&id)
            && !self.refresh_cars.contains(&id)
            && !self.retiring_cars.contains(&id)
            && !self.out.iter().any(|f| match f.as_slice() {
                [134, 0, 69 | 76, a, b, ..] => i16::from_be_bytes([*a, *b]) == id,
                [134, 0, 70, a, b, ..] => {
                    // The flags follow the vehicle ID and three coordinates.
                    // Periodic passenger-only updates do not change storage.
                    i16::from_be_bytes([*a, *b]) == id
                        && f.get(17).is_some_and(|flags| flags & 3 != 0)
                }
                [134, 0, 125..=127, ..] => inventory::Storage::vehicle_delta(f) == Some(id),
                _ => false,
            })
    }
}
struct Passenger {
    link: Connection,
    online: i16,
    position: &'static [u8],
}
#[derive(Clone, Copy)]
struct SeatBinding {
    part: u8,
    door: u8,
    switches: u16,
    // None identifies a V2 binding. A V3 seat without an admitted
    // openable glass part stores Some(255) in the catalog.
    window: Option<u8>,
}
struct Seat {
    outside: [f32; 2],
    binding: Option<SeatBinding>,
    passenger: Option<Passenger>,
}
struct Car {
    id: i16,
    at: Position,
    xyz: [f32; 3],
    rotation: [f32; 4],
    wheels: u8,
    script: String,
    skin: i32,
    directory: Option<terrain::CabinDirectory>,
    lighting_binding: [i64;2],
    battery_overlay: Option<lighting::Charge>,
    signals_touched:bool,
    signal_correction:bool,
    body: Vec<u8>,
    cargo: Vec<terrain::CargoSlot>,
    seats: Vec<Seat>,
}
pub(super) struct Cargo<'a> {
    pub id: i16,
    pub tile: (i32, i32, i32),
    pub center: [f32; 2],
    pub body: &'a [u8],
    pub slot: terrain::CargoSlot,
    seats: &'a [Seat],
}
impl Cargo<'_> {
    pub(super) fn trailer(&self) -> bool {
        self.seats.is_empty()
    }
    pub(super) fn seat_access(&self) -> Option<(usize, [f32; 2], u16)> {
        let target = usize::from(self.slot.seat?);
        let at = self.seats.get(target)?;
        let mut from = 1u16 << target;
        for (index, seat) in self.seats.iter().enumerate() {
            if seat.binding?.switches & (1 << target) != 0 {
                from |= 1 << index;
            }
        }
        Some((target, at.outside, from))
    }
    pub(super) fn bind_cabin(&self, context: &mut ring::digest::Context) {
        if self.seats.first().is_some_and(|s| s.binding.is_some_and(|b| b.window.is_some())) {
            context.update(b"mapped cabin access v3");
        } else if self.seats.first().is_some_and(|s| s.binding.is_some()) {
            context.update(b"mapped cabin access v2");
        } else {
            context.update(b"front cabin access");
        }
        context.update(&[self.seats.len() as u8]);
        for seat in self.seats {
            for value in seat.outside {
                context.update(&value.to_be_bytes());
            }
            if let Some(binding) = seat.binding {
                context.update(&[binding.part, binding.door]);
                context.update(&binding.switches.to_be_bytes());
                if let Some(window) = binding.window {
                    context.update(&[window]);
                }
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Fleet(BTreeMap<i16, Car>);
fn short(b: &mut &[u8]) -> Option<i16> {
    let (n, tail) = b.split_at_checked(2)?;
    *b = tail;
    Some(i16::from_be_bytes(n.try_into().ok()?))
}
fn number(b: &mut &[u8]) -> Option<f32> {
    let n = f32::from_bits(stock::int(b)?);
    n.is_finite().then_some(n)
}
fn read_car(b: &mut &[u8], mapped: bool, extended: bool) -> Option<Car> {
    let id = short(b)?;
    let [wheels @ 0..=4, count @ 0..=16, rest @ ..] = *b else {
        return None;
    };
    let (wheels, count) = (*wheels, *count);
    if count == 0 && !extended {
        return None;
    }
    *b = rest;
    let mut seats = Vec::new();
    let mut mounts = Vec::new();
    for index in 0..count {
        let outside = [number(b)?, number(b)?];
        // V2 appends script-derived physical part and door indices and
        // the directed switch-seat mask to each passenger's outside point.
        let binding = if mapped {
            let [part @ 0..=127, door, hi, lo, rest @ ..] = *b else {
                return None;
            };
            let switches = u16::from_be_bytes([*hi, *lo]);
            if *door > 127 && *door != u8::MAX
                || switches & (1 << index) != 0
                || (u32::from(switches) >> count) != 0
                || mounts.iter().any(|&(n, _, _)| n == *part)
            {
                return None;
            }
            *b = rest;
            let window = if extended {
                let (&window, tail) = b.split_first()?;
                if window != u8::MAX
                    && (window > 127
                        || *door == u8::MAX
                        || mounts.iter().any(|&(_, _, w)| w == window))
                {
                    return None;
                }
                *b = tail;
                Some(window)
            } else {
                None
            };
            mounts.push((*part, *door, window.unwrap_or(u8::MAX)));
            Some(SeatBinding { part: *part, door: *door, switches, window })
        } else {
            None
        };
        seats.push(Seat {
            outside,
            binding,
            passenger: None,
        });
    }
    let len = stock::int(b)? as usize;
    if id < 0 || !(128..=40000).contains(&len) {
        return None;
    }
    let (body, rest) = b.split_at_checked(len)?;
    *b = rest;
    let mut data = body.strip_prefix(&[1, 33])?;
    number(&mut data)?;
    number(&mut data)?;
    let x = number(&mut data)?;
    let y = number(&mut data)?;
    if number(&mut data)? != 0.
        || stock::int(&mut data)? > 8
        || !(-32768.0..32768.0).contains(&x)
        || !(-32768.0..32768.0).contains(&y)
    {
        return None;
    }
    data = data.strip_prefix(&[0])?; // stock, no moving-object mod table
    let height = number(&mut data)?;
    let rotation = [
        number(&mut data)?,
        number(&mut data)?,
        number(&mut data)?,
        number(&mut data)?,
    ];
    let norm = rotation.iter().map(|q| q * q).sum::<f32>();
    let script = std::str::from_utf8(stock::text(&mut data, 128)?).ok()?;
    let skin = stock::int(&mut data)? as i32;
    if !(0.99..=1.01).contains(&norm)
        || height.abs() > 4.
        || !script.starts_with("Base.")
        || extended && (count == 0) != matches!(script, "Base.Trailer" | "Base.TrailerCover")
        || data.first() != Some(&0)
        || seats
            .iter()
            .any(|s| (s.outside[0] - x).hypot(s.outside[1] - y) > 8.)
    {
        return None;
    }
    let (cargo, directory) = match terrain::CargoSlot::read(body, body.len() - data.len(), count, &mounts, extended) {
        Some((slots, parts)) => (slots, Some(parts)),
        None if mapped => return None,
        None => (Vec::new(), None),
    };
    Some(Car {
        id,
        at: Position {
            x: x.floor() as i16,
            y: y.floor() as i16,
            z: 0.,
        },
        xyz: [x, y, height],
        rotation,
        wheels,
        script: script.to_owned(),
        skin,
        directory,
        lighting_binding: lighting::binding(body),
        battery_overlay: None,
        signals_touched:false,
        signal_correction:false,
        body: body.to_vec(),
        cargo,
        seats,
    })
}
impl Fleet {
    pub(super) fn cargo(&self) -> impl Iterator<Item = Cargo<'_>> + '_ {
        self.0.values().flat_map(|car| {
            car.cargo.iter().map(move |&slot| Cargo {
                id: car.id,
                tile: car.at.tile(),
                center: [car.xyz[0], car.xyz[1]],
                body: &car.body,
                slot,
                seats: &car.seats,
            })
        })
    }
    pub(super) fn open(pack: &Prepared) -> io::Result<Self> {
        let Some(input) = &pack.assets.settings.fleet else {
            return Ok(Self::default());
        };
        let bad = || io::Error::other("invalid parked vehicle catalog or world binding");
        let (version, body) = input.bytes.split_at_checked(8).ok_or_else(bad)?;
        let (mapped, extended) = match version {
            b"PZV25101" => (false, false),
            b"PZV25102" if pack.items.enabled() => (true, false),
            b"PZV25103" if pack.items.enabled() => (true, true),
            _ => return Err(bad()),
        };
        let mut b = body.strip_prefix(&pack.fingerprint).ok_or_else(bad)?;
        let count = short(&mut b)
            .filter(|n| (1..=256).contains(n))
            .ok_or_else(bad)?;
        let mut cars = BTreeMap::new();
        for _ in 0..count {
            let car = read_car(&mut b, mapped, extended).ok_or_else(bad)?;
            if cars.insert(car.id, car).is_some() {
                return Err(bad());
            }
        }
        if !b.is_empty() {
            return Err(bad());
        }
        Ok(Self(cars))
    }
    // Re-read door/window flags from the current save, and always resolve
    // contents through Storage. The original cargo byte ranges can be stale.
    pub(super) fn occupied_cabins<'a>(
        &self, lua: &mlua::Lua, world: &'a WorldHost<'_>, live: &[Peer],
        mut contents: impl FnMut(inventory::InventoryView<'a>, u16) -> mlua::Result<mlua::Table>,
    ) -> mlua::Result<mlua::Table> {
        let list = lua.create_table()?;
        for car in self.0.values() {
            let seated: Vec<_> = car.seats.iter().enumerate().filter_map(|(index, seat)| {
                let p = seat.passenger.as_ref()?;
                let peer = live.iter().find(|peer| peer.link == p.link)?;
                (world.viewer(peer)?.0.online() == p.online).then_some((peer, index))
            }).collect();
            if seated.is_empty() { continue; }
            let row = lua.create_table()?;
            row.raw_set("id", car.id)?;
            row.raw_set("script", car.script.as_str())?;
            row.raw_set("skin", car.skin)?;
            row.raw_set("x", car.xyz[0])?;
            row.raw_set("y", car.xyz[1])?;
            row.raw_set("z", car.at.z)?;
            row.raw_set("physicsHeight",car.xyz[2])?;
            row.raw_set("pose",lua.create_sequence_from(car.rotation)?)?;
            let passengers = lua.create_table()?;
            for (i, seat) in car.seats.iter().enumerate() {
                let s = lua.create_table()?;
                if seated.iter().any(|&(_, index)| index == i) {
                    s.raw_set("online", seat.passenger.as_ref().map(|p| p.online))?;
                    if let Some(p)=&seat.passenger {s.raw_set("position",lua.create_string(p.position)?)?}
                }
                if let Some(b) = seat.binding {
                    s.raw_set("mount", b.part)?;
                    s.raw_set("door", b.door)?;
                    s.raw_set("switches", b.switches)?;
                    s.raw_set("window", b.window)?;
                }
                passengers.raw_set(i+1, s)?;
            }
            row.raw_set("seats", passengers)?;
            let parts = lua.create_table()?;
            if let Some(dir) = &car.directory {
                let b = &car.body;
                // CargoSlot::read checked each full range before keeping the offsets.
                let word = |off: usize| i32::from_be_bytes([b[off], b[off+1], b[off+2], b[off+3]]);
                let decimal = |off: usize| {
                    let value = f32::from_bits(word(off) as u32);
                    value.is_finite().then_some(value)
                };
                let (h, p, e) = (dir.header, dir.paint, dir.entered);
                row.raw_set("frontEndDurability", word(h))?;
                row.raw_set("rearEndDurability", word(h+4))?;
                row.raw_set("currentFrontEndDurability", word(h+8))?;
                row.raw_set("currentRearEndDurability", word(h+12))?;
                row.raw_set("loudness", word(h+16))?;
                row.raw_set("quality", word(h+20).clamp(0,100))?;
                row.raw_set("keyId", word(h+24))?;
                row.raw_set("keySpawned", b[h+28] != 0)?;
                row.raw_set("headlights", b[h+29] != 0)?;
                row.raw_set("created", b[h+30] != 0)?;
                row.raw_set("horn", b[h+31] != 0)?;
                row.raw_set("backSignal", b[h+32] != 0)?;
                row.raw_set("flashMode", b[h+33] as i8)?;
                row.raw_set("sirenMode", b[h+34] as i8)?;
                row.raw_set("keyOnDoor", b[p-4] != 0)?;
                row.raw_set("hotwired", b[p-3] != 0)?;
                row.raw_set("hotwiredBroken", b[p-2] != 0)?;
                row.raw_set("rust", decimal(p))?;
                row.raw_set("hue", decimal(p+4))?;
                row.raw_set("saturation", decimal(p+8))?;
                row.raw_set("brightness", decimal(p+12))?;
                row.raw_set("power", word(p+16))?;
                row.raw_set("mechanicalId", word(p+22))?;
                let double = |offset: usize| -> Option<f64> {
                    let n = f64::from_be_bytes(b.get(offset..offset+8)?.try_into().ok()?);
                    n.is_finite().then_some(n)
                };
                let label = |start: usize, end: usize| {
                    let name = std::str::from_utf8(b.get(start..end)?).ok()?;
                    (name.len() <= 256 && !name.chars().any(char::is_control)).then_some(name)
                };
                row.raw_set("alarmed", b[p+26] != 0)?;
                row.raw_set("alarmStart", double(p+27))?;
                row.raw_set("alarmName", label(p+37, dir.siren))?;
                row.raw_set("sirenStart", double(dir.siren))?;
                if let Some((start, other, end)) = dir.tow {
                    row.raw_set("towSelf", label(start+2, other))?;
                    row.raw_set("towOther", label(other+2, end))?;
                }
                let stains = lua.create_table()?;
                for &(start, end) in &dir.intensities {
                    if let Some(key) = label(start+2, end) {
                        stains.raw_set(key, b[end])?;
                    }
                }
                row.raw_set("stains", stains)?;
                row.raw_set("regulator", decimal(e-4))?;
                row.raw_set("entered", b[e] != 0)?;
                row.raw_set("moved", b[e+1] != 0)?;
                for (i, part) in dir.parts.iter().enumerate() {
                    let t = lua.create_table_with_capacity(7, 0)?;
                    let name = &b[part.name.0..part.name.1];
                    if name.len() <= 128 { t.raw_set(1, lua.create_string(name)?)?; }
                    t.raw_set(2, part.condition)?;
                    t.raw_set(3, part.installed)?;
                    t.raw_set("created",part.created)?;
                    t.raw_set("hasCargo",part.has_cargo)?;
                    if let Some((start,end))=part.item {
                        let data=car.battery_overlay.as_ref().filter(|x|x.start+4==start)
                            .map_or(&b[start..end],|x| &x.image[4..]);
                        world.pack.items.parked_equipment(data,&t)?;
                    }
                    t.raw_set("lastUpdated", decimal(part.updated))?;
                    t.raw_set("friction", decimal(part.stats))?;
                    t.raw_set("installer", word(part.stats+4))?;
                    t.raw_set("compression", decimal(part.stats+8))?;
                    t.raw_set("damping", decimal(part.stats+12))?;
                    if let Some((start,end)) = part.mod_data {
                        // Keep a saved, undecodable field distinct from an absent table.
                        t.raw_set("savedData", true)?;
                        if let Some(fields) = super::lua::parked_table(lua, &b[start..end])? {
                            t.raw_set("fields", fields)?;
                        }
                    }
                    if let Some(l) = part.light {
                        if let (Some(x),Some(y),Some(intensity),Some(dist)) =
                            (decimal(l+1),decimal(l+5),decimal(l+9),decimal(l+13))
                        {
                            t.raw_set("lamp", lua.create_sequence_from(
                                [x,y,intensity,dist]
                            )?)?;
                            t.raw_set("active", b[l]!=0)?;
                            t.raw_set("focus", word(l+17))?;
                        }
                    }
                    if let Some(open) = part.door {
                        for n in 0..3 { t.raw_set(n+4, b[open+n] != 0)?; }
                    }
                    if let Some(open) = part.window { t.raw_set(7, b[open] != 0)?; }
                    parts.raw_set(i+1, t)?;
                }
                for slot in &car.cargo {
                    let t = parts.raw_get::<mlua::Table>(usize::from(slot.index)+1)?;
                    t.raw_set("seat", slot.seat)?;
                    t.raw_set("capacity", slot.capacity)?;
                    if let Some((key, looted, view)) = world.storage.cabin_contents(
                        world, car.id, slot.index, &seated,
                    ) {
                        let items = contents(view, key)?;
                        items.raw_set("looted", looted)?;
                        t.raw_set("rows", items)?;
                    }
                }
            }
            row.raw_set("parts", parts)?;
            list.raw_set(list.raw_len()+1, row)?;
        }
        Ok(list)
    }
    pub(super) fn occupied(&self, link: Connection) -> Option<(i16, usize)> {
        self.0.values().find_map(|car| {
            car.seats
                .iter()
                .position(|s| s.passenger.as_ref().is_some_and(|p| p.link == link))
                .map(|seat| (car.id, seat))
        })
    }
    pub(super) fn seat_occupied(&self, id: i16, seat: usize) -> Option<bool> {
        Some(self.0.get(&id)?.seats.get(seat)?.passenger.is_some())
    }
    pub(super) fn withdraw(&self, p: &mut Peer, pos: Position, width: u8) {
        if p.cars.is_empty() {
            return;
        }
        let stale = p.cars.iter().copied().filter(|id| {
            let car = &self.0[id];
            !pos.relevant(car.at,width) || !p.downloads.received_chunk(car.chunk())
        }).collect::<std::collections::BTreeSet<_>>();
        if stale.is_empty() {
            return;
        }
        // A completion for another chunk may publish cargo deltas before
        // the next fleet tick. Retire the subscription during the move,
        // discard only unsent frames for that car and queue its removal
        // before any full image on re-entry.
        p.out.retain(|frame| {
            let vehicle = match frame.as_slice() {
                [134, 0, 69 | 70 | 76 | 78 | 80..=83, a, b, ..] => Some(i16::from_be_bytes([*a,*b])),
                _ => inventory::Storage::vehicle_delta(frame),
            };
            vehicle.is_none_or(|id| !stale.contains(&id))
        });
        for id in stale {
            p.cars.remove(&id);
            p.refresh_cars.remove(&id);
            if p.out.len() < MAX_NOTIFICATIONS / 2 {
                remove_vehicle(p, id);
            } else {
                p.retiring_cars.insert(id);
            }
        }
    }
}
impl Car {
    fn chunk(&self) -> (i32,i32) {
        let (x,y,_) = self.at.tile();
        (x.div_euclid(8), y.div_euclid(8))
    }
    fn publish(&self, p: &mut Peer, ms: u64, storage: &inventory::Storage) {
        p.cars.insert(self.id);
        p.refresh_cars.remove(&self.id);
        p.food_sync.replace_vehicle(self.id);
        p.notify(self.full(ms,storage));
        for (index, seat) in self.seats.iter().enumerate() {
            if let Some(person) = &seat.passenger
                && person.position != b"inside"
                && person.link != p.link
            {
                p.notify(position_frame(self.id, index, person.position));
            }
        }
    }
    fn prefix(&self, kind: u8) -> Vec<u8> {
        let mut out = vec![134, 0, kind];
        out.extend(self.id.to_be_bytes());
        for n in self.xyz {
            out.extend(n.to_be_bytes());
        }
        out
    }
    fn full(&self, ms: u64, storage: &inventory::Storage) -> Vec<u8> {
        let mut out = self.prefix(69);
        let battery=self.battery_overlay.as_ref().map(|x|(x.start,x.end,x.image.as_slice()));
        storage.write_vehicle_body(self.id, &self.body, battery, &mut out);
        out.extend(0i32.to_be_bytes());
        out.extend((-1i16).to_be_bytes()); // server authorization
        self.orientation(ms, &mut out);
        self.passengers(&mut out);
        out
    }
    fn orientation(&self, ms: u64, out: &mut Vec<u8>) {
        let bytes = 58u16 + 16 * u16::from(self.wheels);
        out.extend(bytes.to_be_bytes());
        out.extend(ms.to_be_bytes());
        for n in self.xyz.into_iter().chain(self.rotation).chain([0.; 5]) {
            out.extend(n.to_be_bytes());
        }
        out.extend(u16::from(self.wheels).to_be_bytes());
        for _ in 0..self.wheels {
            for n in [0f32, 0., 1., 0.] {
                out.extend(n.to_be_bytes());
            }
        }
        out.push(255);
    }
    fn passengers(&self, out: &mut Vec<u8>) {
        for seat in &self.seats {
            out.extend(
                seat.passenger
                    .as_ref()
                    .map_or(-1, |p| p.online)
                    .to_be_bytes(),
            );
        }
    }
    fn passenger_update(&self) -> Vec<u8> {
        let mut out = self.prefix(70);
        out.extend(16384u16.to_be_bytes());
        out.extend((2 * self.seats.len() as u16).to_be_bytes());
        self.passengers(&mut out);
        out.push(255);
        out
    }
}
fn remove_vehicle(p: &mut Peer, id: i16) {
    p.cars.remove(&id);
    p.refresh_cars.remove(&id);
    p.retiring_cars.remove(&id);
    p.food_sync.replace_vehicle(id);
    let mut f = crate::server::network_frame::PacketKind::VehicleRemove.start_packet();
    f.extend(id.to_be_bytes());
    p.notify(f);
}
fn position_frame(id: i16, seat: usize, name: &[u8]) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::VehiclePassengerPosition.start_packet();
    f.extend(id.to_be_bytes());
    f.extend((seat as u32).to_be_bytes());
    stock::utf(&mut f,name);
    f
}
// A parked passenger reports a 7x7 window. Only that passenger can
// shrink the server's known delivered area, never enlarge it.
fn passenger_map(
    p: &Peer, car: &Car, seat: usize, mut body: &[u8],
) -> Option<Vec<u8>> {
    let wx = stock::int(&mut body)? as i32;
    let wy = stock::int(&mut body)? as i32;
    let mut loaded = u64::from_be_bytes(body.try_into().ok()?);
    let (cx, cy) = car.chunk();
    if wx.abs_diff(cx) > 1 || wy.abs_diff(cy) > 1 || loaded >> 49 != 0 {
        return None;
    }
    for y in 0..7 {
        for x in 0..7 {
            if !p.downloads.received_chunk((wx+x-3, wy+y-3)) {
                loaded &= !(1u64 << (x + y * 7));
            }
        }
    }
    let mut f = crate::server::network_frame::PacketKind::VehiclePassengerResponse.start_packet();
    f.extend(car.id.to_be_bytes());
    f.extend((seat as u32).to_be_bytes());
    f.extend(wx.to_be_bytes());
    f.extend(wy.to_be_bytes());
    f.extend(loaded.to_be_bytes());
    Some(f)
}
fn seat_frame(kind: u8, car: i16, online: i16, seat: usize, to: Option<usize>) -> Vec<u8> {
    let mut f = vec![134, 0, kind];
    f.extend(car.to_be_bytes());
    f.extend(online.to_be_bytes());
    f.extend((seat as u32).to_be_bytes());
    if let Some(n) = to {
        f.extend((n as u32).to_be_bytes());
    }
    f
}
impl Host<'_> {
    pub(super) fn fleet_tick(&mut self, ms: u64) {
        let tick = ms / 100;
        let elapsed = tick.saturating_sub(self.elapsed / 100);
        if self.fleet.0.is_empty() || elapsed == 0 {
            return;
        }
        self.parked_sounds(ms);
        let cars: Vec<_> = self.fleet.0.iter().collect();
        for peer in &mut self.live {
            let Some((_, pos, width)) = self.world.viewer(peer) else {
                continue;
            };
            // Terrain can leave the delivered set between movement packets.
            self.fleet.withdraw(peer, pos, width);
            while peer.out.len() < MAX_NOTIFICATIONS / 2
                && let Some(id) = peer.retiring_cars.first().copied()
            {
                remove_vehicle(peer, id);
            }
            peer.publish_vehicles(&cars, pos, width, ms, &self.world.storage);
            for (ordinal, (&id, car)) in cars.iter().copied().enumerate() {
                if !car.seats.is_empty()
                    && peer.out.len() < 32
                    // Stagger each one-second update across ten slots. A
                    // delayed tick sends the latest occupancy at most once.
                    && (tick % 10 + 10 - ordinal as u64 % 10) % 10 < elapsed
                    && peer.parked_ready(id)
                    && peer.downloads.ground_visible(car.chunk())
                {
                    peer.notify(car.passenger_update());
                }
            }
        }
    }
    fn seat_notify(&mut self, id: i16, frame: Vec<u8>, skip: Option<usize>) {
        for (j, peer) in self.live.iter_mut().enumerate() {
            if Some(j) != skip && peer.active().is_some() && peer.cars.contains(&id) {
                peer.notify(frame.clone());
            }
        }
    }
    pub(super) fn leave_vehicle(&mut self, i: usize) {
        if let Some((id, seat)) = self.fleet.occupied(self.live[i].link) {
            self.live[i].cancel_transfer(true);
            let p = self.fleet.0.get_mut(&id).unwrap().seats[seat]
                .passenger
                .take()
                .unwrap();
            if seat==0 {self.fleet.0.get_mut(&id).unwrap().clear_driver_sounds()}
            self.seat_notify(id, seat_frame(82, id, p.online, seat, None), None);
        }
    }
    pub(super) fn vehicle(&mut self, i: usize, kind: u8, mut b: &[u8], ms: u64) -> bool {
        let Some((player, pos, width)) = self.world.viewer(&self.live[i]) else {
            return false;
        };
        let link = self.live[i].link;
        let current = self.fleet.occupied(link);
        if kind == 68 {
            return self.fleet.request_vehicles(&mut self.live[i], pos, width, b);
        }
        if kind == 79 {
            if b.len() != 20 || stock::int(&mut b) != Some(0) {
                return false;
            }
            if self.live[i].passenger_until > ms {
                return true;
            }
            self.live[i].passenger_until = ms.saturating_add(100);
            if let Some((id, seat)) = current
                && seat > 0
                && self.live[i].parked_ready(id)
                && let Some(driver) = self.fleet.0[&id].seats.first().and_then(|s| s.passenger.as_ref())
                && let Some(frame) = passenger_map(&self.live[i], &self.fleet.0[&id], seat, b)
                && let Some(p) = self
                    .live
                    .iter_mut()
                    .find(|p| p.link == driver.link && p.active().is_some()
                        && p.out.len() < 64 && p.parked_ready(id))
            {
                p.notify(frame);
            }
            return true;
        }
        let Some(id) = short(&mut b) else {
            return false;
        };
        if !self.live[i].cars.contains(&id)
            && !(kind == 82 && current.is_some_and(|(car, _)| car == id))
        {
            return true;
        }
        if kind == 78 {
            let Some(seat) = stock::int(&mut b) else {
                return false;
            };
            let Some(name) = stock::text(&mut b, 64) else {
                return false;
            };
            if !b.is_empty() {
                return true;
            }
            let position: &'static [u8] = match name {
                b"inside" => b"inside",
                b"outside" => b"outside",
                b"outside2" => b"outside2",
                _ => return true,
            };
            let seat = seat as usize;
            if current == Some((id, seat))
                && self.live[i].parked_ready(id)
                && let Some(lease) = self.fleet.0.get_mut(&id)
                    .and_then(|car| car.seats.get_mut(seat))
                    .and_then(|slot| slot.passenger.as_mut())
                && lease.position != position
            {
                lease.position = position;
                self.seat_notify(id, position_frame(id, seat, position), Some(i));
            }
            return true;
        }
        if !matches!(kind, 81..=83) || short(&mut b) != Some(0) {
            return false;
        }
        let Some(seat) = stock::int(&mut b).map(|v| v as usize) else {
            return false;
        };
        let to = if kind == 83 {
            let Some(n) = stock::int(&mut b) else {
                return false;
            };
            Some(n as usize)
        } else {
            None
        };
        if !b.is_empty() {
            return false;
        }
        let Some(car) = self.fleet.0.get_mut(&id) else {
            return true;
        };
        let Some(source) = car.seats.get(seat) else {
            return true;
        };
        if kind == 82 {
            if current == Some((id, seat)) {
                self.leave_vehicle(i);
                let gear = self.world.after_vehicle_exit(player);
                self.seat_notify(id, gear, Some(i));
            } else if let Some((actual, idx)) = current {
                self.live[i].notify(seat_frame(81, actual, player.online(), idx, None));
            }
            return true;
        }
        let target = to.unwrap_or(seat);
        if target >= car.seats.len() {
            return true;
        }
        let [x, y, z] = pos.center();
        let [a, b] = source.outside;
        let valid = if kind == 81 {
            current.is_none() && z == 0. && (x - a).hypot(y - b) <= 1.5
        } else {
            current == Some((id, seat))
                && source.binding.is_none_or(|s| s.switches & (1 << target) != 0)
        };
        let available = self.live[i].parked_ready(id) && car.seats[target].binding.is_none_or(|binding| {
            self.world.storage.can_enter_seat(
                id,
                binding.part,
                &self.live,
                (kind == 81).then_some((&self.world, &self.live[i])),
            )
        });
        if !valid || !available || car.seats[target].passenger.is_some() {
            if current != Some((id, target)) {
                let undo = if kind == 81 {
                    seat_frame(82, id, player.online(), seat, None)
                } else {
                    seat_frame(83, id, player.online(), target, Some(seat))
                };
                self.live[i].notify(undo);
            }
            return true;
        }
        if kind == 83 {
            car.seats[seat].passenger = None;
            if seat==0 {car.clear_driver_sounds()}
        }
        car.seats[target].passenger = Some(Passenger {
            link,
            online: player.online(),
            position: b"inside",
        });
        self.cancel_trade_for(link);
        self.live[i].cancel_clothing();
        self.live[i].cancel_transfer(true);
        self.live[i].cancel_action(true);
        self.seat_notify(id, seat_frame(kind, id, player.online(), seat, to), None);
        true
    }
}
