//! ISLightActions uses item references, not serialized client inventory.
//! The stock removal operations create new inventory objects. Retire each
//! item ID on installation; no subsequent request can reuse that ID.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
pub(super) const FIRST: i32 = 0x6300_0000;
const LIMIT: i32 = 16384;
pub(in crate::server) const MAX_PARTS: usize = 32;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server) struct Part {
    pub battery: bool,
    pub install: Option<i32>,
}
impl Part {
    fn control(self, id: i32) -> Control {
        Control(18, id, i32::from(self.battery))
    }
    fn supply(self, w: &WorldHost<'_>, owner: i32) -> Option<(Control, i64, Option<Tint>)> {
        let id = self.install?;
        let control = self.control(id);
        if let Some(value) = w.controls.get(control) {
            return (value >> 24 == i64::from(owner)).then_some((control, value & 0xffffff, None));
        }
        if let Some((control, v)) = w.storage.lamp_supply(&w.controls, owner, id, self.battery) {
            return Some((control, v, None));
        }
        if self.battery {
            return None;
        }
        let (control, tint) = w.colored_supply(owner, id)?;
        Some((control, tint.rgb(), Some(tint)))
    }
}
fn carried(controls: &Controls, owner: i32) -> impl Iterator<Item = (Control, i64)> + '_ {
    controls
        .entries()
        .filter(move |(k, v)| k.0 == 18 && v >> 24 == i64::from(owner))
}
pub(in crate::server) fn can_carry(controls: &Controls, owner: i32) -> bool {
    carried(controls, owner).count() < MAX_PARTS
}
pub(in crate::server) fn group(id: i32, battery: bool, data: u32) -> Vec<u8> {
    let mut payload = if battery { 3179i16 } else { 1150i16 }
        .to_be_bytes()
        .to_vec();
    payload.push(255);
    payload.extend(id.to_be_bytes());
    if battery && data != 1 {
        payload.push(1);
        payload.extend(data.to_be_bytes());
    } else if !battery && data != 0xffffff {
        payload.push(64);
        payload.extend(2048i32.to_be_bytes());
        for c in &data.to_be_bytes()[1..] {
            payload.push(c.wrapping_sub(128));
        }
    } else {
        payload.push(0);
    }
    let mut b = 1i32.to_be_bytes().to_vec();
    b.extend((payload.len() as i32).to_be_bytes());
    b.extend(payload);
    b
}
pub(in crate::server) fn issued(
    controls: &Controls,
    owner: OwnerId,
) -> BTreeMap<inventory::Issued, (i32, Vec<u8>)> {
    carried(controls, owner.0 as i32)
        .map(|(Control(_, id, kind), v)| {
            (
                inventory::Issued::Part(id, kind == 1),
                (id, group(id, kind == 1, (v & 0xffffff) as u32)),
            )
        })
        .collect()
}
pub(in crate::server) fn transfer(
    controls: &Controls,
    items: &[(inventory::Issued, i32, i32)],
    changes: &mut Vec<(Control, i64)>,
) -> bool {
    let mut counts = HashMap::<i32, i32>::new();
    for &(token, from, to) in items {
        let inventory::Issued::Part(id, battery) = token else {
            continue;
        };
        let key = Control(18, id, battery.into());
        let Some(value) = controls.get(key) else {
            return false;
        };
        if value >> 24 != i64::from(from) {
            return false;
        }
        *counts.entry(from).or_default() -= 1;
        *counts.entry(to).or_default() += 1;
        changes.push((key, (i64::from(to) << 24) | (value & 0xffffff)));
    }
    counts
        .into_iter()
        .all(|(owner, delta)| carried(controls, owner).count() as i32 + delta <= MAX_PARTS as i32)
}
impl Lamp {
    pub(super) fn access(&self, w: &WorldHost<'_>, p: &Peer) -> bool {
        let Phase::Active { admission, .. } = p.phase else {
            return false;
        };
        let owner = p.active().unwrap().owner;
        let (x, y) = self.xy;
        let z = self.z;
        let near = |a: i32, b: i32| {
            p.downloads.received_chunk((a / 8, b / 8))
                && w.app.can_access(&admission, owner, (a, b, z))
                && !w.app.world().obstructed((x, y, z), (a, b, z))
        };
        if p.downloads.seen_power.get(&self.key) != Some(&self.stamp()) {
            return false;
        }
        use crate::world::Direction::*;
        near(x, y)
            || self.faces.iter().any(|&(a, b)| near(a, b))
            || [North, West, South, East].into_iter().any(|d| {
                let (dx, dy) = d.delta();
                near(x + dx, y + dy) && w.app.world().crossing_open(x, y, z, d) == Some(true)
            })
    }
    fn rgb(&self) -> i64 {
        self.bulb.unwrap_or_else(|| {
            self.settings[29..]
                .as_chunks::<4>()
                .0
                .iter()
                .fold(0i64, |rgb, b| {
                    let c = f32::from_be_bytes(*b);
                    rgb << 8 | i64::from(((c * 255. - 128.) as i8 as u8).wrapping_add(128))
                })
        })
    }
}
impl Lamps {
    pub(super) fn restore_parts(&mut self, controls: &Controls) -> io::Result<()> {
        let mut sockets = BTreeSet::new();
        let mut missing = 0;
        for l in self.sites.values_mut() {
            sockets.insert(l.control());
            sockets.insert(l.socket(19));
            sockets.insert(l.socket(21));
            sockets.insert(l.socket(114));
            l.bulb = controls.get(l.socket(19));
            if let Some(rgb) = l.bulb {
                if !(-1..=0xffffff).contains(&rgb) || controls.get(l.control()).is_none() {
                    return Err(invalid());
                }
                missing += usize::from(rgb == -1);
            }
        }
        let mut bulbs = 0;
        let mut imported = 0;
        let mut counts = [0usize; 65];
        for (key, v) in controls.entries() {
            match key {
                Control(17 | 19 | 21 | 114, _, _) if !sockets.contains(&key) => {
                    return Err(invalid());
                }
                Control(23, _, inventory::materials::BULB) if v == 0 => imported += 1,
                Control(113, _, 0) => imported += 1,
                Control(113, _, 1) => bulbs += 1,
                Control(18, id, kind) => {
                    if id != self.next_part || id >= FIRST + LIMIT || !matches!(kind, 0 | 1) {
                        return Err(invalid());
                    }
                    self.next_part += 1;
                    if v == 0 {
                        continue;
                    }
                    let owner = v >> 24;
                    if !(1..=65).contains(&owner) || (kind == 1 && (v & 0xffffff) > 142) {
                        return Err(invalid());
                    }
                    if owner == 65 {
                        if controls.get(Control(20, id, kind)).is_none_or(|n| n <= 0) {
                            return Err(invalid());
                        }
                    } else {
                        counts[owner as usize] += 1;
                    }
                    bulbs += usize::from(kind == 0);
                }
                _ => (),
            }
        }
        let broken = controls.get(Control(22, 0, 0)).unwrap_or_default();
        if broken < 0
            || broken > (missing + imported) as i64
            || missing + imported != bulbs + broken as usize
            || counts.iter().any(|n| *n > MAX_PARTS)
        {
            return Err(invalid());
        }
        self.restore_colors(controls, broken)
    }
}
impl WorldHost<'_> {
    pub(in crate::server) fn part_binding(
        &self,
        p: &Peer,
        site: curtains::Site,
        part: Part,
    ) -> Option<(usize, u64)> {
        let owner = p.active()?.owner.0 as i32;
        let key = *self.lamps.by_site.get(&site)?;
        let l = &self.lamps.sites[&key];
        let present = if part.battery {
            if !l.state.battery {
                return None;
            }
            l.state.installed
        } else {
            l.bulb != Some(-1)
        };
        if present == part.install.is_some() || !l.access(self, p) {
            return None;
        }
        let mut stamp = l.changes;
        if let Some(id) = part.install {
            let (source, _, tint) = part.supply(self, owner)?;
            if !p.known_keys.contains(&id) || !l.color_fits(&self.map, tint) {
                return None;
            }
            stamp = stamp.checked_add(u64::try_from(self.controls.revision(source)).ok()?)?;
        } else if (part.battery || l.tint.is_none())
            && (self.lamps.next_part >= FIRST + LIMIT || !can_carry(&self.controls, owner))
            || !self.room_for_supply(p.active()?.owner, if part.battery { 100 } else { 300 })
        {
            return None;
        }
        // All lamp projection keys are negative; preserve them losslessly.
        Some((key.unsigned_abs() as usize, stamp))
    }
}
impl Host<'_> {
    pub(in crate::server) fn lamp_part(
        &mut self,
        i: usize,
        index: usize,
        part: Part,
    ) -> io::Result<()> {
        if !self.lamp_inventory_ready(&self.live[i]) {
            return Ok(());
        }
        let w = &mut self.world;
        let id = self.live[i].active().unwrap();
        let owner = id.owner.0 as i64;
        let key = -(index as i32);
        let mut changes = Vec::new();
        let l = w.lamps.sites.get(&key).ok_or_else(invalid)?;
        let mut tint = l.tint;
        let supply = if part.install.is_some() {
            let (control, data, color) = part.supply(w, owner as i32).ok_or_else(invalid)?;
            if let Some(t) = color {
                if !l.color_fits(&w.map, color) {
                    return Ok(());
                }
                tint = Some(t);
                changes.extend([
                    (l.socket(114), i64::from(control.1)),
                    (Control(113, control.1, 0), l.bulb_link(0)),
                ]);
            }
            changes.push((control, 0));
            Some(data)
        } else {
            None
        };
        let issue = if !part.battery
            && part.install.is_none()
            && let Some(color) = l.tint
        {
            let source = l.colored_source(&w.controls)?;
            let Some((next, publish)) = w.release_bulb(&self.live[i], source, color, &mut changes)
            else {
                return Ok(());
            };
            changes.extend([
                (l.socket(114), 0),
                (Control(113, source, 0), l.bulb_link(next)),
            ]);
            tint = None;
            Some(publish)
        } else {
            None
        };
        let released = w.release_supplies(id.owner, &mut changes);
        let l = w.lamps.sites.get_mut(&key).ok_or_else(invalid)?;
        let mut state = l.state;
        let mut bulb = l.bulb;
        if let Some(data) = supply {
            if part.battery {
                // DrainableComboItem: maxUses=floor(1/0.007), power=uses*0.007.
                state.installed = true;
                state.charge = (data * 28) as u16;
            } else {
                bulb = Some(data);
            }
        } else {
            let data = if part.battery {
                let uses = i64::from(state.charge) * 142 / i64::from(FULL);
                state.installed = false;
                state.charge = 0;
                uses
            } else {
                bulb = Some(-1);
                l.rgb()
            };
            state.on = false;
            if issue.is_none() {
                changes.push((part.control(w.lamps.next_part), (owner << 24) | data));
            }
        }
        state.minute = w.clock.age_minutes();
        if let Some(value) = bulb
            && bulb != l.bulb
        {
            changes.push((l.socket(19), value));
        }
        let life = l.life.pause(state.minute);
        changes.push((l.socket(21), life.value()));
        changes.push((l.control(), state.value()));
        w.clock.save(w.app.store())?;
        if !w.controls.try_set_many(w.app.store(), &changes)? {
            return Ok(());
        }
        if let Some(publish) = issue {
            publish(&mut w.storage);
        } else if part.install.is_none() {
            w.lamps.next_part += 1;
        }
        l.life = life;
        w.lamps.burning.remove(&key);
        l.state = state;
        l.changes += 1;
        l.bulb = bulb;
        l.tint = tint;
        w.lamps.draining.remove(&key);
        l.publish(&mut w.map);
        if released {
            w.publish_hands(id, &mut self.live);
        }
        if part.install.is_some() {
            w.sync_issued(&mut self.live[i]);
        }
        for peer in &mut self.live {
            if peer.active().is_some() {
                w.lamps.sites[&key].notify(peer, false);
            }
        }
        if part.install.is_none() {
            w.sync_issued(&mut self.live[i]);
        }
        Ok(())
    }
}
