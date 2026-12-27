
//! Closed non-Steam 42.22.2 prepared-world host. The wire codecs in `stock`
//! and `starter` are adapted from the independent Rust comparison server.
//! The native Application remains the sole player and world authority.

fn free_login_slot(occupied: u64, capacity: usize) -> Option<u8> {
    let slot = occupied.trailing_ones() as u8;
    (usize::from(slot) < capacity && slot < 64).then_some(slot)
}

mod administration;
mod appliances;
mod remote_positions;
mod command_catalog;
mod peace_zones;
mod safehouses;
mod login_queue;
mod userlog;
mod tickets;
mod factions;
mod chat;
mod foraging;
mod wave;
mod climate;
mod climb;
mod combat;
mod clock;
mod controls;
mod curtains;
mod doors;
mod fleet;
mod inventory;
mod lamps;
mod lights;
mod fishing;
mod loading;
mod lua;
mod population;
mod packet_catalog;
#[cfg(test)]
mod packet_tests;
mod power;
mod residency;
mod settings;
mod shared_map;
mod visited;
mod safety;
mod sound;
mod preparation;
mod starter;
mod strings;
mod stock;
mod survival;
mod terrain;
mod visuals;

pub use administration::{AccountInfo, CharacterInfo};
use crate::application::{Admission, Application, EmptyWorldPolicy, OwnerId};
use crate::outbox::{Attempt, NativeSend};
use crate::persistence::{
    CheckpointStore,
    facilities::{Control, Controls},
    stock as accounts,
};
use crate::player::encode_correction_frame;
use crate::prepared_terrain::{PREPARED_SPAWN, bootstrap_prepared_world};
use crate::terrain_file::{load_verified_body, open_verified};
use crate::transport::{self, CAPACITY, Connection, Lane, Protocol};
use starter::Starter;
pub use starter::prepare_starter;
pub use preparation::prepare_world;
pub use terrain::prepare_terrain;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::Path;
use std::sync::Arc;
use stock::{Assets, Position, StockProfile};
use network_frame::{PacketKind, PacketOutcome};
use terrain::{Downloads, Map};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

const VERSION: &str = "42.22.2";
#[derive(Clone)]
pub struct Prepared {
    fingerprint: [u8; 32],
    assets: Arc<Assets>,
    starter: Arc<Starter>,
    terrain: std::path::PathBuf,
    terrain_hash: ring::digest::Digest,
    lots: Arc<terrain::Lots>,
    room_geometry: Arc<terrain::RoomGeometry>,
    exclusions: Arc<terrain::Exclusions>,
    items: Arc<inventory::Definitions>,
    picker: Option<Arc<inventory::Picker>>,
}
impl Prepared {
    pub fn load(dir: &Path, fingerprint: [u8; 32]) -> io::Result<Self> {
        let assets = Assets::load(dir, &fingerprint)?;
        assets.clock_rules()?;
        assets.survival_rules()?;
        assets.climate_rules()?;
        assets.xp_rates()?;
        let starter = Starter::load(&dir.join("stock-starter.data"), &fingerprint)?;
        let terrain = dir.join("stock-terrain.data").canonicalize()?;
        let body = load_verified_body(&terrain).map_err(io::Error::other)?;
        let terrain_hash = ring::digest::digest(&ring::digest::SHA256, &body);
        let mut items = inventory::Definitions::load(dir, assets.dictionary())?;
        items.bind_radio_channels(&assets)?;
        items.bind_recordings(dir, &assets)?;
        items.bind_publications(&assets)?;
        items.check_wild_food(&assets)?;
        let items = Arc::new(items);
        let room_geometry = Arc::new(terrain::RoomGeometry::load(
            dir,
            dir.join("stock-loot").try_exists()?,
        )?);
        let picker = inventory::Picker::load(dir, &items, &assets, &room_geometry)?.map(Arc::new);
        Ok(Self {
            fingerprint,
            items,
            picker,
            assets: Arc::new(assets),
            starter: Arc::new(starter),
            terrain,
            lots: Arc::new(terrain::Lots::load(dir, fingerprint, terrain_hash.as_ref())?),
            room_geometry,
            exclusions: Arc::new(terrain::Exclusions::load(dir)?),
            terrain_hash,
        })
    }
    fn identity(&self) -> [u8; 32] {
        let terrain = self.exclusions.identity(self.lots.identity(self.fingerprint));
        let items = self.items.identity(terrain);
        let loot = self.picker.as_ref().map_or(items, |p| p.identity(items));
        inventory::Storage::cargo_identity(self, loot)
    }
    fn snapshot(&self) -> io::Result<(std::fs::File, Vec<u8>)> {
        let (file, body) = open_verified(&self.terrain).map_err(io::Error::other)?;
        if ring::digest::digest(&ring::digest::SHA256, &body).as_ref() != self.terrain_hash.as_ref()
        {
            return Err(io::Error::other("terrain changed since pack load"));
        }
        Ok((file, body))
    }
    fn index_map(&self, body: &[u8], file: std::fs::File) -> io::Result<Map> {
        let mut map = if self.items.enabled() {
            let decor = self.picker.as_ref().map(|p| p.room_decor()).unwrap_or_default();
            Map::index_storage(body, file, true, &decor)
        } else {
            Map::index(body, file)
        }?;
        if self.lots.bind_prepared(body, &mut map)? {
            self.assets.verify_key_dictionary(terrain::Audit::Expanded)?;
        }
        Ok(map)
    }
    pub fn verify(&self) -> io::Result<()> {
        self.verify_records().map(|_| ())
    }
    pub fn verify_records(&self) -> io::Result<usize> {
        let (file, body) = self.snapshot()?;
        let mut world = bootstrap_prepared_world(&body, &self.fingerprint)
            .map_err(io::Error::other)?
            .world;
        let mut map = self.index_map(&body, file)?;
        self.assets.verify_key_dictionary(map.audit())?;
        self.lots.attach(&mut map, &mut world)?;
        map.prepare_landings()?;
        let mut reserved = doors::Doors::verify(&map)?;
        let curtains = curtains::Curtains::open(&mut map, &Controls::default(), reserved.clone(), None)?;
        if self.items.enabled() {
            curtains.exclude_floors(&mut reserved);
            map.bind_surfaces(&reserved);
        }
        map.bind_services(&self.room_geometry, &self.exclusions);
        appliances::Appliances::open(&mut map, &Controls::default(), 0)?;
        power::Power::verify(&map, self.assets.clock_rules()?)?;
        lights::Lights::verify(&map)?;
        lamps::Lamps::directory(&map, &self.room_geometry)?;
        inventory::Inventory::verify(self, &map)?;
        Ok(map.count())
    }
    pub fn enroll(&self, db: &Path, name: &str, secret: &[u8]) -> io::Result<()> {
        self.verify()?;
        accounts::create(db, &self.identity(), name, secret)
    }
    pub fn add_account(&self, db: &Path, name: &str, secret: &[u8]) -> io::Result<()> {
        self.verify()?;
        accounts::add(db, &self.identity(), name, secret)
    }
    pub fn rebind(&self, db: &Path) -> io::Result<()> {
        self.verify()?;
        accounts::rebind(db, &self.identity())
    }
    pub async fn serve(&self, db: &Path, port: u16, stop: oneshot::Receiver<()>) -> io::Result<()> {
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        self.serve_with_controls(db, port, stop, rx).await
    }
    pub async fn serve_with_controls(
        &self,
        db: &Path,
        port: u16,
        stop: oneshot::Receiver<()>,
        commands: std::sync::mpsc::Receiver<String>,
    ) -> io::Result<()> {
        let mut host = residency::Listener::open(self, db, commands)?;
        let result = transport::run_configured(
            &mut host,
            port,
            stop,
            self.assets.settings.capacity,
            &self.assets.settings.name,
            self.assets.settings.access.clone(),
        )
        .await;
        match (result, host.save()) {
            (Err(run), Err(save)) => Err(io::Error::other(format!(
                "listener: {run}; final checkpoint: {save}"
            ))),
            (Err(err), _) | (_, Err(err)) => Err(err),
            _ => Ok(()),
        }
    }
}

