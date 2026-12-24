//! A carried item's mass is independent of the player making the next
//! transfer. An organized player's completed deposit can leave a cabinet
//! above its nominal limit after logout or a change of actor.
use super::*;

fn item_definition<'a>(
    defs: &'a Definitions,
    item: &Stored,
) -> Option<&'a definitions::Definition> {
    let registry = u16::from_be_bytes(item.group.get(8..10)?.try_into().ok()?);
    defs.loot_definition(registry)
}

pub(super) fn seated_pickup(defs: &Definitions, item: &Stored) -> bool {
    item_definition(defs, item).is_none_or(|d| {
        !d.tags.iter().any(|t| t == "base:heavyitem")
            && !d.name.eq_ignore_ascii_case("CorpseMale")
            && !d.name.eq_ignore_ascii_case("CorpseFemale")
    })
}

pub(in crate::server) fn adjusted(cap: u16, organizing: i8) -> u32 {
    let units = match organizing {
        1 => (f32::from(cap) * 1.3).max(f32::from(cap + 1)) as u16,
        -1 => (f32::from(cap) * 0.7).max(1.) as u16,
        _ => cap,
    };
    u32::from(units) * 1000
}

impl BoxSite {
    pub(super) fn accepts_deposit(&self, pack: &Prepared, item: &Stored) -> bool {
        let definition = item_definition(&pack.items, item);
        let tagged = |tag: &str| definition.is_some_and(|d| d.tags.iter().any(|v| v == tag));
        if self.clothing_rack
            && !definition.is_some_and(|d| matches!(d.family, "clothing" | "alarmclockclothing"))
            && !tagged("base:fitsclothingrack")
        {
            return false;
        }
        // Consult the server's original sprite, including when the
        // current overlay or a VM copy has a different display name.
        if let Some((_, props)) = self.sprite_id
            .and_then(|id| pack.picker.as_ref()?.script_tile(id))
        {
            let property = |key: &str| props.iter().rev()
                .find(|(name, _)| name == key).map(|(_, value)| value.as_str());
            if property("CustomName") == Some("Toaster") && !tagged("base:fitstoaster")
                || matches!(property("GroupName"), Some("Coffee" | "Espresso"))
                    && !tagged("base:coffeemaker")
            {
                return false;
            }
        }
        self.corpse.is_none() || !definition.is_some_and(|d| d.name.contains("Corpse"))
    }

    pub(super) fn effective_limit(&self, organizing: i8) -> u64 {
        let cap = self
            .capacity
            .min(if self.vehicle.is_some() { 1000 } else { 100 });
        u64::from(adjusted(
            cap,
            if self.corpse.is_none() { organizing } else { 0 },
        ))
    }

    pub(super) fn single_seat_load(&self, contents: &BTreeMap<i32, Stored>) -> bool {
        self.vehicle.as_ref().and_then(cargo::Compartment::seat_index).is_some()
            && contents.len() == 1
            // Compare after hundredth correction for the empty-seat rule.
            && contents.values().next().is_some_and(|item| item.weight() <= 50_004)
    }

    pub(super) fn receiving_limit(
        &self,
        fleet: &crate::server::fleet::Fleet,
        organizing: i8,
        held: transfer::Space,
        contents: &BTreeMap<i32, Stored>,
    ) -> Option<(u64, bool)> {
        let Some(part) = &self.vehicle else {
            return Some((self.effective_limit(organizing), false));
        };
        let Some(index) = part.seat_index() else {
            return Some((self.effective_limit(organizing), false));
        };
        if fleet.seat_occupied(part.id, index)? {
            return Some((u64::from(adjusted(self.capacity / 4, organizing)), false));
        }
        let empty = self.items.is_empty() && held.count == 0 && held.weight == 0;
        Some((
            self.effective_limit(organizing),
            empty && self.single_seat_load(contents),
        ))
    }

    fn excess_key(&self) -> Control {
        let Control(_, xy, slot) = self.marker();
        Control(79, xy, slot)
    }

    // Persist the exact amount above the saved source limit, never the
    // actor's larger theoretical allowance. Withdrawals and automated food
    // changes can reduce this amount but cannot grant extra capacity.
    pub(super) fn excess_edit(
        &self,
        c: &Controls,
        contents: &BTreeMap<i32, Stored>,
        authorized_increase: bool,
    ) -> Option<Option<(Control, i64)>> {
        let key = self.excess_key();
        let prior = c.get(key).unwrap_or(0);
        let total = contents.values().map(Stored::weight).sum::<u64>();
        let excess = total.saturating_sub(u64::from(self.capacity) * 1000) as i64;
        if excess == prior {
            return Some(None);
        }
        if excess > prior && !authorized_increase {
            // A fully preserved source may already be over its saved
            // limit. Allow only a reduction of that original load.
            return (prior == 0
                && total < self.items.values().map(Stored::weight).sum::<u64>()
                && contents.values().all(|item| c.get(item.control).is_none()))
            .then_some(None);
        }
        (excess == 0 || total <= self.effective_limit(1) || self.single_seat_load(contents))
            .then_some(Some((key, excess)))
    }

    // Recovery inserts roots one at a time. Only the completed inventory
    // must equal its recorded excess exactly.
    pub(super) fn fits_recovery(&self, c: &Controls) -> bool {
        let Some(n) = c.get(self.excess_key()) else {
            return self.fits(0)
                || self.single_seat_load(&self.items)
                    && self
                        .items
                        .values()
                        .all(|item| c.get(item.control).is_none());
        };
        let Ok(extra) = u64::try_from(n) else {
            return false;
        };
        let limit = u64::from(self.capacity) * 1000 + extra;
        self.items.len() <= LIMIT
            && (limit <= self.effective_limit(1)
                || limit <= 50_004
                    && self
                        .vehicle
                        .as_ref()
                        .is_some_and(|v| v.seat_index().is_some())
                    && self.items.len() <= 1)
            && self.items.values().map(Stored::weight).sum::<u64>() <= limit
    }

    pub(super) fn validate_excess(&self, c: &Controls) -> io::Result<()> {
        let key = self.excess_key();
        let Some(saved) = c.get(key) else {
            return Ok(());
        };
        let nominal = u64::from(self.capacity) * 1000;
        let mass = self.items.values().map(Stored::weight).sum::<u64>();
        // A deposit into an existing bag in a vehicle changes that bag
        // without adding or removing a direct compartment member.
        let edited_vehicle_bag = self.vehicle.is_some()
            && self
                .items
                .iter()
                .any(|(&id, item)| item.bag.is_some() && c.get(bags::marker(id)) == Some(1));
        if !self.writable()
            || self.corpse.is_some()
            || self.effective_limit(1) <= nominal
            || saved == 0 && c.revision(key) < 2
            || saved != mass.saturating_sub(nominal) as i64
            || !self.fits_recovery(c)
            || c.get(self.marker()).is_none()
                && c.get(self.deposits()).is_none()
                && !edited_vehicle_bag
        {
            return Err(invalid());
        }
        Ok(())
    }
}
