//! Timed transfers between indexed world objects and local inventory zero.
//! The item, weight, access tile and object identity all come from the host.
mod catalog;
mod clothing;
mod definitions;
mod documents;
pub(super) use documents::{Book, Symbol as MapSymbol};
mod food;
pub(super) use food::{Beverage, Food};
pub(super) mod groups;
mod hands;
mod loot;
pub(super) mod recipes;
pub(super) use loot::{Picker, Roll as LootRoll};
pub(super) use loot::{adjusted_chance,install_draws};
pub(super) use loot::reveal_recipes;
pub(super) use loot::literature_cooldown;
pub(super) use loot::{day_night_cycle, sandbox_values};
pub(super) use definitions::{Definitions, Equipment, Mechanics};
pub(super) use definitions::Drain as DrainSpec;
pub(super) use clothing::Wardrobe;
pub(super) const WORN_SLOTS: i32 = clothing::BAG_LOCATIONS.len() as i32;
mod storage;
pub(super) use storage::Workout;
pub(super) use storage::adjusted_capacity;
pub(super) use storage::FoodSync;
pub(super) use storage::{Care, Consolidation, Handcraft, Meals, Reading, Storage, Treatment, materials};
pub(super) mod trade;
mod transfer;
mod wire;

// Fallback path when no loot picker is configured. Keep malformed input
// terminal, but treat well-formed non-actionable requests as stale no-ops.
pub(super) fn container_outcome(input: &[u8], pos: Position) -> PacketOutcome {
    match wire::container_request(input, pos) {
        Ok(Some(_)) => PacketOutcome::Accepted,
        Ok(None) => PacketOutcome::Stale,
        Err(reason) => {
            eprintln!("Refused RequestItemsForContainer: {reason}");
            PacketOutcome::Malformed
        }
    }
}
use wire::{Address, TransactionState, player};
pub(super) use transfer::Transactions;
use transfer::{Batch, Stamp};
use super::*;
use crate::persistence::items::Location;
use catalog::{Catalog, DIRECTORY, Entry, Item};

