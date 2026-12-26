use super::{Connection, Host, Identity, Lane, NativeSend, Peer, Position};

// Explicit handler outcomes. Only malformed protocol data terminates a
// session; an ordinary denied, stale or unsupported action leaves the
// connection open for the next valid request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PacketOutcome {
    Accepted,
    Denied,
    Stale,
    Unsupported,
    Malformed,
}
impl PacketOutcome {
    pub(super) fn terminal(self) -> bool {
        matches!(self, Self::Malformed)
    }
    pub(super) fn from_valid(accepted: bool) -> Self {
        if accepted { Self::Accepted } else { Self::Denied }
    }
    pub(super) fn from_strict(accepted: bool) -> Self {
        if accepted { Self::Accepted } else { Self::Malformed }
    }
}

// In requests, this short names a slot local to the sending connection.
// In published state it names the resolved player's global online ID.
#[derive(Clone, Copy)]
pub(super) struct ConnectionPlayer(Identity);

// A slot can be reused after disconnect. Carry the resolved owner
// and transport generation across staged command publication.
pub(super) struct Recipient {
    link: Connection,
    pub(crate) actor: Identity,
}

impl Peer {
    fn fully_connected(&self) -> bool {
        self.active().is_some()
    }

    pub(super) fn player_at(&self, index: i16) -> Option<Identity> {
        if !(0..4).contains(&index) || index != 0 {
            return None;
        }
        self.active()
    }

    // Stock 42.22.2 AttackCollisionCheckPacket (173) also arrives on a miss.
    // It contains no target. Never apply damage, grant XP, or create a weapon
    // from a reported item ID or contact count.
    pub(super) fn attack_collision_report(&mut self, mut body: &[u8]) -> bool {
        if ConnectionPlayer::parse(self, &mut body).is_none() {
            return false;
        }
        let Some((_weapon_id, rest)) = body.split_first_chunk::<4>() else {
            return false;
        };
        let Some((hits, flags)) = rest.split_first_chunk::<4>() else {
            return false;
        };
        // Only aim-at-floor and shove are defined. The hit list may be empty.
        if i32::from_be_bytes(*hits) < 0 || !matches!(flags, [0, 0..=3]) {
            return false;
        }
        self.attack_reports += 1;
        true
    }

    fn resolve_online(&self, online: i16) -> Option<Recipient> {
        let actor = self.player_at(0)?;
        (actor.online() == online).then_some(Recipient { link: self.link, actor })
    }

    fn owns_recipient(&self, recipient: &Recipient) -> bool {
        self.link == recipient.link && self.player_at(0).is_some_and(|actor| {
            actor.slot == recipient.actor.slot && actor.owner == recipient.actor.owner
        })
    }

    // A fully serialized, uncached packet moves into the bounded
    // queue exactly once. Partial frames stay with their writer.
    pub(super) fn send_to_connection(&mut self, packet: Vec<u8>) {
        if packet_ordinal(&packet).is_some() {
            self.notify(packet);
        }
    }
}

impl ConnectionPlayer {
    pub(super) fn parse(peer: &Peer, body: &mut &[u8]) -> Option<Self> {
        let (field, rest) = body.split_first_chunk::<2>()?;
        let index = i16::from_be_bytes(*field);
        let actor = Self(peer.player_at(index)?);
        actor.online_id()?;
        *body = rest;
        Some(actor)
    }

    pub(super) fn player(self) -> Identity {
        self.0
    }

    fn online_id(self) -> Option<i16> {
        let id = self.player().online();
        (0..1024).contains(&id).then_some(id)
    }

    pub(super) fn write(player: Identity, frame: &mut Vec<u8>) {
        // An assigned u8 connection slot always fits the online ID range.
        frame.extend(Self(player).online_id().unwrap_or(-1).to_be_bytes());
    }
}

