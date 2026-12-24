//! Individually switched, movable indoor lamps. A fixture's battery charge
//! is measured in minutes at the verified 0.00025/minute discharge rate.
use super::*;
mod bulbs;
mod parts;
mod wear;
pub(super) use bulbs::Tint;
pub(super) use parts::{MAX_PARTS, Part, group, issued, transfer};
pub(super) fn indoor(id: u32) -> bool {
    matches!(id,34824..=34829|34848..=34853|34856..=34861|34864..=34869)
}
type XY = (i32, i32);
const FULL: u16 = 4000;
fn invalid() -> io::Error {
    io::Error::other("invalid portable light directory or checkpoint")
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    on: bool,
    battery: bool,
    installed: bool,
    charge: u16,
    minute: u64,
}
impl State {
    fn value(self) -> i64 {
        ((self.minute << 15)
            | (u64::from(self.charge) << 3)
            | ((self.installed as u64) << 2)
            | ((self.battery as u64) << 1)
            | self.on as u64) as i64
    }
    fn decode(v: i64, now: u64) -> io::Result<Self> {
        let s = Self {
            minute: (v as u64) >> 15,
            on: v & 1 != 0,
            battery: v & 2 != 0,
            installed: v & 4 != 0,
            charge: ((v >> 3) & 4095) as u16,
        };
        if s.minute > now
            || s.charge > FULL
            || (!s.installed && s.charge != 0)
            || (s.on && s.battery && s.charge == 0)
        {
            return Err(invalid());
        }
        Ok(s)
    }
    fn drain(self, minute: u64) -> Self {
        if !self.on || !self.battery || minute <= self.minute {
            return self;
        }
        let charge = self
            .charge
            .saturating_sub((minute - self.minute).min(FULL.into()) as u16);
        Self {
            minute,
            charge,
            on: charge != 0,
            ..self
        }
    }
}
struct Lamp {
    key: i32,
    z: i32,
    bulb: Option<i64>,
    tint: Option<Tint>,
    life: wear::Life,
    changes: u64,
    xy: XY,
    faces: Vec<XY>,
    slot: u8,
    at: usize,
    settings: [u8; 41],
    state: State,
}
impl Lamp {
    fn key(&self) -> i32 {
        self.key
    }
    fn socket(&self, kind: i32) -> Control {
        Control(
            kind,
            self.xy.0 * 65536 + self.xy.1,
            (self.z + 32) * 128 + i32::from(self.slot),
        )
    }
    fn control(&self) -> Control {
        if self.key < -65536 {
            Control(9, self.key, 0)
        } else {
            self.socket(17)
        }
    }
    fn stamp(&self) -> i64 {
        if self.bulb.is_some() {
            -1 - self.changes as i64
        } else {
            self.state.value()
        }
    }
    fn payload(&self, s: State) -> Vec<u8> {
        let mut b = self.settings;
        b[0] = s.on.into();
        b[2] = s.battery.into();
        b[3] = s.installed.into();
        b[21..25].copy_from_slice(&(f32::from(s.charge) / f32::from(FULL)).to_be_bytes());
        if let Some(rgb) = self.bulb {
            if rgb < 0 {
                b[4] = 0;
                return [&b[..5], &b[21..]].concat();
            }
            for (n, c) in (rgb as u32).to_be_bytes()[1..].iter().enumerate() {
                b[29 + 4 * n..33 + 4 * n].copy_from_slice(&(f32::from(*c) / 255.).to_be_bytes());
            }
            if let Some(tint) = self.tint {
                return tint.settings(&b);
            }
        }
        b.to_vec()
    }
    fn frame(&self, s: State) -> Vec<u8> {
        let mut f = vec![0x86, 0, 214, 1, 0, self.slot];
        f.extend(self.xy.0.to_be_bytes());
        f.extend(self.xy.1.to_be_bytes());
        f.push(self.z as u8);
        f.extend(self.payload(s));
        f
    }
    fn publish(&self, map: &mut Map) {
        let payload = self.payload(self.state);
        map.publish_power(
            (self.xy.0 / 8, self.xy.1 / 8),
            self.key(),
            self.stamp(),
            self.at..self.at + self.settings.len(),
            (payload != self.settings).then_some(payload),
        );
    }
    fn notify(&self, p: &mut Peer, force: bool) {
        if let Some(v) = p.downloads.seen_power.get_mut(&self.key())
            && (force || *v != self.stamp())
        {
            *v = self.stamp();
            p.notify(self.frame(self.state));
        }
    }
}
pub(super) struct Lamps {
    sites: HashMap<i32, Lamp>,
    by_site: HashMap<curtains::Site, i32>,
    next_part: i32,
    hour: u32,
    grid: bool,
    pub(super) supply_dirty: bool,
    burning: std::collections::BTreeSet<i32>,
    draining: std::collections::BTreeSet<i32>,
    last: u64,
}
impl Lamps {
    pub(super) fn directory(map: &Map, rooms: &terrain::RoomGeometry) -> io::Result<Self> {
        let mut sites = HashMap::new();
        let mut by_site = HashMap::new();
        if map.audit() == terrain::Audit::Expanded {
            let mut extra = 0;
            let mut lights: Vec<_> = map.portable_lights().collect();
            lights.sort_unstable_by_key(|(xy, o, _)| (*xy, o.square, o.slot));
            for (xy, o, raw) in lights {
                let id = u32::from_be_bytes(raw[o.start + 3..o.start + 7].try_into().unwrap());
                if !indoor(id) {
                    continue;
                }
                let z = i32::from(o.square).div_euclid(64);
                let original = z == 0 && !map.generated(xy);
                let at = o.payload + 9;
                let settings: [u8; 41] = raw
                    .get(at..at + 41)
                    .ok_or_else(invalid)?
                    .try_into()
                    .unwrap();
                if settings[..7] != [1, 1, 0, 0, 1, 0, 14]
                    || &settings[7..21] != b"Base.LightBulb"
                    || settings[21..25] != [0; 4]
                    || settings[25..29] != 0.00025f32.to_be_bytes()
                {
                    return Err(invalid());
                }
                // Table lamps often occupy a solid furniture tile. The walk
                // mask alone cannot distinguish a table from a separating wall.
                let room = u64::from_be_bytes(raw[o.payload + 1..at].try_into().unwrap());
                let faces = if original {
                    [(0, -1), (-1, 0), (1, 0), (0, 1)]
                        .into_iter()
                        .map(|(a, b)| (xy.0 + a, xy.1 + b))
                        .filter(|&face| {
                            map.landing(face)
                                && ((xy == (10771, 10273) && o.slot == 3 && face == (10771, 10272))
                                    || (rooms.contains(room, xy) && rooms.contains(room, face)))
                        })
                        .collect()
                } else {
                    map.machine_faces((xy.0, xy.1, z))
                        .into_iter()
                        .map(|(x, y, _)| (x, y))
                        .collect()
                };
                let key = if original {
                    -(xy.0 * 65536 + xy.1)
                } else {
                    extra += 1;
                    if extra > 65536 {
                        return Err(invalid());
                    }
                    -extra
                };
                if by_site.insert(((xy.0, xy.1, z), o.slot), key).is_some() {
                    return Err(invalid());
                }
                let l = Lamp {
                    key,
                    z,
                    bulb: None,
                    tint: None,
                    life: wear::Life::default(),
                    changes: 0,
                    xy,
                    faces,
                    slot: o.slot,
                    at,
                    settings,
                    state: State {
                        on: true,
                        battery: false,
                        installed: false,
                        charge: 0,
                        minute: 0,
                    },
                };
                if sites.insert(l.key(), l).is_some() {
                    return Err(invalid());
                }
            }
            if sites.len() != 151 + extra as usize {
                return Err(invalid());
            }
        }
        Ok(Self {
            sites,
            by_site,
            next_part: parts::FIRST,
            hour: 0,
            grid: false,
            supply_dirty: true,
            burning: Default::default(),
            draining: Default::default(),
            last: u64::MAX,
        })
    }

