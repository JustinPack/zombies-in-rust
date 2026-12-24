//! Packet 136 reports are hints that the sender's object may be stale.
//! Parse the complete supported shape before resolving its current owner.
//! Reported values never enter an item, a transaction or another peer's queue.
use super::*;

fn byte(b: &mut &[u8]) -> Option<u8> {
    let (&n, rest) = b.split_first()?;
    *b = rest;
    Some(n)
}
fn flag(b: &mut &[u8]) -> Option<bool> {
    match byte(b)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
fn finite(b: &mut &[u8]) -> Option<f32> {
    let v = f32::from_bits(stock::int(b)?);
    v.is_finite().then_some(v)
}
fn text(b: &mut &[u8]) -> Option<()> {
    let n = usize::from(u16::from_be_bytes([byte(b)?, byte(b)?]));
    let (value, rest) = b.split_at_checked(n)?;
    std::str::from_utf8(value).ok()?;
    *b = rest;
    Some(())
}

fn fluid_report(b: &mut &[u8]) -> Option<()> {
    let flags = u16::from_be_bytes([byte(b)?, byte(b)?]);
    if flags & !0x3e7 != 0 || !matches!(flags & 6, 0 | 6) {
        return None;
    }
    if flags & 1 != 0 {
        finite(b)?;
    }
    if flags & 2 != 0 {
        // Single native fluid with its default colour.
        if byte(b)? != 1 {
            return None;
        }
        byte(b)?;
        finite(b)?;
    }
    if flags & 128 != 0 {
        text(b)?;
    }
    if flags & 512 != 0 {
        finite(b)?;
    }
    Some(())
}

fn food_report(b: &mut &[u8]) -> Option<()> {
    let bits = stock::int(b)?;
    if bits >> 26 != 0 || bits & (1 << 18) == 0 {
        return None;
    }
    for index in 4..26 {
        if bits & (1 << index) == 0 {
            continue;
        }
        match index {
            8 => {
                for _ in 0..4 {
                    finite(b)?;
                }
            }
            10 | 13 | 25 => {
                stock::int(b)?;
            }
            18 | 19 => {
                byte(b)?;
            }
            20 | 24 => (),
            22 | 23 => {
                let count = byte(b)?;
                if count > 127 {
                    return None;
                }
                for _ in 0..count {
                    text(b)?;
                }
            }
            _ => {
                finite(b)?;
            }
        }
    }
    text(b)?;
    finite(b)?;
    Some(())
}

fn report(mut b: &[u8]) -> Option<(Address<'_>, i32)> {
    let address = Address::read(&mut b)?;
    let id = i32::try_from(stock::int(&mut b)?).ok()?;
    stock::int(&mut b)?; // condition
    stock::int(&mut b)?; // uses
    finite(&mut b)?;
    if flag(&mut b)? {
        fluid_report(&mut b)?;
    }
    finite(&mut b)?;
    if flag(&mut b)? {
        food_report(&mut b)?;
    }
    if flag(&mut b)? {
        finite(&mut b)?;
    }
    (id > 0 && b.is_empty()).then_some((address, id))
}

impl Storage {
    fn reported_child(&self, parent: i32, id: i32) -> Option<()> {
        (self.parents.get(&id) == Some(&parent)
            && self
                .materials
                .get(&parent)?
                .bag
                .as_ref()?
                .contents()
                .any(|n| n == id))
        .then_some(())
    }

    fn stats_address(
        &self,
        p: &Peer,
        w: &WorldHost<'_>,
        seat: Option<(i16, usize)>,
        address: Address<'_>,
        id: i32,
    ) -> Option<(Address<'static>, Option<u16>)> {
        let who = p.active()?;
        let (key, child_of) = match address {
            Address::Player(0) | Address::Bag(0, _) => {
                let (mut root, target) = if let Address::Bag(_, parent) = address {
                    self.reported_child(parent, id)?;
                    (parent, Address::Bag(who.online(), parent))
                } else {
                    (id, Address::Player(who.online()))
                };
                while let Some(&parent) = self.parents.get(&root) {
                    if id == root {
                        return None;
                    }
                    self.reported_child(parent, root)?;
                    root = parent;
                }
                return (p.known_keys.contains(&root)
                    && w.controls.get(self.materials.get(&root)?.control)
                        == Some(who.owner.0 as i64))
                .then_some((target, None));
            }
            Address::Floor((x, y, z), squares) if seat.is_none() => {
                let (x, y, z) =
                    self.ground
                        .reported_item(w, p, (x, y, i32::from(z)), id, squares)?;
                return Some((Address::Floor((x, y, z as i8), &[]), None));
            }
            Address::GroundItem(tile @ (x, y, z), root) if seat.is_none() => {
                self.ground
                    .reported_item(w, p, (x, y, i32::from(z)), root, &[])?;
                if root != id {
                    self.reported_child(root, id)?;
                } else if self.materials.get(&id)?.bag.is_some() {
                    return None;
                }
                return Some((Address::GroundItem(tile, root), None));
            }
            Address::Corpse(pos, index) => (self.lookup_corpse(pos, index)?, None),
            Address::Furniture(pos, index, slot) => {
                (self.lookup(&wire::furniture(pos, index, slot))?, None)
            }
            Address::Vehicle(pos, vehicle, slot) => {
                (self.lookup_vehicle(pos, vehicle, slot)?, None)
            }
            Address::VehicleBag(pos, vehicle, slot, root) => {
                (self.lookup_vehicle(pos, vehicle, slot)?, Some(root))
            }
            _ => return None,
        };
        let site = self.site(key)?;
        let access = match &site.vehicle {
            Some(part) => part.access(site.tile, p, w, seat),
            None => seat.is_none() && site.access(key, p, w),
        };
        let root = child_of.unwrap_or(id);
        if !access
            || !p
                .downloads
                .received_chunk((site.tile.0 / 8, site.tile.1 / 8))
            || self.parents.contains_key(&root)
            || site.items.get(&root)?.group != self.materials.get(&root)?.group
        {
            return None;
        }
        let target = if let Some(root) = child_of {
            self.reported_child(root, id)?;
            let Address::Vehicle(tile, vehicle, slot) = self.address(key) else {
                return None;
            };
            Address::VehicleBag(tile, vehicle, slot, root)
        } else {
            self.address(key)
        };
        Some((target, Some(key)))
    }
}

fn stats_frame(
    w: &WorldHost<'_>,
    address: Address<'static>,
    key: Option<u16>,
    id: i32,
) -> Option<Vec<u8>> {
    let item = w.storage.materials.get(&id)?;
    let state = w.pack.items.describe(item.group.get(8..)?)?;
    if let Some(food) = state.food {
        let (food, _) = w.storage.observed_food(w, key, food);
        return Some(portions::food_stats_at(address, id, &state, food));
    }
    if state.definition.drain.is_some() {
        return drain::stats_at(address, id, &state);
    }
    if state.definition.family != "normal" || state.alarm.is_some() || item.bag.is_some() {
        return None;
    }
    let mut frame = crate::server::network_frame::PacketKind::ItemStats.start_packet();
    address.write(&mut frame)?;
    for v in [id, i32::from(state.condition), state.uses, 0] {
        frame.extend(v.to_be_bytes());
    }
    frame.push(u8::from(state.fluid.is_some()));
    if let Some(fluid) = state.fluid {
        fluid.write_component(&mut frame);
    }
    frame.extend(1f32.to_be_bytes());
    frame.extend([0, 0]);
    Some(frame)
}

impl Host<'_> {
    pub(in crate::server) fn correct_stats(&mut self, i: usize, input: &[u8], ms: u64) -> bool {
        let p = &mut self.live[i];
        if p.inventory_actor(&self.world.app).is_none() {
            return false;
        }
        if input.len() > 2048
            || p.overflow
            || ms < p.fields_until
            || p.out.len() >= MAX_NOTIFICATIONS
        {
            return true;
        }
        let Some((address, id)) = report(input) else {
            return true;
        };
        let w = &self.world;
        let seat = self.fleet.occupied(p.link);
        if let Some((target, key)) = w.storage.stats_address(p, w, seat, address, id)
            && let Some(frame) = stats_frame(w, target, key, id)
        {
            p.fields_until = ms.saturating_add(150);
            p.notify(frame);
        }
        true
    }
}