fn packet_ordinal(body: &[u8]) -> Option<u16> {
    let [134, hi, lo, ..] = body else { return None };
    let id = u16::from_be_bytes([*hi, *lo]);
    (usize::from(id) < super::packet_catalog::NAMES.len()).then_some(id)
}
// The native transport may offer the same borrowed slice several times.
#[derive(Default)]
struct Counts {
    frames: u64,
    bytes: u64,
    maximum: u64,
}
impl Counts {
    fn record(&mut self, body: &[u8]) {
        if packet_ordinal(body).is_none() {
            return;
        }
        let n = body.len() as u64;
        self.frames = self.frames.saturating_add(1);
        self.bytes = self.bytes.saturating_add(n);
        // The reference increases the high water counter by the new sample
        // and clears the per-packet accumulator after every observation.
        if n > self.maximum {
            self.maximum = self.maximum.saturating_add(n);
        }
    }
}

#[derive(Default)]
pub(super) struct Traffic {
    incoming: Counts,
    outgoing: Counts,
}
impl Traffic {
    pub(super) fn received(&mut self, frame: &[u8]) {
        self.incoming.record(frame);
    }

    pub(super) fn end_packet(
        &mut self,
        send: &mut dyn FnMut(Lane, &[u8]) -> NativeSend,
        lane: Lane,
        frame: &[u8],
    ) -> NativeSend {
        let status = send(lane, frame);
        if status == NativeSend::Enqueued {
            self.outgoing.record(frame);
        }
        status
    }

    pub(super) fn sample(&self) -> (u64, u64, u64, u64, u64, u64) {
        let (rx, tx) = (&self.incoming, &self.outgoing);
        (rx.frames, rx.bytes, rx.maximum, tx.frames, tx.bytes, tx.maximum)
    }
}

#[derive(Clone, Copy)]
#[repr(u16)]
pub(super) enum PacketKind {
    ConnectedPlayer = 7,
    HumanVisual = 16,
    PlayerUpdateReliable = 13,
    SyncClothing = 17,
    SyncVisuals = 18,
    Equip = 19,
    ChangeSafety = 23,
    ForageItemFound = 29,
    AddXPMultiplier = 20,
    HaloText = 21,
    SyncPlayerStats = 27,
    SyncPlayerFields = 28,
    ForagePool = 31,
    ClothingWetness = 34,
    ServerMap = 39,
    SentChunk = 40,
    ChunkNotReady = 44,
    ZombieSynchronizationReliable = 49,
    ZombieDeleteOnClient = 50,
    VehicleRemove = 76,
    VehiclePassengerPosition = 78,
    VehiclePassengerResponse = 80,
    State = 87,
    Helicopter = 88,
    EatFood = 90,
    SneezeCough = 93,
    WakeUpPlayer = 96,
    TimeSync = 100,
    SetMultiplier = 101,
    PlayerTimeout = 105,
    SyncClock = 106,
    ServerQuit = 108,
    MetaGrid = 111,
    Ping = 116,
    WorldMapPlayerPosition = 118,
    ItemTransaction = 120,
    FishingAction = 124,
    NetTimedAction = 122,
    AddInventoryItemToContainer = 125,
    RemoveInventoryItemFromContainer = 126,
    ReplaceInventoryItemInContainer = 127,
    AddItemToMap = 129,
    RemoveItemFromSquare = 132,
    ItemStats = 136,
    SyncPlayerAlarmClock = 140,
    SyncWorldAlarmClock = 141,
    SyncExtendedPlacement = 142,
    SyncItemActivated = 143,
    GlobalObjects = 144,
    GlobalModData = 147,
    SyncItemFields = 149,
    PlayerHit = 152,
    PlayerDamage = 167,
    PlayerStats = 168,
    PlayerHealth = 169,
    PlayerEmptyShot = 174,
    PlayerSteppedOnGlass = 175,
    PlayerInjuries = 170,
    PlayerEffects = 171,
    PlayerXp = 172,
    RangedWeaponSound = 178,
    LoopedRangedWeaponSound = 179,
    AddAmbient = 181,
    PlayWorldSound = 183,
    PlaySoundEveryPlayer = 185,
    ScoreboardUpdate = 187,
    Weather = 188,
    StartRain = 189,
    StopRain = 190,
    SyncPuddles = 192,
    SyncNonPvpZone = 195,
    SyncIsoObject = 197,
    ClientCommand = 198,
    SyncPerks = 209,
    SyncEquippedRadioFreq = 210,
    AddAlarm = 212,
    ChangeTextColor = 213,
    ChunkObjectStateResponse = 215,
    StartFishSplash = 217,
    FishingData = 218,
    ToxicBuilding = 219,
    AddItemInInventory = 220,
    FactionInvite = 245,
    FactionAccept = 246,
    FactionChangeTitle = 250,
    FactionDisband = 251,
    FactionSync = 253,
    FactionStats = 254,
    AddTicket = 255,
    ViewedTicket = 256,
    ViewTickets = 257,
    RemoveTicket = 258,
    WarSync = 268,
    PlayerJoinChat = 270,
    PlayerLeaveChat = 271,
    ChatMessageToPlayer = 273,
    PlayerNotFound = 278,
    SafehouseInvite = 279,
    SafehouseAccept = 280,
    SafehouseRelease = 285,
    SafehouseSync = 288,
    WaveSignal = 292,
    RadioServerData = 294,
    BodyPartSync = 298,
    SendItemListNet = 300,
}