mod network_frame;

// Local player zero is the only supported player *per connection*. The
// advertised slot precedes world entry and is unrelated to Application's
// admission order, durable owner, save ID or internal network ID.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    owner: OwnerId,
    slot: u8,
}
impl Identity {
    fn online(self) -> i16 {
        i16::from(self.slot) * 4
    }
    fn item_base(self) -> u32 {
        0x6000_0000 + self.owner.0 as u32 * 4
    }
}
#[derive(Clone, Copy)]
enum Phase {
    Login,
    Verifying,
    Lobby,
    Loading,
    Active {
        admission: Admission,
        range: u8,
        movement_clock: u64,
    },
    Closing(u64),
}
struct Peer {
    link: Connection,
    id: Option<Identity>,
    phase: Phase,
    out: VecDeque<Vec<u8>>,
    slots: u8,
    file: u8,
    lobby_data: stock::LobbyTransfer,
    public_map: shared_map::View,
    checked: bool,
    done: bool,
    extras: u8,
    downloads: Downloads,
    loaded_cells: terrain::ClientCells,
    transactions: inventory::Transactions,
    wardrobe: inventory::Wardrobe,
    meals: inventory::Meals,
    food_sync: inventory::FoodSync,
    reading: inventory::Reading,
    workout: inventory::Workout,
    consolidation: inventory::Consolidation,
    handcraft: inventory::Handcraft,
    treatment: inventory::Treatment,
    // Last privately delivered key and recovered Sheet serials.
    known_keys: Vec<i32>,
    chat_rate: chat::Rate,
    signals: chat::Signals,
    faction_until:u64,
    peace_zones:peace_zones::Delivery,
    ping_until:u64,
    ticket_until:u64,
    house_until:u64,
    faction_flags:Option<[u8;2]>,
    speech: Option<wave::Speech>,
    sound_until: u64,
    alarm_until: u64,
    radio_until: u64,
    media_until: u64,
    frequencies_until: u64,
    placement_until: u64,
    script_until: u64,
    remote_view: remote_positions::View,
    fields_until: u64,
    activation_until: u64,
    next_population: u64,
    zombies: std::collections::BTreeSet<i16>,
    fleet_request: fleet::Requests,
    passenger_until: u64,
    cargo_doors: fleet::DoorActions,
    cars: std::collections::BTreeSet<i16>,
    refresh_cars: std::collections::BTreeSet<i16>,
    retiring_cars: std::collections::BTreeSet<i16>,
    actions: curtains::Actions,
    climb: Option<climb::Climb>,
    created: Option<Vec<u8>>,
    respawn: Option<safehouses::Destination>,
    entries: u64,
    moves: u64,
    motion: Option<survival::Motion>,
    queued_corrections: u64,
    stale_states: u64,
    attack_reports: u64,
    long_moves: u64,
    refused: bool,
    overflow: bool,
    safety: safety::State,
    forage: foraging::State,
    fishing: fishing::State,
    sound_loops: std::collections::BTreeSet<String>,
}
const MAX_NOTIFICATIONS: usize = 256;
impl Peer {
    fn new(link: Connection) -> Self {
        Self {
            link,
            id: None,
            phase: Phase::Login,
            out: VecDeque::new(),
            slots: 0,
            file: 0,
            lobby_data: stock::LobbyTransfer::default(),
            public_map: shared_map::View::default(),
            checked: false,
            done: false,
            extras: 0,
            downloads: Downloads::default(),
            loaded_cells: terrain::ClientCells::default(),
            transactions: inventory::Transactions::default(),
            wardrobe: inventory::Wardrobe::default(),
            meals: inventory::Meals::default(),
            food_sync: inventory::FoodSync::default(),
            reading: inventory::Reading::default(),
            workout: inventory::Workout::default(),
            consolidation: inventory::Consolidation::default(),
            handcraft: inventory::Handcraft::default(),
            treatment: inventory::Treatment::default(),
            known_keys: Vec::new(),
            chat_rate: chat::Rate::default(),
            signals: chat::Signals::default(),
            faction_until:0,
            peace_zones:peace_zones::Delivery::default(),
            ping_until:0,
            ticket_until:0,
            house_until:0,
            faction_flags:None,
            speech: None,
            sound_until: 0,
            alarm_until: 0,
            radio_until: 0,
            media_until: 0,
            frequencies_until: 0,
            placement_until: 0,
            script_until: 0,
            remote_view: remote_positions::View::default(),
            fields_until: 0,
            activation_until: 0,
            next_population: 0,
            zombies: Default::default(),
            fleet_request: fleet::Requests::default(),
            passenger_until: 0,
            cargo_doors: fleet::DoorActions::default(),
            cars: Default::default(),
            refresh_cars: Default::default(),
            retiring_cars: Default::default(),
            actions: curtains::Actions::default(),
            climb: None,
            created: None,
            respawn: None,
            entries: 0,
            moves: 0,
            motion: None,
            queued_corrections: 0,
            stale_states: 0,
            attack_reports: 0,
            long_moves: 0,
            refused: false,
            overflow: false,
            safety: safety::State::default(),
            forage: foraging::State::default(),
            fishing: fishing::State::default(),
            sound_loops: Default::default(),
        }
    }
    fn stage_profile<'a>(
        &self, world: &WorldHost<'_>, owner: OwnerId, prior: &'a [u8], next: &'a [u8],
    ) -> Option<crate::persistence::stock::ActiveCharacter<'a>> {
        let Phase::Active { admission, .. } = self.phase else { return None };
        if self.active()?.owner != owner { return None; }
        world.app.active_character(&admission, owner, prior, next)
    }
    fn active(&self) -> Option<Identity> {
        self.id
            .filter(|_| matches!(self.phase, Phase::Active { .. }))
    }
    fn notify(&mut self, frame: Vec<u8>) {
        if self.out.len() >= MAX_NOTIFICATIONS {
            self.overflow = true;
        } else {
            self.out.push_back(frame);
        }
    }
    fn log_refused_frame(&self, phase: Phase, frame: &[u8]) {
        let name = match phase {
            Phase::Lobby => "Lobby",
            Phase::Loading => "Loading",
            Phase::Active { .. } => "Active",
            _ => return,
        };
        // Log packet IDs and the two RequestData enums only. Never dump payloads.
        let header_len = match frame {
            [0x86, 0, 43, ..] => 5,
            [0x86, ..] => 3,
            _ => 0,
        };
        let packet = frame.get(1..3)
            .filter(|_| frame.first() == Some(&0x86))
            .and_then(|id| packet_catalog::NAMES.get(usize::from(u16::from_be_bytes([id[0], id[1]]))))
            .copied().unwrap_or("Unknown");
        eprintln!(
            "Refused frame: packet={packet} phase={name} file={} checked={} done={} queued={} overflow={} len={} header={:02x?}",
            self.file, self.checked, self.done, self.out.len(), self.overflow,
            frame.len(), &frame[..frame.len().min(header_len)]
        );
    }

    fn refuse(&mut self, ms: u64) {
        self.refused = true;
        self.cancel_transfer(false);
        self.cancel_action(false);
        self.id = None;
        self.out.clear();
        self.lobby_data.abandon();
        if matches!(self.phase, Phase::Login | Phase::Verifying) {
            self.out.push_back(stock::DENIED.to_vec());
        }
        self.out.push_back(vec![
            raknet_rust::low_level::protocol::connected::ID_DISCONNECTION_NOTIFICATION,
        ]);
        self.phase = Phase::Closing(ms.saturating_add(750));
    }
}
struct Record {
    account: Arc<accounts::Account>,
    profile: Option<StockProfile>,
}
struct WorldHost<'a> {
    peace_zones:peace_zones::Book,
    safehouses: safehouses::Book,
    app: Application,
    clock: clock::Clock,
    pack: std::borrow::Cow<'a, Prepared>,
    map: Map,
    inventory: Option<inventory::Inventory>,
    storage: inventory::Storage,
    doors: doors::Doors,
    curtains: curtains::Curtains,
    controls: Controls,
    public_map: shared_map::Catalog,
    visits: visited::Visits,
    power: power::Power,
    lights: lights::Lights,
    lamps: lamps::Lamps,
    appliances: appliances::Appliances,
    records: HashMap<OwnerId, Record>,
}
impl WorldHost<'_> {
    /// Only committed positions are published here. A rejected prediction,
    /// a chunk prefetch or a saved profile without admission isn't a viewer.
    fn viewer(&self, peer: &Peer) -> Option<(Identity, Position, u8)> {
        let Phase::Active { range, .. } = peer.phase else {
            return None;
        };
        let id = peer.id.expect("active identity");
        let pos = self.records[&id.owner]
            .profile
            .as_ref()
            .expect("active profile")
            .position;
        Some((id, pos, range))
    }
    fn reconcile(&self, peer: &mut Peer) {
        if peer.active().is_none() {
            return;
        }
        self.doors.reconcile(peer);
        self.curtains.reconcile(peer);
        self.doors.reconcile_boards(peer, true);
        self.lights.reconcile(peer);
        self.lamps.reconcile(peer);
        self.appliances.reconcile(peer);
        self.storage.reconcile(peer);
        self.power.reconcile(peer);
        if let Some(inventory) = &self.inventory {
            inventory.reconcile(peer);
        }
    }
    fn commit_fragment(&mut self, peer: &mut Peer) {
        peer.downloads.promote(&mut self.map);
        let coord = peer.downloads.offered_coord();
        let before = peer.downloads.completed;
        let reconcile = peer.downloads.committed(&self.map, peer.active().is_some());
        if peer.downloads.completed != before && let Some(coord) = coord {
            peer.food_sync.replace_chunk(coord);
        }
        if reconcile {
            self.reconcile(peer);
        }
    }
    fn connected(&self, id: Identity, local: bool) -> io::Result<Vec<u8>> {
        let record = &self.records[&id.owner];
        self.pack.assets.connected(
            &self.pack.starter,
            id,
            &record.account.name,
            record.profile.as_ref().expect("entered profile"),
            local.then_some(&self.clock),
        )
    }
}
struct Host<'a> {
    world: WorldHost<'a>,
    live: Vec<Peer>,
    survival: survival::Simulation,
    scripts: Option<lua::Engine>,
    population: population::Population,
    fleet: fleet::Fleet,
    climate: climate::Climate,
    rates: survival::progression::Rates,
    chats: chat::Chats,
    factions: factions::Book,
    userlog: userlog::Book,
    tickets: tickets::Desk,
    // Each connection participates in at most one pair.
    trade: inventory::trade::Book,
    traffic: network_frame::Traffic,
    logins: residency::Logins,
    loading:login_queue::LoadingQueue,
    // Dropped after the peers, so abandoned page jobs have no receivers.
    reader: Option<terrain::Reader>,
    elapsed: u64,
    alarm_tick: u64,
    // Opt-in verbatim inbound-frame recorder (ZR_DEBUG_FRAMES=1).
    debug_frames: Option<std::fs::File>,
}
fn position(tile: (i32, i32, i32)) -> io::Result<Position> {
    let (Ok(x), Ok(y), -32..=31) = (i16::try_from(tile.0), i16::try_from(tile.1), tile.2) else {
        return Err(io::Error::other("unsupported stock position"));
    };
    Ok(Position {
        x,
        y,
        z: tile.2 as f32,
    })
}
pub(crate) fn standing(app: &Application, tile: (i32, i32, i32)) -> io::Result<Position> {
    Ok(Position {
        z: app.world().standing_z(tile),
        ..position(tile)?
    })
}
impl<'a> Host<'a> {
    fn open(pack: &'a Prepared, db: &Path) -> io::Result<Self> {
        let store = CheckpointStore::open(db)
            .map_err(|e| io::Error::other(format!("checkpoint: {e:?}")))?;
        store
            .claim_host()
            .map_err(|e| io::Error::other(format!("cannot reserve world database: {e}")))?;
        let mut host = Self::restore(std::borrow::Cow::Borrowed(pack), store)?;
        if let Some(mut scripts) = lua::Engine::open(&host.world, &host.climate,&host.factions)? {
            scripts.publish(&mut host).map_err(io::Error::other)?;
            host.scripts = Some(scripts);
        }
        Ok(host)
    }
    // A wake worker owns a cheap snapshot of the immutable prepared inputs.
    // It never owns the live login queue, peer generations or Lua VM.
    fn restore(source: std::borrow::Cow<'a, Prepared>, store: CheckpointStore) -> io::Result<Self> {
        let pack = source.as_ref();
        let users = store.accounts(&pack.identity()).map_err(io::Error::other)?;
        if !users.iter().any(|a| a.enabled) {
            return Err(io::Error::other("no enabled stock accounts"));
        }
        let mut records = HashMap::new();
        let mut recoveries = Vec::new();
        let mut fresh = Vec::new();
        for account in users {
            let owner = account.owner;
            let profile =
                if let Some((save, body)) = store.character(owner).map_err(io::Error::other)? {
                    survival::dead(&body)?;
                    recoveries.push((owner, save));
                    Some(StockProfile {
                        body,
                        position: position(PREPARED_SPAWN)?,
                    })
                } else {
                    fresh.push(owner);
                    None
                };
            records.insert(
                owner,
                Record {
                    account: Arc::new(account),
                    profile,
                },
            );
        }
        let (file, body) = pack.snapshot()?;
        let mut terrain = bootstrap_prepared_world(&body, &pack.fingerprint)
            .map_err(io::Error::other)?
            .world;
        let mut map = pack.index_map(&body, file)?;
        drop(body);
        pack.assets.verify_key_dictionary(map.audit())?;
        pack.lots.attach(&mut map, &mut terrain)?;
        map.prepare_landings()?;
        map.compact_navigation(&mut terrain);
        let capacity = pack.assets.settings.capacity;
        let (mut app, restored) =
            Application::open_imported(store, terrain, &recoveries, fresh, capacity)
                .map_err(|e| io::Error::other(format!("startup: {e:?}")))?;
        let inventory = inventory::Inventory::open(pack, &mut map, app.store())?;
        let controls = Controls::load(app.store())?;
        let doors = doors::Doors::open(&mut app, &mut map, &controls)?;
        let curtains =
            curtains::Curtains::open(&mut map, &controls, doors.reserved(), Some(&doors))?;
        let rules = pack.assets.clock_rules()?;
        let clock = clock::Clock::open(rules, app.store())?;
        map.bind_services(&pack.room_geometry, &pack.exclusions);
        if pack.items.enabled() {
            let mut reserved = doors.floor_exclusions();
            curtains.exclude_floors(&mut reserved);
            map.bind_surfaces(&reserved);
        }
        let storage = inventory::Storage::open(&mut map, &controls, &doors, pack)?;
        let appliances = appliances::Appliances::open(&mut map, &controls, clock.age_seconds())?;
        let lights = lights::Lights::open(&app, &mut map)?;
        let lamps = lamps::Lamps::open(
            &mut map,
            &controls,
            clock.age_minutes(),
            &pack.room_geometry,
        )?;
        let mut survival = survival::Simulation::new(pack.assets.survival_rules()?);
        survival.index_exposure(&map, &pack.room_geometry);
        let power = power::Power::open(&mut map, &controls, rules, clock.age_hours())?;
        map.finish_catalogs();
        let mut world = WorldHost {
            peace_zones:peace_zones::Book::open(&app)?,
            safehouses:safehouses::Book::open(&app)?,
            public_map: shared_map::Catalog::open(&pack.assets, &controls, &records)?,
            visits: visited::Visits::open(&pack.assets, &controls, &records)?,
            clock,
            controls,
            power,
            doors,
            curtains,
            lights,
            lamps,
            appliances,
            app,
            pack: source.clone(),
            map,
            inventory,
            storage,
            records,
        };
        for player in restored {
            let owner = player.principal;
            world
                .records
                .get_mut(&owner)
                .unwrap()
                .profile
                .as_mut()
                .unwrap()
                .position = standing(&world.app, player.tile)?;
            world.connected(Identity { owner, slot: 0 }, false)?;
        }
        world.restore_controls()?;
        world.restore_safehouses()?;
        let mut fleet = fleet::Fleet::open(pack)?;
        fleet.restore_doors(&world)?;
        fleet.restore_lighting(&world)?;
        let mut climate = climate::Climate::new(pack)?;
        climate.restore_weather(&world)?;
        let population = population::Population::open(&mut world)?;
        let mut host = Self {
            factions: factions::Book::open(&world)?,
            userlog: userlog::Book::open(&world)?,
            tickets: tickets::Desk::open(&world)?,
            logins: residency::Logins::new(&world.records, capacity),
            loading:login_queue::LoadingQueue::default(),
            world,
            scripts: None,
            rates: pack.assets.xp_rates()?,
            population,
            fleet,
            climate,
            live: Vec::new(),
            survival,
            chats: chat::Chats::default(),
            trade: inventory::trade::Book::default(),
            traffic: network_frame::Traffic::default(),
            reader: None,
            elapsed: 0,
            alarm_tick: 0,
            debug_frames: match std::env::var("ZR_DEBUG_FRAMES") {
                Ok(v) if v != "0" && !v.is_empty() => {
                    match std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("debug-frames.log")
                    {
                        Ok(f) => {
                            println!("Debug frame recording enabled: debug-frames.log");
                            Some(f)
                        }
                        Err(e) => {
                            eprintln!("ZR_DEBUG_FRAMES: cannot open debug-frames.log: {e}");
                            None
                        }
                    }
                }
                _ => None,
            },
        };
        println!(
            "Modes: items_enabled={} inventory_catalog={} picker={}",
            host.world.pack.items.enabled(),
            host.world.inventory.is_some(),
            host.world.pack.picker.is_some()
        );
        host.refresh_map_groups();
        let publication = host.prepare_climate();
        host.climate_tick(publication);
        host.advance_power()?;
        host.start_bulbs()?;
        host.advance_lamps()?;
        host.advance_machines()?;
        Ok(host)
    }
    fn poll_login(&mut self, ms: u64) {
        let mut ready=0u64;
        self.logins.poll(&mut self.live, ms, |_, slot| {
            ready |= 1u64<<slot;
        });
        if ready==0 {return}
        let initial=self.initial_global_objects();
        for p in &mut self.live {
            if let Some(id)=p.id.filter(|id|ready&(1u64<<id.slot)!=0) {
                p.respawn=self.world.respawn_destination(id.owner);
                p.out=self.world.pack.assets.bootstrap(id.slot,&self.world.clock,initial.as_deref(),p.respawn.map(|r|r.coords()),&mut p.lobby_data);
            }
        }
    }
}
impl residency::Logins {
    fn start(&mut self, p: &mut Peer, frame: &[u8], ms: u64) {
        let capacity = self.capacity;
        let Some(login) = stock::Login::parse(frame)
            .filter(|l| l.version == VERSION && self.jobs.len() < capacity)
        else {
            p.refuse(ms);
            return;
        };
        // Also run a real verifier for unknown names, but on a separate
        // cooldown. A disconnected worker still counts against the bound.
        let owner = self
            .accounts
            .values()
            .find(|a| a.name.eq_ignore_ascii_case(login.username))
            .map(|a| a.owner);
        let next = &mut self.next[owner.map_or(0, |id| id.0 as usize)];
        if ms < *next {
            p.refuse(ms);
            return;
        }
        *next = ms.saturating_add(500);
        let account = Arc::clone(&self.accounts[&owner.unwrap_or(OwnerId(1))]);
        let name = login.username.to_owned();
        let secret = Zeroizing::new(login.credential.to_vec());
        let (tx, rx) = oneshot::channel();
        self.jobs.push(residency::LoginJob {
            link: p.link,
            owner: account.owner,
            rx,
        });
        p.phase = Phase::Verifying;
        let verifiers = Arc::clone(&self.verifiers);
        tokio::spawn(async move {
            let Ok(permit) = verifiers.acquire_owned().await else {
                return;
            };
            if !tx.is_closed() {
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    let _ = tx.send(account.verify(&name, &secret));
                });
            }
        });
    }
    fn poll(&mut self, live: &mut [Peer], ms: u64, mut grant: impl FnMut(&mut Peer, u8)) {
        let capacity = self.capacity;
        let mut occupied = 0u64;
        let mut owners = 0u64;
        for id in live.iter().filter_map(|p| p.id) {
            occupied |= 1 << id.slot;
            owners |= 1 << (id.owner.0 - 1);
        }
        self.jobs.retain_mut(|job| {
            let granted = match job.rx.try_recv() {
                Err(oneshot::error::TryRecvError::Empty) => return true,
                Err(_) => false,
                Ok(ok) => ok,
            };
            let slot = free_login_slot(occupied, capacity);
            let owner_bit = 1u64 << (job.owner.0 - 1);
            if let Some(p) = live
                .iter_mut()
                .find(|p| p.link == job.link && matches!(p.phase, Phase::Verifying))
            {
                if let Some(slot) = slot.filter(|_| granted && owners & owner_bit == 0) {
                    owners |= owner_bit;
                    occupied |= 1 << slot;
                    p.id = Some(Identity {
                        owner: job.owner,
                        slot,
                    });
                    p.phase = Phase::Lobby;
                    grant(p, slot);
                } else {
                    p.refuse(ms);
                }
            }
            false
        });
    }
}
impl Host<'_> {
    fn unload(&mut self) {
        let centers: Vec<_> = self
            .live
            .iter()
            .filter_map(|p| {
                self.world
                    .viewer(p)
                    .map(|(_, pos, _)| (i32::from(pos.x), i32::from(pos.y)))
                    .or_else(|| p.downloads.loading_center())
            })
            .collect();
        for (&owner, record) in &mut self.world.records {
            if let Some(profile) = &mut record.profile
                && !profile.body.is_empty()
                && !self
                    .live
                    .iter()
                    .any(|p| p.id.is_some_and(|id| id.owner == owner))
            {
                self.world.app.sleep_stock_player(owner);
                profile.body = Vec::new();
            }
        }
        self.world.app.world().trim_ground(&centers);
        self.world.pack.lots.trim(&centers);
        self.world.map.unload(&self.live);
        self.world.storage.reclaim_ground(&mut self.world.map);
    }
    fn release(&mut self, index: usize) {
        let Phase::Active { admission, .. } = self.live[index].phase else {
            return;
        };
        let id = self.live[index].active().unwrap();
        self.release_media(index);
        self.live[index].cancel_meal(false);
        self.live[index].cancel_reading(false);
        self.live[index].cancel_workout(false);
        self.live[index].cancel_consolidation(false);
        self.live[index].cancel_handcraft(false);
        self.live[index].cancel_treatment(false);
        self.live[index].cancel_cargo_door(false);
        self.leave_vehicle(index);
        self.forget_target(id.online());
        self.end_life(index);
        self.leave_chats(self.live[index].link);
        self.factions.disconnected(self.live[index].link);
        self.world.safehouses.disconnected(self.live[index].link);
        self.live[index].faction_flags=None;
        self.cancel_trade_for(self.live[index].link);
        let online = self.live[index].active().unwrap().online();
        let _ = self.world.app.disconnect(&admission);
        let timeout=crate::server::network_frame::PacketKind::record_player_timeout(online);
        self.broadcast(index, &timeout);
    }
    // Stock timeouts and equipment updates address the global player list.
    // Leaving movement range is not a disconnect and must not erase the ID.
    fn broadcast(&mut self, index: usize, frame: &[u8]) {
        self.send_to_clients(self.live.get(index).map(|p| p.link), None, frame);
    }
    fn replicate_step(
        &mut self,
        i: usize,
        previous: Position,
        climb: Option<climb::Climb>,
        ms: u64,
    ) {
        let (mover, now, width) = self.world.viewer(&self.live[i]).expect("committed move");
        self.fleet.withdraw(&mut self.live[i], now, width);
        for j in 0..self.live.len() {
            if i == j {
                continue;
            }
            let Some((other, pos, other_width)) = self.world.viewer(&self.live[j]) else {
                continue;
            };
            if pos.relevant(now, other_width) {
                if pos.relevant(previous, other_width)
                    && let Some(action) = climb.and_then(|c| {
                        c.observed(
                            &self.world.doors,
                            &self.live[j].downloads,
                            ms,
                            mover.online(),
                            previous,
                            now,
                        )
                    })
                {
                    self.live[j].notify(action);
                }
                self.live[j].notify(now.movement(mover.online()));
            }
            // This host sends committed steps, not a continuous stream of
            // idle predictions. A moving observer needs the stationary
            // subject's latest position once on crossing back into range.
            if !previous.relevant(pos, width) && now.relevant(pos, width) {
                self.live[i].notify(pos.movement(other.online()));
                if let Some(frame) = self.rest_image(other, pos) {
                    self.live[i].notify(frame);
                }
            }
        }
    }
    fn scoreboard(&mut self, i: usize) {
        let records = &self.world.records;
        let names: Vec<_> = self.live.iter().filter_map(Peer::active)
            .map(|id| records[&id.owner].account.name.as_bytes()).collect();
        network_frame::PacketKind::ScoreboardUpdate.send_packet(&mut self.live[i], |f| {
            f.extend((names.len() as u32).to_be_bytes());
            for name in names {
                u16::try_from(name.len()).ok()?;
                stock::utf(f, name);
                stock::utf(f, name);
                f.extend(0i16.to_be_bytes()); // ping not sampled
            }
            Some(())
        });
    }
    // Reachable only after normal admission. This query echoes the
    // supplied label to its sender and never interprets it as a target.
    fn answer_ping(&mut self,i:usize,mut b:&[u8],ms:u64)->bool {
        let Some(label)=stock::text(&mut b,256) else {return false};
        if !b.is_empty() || std::str::from_utf8(label).is_err() {return false}
        let count=self.live.len() as i32;
        let peer=&mut self.live[i];
        if ms<peer.ping_until || peer.out.len()>=MAX_NOTIFICATIONS/2 {return true}
        let mut reply=network_frame::PacketKind::Ping.start_packet();
        stock::utf(&mut reply,label);
        reply.extend(count.to_be_bytes());
        reply.extend((self.world.pack.assets.settings.capacity as i32).to_be_bytes());
        peer.ping_until=ms.saturating_add(1000);
        peer.notify(reply);
        true
    }
    fn dispatch(&mut self, i: usize, frame: &[u8], ms: u64) -> io::Result<PacketOutcome> {
        // Dispatch trace for the interaction packets: entry line plus
        // which handler claimed the frame (see the `claimed` logs below).
        if let [134, 0, kind @ (120 | 122 | 197), rest @ ..] = frame {
            let tx = rest.first().copied().unwrap_or(0);
            let action = if *kind == 122 && rest.len() >= 5 && rest[1] == 1 {
                let b = &rest[4..];
                if b.len() >= 2 {
                    let n = usize::from(u16::from_be_bytes([b[0], b[1]]));
                    if b.len() >= 2 + n {
                        String::from_utf8_lossy(&b[2..2 + n]).into_owned()
                    } else {
                        "<truncated>".to_owned()
                    }
                } else {
                    "<short>".to_owned()
                }
            } else {
                String::new()
            };
            eprintln!("Dispatch: kind={kind} tx={tx} len={} action={action:?}", frame.len());
        }
        if let [134,0,116,b @ ..]=frame {return Ok(PacketOutcome::from_strict(self.answer_ping(i,b,ms)))}
        if frame==[0x86,0,2] {return Ok(PacketOutcome::from_valid(self.request_loading(i,ms)))}
        if frame.len()==11 && frame.starts_with(&[0x86,0,3]) {return Ok(PacketOutcome::from_valid(self.finish_loading(i,ms)))}
        if let [134, 0, 119, kind, data @ ..] = frame {
            return self.map_request(i, *kind, data, ms).map(PacketOutcome::from_valid);
        }
        let p = &self.live[i];
        if p.done
            && p.checked
            && p.downloads.completed != 0
            && frame == [0x86, 0, 187]
            && p.out.len() < 32
        {
            self.scoreboard(i);
            return Ok(PacketOutcome::Accepted);
        }
        let before = self.world.viewer(p);
        if let (Some((me, center, width)), &[0x86, 0, 15, hi, lo]) = (before, frame) {
            if let Some((id, pos, _)) = self
                .live
                .iter()
                .filter_map(|peer| self.world.viewer(peer))
                .find(|(id, pos, _)| {
                    id.owner != me.owner
                        && id.online() == i16::from_be_bytes([hi, lo])
                        && center.relevant(*pos, width)
                })
            {
                self.live[i].notify(self.world.connected(id, false)?);
                self.replay_text_color(i,id);
                if let Some(frame) = self.survival.perks(id) {
                    self.live[i].notify(frame);
                }
                self.world.announce_hands(id, &mut self.live[i]);
                if let Some(image) = self.rest_image(id, pos) {
                    self.live[i].notify(image);
                }
            }
            return Ok(PacketOutcome::Accepted);
        }
        if before.is_some() {
            match frame {
                [134,0,209,body @ ..]=>return Ok(PacketOutcome::from_strict(self.receive_perk_levels(i,body,ms))),
                [134,0,213,body @ ..]=>return Ok(PacketOutcome::from_strict(self.receive_text_color(i,body,ms))),
                [134,0,217,body @ ..]=>return Ok(PacketOutcome::from_strict(self.receive_fish_splash(i,body,ms))),
                _=>(),
            }
        }
        if let Some(body) = PacketKind::PlayerHit.body(frame) {
            return self.player_hit(i, body, ms);
        }
        if let [134, 0, 16, body @ ..] = frame {
            return self.human_visual(i, body, ms);
        }
        if let [134, 0, 18, body @ ..] = frame {
            return self.sync_visuals(i, body, ms);
        }
        if let [134, 0, 23, body @ ..] = frame {
            return self.change_safety(i, body, ms);
        }
        if let Some(body) = PacketKind::ForageItemFound.body(frame) {
            return self.forage_found(i, body, ms);
        }
        if let Some(body) = PacketKind::FishingAction.body(frame) {
            return self.fishing_action(i, body, ms);
        }
        if let Some(body) = PacketKind::PlayerEmptyShot.body(frame) {
            return self.player_empty_shot(i, body, ms);
        }
        if let Some(body) = PacketKind::PlayerSteppedOnGlass.body(frame) {
            return self.stepped_on_glass(i, body, ms);
        }
        if let [134, 0, 173, body @ ..] = frame {
            return Ok(PacketOutcome::from_strict(self.live[i].attack_collision_report(body)));
        }
        if let [134, 0, kind @ (46 | 47 | 51), b @ ..] = frame {
            return Ok(PacketOutcome::from_strict(self.zombie_packet(i, *kind, b, ms)));
        }
        if let [134, 0, 87, body @ ..] = frame {
            let Some((id, pos, _)) = before else {
                return Ok(PacketOutcome::Denied);
            };
            match climb::state_near(body, id.online(), pos) {
                None => {
                    eprintln!("Refused StatePacket: invalid envelope or player binding");
                    return Ok(PacketOutcome::Malformed);
                }
                Some(false) => {
                    // A delayed state cannot move the player, wake them, or start a climb.
                    let peer = &mut self.live[i];
                    peer.climb = None;
                    if peer.stale_states == 0 {
                        eprintln!("Ignored StatePacket outside the accepted position range");
                    }
                    peer.stale_states += 1;
                    return Ok(PacketOutcome::Accepted);
                }
                Some(true) => (),
            }
            if self.exercise_state(i, body) {
                return Ok(PacketOutcome::Accepted);
            }
            if let Some(result) = self.rest_request(i, frame, ms)? {
                return Ok(PacketOutcome::from_strict(result));
            }
            let peer = &mut self.live[i];
            if peer.out.len() > MAX_NOTIFICATIONS {
                return Ok(PacketOutcome::Stale);
            }
            climb::Climb::begin(peer, &self.world.doors, body, pos, ms);
            if peer.climb.is_some() {
                peer.cancel_action(true);
            }
            return Ok(PacketOutcome::Accepted);
        }
        if before.is_some()
            && matches!(frame, [134, 0, 121 | 122, ..])
            && self.workout_request(i, frame, ms)?
        {
            eprintln!("Dispatch claimed: kind=122 handler=workout_request");
            self.live[i].cancel_cargo_door(true);
            return Ok(PacketOutcome::Accepted);
        }
        // Ordinary client log notifications must not interrupt an ongoing workout.
        let client_command = stock::command_route(frame);
        if client_command != Some(stock::LOG_COMMAND) && matches!(frame,
            [134, 0, 17 | 19 | 68 | 78 | 79 | 81..=83 | 120 | 140 | 141 | 143 | 149 | 197 | 198 | 210 | 214, ..]
            | [134, 0, 122 | 123, _, 1, ..] | [134, 1, 5..=10 | 39, ..])
        {
            self.live[i].cancel_workout(true);
        }
        if before.is_some() && let Some(result) = self.rest_request(i, frame, ms)? {
            return Ok(PacketOutcome::from_strict(result));
        }
        if before.is_some() && matches!(frame, [134, 0, 121 | 122, ..])
            && self.cargo_door_request(i, frame, ms)
        {
            return Ok(PacketOutcome::Accepted);
        }
        if matches!(frame, [134, 0, 19 | 81..=83 | 120, ..] | [134, 0, 122 | 123, _, 1, ..]) {
            self.live[i].cancel_cargo_door(true);
        }
        if let [134, 0, kind @ (68 | 78 | 79 | 81..=83), b @ ..] = frame {
            return Ok(PacketOutcome::from_strict(self.vehicle(i, *kind, b, ms)));
        }
        if matches!(frame, [134, 0, 13 | 14 | 122 | 123, ..])
            && self.fleet.occupied(self.live[i].link).is_some()
        {
            // Packet 120 checks each endpoint against the passenger lease.
            // Movement and on-foot timed actions remain unavailable here.
            // Log so a stale seat (actions silently swallowed) is visible.
            eprintln!(
                "Vehicle gate: kind={} len={} occupied={:?}",
                frame[2],
                frame.len(),
                self.fleet.occupied(self.live[i].link)
            );
            return Ok(PacketOutcome::Accepted);
        }
        if before.is_some() && self.world.inventory.is_none() && self.world.pack.items.radios.is_some() {
            if let [134, 1, 36, input @ ..] = frame {
                return Ok(PacketOutcome::from_strict(self.spoken_wave(i, input, ms)));
            }
            if let [134, 1, 39, input @ ..] = frame {
                return self.radio_device(i, input, ms).map(PacketOutcome::from_strict);
            }
            if let [134, 0, 210, input @ ..] = frame {
                return Ok(PacketOutcome::from_strict(self.radio_frequencies(i, input, ms)));
            }
        }
        if let [134, 0, 134, input @ ..] = frame
            && self.world.pack.picker.is_some()
            && let Some((_, pos, _)) = before
        {
            return self.explore_furniture(i, input, pos);
        }
        if let [134, 0, 211, input @ ..] = frame
            && self.world.pack.picker.as_ref().is_some_and(|v| v.has_overlays())
            && before.is_some()
        {
            return Ok(PacketOutcome::from_strict(self.world.storage.correct_overlay(&mut self.live[i], &self.world, input)));
        }
        if let [134, 0, 140, input @ ..] = frame {
            return self.player_alarm(i, input, ms).map(PacketOutcome::from_strict);
        }
        if let [134, 0, 141, input @ ..] = frame {
            return self.world_alarm(i, input, ms).map(PacketOutcome::from_strict);
        }
        if let [134, 0, 142, input @ ..] = frame {
            return self.extended_placement(i, input, ms).map(PacketOutcome::from_strict);
        }
        if let [134, 0, 143, input @ ..] = frame {
            return self.activate_item(i, input, ms).map(PacketOutcome::from_strict);
        }
        if let [134, 0, 136, input @ ..] = frame {
            return Ok(PacketOutcome::from_strict(self.correct_stats(i, input, ms)));
        }
        if let [134, 0, 90, input @ ..] = frame {
            return Ok(PacketOutcome::from_strict(self.correct_meal(i, input, ms)));
        }
        if matches!(frame, [134, 0, 121 | 122, ..]) && self.treatment_request(i, frame, ms)? {
            eprintln!("Dispatch claimed: kind=122 handler=treatment_request");
            return Ok(PacketOutcome::Accepted);
        }
        if matches!(frame, [134, 0, 19 | 120, ..] | [134, 0, 122 | 123, _, 1, ..]) {
            self.live[i].cancel_treatment(true);
        }
        if matches!(frame, [134, 0, 121 | 122, ..]) && self.handcraft_request(i, frame, ms)? {
            eprintln!("Dispatch claimed: kind=122 handler=handcraft_request");
            return Ok(PacketOutcome::Accepted);
        }
        if matches!(frame, [134, 0, 19 | 120, ..] | [134, 0, 122 | 123, _, 1, ..]) {
            self.live[i].cancel_handcraft(true);
        }
        if matches!(frame, [134, 0, 121 | 122, ..]) && self.reading_request(i, frame, ms)? {
            eprintln!("Dispatch claimed: kind=122 handler=reading_request");
            return Ok(PacketOutcome::Accepted);
        }
        if matches!(frame, [134, 0, 19 | 120, ..] | [134, 0, 122 | 123, _, 1, ..]) {
            self.live[i].cancel_reading(true);
        }
        if matches!(frame, [134, 0, 121 | 122, ..]) && self.consolidation_request(i, frame, ms)? {
            eprintln!("Dispatch claimed: kind=122 handler=consolidation_request");
            return Ok(PacketOutcome::Accepted);
        }
        if matches!(frame, [134, 0, 19 | 120, ..] | [134, 0, 122 | 123, _, 1, ..]) {
            self.live[i].cancel_consolidation(true);
        }
        if self.context_door_request(i, frame)? {
            return Ok(PacketOutcome::Accepted);
        }
        if matches!(frame, [134, 0, 121 | 122, ..]) && self.meal_request(i, frame, ms)? {
            eprintln!("Dispatch claimed: kind=122 handler=meal_request");
            return Ok(PacketOutcome::Accepted);
        }
        if matches!(frame, [134, 0, 120, ..] | [134, 0, 122 | 123, _, 1, ..]) {
            self.live[i].cancel_meal(true);
        }
        if matches!(frame, [134, 0, 17 | 121 | 122, ..])
            && let Some(result) = self.clothing_request(i, frame, ms)
        {
            return Ok(PacketOutcome::from_strict(result));
        }
        if matches!(frame, [134, 0, 19 | 120 | 122 | 123, ..]) {
            self.live[i].cancel_clothing();
        }
        if let [134,0,118,request @ ..]=frame {return Ok(PacketOutcome::from_strict(self.map_details(i,request,ms)))}
        if self.lighting_command(i,frame,ms)? {eprintln!("Dispatch claimed: handler=lighting_command"); return Ok(PacketOutcome::Accepted)}
        if let Some(result) = self.script_packet(i, frame, ms) {
            eprintln!("Dispatch claimed: handler=script_packet");
            return Ok(PacketOutcome::from_strict(result));
        }
        if let [134,1,11,body @ ..]=frame {
            return self.war_request(i,body,ms).map(PacketOutcome::from_strict);
        }
        if let [134,1,kind @ 23..=30,body @ ..]=frame {
            return self.safehouse_packet(i,256+u16::from(*kind),body,ms).map(PacketOutcome::from_strict);
        }
        if let [134,0,255,body @ ..]=frame {
            return self.ticket_packet(i,255,body,ms).map(PacketOutcome::from_strict);
        }
        if let [134,1,kind @ 0..=2,body @ ..]=frame {
            return self.ticket_packet(i,256+u16::from(*kind),body,ms).map(PacketOutcome::from_strict);
        }
        if let [134,0,kind @ (245..=252 | 254),body @ ..]=frame {
            return self.faction_packet(i,*kind,body,ms).map(PacketOutcome::from_strict);
        }
        let p = &self.live[i];
        if matches!(frame, [0x86, 0, 177 | 180 | 183 | 184, ..]) {
            return Ok(PacketOutcome::from_strict(self.sound(i, frame, ms)));
        }
        if PacketKind::RangedWeaponSound.body(frame).is_some()
            || PacketKind::LoopedRangedWeaponSound.body(frame).is_some() {
            return Ok(self.ranged_sound(i, frame, ms));
        }
        if let [0x86, 1, kind @ (16 | 18), b @ ..] = frame {
            return Ok(PacketOutcome::from_strict(self.chat(i, *kind, b, ms)));
        }
        if matches!(frame, [0x86, 0, 24 | 35..=37, ..]) {
            return Ok(PacketOutcome::from_strict(self.medical(i, frame, ms)));
        }
        if let [0x86, 0, 91, b @ ..] = frame {
            return self.drink(i, b, ms).map(PacketOutcome::from_strict);
        }
        if let [0x86, 1, kind @ 5..=10, b @ ..] = frame {
            return self.trade_packet(i, *kind, b, ms).map(PacketOutcome::from_strict);
        }
        // Packet 198 is shared. Short login logs must reach the active-player handler.
        if client_command == Some(("stove", "setOvenParamsAndToggle")) && frame.len() <= 256 {
            return self.stove(i, frame).map(PacketOutcome::from_strict);
        }
        if frame.starts_with(&[0x86, 0, 214]) {
            return self.sync_lamp(i, frame).map(PacketOutcome::from_strict);
        }
        if frame.starts_with(&[0x86, 0, 197]) {
            return match frame.len() {
                18 => self.sync_curtain(i, frame).map(PacketOutcome::from_strict),
                26 => self.stove(i, frame).map(PacketOutcome::from_strict),
                28 => self.sync_generator(i, frame).map(PacketOutcome::from_strict),
                27 | 30 | 31..=127 => self.sync_door(i, frame).map(PacketOutcome::from_strict),
                _ => Ok(PacketOutcome::Denied),
            };
        }
        if let [0x86, 0, 149, b @ ..] = frame {
            return self.item_fields(i, b, ms).map(PacketOutcome::from_strict);
        }
        if let [0x86, 0, 19, b @ ..] = frame {
            return self.equip(i, b).map(PacketOutcome::from_valid);
        }
        if let [0x86, 0, 33, b @ ..] = frame {
            return self.drop_held_items(i, b, ms).map(PacketOutcome::from_valid);
        }
        // LuaTimedActionNew.stop sends GeneralAction.Reject, not a
        // second request. Never interpret a 121 payload as an action.
        if let [0x86, 0, 121, _, 0, 0, 0] | [0x86, 0, 122 | 123, ..] = frame {
            eprintln!("Dispatch claimed: kind=122 handler=timed_action (catch-all)");
            return Ok(PacketOutcome::from_strict(self.timed_action(i, frame[2], &frame[3..], ms)));
        }
        if let [0x86, 0, 120, b @ ..] = frame {
            self.live[i].cancel_action(true);
            self.live[i].climb = None;
            return self.transaction(i, b, ms).map(PacketOutcome::from_valid);
        }
        let moves = p.moves;
        let climb = p.climb;
        let outcome = self.world.handle(&mut self.live[i], frame, ms)?;
        if outcome != PacketOutcome::Accepted {
            return Ok(outcome);
        }
        if let Some(id) = self.live[i].active() {
            if let Some((_, previous, _)) = before {
                if self.live[i].moves != moves {
                    self.live[i].cancel_transfer(true);
                    self.live[i].cancel_handcraft(true);
                    self.live[i].cancel_treatment(true);
                    self.live[i].cancel_reading(true);
                    self.live[i].cancel_workout(true);
                    self.show_workout(i);
                    self.live[i].cancel_clothing();
                    self.live[i].cancel_action(true);
                    self.check_trade(ms);
                    self.movement_activity(i, id, true, ms)?;
                    if self.live[i].active().is_some() {
                        self.replicate_step(i, previous, climb, ms);
                    }
                } else if self.live[i].motion.is_some() {
                    self.movement_activity(i, id, false, ms)?;
                }
            } else {
                self.live[i].notify(vec![134, 1, 21]); // PlayerConnectedToChat
                self.begin_life(i, ms)?;
                self.world.reconcile(&mut self.live[i]);
                self.world.sync_issued(&mut self.live[i]);
                let announcement = self.world.connected(id, false)?;
                self.climate.send_initial_climate(&mut self.live[i]);
                for j in 0..self.live.len() {
                    if i != j
                        && let Some(other) = self.live[j].active()
                    {
                        self.live[i].notify(self.world.connected(other, false)?);
                        self.live[j].notify(announcement.clone());
                        self.replay_text_color(i,other);
                        self.replay_text_color(j,id);
                        if let Some(frame) = self.survival.perks(other) {
                            self.live[i].notify(frame);
                        }
                        if let Some(frame) = self.survival.perks(id) {
                            self.live[j].notify(frame);
                        }
                        self.world.announce_hands(other, &mut self.live[i]);
                        self.world.announce_hands(id, &mut self.live[j]);
                        if let Some((_, center, width)) = self.world.viewer(&self.live[i])
                            && let Some((_, pos, _)) = self.world.viewer(&self.live[j])
                            && center.relevant(pos, width)
                            && let Some(frame) = self.rest_image(other, pos)
                        {
                            self.live[i].notify(frame);
                        }
                    }
                }
                // Clear stale delegated ownership before showing server actors.
                self.faction_entry(i);
                self.safehouse_entry(i);
                self.live[i].notify(vec![134, 0, 45, 0, 0]);
                self.send_population(i, None);
                self.script_player(id, true);
            }
        }
        Ok(PacketOutcome::Accepted)
    }
}
impl Protocol for Host<'_> {
    fn joined(&mut self, link: Connection) {
        if let Some(old) = self.live.iter().find(|p| p.link.addr == link.addr) {
            self.left(old.link);
        }
        self.live.push(Peer::new(link));
    }
    fn left(&mut self, link: Connection) {
        if let Some(i) = self.live.iter().position(|p| p.link == link) {
            self.release(i);
            let p = self.live.remove(i);
            self.forget_loader(p.link,self.elapsed);
            if let Some(id) = p.id {
                self.world.visits.disconnect(id.owner, &self.live);
            }
            if self.reader.is_some() {
                self.unload();
            }
            println!(
                "Session closed: refused={} checksum={} files={} chunks_queued={} entries={} moves_committed={} corrections_queued={} stale_states={} attack_reports={} long_moves={}",
                p.refused,
                p.checked,
                p.file,
                p.downloads.completed,
                p.entries,
                p.moves,
                p.queued_corrections,
                p.stale_states,
                p.attack_reports,
                p.long_moves
            );
        }
    }
    fn frame(&mut self, link: Connection, frame: &[u8], ms: u64) -> io::Result<()> {
        if let Some(f) = &mut self.debug_frames {
            use std::io::Write as _;
            let hex: String = frame.iter().map(|b| format!("{b:02x}")).collect();
            let _ = writeln!(f, "ms={ms} addr={} len={} {hex}", link.addr, frame.len());
        }
        let Some(i) = self.live.iter().position(|p| p.link == link) else {
            return Ok(());
        };
        if matches!(self.live[i].phase, Phase::Lobby | Phase::Loading | Phase::Active { .. }) {
            self.traffic.received(frame);
        }
        match self.live[i].phase {
            Phase::Closing(_) => (),
            Phase::Login => self.logins.start(&mut self.live[i], frame, ms),
            phase => {
                let outcome = if matches!(phase, Phase::Verifying)
                    || self.live[i].overflow
                    || self.live[i].out.len() >= 4096
                {
                    PacketOutcome::Stale
                } else {
                    self.trade.select(Some(link));
                    let result = self.dispatch(i, frame, ms);
                    self.trade.select(None);
                    result?
                };
                if outcome.terminal() {
                    self.live[i].log_refused_frame(phase, frame);
                    if matches!(phase, Phase::Active { .. })
                        && let Some((module, method)) = stock::command_route(frame)
                        && self.world.pack.assets.settings.command_log.log_command(module, method)
                    {
                        eprintln!("Refused client command: {module}.{method}");
                    }
                    self.release(i);
                    self.live[i].refuse(ms);
                    self.forget_loader(link,ms);
                }
            }
        }
        Ok(())
    }
    fn advance(&mut self, ms: u64) -> io::Result<()> {
        self.poll_login(ms);
        self.advance_loading(ms);
        let previous = self.elapsed;
        self.advance_safehouses(ms)?;
        self.send_zone_changes();
        let report = self
            .world
            .app
            .advance(ms.saturating_sub(self.elapsed), EmptyWorldPolicy::Pause)
            .map_err(|e| io::Error::other(format!("tick: {e:?}")))?;
        let prior_minutes = self.world.clock.age_minutes();
        let prior_silence = self.world.clock.radio_silence();
        let (time_frame, save_due) = self.world.clock.advance(&report, &self.world.app)?;
        // Every timed or character checkpoint in this tick must see the
        // weather computed for exactly the same active timestamp.
        let climate_publication = self.prepare_climate();
        if save_due {
            self.world.clock.save(self.world.app.store())?;
        }
        if let Some(frame) = time_frame {
            for peer in &mut self.live {
                if peer.active().is_some() {
                    peer.notify(frame.clone());
                }
            }
        }
        if !prior_silence && self.world.clock.radio_silence() {
            self.publish_radio_silence();
        }
        // Survival CAS checkpoints include this tick's active time, not
        // the preceding transport maintenance time.
        self.population_tick(ms)?;
        self.survival_tick(ms)?;
        self.advance_drainables(prior_minutes)?;
        self.advance_parked_power(prior_minutes)?;
        self.advance_radios(prior_minutes)?;
        self.advance_media(ms)?;
        self.advance_alarms(ms)?;
        self.check_trade(ms);
        self.advance_transfers(ms)?;
        self.advance_cargo_doors(ms)?;
        self.advance_clothing(ms)?;
        self.advance_meals(ms)?;
        self.advance_reading(ms)?;
        self.advance_workouts(ms)?;
        self.advance_consolidations(ms)?;
        self.advance_handcraft(ms)?;
        self.advance_treatments(ms)?;
        self.advance_actions(ms)?;
        self.climate_tick(climate_publication);
        self.fleet_tick(ms);
        self.map_tick();
        if ms / 250 != previous / 250 {
            self.observe_visits()?;
        }
        self.elapsed = ms;
        self.script_time(&report,previous);
        self.advance_power()?;
        self.advance_lamps()?;
        self.advance_machines()?;
        if ms / 1000 != previous / 1000 {
            self.advance_loot()?;
        }
        if self.reader.is_some() && ms / 1000 != previous / 1000 {
            self.unload();
        }
        Ok(())
    }
    fn flush(
        &mut self,
        link: Connection,
        ms: u64,
        send: &mut dyn FnMut(Lane, &[u8]) -> NativeSend,
    ) -> bool {
        let position_message=self.position_message(link,ms);
        let Some(p) = self.live.iter_mut().find(|p| p.link == link) else {
            return false;
        };
        if p.overflow || matches!(p.phase,Phase::Closing(until) if ms>=until) {
            return false;
        }
        let traffic = &mut self.traffic;
        let mut send = |lane, frame: &[u8]| traffic.end_packet(send, lane, frame);
        // A split mutable snapshot started on an empty ordered queue. Finish
        // that exact version before any newer deltas, even across flush calls.
        let mut budget = 64;
        while p.downloads.pinned() && !matches!(p.phase, Phase::Closing(_)) {
            if budget == 0 {
                return true;
            }
            let f = p
                .downloads
                .offer(&self.world.map, self.reader.as_ref())
                .expect("resident split")
                .expect("pinned request");
            match send(Lane::Ordered, &f) {
                NativeSend::Enqueued => self.world.commit_fragment(p),
                NativeSend::Deferred => return true,
                _ => return false,
            }
            budget -= 1;
        }
        if p.overflow {
            return false;
        }
        let mut bytes = 0;
        if p.active().is_some() {p.loaded_cells.enqueue_cells(&mut p.out)}
        while let Some(f) = p.out.front() {
            match send(Lane::Ordered, f) {
                NativeSend::Enqueued => {
                    bytes += f.len();
                    p.transactions.queued(f, ms);
                    p.cargo_doors.queued(f, ms);
                    p.wardrobe.queued(f, ms);
                    p.meals.queued(f, ms);
                    p.reading.queued(f, ms);
                    p.workout.queued(f, ms);
                    p.consolidation.queued(f, ms);
                    p.handcraft.queued(f, ms);
                    p.treatment.queued(f, ms);
                    p.actions.queued(f, ms);
                    p.public_map.queued(f);
                    p.lobby_data.accepted(f, ms);
                    p.out.pop_front();
                    if bytes >= 8000 {
                        break;
                    }
                }
                NativeSend::Deferred => return true,
                _ => return false,
            }
        }
        if matches!(p.phase, Phase::Closing(_)) {
            return true;
        }
        if let Some(message)=position_message {
            if !message.frame.is_empty() {
                match send(Lane::Ordered,&message.frame) {
                    NativeSend::Enqueued=>{},
                    NativeSend::Deferred=>return true,
                    _=>return false,
                }
            }
            p.remote_view.sent(message,ms);
        }
        if let Phase::Active { admission, .. } = p.phase {
            let app = &mut self.world.app;
            let Some(generation) = app.admission_generation(&admission) else {
                return false;
            };
            let online = p.active().unwrap().online();
            let Ok(result) = app.flush_correction(&admission, ms, |offer| {
                if offer.generation != generation || offer.peer.0 != link.addr.to_string() {
                    return NativeSend::MissingSession;
                }
                send(
                    Lane::Ordered,
                    &encode_correction_frame(online, offer.item.correction.center),
                )
            }) else {
                return false;
            };
            match result {
                Attempt::Consumer(NativeSend::Enqueued) => p.queued_corrections += 1,
                Attempt::Consumer(NativeSend::MissingSession | NativeSend::Disconnected) => {
                    return false;
                }
                Attempt::Consumer(NativeSend::Deferred | NativeSend::Dropped) => return true,
                _ => (),
            }
        }
        // Only resolve state after the matching terrain generation has been
        // delivered. Recompute the body on each retry, behind older deltas.
        while p.out.is_empty() && bytes<8000 && budget>1 {
            let frame=match self.world.map.pending_object_frame(&mut p.downloads) {
                Ok(Some(f))=>f,
                Ok(None)=>break,
                Err(())=>return false,
            };
            match send(Lane::Ordered,&frame) {
                NativeSend::Enqueued=>{
                    p.downloads.object_requests.pop_front();
                    bytes+=frame.len();
                    budget-=1;
                }
                NativeSend::Deferred=>return true,
                _=>return false,
            }
        }
        if let Some(reader) = &self.reader
            && let Err(e) = p.downloads.schedule(&self.world.map, reader, ms)
        {
            eprintln!("terrain scheduling unavailable: {e}");
            return false;
        }
        for _ in 0..budget {
            let f = match p.downloads.offer(&self.world.map, self.reader.as_ref()) {
                Ok(Some(f)) => f,
                Ok(None) => break, // empty queue or waiting for a verified page
                Err(e) => {
                    eprintln!("verified terrain page unavailable: {e}");
                    return false;
                }
            };
            let lane = if p.downloads.ordered(&self.world.map) {
                // A current snapshot cannot overtake older queued deltas.
                if !p.out.is_empty() {
                    break;
                }
                Lane::Ordered
            } else {
                Lane::Chunk
            };
            match send(lane, &f) {
                NativeSend::Enqueued => self.world.commit_fragment(p),
                NativeSend::Deferred => break,
                _ => return false,
            }
        }
        true
    }
}
