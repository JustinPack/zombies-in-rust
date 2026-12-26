//! ChangeSafety (23). Safety transitions are server-owned: the client
//! supplies a proposed state, the host validates the actor, enforces the
//! non-PvP policy and its own cooldown, stages the transition and publishes
//! the authoritative values.
use super::*;
use super::network_frame::{PacketOutcome, PacketKind};

#[derive(Default)]
pub(super) struct State {
    pub enabled: bool,
    pub last: bool,
    pub cooldown: f32,
    pub toggle: f32,
    pub last_at: Option<u64>,
}

impl Host<'_> {
    pub(super) fn change_safety(&mut self, i: usize, body: &[u8], ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else { return Ok(PacketOutcome::Denied); };
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else { return Ok(PacketOutcome::Stale); };
        let [hi, lo, enabled, last, c0, c1, c2, c3, t0, t1, t2, t3] = body else {
            return Ok(PacketOutcome::Malformed);
        };
        let slot = i16::from_be_bytes([*hi, *lo]);
        if slot != 0 && slot != i16::from(id.slot) { return Ok(PacketOutcome::Denied); }
        if !matches!(*enabled, 0 | 1) || !matches!(*last, 0 | 1) {
            return Ok(PacketOutcome::Malformed);
        }
        let cooldown = f32::from_be_bytes([*c0, *c1, *c2, *c3]);
        let toggle = f32::from_be_bytes([*t0, *t1, *t2, *t3]);
        if !cooldown.is_finite() || !toggle.is_finite()
            || !(0.0..=3600.0).contains(&cooldown) || !(0.0..=3600.0).contains(&toggle)
        {
            return Ok(PacketOutcome::Malformed);
        }
        let peer = &self.live[i];
        if peer.overflow || peer.out.len() >= MAX_NOTIFICATIONS / 2 {
            return Ok(PacketOutcome::Stale);
        }
        if !self.survival.summary(id.owner).is_some_and(|(_, hp)| hp > 0.) {
            return Ok(PacketOutcome::Denied);
        }
        // The host owns the transition clock; a repeated packet in the
        // same window is stale, not a malformed frame.
        if peer.safety.last_at.is_some_and(|at| ms.saturating_sub(at) < 500) {
            return Ok(PacketOutcome::Stale);
        }
        let next = *enabled != 0;
        if next == peer.safety.enabled && peer.safety.last == (*last != 0) {
            return Ok(PacketOutcome::Stale);
        }
        // Non-PvP zones keep safety enabled; a client cannot opt out.
        if self.world.peace_zones.contains(pos.tile()) && !next {
            return Ok(PacketOutcome::Denied);
        }
        let peer = &mut self.live[i];
        peer.safety.last = peer.safety.enabled;
        peer.safety.enabled = next;
        peer.safety.cooldown = 0.0;
        peer.safety.toggle = 0.0;
        peer.safety.last_at = Some(ms);
        let mut frame = PacketKind::ChangeSafety.start_packet();
        frame.extend(id.online().to_be_bytes());
        frame.push(u8::from(peer.safety.enabled));
        frame.push(u8::from(peer.safety.last));
        frame.extend(peer.safety.cooldown.to_be_bytes());
        frame.extend(peer.safety.toggle.to_be_bytes());
        for (j, other) in self.live.iter_mut().enumerate() {
            if j == i || other.active().is_none() || other.out.len() >= MAX_NOTIFICATIONS / 2 {
                continue;
            }
            if let Some((_, other_pos, width)) = self.world.viewer(other)
                && pos.relevant(other_pos, width)
            {
                other.notify(frame.clone());
            }
        }
        self.live[i].notify(frame);
        Ok(PacketOutcome::Accepted)
    }
}
