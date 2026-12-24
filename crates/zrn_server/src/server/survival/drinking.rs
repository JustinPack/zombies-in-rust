//! The single bottle-use action and general fluid action have distinct
//! thirst rules. The admitted non-alcoholic drink supplies all effects.
use super::*;

impl Vitals {
    pub(super) fn drinking_frame(&self, online: i16, bottle: bool) -> Vec<u8> {
        let mut mask = 1u32 << THIRST;
        if !bottle {
            // Boredom, endurance, fatigue, hunger, intoxication and stress.
            for index in [1, 3, 4, 7, 9, 17] {
                mask |= 1 << index;
            }
        }
        let mut f = crate::server::network_frame::PacketKind::SyncPlayerStats.start_packet();
        f.extend(online.to_be_bytes());
        f.extend(mask.to_be_bytes());
        for (index, value) in self.stats.iter().enumerate() {
            if mask & (1 << index) != 0 {
                f.extend(value.to_be_bytes());
            }
        }
        f
    }
}
impl Simulation {
    pub(in crate::server) fn auto_water(&self, owner: OwnerId, link: Connection) -> Option<u32> {
        let life = self.lives.get(&owner)?;
        let thirst = life.vitals.stats[THIRST];
        (life.link == link
            && life.auto_drink
            && !life.pose.asleep()
            && life.vitals.overall() > 0.
            && life.strike.is_none()
            && thirst > 0.1)
            .then_some((thirst * 2000.).round() as u32)
    }
    pub(in crate::server) fn prepare_water<'a>(
        &'a mut self,
        who: Identity,
        body: &mut [u8],
        ml: u32,
        bottle: bool,
        drink: crate::server::inventory::Beverage,
    ) -> Option<impl FnOnce(&mut Peer) + use<'a>> {
        let life = self.lives.get_mut(&who.owner)?;
        let mut vitals = life.vitals.clone();
        if ml == 0
            || vitals.overall() <= 0.
            || life.strike.is_some()
            || bottle && (drink.name != "Water" || ml > 120 || vitals.stats[THIRST] <= 0.)
        {
            return None;
        }
        if bottle || drink.name == "Water" {
            let amount = if bottle { 0.1 } else { ml as f32 / 2000. };
            vitals.stats[THIRST] = (vitals.stats[THIRST] - amount).max(0.);
        } else {
            vitals.drink_beverage(drink, ml);
        }
        if !vitals.valid() { return None; }
        life.layout.project(body, &vitals);
        let frame = vitals.drinking_frame(who.online(), bottle);
        Some(move |peer: &mut Peer| {
            life.vitals = vitals;
            peer.notify(frame);
        })
    }
}
