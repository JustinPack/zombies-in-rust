//! Packet 295 addresses a held device by hand, not by client-provided item
//! image. Keep the tune and charge together, including during reconstruction.
use super::*;
use definitions::RadioState;
pub(super) mod battery;
pub(super) mod disc;
pub(super) mod headset;
pub(super) mod playback;
mod presets;
pub(super) mod remote;

const ON: i64 = 1 << 20;
fn tune(id: i32) -> Control {
    Control(81, id, 0)
}
fn charge(id: i32) -> Control {
    Control(81, id, 1)
}
fn settings(r: &RadioState) -> i64 {
    (i64::from(r.volume.to_bits()) << 21) | (if r.on { ON } else { 0 }) | i64::from(r.channel)
}
pub(in crate::server::inventory) fn powered(c: &Controls, id: i32) -> bool {
    c.get(tune(id)).is_some_and(|word| word & ON != 0)
}
fn saved(defs: &Definitions, item: &Stored) -> Option<RadioState> {
    defs.describe(item.group.get(8..)?)?.radio
}
// Rebuild the device from its enrolled model plus the live
// server-owned settings. Retain the original label and all
// fixed capabilities. Packet 149 has no radio-state authority.
pub(super) fn preference_body(
    defs: &Definitions, body: Vec<u8>, current: &RadioState,
) -> Option<Vec<u8>> {
    let mut drawn = defs.describe(&body)?.radio?;
    let mut group = vec![0; 8];
    group.extend(body);
    drawn.volume = current.volume;
    drawn.channel = current.channel;
    drawn.on = current.on;
    drawn.battery = current.battery;
    drawn.power = current.power;
    drawn.muted = current.muted;
    drawn.headphones = current.headphones;
    drawn.rewrite(&mut group)?;
    drawn.write_presets(&mut group, &presets::encode_rows(&current.presets))?;
    drawn.write_disc(&mut group, current.media_index)?;
    Some(group.split_off(8))
}
fn stage(defs: &Definitions, item: &mut Stored, next: &RadioState) -> Option<()> {
    next.rewrite(&mut item.group)?;
    let check = saved(defs, item)?;
    (settings(&check) == settings(next)
        && check.power.to_bits() == next.power.to_bits()
        && check.battery == next.battery
        && check.muted == next.muted
        && check.headphones == next.headphones
        && check.media_index == next.media_index)
        .then_some(())
}
pub(super) fn restore(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    battery::restore_cells(storage, defs, c)?;
    for (k @ Control(kind, id, slot), word) in c.entries() {
        if kind != 81 {
            continue;
        }
        if !matches!(slot, 0 | 1)
            || c.revision(k) < 1
            || c.revision(tune(id)) != c.revision(charge(id))
        {
            return Err(invalid());
        }
        if slot == 1 {
            continue;
        }
        let item = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        let location = c.get(item.control).ok_or_else(invalid)?;
        let mut r = saved(defs, item).ok_or_else(invalid)?;
        let power = f32::from_bits(
            u32::try_from(c.get(charge(id)).ok_or_else(invalid)?).map_err(|_| invalid())?,
        );
        if location == 0
            || word < 0
            || power > r.power
            || word & ON != 0 && (location < 0 || storage.parents.contains_key(&id))
        {
            return Err(invalid());
        }
        r.volume = f32::from_bits(u32::try_from(word >> 21).map_err(|_| invalid())?);
        r.channel = (word & (ON - 1)) as u32;
        r.on = word & ON != 0;
        r.power = power;
        stage(defs, item, &r).ok_or_else(invalid)?;
    }
    presets::restore_presets(storage, defs, c)?;
    disc::restore_discs(storage, defs, c)?;
    headset::restore_headsets(storage, defs, c)
}
fn frame(online: i16, hand: u8, field: u8, r: &RadioState) -> Vec<u8> {
    let mut f = vec![134, 1, 39, 0];
    f.extend(online.to_be_bytes());
    f.extend([hand, 0, field]);
    write_device_value(&mut f, field, r);
    f
}