impl PacketKind {
    // Derived by tools/simple_records.py from the paired field sequences.
    pub(super) fn record_time_sync(client_time:i64,server_time:i64)->Vec<u8> {
        let mut out=Self::TimeSync.start_packet();
        out.extend(client_time.to_be_bytes());
        out.extend(server_time.to_be_bytes());
        out
    }
    pub(super) fn record_sync_clock(fast_forward:bool,time_of_day:f32,nights_survived:i32)->Vec<u8> {
        let mut out=Self::SyncClock.start_packet();
        out.push(u8::from(fast_forward));
        out.extend(time_of_day.to_be_bytes());
        out.extend(nights_survived.to_be_bytes());
        out
    }
    pub(super) fn record_set_multiplier(multiplier:f32)->Vec<u8> {
        let mut out=Self::SetMultiplier.start_packet();
        out.extend(multiplier.to_be_bytes());
        out
    }
    pub(super) fn record_player_timeout(online_id:i16)->Vec<u8> {
        let mut out=Self::PlayerTimeout.start_packet();
        out.extend(online_id.to_be_bytes());
        out
    }
    pub(super) fn record_server_quit()->Vec<u8> {
        Self::ServerQuit.start_packet()
    }
    pub(super) fn record_sync_puddles(wet_ground:f32,puddles_size:f32,muddy_puddles:f32)->Vec<u8> {
        let mut out=Self::SyncPuddles.start_packet();
        out.extend(wet_ground.to_be_bytes());
        out.extend(puddles_size.to_be_bytes());
        out.extend(muddy_puddles.to_be_bytes());
        out
    }
    pub(super) fn record_play_world_sound(x:i32,y:i32,z:i8,name:&str,index:i32)->Vec<u8> {
        let mut out=Self::PlayWorldSound.start_packet();
        out.extend(x.to_be_bytes());
        out.extend(y.to_be_bytes());
        out.extend(z.to_be_bytes());
        crate::server::stock::utf(&mut out,name.as_bytes());
        out.extend(index.to_be_bytes());
        out
    }
    pub(super) fn record_helicopter(x:f32,y:f32,active:bool)->Vec<u8> {
        let mut out=Self::Helicopter.start_packet();
        out.extend(x.to_be_bytes());
        out.extend(y.to_be_bytes());
        out.push(u8::from(active));
        out
    }
    // Generated by tools/paired_codecs.py. Policy remains with the caller.
    pub(super) fn decode_time_sync(mut input:&[u8])->Option<(i64,i64)> {
        let (bytes,tail)=input.split_first_chunk::<8>()?;
        input=tail;
        let client_time=i64::from_be_bytes(*bytes);
        let (bytes,tail)=input.split_first_chunk::<8>()?;
        input=tail;
        let server_time=i64::from_be_bytes(*bytes);
        input.is_empty().then_some((client_time,server_time))
    }
    pub(super) fn decode_play_world_sound(mut input:&[u8],name_limit:usize)->Option<(i32,i32,i8,&str,i32)> {
        let (bytes,tail)=input.split_first_chunk::<4>()?;
        input=tail;
        let x=i32::from_be_bytes(*bytes);
        let (bytes,tail)=input.split_first_chunk::<4>()?;
        input=tail;
        let y=i32::from_be_bytes(*bytes);
        let (bytes,tail)=input.split_first_chunk::<1>()?;
        input=tail;
        let z=i8::from_be_bytes(*bytes);
        let name=std::str::from_utf8(super::stock::text(&mut input,name_limit)?).ok()?;
        let (bytes,tail)=input.split_first_chunk::<4>()?;
        input=tail;
        let index=i32::from_be_bytes(*bytes);
        input.is_empty().then_some((x,y,z,name,index))
    }
    pub(super) fn decode_add_ticket(mut input:&[u8],author_limit:usize,message_limit:usize)->Option<(&str,&str,i32)> {
        let author=std::str::from_utf8(super::stock::text(&mut input,author_limit)?).ok()?;
        let message=std::str::from_utf8(super::stock::text(&mut input,message_limit)?).ok()?;
        let (bytes,tail)=input.split_first_chunk::<4>()?;
        input=tail;
        let ticket_id=i32::from_be_bytes(*bytes);
        input.is_empty().then_some((author,message,ticket_id))
    }
    pub(super) fn decode_viewed_ticket(mut input:&[u8],author_limit:usize)->Option<(&str,i32)> {
        let author=std::str::from_utf8(super::stock::text(&mut input,author_limit)?).ok()?;
        let (bytes,tail)=input.split_first_chunk::<4>()?;
        input=tail;
        let ticket_id=i32::from_be_bytes(*bytes);
        input.is_empty().then_some((author,ticket_id))
    }
    pub(super) fn decode_remove_ticket(mut input:&[u8])->Option<i32> {
        let (bytes,tail)=input.split_first_chunk::<4>()?;
        input=tail;
        let ticket_id=i32::from_be_bytes(*bytes);
        input.is_empty().then_some(ticket_id)
    }
    pub(super) fn record_meta_grid(cell_x:i16,cell_y:i16,room_index:i16,lights_active:bool)->Vec<u8> {
        let mut out=Self::MetaGrid.start_packet();
        out.extend(cell_x.to_be_bytes());
        out.extend(cell_y.to_be_bytes());
        out.extend(room_index.to_be_bytes());
        out.push(u8::from(lights_active));
        out
    }
    pub(super) fn start_packet(self) -> Vec<u8> {
        let [hi, lo] = (self as u16).to_be_bytes();
        vec![134, hi, lo]
    }

