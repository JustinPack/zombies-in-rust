//! PlayerHit (152) v251 nested codecs. The stock packet is variable length:
//! a sender reference, an authoritative weapon id and up to 100 nested hit
//! variants. 93 bytes is one observed historical zombie frame, not a fixed
//! packet size.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct HitPacket {
    pub weapon: i32,
    pub hits: Vec<NestedHit>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum NestedHit {
    Square { x: f32, y: f32, z: f32 },
    Object { x: f32, y: f32, z: f32, index: i32 },
    Vehicle { id: i16 },
    Zombie { id: i16, flags: i16 },
    Player { id: i16 },
    Animal { id: i16 },
}

struct Reader<'a> {
    b: &'a [u8],
}
impl<'a> Reader<'a> {
    fn new(b: &'a [u8]) -> Self { Self { b } }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (v, rest) = self.b.split_at_checked(n)?;
        self.b = rest;
        Some(v)
    }
    fn u8(&mut self) -> Option<u8> { Some(self.take(1)?[0]) }
    fn bool(&mut self) -> Option<bool> {
        match self.u8()? { 0 => Some(false), 1 => Some(true), _ => None }
    }
    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        let v = f32::from_be_bytes(self.take(4)?.try_into().ok()?);
        v.is_finite().then_some(v)
    }
    fn utf(&mut self, limit: usize) -> Option<&'a str> {
        let n = usize::from(u16::from_be_bytes(self.take(2)?.try_into().ok()?));
        if n > limit { return None; }
        std::str::from_utf8(self.take(n)?).ok()
    }
    fn empty(&self) -> bool { self.b.is_empty() }
}

fn character_id(r: &mut Reader<'_>, reactions: bool) -> Option<i16> {
    let id = r.i16()?;
    let kind = r.u8()?;
    if kind > 3 { return None; }
    r.i16()?; // characterFlags
    if reactions {
        for _ in 0..3 {
            r.utf(256)?;
        }
    }
    Some(id)
}

fn moving_object(r: &mut Reader<'_>) -> Option<()> {
    let kind = r.u8()?;
    if kind > 7 { return None; }
    r.i16()?;
    if matches!(kind, 1 | 6 | 7) {
        r.i32()?;
        r.i32()?;
        r.u8()?;
    }
    Some(())
}

fn hit_info(r: &mut Reader<'_>) -> Option<()> {
    moving_object(r)?;
    let net = r.u8()?;
    if net > 1 { return None; }
    if net == 1 {
        r.i16()?;
        r.i32()?;
        r.i32()?;
        r.u8()?;
    }
    for _ in 0..5 { r.f32()?; }
    r.i32()?;
    Some(())
}

fn player_hit_base(r: &mut Reader<'_>) -> Option<()> {
    character_id(r, true)?;
    r.i16()?; // playerFlags
    for _ in 0..3 { r.f32()?; } // charge, perkAiming, combatSpeed
    r.u8()?; // AttackType enum ordinal
    r.u8()?; // AttackVars flags
    moving_object(r)?;
    r.f32()?; // useChargeDelta
    r.i32()?; // recoilDelay
    let standing = usize::from(r.u8()?);
    if standing > 100 { return None; }
    for _ in 0..standing { hit_info(r)?; }
    let prone = usize::from(r.u8()?);
    if prone > 100 { return None; }
    for _ in 0..prone { hit_info(r)?; }
    // Player.hitList: a count byte plus HitInfo entries, written after
    // AttackVars and before the nested PlayerHit weapon id. Skipping
    // this desyncs every subsequent field by one byte.
    let hit_list = usize::from(r.u8()?);
    if hit_list > 100 { return None; }
    for _ in 0..hit_list { hit_info(r)?; }
    r.i32()?; // nested weapon id; outer id is authoritative
    let count = usize::from(r.u8()?);
    if count > 100 { return None; }
    for _ in 0..count {
        for _ in 0..3 { r.f32()?; } // hitForce, direction x/y
        r.u8()?; // hitHead
        for _ in 0..3 { r.bool()?; } // legs, ignore damage, remove knife
        r.f32()?; // hitDamage (client-reported, never trusted)
    }
    let tracers = usize::from(r.u8()?);
    if tracers > 100 { return None; }
    for _ in 0..tracers {
        let has_end = r.bool()?;
        let has_square = r.bool()?;
        r.f32()?;
        if has_end {
            for _ in 0..3 { r.f32()?; }
        }
        if has_square {
            r.i32()?;
            r.i32()?;
            r.u8()?;
        }
    }
    Some(())
}