fn write_device_value(f: &mut Vec<u8>, field: u8, r: &RadioState) {
    match field {
        0 => f.push(u8::from(r.on)),
        1 => f.extend(r.channel.to_be_bytes()),
        2 => {
            f.push(u8::from(r.battery));
            f.extend(r.power.to_be_bytes())
        }
        3 => f.extend(r.power.to_be_bytes()),
        4 => f.extend(r.volume.to_be_bytes()),
        5 => f.extend(presets::encode_rows(&r.presets)),
        6 => f.extend(r.headphones.to_be_bytes()),
        7 | 8 => {
            f.extend(r.media_index.unwrap_or(-1).to_be_bytes());
            f.push(u8::from(r.media_index.is_some()));
            if r.media_index.is_some() {
                stock::utf(f, b"Base.Disc_Retail");
            }
        }
        9 => (),
        _ => unreachable!(),
    }
}

// The held receiver accepts settings and transport requests. A client
// report about a physical part is only an acknowledgement of the value
// established by an item transaction or by server time. Compare a report
// with the complete canonical payload, including lengths and optional data.
#[derive(Clone, Copy)]
enum DeviceChange {
    Power(bool),
    Channel(u32),
    Volume(f32),
    Presets,
    Playback(bool),
    Acknowledged,
    Correct,
}
fn device_change(field: u8, tail: &[u8], prior: &RadioState, spec: &definitions::Radio) -> DeviceChange {
    use DeviceChange::*;
    match (field, tail) {
        (0, [on @ 0..=1]) => Power(*on == 1 && prior.battery && prior.power > 0.),
        (1, [a, b, c, d]) => {
            let channel = u32::from_be_bytes([*a, *b, *c, *d]);
            if !spec.no_transmit && spec.accepts(channel) { Channel(channel) } else { Correct }
        }
        (4, [a, b, c, d]) => {
            let volume = f32::from_be_bytes([*a, *b, *c, *d]);
            if (0.0..=1.).contains(&volume) { Volume(volume) } else { Correct }
        }
        (5, _) => Presets, // The merger validates each row and the retained suffix together.
        (8 | 9, []) => Playback(field == 8),
        (2 | 3 | 6 | 7, _) => {
            let mut body = Vec::with_capacity(24);
            write_device_value(&mut body, field, prior);
            if body.as_slice() == tail { Acknowledged } else { Correct }
        }
        _ => Correct,
    }
}

// Only an outgoing inventory update has the stock hand-zero ID form.
// Inbound device-state requests still have to resolve a live hand.
fn part_frame(who: Identity, held: hands::Hands, id: i32, field: u8, r: &RadioState) -> Vec<u8> {
    let hand = held
        .iter()
        .position(|h| *h == Some(id))
        .map_or(0, |i| i as u8 + 1);
    let mut update = frame(who.online(), hand, field, r);
    if hand == 0 {
        update.splice(7..7, id.to_be_bytes());
    }
    update
}

pub(super) fn only_owner(frame: &[u8]) -> bool {
    matches!(frame, [134, 1, 39, 0, _, _, 0, ..])
}

