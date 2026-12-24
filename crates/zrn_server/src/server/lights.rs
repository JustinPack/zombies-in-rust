//! Fixed room lighting. A room owns one durable setting; individual switches
//! are independently streamed, evicted and authorized. No separate sparse
//! state record exists for IsoLightSwitch in v251.
use super::*;
use crate::persistence::objects::LightState;
use std::collections::BTreeMap;
use terrain::Audit;

type Coord = (i32, i32);
// Only these sites also have an audited adjacent approach on the same side
// of the wall. Other sites require the player on the switch tile itself.
const HOUSE: [(Coord, Coord, u8); 5] = [
    ((10770, 10276), (10769, 10276), 1),
    ((10772, 10268), (10771, 10268), 1),
    ((10769, 10269), (10769, 10268), 1),
    ((10772, 10269), (10772, 10270), 2),
    ((10771, 10274), (10771, 10275), 2),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct RoomId {
    x: i16,
    y: i16,
    index: i16,
}
impl RoomId {
    fn serialized(bytes: &[u8]) -> Option<Self> {
        // Serialized RoomID packs Y before X. The owning cell is NOT
        // necessarily the cell containing the switch's square.
        let y = i16::from_be_bytes(bytes.get(..2)?.try_into().ok()?);
        let x = i16::from_be_bytes(bytes.get(2..4)?.try_into().ok()?);
        let index = i16::try_from(i32::from_be_bytes(bytes.get(4..8)?.try_into().ok()?)).ok()?;
        Some(Self { x, y, index })
    }
    fn decode(bytes: &[u8]) -> Option<Self> {
        let Self { x, y, index } = Self::serialized(bytes)?;
        // Audited Muldraugh lot-header bounds. Reject unassigned, generated
        // and partial perimeter rooms rather than activate a partial circuit.
        let count = match (x, y) {
            (41, 39) => 314,
            (41, 40) => 359,
            (42, 39) => 320,
            (42, 40) => 86,
            _ => return None,
        };
        if !(0..count).contains(&index) || matches!((x, y, index), (41, 39, 152) | (42, 39, 70)) {
            return None;
        }
        Some(Self { x, y, index })
    }
    fn key(self, audit: Audit) -> i32 {
        // Original saves use local indices in their one authorized cell.
        // Expanded world: 8 bits per audited cell component, 15 for index.
        if audit == Audit::Original {
            i32::from(self.index)
        } else {
            (i32::from(self.x) << 23) | (i32::from(self.y) << 15) | i32::from(self.index)
        }
    }
    fn meta(self, on: bool) -> Vec<u8> {
        crate::server::network_frame::PacketKind::record_meta_grid(self.x,self.y,self.index,on)
    }
    fn house(self) -> Option<(Coord, Coord, u8)> {
        if (self.x, self.y) != (42, 40) {
            return None;
        }
        HOUSE.get(usize::try_from(self.index - 23).ok()?).copied()
    }
}

#[derive(Clone, Copy)]
struct Switch {
    tile: Coord,
    approach: Coord,
    z: i32,
    index: u8,
    at: usize,
    // Local projection identity, never used as a save key or a wire ID.
    site: i32,
}
impl Switch {
    fn chunk(self) -> Coord {
        (self.tile.0 / 8, self.tile.1 / 8)
    }
    fn sync(self, on: bool) -> Vec<u8> {
        crate::server::terrain::object_sync_frame([self.tile.0, self.tile.1, self.z], self.index, u8::from(on))
    }
}

// Only unmodified fixed wall-switch layouts. A room with even one other
// lightRoom fixture is excluded as a whole, not silently split in two.
fn fixed(bytes: &[u8]) -> Option<bool> {
    let b = bytes.get(..31)?;
    if b[..6] != [0, 1, 29, 0, 0, 0x88]
        || b[6] > 7
        || b[7..9] != [0, 1]
        || b[17] > 1
        || b[18] != 0
        || b[19..] != [255; 12]
    {
        return None;
    }
    Some(b[17] == 1)
}
struct Circuit {
    id: RoomId,
    switches: Vec<Switch>,
    baked: bool,
    state: LightState,
}
impl Circuit {
    fn active(&self) -> bool {
        self.state.active(self.baked)
    }
    fn publish(&self, map: &mut Map) {
        for group in self.switches.chunk_by(|a, b| a.chunk() == b.chunk()) {
            map.publish_lights(
                group[0].chunk(),
                group.iter().map(|s| (s.site, s.at)),
                self.active(),
                self.baked,
            );
        }
    }
    // A stock switch sync sets every loaded switch in the same room.
    // Choose one visible representative and issue one MetaGrid update,
    // even if several members of this circuit are subscribed.
    fn update(&self, peer: &mut Peer, source: Option<Switch>, origin: bool) {
        let on = self.active();
        let mut representative = None;
        for &s in &self.switches {
            if let Some(seen) = peer.downloads.seen_lights.get_mut(&s.site)
                && (*seen != on || source.is_some())
            {
                *seen = on;
                if representative.is_none() || source.is_some_and(|src| src.site == s.site) {
                    representative = Some(s);
                }
            }
        }
        if let Some(s) = representative {
            if !origin
                || self
                    .switches
                    .iter()
                    .any(|s| peer.downloads.refreshing(s.chunk()))
            {
                peer.notify(s.sync(on));
            }
            peer.notify(self.id.meta(on));
            for member in &self.switches {
                peer.downloads
                    .ordered_light(member.chunk(), member.site, on);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Lights {
    keys: Vec<i32>,
    rooms: Vec<Circuit>,
    lookup: HashMap<(Coord, i32, u8), (usize, usize)>,
    site_rooms: Vec<usize>,
}
fn invalid() -> io::Error {
    io::Error::other("invalid prepared light directory")
}
impl Lights {
    fn directory(map: &Map) -> io::Result<Self> {
        let audit = map.audit();
        let mut groups = BTreeMap::<(bool, RoomId), Vec<(Switch, Option<bool>)>>::new();
        for (tile, obj, raw) in map.room_switches() {
            let generated = map.generated(tile);
            let bytes = &raw[obj.payload + 1..];
            // A generated room ID comes directly from a checked LOTH rectangle,
            // not the four-cell bounds of the prepared bake. Never treat a
            // sentinel, outdoor switch or unknown bake as a new room.
            let id = if generated {
                RoomId::serialized(bytes).filter(|id| {
                    audit != Audit::None
                        && id.index >= 0
                        && (0..=127).contains(&id.x)
                        && (0..=127).contains(&id.y)
                })
            } else {
                RoomId::decode(bytes)
            };
            let Some(id) = id else {
                continue;
            };
            let house = id
                .house()
                .filter(|&(xy, _, slot)| xy == tile && slot == obj.slot);
            if !generated && audit == Audit::Original && house.is_none() {
                continue;
            }
            let switch = Switch {
                tile,
                z: i32::from(obj.square).div_euclid(64),
                approach: house.map_or(tile, |(_, approach, _)| approach),
                index: obj.slot,
                at: obj.payload + 9,
                site: 0,
            };
            let baked = if obj.payload == obj.start + 8 && obj.containers == 0 {
                fixed(&raw[obj.start..])
            } else {
                None
            };
            groups
                .entry((generated, id))
                .or_default()
                .push((switch, baked));
        }
        let mut result = Self::default();
        let mut prepared = (0, 0);
        let mut owners = std::collections::BTreeSet::new();
        for ((generated, id), mut group) in groups {
            // A partial prepared perimeter must not acquire an independent
            // second circuit bearing the same MetaGrid identity.
            if !owners.insert(id) {
                continue;
            }
            let Some(baked) = group[0].1 else { continue };
            if group.iter().any(|(_, value)| *value != Some(baked)) {
                continue;
            }
            group.sort_by_key(|(s, _)| (s.chunk(), s.tile, s.index));
            let mut switches = Vec::new();
            let room = result.rooms.len();
            for (mut s, _) in group {
                if result
                    .lookup
                    .insert((s.tile, s.z, s.index), (room, switches.len()))
                    .is_some()
                {
                    return Err(invalid());
                }
                s.site = result.site_rooms.len() as i32;
                result.site_rooms.push(room);
                switches.push(s);
            }
            let key = if generated {
                i32::MIN | id.key(Audit::Expanded)
            } else {
                prepared.0 += 1;
                prepared.1 += switches.len();
                id.key(audit)
            };
            result.keys.push(key);
            result.rooms.push(Circuit {
                id,
                switches,
                baked,
                state: LightState { key, revision: 0 },
            });
        }
        // Fail closed if the verified directory no longer yields the exact
        // audited set. Unknown bakes do not retain any interactive overlays.
        let expected = match audit {
            Audit::None => (0, 0),
            Audit::Original => (5, 5),
            Audit::Expanded => (701, 724),
        };
        if prepared != expected
            || !result.keys[..prepared.0].windows(2).all(|k| k[0] < k[1])
            || !result.keys[prepared.0..].windows(2).all(|k| k[0] < k[1])
        {
            return Err(invalid());
        }
        Ok(result)
    }

    pub(super) fn powered_switches(&self) -> impl Iterator<Item = (Coord, i32)> + '_ {
        self.rooms
            .iter()
            .filter(|r| r.active())
            .flat_map(|r| r.switches.iter().map(|s| (s.tile, s.z)))
    }
    pub(super) fn verify(map: &Map) -> io::Result<()> {
        Self::directory(map).map(|_| ())
    }
    pub(super) fn open(app: &Application, map: &mut Map) -> io::Result<Self> {
        let mut lights = Self::directory(map)?;
        let states = app
            .store()
            .lights(&lights.keys)
            .map_err(|e| io::Error::other(format!("light restore: {e:?}")))?;
        if states.is_empty() {
            // No versioned stock account marker: do not enable interaction.
            return Ok(Self::default());
        }
        for (room, state) in lights.rooms.iter_mut().zip(states) {
            room.state = state;
            room.publish(map);
        }
        Ok(lights)
    }
    pub(super) fn reconcile(&self, peer: &mut Peer) {
        let mut stale = Vec::new();
        for (&site, &on) in &peer.downloads.seen_lights {
            let room = self.site_rooms[site as usize];
            if self.rooms[room].active() != on {
                stale.push(room);
            }
        }
        stale.sort_unstable();
        stale.dedup();
        for room in stale {
            self.rooms[room].update(peer, None, false);
        }
    }
}
impl Host<'_> {
    pub(super) fn sync_light(&mut self, i: usize, frame: &[u8]) -> io::Result<bool> {
        let peer = &self.live[i];
        let Phase::Active { admission, .. } = peer.phase else {
            return Ok(false);
        };
        if frame.len() != 18 {
            return Ok(false);
        }
        let coord = |at| i32::from_be_bytes(frame[at..at + 4].try_into().unwrap());
        let lights = &mut self.world.lights;
        let Some(&(r, s)) = lights
            .lookup
            .get(&((coord(3), coord(7)), coord(11), frame[15]))
        else {
            return Ok(true);
        };
        let room = &mut lights.rooms[r];
        let switch = room.switches[s];
        if !peer.downloads.seen_lights.contains_key(&switch.site) {
            return Ok(true);
        }
        let current = room.active();
        if frame == switch.sync(current) {
            return Ok(true);
        }
        let access = [switch.tile, switch.approach].map(|(x, y)| (x, y, switch.z));
        // A fixed switch retains the requested room setting across an outage.
        // Without a supply neither direction can actuate the circuit.
        let valid =
            self.world
                .power
                .switch_supply_at(switch.tile, switch.z, self.world.clock.grid())
                && frame == switch.sync(!current)
                && access.iter().any(|&tile| {
                    self.world
                        .app
                        .can_access(&admission, peer.active().unwrap().owner, tile)
                });
        if valid
            && let Some(next) =
                self.world
                    .app
                    .change_light(&admission, access, &lights.keys, room.state)?
        {
            room.state = next;
            room.publish(&mut self.world.map);
            for (j, recipient) in self.live.iter_mut().enumerate() {
                if recipient.active().is_some() {
                    room.update(recipient, Some(switch), i == j);
                }
            }
        } else {
            self.live[i].notify(switch.sync(current));
        }
        Ok(true)
    }
}
