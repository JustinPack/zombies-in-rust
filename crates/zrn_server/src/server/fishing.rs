//! FishingAction (124). A snapshot (218) never authorizes a fishing action.
//! The host decodes the stock Action envelope, checks the committed rod and
//! actor state, and owns the start/stop timing.
use super::*;
use super::network_frame::{ConnectionPlayer, PacketOutcome};

#[derive(Default)]
pub(super) struct State {
    pub active: bool,
    pub rod: Option<i32>,
    pub started: u64,
    pub ready_at: u64,
    pub position: Option<(i32, i32, i32)>,
    pub last_at: u64,
}

struct Action {
    id: u8,
    player: Identity,
    state: u8,
    content: u8,
    rod: Option<i32>,
    square: Option<(f32, f32, f32)>,
}

fn decode(body: &[u8], peer: &Peer) -> Option<Action> {
    let mut r = body;
    let (&id, tail) = r.split_first()?;
    r = tail;
    let (&state, tail) = r.split_first()?;
    r = tail;
    if state > 3 { return None; }
    let Some(actor) = ConnectionPlayer::parse(peer, &mut r) else { return None; };
    let player = actor.player();
    // Consume the client's timing metadata; it does not authorize host timing.
    let _duration = if state == 2 {
        let (raw, tail) = r.split_at_checked(8)?;
        r = tail;
        Some(i64::from_be_bytes(raw.try_into().ok()?))
    } else {
        None
    };
    let (&content, tail) = r.split_first()?;
    r = tail;
    if content & !0x3f != 0 { return None; }
    let mut rod = None;
    let mut square = None;
    if content & 1 != 0 {
        let (raw, tail) = r.split_at_checked(4)?;
        r = tail;
        rod = Some(i32::from_be_bytes(raw.try_into().ok()?));
        let (raw, tail) = r.split_at_checked(12)?;
        r = tail;
        let x = f32::from_be_bytes(raw[..4].try_into().ok()?);
        let y = f32::from_be_bytes(raw[4..8].try_into().ok()?);
        let z = f32::from_be_bytes(raw[8..].try_into().ok()?);
        if !x.is_finite() || !y.is_finite() || !z.is_finite() { return None; }
        square = Some((x, y, z));
    }
    if content & 4 != 0 {
        let (&present, tail) = r.split_first()?;
        if present > 1 { return None; }
        r = tail;
        // A present fish carries nested Lua/table and item images. Its
        // stock decoder is stateful; this action path does not guess size.
        if present == 1 { return None; }
    }
    if content & 8 != 0 {
        let (raw, tail) = r.split_at_checked(4)?;
        r = tail;
        // Consume the stock parameter even though bobber simulation is pending.
        let _bobber = i32::from_be_bytes(raw.try_into().ok()?) == 1;
    }
    r.is_empty().then_some(Action { id, player, state, content, rod, square })
}

impl Host<'_> {
    pub(super) fn fishing_action(&mut self, i: usize, body: &[u8], ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else { return Ok(PacketOutcome::Denied); };
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else { return Ok(PacketOutcome::Stale); };
        let Some(action) = decode(body, &self.live[i]) else {
            return Ok(PacketOutcome::Malformed);
        };
        let _ = action.id;
        if action.player != id { return Ok(PacketOutcome::Denied); }
        if self.live[i].overflow || self.live[i].out.len() >= MAX_NOTIFICATIONS / 2 {
            return Ok(PacketOutcome::Stale);
        }
        if !self.survival.summary(id.owner).is_some_and(|(_, hp)| hp > 0.) {
            return Ok(PacketOutcome::Denied);
        }
        if self.live[i].fishing.active && ms.saturating_sub(self.live[i].fishing.started) < 500 {
            return Ok(PacketOutcome::Stale);
        }
        if action.content & 2 != 0 || action.state == 3 {
            // Stop/cancel: only an active authoritative session can end.
            if !self.live[i].fishing.active { return Ok(PacketOutcome::Stale); }
            let peer = &mut self.live[i];
            peer.fishing = State { last_at: ms, ..State::default() };
            return Ok(PacketOutcome::Accepted);
        }
        if action.content & 8 != 0 && action.rod.is_none() {
            // Bobber parameter updates require an active session.
            if !self.live[i].fishing.active { return Ok(PacketOutcome::Stale); }
            self.live[i].fishing.last_at = ms;
            return Ok(PacketOutcome::Accepted);
        }
        let Some(rod_id) = action.rod else { return Ok(PacketOutcome::Stale); };
        let Some(rod) = self.world.held_weapon(id.owner, rod_id) else {
            return Ok(PacketOutcome::Denied);
        };
        let rod_ok = rod.condition > 0
            && (rod.name.to_ascii_lowercase().contains("fishingrod")
                || rod.category.to_ascii_lowercase().contains("fishing"));
        if !rod_ok { return Ok(PacketOutcome::Denied); }
        if let Some((x, y, z)) = action.square {
            let (px, py, pz) = pos.tile();
            if (z - pz as f32).abs() > 0.01
                || (x.floor() as i32).abs_diff(px) > 3
                || (y.floor() as i32).abs_diff(py) > 3
            {
                return Ok(PacketOutcome::Stale);
            }
        }
        if let Some(existing) = self.live[i].fishing.rod
            && existing != rod_id
        {
            return Ok(PacketOutcome::Denied);
        }
        let peer = &mut self.live[i];
        peer.fishing.active = true;
        peer.fishing.rod = Some(rod_id);
        peer.fishing.started = ms;
        peer.fishing.ready_at = ms.saturating_add(1000);
        peer.fishing.last_at = ms;
        peer.fishing.position = action.square.map(|(x, y, z)| (x.floor() as i32, y.floor() as i32, z as i32));
        Ok(PacketOutcome::Accepted)
    }
}
