//! The two Lua constructors select different thirst rules. Both operate
//! on a direct, already-delivered root. Automatic and bottle drinking
//! admit only water. Fluid actions use a server-bound single ingredient.
use super::*;

pub(super) fn parse_drink(tx: u8, online: i16, mut b: &[u8], care: Care) -> Option<Request> {
    b = b
        .strip_prefix(b"\0\0\0\x03\x01\0\x09character\x08")?
        .strip_prefix(&online.to_be_bytes())?
        .strip_prefix(b"\0\x01\0\x04item\x06\x07\0\0")?;
    let item = i32::try_from(stock::int(&mut b)?).ok()?;
    b = if care == Care::Bottle {
        b.strip_prefix(b"\x01\0\x04uses")?
    } else {
        b.strip_prefix(b"\x01\0\x0apercentage")?
    };
    let amount = match b.split_first()? {
        (2, bytes) => f64::from_be_bytes(bytes.try_into().ok()?),
        (0, bytes) => f64::from(i32::from_be_bytes(bytes.try_into().ok()?)),
        _ => return None,
    };
    let care = match amount {
        // The stock thirst menu passes a ratio at most one. The constructor
        // promotes smaller ratios to one use before saving its arguments.
        1. if care == Care::Bottle => Care::Bottle,
        _ if care == Care::Bottle => return None,
        1. => Care::Fluid(1),
        0.5 => Care::Fluid(2),
        0.25 => Care::Fluid(4),
        _ => return None,
    };
    (item > 0).then_some(Request {
        tx,
        care,
        patient: online,
        item,
        part: 17,
    })
}

impl Host<'_> {
    pub(super) fn drink_amount(&self, who: Identity, r: Request) -> Option<(u32, u64)> {
        let w = &self.world;
        let (_, drink, ml) = water::drinkable(w, who, r.item)?;
        match r.care {
            Care::Bottle if drink.name == "Water" => Some((ml.min(120), 120)),
            Care::Fluid(divisor @ (1 | 2 | 4)) => {
                let state = w
                    .pack
                    .items
                    .describe(&w.storage.materials[&r.item].group[8..])?;
                let capacity = (state.fluid?.capacity * 1000.).round() as u32;
                let n = u32::from(divisor);
                if n > 1 && u64::from(ml) * u64::from(n) < u64::from(capacity) {
                    return None;
                }
                let target = ml.div_ceil(n);
                Some((target, state.definition.drink_ticks(drink, target)))
            }
            _ => None,
        }
    }
    pub(super) fn drink_event(
        &mut self,
        i: usize,
        ms: u64,
        mut work: Work,
    ) -> io::Result<Option<bool>> {
        let due = work.due.ok_or_else(invalid)?;
        let complete = ms >= due;
        let bottle = work.request.care == Care::Bottle;
        let id = work.request.item;
        // Charge only the newly earned fraction. Repeated ticks and stalled
        // queues cannot double-charge or move the cursor before the CAS.
        let earned = if complete {
            work.target_ml
        } else {
            let elapsed = ms.saturating_sub(due.saturating_sub(work.duration));
            (u128::from(work.target_ml) * u128::from(elapsed) / u128::from(work.duration)) as u32
        };
        if earned > work.taken_ml {
            if !self.take_water(i, id, earned - work.taken_ml, bottle)? {
                return Ok(Some(false));
            }
            work.taken_ml = earned;
            let ledger = work.binding.drink_ledger;
            work.binding.revisions[6] = self.world.controls.revision(Control(54, id, ledger));
            work.binding.revisions[7] = self.world.controls.revision(Control(55, id, ledger));
        }
        if complete {
            Ok(Some(true))
        } else {
            work.next_event = ms.saturating_add(100);
            self.live[i].treatment.pending = Some(work);
            Ok(None)
        }
    }
    pub(super) fn auto_drink(&mut self, i: usize, ms: u64) -> io::Result<()> {
        let p = &mut self.live[i];
        let Some(who) = p.active() else { return Ok(()) };
        if ms < p.treatment.next_auto
            || self.world.inventory.is_some()
            || p.overflow
            || p.out.len() + 4 > MAX_NOTIFICATIONS
            || p.transactions.busy()
            || p.consolidation.busy()
            || p.treatment.pending.is_some()
            || p.climb.is_some()
            || self.trade.active_for(p.link)
            || self.fleet.occupied(p.link).is_some()
            || !meals::delivered(p)
        {
            return Ok(());
        }
        p.treatment.next_auto = ms.saturating_add(1000);
        let Some(wanted) = self.survival.auto_water(who.owner, p.link) else {
            return Ok(());
        };
        let Some((id, ml)) = p.known_keys.iter().find_map(|&id| {
            let ml = water::available_ml(&self.world, who, id)?;
            Some((id, ml.min(wanted)))
        }) else {
            return Ok(());
        };
        self.take_water(i, id, ml, false)?;
        Ok(())
    }
    fn take_water(&mut self, i: usize, id: i32, ml: u32, bottle: bool) -> io::Result<bool> {
        let peer = &mut self.live[i];
        let who = peer.active().ok_or_else(invalid)?;
        let w = &mut self.world;
        let Some((change, drink)) = water::stage_intake(w, who, id, ml) else {
            return Ok(false);
        };
        let profile = w
            .records
            .get_mut(&who.owner)
            .and_then(|r| r.profile.as_mut())
            .ok_or_else(invalid)?;
        let mut body = profile.body.clone();
        let Some(publish) = self.survival.prepare_water(who, &mut body, ml, bottle, drink) else {
            return Ok(false);
        };
        // stage_intake already preflighted the exact final inventory and
        // hands. Nutrition, the food timer and stats occupy fixed offsets.
        if !w.controls.try_set_with_character(
            w.app.store(),
            &change.edits,
            Some((who.owner, &profile.body, &body)),
        )? {
            return Ok(false);
        }
        profile.body = body;
        w.storage.materials.insert(id, change.item);
        publish(peer);
        peer.notify(change.frame);
        if change.held {
            let equipment = w.material_equipment(who);
            self.broadcast(i, &equipment);
        }
        Ok(true)
    }
}
