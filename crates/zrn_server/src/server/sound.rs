//! Network sound events are not movement or inventory authority. In
//! particular MovingObject.PLAYER contains an online ID, not a local slot.
use super::*;

struct Event {
    source: [f32; 2],
    radius: f32,
    stress: f32,
    attraction: Option<(u16, f32, bool)>,
}
impl Event {
    fn near(self_pos: Position, x: i32, y: i32, z: i32) -> bool {
        i32::from(self_pos.x).abs_diff(x) <= 2
            && i32::from(self_pos.y).abs_diff(y) <= 2
            && (self_pos.z - z as f32).abs() < 1.
    }
    fn decode(id: Identity, pos: Position, kind: u8, mut b: &[u8]) -> Option<Self> {
        let [x, y, _] = pos.center();
        let mut event = Self {
            source: [x, y],
            radius: 70.,
            stress: 0.,
            attraction: None,
        };
        match kind {
            177 | 184 => {
                if kind == 184 {
                    let [0..=1, tail @ ..] = b else {
                        return None;
                    };
                    b = tail;
                    // A stop must reach listeners that have left the
                    // original radius while a sound was playing.
                    event.radius = f32::INFINITY;
                }
                let [2, hi, lo, tail @ ..] = b else {
                    return None;
                };
                if i16::from_be_bytes([*hi, *lo]) != id.online() {
                    return None;
                }
                b = tail;
                sound_name(&mut b)?;
                if !(kind == 177 && play_sound_flags(b) || kind == 184 && b.is_empty()) {
                    return None;
                }
            }
            183 => {
                let cue = WorldCue::read_cue(b)?;
                if !Self::near(pos, cue.x, cue.y, i32::from(cue.z)) {
                    return None;
                }
                event.source = cue.source();
            }
            180 => {
                let x = stock::int(&mut b)? as i32;
                let y = stock::int(&mut b)? as i32;
                let z = stock::int(&mut b)? as i32;
                let radius = stock::int(&mut b)?;
                let volume = stock::int(&mut b)?;
                let (&human, tail) = b.split_first()?;
                b = tail;
                let ignore = f32::from_bits(stock::int(&mut b)?);
                let stress = f32::from_bits(stock::int(&mut b)?);
                let [0, repeating @ 0..=1, 0..=1, zombies @ 0..=1, hi, lo, ty] = *b else {
                    return None;
                };
                let source = i16::from_be_bytes([hi, lo]);
                if !matches!((source, ty), (-1, 0)) && (ty != 1 || source != id.online()) {
                    return None;
                }
                if !Self::near(pos, x, y, z)
                    || !(1..=500).contains(&radius)
                    || volume > 1000
                    || human > 1
                    || !(0.0..=500.).contains(&ignore)
                    || !(0.0..=10.).contains(&stress)
                {
                    return None;
                }
                event.source = [x as f32, y as f32];
                event.radius = radius as f32;
                if zombies != 0 {
                    event.attraction = Some((volume as u16, ignore, repeating != 0));
                }
                if human != 0 {
                    event.stress = stress;
                }
            }
            _ => return None,
        }
        Some(event)
    }
}
// Packet 183 can also reference an object. Only positional audio belongs
// to this route. Neither Lua nor incoming player data can supply an index.
pub(super) struct WorldCue<'a> {
    name: &'a str,
    x: i32,
    y: i32,
    z: i8,
}

impl<'a> WorldCue<'a> {
    pub(super) fn positional(name: &'a str, tile: (i32, i32, i32)) -> Option<Self> {
        position(tile).ok()?;
        valid_sound_name(name).then_some(Self { name, x: tile.0, y: tile.1, z: tile.2 as i8 })
    }

    fn read_cue(b: &'a [u8]) -> Option<Self> {
        let (x,y,z,name,index)=crate::server::network_frame::PacketKind::decode_play_world_sound(b,256)?;
        if index != -1 {
            return None;
        }
        Self::positional(name, (x, y, i32::from(z)))
    }

    pub(super) fn source(&self) -> [f32; 2] {
        [self.x as f32, self.y as f32]
    }

    pub(super) fn encode_cue(&self) -> Vec<u8> {
        self.indexed_cue(-1)
    }
    pub(super) fn indexed_cue(&self, index:i32) -> Vec<u8> {
        crate::server::network_frame::PacketKind::record_play_world_sound(self.x,self.y,self.z,self.name,index)
    }
}

