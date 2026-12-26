//! HumanVisual (16) and SyncVisuals (18). Client appearance reports are
//! structurally validated and rebound to the authoritative online identity
//! before replication; they never rewrite the saved profile by length guess.
use super::*;
use super::network_frame::{ConnectionPlayer, PacketOutcome};

impl Host<'_> {
    pub(super) fn human_visual(&mut self, i: usize, body: &[u8], _ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else { return Ok(PacketOutcome::Denied); };
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else { return Ok(PacketOutcome::Stale); };
        let mut rest = body;
        let Some(actor) = ConnectionPlayer::parse(&self.live[i], &mut rest) else {
            return Ok(PacketOutcome::Malformed);
        };
        if actor.player() != id { return Ok(PacketOutcome::Denied); }
        if !starter::valid_human_visual(rest) { return Ok(PacketOutcome::Malformed); }
        let Some(profile) = self.world.records[&id.owner].profile.as_ref() else {
            return Ok(PacketOutcome::Stale);
        };
        let Some(range) = starter::human_visual_range(&profile.body) else {
            return Ok(PacketOutcome::Denied);
        };
        // The server owns the profile layout. Accept only a same-size,
        // structurally valid appearance image; stage it in the record.
        if rest.len() != range.len() { return Ok(PacketOutcome::Denied); }
        if self.live[i].overflow || self.live[i].out.len() >= MAX_NOTIFICATIONS / 2 {
            return Ok(PacketOutcome::Stale);
        }
        if &profile.body[range.clone()] != rest {
            let owner = id.owner;
            if let Some(record) = self.world.records.get_mut(&owner)
                && let Some(profile) = record.profile.as_mut()
            {
                profile.body[range].copy_from_slice(rest);
            }
            let mut frame = crate::server::network_frame::PacketKind::HumanVisual.start_packet();
            ConnectionPlayer::write(id, &mut frame);
            frame.extend_from_slice(rest);
            for (j, peer) in self.live.iter_mut().enumerate() {
                if j == i || peer.active().is_none() || peer.out.len() >= MAX_NOTIFICATIONS / 2 {
                    continue;
                }
                if let Some((_, other, width)) = self.world.viewer(peer)
                    && pos.relevant(other, width)
                {
                    peer.notify(frame.clone());
                }
            }
        }
        Ok(PacketOutcome::Accepted)
    }

    pub(super) fn sync_visuals(&mut self, i: usize, body: &[u8], _ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else { return Ok(PacketOutcome::Denied); };
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else { return Ok(PacketOutcome::Stale); };
        let mut rest = body;
        let Some(actor) = ConnectionPlayer::parse(&self.live[i], &mut rest) else {
            return Ok(PacketOutcome::Malformed);
        };
        if actor.player() != id { return Ok(PacketOutcome::Denied); }
        let Some(count) = visual_count(rest) else { return Ok(PacketOutcome::Malformed); };
        if count > 64 { return Ok(PacketOutcome::Malformed); }
        if self.live[i].overflow || self.live[i].out.len() >= MAX_NOTIFICATIONS / 2 {
            return Ok(PacketOutcome::Stale);
        }
        let mut frame = crate::server::network_frame::PacketKind::SyncVisuals.start_packet();
        ConnectionPlayer::write(id, &mut frame);
        frame.extend_from_slice(rest);
        for (j, peer) in self.live.iter_mut().enumerate() {
            if j == i || peer.active().is_none() || peer.out.len() >= MAX_NOTIFICATIONS / 2 {
                continue;
            }
            if let Some((_, other, width)) = self.world.viewer(peer)
                && pos.relevant(other, width)
            {
                peer.notify(frame.clone());
            }
        }
        Ok(PacketOutcome::Accepted)
    }
}

fn visual_count(mut b: &[u8]) -> Option<usize> {
    let count = usize::from(*b.first()?);
    b = &b[1..];
    for _ in 0..count {
        // 18 blood parts: four bools and two finite floats each.
        for _ in 0..18 {
            for _ in 0..4 {
                let (&v, tail) = b.split_first()?;
                if v > 1 { return None; }
                b = tail;
            }
            for _ in 0..2 {
                let (raw, tail) = b.split_at_checked(4)?;
                if !f32::from_be_bytes(raw.try_into().ok()?).is_finite() { return None; }
                b = tail;
            }
        }
        // Patches: count, then 4 bytes each with part/level/fabric/hole bounds.
        let (&patches, tail) = b.split_first()?;
        b = tail;
        if patches > 18 { return None; }
        let (rows, tail) = b.split_at_checked(usize::from(patches) * 4)?;
        b = tail;
        for row in rows.chunks_exact(4) {
            if row[1] > 10 || !(1..=3).contains(&row[2]) || row[3] > 1 || row[0] > 17 {
                return None;
            }
        }
        let (&has_stains, tail) = b.split_first()?;
        if has_stains > 1 { return None; }
        b = tail;
        if has_stains == 1 {
            let (raw, tail) = b.split_at_checked(12)?;
            b = tail;
            if !f32::from_be_bytes(raw[..4].try_into().ok()?).is_finite()
                || !f32::from_be_bytes(raw[4..8].try_into().ok()?).is_finite()
            { return None; }
            let condition = i32::from_be_bytes(raw[8..12].try_into().ok()?);
            if !(0..=100_000).contains(&condition) { return None; }
        }
    }
    let (&has_weapon, tail) = b.split_first()?;
    if has_weapon > 1 { return None; }
    b = tail;
    if has_weapon == 1 {
        if b.len() != 8 { return None; }
        let blood = f32::from_be_bytes(b[4..8].try_into().ok()?);
        if !blood.is_finite() { return None; }
    } else if !b.is_empty() {
        return None;
    }
    Some(count)
}
