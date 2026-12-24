//! A client wave is a request to rebroadcast an already accepted spoken
//! line. A private message, invented speaker or selected station cannot be
//! converted into speech by submitting a packet with a larger range.
use super::*;

// Older prepared station tables end immediately after the last name.
// The stock reader also consumes a terminal postRadioSilence boolean.
pub(super) fn stations(
    frame: &[u8],
    mut station: impl FnMut(&[u8], u32, &[u8]) -> Option<()>,
) -> Option<Option<bool>> {
    let mut b = frame.strip_prefix(&[134, 1, 38])?;
    let count = stock::int(&mut b)?;
    if count > 256 {
        return None;
    }
    for _ in 0..count {
        let category = stock::text(&mut b, 512)?;
        let n = stock::int(&mut b)?;
        if n > 4096 {
            return None;
        }
        for _ in 0..n {
            let frequency = stock::int(&mut b)?;
            let name = stock::text(&mut b, 512)?;
            station(category, frequency, name)?;
        }
    }
    match b {
        [] => Some(None),
        [v @ 0..=1] => Some(Some(*v == 1)),
        _ => None,
    }
}

pub(super) fn radio_snapshot(assets: &Assets, clock: &clock::Clock) -> Vec<u8> {
    let mut frame = assets.radio_channels();
    if let Some(flag) = stations(&frame, |_, _, _| Some(())) {
        let after = u8::from(flag == Some(true) || clock.radio_silence());
        if flag.is_some() {
            *frame.last_mut().unwrap() = after;
        } else {
            frame.push(after);
        }
    }
    frame
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Transmitter {
    pub id: i32,
    pub channel: u32,
    pub range: u32,
    pub microphone: u32,
    pub revision: i64,
    pub hands: [i64; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Relay {
    admission: Admission,
    source: [i32; 2],
    device: Transmitter,
}

fn distance_squared(a: [i32; 2], b: [i32; 2]) -> u64 {
    let dx = u64::from(a[0].abs_diff(b[0]));
    let dy = u64::from(a[1].abs_diff(b[1]));
    dx * dx + dy * dy
}

fn device_in_range(a: [i32; 2], b: [i32; 2], range: u32) -> bool {
    distance_squared(a,b) < u64::from(range).pow(2)
}

impl Relay {
    // A nearby open microphone may pick up only a line that its holder
    // could already hear. The holder and speaker have separate admissions.
    fn for_player(h: &Host<'_>, holder: &Peer, speaker: Admission, at: Position, audible: u32) -> Option<Self> {
        let Phase::Active { admission, .. } = holder.phase else { return None };
        let (who, pos, width) = h.world.viewer(holder)?;
        let device = h.world.transmitter(who)?;
        let source = coords(pos);
        if holder.overflow || !holder.known_keys.contains(&device.id)
            || h.survival.summary(who.owner).is_none_or(|(_, hp)| hp <= 0.)
            || admission != speaker && (!pos.relevant(at,width)
                || !device_in_range(source, coords(at), audible.min(device.microphone)))
        {
            return None;
        }
        Some(Self { admission, source, device })
    }
}

fn add_frequency_list_entry(relays: &mut Vec<Relay>, next: Relay) {
    if let Some(old) = relays.iter_mut().find(|r| r.device.channel == next.device.channel) {
        if old.device.range < next.device.range {
            *old = next;
        }
    } else {
        relays.push(next);
    }
}

pub(super) struct Speech {
    admission: Admission,
    relays: Vec<Relay>,
    audible: u32,
    until: u64,
    content: String,
    source: [i32; 2],
}

fn coords(pos: Position) -> [i32; 2] {
    [i32::from(pos.x), i32::from(pos.y)]
}

impl Speech {
    pub(super) fn begin(h: &Host<'_>, i: usize, content: &str, ms: u64, audible: u32) -> Option<Self> {
        let (w, p) = (&h.world, &h.live[i]);
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let (_, pos, _) = w.viewer(p)?;
        if w.pack.assets.settings.streams & 16 == 0
            || w.pack.items.radios.is_none()
            || w.inventory.is_some()
        {
            return None;
        }
        let mut relays = Vec::new();
        for holder in std::iter::once(p).chain(h.live.iter().filter(|v| v.link != p.link)) {
            if let Some(next) = Relay::for_player(h, holder, admission, pos, audible) {
                add_frequency_list_entry(&mut relays, next);
            }
        }
        if relays.is_empty() {
            return None;
        }
        Some(Self {
            admission,
            relays,
            audible,
            until: ms.saturating_add(2500),
            content: content.to_owned(),
            source: coords(pos),
        })
    }

    fn encode(&self, relay: Relay, color: [u8; 12]) -> Vec<u8> {
        let mut out = crate::server::network_frame::PacketKind::WaveSignal.start_packet();
        for n in relay.source {
            out.extend(n.to_be_bytes())
        }
        out.extend(relay.device.channel.to_be_bytes());
        out.push(1);
        stock::utf(&mut out, self.content.as_bytes());
        out.extend([0, 0]); // no broadcast identifier or script codes
        out.extend(color);
        out.extend(relay.device.range.to_be_bytes());
        out.push(0);
        out
    }

    fn match_speech(&self, mut b: &[u8]) -> Option<(usize, [u8; 12])> {
        let supplied = [stock::int(&mut b)? as i32, stock::int(&mut b)? as i32];
        let frequency = stock::int(&mut b)?;
        let index = self.relays.iter().position(|r| r.source == supplied && r.device.channel == frequency)?;
        b = b.strip_prefix(&[1])?;
        if stock::text(&mut b, 2048)? != self.content.as_bytes() {
            return None;
        }
        b = b.strip_prefix(&[0, 0])?;
        let (rgb, tail) = b.split_at_checked(12)?;
        for channel in rgb.chunks_exact(4) {
            let n = f32::from_be_bytes(channel.try_into().ok()?);
            if !(0.0..=1.).contains(&n) {
                return None;
            }
        }
        if tail.len() != 5 || tail[4] != 0 {
            return None;
        }
        Some((index, rgb.try_into().ok()?))
    }
}

impl Host<'_> {
    pub(super) fn publish_radio_silence(&mut self) {
        // Clock::advance durably checkpoints day crossings before this call.
        // Later requesters receive the projected flag in their initial table.
        let frame = self.world.pack.assets.radio_channels();
        if !matches!(stations(&frame, |_, _, _| Some(())), Some(None | Some(false))) {
            return;
        }
        for peer in &mut self.live {
            if peer.checked && peer.extras & 2 != 0
                && matches!(peer.phase, Phase::Loading | Phase::Active { .. })
            {
                peer.notify(vec![134, 1, 40, 1]);
            }
        }
    }
    pub(super) fn spoken_wave(&mut self, i: usize, b: &[u8], ms: u64) -> bool {
        if b.len() > 2100 {
            return false;
        }
        let p = &self.live[i];
        let Phase::Active { admission, .. } = p.phase else {
            return false;
        };
        let Some((who, pos, _)) = self.world.viewer(p) else {
            return false;
        };
        let Some(spoken) = p.speech.as_ref() else {
            return true;
        };
        if spoken.admission != admission
            || ms > spoken.until
            || coords(pos) != spoken.source
            || p.overflow
            || self
                .survival
                .summary(who.owner)
                .is_none_or(|(_, hp)| hp <= 0.)
        {
            return true;
        }
        let Some((index, rgb)) = spoken.match_speech(b) else {
            return true;
        };
        let relay = spoken.relays[index];
        if !self.live.iter().any(|holder| {
            matches!(holder.phase, Phase::Active { admission, .. } if admission == relay.admission)
                && Relay::for_player(self, holder, admission, pos, spoken.audible) == Some(relay)
        }) {
            return true;
        }
        let frame = spoken.encode(relay, rgb);
        let pending = self.live[i].speech.as_mut().expect("matched accepted speech");
        pending.relays.swap_remove(index);
        if pending.relays.is_empty() {
            self.live[i].speech = None;
        }
        // Mobile receivers apply their own distance distortion. Exclude the
        // source, unheard devices and the local speech exclusion radius.
        for (j, peer) in self.live.iter_mut().enumerate() {
            if i == j {
                continue;
            }
            let Some((target, there, _)) = self.world.viewer(peer) else {
                continue;
            };
            if distance_squared(coords(there), relay.source) >= 16
                && device_in_range(coords(there), relay.source, relay.device.range)
                && self.world.receives_wave(target, relay.device.channel)
            {
                peer.notify(frame.clone());
            }
        }
        true
    }
}
// The listener snapshot contains only server-owned handhelds on frequencies
// present in the authenticated station catalog. Recheck at delivery because
// publication of a VM batch can retire or change a player's projection.
impl Host<'_> {
    pub(super) fn station_listeners(&self) -> std::collections::BTreeSet<u32> {
        let mut out = std::collections::BTreeSet::new();
        let Some(catalog) = &self.world.pack.items.radios else { return out };
        if self.world.pack.assets.settings.streams & 16 == 0 || self.world.inventory.is_some() {
            return out;
        }
        for peer in &self.live {
            let Some((who, _, _)) = self.world.viewer(peer) else { continue };
            let Some((id, freq)) = self.world.listening_radio(who) else { continue };
            if !peer.overflow && peer.known_keys.contains(&id)
                && catalog.stations.iter().any(|s| s.frequency == freq)
            {
                out.insert(freq);
            }
        }
        out
    }

    pub(super) fn publish_programs(&mut self, frames: Vec<(u32, Vec<u8>)>) {
        if frames.is_empty() { return; }
        for peer in &mut self.live {
            let Some((who, _, _)) = self.world.viewer(peer) else { continue };
            let Some((id, freq)) = self.world.listening_radio(who) else { continue };
            if !peer.overflow && peer.known_keys.contains(&id)
                && let Some((_, bytes)) = frames.iter().find(|(hz, _)| *hz == freq)
            {
                peer.notify(bytes.clone());
            }
        }
    }
}

pub(super) fn program_frame(hz: u32, text: &str, codes: Option<&str>, color: [f32;3]) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() > 2048 || text.chars().any(char::is_control)
        || codes.is_some_and(|s| s.len() > 512 || s.chars().any(char::is_control))
        || !color.iter().all(|v| (0.0..=1.0).contains(v))
    {
        return None;
    }
    let mut out = crate::server::network_frame::PacketKind::WaveSignal.start_packet();
    out.extend([0;8]); // Fixed source for a non-spatial station broadcast.
    out.extend(hz.to_be_bytes());
    out.push(1);
    stock::utf(&mut out, text.as_bytes());
    out.extend([0, u8::from(codes.is_some())]);
    if let Some(value) = codes {
        stock::utf(&mut out, value.as_bytes());
    }
    for value in color { out.extend(value.to_be_bytes()); }
    out.extend((-1i32).to_be_bytes());
    out.push(0);
    Some(out)
}
