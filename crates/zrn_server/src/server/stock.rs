//! Build 42.22.2, one local vanilla slot. Rust builds the application messages;
//! the offline asset compiler writes world components, not captured packets.
use super::starter::Starter;
use std::collections::VecDeque;
use std::io::{self, Read};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub x: i16,
    pub y: i16,
    // Derived from the committed tile and immutable surface, not the packet.
    pub z: f32,
}

impl Position {

    pub(super) fn tile(self) -> (i32, i32, i32) {
        (self.x.into(), self.y.into(), self.z.floor() as i32)
    }
    /// Ordinary single-player connection, after the temporary loading area
    /// is cleared. This is an inclusive tile square, not a chunk subscription.
    /// Tile centers share the same half-tile offset, so integer deltas are exact.
    pub(super) fn relevant(self, target: Self, width: u8) -> bool {
        let radius = u16::from(width.clamp(12, 20) / 2 + 2) * 8;
        self.x.abs_diff(target.x) <= radius && self.y.abs_diff(target.y) <= radius
    }
    pub(super) fn center(self) -> [f32; 3] {
        [f32::from(self.x) + 0.5, f32::from(self.y) + 0.5, self.z]
    }
    // Replicate a committed tile, not client-supplied prediction, animation,
    // disconnect, or vehicle state. All lifecycle updates share ordered lane 0.
    pub(super) fn movement(self, online: i16) -> Vec<u8> {
        self.motion(online, false)
    }
    pub(super) fn motion(self, online: i16, asleep: bool) -> Vec<u8> {
        let mut f = crate::server::network_frame::PacketKind::PlayerUpdateReliable.start_packet();
        f.extend(online.to_be_bytes());
        f.push(u8::from(!asleep));
        for n in self.center() {
            f.extend(n.to_be_bytes());
        }
        f.extend([0; 13]); // direction, move angle, speed and distance
        f.extend((i16::from(asleep) << 2).to_be_bytes());
        f.extend([0; 2]); // vars and disconnect
        f.extend((-1i16).to_be_bytes());
        f
    }
}

#[derive(Clone)]
pub struct StockProfile {
    pub position: Position,
    pub body: Vec<u8>,
}

const LOGIN: &[u8] = &[0x86, 0, 1];
pub const CHECKSUM: &[u8] = &[0x86, 0, 0];
const REQUEST_DATA: &[u8] = &[0x86, 0, 43];
const LOBBY_FILES: usize = 5;

pub fn request(frame: &[u8]) -> Option<(u8, u8)> {
    let &[kind, id] = frame.strip_prefix(REQUEST_DATA)? else {
        return None;
    };
    (matches!(kind, 1 | 4) && usize::from(id) <= LOBBY_FILES).then_some((kind, id))
}
pub(super) const MAX_ASSETS: usize = 2 << 20;
const PART_SIZE: usize = 1024;
const ACK_INTERVAL: usize = 200 * PART_SIZE;

// The connection owns its place in a frozen image. An acknowledgement
// cannot choose an offset or advance another peer's transfer.
#[derive(Default)]
pub(super) struct LobbyTransfer {
    id: u8,
    image: Vec<u8>,
    sent: usize,
    queued: usize,
    deadline: Option<u64>,
    details_echo: Option<u8>,
}
impl LobbyTransfer {
    // 42.22.2 sendNextRequest retains the received kind for ConnectionDetails.
    // The client writes just the two enums, even for a multipart transfer.
    pub(super) fn accept_details_reply(&mut self, frame: &[u8]) -> bool {
        match frame.strip_prefix(REQUEST_DATA) {
            // Bootstrap already queued dataset zero. Never requeue it on request.
            Some(&[1, 0]) => true,
            Some(&[kind, 0]) if self.details_echo == Some(kind) => {
                self.details_echo = None;
                true
            }
            _ => false,
        }
    }