// Building grants and recovered materials share the atomic controls store.
// Keep their durable identities distinct from each other and catalog rows.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Issued {
    Key(i32),
    Sheet(i32),
    Part(i32, bool),
    // Location key remains stable when a portion's current mass changes.
    Material(i32, i32, u32),
    // Physical ID, immutable base kind, contents in thousandths and reduction.
    Bag(i32, i32, u32, u8),
}
type Personal = std::collections::BTreeMap<Issued, (i32, Vec<u8>)>;
// Recomposition changes a bag's contents and token while its worn reference
// stays attached to its physical ID. Carry the two through the same preflight.
struct Carried {
    roots: Personal,
    worn: clothing::Bags,
}
impl std::ops::Deref for Carried {
    type Target = Personal;
    fn deref(&self) -> &Personal { &self.roots }
}
impl std::ops::DerefMut for Carried {
    fn deref_mut(&mut self) -> &mut Personal { &mut self.roots }
}
impl IntoIterator for Carried {
    type Item = <Personal as IntoIterator>::Item;
    type IntoIter = <Personal as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter { self.roots.into_iter() }
}
impl Carried {
    fn into_values(self) -> impl Iterator<Item = (i32, Vec<u8>)> {
        self.roots.into_values()
    }
    fn project(&self, body: &mut Vec<u8>, hands: hands::Hands) -> Option<()> {
        let mut slots = Vec::new();
        for (slot, item) in clothing::ordered(self.worn) {
            let index = self.values().position(|(id, _)| *id == item)?;
            if hands.contains(&Some(item)) {
                return None;
            }
            slots.push((clothing::BAG_LOCATIONS[slot], u16::try_from(index + 3).ok()?));
        }
        starter::project_equipped(body, self.values().map(|(id, g)| (*id, g.as_slice())), hands, &slots)
    }
}
impl Issued {
    fn weight(self) -> u64 {
        match self {
            Self::Material(_, _, mass) => u64::from(mass),
            Self::Bag(_, kind, contents, _) => materials::weight(kind) + u64::from(contents),
            Self::Key(_) => 50,
            Self::Sheet(_) => 1000,
            Self::Part(_, true) => 100,
            Self::Part(_, false) => 300,
        }
    }
}
// Five decimal places preserve whole percentages on a thousandth-unit item.
fn burden(personal: &Carried, hands: hands::Hands) -> u64 {
    let mut weight = 0;
    for (&token, (id, _)) in &personal.roots {
        weight += if !hands.contains(&Some(*id)) && !personal.worn.contains(&Some(*id)) {
            token.weight() * 100
        } else if let Issued::Bag(_, kind, contents, reduction) = token {
            materials::weight(kind) * 30 + u64::from(contents) * u64::from(100 - reduction)
        } else {
            token.weight() * 30
        };
    }
    weight
}
fn remaining_weight(body: &[u8], personal: &Carried, hands: hands::Hands) -> Option<u64> {
    let (limit, worn) = starter::carrying(body)?;
    Some((limit * 10).checked_sub(worn * 10 + burden(personal, hands))? / 10)
}
pub(super) fn carried_load(
    world: &WorldHost<'_>,
    owner: OwnerId,
    body: &[u8],
    max_weight: i32,
) -> Option<f32> {
    if world.inventory.is_some() {
        return None;
    }
    let (_, worn) = starter::carrying(body)?;
    let hands = materials::held(&world.controls, owner);
    let mass = worn * 10 + burden(&issued(world, owner), hands);
    let limit = max_weight.max(0) as u64 * 100_000;
    // Heavy Load increases through 175% of capacity. The thermal model
    // applies its own 100% cap after this shared physical-mass calculation.
    Some(mass as f32 / limit.max(1) as f32)
}
// Check the receiving inventory as one final image, including hand changes.
// Use tenths of a thousandth so the equipped multiplier is applied once
// per physical ID and rounding does not accumulate across a batch.
fn can_receive(
    body: &[u8],
    personal: &Carried,
    hands: [Option<i32>; 2],
    receiving: bool,
) -> Option<()> {
    if receiving {
        remaining_weight(body, personal, hands)?;
    }
    personal.project(&mut body.to_vec(), hands)
}
fn issued(world: &WorldHost<'_>, owner: OwnerId) -> Carried {
    let controls = &world.controls;
    let mut groups = world.doors.key_items(controls, owner);
    groups.extend(world.storage.issued(controls, owner));
    groups.extend(curtains::issued(controls, owner));
    groups.extend(lamps::issued(controls, owner));
    Carried { roots: groups, worn: clothing::bags(controls, owner) }
}
pub(super) fn project_issued(
    world: &WorldHost<'_>,
    owner: OwnerId,
    body: &mut Vec<u8>,
) -> io::Result<Vec<i32>> {
    let groups = issued(world, owner);
    if !groups.is_empty() || groups.worn.iter().any(Option::is_some) {
        groups.project(body, materials::held(&world.controls, owner)).ok_or_else(invalid)?;
    }
    Ok(groups.values().map(|(id, _)| *id).collect())
}
impl WorldHost<'_> {
    // Packet 300 describes existing top-level items. Build the ordered
    // list from the committed owner image, never from script item fields.
    pub(super) fn item_list_images(&self, owner:OwnerId, ids:&[(i32,u16)]) -> Option<Vec<Vec<u8>>> {
        if ids.len()>50 {return None}
        let mut sought=std::collections::HashMap::new();
        for (i,&(id,kind)) in ids.iter().enumerate() {
            if sought.insert(id,(kind,i)).is_some() {return None}
        }
        let mut rows=vec![Vec::new();ids.len()];
        let mut remaining=60_000usize;
        let mut add=|data:&[u8]| -> Option<()> {
            let id=i32::from_be_bytes(data.get(3..7)?.try_into().ok()?);
            if let Some(&(registry,index))=sought.get(&id) {
                if !rows[index].is_empty() || data[..2]!=registry.to_be_bytes() {return None}
                remaining=remaining.checked_sub(data.len()+4)?;
                rows[index].extend_from_slice(data);
            }
            Some(())
        };
        let profile=self.records.get(&owner)?.profile.as_ref()?;
        for data in starter::starter_items(&profile.body)? {add(data)?}
        if let Some(inv)=&self.inventory {
            for (item,loc) in inv.catalog.items.iter().zip(&inv.locations) {
                if loc.owner==Some(owner) {add(item.group.get(8..)?)?}
            }
        } else {
            for (_,(_,group)) in issued(self,owner) {add(group.get(8..)?)?}
        }
        rows.iter().all(|v|!v.is_empty()).then_some(rows)
    }
    // A character-only edit can still make a reconnect image too large.
    // Project carried items and hand references onto a scratch body using
    // exactly the same catalog or structural producer as a real connection.
    pub(super) fn profile_fits(&self, owner: OwnerId, body: &[u8]) -> bool {
        if body.len() > 65536 {
            return false;
        }
        let mut projected = body.to_vec();
        match &self.inventory {
            Some(inv) => inv.project(owner, &mut projected).is_ok(),
            None => project_issued(self, owner, &mut projected).is_ok(),
        }
    }
    pub(super) fn room_for_supply(&self, owner: OwnerId, weight: u64) -> bool {
        let Some(profile) = &self.records[&owner].profile else {
            return false;
        };
        let items = issued(self, owner);
        let hands = materials::held(&self.controls, owner);
        remaining_weight(&profile.body, &items, hands).is_some_and(|n| n >= 10 * weight)
            && profile.body.len() + items.values().map(|(_, g)| g.len()).sum::<usize>() + 512 <= 65536
    }
    pub(super) fn room_for_key(&self, owner: OwnerId, code: i32, serial: i32) -> bool {
        // An unopened character has no inventory or worn table yet. Grants
        // will be projected against its issued kit during first admission.
        let Some(record) = self.records.get(&owner) else {
            return false;
        };
        let Some(profile) = &record.profile else { return true };
        if self.inventory.is_some() {
            return true;
        }
        let Some(key) = self.doors.key_group(code, serial) else {
            return false;
        };
        let mut image = issued(self, owner);
        image.insert(Issued::Key(code), key).is_none()
            && can_receive(&profile.body, &image, materials::held(&self.controls, owner), true).is_some()
    }
    /// Read-only ordered projection shared by server scripts. Include each
    /// physical item once, even when it is referenced by both hand slots.
    pub(super) fn owned_items(&self, owner: OwnerId) -> Option<InventoryView<'_>> {
        let body = &self.records[&owner].profile.as_ref()?.body;
        let (capacity, starter_load) = starter::carrying(body)?;
        let mut load = starter_load * 10;
        let mut contents = 3000u64;
        let hands;
        let mut out = Vec::new();
        let mut add = |data: &[u8]| self.storage.snapshot_item(&self.pack.items, data, None, &mut out);
        for data in starter::starter_items(body)? {
            add(data)?;
        }
        if let Some(inv) = &self.inventory {
            hands = inv.held(owner);
            for (item, loc) in inv.catalog.items.iter().zip(&inv.locations) {
                if loc.owner == Some(owner) {
                    add(item.group.get(8..)?)?;
                    contents += u64::from(item.weight);
                    load += u64::from(item.weight) * if hands.contains(&Some(item.id)) { 30 } else { 100 };
                }
            }
        } else {
            hands = materials::held(&self.controls, owner);
            let personal = issued(self, owner);
            load += burden(&personal, hands);
            for (token, (_, group)) in personal {
                add(group.get(8..)?)?;
                contents += token.weight();
            }
        }
        Some(InventoryView {
            items: out,
            hands,
            worn: starter::dressed(body)?,
            worn_bags: clothing::bags(&self.controls, owner),
            capacity: (capacity / 10_000).min(100) as u32,
            load: load as f32 / 100_000.,
            contents: contents as f32 / 1000.,
        })
    }
}
impl Definitions {
    pub(in crate::server) fn parked_charge(&self, data:&[u8])->Option<f32> {
        let state=self.describe(data)?;
        let drain=state.definition.drain?;
        let fraction=drain.fraction(state.uses);
        (!state.definition.hidden && fraction.is_finite()).then_some(fraction)
    }
    // Installed components have separate physical ownership. Extract
    // measurements only, never register them as reachable inventory.
    pub(in crate::server) fn parked_equipment(
        &self, data:&[u8], part:&mlua::Table,
    )->mlua::Result<()> {
        let Some(state)=self.describe(data) else {return Ok(())};
        if state.definition.hidden {return Ok(())}
        part.raw_set("installedWeight",state.weight as f32/1000.)?;
        if let Some(drain)=state.definition.drain {
            part.raw_set("charge",drain.fraction(state.uses))?;
        }
        if let Some(spec)=state.mechanics {
            part.raw_set("maximum",spec.max_capacity)?;
            part.raw_set("durability",spec.durability)?;
        }
        Ok(())
    }
    // Decode the same deterministic factory output as ordinary creation.
    // The positive serialization key is local to this temporary buffer.
    // Only the negative VM handle is ever exposed to a script.
    pub(super) fn script_preview(
        &self, registry: u16, handle: i32, hour: f32,
    ) -> Option<InventoryView<'_>> {
        if handle >= 0 || !hour.is_finite() {
            return None;
        }
        let d = self.loot_definition(registry)?;
        if d.hidden {
            return None;
        }
        // Fresh Key objects other than Padlock start with the -1 sentinel.
        // Deserializing a saved -1 has a different meaning. Supply only
        // the base fields here and initialize the detached subclass below.
        let fresh_key = self.stock_loot && d.family == "key" && !d.padlock
            && matches!(d.name.as_str(), "Key1" | "Key_Blank" | "CarKey" | "KeyPadlock" | "CombinationPadlock");
        let fresh_animal = self.has_animals() && d.family == "animal" && d.name == "Animal";
        let data = if fresh_key || fresh_animal || self.stock_loot && (d.detached_food() || d.garment_preview()) {
            let mut bytes = registry.to_be_bytes().to_vec();
            bytes.push(255);
            bytes.extend(handle.checked_neg()?.to_be_bytes());
            bytes.push(0);
            bytes
        } else if self.stock_loot && matches!(d.name.as_str(),
            "BathTowel" | "DishCloth" | "BathTowelWet" | "DishClothWet")
        {
            self.preview_towel(registry, handle)?
        } else if self.stock_loot && d.loot.publication.is_some() {
            d.preview_publication(registry, handle)?
        } else if d.simple && (d.craft_plain || d.drain.is_some() || d.food.is_some()
            || self.stock_loot && d.literature().is_some())
            && let Some((_, body)) = self.create_item(registry, handle.checked_neg()?, None)
        {
            body
        } else {
            self.preview_creation(registry, handle, hour)?
        };
        let mut state = self.decode_instance(&data, true)?;
        if fresh_key {
            state.key = Some((-1, 0));
        }
        if d.literature().is_some() && state.book.is_none() {
            return None;
        }
        if let Some(food) = &mut state.food {
            food.last = hour;
            food.frozen_update = hour;
            food.age = 0.;
        }
        let load = state.weight as f32 / 1000.;
        Some(InventoryView {
            items: vec![OwnedItem {
                id: handle, registry, visual: definitions::Visual::read(&data), parent: None,
                state: Some(state),
                bag: d.bag.map(|spec| BagView {
                    capacity: spec.capacity, reduction: spec.reduction, contents: 0,
                    size: spec.size, explored: false, looted: false,
                }),
            }],
            hands: [None; 2], worn: 0, worn_bags: Default::default(),
            capacity: 0, load, contents: load,
        })
    }
}
pub(super) struct InventoryView<'a> {
    pub items: Vec<OwnedItem<'a>>,
    pub hands: hands::Hands,
    pub worn: u8,
    pub worn_bags: clothing::Bags,
    pub capacity: u32,
    pub load: f32,
    pub contents: f32,
}
pub(super) struct OwnedItem<'a> {
    pub id: i32,
    pub registry: u16,
    pub visual: Option<definitions::Visual>,
    pub state: Option<definitions::ItemState<'a>>,
    pub parent: Option<i32>,
    pub bag: Option<BagView>,
}
pub(super) struct BagView {
    pub capacity: u32,
    pub reduction: u8,
    pub contents: u32,
    pub size: u32,
    pub explored: bool,
    pub looted: bool,
}
const MAX_WAIT: u64 = 5000;
const ACCEPT: u8 = TransactionState::Accept as u8;
const DONE: u8 = TransactionState::Done as u8;
const REJECTED: u8 = TransactionState::Reject as u8;
fn invalid() -> io::Error {
    io::Error::other("invalid indexed container or item projection")
}