impl WorldHost<'_> {
    fn selected_radio(&self, who: Identity) -> Option<(i32, RadioState, &definitions::Radio)> {
        let held = materials::held(&self.controls, who.owner);
        for id in held.into_iter().rev().flatten() {
            if let Some((radio, spec)) = self.personal_radio(who.owner, id) {
                return Some((id, radio, spec));
            }
        }
        None
    }
    pub(in crate::server) fn transmitter(
        &self,
        who: Identity,
    ) -> Option<crate::server::wave::Transmitter> {
        let (id, radio, spec) = self.selected_radio(who)?;
        if !radio.on || radio.muted || !spec.two_way || spec.transmit == 0 {
            return None;
        }
        Some(crate::server::wave::Transmitter {
            id,
            channel: radio.channel,
            range: spec.transmit,
            microphone: spec.microphone,
            revision: self.controls.revision(tune(id)),
            hands: [0, 1].map(|slot| {
                self.controls
                    .revision(Control(24, who.owner.0 as i32, slot))
            }),
        })
    }
    pub(in crate::server) fn receives_wave(&self, who: Identity, channel: u32) -> bool {
        self.listening_radio(who).is_some_and(|(_, freq)| freq == channel)
    }

    pub(in crate::server) fn listening_radio(&self, who: Identity) -> Option<(i32, u32)> {
        let (id, radio, spec) = self.selected_radio(who)?;
        (radio.on && radio.volume > 0. && !spec.no_transmit && !self.storage.playing_media(id))
            .then_some((id, radio.channel))
    }

    fn personal_radio(&self, owner: OwnerId, id: i32) -> Option<(RadioState, &definitions::Radio)> {
        let item = self.storage.materials.get(&id)?;
        if self.storage.parents.contains_key(&id)
            || self.controls.get(item.control) != Some(owner.0 as i64)
        {
            return None;
        }
        let state = self.pack.items.describe(item.group.get(8..)?)?;
        Some((state.radio?, state.definition.radio.as_ref()?))
    }
    fn commit_radio(&mut self, who: Identity, id: i32, next: &RadioState) -> io::Result<bool> {
        let mut item = self.storage.materials.get(&id).ok_or_else(invalid)?.clone();
        if self.controls.get(item.control) != Some(who.owner.0 as i64)
            || !materials::held(&self.controls, who.owner).contains(&Some(id))
            || self.storage.parents.contains_key(&id)
        {
            return Ok(false);
        }
        stage(&self.pack.items, &mut item, next).ok_or_else(invalid)?;
        let updates = [
            (tune(id), settings(next)),
            (charge(id), i64::from(next.power.to_bits())),
        ];
        if !self.controls.try_set_many(self.app.store(), &updates)? {
            return Ok(false);
        }
        self.storage.materials.insert(id, item);
        Ok(true)
    }
    pub(in crate::server::inventory) fn frequencies(&self, who: Identity) -> Vec<u8> {
        let mut channels = Vec::new();
        for Control(_, id, _) in self.controls.carried(who.owner.0 as i32) {
            if powered(&self.controls, id)
                && let Some((r, _)) = self.personal_radio(who.owner, id)
                && r.on
                && !r.muted
                && !channels.contains(&r.channel)
            {
                channels.push(r.channel);
            }
        }
        let mut f = crate::server::network_frame::PacketKind::SyncEquippedRadioFreq.start_packet();
        f.extend(who.online().to_be_bytes());
        f.extend((channels.len() as u32).to_be_bytes());
        for value in channels {
            f.extend(value.to_be_bytes());
        }
        f
    }
}
impl Host<'_> {
    pub(in crate::server) fn radio_frequencies(&mut self, i: usize, b: &[u8], ms: u64) -> bool {
        let Some(who) = self.live[i].active() else {
            return false;
        };
        let Some(mut list) = b.strip_prefix(&[0]) else {
            return false;
        };
        let Some(n) = stock::int(&mut list) else {
            return false;
        };
        if n > 32 || list.len() != n as usize * 4 {
            return false;
        }
        if ms >= self.live[i].frequencies_until {
            self.live[i].frequencies_until = ms.saturating_add(250);
            self.broadcast(i, &self.world.frequencies(who));
        }
        true
    }
    pub(in crate::server) fn radio_device(
        &mut self,
        i: usize,
        b: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(who) = self.live[i].active() else {
            return Ok(false);
        };
        let &[0, 0, hand @ 1..=2, 0, field @ 0..=9, ref tail @ ..] = b else {
            // A line notification is server-only. Other device classes
            // and unequipped items have no authority in this handler.
            return Ok(b.len() <= 2048);
        };
        let p = &self.live[i];
        let Some(id) = materials::held(&self.world.controls, who.owner)[usize::from(hand - 1)]
        else {
            return Ok(true);
        };
        if !p.known_keys.contains(&id) || p.overflow || ms < p.radio_until || tail.len() > 2048 {
            return Ok(true);
        }
        let Some((prior, spec)) = self.world.personal_radio(who.owner, id) else {
            return Ok(true);
        };
        let mut r = prior.clone();
        let writable = !p.transactions.busy()
            && !p.consolidation.busy()
            && meals::delivered(p)
            && !self.trade.active_for(p.link)
            && self
                .survival
                .summary(who.owner)
                .is_some_and(|(_, hp)| hp > 0.);
        let change = device_change(field, tail, &prior, spec);
        if matches!(change, DeviceChange::Acknowledged) {
            // Battery and accessory echoes mustn't consume the action's throttle
            // slot or schedule another echo before an immediately following tune.
            return Ok(true);
        }
        if matches!(change, DeviceChange::Correct) && matches!(field, 8 | 9) {
            return Ok(true);
        }
        let edit_presets = field == 5 && writable && remote::ready(p, id);
        self.live[i].radio_until = ms.saturating_add(40);
        match change {
            DeviceChange::Presets => {
                if edit_presets && let Some(next) = self.world.commit_presets(who, id, tail)? {
                    self.publish_activation(i, frame(who.online(), hand, field, &next));
                } else {
                    self.live[i].notify(frame(who.online(), hand, field, &prior));
                }
                return Ok(true);
            }
            DeviceChange::Playback(play) => {
                self.media_request(i, hand, id, &prior, writable, play, ms);
                return Ok(true);
            }
            DeviceChange::Power(on) if writable => r.on = on,
            DeviceChange::Channel(channel) if writable => r.channel = channel,
            DeviceChange::Volume(volume) if writable => r.volume = volume,
            _ => (),
        }
        if settings(&r) == settings(&prior) || !self.world.commit_radio(who, id, &r)? {
            self.live[i].notify(frame(who.online(), hand, field, &prior));
        } else {
            self.publish_activation(i, frame(who.online(), hand, field, &r));
            if field == 0 && !r.on {
                self.stop_media(i, id, ms);
            }
            if matches!(field, 0 | 1) {
                self.broadcast(i, &self.world.frequencies(who));
            }
        }
        Ok(true)
    }
    pub(in crate::server) fn advance_radios(&mut self, previous: u64) -> io::Result<()> {
        let now = self.world.clock.age_minutes();
        let minutes = now.saturating_sub(previous);
        if minutes == 0 || self.world.inventory.is_some() || self.world.pack.items.radios.is_none()
        {
            return Ok(());
        }
        for i in 0..self.live.len() {
            let Some(who) = self.live[i].active() else {
                continue;
            };
            let held = materials::held(&self.world.controls, who.owner);
            // The equipped receiver prefers the second hand when two
            // distinct portable radios are present. A shared ID ticks once.
            for slot in [1usize, 0] {
                let Some(id) = held[slot] else { continue };
                if slot == 1 && held[0] == Some(id) {
                    continue;
                }
                let Some((mut r, spec)) = self.world.personal_radio(who.owner, id) else {
                    continue;
                };
                if !r.on {
                    break;
                }
                let old = r.power;
                r.power = (old - spec.use_delta * minutes as f32).max(0.);
                r.on = r.power > 0.;
                if self.world.commit_radio(who, id, &r)? {
                    let hand = slot as u8 + 1;
                    if !r.on || r.power < old - old % 0.01 || now / 10 != previous / 10 {
                        self.publish_activation(i, frame(who.online(), hand, 3, &r));
                    }
                    if !r.on {
                        self.publish_activation(i, frame(who.online(), hand, 0, &r));
                        self.broadcast(i, &self.world.frequencies(who));
                    }
                }
                break;
            }
        }
        Ok(())
    }
}