    pub(super) fn pending(&self) -> bool {
        self.queued != 0 || self.deadline.is_some()
    }
    pub(super) fn expired(&self, ms: u64) -> bool {
        self.deadline.is_some_and(|end| ms >= end)
    }
    pub(super) fn abandon(&mut self) {
        *self = Self::default();
    }
    pub(super) fn enqueue_file(&mut self, frames: &mut VecDeque<Vec<u8>>, id: u8, bytes: &[u8]) {
        self.id = id;
        self.details_echo = None;
        self.sent = 0;
        self.deadline = None;
        if bytes.len() < PART_SIZE {
            let mut frame = Vec::with_capacity(5 + bytes.len());
            frame.extend(REQUEST_DATA);
            frame.extend([2, id]);
            frame.extend(bytes);
            frames.push_back(frame);
            self.queued = 1;
        } else {
            // Retain one immutable copy only when a further window is needed.
            if bytes.len() > ACK_INTERVAL {
                self.image = bytes.to_vec();
            }
            self.send_window(frames, bytes);
        }
    }
    fn send_window(&mut self, frames: &mut VecDeque<Vec<u8>>, image: &[u8]) {
        let end = image.len().min(self.sent + ACK_INTERVAL);
        let before = frames.len();
        frames.extend(parts(self.id, image, self.sent..end));
        self.queued += frames.len() - before;
        self.sent = end;
    }
    pub(super) fn accepted(&mut self, frame: &[u8], ms: u64) {
        if self.queued == 0 || !frame.starts_with(REQUEST_DATA)
            || frame.get(4) != Some(&self.id) || !matches!(frame.get(3), Some(2 | 3)) {
            return;
        }
        self.queued -= 1;
        if self.queued == 0 {
            if self.sent < self.image.len() {
                self.deadline = Some(ms.saturating_add(60_000));
            } else if self.id == 0 {
                // Only the last window permits one echo of the actual outbound kind.
                self.details_echo = Some(frame[3]);
            }
        }
    }
    pub(super) fn acknowledge(&mut self, id: u8, frames: &mut VecDeque<Vec<u8>>, ms: u64) -> bool {
        // The client can acknowledge an exact multiple even after completion.
        if self.id != id || self.deadline.is_none() { return true; }
        if self.expired(ms) { return false; }
        self.deadline = None;
        let image = std::mem::take(&mut self.image);
        self.send_window(frames, &image);
        if self.sent < image.len() { self.image = image; }
        true
    }
}
fn parts(id: u8, image: &[u8], range: std::ops::Range<usize>) -> impl Iterator<Item=Vec<u8>> + '_ {
    let start = range.start;
    image[range].chunks(PART_SIZE).enumerate().map(move |(n, data)| {
        file_fragment(id, image.len(), start + n * PART_SIZE, data)
    })
}
fn file_fragment(id: u8, size: usize, offset: usize, bytes: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(17 + bytes.len());
    frame.extend(REQUEST_DATA);
    frame.extend([3, id]);
    frame.extend((size as u32).to_be_bytes());
    frame.extend((offset as u32).to_be_bytes());
    frame.extend((bytes.len() as u32).to_be_bytes());
    frame.extend(bytes);
    frame
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (value, rest) = input.split_at_checked(n)?;
    *input = rest;
    Some(value)
}
fn short(input: &mut &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes(take(input, 2)?.try_into().ok()?))
}
pub(super) fn int(input: &mut &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(take(input, 4)?.try_into().ok()?))
}
pub(super) fn text<'a>(input: &mut &'a [u8], limit: usize) -> Option<&'a [u8]> {
    let n = usize::from(short(input)?);
    if n > limit {
        return None;
    }
    take(input, n)
}
pub(super) fn utf(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    out.extend_from_slice(value);
}

pub(super) const LOG_COMMAND: (&str, &str) = ("ISLogSystem", "writeLog");

// Only routing metadata is shared. Each handler validates its own arguments.
pub(super) fn command_route(frame: &[u8]) -> Option<(&str, &str)> {
    let [0x86, 0, 198, 0 | 0xff, rest @ ..] = frame else {
        return None;
    };
    let mut b = rest;
    let module = text(&mut b, 48)?;
    let method = text(&mut b, 48)?;
    if [module, method]
        .iter()
        .any(|s| s.is_empty() || !s.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_'))
    {
        return None;
    }
    Some((std::str::from_utf8(module).ok()?, std::str::from_utf8(method).ok()?))
}

pub struct Login<'a> {
    pub username: &'a str,
    pub credential: &'a [u8],
    pub version: &'a str,
}
impl<'a> Login<'a> {
    pub fn parse(frame: &'a [u8]) -> Option<Self> {
        let mut data = frame.strip_prefix(LOGIN)?;
        let username = std::str::from_utf8(text(&mut data, 32)?).ok()?;
        let credential = text(&mut data, 128)?;
        let version = std::str::from_utf8(text(&mut data, 32)?).ok()?;
        if int(&mut data)? != 1 || !data.is_empty() || !(12..=128).contains(&credential.len()) {
            return None;
        }
        Some(Self {
            username,
            credential,
            version,
        })
    }
}