pub(super) struct WeaponState {
    pub id: i32,
    pub condition: u8,
    pub name: String,
    pub category: String,
}

impl WorldHost<'_> {
    pub(super) fn held_ids(&self, owner: OwnerId) -> [Option<i32>; 2] {
        match &self.inventory {
            Some(inventory) => inventory.held(owner),
            None => materials::held(&self.controls, owner),
        }
    }
    // Resolve the held physical item from the committed hand slot. The
    // client-reported weapon id is only a lookup key; the condition and
    // definition come from authoritative inventory state.
    pub(super) fn held_weapon(&self, owner: OwnerId, id: i32) -> Option<WeaponState> {
        let group = if let Some(inventory) = &self.inventory {
            if !inventory.held(owner).contains(&Some(id)) { return None; }
            let index = inventory
                .locations
                .iter()
                .position(|l| l.owner == Some(owner) && l.id == id)?;
            &inventory.catalog.items[index].group
        } else {
            if !materials::held(&self.controls, owner).contains(&Some(id)) { return None; }
            self.storage.hand_group(id)
        };
        let data = group.get(8..)?;
        let state = self.pack.items.describe(data)?;
        Some(WeaponState {
            id,
            condition: state.condition,
            name: state.definition.name.clone(),
            category: state.definition.category.clone(),
        })
    }
}

