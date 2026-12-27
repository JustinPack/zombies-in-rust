//! Only containers whose complete contents can be weighed accept deposits.
//! Mixed opaque sources preserve their untouched groups in place.
mod alarms;
mod annotations;
mod bags;
mod bulbs;
mod cans;
mod capacity;
pub(in crate::server) use capacity::adjusted as adjusted_capacity;
mod cargo;
mod cold;
mod consolidation;
mod corpse;
mod drain;
mod expanded;
mod exploration;
mod factory;
pub(super) use fields::preference_name;
mod fields;
mod fitness;
mod floor;
mod handcraft;
mod heater;
pub(in crate::server) mod materials;
pub(crate) mod meals;
mod movement;
mod portions;
pub(super) mod radios;
mod reading;
mod respawn;
mod spawns;
mod spoilage;
mod stats;
mod temperature;
mod treatment;
pub(super) mod variants;
mod water;
use super::*;
pub(in crate::server) use consolidation::Consolidation;
pub(super) use consolidation::replace_at;
pub(in crate::server) use fitness::Workout;
pub(in crate::server) use handcraft::Handcraft;
pub(in crate::server) use meals::Meals;
pub(super) use movement::Changes;
pub(in crate::server) use reading::Reading;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
pub(in crate::server) use temperature::FoodSync;
pub(in crate::server) use treatment::{Care, Treatment};
type Tile = (i32, i32, i32);
type Pages = BTreeMap<(i32, i32), terrain::StoragePage>;
const FIRST: u16 = 256;
// Charge singleton sizes for a full direct inventory even on compressed
// pages. Leave room for the enclosing address, metadata and terrain patch.
const SITE_BYTES: usize = 56 * 1024;
const LIMIT: usize = SITE_BYTES / groups::MIN_GROUP;
#[cfg(test)]
mod baked_container_tests {
    use super::*;
    #[test]
    #[ignore = "requires the local prepared world and pinned stock packs"]
    fn baked_counter_retains_rolling_pin_as_a_transferable_item() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/world");
        let bytes = std::fs::read(dir.join("stock-world.data")).unwrap();
        let fingerprint = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref().try_into().unwrap();
        let pack = Prepared::load(&dir, fingerprint).unwrap();
        let (file, body) = pack.snapshot().unwrap();
        let map = pack.index_map(&body, file).unwrap();
        let storage = Storage::directory(&map, &pack).unwrap();
        let address = wire::furniture((10767, 10267, 0), 4, 0);
        let key = storage.lookup(&address).expect("counter must remain registered");
        let site = storage.site(key).unwrap();
        let item = site.items.get(&1965169194).expect("rolling pin must remain available");
        assert_eq!(item.weight(), 1500);
        assert_eq!(item.group[11..15], 1965169194i32.to_be_bytes());
        assert!(storage.materials.contains_key(&1965169194));
    }
}
const _: () = assert!(LIMIT < 1 << 12);
pub(super) const BAG_SLOTS: usize = bags::MAX_TREE - 1;
#[derive(Clone)]
struct Stored {
    token: Issued,
    control: Control,
    group: Vec<u8>,
    bag: Option<bags::Bag>,
}
impl Stored {
    fn weight(&self) -> u64 {
        self.token.weight()
    }
}
struct SourceGroup {
    range: std::ops::Range<usize>,
    ids: Vec<i32>,
}
// Produced only by a staged transformation. Matching IDs alone
// cannot prove that an addition replaced an unrelated removal.
struct SiteReplacement {
    key: u16,
    previous: Arc<terrain::StorageView>,
    from: i32,
    to: i32,
}
struct BoxSite {
    tile: Tile,
    slot: u8,
    compartment: u8,
    range: std::ops::Range<usize>,
    original_groups: u16,
    sources: Vec<SourceGroup>,
    capacity: u16,
    clothing_rack: bool,
    faces: Vec<Tile>,
    items: BTreeMap<i32, Stored>,
    looted: bool,
    distribution: Option<loot::Site>,
    rolled: bool,
    view: Arc<terrain::StorageView>,
    zone: Option<i32>,
    sprite_id: Option<u32>,
    overlay: Option<(terrain::StorageSprite, loot::Style)>,
    corpse: Option<corpse::Body>,
    vehicle: Option<cargo::Compartment>,
}
impl BoxSite {
    fn populated(&self) -> bool {
        self.range.len() != 4
    }
    fn writable(&self) -> bool {
        !self.populated() || self.sources.len() == usize::from(self.original_groups)
    }
    fn wire(&self) -> [u8; 14] {
        let (x, y, z) = self.tile;
        wire::furniture(
            (x, y, z as i8),
            i16::from(self.slot),
            i16::from(self.compartment),
        )
    }
    fn overlay_frame(&self, name: &str) -> Vec<u8> {
        let (x, y, z) = self.tile;
        // Packet 211 uses NetObject, whose short slot precedes the square.
        let mut frame = vec![134, 0, 211, 1];
        frame.extend(i16::from(self.slot).to_be_bytes());
        frame.extend(x.to_be_bytes());
        frame.extend(y.to_be_bytes());
        frame.push(z as u8);
        frame.extend((name.len() as u16).to_be_bytes());
        frame.extend(name.as_bytes());
        for _ in 0..4 {
            frame.extend((-1f32).to_be_bytes());
        }
        frame
    }
    fn location(&self) -> i64 {
        let k = self.marker();
        let band = if self.corpse.is_some() {
            1i64 << 45
        } else if self.vehicle.is_some() {
            1i64 << 44
        } else {
            0
        };
        band + 1 + (i64::from(k.1) << 13) + i64::from(k.2 & 8191)
    }
    fn marker(&self) -> Control {
        if let Some(part) = &self.vehicle {
            return Control(16, i32::from(part.id), (1 << 14) | i32::from(self.slot));
        }
        let (x, y, z) = self.tile;
        let slot = (z + 32) * 128 + i32::from(self.slot);
        // Both coordinates are in 0..32768. Use the spare bit above Y
        // for a second physical compartment. The sign bit remains clear
        // and all 13 low location bits remain available to the site.
        let xy = (x << 16) | y | (i32::from(self.compartment) << 15);
        Control(16, xy, slot | (i32::from(self.corpse.is_some()) << 13))
    }
    fn deposits(&self) -> Control {
        let Control(_, xy, slot) = self.marker();
        Control(38, xy, slot)
    }
    fn fits(&self, extra: u64) -> bool {
        self.items.len() + usize::from(extra != 0) <= LIMIT
            && self.items.values().map(Stored::weight).sum::<u64>() + extra
                <= u64::from(self.capacity) * 1000
    }
    fn snapshot(
        &self,
        items: &BTreeMap<i32, Stored>,
        explored: bool,
        overlay: Option<Arc<str>>,
    ) -> Arc<terrain::StorageView> {
        // Revisions only compare live snapshots of this physical site.
        // Preserve a revision only for continuously resident, byte-identical
        // items. An ID that left and returned must be removed then added
        // even if the original and final bodies happen to be identical.
        let revision = self.view.revision + 1;
        let images = items
            .iter()
            .map(|(&id, item)| {
                let prior = self.view.images.get(&id).filter(|_| {
                    self.items
                        .get(&id)
                        // Retained cargo bags receive child deltas directly.
                        // Replacing their roots as well would add each new child twice.
                        .is_some_and(|old| {
                            old.group == item.group
                                || self.vehicle.is_some() && old.bag.is_some() && item.bag.is_some()
                        })
                });
                (id, prior.copied().unwrap_or(revision))
            })
            .collect();
        Arc::new(terrain::StorageView {
            rolled: explored && self.distribution.is_some(),
            revision,
            images,
            overlay,
        })
    }
    // Both the directory and a transaction plan iterate sites in key order.
    fn stage(
        &self,
        key: u16,
        items: &BTreeMap<i32, Stored>,
        explored: bool,
        looted: bool,
        pages: &mut Pages,
    ) {
        let page = pages.entry((self.tile.0 / 8, self.tile.1 / 8)).or_default();
        let overlay = self
            .overlay
            .as_ref()
            .filter(|_| explored || looted)
            .map(|(slot, style)| {
                let name = style.image(items.len());
                slot.project(&name, page);
                name
            });
        page.views
            .push((key, self.snapshot(items, explored, overlay)));
        if !explored && !looted {
            return;
        }
        let looted = looted || self.corpse.as_ref().is_some_and(|b| b.initial_looted);
        if let Some(body) = &self.corpse {
            body.project_links(page, items, self.writable());
        }
        let mut edits = Vec::new();
        if !self.writable() {
            // Never keep or republish an opaque neighbor's bytes. Pickups are
            // monotonic: a group only shrinks and can never reappear at source.
            let mut count = self.original_groups;
            for source in &self.sources {
                let remaining: Vec<_> = source
                    .ids
                    .iter()
                    .filter(|id| items.contains_key(id))
                    .copied()
                    .collect();
                if remaining.len() == source.ids.len() {
                    continue;
                }
                let mut group = Vec::new();
                if let Some((first, rest)) = remaining.split_first() {
                    group.extend((remaining.len() as u32).to_be_bytes());
                    group.extend(&items[first].group[4..]);
                    for id in rest {
                        group.extend(id.to_be_bytes());
                    }
                } else {
                    count -= 1;
                }
                edits.push((source.range.clone(), group));
            }
            let [a, b] = count.to_be_bytes();
            edits.push((self.range.start..self.range.start + 3, vec![1, a, b]));
            edits.push((self.range.end - 1..self.range.end, vec![1]));
        } else {
            let mut b = vec![1];
            if self.corpse.is_some() {
                // Worn and attached indices are into this exact item order.
                b.extend((items.len() as u16).to_be_bytes());
                for item in items.values() {
                    b.extend(&item.group);
                }
            } else {
                groups::encode(&mut b, items.values().map(|item| item.group.as_slice()));
            }
            b.push(u8::from(looted));
            edits.push((self.range.clone(), b));
        }
        for (range, data) in edits {
            page.edits.insert(range.start, (range.end, data));
        }
    }
    fn access(&self, key: u16, p: &Peer, w: &WorldHost<'_>) -> bool {
        let mut here: Option<Tile> = None;
        // Diagnostic: every denial names its gate. Loot and transfer
        // failures are otherwise indistinguishable silent Ok(true)s.
        macro_rules! deny {
            ($reason:expr) => {{
                // Background temperature/stat sweeps routinely probe distant
                // sites. Keep their expected adjacency misses opt-in.
                static TRACE_DISTANCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                if $reason != "not_adjacent" || *TRACE_DISTANCE.get_or_init(||
                    std::env::var_os("ZR_DEBUG_ACCESS_DISTANCE").is_some()) {
                eprintln!(
                    "Access denied: key={key} site={:?} here={here:?} reason={}",
                    self.tile, $reason
                );
                }
                return false;
            }};
        }
        if !w.permits_loot(p,self.tile) {deny!("permits_loot")}
        if let Some(part) = &self.vehicle {
            return part.access(self.tile, p, w, None);
        }
        let Phase::Active { admission, .. } = p.phase else {
            deny!("not_active")
        };
        if !p
            .downloads
            .seen_storage
            .get(&key)
            .is_some_and(|seen| Arc::ptr_eq(seen, &self.view))
        {
            deny!("seen_storage")
        }
        let Some((_, pos, _)) = w.viewer(p) else {
            deny!("no_viewer")
        };
        here = Some(pos.tile());
        let here = here.unwrap();
        if self.corpse.is_some() && !floor::reachable(w, p, here, self.tile) {
            deny!("corpse_unreachable")
        }
        if here.2 != self.tile.2
            || !w
                .app
                .can_access(&admission, p.active().unwrap().owner, here)
        {
            deny!("binding_or_level")
        }
        // Approach faces are the audited front tiles. They are a subset of
        // the tiles a player can stand on, not the only ones: a container
        // whose geometry yields no faces (mask-less open ground) or one
        // approached from its side was previously unreachable even though
        // the client legitimately opened it from an adjacent tile.
        if self.faces.contains(&here)
            && p.downloads.received_chunk((here.0 / 8, here.1 / 8))
            && !w.app.world().obstructed(here, self.tile)
        {
            return true;
        }
        // Adjacency fallback: stand on the container tile, or on a
        // cardinal neighbour, with the chunk downloaded and no dynamic
        // barrier between. Stock checks distance only -- the walk mask
        // edge onto a furniture tile is closed because the object
        // occupies the square, not because a wall separates the player
        // from the container, so requiring crossing_open here made
        // every container with a closed facing edge unlooted.
        // Chebyshev distance 1 (cardinal or diagonal): the client
        // opens containers from diagonal tiles too.
        if here == self.tile
            || (here.0.abs_diff(self.tile.0) <= 1 && here.1.abs_diff(self.tile.1) <= 1)
        {
            if !p.downloads.received_chunk((here.0 / 8, here.1 / 8)) {
                deny!("chunk_not_received")
            }
            if w.app.world().obstructed(here, self.tile) {
                deny!("obstructed")
            }
            return true;
        }
        deny!("not_adjacent")
    }
}
pub(super) fn factory_id(id: i32) -> bool {
    (factory::FIRST_CREATED..factory::END_CREATED).contains(&id)
}