    pub(super) fn open(
        map: &mut Map,
        controls: &Controls,
        minute: u64,
        rooms: &terrain::RoomGeometry,
    ) -> io::Result<Self> {
        let mut lamps = Self::directory(map, rooms)?;
        lamps.restore_parts(controls)?;
        for (&key, l) in &mut lamps.sites {
            if let Some(v) = controls.get(l.control()) {
                l.state = State::decode(v, minute)?;
            }
            if l.bulb == Some(-1) && l.state.on {
                return Err(invalid());
            }
            if l.state.battery && l.state.on {
                lamps.draining.insert(key);
            }
            if !l.color_fits(map, l.tint) {
                return Err(invalid());
            }
            l.publish(map);
        }
        Ok(lamps)
    }
    pub(super) fn reconcile(&self, p: &mut Peer) {
        let stale: Vec<_> = p
            .downloads
            .seen_power
            .iter()
            .filter_map(|(k, &v)| self.sites.get(k).filter(|l| l.stamp() != v))
            .collect();
        for l in stale {
            l.notify(p, false);
        }
    }
    pub(super) fn loads(&self) -> impl Iterator<Item = (XY, i32)> + '_ {
        self.sites
            .values()
            .filter(|l| l.state.on && !l.state.battery)
            .map(|l| (l.xy, l.z))
    }
    pub(super) fn has(&self, key: i32) -> bool {
        key < -65536 && self.sites.contains_key(&key)
    }
    fn find(&self, xy: XY, z: i32, slot: u8) -> Option<&Lamp> {
        self.sites.get(self.by_site.get(&((xy.0, xy.1, z), slot))?)
    }
}
impl Host<'_> {
    fn set_lamp(&mut self, key: i32, state: State) -> io::Result<()> {
        let w = &mut self.world;
        let l = w.lamps.sites.get_mut(&key).unwrap();
        if state == l.state {
            return Ok(());
        }
        w.clock.save(w.app.store())?;
        let powered = l.burning(state, &w.power, &w.clock);
        let life = l.life.update(w.clock.age_minutes(), powered);
        let mut changes = vec![(l.control(), state.value())];
        if l.life != life {
            changes.push((l.socket(21), life.value()));
        }
        w.controls.set_many(w.app.store(), &changes)?;
        l.life = life;
        if powered {
            w.lamps.burning.insert(key);
        } else {
            w.lamps.burning.remove(&key);
        }
        l.changes += 1;
        l.state = state;
        if state.on && state.battery {
            w.lamps.draining.insert(key);
        } else {
            w.lamps.draining.remove(&key);
        }
        l.publish(&mut w.map);
        for p in &mut self.live {
            if p.active().is_some() {
                l.notify(p, false);
            }
        }
        Ok(())
    }
    pub(super) fn advance_lamps(&mut self) -> io::Result<()> {
        self.bulb_intervals()?;
        let minute = self.world.clock.age_minutes();
        if self.world.lamps.last == minute {
            return Ok(());
        }
        let w = &mut self.world;
        let pending: Vec<_> = w
            .lamps
            .draining
            .iter()
            .filter_map(|&key| {
                let state = w.lamps.sites[&key].state;
                let next = state.drain(minute);
                (state != next).then_some((key, next))
            })
            .collect();
        if !pending.is_empty() {
            w.clock.save(w.app.store())?;
            let mut changes = Vec::new();
            for (key, next) in &pending {
                let l = &w.lamps.sites[key];
                changes.push((l.control(), next.value()));
                if !next.on {
                    let end = minute.min(l.state.minute + u64::from(l.state.charge));
                    changes.push((l.socket(21), l.life.pause(end).value()));
                }
            }
            w.controls.set_many(w.app.store(), &changes)?;
            for (key, next) in pending {
                let l = w.lamps.sites.get_mut(&key).unwrap();
                if !next.on {
                    l.life = l
                        .life
                        .pause(minute.min(l.state.minute + u64::from(l.state.charge)));
                    w.lamps.burning.remove(&key);
                    w.lamps.draining.remove(&key);
                }
                l.state = next;
                l.changes += 1;
                l.publish(&mut w.map);
                for p in &mut self.live {
                    if p.active().is_some() {
                        l.notify(p, false);
                    }
                }
            }
        }
        w.lamps.last = minute;
        Ok(())
    }
    pub(super) fn battery(&mut self, xy: XY, z: i32, slot: u8, arg: &str) -> io::Result<bool> {
        let Some(l) = self.world.lamps.find(xy, z, slot) else {
            return Ok(false);
        };
        let minute = self.world.clock.age_minutes();
        let s = if arg == "off" {
            State {
                on: false,
                battery: false,
                installed: false,
                charge: 0,
                minute,
            }
        } else {
            let Some(charge) = arg.parse::<u16>().ok().filter(|n| (1..=FULL).contains(n)) else {
                return Ok(false);
            };
            State {
                battery: true,
                installed: true,
                charge,
                minute,
                ..l.state
            }
        };
        self.set_lamp(l.key(), s)?;
        Ok(true)
    }
    pub(super) fn sync_lamp(&mut self, i: usize, f: &[u8]) -> io::Result<bool> {
        let p = &self.live[i];
        if p.active().is_none() {
            return Ok(false);
        }
        let read = |at| i32::from_be_bytes(f[at..at + 4].try_into().unwrap());
        let (xy, z, slot, custom) = match f {
            [0x86, 0, 197, ..] if f.len() == 18 => ((read(3), read(7)), read(11), f[15], false),
            [0x86, 0, 214, 1, 0, slot, ..] if (40..=128).contains(&f.len()) => {
                ((read(6), read(10)), i32::from(f[14] as i8), *slot, true)
            }
            _ => return Ok(false),
        };
        let w = &self.world;
        let Some(l) = w.lamps.find(xy, z, slot) else {
            return if custom {
                Ok(true)
            } else {
                self.sync_light(i, f)
            };
        };
        if !p.downloads.seen_power.contains_key(&l.key()) {
            return Ok(true);
        }
        let mut s = l.state;
        let access = l.access(w, p);
        // Client may select the supply, never install a battery, mint charge,
        // change the drain rate, or replace the authoritative bulb and color.
        if custom {
            s.battery = f[17] == 1;
        } else {
            s.on = f[17] == 1;
        }
        let valid = if custom {
            f == l.frame(s)
        } else {
            f[16] == 1 && f[17] <= 1
        };
        let supplied = if s.battery {
            s.installed && s.charge != 0
        } else {
            w.power.switch_supply_at(xy, z, w.clock.grid())
        };
        if !valid || !access || (s.on && (!supplied || l.bulb == Some(-1))) {
            l.notify(&mut self.live[i], true);
            return Ok(true);
        }
        if s != l.state {
            s.minute = w.clock.age_minutes();
            self.set_lamp(l.key(), s)?;
        }
        Ok(true)
    }
}
