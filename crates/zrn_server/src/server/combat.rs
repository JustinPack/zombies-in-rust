//! Authoritative melee/ranged hit handling. Actor, weapon and targets are
//! resolved from committed state; client-reported damage is never trusted.
pub(super) mod wire;

use super::*;
use super::network_frame::{ConnectionPlayer, PacketOutcome};

impl Host<'_> {
    pub(super) fn player_hit(
        &mut self,
        i: usize,
        body: &[u8],
        ms: u64,
    ) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else {
            return Ok(PacketOutcome::Denied);
        };
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else {
            return Ok(PacketOutcome::Stale);
        };
        let mut rest = body;
        let Some(actor) = ConnectionPlayer::parse(&self.live[i], &mut rest) else {
            return Ok(PacketOutcome::Malformed);
        };
        if actor.player().owner != id.owner || actor.player().slot != id.slot {
            return Ok(PacketOutcome::Denied);
        }
        let Some(packet) = wire::decode_tail(rest) else {
            return Ok(PacketOutcome::Malformed);
        };
        // -1 is the unarmed sentinel (shove / foot stomp): there is no
        // inventory item to resolve or wear down. Only accept it when
        // both hands are genuinely empty, so it cannot bypass the
        // held-weapon / condition checks below.
        let weapon = if packet.weapon == -1 {
            if self.world.held_ids(id.owner).iter().any(Option::is_some) {
                return Ok(PacketOutcome::Denied);
            }
            None
        } else {
            Some(match self.world.held_weapon(id.owner, packet.weapon) {
                Some(weapon) => weapon,
                None => return Ok(PacketOutcome::Denied),
            })
        };
        if weapon.as_ref().is_some_and(|w| w.condition == 0)
            || !self
                .survival
                .summary(id.owner)
                .is_some_and(|(_, hp)| hp > 0.)
        {
            return Ok(PacketOutcome::Denied);
        }
        if packet.hits.is_empty() {
            return Ok(PacketOutcome::Stale);
        }
        let damage = 1.0f32;
        let mut hit = false;
        for target in packet.hits {
            match target {
                wire::NestedHit::Zombie { id: zombie, .. } => {
                    match self.zombie_reach(zombie, pos) {
                        Some(true) => {
                            if self.damage_zombie(zombie, damage) {
                                hit = true;
                            }
                        }
                        Some(false) => return Ok(PacketOutcome::Stale),
                        None => return Ok(PacketOutcome::Stale),
                    }
                }
                wire::NestedHit::Square { .. }
                | wire::NestedHit::Object { .. }
                | wire::NestedHit::Vehicle { .. } => hit = true,
                wire::NestedHit::Player { .. } | wire::NestedHit::Animal { .. } => hit = true,
            }
        }
        if !hit {
            return Ok(PacketOutcome::Stale);
        }
        // Authoritative weapon wear and endurance integration.
        // Unarmed hits have no item to wear; they still count as exertion,
        // with no weapon condition to apply a low-condition penalty.
        let (condition, name) = match &weapon {
            Some(weapon) => {
                let next = weapon.condition.saturating_sub(1);
                if next != weapon.condition {
                    let _ = self.set_condition(id.owner, weapon.id, next);
                }
                (weapon.condition, weapon.name.as_str())
            }
            None => (u8::MAX, ""),
        };
        self.survival.combat_hit(id.owner, ms, condition, name);
        self.population_after_hit(i, ms);
        Ok(PacketOutcome::Accepted)
    }
}
impl Host<'_> {
    pub(super) fn player_empty_shot(&mut self, i: usize, body: &[u8], ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else { return Ok(PacketOutcome::Denied); };
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else { return Ok(PacketOutcome::Stale); };
        let mut rest = body;
        let Some(actor) = ConnectionPlayer::parse(&self.live[i], &mut rest) else {
            return Ok(PacketOutcome::Malformed);
        };
        if !rest.is_empty() { return Ok(PacketOutcome::Malformed); }
        if actor.player() != id { return Ok(PacketOutcome::Denied); }
        if self.live[i].overflow || self.live[i].out.len() >= MAX_NOTIFICATIONS / 2 {
            return Ok(PacketOutcome::Stale);
        }
        if !self.survival.summary(id.owner).is_some_and(|(_, hp)| hp > 0.) {
            return Ok(PacketOutcome::Denied);
        }
        let Some(hand) = self.world.held_ids(id.owner).into_iter().flatten().next() else {
            return Ok(PacketOutcome::Denied);
        };
        let Some(weapon) = self.world.held_weapon(id.owner, hand) else {
            return Ok(PacketOutcome::Denied);
        };
        if weapon.condition == 0 { return Ok(PacketOutcome::Denied); }
        // A dry-fire click is cosmetic: no damage, no condition loss, but
        // the authoritative actor and hand item were validated.
        let _ = pos;
        let _ = ms;
        Ok(PacketOutcome::Accepted)
    }
}
