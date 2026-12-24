//! Ground-floor supply for verified generators. Fuel is a server resource:
//! SyncIsoObject can never increase it or repair an engine.
use super::*;
type XY = (i32, i32);
const SITES: [(XY, u8, u8); 4] = [
    ((10840, 10141), 2, 100),
    ((10747, 10390), 1, 100),
    ((10754, 10411), 2, 40),
    ((10807, 10420), 1, 100),
];
const RADIUS: i32 = 20;
fn intersects((cx, cy): XY, (x, y): XY) -> bool {
    (cx * 8..=cx * 8 + 7 + 2 * RADIUS).contains(&(x + RADIUS))
        && (cy * 8..=cy * 8 + 7 + 2 * RADIUS).contains(&(y + RADIUS))
}
pub(super) fn touches(coord: XY) -> bool {
    SITES.iter().any(|&(xy, _, _)| intersects(coord, xy))
}
struct Coverage {
    coord: XY,
    at: usize,
}
impl Coverage {
    fn publish(&self, map: &mut Map, sites: &[Generator]) {
        map.publish_supply(
            self.coord,
            self.at,
            sites
                .iter()
                .filter(|g| g.state.on && intersects(self.coord, g.xy))
                .map(|g| g.xy),
        );
    }
}
fn invalid() -> io::Error {
    io::Error::other("invalid prepared generator or supply checkpoint")
}
#[derive(Default, Clone, Copy)]
struct State {
    fuel: f32,
    connected: bool,
    on: bool,
    hour: u32,
    condition: u8,
}
impl State {
    fn value(self) -> i64 {
        i64::from(self.fuel.to_bits())
            | (i64::from(self.connected) << 32)
            | (i64::from(self.on) << 33)
            | (i64::from(self.hour) << 34)
    }
    fn decode(v: i64, now: u32, condition: u8) -> io::Result<Self> {
        let s = Self {
            condition,
            fuel: f32::from_bits(v as u32),
            connected: v & (1 << 32) != 0,
            on: v & (1 << 33) != 0,
            hour: (v >> 34) as u32,
        };
        if s.hour > now
            || !(0.0..=10.0).contains(&s.fuel)
            || (s.on && (!s.connected || s.fuel == 0. || condition == 0))
        {
            return Err(invalid());
        }
        Ok(s)
    }
    fn burn(mut self, hour: u32, rate: f32, id: i32, chance: u64) -> Self {
        // One stable roll per engine-hour, including catch-up. Do not reroll
        // wear on a restart between the clock checkpoint and the engine CAS.
        let mut spent = 0f32;
        for h in self.hour..hour {
            spent += rate;
            let mut roll = ((id as u64) << 32 | u64::from(h)).wrapping_add(0x9e3779b97f4a7c15);
            roll = (roll ^ (roll >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            roll = (roll ^ (roll >> 27)).wrapping_mul(0x94d049bb133111eb);
            roll ^= roll >> 31;
            if roll.is_multiple_of(chance) {
                self.condition = self
                    .condition
                    .saturating_sub(1 + ((roll / chance) & 1) as u8);
            }
            if spent >= self.fuel || self.condition == 0 {
                break;
            }
        }
        self.fuel = (self.fuel - spent).max(0.);
        self.on = self.fuel > 0. && self.condition != 0;
        self.hour = hour;
        self
    }
}
struct Generator {
    xy: XY,
    slot: u8,
    chance: u64,
    at: usize,
    state: State,
}
impl Generator {
    fn id(&self) -> i32 {
        self.xy.0 * 65536 + self.xy.1
    }
    fn key(&self) -> Control {
        Control(4, self.id(), 0)
    }
    fn covers(&self, xy: XY, radius: i32) -> bool {
        (xy.0 - self.xy.0).pow(2) + (xy.1 - self.xy.1).pow(2) <= radius * radius
    }
    fn publish(&self, map: &mut Map) {
        let s = self.state;
        let mut b = vec![u8::from(s.connected), u8::from(s.on)];
        b.extend(s.fuel.to_be_bytes());
        b.extend(i32::from(s.condition).to_be_bytes());
        b.extend(
            if s.hour == 0 && !s.on {
                -1
            } else {
                s.hour as i32
            }
            .to_be_bytes(),
        );
        let baked = !s.connected && !s.on && s.fuel.to_bits() == 0 && s.hour == 0;
        map.publish_power(
            (self.xy.0 / 8, self.xy.1 / 8),
            self.id(),
            s.value(),
            self.at..self.at + 14,
            (!baked).then_some(b),
        );
    }
    fn frame(&self, s: State) -> Vec<u8> {
        let mut f = crate::server::terrain::object_sync_frame([self.xy.0, self.xy.1, 0], self.slot, 0);
        f.extend(s.fuel.to_be_bytes());
        f.extend(i32::from(s.condition).to_be_bytes());
        f.extend([u8::from(s.on), u8::from(s.connected)]);
        f
    }
    fn reconcile(&self, peer: &mut Peer) {
        if let Some(v) = peer.downloads.seen_power.get_mut(&self.id())
            && *v != self.state.value()
        {
            *v = self.state.value();
            peer.notify(self.frame(self.state));
        }
    }
}
pub(super) struct Power {
    sites: Vec<Generator>,
    coverage: Vec<Coverage>,
    radius: i32,
    vertical: i32,
    consumption: f32,
    exterior: bool,
    services: terrain::Services,
}
impl Power {
    fn directory(map: &Map) -> io::Result<Vec<Generator>> {
        let mut result = Vec::new();
        if map.audit() == terrain::Audit::Expanded {
            for (xy, slot, condition) in SITES {
                let o = map
                    .object(xy, slot)
                    .filter(|o| o.class == 22)
                    .ok_or_else(invalid)?;
                let mut expected = [0u8; 14];
                expected[9] = condition;
                expected[10..].fill(255);
                if !map
                    .base((xy.0 / 8, xy.1 / 8))
                    .is_some_and(|b| b[o.payload..].starts_with(&expected))
                {
                    return Err(invalid());
                }
                let raw = map.base((xy.0 / 8, xy.1 / 8)).ok_or_else(invalid)?;
                let sprite = u32::from_be_bytes(raw[o.start + 3..o.start + 7].try_into().unwrap());
                // appliances_misc_01: standard, old, yellow and blue.
                let chance = match sprite.checked_sub(177 * 1024) {
                    Some(4) => 25,
                    Some(8) => 36,
                    Some(12) => 24,
                    _ => 30,
                };
                result.push(Generator {
                    xy,
                    slot,
                    chance,
                    at: o.payload,
                    state: State {
                        condition,
                        ..State::default()
                    },
                });
            }
        }
        Ok(result)
    }
    // The chunk tail records every touching generator even when only the
    // corner of its bounding square intersects. Actual supply is circular.
    fn coverage(map: &Map, sites: &[Generator], radius: i32) -> io::Result<Vec<Coverage>> {
        let mut coords = std::collections::BTreeSet::new();
        for g in sites {
            if radius != RADIUS {
                return Err(invalid());
            }
            let (x, y) = g.xy;
            for cx in (x - radius) / 8..=(x + radius) / 8 {
                for cy in (y - radius) / 8..=(y + radius) / 8 {
                    coords.insert((cx, cy));
                }
            }
        }
        coords
            .into_iter()
            .map(|coord| {
                Ok(Coverage {
                    coord,
                    at: map.empty_supply_list(coord).ok_or_else(invalid)?,
                })
            })
            .collect()
    }
    pub(super) fn verify(map: &Map, rules: clock::Rules) -> io::Result<()> {
        Self::coverage(map, &Self::directory(map)?, rules.radius).map(|_| ())
    }
    pub(super) fn open(
        map: &mut Map,
        controls: &Controls,
        rules: clock::Rules,
        hour: u32,
    ) -> io::Result<Self> {
        let mut sites = Self::directory(map)?;
        for g in &mut sites {
            if let Some(v) = controls.get(g.key()) {
                let condition = match controls.get(Control(14, g.id(), 0)) {
                    Some(n) if (0..i64::from(g.state.condition)).contains(&n) => n as u8,
                    Some(_) => return Err(invalid()),
                    None => g.state.condition,
                };
                g.state = State::decode(v, hour, condition)?;
            }
            g.publish(map);
        }
        let coverage = Self::coverage(map, &sites, rules.radius)?;
        for c in &coverage {
            if sites
                .iter()
                .any(|g| g.state.on && intersects(c.coord, g.xy))
            {
                c.publish(map, &sites);
            }
        }
        Ok(Self {
            sites,
            coverage,
            radius: rules.radius,
            vertical: rules.vertical,
            consumption: rules.consumption,
            exterior: rules.exterior,
            services: map.take_services(),
        })
    }
    pub(super) fn has(&self, id: i32) -> bool {
        self.sites.iter().any(|g| g.id() == id)
    }
    pub(super) fn indoors(&self, tile: (i32, i32, i32)) -> Option<bool> {
        self.services.inside(tile)
    }
    pub(super) fn room_key(&self, tile: (i32, i32, i32)) -> Option<u64> {
        self.services.room_key(tile)
    }
    pub(super) fn roofed(&self, tile: (i32, i32, i32)) -> bool {
        self.services.roofed(tile)
    }
    pub(super) fn room_span(&self, tile: (i32, i32, i32)) -> Option<(u32, u8)> {
        self.services.room_span(tile)
    }

    fn local(&self, tile: (i32, i32, i32)) -> bool {
        (-self.vertical..=self.vertical).contains(&tile.2)
            && (self.exterior || self.services.inside(tile) == Some(true))
    }
    fn engine(&self, tile: (i32, i32, i32)) -> bool {
        self.local(tile)
            && self
                .sites
                .iter()
                .any(|g| g.state.on && g.covers((tile.0, tile.1), self.radius))
    }
    pub(super) fn appliance(&self, tile: (i32, i32, i32), grid: bool) -> bool {
        (grid && self.services.appliance_grid(tile)) || self.engine(tile)
    }
    pub(super) fn plumbed(&self, tile: (i32, i32, i32)) -> bool {
        self.services.water(tile)
    }
    // All currently indexed engines stand at z=0. Vertical eligibility
    // is inclusive; only the horizontal component uses squared distance.
    pub(super) fn switch_supply_at(&self, xy: XY, z: i32, grid: bool) -> bool {
        let grid = grid && self.services.grid((xy.0, xy.1, z));
        [z, z - 1]
            .into_iter()
            .filter(|&floor| floor >= -32)
            .any(|floor| {
                (-1..=1).any(|dx| {
                    (-1..=1).any(|dy| {
                        let t = (xy.0 + dx, xy.1 + dy, floor);
                        let inside = self.services.inside(t);
                        (grid && inside.unwrap_or(floor == z && dx == 0 && dy == 0))
                            || ((floor == z || inside == Some(true)) && self.engine(t))
                    })
                })
            })
    }
    pub(super) fn reconcile(&self, peer: &mut Peer) {
        for g in &self.sites {
            g.reconcile(peer);
        }
    }
}
impl Host<'_> {
    fn write_engine(&mut self, n: usize, next: State) -> io::Result<()> {
        let w = &mut self.world;
        let g = &mut w.power.sites[n];
        let xy = g.xy;
        let changed = g.state.on != next.on;
        let affected = |c: &&Coverage| changed && intersects(c.coord, xy);
        w.clock.save(w.app.store())?;
        let mut changes = vec![(g.key(), next.value())];
        if next.condition != g.state.condition {
            changes.push((Control(14, g.id(), 0), i64::from(next.condition)));
        }
        w.controls.set_many(w.app.store(), &changes)?;
        g.state = next;
        w.lamps.supply_dirty |= changed;
        g.publish(&mut w.map);
        for c in w.power.coverage.iter().filter(affected) {
            c.publish(&mut w.map, &w.power.sites);
        }
        for peer in &mut self.live {
            if peer.active().is_some() {
                w.power.sites[n].reconcile(peer);
            }
        }
        Ok(())
    }
    pub(super) fn fuel(&mut self, xy: XY, slot: u8, fuel: f32) -> io::Result<bool> {
        let Some(n) = self
            .world
            .power
            .sites
            .iter()
            .position(|g| g.xy == xy && g.slot == slot)
        else {
            return Ok(false);
        };
        let s = self.world.power.sites[n].state;
        // v251 IsoGenerator.load clamps fuel to ten, including after restart.
        if s.on || !(0.0..=10.0).contains(&fuel) {
            return Ok(false);
        }
        self.write_engine(n, State { fuel, ..s })?;
        Ok(true)
    }
    pub(super) fn advance_power(&mut self) -> io::Result<()> {
        let hour = self.world.clock.age_hours();
        for n in 0..self.world.power.sites.len() {
            let power = &self.world.power;
            let g = &power.sites[n];
            if !g.state.on || g.state.hour == hour {
                continue;
            }
            let grid = self.world.clock.grid();
            let demand = |t: (i32, i32, i32)| {
                power.local(t)
                    && g.covers((t.0, t.1), power.radius)
                    && !(grid && power.services.appliance_grid(t))
            };
            let switches = self
                .world
                .lights
                .powered_switches()
                .chain(self.world.lamps.loads())
                .filter(|&((x, y), z)| demand((x, y, z)))
                .count();
            let loads = self.world.appliances.load(demand);
            let rate = (0.02 + 0.002 * switches as f32 + loads) * power.consumption;
            self.write_engine(n, g.state.burn(hour, rate, g.id(), g.chance))?;
        }
        Ok(())
    }
    pub(super) fn sync_generator(&mut self, i: usize, f: &[u8]) -> io::Result<bool> {
        let peer = &self.live[i];
        let Phase::Active { admission, .. } = peer.phase else {
            return Ok(false);
        };
        let Some(n) = self
            .world
            .power
            .sites
            .iter()
            .position(|g| g.frame(g.state)[3..16] == f[3..16])
        else {
            return Ok(true);
        };
        let g = &self.world.power.sites[n];
        if !peer.downloads.seen_power.contains_key(&g.id()) {
            return Ok(true);
        }
        let s = g.state;
        let next = State {
            on: f[26] == 1,
            connected: f[27] == 1,
            hour: self.world.clock.age_hours(),
            ..s
        };
        if f == g.frame(s) {
            return Ok(true);
        }
        let owner = peer.active().unwrap().owner;
        let access = [(0, 0), (0, -1), (1, 0), (0, 1), (-1, 0)]
            .into_iter()
            .any(|(x, y)| {
                use crate::world::Direction::*;
                if let Some(dir) = match (x, y) {
                    (0, -1) => Some(North),
                    (1, 0) => Some(East),
                    (0, 1) => Some(South),
                    (-1, 0) => Some(West),
                    _ => None,
                } && self.world.app.world().crossing_open(g.xy.0, g.xy.1, 0, dir) != Some(true)
                {
                    return false;
                }
                self.world
                    .app
                    .can_access(&admission, owner, (g.xy.0 + x, g.xy.1 + y, 0))
            });
        let valid = access
            && f == g.frame(next)
            && (s.connected == next.connected || (!s.on && !next.on))
            && (!next.on || (next.connected && next.fuel > 0. && next.condition != 0));
        if valid {
            self.write_engine(n, next)?;
        } else {
            self.live[i].notify(g.frame(s));
        }
        Ok(true)
    }
}