// Only trusted server script output reaches this encoder. The frames
// are cosmetic notifications and never authorize a world mutation.
pub(super) fn world_event(kind:&str,row:&mlua::Table)->mlua::Result<Option<Vec<u8>>> {
    use super::network_frame::PacketKind;
    if kind=="helicopter" {
        let (x,y)=(row.raw_get::<f32>("x")?,row.raw_get::<f32>("y")?);
        if !x.is_finite() || !y.is_finite() || super::position((x.floor() as i32,y.floor() as i32,0)).is_err() {
            return Ok(None)
        }
        return Ok(Some(PacketKind::record_helicopter(x,y,row.raw_get("active")?)))
    }
    let (x,y)=(row.raw_get::<i32>("x")?,row.raw_get::<i32>("y")?);
    if super::position((x,y,0)).is_err() {return Ok(None)}
    let mut out=match kind {
        "alarm"=>PacketKind::AddAlarm.start_packet(),
        "toxic"=>PacketKind::ToxicBuilding.start_packet(),
        "ambient"=>{
            let name=row.raw_get::<String>("name")?;
            if !valid_sound_name(&name) {return Ok(None)}
            let mut frame=PacketKind::AddAmbient.start_packet();
            stock::utf(&mut frame,name.as_bytes());
            frame
        }
        _=>return Ok(None),
    };
    out.extend(x.to_be_bytes());
    out.extend(y.to_be_bytes());
    if kind=="toxic" {
        out.push(u8::from(row.raw_get::<bool>("toxic")?));
    } else if kind=="ambient" {
        let radius=row.raw_get::<i32>("radius")?;
        let volume=row.raw_get::<f32>("volume")?;
        if radius<0 || !volume.is_finite() || volume<0. {return Ok(None)}
        out.extend(radius.to_be_bytes());
        out.extend(volume.to_be_bytes());
    }
    Ok(Some(out))
}
pub(super) fn every_cue(name:&str)->Option<Vec<u8>> {
    if !valid_sound_name(name) {return None}
    let mut frame=crate::server::network_frame::PacketKind::PlaySoundEveryPlayer.start_packet();
    stock::utf(&mut frame,name.as_bytes());
    Some(frame)
}