fn fall(r: &mut Reader<'_>) -> Option<()> {
    r.f32()?;
    r.f32()?;
    r.u8()?;
    r.f32()?;
    Some(())
}

fn nested(r: &mut Reader<'_>, kind: i16) -> Option<NestedHit> {
    player_hit_base(r)?;
    match kind {
        153 => {
            let (x, y, z) = (r.f32()?, r.f32()?, r.f32()?);
            Some(NestedHit::Square { x, y, z })
        }
        154 => {
            let (x, y, z, index) = (r.f32()?, r.f32()?, r.f32()?, r.i32()?);
            Some(NestedHit::Object { x, y, z, index })
        }
        155 => Some(NestedHit::Vehicle { id: r.i16()? }),
        156 => {
            let id = character_id(r, true)?;
            let flags = r.i16()?;
            r.utf(256)?; // attackOutcome
            r.utf(256)?; // attackPosition
            fall(r)?;
            Some(NestedHit::Zombie { id, flags })
        }
        157 => {
            let id = character_id(r, true)?;
            fall(r)?;
            Some(NestedHit::Player { id })
        }
        158 => Some(NestedHit::Animal { id: r.i16()? }),
        _ => None,
    }
}

/// Decode the body after the outer ConnectionPlayer field.
pub(super) fn decode_tail(mut body: &[u8]) -> Option<HitPacket> {
    let mut r = Reader::new(&mut body);
    let weapon = r.i32()?;
    // -1 is the stock unarmed sentinel (shove / foot stomp with no item
    // in hand); anything below it is not a valid weapon reference.
    if weapon < -1 { return None; }
    let count = usize::from(r.u8()?);
    if count > 100 { return None; }
    let mut hits = Vec::with_capacity(count);
    for _ in 0..count {
        // PlayerHitPacket writes each nested packet ID as an int, even
        // though the top-level application header uses a short.
        let kind = i16::try_from(r.i32()?).ok()?;
        hits.push(nested(&mut r, kind)?);
    }
    r.empty().then_some(HitPacket { weapon, hits })
}

