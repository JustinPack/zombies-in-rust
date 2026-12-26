//! ForageItemFound (29). A discovery report is accepted only when it names
//! an authoritative wild-food item and arrives on a live, healthy actor.
//! Unknown items are denied rather than granting a client-named resource.
use super::*;
use super::network_frame::{ConnectionPlayer, PacketOutcome};

#[derive(Default)]
pub(super) struct State {
    pub last_at: u64,
    pub last_item: Option<String>,
}

impl Host<'_> {
    pub(super) fn forage_found(&mut self, i: usize, body: &[u8], ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else { return Ok(PacketOutcome::Denied); };
        if self.world.viewer(&self.live[i]).is_none() { return Ok(PacketOutcome::Stale); }
        let mut rest = body;
        let Some(actor) = ConnectionPlayer::parse(&self.live[i], &mut rest) else {
            return Ok(PacketOutcome::Malformed);
        };
        if actor.player() != id { return Ok(PacketOutcome::Denied); }
        let Some((raw, tail)) = rest.split_at_checked(2) else { return Ok(PacketOutcome::Malformed); };
        let n = usize::from(u16::from_be_bytes(raw.try_into().unwrap()));
        if n == 0 || n > 128 { return Ok(PacketOutcome::Malformed); }
        let Some((name_bytes, tail)) = tail.split_at_checked(n) else { return Ok(PacketOutcome::Malformed); };
        let Ok(name) = std::str::from_utf8(name_bytes) else { return Ok(PacketOutcome::Malformed); };
        if name.chars().any(char::is_control) { return Ok(PacketOutcome::Malformed); }
        let Some((amount_raw, tail)) = tail.split_at_checked(4) else { return Ok(PacketOutcome::Malformed); };
        if !tail.is_empty() { return Ok(PacketOutcome::Malformed); }
        let amount = f32::from_be_bytes(amount_raw.try_into().unwrap());
        if !amount.is_finite() || !(0.0..=100.0).contains(&amount) {
            return Ok(PacketOutcome::Malformed);
        }
        if self.live[i].overflow || self.live[i].out.len() >= MAX_NOTIFICATIONS / 2 {
            return Ok(PacketOutcome::Stale);
        }
        if !self.survival.summary(id.owner).is_some_and(|(_, hp)| hp > 0.) {
            return Ok(PacketOutcome::Denied);
        }
        // Authoritative forage catalogue: the baked wild-food pair. A
        // client cannot name an arbitrary item to grant itself.
        let Some((berry, mushroom)) = self.world.pack.assets.wild_food() else {
            return Ok(PacketOutcome::Stale);
        };
        let known = name.eq_ignore_ascii_case(berry) || name.eq_ignore_ascii_case(mushroom);
        if !known { return Ok(PacketOutcome::Denied); }
        if ms.saturating_sub(self.live[i].forage.last_at) < 250 {
            return Ok(PacketOutcome::Stale);
        }
        let peer = &mut self.live[i];
        peer.forage.last_at = ms;
        peer.forage.last_item = Some(name.to_owned());
        Ok(PacketOutcome::Accepted)
    }
}