#[derive(Default)]
pub(in crate::server) struct Storage {
    sites: Vec<BoxSite>,
    food_cursor: usize,
    food_sources: BTreeMap<i64, bool>,
    removal_days: Option<u32>,
    cooling: BTreeMap<i64, cold::Unit>,
    cookers: BTreeMap<Control, bool>,
    cold_power: BTreeMap<Control, i64>,
    playback: BTreeMap<i32, radios::playback::Playback>,
    // Carrier or floor location, root ID, container or placement revision, timestamp.
    towels: BTreeMap<i32, Option<(i64, i32, i64, u64)>>,
    towel_poll: u64,
    lookup: HashMap<[u8; 14], u16>,
    corpses: HashMap<(Tile, u8), u16>,
    compartments: BTreeMap<(i16, u8), u16>,
    materials: BTreeMap<i32, Stored>,
    recovered: i32,
    source_ids: BTreeSet<i32>,
    parents: BTreeMap<i32, i32>,
    counts: loot::Counts,
    pub(super) home_tapes: BTreeSet<i16>,
    spawns: spawns::Spawns,
    features: loot::Features,
    respawn: respawn::Schedule,
    ground: floor::Ground,
}
impl Storage {
    pub(super) fn directory(map: &Map, pack: &Prepared) -> io::Result<Self> {
        let defs = &pack.items;
        let mut result = Self::default();
        if let Some(picker) = &pack.picker {
            result.features = picker.features(map)?;
        }
        let mut budget = 64usize << 20;
        let factor = if defs.cooling.is_some() {
            let (factor, removal) =
                loot::fridge_factor(pack.assets.sandbox()).ok_or_else(invalid)?;
            result.removal_days = removal;
            factor
        } else {
            0.
        };
        let faces = map.storage_faces();
        let legacy = if defs.enabled() {
            Catalog::import(map)?
        } else {
            None
        };
        let mut pending = Vec::new();
        let containers = map.furniture().flat_map(|(tile, o, base, storages)| {
            // Multi-container objects carry every compartment, in client
            // container-index order. Single-container objects fall back to
            // the legacy single-site + cooling detection below.
            if !storages.is_empty() {
                return storages
                    .into_iter()
                    .enumerate()
                    .filter_map(move |(index, slot)| {
                        Some((tile, o, base, index as u8, slot?))
                    })
                    .collect::<Vec<_>>()
                    .into_iter();
            }
            let mut slots = [o.storage, None];
            if o.storage.is_none()
                && let Some(selection) = &defs.cooling
            {
                for (index, slot) in slots.iter_mut().enumerate() {
                    *slot = o
                        .cold_storage(base, index as u8)
                        .or_else(|| (index == 0).then(|| o.cooker_storage(base)).flatten())
                        .filter(|(_, _, _, kind)| selection.accepts(kind));
                }
            }
            slots
                .into_iter()
                .enumerate()
                .filter_map(move |(index, slot)| Some((tile, o, base, index as u8, slot?)))
                .collect::<Vec<_>>()
                .into_iter()
        });
        for (tile, o, base, compartment, (at, end, capacity, kind)) in containers {
            let large = expanded::large_source(base, at);
            if large && pack.picker.is_none() {
                continue;
            }
            if !(0..32768).contains(&tile.0)
                || !(0..32768).contains(&tile.1)
                || result.sites.len() > usize::from(u16::MAX - FIRST)
            {
                if large {
                    continue;
                }
                return Err(invalid());
            }
            let mut site = BoxSite {
                tile,
                slot: o.slot,
                compartment,
                range: at..end,
                original_groups: 0,
                sources: Vec::new(),
                capacity,
                clothing_rack: kind == "clothingrack",
                faces: faces(tile),
                items: BTreeMap::new(),
                looted: false,
                rolled: false,
                view: Arc::default(),
                zone: None,
                sprite_id: o.storage_sprite_id(base),
                overlay: None,
                corpse: None,
                vehicle: None,
                distribution: pack.picker.as_ref().and_then(|_| {
                    if base[at] != 0 || base[end - 1] != 0 || matches!(kind, "stove" | "microwave")
                    {
                        return None;
                    }
                    let intensity = pack
                        .room_geometry
                        .loot_intensity((tile.0 / 8, tile.1 / 8))?;
                    let room = map.furniture_room(tile);
                    if let Some(id) = room {
                        pack.room_geometry.room_name(id)?;
                    }
                    Some(loot::Site {
                        tile,
                        kind,
                        room,
                        intensity,
                    })
                }),
            };
            let source = expanded::Furniture {
                kind,
                sprite: pack.picker.as_ref().filter(|p| p.has_overlays())
                    .and_then(|_| o.storage_sprite(base)),
            };
            if large {
                pending.push(expanded::Candidate {
                    bytes: base,
                    site,
                    source: expanded::Source::Furniture(source),
                });
                continue;
            }
            let known = legacy.as_ref().and_then(|catalog| {
                DIRECTORY
                    .iter()
                    .find(|entry| entry.wire() == site.wire())
                    .map(|entry| (catalog, *entry))
            });
            if let Some((_, entry)) = known
                && !site.faces.contains(&entry.access)
            {
                site.faces.push(entry.access);
            }
            let mut nested = BTreeMap::new();
            if site.populated()
                && site
                    .import(
                        &base[at..end],
                        defs,
                        known,
                        &mut result.source_ids,
                        &mut nested,
                    )
                    .is_none()
            {
                continue;
            }
            for (id, item) in nested {
                budget = budget
                    .checked_sub(item.group.len() + 384)
                    .ok_or_else(invalid)?;
                if result.materials.insert(id, item).is_some() {
                    return Err(invalid());
                }
            }
            for item in site.items.values() {
                budget = budget
                    .checked_sub(2 * item.group.len() + 256)
                    .ok_or_else(invalid)?;
            }
            result.bind_furniture(site, source, base, pack, map, factor);
        }
        if defs.enabled() {
            result.import_corpses(map, pack, &mut budget, &mut pending)?;
            result.import_cargo(pack, &mut budget)?;
            result.import_ground(map, defs, &mut budget)?;
            result.import_expanded(pending, pack, map, factor, budget);
        }
        result.sites.sort_unstable_by_key(|s| {
            (
                s.vehicle.is_none() && s.original_groups > 128,
                s.vehicle.as_ref().map(|v| v.id),
                s.corpse.is_some(),
                s.tile,
                s.slot,
                s.compartment,
            )
        });
        // Diagnostic: dump registered sites in the spawn chunks so a
        // missing compartment shows up at startup, not at transfer time.
        for s in &result.sites {
            if (1345..=1346).contains(&(s.tile.0 / 8))
                && (1283..=1284).contains(&(s.tile.1 / 8))
            {
                eprintln!(
                    "Site registered: tile={:?} slot={} compartment={} kind={} items={}",
                    s.tile,
                    s.slot,
                    s.compartment,
                    s.distribution
                        .as_ref()
                        .map(|d| d.kind)
                        .unwrap_or("none"),
                    s.items.len()
                );
            }
        }
        for (n, s) in result.sites.iter().enumerate() {
            for (&id, item) in &s.items {
                if result.materials.insert(id, item.clone()).is_some() {
                    return Err(invalid());
                }
            }
            let key = FIRST + n as u16;
            let duplicate = if let Some(part) = &s.vehicle {
                result.compartments.insert((part.id, s.slot), key)
            } else if s.corpse.is_some() {
                result.corpses.insert((s.tile, s.slot), key)
            } else {
                result.lookup.insert(s.wire(), key)
            };
            if duplicate.is_some() {
                return Err(invalid());
            }
        }
        if let Some(catalog) = legacy {
            for item in catalog.items {
                let key = result
                    .lookup(&Entry::lookup(item.home).ok_or_else(invalid)?.wire())
                    .ok_or_else(invalid)?;
                let stored = result
                    .site(key)
                    .and_then(|s| s.items.get(&item.id))
                    .ok_or_else(invalid)?;
                if stored.group != item.group {
                    return Err(invalid());
                }
            }
        }
        result.bind_home_tapes(defs)?;
        Ok(result)
    }
    pub(in crate::server) fn open(
        map: &mut Map,
        controls: &Controls,
        doors: &doors::Doors,
        pack: &Prepared,
    ) -> io::Result<Self> {
        let defs = &pack.items;
        let mut result = Self::directory(map, pack)?;
        cold::restore_supply(&mut result, controls)?;
        let mut locations = HashMap::new();
        let mut markers = BTreeSet::new();
        for (n, s) in result.sites.iter_mut().enumerate() {
            if locations.insert(s.location(), n).is_some() {
                return Err(invalid());
            }
            markers.insert(s.marker());
            s.looted = controls.get(s.marker()) == Some(1);
            if (s.vehicle.is_some() || s.corpse.is_some())
                && s.items.iter().any(|(&id, item)| {
                    if spoilage::original_consumed(s, item, controls) {
                        s.corpse.as_ref().is_some_and(|body| body.linked(id))
                    } else {
                        !s.looted && controls.get(item.control).is_some()
                    }
                })
            {
                return Err(invalid());
            }
            if let Some(body) = &mut s.corpse {
                body.restore_links(&s.items, controls);
            }
        }
        let (origins, mut untouched) = result.restore_exploration(pack, controls)?;
        handcraft::validate_origins(controls, &origins)?;
        let mut interiors = spoilage::Interiors::load(controls)?;
        let replacements = spoilage::outputs(controls, &origins, &untouched, &interiors)?;
        let cooked = heater::cooked_origins(controls, &origins)?;
        result.restore_created(defs, controls, origins, &replacements)?;
        heater::restore_origins(&mut result, defs, cooked)?;
        interiors.check(&result, controls, &locations)?;
        let changed_food =
            spoilage::restore_holders(&result, controls, &locations, &mut untouched, &interiors)?;
        let mut expired =
            spoilage::losses(&result, controls, &locations, &mut untouched, &interiors)?;
        for &id in &untouched {
            let item = result.materials.get(&id).ok_or_else(invalid)?;
            if controls.revision(item.control) != 1 {
                return Err(invalid());
            }
        }
        result.restore_materials(controls)?;
        // IDs already present in imported inventories are reserved before
        // allocating C46 outputs. No such source can claim a baked receipt.
        for id in &result.source_ids {
            if result.materials.get(id).and_then(|item| defs.describe(item.group.get(8..)?))
                .and_then(|state| state.food).is_some_and(|food| food.copied_bake)
            {
                return Err(invalid());
            }
        }
        let inherited_food = handcraft::restore(&mut result, defs, controls)?;
        result.restore_fields(defs, controls)?;
        bulbs::restore(&result, defs, controls)?;
        alarms::restore(&mut result, defs, controls)?;
        cans::restore(&mut result, defs, controls)?;
        let milk = water::recover_milk(&result, defs, controls).ok_or_else(invalid)?;
        drain::restore(&mut result, defs, controls)?;
        drain::restore_towels(&mut result, defs, controls)?;
        radios::restore(&mut result, defs, controls)?;
        handcraft::restore_openings(&mut result, defs, controls)?;
        water::restore(&mut result, defs, controls, &milk)?;
    spoilage::restore_baked_origins(&mut result, defs, controls)?;
        heater::restore(&mut result, defs, controls)?;
        handcraft::restore_opened_jars(&mut result, defs, controls, inherited_food)?;
        result.restore_portions(defs, controls, &replacements, false)?;
        spoilage::restore(&mut result, defs, controls)?;
        if !replacements.is_empty() {
            result.restore_portions(defs, controls, &replacements, true)?;
        }
        cold::restore(&mut result, defs, controls)?;
        spoilage::validate_losses(&result, defs, controls)?;
        result.restore_reading(defs, controls)?;
        result.restore_bags(defs, controls, &interiors)?;
        // Recomposition can change a root's size. Reject oversized owners
        // before cloning any of their restored records into a login image.
        let mut remaining = [groups::PROFILE_BYTES; 64];
        for (Control(k, id, _), owner) in controls.entries() {
            if k == 23 && owner > 0 {
                let room = remaining.get_mut(owner as usize - 1).ok_or_else(invalid)?;
                let record = result.materials.get(&id).ok_or_else(invalid)?;
                *room = room.checked_sub(record.group.len()).ok_or_else(invalid)?;
            }
        }
        variants::validate(&result, defs, controls)?;
        for (&root, location) in &interiors.implicit {
            let site = &mut result.sites[*locations.get(location).ok_or_else(invalid)?];
            *site.items.get_mut(&root).ok_or_else(invalid)? =
                result.materials.get(&root).ok_or_else(invalid)?.clone();
        }
        cold::validate_locations(&result, controls)?;
        let mut edited_beds = BTreeSet::new();
        for &key in result.compartments.values() {
            let site = &mut result.sites[usize::from(key - FIRST)];
            for (&id, item) in &mut site.items {
                if item.bag.is_some() && controls.get(bags::marker(id)).is_some() {
                    *item = result.materials.get(&id).ok_or_else(invalid)?.clone();
                    edited_beds.insert(key);
                }
            }
            if !site.fits_recovery(controls) {
                return Err(invalid());
            }
        }
        result.restore_worn_bags(defs, controls)?;
        let mut pages = Pages::new();
        result.restore_ground(map, defs, controls, &mut pages)?;
        if defs.has_animals() {
            for item in result.materials.values() {
                if defs.is_animal(&item.group[8..])
                    && controls
                        .get(item.control)
                        .is_some_and(|v| v <= 0 && !floor::on_ground(v))
                {
                    return Err(invalid());
                }
            }
        }
        // A deposit into an explored container is not a withdrawal. Until
        // the first withdrawal every original and generated root must still
        // be present, plus exactly the number of committed inbound roots.
        let mut deposits = BTreeMap::new();
        for (key @ Control(k, xy, slot), count) in controls.entries() {
            if k != 38 {
                continue;
            }
            let band = if slot & (1 << 13) != 0 { 1i64 << 45 } else { 0 };
            let location = band + 1 + (i64::from(xy) << 13) + i64::from(slot & 8191);
            let s = &result.sites[*locations.get(&location).ok_or_else(invalid)?];
            if s.deposits() != key
                || !s.rolled
                || !(1..=LIMIT as i64 + expired.count(location)).contains(&count)
                || !(1..=count).contains(&controls.revision(key))
            {
                return Err(invalid());
            }
            if !s.looted && controls.get(s.marker()).is_none() {
                let lost = expired.deposits.remove(&location).unwrap_or_default();
                if count < lost || count - lost > LIMIT as i64 {
                    return Err(invalid());
                }
                deposits.insert(location, count - lost);
            }
        }
        // Rebuild the complete per-site image before weighing it. A receipt
        // can contain thousands of members, and each root is inserted once.
        let mut placed = BTreeSet::new();
        for (control, value) in controls.entries() {
            let (location, id, token, group) = match control {
                Control(23, id, _) if value < 0 && value > -floor::GROUND => (
                    value.checked_neg().ok_or_else(invalid)?,
                    id,
                    result.materials[&id].token,
                    result.materials[&id].group.clone(),
                ),
                Control(12, id, 0) if value < 0 => (
                    value.checked_neg().ok_or_else(invalid)?,
                    id,
                    Issued::Sheet(id),
                    curtains::sheet_group(id),
                ),
                Control(15, code, serial) if value > 0 => {
                    let (id, group) = doors.key_group(code, serial).ok_or_else(invalid)?;
                    (value, id, Issued::Key(code), group)
                }
                Control(20, id, kind) => {
                    let packed = controls.get(Control(18, id, kind)).ok_or_else(invalid)?;
                    if value < 0 || (packed >> 24 == 65) != (value > 0) {
                        return Err(invalid());
                    }
                    if value == 0 {
                        continue;
                    }
                    (
                        value,
                        id,
                        Issued::Part(id, kind == 1),
                        lamps::group(id, kind == 1, (packed & 0xffffff) as u32),
                    )
                }
                Control(16, _, _) if !matches!(value, 0 | 1) || !markers.contains(&control) => {
                    return Err(invalid());
                }
                Control(79, xy, slot) if !markers.contains(&Control(16, xy, slot)) => {
                    return Err(invalid());
                }
                _ => continue,
            };
            let control = if control.0 == 20 {
                Control(18, id, control.2)
            } else {
                control
            };
            let index = *locations.get(&location).ok_or_else(invalid)?;
            let site = &mut result.sites[index];
            if !site.looted
                && controls.get(site.marker()).is_none()
                && !(control.0 == 23 && untouched.contains(&id))
            {
                let count = deposits.get_mut(&location).ok_or_else(invalid)?;
                *count -= 1;
            }
            if !site.writable()
                || site.items.len() >= LIMIT
                || site
                    .items
                    .insert(
                        id,
                        Stored {
                            token,
                            control,
                            group,
                            bag: result.materials.get(&id).and_then(|i| i.bag.clone()),
                        },
                    )
                    .is_some()
            {
                return Err(invalid());
            }
            placed.insert(index);
        }
        for index in placed {
            if !result.sites[index].fits_recovery(controls) {
                return Err(invalid());
            }
        }
        heater::validate_locations(&result, defs, controls)?;
        if !expired.deposits.is_empty() || deposits.values().any(|&remaining| remaining != 0) {
            return Err(invalid());
        }
        for (n, s) in result.sites.iter_mut().enumerate() {
            s.validate_excess(controls)?;
            let deposit = (s.corpse.is_some() && s.distribution.is_none() || s.vehicle.is_some())
                && controls.get(s.marker()) == Some(0);
            if deposit
                && (!s.writable()
                    || s.items.len() as i64
                        + expired.count(s.location())
                        - s.sources.iter().map(|g| g.ids.len() as i64).sum::<i64>()
                        < controls.revision(s.marker()))
            {
                return Err(invalid());
            }
            if controls.get(s.marker()) == Some(0)
                && !deposit
                && (!s.rolled
                    || s.zone.is_none()
                    || s.progress(controls).is_none_or(|p| {
                        p.roots != s.items.len()
                            || p.draws == 0
                            || p.roots == 0 && !expired.draws.contains(&(s.location(), p.draws))
                    }))
            {
                return Err(invalid());
            }
            let automatic =
                changed_food.contains(&s.location()) || expired.count(s.location()) != 0;
            if s.vehicle.is_some() {
                let touched = deposit || s.looted || automatic || edited_beds.contains(&(FIRST + n as u16));
                let image = s
                    .cargo_image(&s.items, s.looted, touched)
                    .ok_or_else(invalid)?;
                s.install_cargo(image);
                continue;
            }
            s.stage(
                FIRST + n as u16,
                &s.items,
                s.rolled || deposit || automatic,
                s.looted || automatic && result.food_sources.get(&s.location()) == Some(&true),
                &mut pages,
            );
        }
        result
            .cargo_fits(&BTreeMap::new(), &BTreeMap::new())
            .ok_or_else(invalid)?;
        for (coord, page) in pages {
            if !map.storage_fits(coord, &page) {
                return Err(invalid());
            }
            result.install_page(map, coord, page);
        }
        Ok(result)
    }
    fn install_page(&mut self, map: &mut Map, coord: (i32, i32), page: terrain::StoragePage) {
        for (key, view) in &page.views {
            self.sites[usize::from(*key - FIRST)].view = view.clone();
        }
        self.ground.install(coord, &page, &self.materials);
        map.publish_storage(coord, page);
    }
    pub(super) fn lookup(&self, wire: &[u8; 14]) -> Option<u16> {
        self.lookup.get(wire).copied()
    }
    pub(super) fn address(&self, key: u16) -> Address<'static> {
        let s = self.site(key).expect("bound storage key");
        let (x, y, z) = s.tile;
        if let Some(part) = &s.vehicle {
            Address::Vehicle((x, y, z as i8), part.id, i16::from(s.slot))
        } else if s.corpse.is_some() {
            Address::Corpse((x, y, z as i8), i16::from(s.slot))
        } else {
            Address::Furniture((x, y, z as i8), i16::from(s.slot), i16::from(s.compartment))
        }
    }
    pub(super) fn wire(&self, key: u16) -> [u8; 14] {
        self.site(key).expect("bound storage key").wire()
    }
    fn site(&self, key: u16) -> Option<&BoxSite> {
        self.sites.get(usize::from(key.checked_sub(FIRST)?))
    }
    pub(in crate::server) fn reconcile(&self, p: &mut Peer) {
        let mut keys: Vec<_> = p.downloads.seen_storage.keys().copied().collect();
        keys.sort_unstable();
        // A newly installed (or restored) snapshot may contain an item
        // already moved to a visible box while this split was pinned. Its
        // removal must precede queued additions to that other endpoint.
        let ground = self.ground.reconcile(p, &self.materials);
        let first_add = p
            .out
            .iter()
            .position(|f| matches!(f.as_slice(), [134, 0, 69 | 125 | 129, ..]));
        self.publish_site_frames(p, keys, first_add, ground, &[]);
    }
    // The stock client recomputes the sprite after a completed transfer.
    // Accept only a report about a current visible object. A stale local
    // guess receives our exact committed image and never reaches a peer.
    pub(in crate::server) fn correct_overlay(
        &self,
        p: &mut Peer,
        w: &WorldHost<'_>,
        input: &[u8],
    ) -> bool {
        let Some(target) = wire::overlay_target(input) else {
            return false;
        };
        let Some(key) = self.lookup(&target) else {
            return true;
        };
        let Some(site) = self.site(key) else {
            return true;
        };
        if let Some(name) = &site.view.overlay
            && p.downloads
                .received_chunk((site.tile.0 / 8, site.tile.1 / 8))
            && site.access(key, p, w)
        {
            let frame = site.overlay_frame(name);
            if &frame[3..] != input {
                p.notify(frame);
            }
        }
        true
    }
    fn publish_sites(
        &self,
        p: &mut Peer,
        keys: impl IntoIterator<Item = u16>,
        before: Option<usize>,
    ) {
        self.publish_site_frames(p, keys, before, floor::GroundDelta::default(), &[]);
    }
    // One transfer can invalidate both endpoints, including a box
    // restored by a cancelled split. Queue the complete delta before
    // advancing any box revision used by the next access check.
    fn publish_site_frames(
        &self,
        p: &mut Peer,
        keys: impl IntoIterator<Item = u16>,
        before: Option<usize>,
        ground: floor::GroundDelta,
        replacements: &[SiteReplacement],
    ) {
        if p.overflow { return; }
        let floor::GroundDelta { mut removals, later, views } = ground;
        let available = MAX_NOTIFICATIONS.saturating_sub(p.out.len());
        if later.len() + removals.len() > available {
            p.overflow = true;
            return;
        }
        let mut changed = std::collections::BTreeSet::new();
        let mut additions = vec![];
        let mut overlays = vec![];
        let keys = keys.into_iter();
        // Keep space for a full remove, add and overlay per site.
        // If a large cooking batch would consume the queue, retain
        // the compressed delta representation for that site.
        let mut extra = available.saturating_sub(later.len() + removals.len())
            .saturating_sub(keys.size_hint().1.unwrap_or(usize::MAX).saturating_mul(3));
        for key in keys {
            let Some(s) = self.site(key) else { continue };
            let seen = if let Some(part) = &s.vehicle {
                // Full images and deltas share the same ordered queue.
                // Chunk splits never install a vehicle or its inventory.
                if !p.cars.contains(&part.id) {
                    continue;
                }
                &part.previous
            } else {
                if !p.downloads.received_chunk((s.tile.0 / 8, s.tile.1 / 8)) {
                    continue;
                }
                let Some(seen) = p.downloads.seen_storage.get(&key) else {
                    continue;
                };
                seen
            };
            if Arc::ptr_eq(seen, &s.view) || !changed.insert(key) {
                continue;
            }
            let address = self.address(key);
            let mut removed: Vec<_> = seen
                .images
                .iter()
                .filter_map(|(&id, rev)| (s.view.images.get(&id) != Some(rev)).then_some(id))
                .collect();
            let mut replaced = BTreeSet::new();
            if !replacements.is_empty() && !removed.is_empty() {
                let swaps: Vec<_> = replacements.iter().filter(|r| {
                    r.key == key && Arc::ptr_eq(&r.previous, seen)
                        && removed.binary_search(&r.from).is_ok()
                        && !s.view.images.contains_key(&r.from)
                        && !seen.images.contains_key(&r.to)
                        && s.view.images.contains_key(&r.to)
                }).collect();
                let all = swaps.len() == removed.len()
                    && s.view.images.iter()
                        .filter(|&(id, rev)| seen.images.get(id) != Some(rev))
                        .count() == swaps.len();
                let charge = if all { swaps.len().saturating_sub(2) } else { swaps.len() };
                if charge <= extra && !swaps.is_empty() {
                    extra -= charge;
                    for r in swaps {
                        removed.retain(|id| *id != r.from);
                        replaced.insert(r.to);
                        additions.push(consolidation::replace_at(
                            address, r.from, &s.items[&r.to].group,
                        ));
                    }
                }
            }
            let added: Vec<_> = s
                .view
                .images
                .iter()
                .filter_map(|(id, rev)| {
                    (!replaced.contains(id) && seen.images.get(id) != Some(rev))
                        .then(|| s.items[id].group.as_slice())
                })
                .collect();
            // The client reports duplicate IDs instead of replacing their
            // contents. Publish only missing or changed records after every
            // removal. A completed empty draw still gets a zero-group reply.
            if !added.is_empty() || (!seen.rolled && s.view.rolled) {
                let mut f = crate::server::network_frame::PacketKind::AddInventoryItemToContainer.start_packet();
                address.write(&mut f).expect("bound container");
                groups::encode(&mut f, added);
                additions.push(f);
            }
            if let Some(name) = &s.view.overlay
                && seen.overlay != s.view.overlay
                && (!name.is_empty()
                    || seen.overlay.is_some()
                    || s.overlay
                        .as_ref()
                        .is_some_and(|(slot, _)| slot.has_original()))
            {
                overlays.push(s.overlay_frame(name));
            }
            if !removed.is_empty() {
                let mut f = crate::server::network_frame::PacketKind::RemoveInventoryItemFromContainer.start_packet();
                address.write(&mut f).expect("bound container");
                f.extend((removed.len() as u16).to_be_bytes());
                for id in removed {
                    f.extend(id.to_be_bytes());
                }
                removals.push(f);
            }
            if removals.len() + additions.len() + overlays.len() + later.len() > available {
                p.overflow = true;
                return;
            }
        }
        let insert = before.unwrap_or(p.out.len());
        for (offset, frame) in removals.into_iter().enumerate() {
            p.out.insert(insert + offset, frame);
        }
        p.out.extend(additions);
        p.out.extend(overlays);
        p.out.extend(later);
        p.downloads.seen_ground.extend(views);
        for key in changed {
            if let Some(s) = self.site(key)
                && s.vehicle.is_none()
                && let Some(seen) = p.downloads.seen_storage.get_mut(&key)
            {
                *seen = s.view.clone();
            }
        }
    }
}