pub struct Assets {
    pub(super) settings: super::settings::Settings,
    pub lua: [u8; 32],
    pub scripts: [u8; 32],
    animations: [u8; 32],
    reset: [u8; 4],
    spawn: [u8; 12],
    sections: [Vec<u8>; 8],
    regions: Vec<Vec<u8>>,
    lobby: [Vec<u8>; LOBBY_FILES],
    fishing: Vec<u8>,
    radio_channels: Vec<u8>,
}
impl Assets {
    pub fn load(dir: &Path, expected: &[u8; 32]) -> io::Result<Self> {
        let f = std::fs::File::open(dir.join("stock-world.data"))?;
        let mut buf = Vec::new();
        f.take(MAX_ASSETS as u64 + 1).read_to_end(&mut buf)?;
        if buf.len() <= MAX_ASSETS
            && ring::digest::digest(&ring::digest::SHA256, &buf).as_ref() == expected
            && let Some(pack) = Self::decode(&buf)
        {
            return Ok(pack);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "stock assets invalid or for a different configuration/world; prepare a new stock profile",
        ))
    }
    pub(super) fn decode(mut b: &[u8]) -> Option<Self> {
        if take(&mut b, 8)? != b"PZDATA06" {
            return None;
        }
        // The independently pinned whole-file digest covers both fields.
        let _world_id = take(&mut b, 32)?;
        let _config_hash = take(&mut b, 32)?;
        let lua = take(&mut b, 32)?.try_into().ok()?;
        let scripts = take(&mut b, 32)?.try_into().ok()?;
        let animations = take(&mut b, 32)?.try_into().ok()?;
        let reset = take(&mut b, 4)?.try_into().ok()?;
        let spawn = take(&mut b, 12)?.try_into().ok()?;
        fn block(b: &mut &[u8]) -> Option<Vec<u8>> {
            let n = int(b)? as usize;
            if n == 0 {
                return None;
            }
            Some(take(b, n)?.to_vec())
        }
        let mut sections = std::array::from_fn(|_| Vec::new());
        for s in &mut sections {
            *s = block(&mut b)?;
        }
        let count = int(&mut b)?;
        if !(1..=16).contains(&count) {
            return None;
        }
        let mut regions = Vec::new();
        for _ in 0..count {
            regions.push(block(&mut b)?);
        }
        let mut lobby = std::array::from_fn(|_| Vec::new());
        for file in &mut lobby {
            *file = block(&mut b)?;
        }
        let fishing = block(&mut b)?;
        let radio_channels = block(&mut b)?;
        b.is_empty().then_some(Self {
            settings: super::settings::Settings::from_public(&sections[1])?,
            lua,
            scripts,
            animations,
            reset,
            spawn,
            sections,
            regions,
            lobby,
            fishing,
            radio_channels,
        })
    }
    pub(super) fn base_settings(&self) -> Option<super::settings::Settings> {
        super::settings::Settings::from_public(&self.sections[1])
    }
    pub(super) fn sandbox(&self) -> &[u8] {
        &self.sections[2]
    }
    pub(super) fn survival_rules(&self) -> io::Result<super::survival::Rules> {
        fn parse(mut input: &[u8]) -> Option<super::survival::Rules> {
            if take(&mut input, 4)? != b"SAND" || int(&mut input)? != 251 || int(&mut input)? != 6 {
                return None;
            }
            let count = int(&mut input)?;
            if count > 4096 {
                return None;
            }
            let (mut day, mut decrease, mut nutrition) = (None, None, None);
            let (mut mortality, mut transmission, mut severity) = (None, None, None);
            let (mut decay, mut zombies) = (None, None);
            let mut endurance = None;
            for _ in 0..count {
                let name = text(&mut input, 1024)?;
                let raw = text(&mut input, 32767)?;
                let value = || std::str::from_utf8(raw).ok();
                match name {
                    b"DayLength" if day.is_none() => day = Some(value()?.parse().ok()?),
                    b"StatsDecrease" if decrease.is_none() => decrease = Some(value()?.parse().ok()?),
                    b"Nutrition" if nutrition.is_none() => nutrition = Some(value()?.parse().ok()?),
                    b"ZombieLore.Mortality" if mortality.is_none() => mortality = Some(value()?.parse().ok()?),
                    b"ZombieLore.Transmission" if transmission.is_none() => transmission = Some(value()?.parse().ok()?),
                    b"InjurySeverity" if severity.is_none() => severity = Some(value()?.parse().ok()?),
                    b"DecayingCorpseHealthImpact" if decay.is_none() => decay = Some(value()?.parse().ok()?),
                    b"ZombieHealthImpact" if zombies.is_none() => zombies = Some(value()?.parse().ok()?),
                    b"EndRegen" if endurance.is_none() => endurance = Some(value()?.parse().ok()?),
                    b"EndRegen" => return None,
                    b"DecayingCorpseHealthImpact" | b"ZombieHealthImpact" => return None,
                    b"DayLength" | b"StatsDecrease" | b"Nutrition" | b"ZombieLore.Mortality"
                    | b"ZombieLore.Transmission" | b"InjurySeverity" => return None,
                    _ => (),
                }
            }
            super::survival::Rules::new(day?, decrease.unwrap_or(3), nutrition.unwrap_or(false))?
                .injuries(mortality.unwrap_or(5), transmission.unwrap_or(1), severity.unwrap_or(2))?
                .exposure(decay.unwrap_or(3), zombies.unwrap_or(false))?
                .endurance(endurance.unwrap_or(3))
        }
        parse(&self.sections[2])
            .map(|rules| rules.sleep(self.settings.sleep_allowed, self.settings.sleep_needed))
            .ok_or_else(|| io::Error::other("invalid survival settings"))
    }
    pub(super) fn clock_rules(&self) -> io::Result<super::clock::Rules> {
        fn parse(mut input: &[u8], time: &[u8]) -> Option<super::clock::Rules> {
            if take(&mut input, 4)? != b"SAND" || int(&mut input)? != 251 || int(&mut input)? != 6 {
                return None;
            }
            let count = int(&mut input)?;
            if count > 4096 {
                return None;
            }
            let mut length = None;
            let mut months = None;
            let mut shut = None;
            let mut radius = None;
            let mut vertical = None;
            let mut consumption = None;
            let mut exterior = None;
            let mut water = None;
            let mut bulb_life = None;
            let mut rot_speed = None;
            for _ in 0..count {
                let name = text(&mut input, 1024)?;
                let raw = text(&mut input, 32767)?;
                let value = || std::str::from_utf8(raw).ok();
                match name {
                    b"DayLength" if length.is_none() => length = Some(value()?.parse().ok()?),
                    b"TimeSinceApo" if months.is_none() => months = Some(value()?.parse().ok()?),
                    b"ElecShutModifier" if shut.is_none() => shut = Some(value()?.parse().ok()?),
                    b"AllowExteriorGenerator" if exterior.is_none() => {
                        exterior = Some(value()?.parse::<bool>().ok()?)
                    }
                    b"FoodRotSpeed" if rot_speed.is_none() => {
                        rot_speed = Some(match raw {
                            b"1" => 1.7,
                            b"2" => 1.4,
                            b"3" => 1.,
                            b"4" => 0.7,
                            b"5" => 0.4,
                            _ => return None,
                        });
                    }
                    b"LightBulbLifespan" if bulb_life.is_none() => {
                        bulb_life = Some(value()?.parse::<f64>().ok()?)
                    }
                    b"WaterShutModifier" if water.is_none() => {
                        water = Some(value()?.parse::<i32>().ok()?)
                    }
                    b"GeneratorTileRange" if radius.is_none() => {
                        radius = Some(value()?.parse::<i32>().ok()?)
                    }
                    b"GeneratorVerticalPowerRange" if vertical.is_none() => {
                        vertical = Some(value()?.parse::<i32>().ok()?)
                    }
                    b"GeneratorFuelConsumption" if consumption.is_none() => {
                        consumption = Some(value()?.parse::<f32>().ok()?)
                    }
                    b"GeneratorTileRange"
                    | b"GeneratorVerticalPowerRange"
                    | b"GeneratorFuelConsumption"
                    | b"AllowExteriorGenerator"
                    | b"WaterShutModifier"
                    | b"LightBulbLifespan"
                    | b"FoodRotSpeed"
                    | b"DayLength"
                    | b"TimeSinceApo"
                    | b"ElecShutModifier" => return None,
                    _ => (),
                }
            }
            text(&mut input, 32767)?;
            if !input.is_empty() {
                return None;
            }
            let mut rules = super::clock::Rules::new(time, length?, months?, shut?)?;
            rules.exterior = exterior.unwrap_or(true);
            rules.water_shut = water.unwrap_or(14);
            rules.bulb_life = bulb_life.unwrap_or(1.);
            rules.rot_speed = rot_speed.unwrap_or(1.);
            if !(0.0..=1000.).contains(&rules.bulb_life) {
                return None;
            }
            if rules.water_shut < -1 {
                return None;
            }
            rules.radius = radius.unwrap_or(20);
            rules.vertical = vertical.unwrap_or(3);
            if !(1..=15).contains(&rules.vertical) {
                return None;
            }
            rules.consumption = consumption.unwrap_or(0.1);
            ((0..=100).contains(&rules.radius) && (0.0..=100.0).contains(&rules.consumption))
                .then_some(rules)
        }
        parse(&self.sections[2], &self.sections[3])
            .ok_or_else(|| io::Error::other("invalid or unsupported prepared day/power settings"))
    }
    pub(super) fn role_bytes(&self) -> &[u8] { &self.sections[0] }
    pub(super) fn dictionary(&self) -> &[u8] {
        &self.sections[7]
    }
    // RequestData.RadioData is lobby file three. Use this exact ID order
    // when assigning recorded media to newly created inventory items.
    pub(super) fn recorded_media(&self) -> &[u8] {
        &self.lobby[2]
    }
    pub(super) fn wild_food(&self) -> Option<(&str, &str)> {
        let mut b = self.sections[6].as_slice();
        let berry = std::str::from_utf8(text(&mut b, 64)?).ok()?;
        let mushroom = std::str::from_utf8(text(&mut b, 64)?).ok()?;
        b.is_empty().then_some((berry, mushroom))
    }
    pub(super) fn spawn_tile(&self) -> [i32; 3] {
        let [x, y, z] = self.spawn.as_chunks::<4>().0 else { unreachable!() };
        [*x, *y, *z].map(i32::from_be_bytes)
    }
    pub(super) fn verify_key_dictionary(&self, audit: super::terrain::Audit) -> io::Result<()> {
        // The prepared dictionary precedes item decoding on both ends.
        const KEY_DICTIONARY: [u8; 32] = [
            0xb7, 0x29, 0x13, 0x7e, 0xf3, 0xfd, 0x9c, 0xfe, 0x2c, 0x50, 0x3b, 0xad, 0x05, 0xb8,
            0x8b, 0xe5, 0x6f, 0xfd, 0xe0, 0xed, 0xa3, 0xb1, 0x82, 0xa7, 0x76, 0x7f, 0xe9, 0x70,
            0x0f, 0x79, 0x3b, 0x63,
        ];
        if audit == super::terrain::Audit::Expanded
            && ring::digest::digest(&ring::digest::SHA256, &self.sections[7]).as_ref()
                != KEY_DICTIONARY
        {
            return Err(io::Error::other("unsupported building key dictionary"));
        }
        Ok(())
    }
    pub(super) fn xp_rates(&self) -> io::Result<super::survival::progression::Rates> {
        super::survival::progression::Rates::parse(&self.sections[2])
            .ok_or_else(|| io::Error::other("invalid sandbox XP multiplier settings"))
    }
    pub(super) fn climate_rules(&self) -> io::Result<super::climate::Rules> {
        super::climate::Rules::parse(&self.sections[2], &self.sections[4])
            .ok_or_else(|| io::Error::other("invalid sandbox climate options"))
    }
    pub(super) fn time(&self, clock: &super::clock::Clock) -> Vec<u8> {
        let mut body = self.sections[3].clone();
        clock.project(&mut body);
        body
    }
    pub(super) fn prepared_objects(&self) -> &[u8] { &self.sections[5] }
    pub(super) fn bootstrap(&self, slot: u8, clock: &super::clock::Clock, global_objects:Option<&[u8]>,spawn:Option<[i32;3]>, transfer:&mut LobbyTransfer) -> VecDeque<Vec<u8>> {
        let mut frames = VecDeque::new();
        for (i, table) in self.regions.iter().enumerate() {
            let mut f = vec![0x86, 0, SPAWN_REGION];
            f.extend_from_slice(&((i + 1) as u32).to_be_bytes());
            f.extend_from_slice(table);
            frames.push_back(f);
        }
        let mut b = Vec::new();
        b.push(0);
        b.extend_from_slice(&(self.settings.capacity as u32).to_be_bytes());
        b.extend_from_slice(&[0, slot]);
        b.extend_from_slice(&self.sections[0]);
        utf(&mut b, b"Muldraugh, KY");
        b.extend_from_slice(&0_u32.to_be_bytes());
        if let Some(point)=spawn {
            for c in point {b.extend(c.to_be_bytes())}
        } else {b.extend_from_slice(&self.spawn)}
        self.settings.encode_for_spawn(&mut b,spawn);
        b.extend_from_slice(&self.sections[2]);
        b.extend(self.time(clock));
        b.extend_from_slice(&self.sections[4]);
        b.extend_from_slice(global_objects.unwrap_or_else(||self.prepared_objects()));
        b.extend_from_slice(&self.reset);
        b.extend_from_slice(&self.sections[6]);
        b.extend_from_slice(&self.sections[7]);
        transfer.enqueue_file(&mut frames, 0, &b);
        frames
    }
    pub(super) fn connected(
        &self,
        starter: &Starter,
        id: super::Identity,
        username: &str,
        profile: &StockProfile,
        local: Option<&super::clock::Clock>,
    ) -> io::Result<Vec<u8>> {
        let time = local.map(|clock| self.time(clock));
        starter
            .connected(id, username, profile, time.as_deref(), &self.sections[0])
            .ok_or_else(|| io::Error::other("unsupported stock character projection"))
    }
    pub(super) fn empty_symbol_catalog(&self) -> bool {
        self.lobby[3].as_slice() == [0; 5]
    }
    pub(super) fn fresh_visits(&self) -> bool {
        self.lobby[4].as_slice() == [0; 8]
    }
    pub(super) fn map_parts(&self, peer: &mut super::Peer, image: &[u8]) -> bool {
        if !self.empty_symbol_catalog() || peer.file != 3 || peer.lobby_data.pending() {
            return false;
        }
        peer.lobby_data.enqueue_file(&mut peer.out, 4, image);
        true
    }
    pub(super) fn visit_parts(&self, peer: &mut super::Peer, image: &[u8]) -> bool {
        if !self.fresh_visits() || image.len() > 64 * 1024
            || peer.file != 4 || !peer.checked || peer.lobby_data.pending() {
            return false;
        }
        peer.lobby_data.enqueue_file(&mut peer.out, 5, image);
        true
    }
    pub(super) fn lobby_file(&self, id: u8, peer: &mut super::Peer) -> bool {
        let Some(file) = id
            .checked_sub(1)
            .and_then(|i| self.lobby.get(usize::from(i)))
        else {
            return false;
        };
        peer.lobby_data.enqueue_file(&mut peer.out, id, file);
        true
    }
    pub fn radio_channels(&self) -> Vec<u8> {
        let mut frame = crate::server::network_frame::PacketKind::RadioServerData.start_packet();
        frame.extend_from_slice(&self.radio_channels);
        frame
    }
    pub fn fishing_state(&self) -> Vec<u8> {
        let mut frame = crate::server::network_frame::PacketKind::FishingData.start_packet();
        frame.extend_from_slice(&self.fishing);
        frame
    }

    // Only accept when all three pinned, server-side content manifests match.
    pub fn checksums_match(&self, frame: &[u8]) -> bool {
        let Some(mut b) = frame.strip_prefix(CHECKSUM) else {
            return false;
        };
        short(&mut b) == Some(1)
            && text(&mut b, 32) == Some(&self.lua[..])
            && text(&mut b, 32) == Some(&self.scripts[..])
            && text(&mut b, 32) == Some(&self.animations[..])
            && b.is_empty()
    }
}