fn valid_sound_name(name: &str) -> bool {
    name.len() <= 256 && !name.trim().is_empty()
        && !crate::server::strings::contains_double_dot(name)
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn sound_name(b: &mut &[u8]) -> Option<()> {
    valid_sound_name(std::str::from_utf8(stock::text(b, 256)?).ok()?).then_some(())
}

// Stock 42.22.2 appends material enums when bits 2 and 3 are set.
// The first two bits select playback behavior, not additional fields.
fn play_sound_flags(mut b: &[u8]) -> bool {
    let Some((&flags, rest)) = b.split_first() else { return false };
    if flags & !0x0f != 0 { return false; }
    b = rest;
    for (bit, count) in [(4, 27), (8, 17)] {
        if flags & bit != 0 {
            let Some((&material, rest)) = b.split_first() else { return false };
            if material >= count { return false; }
            b = rest;
        }
    }
    b.is_empty()
}

fn sound_name_str<'a>(b: &mut &'a [u8]) -> Option<&'a str> {
    let name = std::str::from_utf8(stock::text(b, 256)?).ok()?;
    valid_sound_name(name).then_some(name)
}
fn near_position(pos: Position, x: f32, y: f32, z: i8) -> bool {
    let (px, py, pz) = pos.tile();
    x.is_finite() && y.is_finite()
        && (x.floor() as i32).abs_diff(px) <= 2
        && (y.floor() as i32).abs_diff(py) <= 2
        && i32::from(z).abs_diff(pz) <= 1
}
fn ranged_xyz(b: &mut &[u8]) -> Option<(f32, f32, i8)> {
    let r = *b;
    let (xy, tail) = r.split_at_checked(8)?;
    let x = f32::from_be_bytes(xy[..4].try_into().ok()?);
    let y = f32::from_be_bytes(xy[4..].try_into().ok()?);
    let (&z, tail) = tail.split_first()?;
    let (rest, tail) = tail.split_at_checked(8)?;
    if !x.is_finite() || !y.is_finite()
        || !f32::from_be_bytes(rest[..4].try_into().ok()?).is_finite()
        || !f32::from_be_bytes(rest[4..].try_into().ok()?).is_finite()
        || !tail.is_empty()
    {
        return None;
    }
    *b = &[];
    Some((x, y, z as i8))
}
fn ranged_tail(b: &mut &[u8]) -> Option<(f32, f32, i8, i16)> {
    let r = *b;
    let (xy, tail) = r.split_at_checked(8)?;
    let x = f32::from_be_bytes(xy[..4].try_into().ok()?);
    let y = f32::from_be_bytes(xy[4..].try_into().ok()?);
    let (&z, tail) = tail.split_first()?;
    let (p, tail) = tail.split_at_checked(2)?;
    let player = i16::from_be_bytes(p.try_into().ok()?);
    let (rest, tail) = tail.split_at_checked(8)?;
    if !x.is_finite() || !y.is_finite() { return None; }
    if !f32::from_be_bytes(rest[..4].try_into().ok()?).is_finite()
        || !f32::from_be_bytes(rest[4..].try_into().ok()?).is_finite()
    { return None; }
    if !tail.is_empty() { return None; }
    *b = &[];
    Some((x, y, z as i8, player))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_sound_material_flags_match_stock_layout() {
        for flags in 0..16 {
            let mut body = vec![flags];
            if flags & 4 != 0 { body.push(26); }
            if flags & 8 != 0 { body.push(16); }
            assert!(play_sound_flags(&body));
            for len in 0..body.len() { assert!(!play_sound_flags(&body[..len])); }
            body.push(0);
            assert!(!play_sound_flags(&body));
        }
        for body in [&[4, 27][..], &[8, 17], &[16], &[255], &[12, 0]] {
            assert!(!play_sound_flags(body));
        }
    }

    #[test]
    fn material_sound_still_requires_the_senders_online_id() {
        let actor = Identity { owner: OwnerId(1), slot: 3 };
        let pos = Position { x: 100, y: 200, z: 0.0 };
        let mut body = vec![2, 0, 12]; // MovingObject.PLAYER + global online ID
        stock::utf(&mut body, b"MeleeHit");
        body.extend([12, 26, 16]);
        assert!(Event::decode(actor, pos, 177, &body).is_some());
        body[2] = 0; // local slot is not the global online ID for this peer
        assert!(Event::decode(actor, pos, 177, &body).is_none());
    }

    #[test]
    fn positional_sound_codec_requires_a_complete_finite_location() {
        let cue = WorldCue::positional("DoorOpen", (100, 200, 0)).unwrap();
        let frame = cue.encode_cue();
        assert!(WorldCue::read_cue(&frame[3..]).is_some());
        for len in 0..frame.len() - 3 {
            assert!(WorldCue::read_cue(&frame[3..3 + len]).is_none());
        }
        let mut extra = frame[3..].to_vec();
        extra.push(0);
        assert!(WorldCue::read_cue(&extra).is_none());
        assert!(WorldCue::positional("DoorOpen", (100, 200, 32)).is_none());
        assert!(WorldCue::positional("../DoorOpen", (100, 200, 0)).is_none());
    }
}