/// Decode a full body that includes the sender short (used by codec fixtures).
#[cfg(test)]
pub(super) fn decode(body: &[u8]) -> Option<HitPacket> {
    let (slot, tail) = body.split_first_chunk::<2>()?;
    let slot = i16::from_be_bytes(*slot);
    if !(0..4).contains(&slot) { return None; }
    decode_tail(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf(out: &mut Vec<u8>, s: &str) {
        out.extend((s.len() as u16).to_be_bytes());
        out.extend(s.as_bytes());
    }
    fn hit_info_bytes(out: &mut Vec<u8>) {
        out.push(0); out.extend(0i16.to_be_bytes()); // MovingObject: none
        out.push(0); // NetObject: no window
        for _ in 0..5 { out.extend(0f32.to_be_bytes()); }
        out.extend(0i32.to_be_bytes()); // chance
    }
    fn base(out: &mut Vec<u8>, hits: u8, hit_list: u8) {
        out.extend(1i16.to_be_bytes()); // character id
        out.push(1); // player type
        out.extend(0i16.to_be_bytes());
        for _ in 0..3 { utf(out, ""); }
        out.extend(0i16.to_be_bytes());
        for _ in 0..3 { out.extend(0f32.to_be_bytes()); }
        out.push(0); // attack type
        out.push(0); // attack flags
        out.push(0); out.extend(0i16.to_be_bytes()); // MovingObject none
        out.extend(0f32.to_be_bytes());
        out.extend(0i32.to_be_bytes());
        out.push(0); out.push(0); // standing/prone
        out.push(hit_list); // Player.hitList count
        for _ in 0..hit_list { hit_info_bytes(out); }
        out.extend(7i32.to_be_bytes()); // nested weapon id
        out.push(hits);
        out.push(0); // tracers count
    }
    fn zombie_frame(weapon: i32, id: i16) -> Vec<u8> {
        let mut out = vec![0, 0, 152];
        out.extend(0i16.to_be_bytes()); // actor slot
        out.extend(weapon.to_be_bytes());
        out.push(1);
        out.extend(156i32.to_be_bytes());
        base(&mut out, 0, 0);
        out.extend(id.to_be_bytes());
        out.push(3); out.extend(0i16.to_be_bytes());
        for _ in 0..3 { utf(&mut out, ""); }
        out.extend(0i16.to_be_bytes()); // zombie flags
        utf(&mut out, ""); utf(&mut out, "");
        for _ in 0..2 { out.extend(0f32.to_be_bytes()); }
        out.push(0);
        out.extend(0f32.to_be_bytes());
        out
    }
    #[test]
    fn zombie_layout_is_variable_and_round_trips() {
        let frame = zombie_frame(42, 7);
        let packet = decode(&frame[3..]).unwrap();
        assert_eq!(packet.weapon, 42);
        assert_eq!(packet.hits, vec![NestedHit::Zombie { id: 7, flags: 0 }]);
        assert_eq!(packet.hits.len(), 1);
        // A second hit is not a fixed 93-byte assumption.
        let mut two = vec![0, 0, 152, 0, 0];
        two.extend(42i32.to_be_bytes());
        two.push(2);
        for id in [3i16, 4] {
            two.extend(156i32.to_be_bytes());
            base(&mut two, 0, 0);
            two.extend(id.to_be_bytes());
            two.push(3); two.extend(0i16.to_be_bytes());
            for _ in 0..3 { utf(&mut two, ""); }
            two.extend(0i16.to_be_bytes());
            utf(&mut two, ""); utf(&mut two, "");
            for _ in 0..2 { two.extend(0f32.to_be_bytes()); }
            two.push(0); two.extend(0f32.to_be_bytes());
        }
        assert_eq!(decode(&two[3..]).unwrap().hits.len(), 2);
    }
    #[test]
    fn unarmed_weapon_sentinel_decodes() {
        let frame = zombie_frame(-1, 7);
        let packet = decode(&frame[3..]).unwrap();
        assert_eq!(packet.weapon, -1);
        assert_eq!(packet.hits, vec![NestedHit::Zombie { id: 7, flags: 0 }]);
        // Only -1 is special; other negatives stay malformed.
        assert!(decode(&zombie_frame(-2, 7)[3..]).is_none());
    }
    #[test]
    fn player_hit_list_entries_are_consumed_before_weapon() {
        // A non-empty Player.hitList must not desync the nested weapon /
        // hits / tracers that follow it.
        let mut out = vec![0, 0, 152];
        out.extend(0i16.to_be_bytes()); // actor slot
        out.extend((-1i32).to_be_bytes()); // unarmed sentinel
        out.push(1); // one nested packet
        out.extend(156i32.to_be_bytes()); // PlayerHitZombie
        base(&mut out, 0, 1);
        out.extend(7i16.to_be_bytes()); // zombie id
        out.push(3); out.extend(0i16.to_be_bytes());
        for _ in 0..3 { utf(&mut out, ""); }
        out.extend(0i16.to_be_bytes()); // zombie flags
        utf(&mut out, ""); utf(&mut out, "");
        for _ in 0..2 { out.extend(0f32.to_be_bytes()); }
        out.push(0); out.extend(0f32.to_be_bytes());
        let packet = decode(&out[3..]).unwrap();
        assert_eq!(packet.weapon, -1);
        assert_eq!(packet.hits, vec![NestedHit::Zombie { id: 7, flags: 0 }]);
    }
    #[test]
    fn truncation_and_trailing_data_are_rejected() {
        let frame = zombie_frame(42, 7);
        let body = &frame[3..];
        for n in 0..body.len() {
            assert!(decode(&body[..n]).is_none(), "accepted truncated len {n}");
        }
        let mut extra = body.to_vec();
        extra.push(0);
        assert!(decode(&extra).is_none());
    }
}
