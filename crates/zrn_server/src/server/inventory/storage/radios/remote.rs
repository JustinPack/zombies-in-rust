//! The shared ISRadioAction constructor is positional on the wire. The
//! completed UI invokes ordinary device reports for most operations. Sending
//! an early server toggle would cause the client's perform to toggle it back.
use super::super::consolidation::Change;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server::inventory::storage) enum Command {
    Headphones,
    Power,
    Channel(u32),
    Volume(u32),
    Mute,
    Unmute(u32),
    Microphone(bool),
    Playback,
}

fn microphone(id: i32) -> Control {
    Control(107, id, 1)
}

fn item(b: &mut &[u8]) -> Option<i32> {
    *b = b.strip_prefix(&[6])?;
    if !matches!(Address::read(b)?, Address::Player(0)) {
        return None;
    }
    let id = i32::try_from(stock::int(b)?).ok()?;
    (id > 0).then_some(id)
}

fn number(b: &[u8]) -> Option<f64> {
    let value = match b {
        [0, n @ ..] => f64::from(i32::from_be_bytes(n.try_into().ok()?)),
        [2, n @ ..] => f64::from_be_bytes(n.try_into().ok()?),
        _ => return None,
    };
    value.is_finite().then_some(value)
}

pub(in crate::server::inventory::storage) fn parse_command(
    online: i16,
    mut b: &[u8],
) -> Option<(i32, i32, Command)> {
    if b.len() > 320 {
        return None;
    }
    stock::text(&mut b, 128)?;
    b = b.strip_prefix(b"\0\0\0\x04\x01\0\x04mode\x01")?;
    let mode = stock::text(&mut b, 32)?;
    b = b
        .strip_prefix(b"\x01\0\x09character\x08")?
        .strip_prefix(&online.to_be_bytes())?
        .strip_prefix(b"\0\x01\0\x06device")?;
    let id = item(&mut b)?;
    b = b.strip_prefix(b"\x01\0\x0dsecondaryItem")?;
    let command = match mode {
        b"AddHeadphones" => {
            let source = item(&mut b)?;
            return (b.is_empty() && source != id).then_some((source, id, Command::Headphones));
        }
        b"RemoveHeadphones" if b == [27] => Command::Headphones,
        b"ToggleOnOff" if b == [27] => Command::Power,
        b"TogglePlayMedia" if b == [27] => Command::Playback,
        b"SetChannel" => {
            let n = number(b)?;
            if n != f64::from(n as u32) {
                return None;
            }
            Command::Channel(n as u32)
        }
        b"MuteMicrophone" if matches!(b, [5, 0 | 1]) => Command::Microphone(b[1] == 1),
        b"MuteVolume" if b == [5, 1] => Command::Mute,
        b"SetVolume" | b"UnMuteVolume" => {
            let n = number(b)?;
            if !(0.0..=1.0).contains(&n) {
                return None;
            }
            let bits = (n as f32).to_bits();
            if mode == b"SetVolume" {
                Command::Volume(bits)
            } else {
                Command::Unmute(bits)
            }
        }
        _ => return None,
    };
    Some((0, id, command))
}

pub(super) fn ready(p: &Peer, id: i32) -> bool {
    p.known_keys.contains(&id)
        && meals::delivered(p)
        && !p
            .out
            .iter()
            .any(|f| matches!(f.as_slice(), [134, 1, 39, ..] | [134, 0, 19, ..]))
}

pub(super) fn restore_mute(
    storage: &mut Storage,
    defs: &Definitions,
    c: &Controls,
    id: i32,
    value: i64,
) -> io::Result<()> {
    let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
    let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
    let mut radio = state.radio.ok_or_else(invalid)?;
    let spec = state.definition.radio.as_ref().ok_or_else(invalid)?;
    let updates = c.revision(microphone(id));
    if !matches!(value, 0 | 1)
        || !spec.two_way
        || !spec.enabled()
        || updates < 1
        || c.revision(tune(id)) < updates
        || (radio.muted ^ (updates % 2 != 0)) != (value != 0)
    {
        return Err(invalid());
    }
    radio.muted = value != 0;
    stage(defs, item, &radio).ok_or_else(invalid)
}

pub(in crate::server::inventory::storage) fn prepare_command(
    w: &WorldHost<'_>,
    p: &Peer,
    who: Identity,
    from: i32,
    id: i32,
    command: Command,
) -> Option<([i64; 8], Change)> {
    if command == Command::Headphones {
        return headset::prepare_headset(w, p, who, from, id);
    }
    let owner = who.owner.0 as i32;
    let c = &w.controls;
    let (mut r, spec) = w.personal_radio(who.owner, id)?;
    let item = w.storage.materials.get(&id)?;
    if !ready(p, id)
        || !spec.enabled()
        || !materials::held(c, who.owner).contains(&Some(id))
        || !r.battery
        || r.power <= 0.
        || !r.on && command != Command::Power
        || w.pack.items.describe(&item.group[8..])?.condition == 0
    {
        return None;
    }
    let stamp = [
        item.control,
        tune(id),
        Control(101, id, 0),
        Control(104, id, 0),
        Control(107, id, 0),
        microphone(id),
        Control(24, owner, 0),
        Control(24, owner, 1),
    ]
    .map(|key| c.revision(key));
    let mut change = Change {
        records: BTreeMap::new(),
        edits: Vec::new(),
        frames: Vec::new(),
        hands: false,
    };
    match command {
        Command::Microphone(muted) if spec.two_way && muted != r.muted => {
            // Muting has no device state field. Reissue the tuning revision
            // to invalidate speech queued before the microphone changed.
            r.muted = muted;
            let mut next = item.clone();
            stage(&w.pack.items, &mut next, &r)?;
            change.records.insert(id, next);
            change.edits.extend([
                (microphone(id), i64::from(muted)),
                (tune(id), settings(&r)),
                (charge(id), i64::from(r.power.to_bits())),
            ]);
        }
        Command::Power | Command::Volume(_) => (),
        Command::Mute if r.volume > 0. => (),
        Command::Unmute(_) if r.volume == 0. => (),
        Command::Channel(frequency) if !spec.no_transmit && spec.accepts(frequency) => (),
        Command::Playback
            if w.pack.items.recording_schedule(r.media_index?).is_some()
                && w.selected_radio(who)?.0 == id =>
        {
            ()
        }
        _ => return None,
    }
    Some((stamp, change))
}