impl Host<'_> {
    pub(super) fn send_every_cue(&mut self, at:Option<Position>, prefix:&[u8]) {
        for peer in &mut self.live {
            if peer.out.len()>=MAX_NOTIFICATIONS/2 {continue}
            let Some((who,pos,_))=self.world.viewer(peer) else {continue};
            if !self.survival.hears_cues(who.owner,peer.link) {continue}
            let (x,y,z)=at.unwrap_or(pos).tile();
            let mut frame=prefix.to_vec();
            for coord in [x,y,z] {frame.extend(coord.to_be_bytes())}
            peer.notify(frame);
        }
    }
    pub(super) fn send_world_cue(&mut self, source: [f32; 2], radius: f32, frame: &[u8]) {
        for peer in &mut self.live {
            if peer.out.len() >= MAX_NOTIFICATIONS / 2 {
                continue;
            }
            if let Some((_, pos, _)) = self.world.viewer(peer) {
                let [x, y, _] = pos.center();
                if (x-source[0]).abs() <= 2. * radius && (y-source[1]).abs() <= 2. * radius {
                    peer.notify(frame.to_vec());
                }
            }
        }
    }
}
impl Host<'_> {
    pub(super) fn ranged_sound(&mut self, i: usize, frame: &[u8], ms: u64) -> PacketOutcome {
        let Some((id, pos, _)) = self.world.viewer(&self.live[i]) else {
            return PacketOutcome::Stale;
        };
        let kind = frame[2];
        let mut b = &frame[3..];
        let (stop, name) = match kind {
            178 => {
                let Some(name) = sound_name_str(&mut b) else { return PacketOutcome::Malformed; };
                let (x, y, z, player) = match ranged_tail(&mut b) {
                    Some(v) => v,
                    None => return PacketOutcome::Malformed,
                };
                if player != i16::from(id.slot) && player != id.online() { return PacketOutcome::Denied; }
                if !near_position(pos, x, y, z) { return PacketOutcome::Stale; }
                (false, name.to_owned())
            }
            179 => {
                let Some((&stop_raw, tail)) = b.split_first() else { return PacketOutcome::Malformed; };
                if stop_raw > 1 { return PacketOutcome::Malformed; }
                b = tail;
                let Some((raw, tail)) = b.split_at_checked(2) else { return PacketOutcome::Malformed; };
                let player = i16::from_be_bytes(raw.try_into().unwrap());
                b = tail;
                if stop_raw == 1 {
                    let Some((&cancel, tail)) = b.split_first() else { return PacketOutcome::Malformed; };
                    if cancel > 1 || !tail.is_empty() { return PacketOutcome::Malformed; }
                    if player != i16::from(id.slot) && player != id.online() { return PacketOutcome::Denied; }
                    self.live[i].sound_loops.clear();
                    return PacketOutcome::Accepted;
                }
                let Some(name) = sound_name_str(&mut b) else { return PacketOutcome::Malformed; };
                let (x, y, z) = match ranged_xyz(&mut b) {
                    Some(v) => v,
                    None => return PacketOutcome::Malformed,
                };
                if player != i16::from(id.slot) && player != id.online() { return PacketOutcome::Denied; }
                if !near_position(pos, x, y, z) { return PacketOutcome::Stale; }
                (false, name.to_owned())
            }
            _ => return PacketOutcome::Unsupported,
        };
        let _ = stop;
        let budget = &mut self.live[i].sound_until;
        if *budget > ms.saturating_add(750) { return PacketOutcome::Stale; }
        *budget = (*budget).max(ms).saturating_add(50);
        if self.live[i].sound_loops.len() >= 16 && !self.live[i].sound_loops.contains(&name) {
            return PacketOutcome::Stale;
        }
        if kind == 179 { self.live[i].sound_loops.insert(name); }
        let [sx, sy, _] = pos.center();
        self.population.hear_world(pos.tile(), 40, 100, 0., false, ms);
        for (j, peer) in self.live.iter_mut().enumerate() {
            if j == i || peer.active().is_none() || peer.out.len() >= MAX_NOTIFICATIONS / 2 {
                continue;
            }
            if let Some((_, listener, _)) = self.world.viewer(peer) {
                let [lx, ly, _] = listener.center();
                if (lx - sx).abs() <= 40. && (ly - sy).abs() <= 40. {
                    peer.notify(frame.to_vec());
                }
            }
        }
        PacketOutcome::Accepted
    }
    pub(super) fn sound(&mut self, i: usize, frame: &[u8], ms: u64) -> bool {
        let Some((id, pos, _)) = self.world.viewer(&self.live[i]) else {
            return false;
        };
        let Some(sound) = Event::decode(id, pos, frame[2], &frame[3..]) else {
            return true;
        };
        let budget = &mut self.live[i].sound_until;
        if *budget > ms.saturating_add(750) {
            return true;
        }
        *budget = (*budget).max(ms).saturating_add(50);
        let [x, y] = sound.source;
        if let Some((volume, ignore, repeating)) = sound.attraction {
            self.population.hear_world(
                (x as i32, y as i32, pos.tile().2), sound.radius as u16, volume, ignore, repeating, ms,
            );
        }
        for (j, peer) in self.live.iter_mut().enumerate() {
            let Some((listener, position, _)) = self.world.viewer(peer) else {
                continue;
            };
            let [px, py, _] = position.center();
            if sound.stress > 0. {
                let distance =
                    (f32::from(position.x) - x).abs() + (f32::from(position.y) - y).abs();
                let strength = (1. - distance / sound.radius).max(0.) * sound.stress;
                self.survival.hear(listener.owner, strength);
            }
            if i != j
                && (px - x).abs() <= sound.radius
                && (py - y).abs() <= sound.radius
                && peer.out.len() < MAX_NOTIFICATIONS / 2
            {
                peer.notify(frame.to_vec());
            }
        }
        true
    }
}
