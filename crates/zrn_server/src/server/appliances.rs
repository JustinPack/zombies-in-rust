//! Furniture-backed utility consumers. A stock command can select a known
//! appliance, never supply a sprite, container, duration clock or Lua code.
use super::*;
use std::collections::BTreeSet;
type Tile = (i32, i32, i32);
type Site = (Tile, u8);
const MAX: usize = 65536;
fn bad() -> io::Error {
    io::Error::other("invalid appliance directory or checkpoint")
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Oven,
    Microwave,
    Washer,
    Dryer,
}
impl Kind {
    fn laundry(self) -> bool {
        matches!(self, Self::Washer | Self::Dryer)
    }
    fn accepts(self, seconds: i32, temp: i32) -> bool {
        if seconds != -1 && (seconds < 0 || seconds % 60 != 0) {
            return false;
        }
        match self {
            Self::Oven => {
                matches!(
                    seconds / 60,
                    0..=5 | 10 | 15 | 20 | 25 | 30 | 40 | 50 | 60 | 90 | 120
                ) && matches!(temp, 0 | 50 | 100 | 150 | 200 | 250 | 300)
            }
            Self::Microwave => {
                matches!(seconds / 60, 0..=10 | 15 | 20 | 25 | 30 | 45 | 60)
                    && matches!(temp, 0 | 50 | 70 | 90 | 100 | 110 | 130)
            }
            _ => seconds == -1 && temp == 0,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct State {
    on: bool,
    seconds: i32,
    temp: i32,
    first: bool,
    started: u64,
}
impl State {
    fn idle(kind: Kind, b: &[u8]) -> Option<Self> {
        let mut state = Self {
            on: false,
            temp: 0,
            seconds: -1,
            first: false,
            started: 0,
        };
        if !kind.laundry() {
            state.seconds = i32::from_be_bytes(b.get(1..5)?.try_into().ok()?);
            state.temp = f32::from_be_bytes(b.get(5..9)?.try_into().ok()?) as i32;
            state.first = *b.get(9)? != 0;
        }
        (kind.accepts(state.seconds, state.temp) && b.starts_with(&state.payload(kind)))
            .then_some(state)
    }
    fn value(self) -> i64 {
        ((self.started as i64) << 24)
            | (i64::from(self.first) << 23)
            | (i64::from(self.temp) << 14)
            | (i64::from(self.seconds + 1) << 1)
            | i64::from(self.on)
    }
    fn decode(value: i64, kind: Kind, now: u64) -> io::Result<Self> {
        let s = Self {
            on: value & 1 != 0,
            seconds: ((value >> 1) & 8191) as i32 - 1,
            temp: ((value >> 14) & 511) as i32,
            first: value & (1 << 23) != 0,
            started: (value >> 24) as u64,
        };
        if s.first
            || !kind.accepts(s.seconds, s.temp)
            || s.started > now
            || (!s.on && s.started != 0)
            || (s.on && kind == Kind::Microwave && s.seconds <= 0)
        {
            return Err(bad());
        }
        Ok(s)
    }
    fn stop(self) -> Self {
        Self {
            on: false,
            started: 0,
            ..self
        }
    }
    fn cook(self, kind: Kind, on: bool, seconds: i32, temp: i32, now: u64) -> Self {
        let micro = kind == Kind::Microwave;
        let temp = if self.first && temp == 0 && seconds < 0 {
            if micro { 100 } else { 200 }
        } else {
            temp
        };
        let seconds = if on && micro && seconds <= 0 {
            60
        } else {
            seconds
        };
        Self {
            on,
            seconds,
            temp,
            first: false,
            started: if on { now } else { 0 },
        }
    }
    fn payload(self, kind: Kind) -> Vec<u8> {
        let mut b = vec![self.on.into()];
        if !kind.laundry() {
            b.extend(self.seconds.to_be_bytes());
            b.extend((self.temp as f32).to_be_bytes());
            b.extend([self.first.into(), 0]);
        } else if kind == Kind::Washer {
            b.extend((-1f32).to_be_bytes());
        }
        b
    }
}
pub(super) fn idle_cooker(microwave: bool, payload: &[u8]) -> bool {
    State::idle(if microwave { Kind::Microwave } else { Kind::Oven }, payload).is_some()
}
struct Machine {
    site: Site,
    kind: Kind,
    at: usize,
    faces: Vec<Tile>,
    initial: State,
    state: State,
    revision: u64,
}
impl Machine {
    fn control(&self) -> Control {
        let ((x, y, z), slot) = self.site;
        Control(13, x * 65536 + y, (z + 32) * 128 + i32::from(slot))
    }
    // Power projections use disjoint process-local keys. Persistent keys
    // always name a physical square, level and original object slot.
    fn key(index: usize) -> i32 {
        i32::MIN + index as i32
    }
    fn publish(&self, index: usize, map: &mut Map) {
        let ((x, y, _), _) = self.site;
        map.publish_power(
            (x / 8, y / 8),
            Self::key(index),
            self.state.value(),
            self.at
                ..self.at
                    + match self.kind {
                        Kind::Washer => 5,
                        Kind::Dryer => 1,
                        _ => 11,
                    },
            (self.initial != self.state).then(|| self.state.payload(self.kind)),
        );
    }
    fn frame(&self) -> Vec<u8> {
        let ((x, y, z), slot) = self.site;
        if self.kind.laundry() {
            let mut f = vec![134, 0, 200, 0];
            for n in [x, y, z] {
                f.extend((n as f32).to_be_bytes());
            }
            f.extend(i32::from(slot).to_be_bytes());
            f.extend([
                if self.kind == Kind::Washer { 11 } else { 12 },
                self.state.on.into(),
            ]);
            f
        } else {
            let mut f = crate::server::terrain::object_sync_frame([x, y, z], slot, self.state.on.into());
            f.extend(self.state.seconds.to_be_bytes());
            f.extend((self.state.temp as f32).to_be_bytes());
            f
        }
    }
    fn notify(&self, index: usize, p: &mut Peer) {
        if let Some(v) = p.downloads.seen_power.get_mut(&Self::key(index))
            && *v != self.state.value()
        {
            *v = self.state.value();
            p.notify(self.frame());
        }
    }
    fn powered(&self, w: &WorldHost<'_>) -> bool {
        w.power.appliance(self.site.0, w.clock.grid())
            && (self.kind != Kind::Washer || (w.clock.water() && w.power.plumbed(self.site.0)))
    }
    fn access(&self, index: usize, w: &WorldHost<'_>, p: &Peer) -> bool {
        let Phase::Active { admission, .. } = p.phase else {
            return false;
        };
        let tile = self.site.0;
        p.downloads.seen_power.get(&Self::key(index)) == Some(&self.state.value())
            && self.faces.iter().any(|&face| {
                p.downloads.received_chunk((face.0 / 8, face.1 / 8))
                    && w.app
                        .can_access(&admission, p.active().unwrap().owner, face)
                    && !w.app.world().obstructed(face, tile)
            })
    }
}
#[derive(Default)]
pub(super) struct Appliances {
    sites: Vec<Machine>,
    by_site: HashMap<Site, usize>,
    ovens: HashMap<Tile, Option<usize>>,
    active: BTreeSet<usize>,
    cooling: Vec<(Tile, u32)>,
}
impl Appliances {
    pub(super) fn open(map: &mut Map, controls: &Controls, now: u64) -> io::Result<Self> {
        let mut a = Self::default();
        for (tile, o, b, _) in map.furniture().filter(|(_, o, _, _)| o.appliance != 0) {
            if a.sites.len() + a.cooling.len() >= MAX {
                return Err(bad());
            }
            let kind = match (o.class, o.appliance) {
                (0, 1..=3) => {
                    a.cooling
                        .push((tile, if o.appliance == 3 { 130 } else { 80 }));
                    continue;
                }
                (16, 4) => Kind::Oven,
                (16, 8) => Kind::Microwave,
                (14, 16) => Kind::Washer,
                (13, 32) => Kind::Dryer,
                _ => continue,
            };
            let at = o.payload;
            // Unknown, broken or already running source objects are not
            // interchangeable with the idle fixtures this directory manages.
            let Some(initial) = State::idle(kind, &b[at..]) else {
                continue;
            };
            let m = Machine {
                site: (tile, o.slot),
                kind,
                at,
                faces: map.machine_faces(tile),
                initial,
                state: initial,
                revision: 0,
            };
            a.sites.push(m);
        }
        a.sites.sort_unstable_by_key(|m| m.site);
        let mut keys = BTreeSet::new();
        for (i, m) in a.sites.iter_mut().enumerate() {
            if !keys.insert(m.control()) || a.by_site.insert(m.site, i).is_some() {
                return Err(bad());
            }
            if !m.kind.laundry() {
                a.ovens
                    .entry(m.site.0)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(i));
            }
            if let Some(value) = controls.get(m.control()) {
                m.state = State::decode(value, m.kind, now)?;
            }
            if m.state.on {
                a.active.insert(i);
            }
            m.publish(i, map);
        }
        if controls
            .entries()
            .any(|(k, _)| k.0 == 13 && !keys.contains(&k))
        {
            return Err(bad());
        }
        Ok(a)
    }
    pub(super) fn load(&self, covered: impl Fn(Tile) -> bool) -> f32 {
        let cold: u32 = self
            .cooling
            .iter()
            .filter(|(tile, _)| covered(*tile))
            .map(|(_, load)| load)
            .sum();
        let active = self
            .active
            .iter()
            .filter(|&&n| covered(self.sites[n].site.0))
            .count() as u32;
        (cold + 90 * active) as f32 / 1000.
    }
    pub(super) fn reconcile(&self, p: &mut Peer) {
        let mut stale: Vec<_> = p
            .downloads
            .seen_power
            .iter()
            .filter_map(|(&k, &v)| {
                let i = k.wrapping_sub(i32::MIN) as usize;
                self.sites
                    .get(i)
                    .filter(|m| m.state.value() != v)
                    .map(|_| i)
            })
            .collect();
        stale.sort_unstable();
        for i in stale {
            self.sites[i].notify(i, p);
        }
    }
}
impl WorldHost<'_> {
    pub(super) fn oven_setting(&self, site: Site, microwave: bool) -> Option<(bool, f32)> {
        let m = self.appliances.sites.get(*self.appliances.by_site.get(&site)?)?;
        let kind = if microwave { Kind::Microwave } else { Kind::Oven };
        (m.kind == kind).then_some((m.state.on, m.state.temp as f32))
    }
    pub(super) fn laundry_binding(
        &self,
        p: &Peer,
        site: Site,
        washer: bool,
    ) -> Option<(usize, u64)> {
        let i = *self.appliances.by_site.get(&site)?;
        let m = &self.appliances.sites[i];
        (m.kind == if washer { Kind::Washer } else { Kind::Dryer }
            && m.access(i, self, p)
            && (m.state.on || m.powered(self)))
        .then_some((i, m.revision))
    }
}
// TableNetworkUtils, not the timed-action Kahlua codec. Accept exactly the
// five numeric fields used by ISOvenUI and ISMicrowaveUI, in any order.
fn command(mut b: &[u8]) -> Option<(Tile, i32, i32)> {
    fn utf<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (n, r) = b.split_at_checked(2)?;
        let (s, r) = r.split_at_checked(u16::from_be_bytes(n.try_into().ok()?) as usize)?;
        *b = r;
        Some(s)
    }
    b = b.strip_prefix(&[0])?;
    if utf(&mut b)? != b"stove" || utf(&mut b)? != b"setOvenParamsAndToggle" {
        return None;
    }
    b = b.strip_prefix(&[1, 0, 0, 0, 5])?;
    let mut values = [None; 5];
    for _ in 0..5 {
        b = b.strip_prefix(&[0])?;
        let n = match utf(&mut b)? {
            b"x" => 0,
            b"y" => 1,
            b"z" => 2,
            b"timer" => 3,
            b"maxTemperature" => 4,
            _ => return None,
        };
        let (raw, r) = b.strip_prefix(&[1])?.split_at_checked(8)?;
        b = r;
        let value = f64::from_be_bytes(raw.try_into().ok()?);
        if value != f64::from(value as i32) || values[n].replace(value as i32).is_some() {
            return None;
        }
    }
    b.is_empty()
        .then_some(((values[0]?, values[1]?, values[2]?), values[3]?, values[4]?))
}
impl Host<'_> {
    fn write_machines(&mut self, changes: &[(usize, State)]) -> io::Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let w = &mut self.world;
        let mut rows: Vec<_> = changes
            .iter()
            .map(|&(n, state)| (w.appliances.sites[n].control(), state.value()))
            .collect();
        let ovens = changes.iter().filter_map(|&(n, _)| {
            let m = &w.appliances.sites[n];
            (!m.kind.laundry()).then_some(m.site)
        });
        let cooking = w.storage.before_oven_change(w, ovens, &mut rows)?;
        w.clock.save(w.app.store())?;
        w.controls.set_many(w.app.store(), &rows)?;
        cooking.install(w, &mut self.live);
        for &(n, state) in changes {
            let m = &mut w.appliances.sites[n];
            m.state = state;
            m.revision += 1;
            if state.on {
                w.appliances.active.insert(n);
            } else {
                w.appliances.active.remove(&n);
            }
            m.publish(n, &mut w.map);
            for p in &mut self.live {
                if p.active().is_some() {
                    m.notify(n, p);
                }
            }
        }
        Ok(())
    }
    pub(super) fn toggle_laundry(&mut self, n: usize) -> io::Result<()> {
        let s = self.world.appliances.sites[n].state;
        let next = if s.on {
            s.stop()
        } else {
            State {
                on: true,
                started: self.world.clock.age_seconds(),
                ..s
            }
        };
        self.write_machines(&[(n, next)])
    }
    pub(super) fn advance_machines(&mut self) -> io::Result<()> {
        let w = &self.world;
        let now = w.clock.age_seconds();
        let changes: Vec<_> = w
            .appliances
            .active
            .iter()
            .filter_map(|&n| {
                let m = &w.appliances.sites[n];
                let s = m.state;
                let elapsed = now - s.started;
                if !m.powered(w) || (m.kind.laundry() && elapsed >= 5400) {
                    return Some((n, s.stop()));
                }
                if s.seconds > 0 && elapsed >= s.seconds as u64 {
                    // An ordinary oven's alarm clears the timer without turning off the heat.
                    return Some((
                        n,
                        if m.kind == Kind::Microwave {
                            s.stop()
                        } else {
                            State { seconds: -1, ..s }
                        },
                    ));
                }
                None
            })
            .collect();
        self.write_machines(&changes)
    }
    pub(super) fn stove(&mut self, i: usize, f: &[u8]) -> io::Result<bool> {
        let w = &self.world;
        let (n, on, seconds, temp) = if f[2] == 198 {
            let Some((tile, seconds, temp)) = command(&f[3..]) else {
                return Ok(false);
            };
            let Some(&Some(n)) = w.appliances.ovens.get(&tile) else {
                return Ok(true);
            };
            (n, !w.appliances.sites[n].state.on, seconds, temp)
        } else {
            let int = |at: usize| i32::from_be_bytes(f[at..at + 4].try_into().unwrap());
            let site = ((int(3), int(7), int(11)), f[15]);
            let Some(&n) = w.appliances.by_site.get(&site) else {
                return Ok(true);
            };
            let temp = f32::from_bits(int(22) as u32);
            if f[16] != 1 || f[17] > 1 || temp != temp as i32 as f32 {
                return Ok(false);
            }
            (n, f[17] == 1, int(18), temp as i32)
        };
        let m = &w.appliances.sites[n];
        let p = &self.live[i];
        if m.kind.laundry() || !p.downloads.seen_power.contains_key(&Machine::key(n)) {
            return Ok(true);
        }
        if !m.access(n, w, p) || !m.kind.accepts(seconds, temp) || (on && !m.powered(w)) {
            self.live[i].notify(m.frame());
            return Ok(true);
        }
        let s = m.state;
        let next = s.cook(m.kind, on, seconds, temp, w.clock.age_seconds());
        if (next.on, next.seconds, next.temp) != (s.on, s.seconds, s.temp) {
            self.write_machines(&[(n, next)])?;
        }
        Ok(true)
    }
}