/// 42.22.2 public LoadPlayerProfile writer, verified with a copied stock DB.
/// The saved body is server-generated. Its saved coordinates (IsoPlayer.save
/// offsets verified by StarterBake) must agree with the authoritative tile.
pub fn player_profile(slot: u8, username: &str, profile: Option<StockProfile>) -> Option<Vec<u8>> {
    saved_profile(slot, username, profile, false)
}
pub(super) fn saved_profile(
    slot: u8,
    username: &str,
    profile: Option<StockProfile>,
    dead: bool,
) -> Option<Vec<u8>> {
    let Some(StockProfile { position, mut body }) = profile else {
        return Some(vec![0x86, 0, 4, 0, slot]);
    };
    if slot != 0
        || username.is_empty()
        || username.len() > 32
        || !(128..=65_536).contains(&body.len())
    {
        return None;
    }
    let coords = position.center();
    let mut frame = vec![0x86, 0, 4, 1, slot];
    for (at, value) in [10, 14, 18].into_iter().zip(coords) {
        let bytes = value.to_be_bytes();
        frame.extend_from_slice(&bytes);
        body[at..at + 4].copy_from_slice(&bytes);
    }
    frame.extend_from_slice(&251_u32.to_be_bytes()); // IsoWorld.WorldVersion on 42.22.2
    frame.push(u8::from(dead));
    utf(&mut frame, username.as_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    Some(frame)
}





/// Static default chat UI for each supported 42.22.2 no-Steam entry.
/// No account strings or messages are sent and there is no chat relay.
/// Verified against the official pre-ConnectedPlayer trace from two fresh worlds.
pub fn enqueue_entry_chat(out: &mut VecDeque<Vec<u8>>) {
    let mut init = vec![0x86, 1, 13, 0, 2]; // InitPlayerChat, two tab definitions
    for (id, title) in [
        (1_u16, b"UI_chat_admin_tab_title_id".as_slice()),
        (0, b"UI_chat_main_tab_title_id".as_slice()),
    ] {
        init.extend_from_slice(&id.to_be_bytes());
        utf(&mut init, title);
    }
    out.push_back(init);

    // Ordered default joins: say, shout, general, server, radio. The numeric
    // fields are wire values; preserve the official RGB float bit patterns.
    let channels: [(u32, u16, [u32; 3], &[u8]); 5] = [
        (
            2,
            1,
            [0x3f800000; 3],
            b"\x01\x01\x01\x01\x00\x01\x01\x01\x01\x01\x41\xf0\x00\x00\x01\x41\x70\x00\x00",
        ),
        (
            3,
            2,
            [0x3f800000, 0x3e4ccccd, 0x3e4ccccd],
            b"\x01\x00\x00\x00\x00\x00\x01\x01\x01\x01\x42\x70\x00\x00\x01\xbf\x80\x00\x00",
        ),
        (
            0,
            0,
            [0x3f800000, 0x3f25a5a6, 0],
            b"\x01\x00\x00\x01\x01\x01\x00\x01\x01\x01\xbf\x80\x00\x00\x00",
        ),
        (
            8,
            5,
            [0, 0x3f008081, 0x3f800000],
            b"\x01\x00\x00\x01\x00\x00\x00\x00\x00\x01\xbf\x80\x00\x00\x00",
        ),
        (
            6,
            3,
            [0x3f333333; 3],
            b"\x01\x00\x01\x01\x00\x01\x00\x00\x01\x01\xbf\x80\x00\x00\x00",
        ),
    ];
    for (kind, tab, rgb, settings) in channels {
        let mut join = vec![0x86, 1, 14]; // PlayerJoinChat
        join.extend_from_slice(&kind.to_be_bytes());
        join.extend_from_slice(&0_u32.to_be_bytes());
        join.extend_from_slice(&tab.to_be_bytes());
        join.extend_from_slice(&[1, 1]);
        for bits in rgb.into_iter().chain([0x3f800000]) {
            join.extend_from_slice(&bits.to_be_bytes());
        }
        utf(&mut join, b"Dialogue");
        join.extend_from_slice(settings);
        out.push_back(join);
        out.push_back(vec![0x86, 1, 19, 0, 0]); // AddChatTab, public tab 0
    }
}



const SPAWN_REGION: u8 = 0x75; // PacketType.SpawnRegion.doPacket on 42.22.2
pub const DENIED: &[u8] = b"\x86\x00\x66\x00\x0cUnauthorized";
pub const CHECKSUM_MATCH: &[u8] = b"\x86\x00\x00\x00\x01\x01\x01\x01";