    pub(super) fn body(self, frame: &[u8]) -> Option<&[u8]> {
        let [hi, lo] = (self as u16).to_be_bytes();
        frame.strip_prefix(&[134, hi, lo])
    }

    pub(super) fn send_packet(
        self,
        peer: &mut Peer,
        write: impl FnOnce(&mut Vec<u8>) -> Option<()>,
    ) {
        let mut packet = self.start_packet();
        if write(&mut packet).is_some() {
            peer.send_to_connection(packet);
        }
    }
}

impl Host<'_> {
    pub(super) fn packet_recipient(&self, online: i16) -> Option<Recipient> {
        if !(0..1024).contains(&online) {
            return None;
        }
        self.live.iter().find_map(|peer| peer.resolve_online(online))
    }

    pub(super) fn send_to_player(&mut self, recipient: Recipient, frame: Vec<u8>) {
        if let Some(peer) = self.live.iter_mut().find(|peer| peer.owns_recipient(&recipient)) {
            peer.send_to_connection(frame);
        }
    }

    // The frame is already serialized from committed state. A connection
    // can move in the live vector, so exclude by transport identity.
    pub(super) fn send_to_clients(
        &mut self,
        excluded: Option<Connection>,
        around: Option<Position>,
        frame: &[u8],
    ) {
        for peer in &mut self.live {
            if Some(peer.link) == excluded || !peer.fully_connected() {
                continue;
            }
            if let Some(pos) = around
                && !self.world.viewer(peer).is_some_and(|(_, viewer, width)| viewer.relevant(pos, width))
            {
                continue;
            }
            peer.send_to_connection(frame.to_vec());
        }
    }
}
