//! Repeat fills keep each original draw immutable. The current period is
//! advanced even when the gate is closed or the picker produces no items.
use super::*;

const MAX_DRAWS: u32 = (1 << 19) - 1;
const MAX_WINDOW: u32 = 2 * 3_650_000 * 24 + 7;

#[derive(Default)]
pub(super) struct Schedule {
    pub(super) zones: BTreeMap<i32, (i32, bool)>,
    pub(super) pending: VecDeque<u16>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Progress {
    pub(super) draws: u32,
    pub(super) window: u32,
    pub(super) roots: usize,
}
impl Progress {
    // Control 39 originally left bits 27..31 unused above the nineteen
    // draw bits. Keep the previous image for counts through 255. Bit 31
    // marks the presence of a nonzero high nibble for larger inventories.
    fn decode(bits: i64) -> Option<Self> {
        let low = bits as u32;
        let value = Self {
            window: u32::try_from(bits >> 32).ok()?,
            draws: (low >> 8) & MAX_DRAWS,
            roots: ((low & 255) | ((low >> 19) & 0xf00)) as usize,
        };
        (value.window <= MAX_WINDOW && value.roots <= LIMIT && value.encode() == bits)
            .then_some(value)
    }
    pub(super) fn encode(self) -> i64 {
        let high = self.roots as i64 >> 8;
        (i64::from(self.window) << 32)
            | (i64::from(high != 0) << 31)
            | (high << 27)
            | (i64::from(self.draws) << 8)
            | (self.roots as i64 & 255)
    }
}
impl BoxSite {
    pub(super) fn checkpoint(&self) -> Control {
        let Control(_, xy, slot) = self.marker();
        Control(39, xy, slot)
    }
    pub(super) fn draw_key(&self, draw: u32) -> Control {
        if draw == 0 {
            return self.exploration();
        }
        let Control(_, xy, slot) = self.marker();
        Control(40, xy, ((draw << 13) as i32) | slot)
    }
    pub(super) fn progress(&self, c: &Controls) -> Option<Progress> {
        Progress::decode(c.get(self.checkpoint()).unwrap_or(0))
    }
    pub(super) fn mark_withdrawal(&self, w: &WorldHost<'_>) -> Option<(Control, i64)> {
        let rule = w.pack.picker.as_ref()?.respawn()?;
        let mut state = self.progress(&w.controls)?;
        state.window = state.window.max(rule.window(w.clock.food_time().1));
        state.roots = 0;
        Some((self.checkpoint(), state.encode()))
    }
}
impl loot::Respawn {
    fn window(self, age: f32) -> u32 {
        // GameTime.getWorldAgeHours excludes TimeSinceApo and rolls over
        // at 07:00. A chunk cannot respawn during the initial interval.
        let elapsed = age as u32 / self.interval;
        if elapsed == 0 {
            0
        } else {
            7 + elapsed * self.interval
        }
    }
}
impl Schedule {
    fn state(&self, c: &Controls, zone: i32) -> Option<(i32, bool)> {
        let &(seen, built) = self.zones.get(&zone)?;
        let Some(value) = c.get(Control(41, zone, 0)) else {
            return Some((seen, built));
        };
        let hour = i32::try_from(value >> 1).ok()?;
        let construction = value & 1 != 0;
        (hour >= seen && (hour == seen || hour <= MAX_WINDOW as i32) && (!built || construction))
            .then_some((hour, construction))
    }
    pub(super) fn restore(&self, sites: &[BoxSite], c: &Controls) -> io::Result<()> {
        let mut count = 0;
        for (Control(k, zone, slot), _) in c.entries() {
            if k == 39 {
                count += 1;
            } else if k == 41 && (slot != 0 || self.state(c, zone).is_none()) {
                return Err(invalid());
            }
        }
        let mut expected = 0;
        for site in sites {
            if c.get(site.checkpoint()).is_some() {
                expected += 1;
                if !site.rolled || site.zone.is_none() {
                    return Err(invalid());
                }
            }
        }
        if count != expected {
            return Err(invalid());
        }
        Ok(())
    }
}
impl WorldHost<'_> {
    // Client zone flags have no authority. A server-owned construction
    // action records the zone change in the same transaction as the boards.
    pub(in crate::server) fn built_zone(&self, tile: Tile) -> Option<(Control, i64)> {
        let picker = self.pack.picker.as_ref()?;
        if !picker.respawn()?.prevent_construction {
            return None;
        }
        let zone = picker.respawn_zone(tile)?.0;
        let (seen, built) = self.storage.respawn.state(&self.controls, zone)?;
        (!built).then_some((Control(41, zone, 0), (i64::from(seen) << 1) | 1))
    }
}
impl Host<'_> {
    fn observe_loot_zones(&mut self, hour: i32) -> io::Result<bool> {
        let w = &mut self.world;
        let picker = w.pack.picker.as_ref().ok_or_else(invalid)?;
        let mut visits = BTreeMap::new();
        for peer in &self.live {
            let Some((_, pos, _)) = w.viewer(peer) else {
                continue;
            };
            let Some((zone, _, _)) = picker.respawn_zone(pos.tile()) else {
                continue;
            };
            let Some((seen, built)) = w.storage.respawn.state(&w.controls, zone) else {
                continue;
            };
            if seen < hour {
                visits.insert(
                    Control(41, zone, 0),
                    (i64::from(hour) << 1) | i64::from(built),
                );
            }
        }
        Ok(visits.is_empty()
            || w.controls
                .try_set_many(w.app.store(), &visits.into_iter().collect::<Vec<_>>())?)
    }
    pub(in crate::server) fn advance_loot(&mut self) -> io::Result<()> {
        self.observe_cold_power()?;
        self.advance_spoilage()?;
        self.publish_food_changes();
        let Some(rule) = self.world.pack.picker.as_deref().and_then(Picker::respawn) else {
            return Ok(());
        };
        let age = self.world.clock.food_time().1;
        if rule.seen_hours != 0 && !self.observe_loot_zones(age as i32)? {
            // With no durable visibility record, defer the entire cycle.
            return Ok(());
        }
        let window = rule.window(age);
        if window == 0 {
            return Ok(());
        }
        // Rotate through looted sites, including cold ones, with bounded
        // work. A newly delivered page catches up only to the latest period.
        let count = self.world.storage.respawn.pending.len().min(1024);
        let mut budget = 8;
        for _ in 0..count {
            let key = self
                .world
                .storage
                .respawn
                .pending
                .pop_front()
                .ok_or_else(invalid)?;
            if self.check_refill(key, rule, age, window)? {
                budget -= 1;
            }
            if self.world.storage.site(key).is_some_and(|s| s.looted) {
                self.world.storage.respawn.pending.push_back(key);
            }
            if budget == 0 {
                break;
            }
        }
        Ok(())
    }
    fn check_refill(
        &mut self,
        key: u16,
        rule: loot::Respawn,
        age: f32,
        window: u32,
    ) -> io::Result<bool> {
        let w = &mut self.world;
        let site = w.storage.site(key).ok_or_else(invalid)?;
        let mut progress = site.progress(&w.controls).ok_or_else(invalid)?;
        if !site.looted || progress.window >= window {
            return Ok(false);
        }
        let coord = (site.tile.0 / 8, site.tile.1 / 8);
        if !self
            .live
            .iter()
            .any(|p| p.active().is_some() && p.downloads.received_chunk(coord))
            || self.live.iter().any(|p| p.transactions.touches_site(key))
        {
            return Ok(false);
        }
        let zone = site.zone.ok_or_else(invalid)?;
        let (seen, built) = w
            .storage
            .respawn
            .state(&w.controls, zone)
            .ok_or_else(invalid)?;
        progress.window = window;
        if site.items.len() >= rule.max_items
            || rule.prevent_construction && built
            || rule.seen_hours > 0 && age - seen as f32 <= rule.seen_hours as f32
            || progress.draws == MAX_DRAWS
        {
            w.controls
                .try_set_many(w.app.store(), &[(site.checkpoint(), progress.encode())])?;
        } else {
            progress.draws += 1;
            self.fill_site(key, Some(progress))?;
        }
        Ok(true)
    }
}
