//! Burn time is an interval, not a per-minute write to every lamp. Supply
//! changes settle the running interval; only energized bulbs get hourly rolls.
use super::*;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Life {
    burned: u64,
    since: Option<u64>,
}
const MASK: u64 = (1 << 30) - 1;
impl Life {
    pub(super) fn value(self) -> i64 {
        ((self.since.map_or(0, |v| v + 1) << 30) | self.burned) as i64
    }
    fn decode(n: i64, now: u64) -> io::Result<Self> {
        let since = ((n as u64) >> 30).checked_sub(1);
        if n < 0 || since.is_some_and(|v| v > now) {
            return Err(invalid());
        }
        Ok(Self {
            since,
            burned: n as u64 & MASK,
        })
    }
    pub(super) fn pause(self, now: u64) -> Self {
        let elapsed = self.since.map_or(0, |start| now.saturating_sub(start));
        Self {
            burned: (self.burned + elapsed).min(MASK),
            since: None,
        }
    }
    pub(super) fn update(mut self, now: u64, powered: bool) -> Self {
        if !powered {
            return self.pause(now);
        }
        self.since.get_or_insert(now);
        self
    }
}
impl Lamp {
    pub(super) fn burning(&self, s: State, power: &power::Power, clock: &clock::Clock) -> bool {
        clock.bulb_life() > 0.
            && s.on
            && self.bulb != Some(-1)
            && if s.battery {
                s.installed && s.charge != 0
            } else {
                power.switch_supply_at(self.xy, self.z, clock.grid())
            }
    }
    fn fails(&self, minute: u64, multiplier: u64) -> bool {
        let threshold = self.life.pause(minute).burned / 10000;
        if threshold == 0 {
            return false;
        }
        // Physical site and world hour, never hash-map order or a process seed.
        let Control(_, xy, slot) = self.socket(21);
        let mut data = [0; 16];
        data[..4].copy_from_slice(&xy.to_be_bytes());
        data[4..8].copy_from_slice(&slot.to_be_bytes());
        data[8..].copy_from_slice(&(minute / 60).to_be_bytes());
        let hash = ring::digest::digest(&ring::digest::SHA256, &data);
        u64::from_be_bytes(hash.as_ref()[..8].try_into().unwrap()) % multiplier < threshold
    }
}
impl Host<'_> {
    pub(in crate::server) fn start_bulbs(&mut self) -> io::Result<()> {
        let w = &mut self.world;
        let now = w.clock.age_minutes();
        for (&key, l) in &mut w.lamps.sites {
            let powered = l.burning(l.state, &w.power, &w.clock);
            l.life = if let Some(n) = w.controls.get(l.socket(21)) {
                Life::decode(n, now)?
            } else {
                let grid = w.power.switch_supply_at(l.xy, l.z, true);
                Life {
                    burned: if grid {
                        w.clock.grid_minutes().min(MASK)
                    } else {
                        0
                    },
                    since: powered.then_some(now),
                }
            };
            if l.life.since.is_some() {
                w.lamps.burning.insert(key);
            }
        }
        w.lamps.hour = w.clock.age_hours();
        w.lamps.supply_dirty = true;
        self.bulb_intervals()
    }
    pub(super) fn bulb_intervals(&mut self) -> io::Result<()> {
        let w = &mut self.world;
        let now = w.clock.age_minutes();
        let hour = w.clock.age_hours();
        if w.lamps.supply_dirty || w.lamps.grid != w.clock.grid() {
            let mut resets = Vec::new();
            for (&key, l) in &w.lamps.sites {
                let life = l.life.update(now, l.burning(l.state, &w.power, &w.clock));
                if life != l.life {
                    resets.push((key, life));
                }
            }
            if !resets.is_empty() {
                let changes: Vec<_> = resets
                    .iter()
                    .map(|(key, life)| (w.lamps.sites[key].socket(21), life.value()))
                    .collect();
                w.clock.save(w.app.store())?;
                w.controls.set_many(w.app.store(), &changes)?;
                for (key, life) in resets {
                    w.lamps.sites.get_mut(&key).unwrap().life = life;
                    if life.since.is_some() {
                        w.lamps.burning.insert(key);
                    } else {
                        w.lamps.burning.remove(&key);
                    }
                }
            }
            w.lamps.supply_dirty = false;
            w.lamps.grid = w.clock.grid();
        }
        if w.lamps.hour == hour {
            return Ok(());
        }
        let multiplier = (w.clock.bulb_life() * 1000.).max(1.) as u64;
        let failed: Vec<_> = w
            .lamps
            .burning
            .iter()
            .copied()
            .filter(|k| w.lamps.sites[k].fails(now, multiplier))
            .collect();
        if !failed.is_empty() {
            let count = Control(22, 0, 0);
            let mut changes = vec![(
                count,
                w.controls.get(count).unwrap_or(0) + failed.len() as i64,
            )];
            for &key in &failed {
                let l = &w.lamps.sites[&key];
                if l.tint.is_some() {
                    let old = l.colored_source(&w.controls)?;
                    changes.extend([(l.socket(114), 0), (Control(113, old, 0), l.bulb_link(-1))]);
                }
                let state = State {
                    on: false,
                    minute: now,
                    ..l.state.drain(now)
                };
                changes.extend([
                    (l.control(), state.value()),
                    (l.socket(19), -1),
                    (l.socket(21), 0),
                ]);
            }
            w.clock.save(w.app.store())?;
            w.controls.set_many(w.app.store(), &changes)?;
            for key in failed {
                let l = w.lamps.sites.get_mut(&key).unwrap();
                l.state = State {
                    on: false,
                    minute: now,
                    ..l.state.drain(now)
                };
                l.bulb = Some(-1);
                l.tint = None;
                l.life = Life::default();
                l.changes += 1;
                w.lamps.burning.remove(&key);
                w.lamps.draining.remove(&key);
                l.publish(&mut w.map);
                for peer in &mut self.live {
                    if peer.active().is_some() {
                        l.notify(peer, false);
                    }
                }
            }
        }
        w.lamps.hour = hour;
        Ok(())
    }
}