pub(super) struct Inventory {
    catalog: Catalog,
    locations: Vec<Location>,
    hands: HashMap<OwnerId, hands::Hands>,
}
impl Inventory {
    pub(super) fn verify(pack: &Prepared, map: &Map) -> io::Result<()> {
        Storage::directory(map, pack)?;
        if Catalog::import(map)?.is_some() || map.audit() == terrain::Audit::Expanded {
            pack.starter.verify_inventory()?;
        }
        Ok(())
    }
    pub(super) fn open(
        pack: &Prepared,
        map: &mut Map,
        store: &CheckpointStore,
    ) -> io::Result<Option<Self>> {
        // Opting into the dictionary binds a fresh enrollment identity. In
        // that mode the original three cabinets participate in the same
        // directory and transaction store as all other verified furniture.
        // The catalog location store only exists in catalog mode; a DB
        // created in either mode must not be rejected by the other.
        if pack.items.enabled() {
            return Ok(None);
        }
        let Some(mut catalog) = Catalog::import(map)? else {
            return Ok(None);
        };
        let origins = catalog
            .items
            .iter()
            .map(|i| (i.id, i.home))
            .collect::<Vec<_>>();
        let restore = |e| io::Error::other(format!("inventory restore: {e:?}"));
        let locations = store.item_locations(&origins).map_err(restore)?;
        if locations.is_empty() {
            return Ok(None);
        }
        pack.starter.verify_inventory()?;
        catalog
            .looted
            .extend(store.looted_containers().map_err(restore)?);
        if catalog
            .looted
            .iter()
            .any(|&key| Entry::lookup(key).is_none())
            || DIRECTORY
                .iter()
                .any(|&entry| !catalog.fits(entry, &locations, 0))
            || locations.iter().zip(&catalog.items).any(|(state, item)| {
                state.revision != 0
                    && (!catalog.looted.contains(&state.container)
                        || !catalog.looted.contains(&item.home))
            })
        {
            return Err(invalid());
        }
        for coord in catalog.chunks() {
            catalog.publish(map, coord, &locations)
        }
        let mut inventory = Self {
            catalog,
            locations,
            hands: HashMap::new(),
        };
        inventory.restore_hands(store)?;
        Ok(Some(inventory))
    }
    pub(super) fn project(&self, owner: OwnerId, body: &mut Vec<u8>) -> io::Result<()> {
        let groups = self
            .catalog
            .items
            .iter()
            .zip(&self.locations)
            .filter_map(|(i, l)| (l.owner == Some(owner)).then_some((i.id, i.group.as_slice())));
        starter::project_inventory(body, groups, self.held(owner)).ok_or_else(invalid)
    }
    // Compare to the snapshots actually sent. If a loading peer missed a
    // relocation, remove the old copy before adding the new one. Never send
    // a delta for a chunk the peer has not received.
    pub(super) fn reconcile(&self, p: &mut Peer) {
        let mut removals = Vec::new();
        let mut additions = Vec::new();
        for &entry in DIRECTORY {
            let Some(seen) = p.downloads.seen_loot.get_mut(&entry.key) else {
                continue;
            };
            let contents = self.catalog.contents(entry.key, &self.locations);
            for &id in seen.iter() {
                if !contents.iter().any(|i| i.id == id) {
                    removals.push(remove(&entry.wire(), id));
                }
            }
            for item in &contents {
                if !seen.contains(&item.id) {
                    additions.push(add(&entry.wire(), item))
                }
            }
            *seen = contents.iter().map(|i| i.id).collect();
        }
        for frame in removals.into_iter().chain(additions) {
            p.notify(frame)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    tx: u8,
    item: i32,
    key: u16,
    pickup: bool,
}
impl Request {
    fn parse(b: &[u8]) -> Option<Self> {
        Self::parse_with(b, |object| {
            DIRECTORY
                .iter()
                .find(|e| e.wire() == *object)
                .map(|e| e.key)
        })
    }
    fn parse_with(b: &[u8], lookup: impl FnOnce(&[u8; 14]) -> Option<u16>) -> Option<Self> {
        if b.len() != 30 || b[0] == 0 || TransactionState::decode(b[1])? != TransactionState::Request
            || b[2..8] != [0, 0, 0, 0, 0, 1] || b[29] != 0
        {
            return None;
        }
        let mut fields = &b[12..29];
        let (object, pickup) = match (Address::read(&mut fields)?, Address::read(&mut fields)?) {
            (object, Address::Player(0)) => (object, true),
            (Address::Player(0), object) => (object, false),
            _ => return None,
        };
        if !fields.is_empty() {
            return None;
        }
        let key = object.resolve(lookup)??;
        Some(Self {
            tx: b[0],
            item: i32::from_be_bytes(b[8..12].try_into().ok()?),
            key,
            pickup,
        })
    }
    fn entry(self) -> Entry {
        Entry::lookup(self.key).expect("request key validated at parse")
    }
    fn reply(self, state: u8, online: i16, duration: u64) -> Vec<u8> {
        self.reply_with(state, online, duration, self.entry().wire())
    }
    fn reply_with(self, state: u8, online: i16, duration: u64, wire: [u8; 14]) -> Vec<u8> {
        let mut f = crate::server::network_frame::PacketKind::ItemTransaction.start_packet();
        f.extend([self.tx, state]);
        f.extend(online.to_be_bytes());
        f.extend(1u32.to_be_bytes());
        f.extend(self.item.to_be_bytes());
        if self.pickup {
            f.extend(wire);
            f.extend(player(online))
        } else {
            f.extend(player(online));
            f.extend(wire)
        }
        f.push(4);
        f.extend(duration.to_be_bytes());
        f
    }
}
fn reject(tx: u8) -> Vec<u8> {
    vec![0x86, 0, 120, tx, REJECTED]
}
fn remove(container: &[u8], id: i32) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::RemoveInventoryItemFromContainer.start_packet();
    f.extend(container);
    f.extend(1u16.to_be_bytes());
    f.extend(id.to_be_bytes());
    f
}
fn add(container: &[u8], item: &Item) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::AddInventoryItemToContainer.start_packet();
    f.extend(container);
    f.extend(1u16.to_be_bytes());
    f.extend(&item.group);
    f
}
