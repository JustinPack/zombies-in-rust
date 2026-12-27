//! Packet 120: validate the whole ordered list twice, then publish one commit.
//! The peer supplies endpoints and physical IDs, never item bytes or timing.
            use super::*;
            use crate::persistence::items::Transfer;
use crate::server::inventory::storage::meals;
use std::collections::{BTreeMap, BTreeSet};

// A request must be publishable in one pass. Each leg can remove and
// add, plus the per-request overhead and a possible overlay per site.
// Cap the count before allocating. Charge actual distinct sites later.
const FIXED_FRAMES: usize = 4;
const MAX_ENTRIES: usize = (MAX_NOTIFICATIONS - FIXED_FRAMES) / 2;
type Floor = (i32, i32, i32);
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Leg {
    pub item: i32,
    pub from: Option<u16>,
    pub to: Option<u16>,
    pub source_bag: Option<i32>,
    pub dest_bag: Option<i32>,
    // A bag addressed through a world object must be at exactly this
    // square. A carried bag has no square and requires player ownership.
    pub source_world: Option<Floor>,
    pub dest_world: Option<Floor>,
    pub source_floor: Option<Floor>,
    pub dest_floor: Option<Floor>,
    pub world_pickup: bool,
}
impl Leg {
    fn single(self, tx: u8) -> Option<Request> {
        (self.source_bag.is_none()
            && self.dest_bag.is_none()
            && self.source_floor.is_none()
            && self.dest_floor.is_none()
            && self.from.is_none() != self.to.is_none())
        .then(|| Request {
            tx,
            item: self.item,
            key: self.from.or(self.to).unwrap(),
            pickup: self.to.is_none(),
        })
    }
    fn action_ms(self, grams: u64, halves: u64, prior_fill: Option<(u64, u64)>) -> u64 {
        let outside = self.from.is_some() || self.source_world.is_some() || self.source_floor.is_some();
        let root = !outside && self.source_bag.is_none();
        let floor = self.dest_floor.is_some();
        let to_external = self.to.is_some() || self.dest_world.is_some() || floor;
        let mut ticks = if (root && to_external) || (outside && !to_external) {
            50.0_f32
        } else {
            120.0_f32
        };
        if !self.world_pickup {
            let occupancy = prior_fill.map_or(1.0, |(used, limit)| {
                (used as f32 / 1000.0 / (limit as f32 / 1000.0)).max(0.4)
            });
            ticks = ticks * (grams as f32 / 1000.0).min(3.0) * occupancy;
        }
        if floor {
            if root {
                ticks *= 0.1;
            } else if outside {
                ticks *= 0.2;
            }
        }
        // Keep the float operation order through the final 20 ms tick conversion.
        (ticks * (halves as f32 * 0.5) * 20.0) as u64
    }
    fn duration(self, base_ms: u64, halves: u64) -> u64 {
        let external_source =
            self.from.is_some() || self.source_world.is_some() || self.source_floor.is_some();
        let external_dest = self.to.is_some() || self.dest_world.is_some();
        // The world-object request uses -1 for the item field, so the
        // ordinary source-container weight lookup does not find a member.
        if self.world_pickup {
            return halves * if external_dest { 1200 } else { 500 };
        }
        if self.dest_floor.is_some() {
            return if external_source {
                halves * base_ms * 24 / 100
            } else if self.source_bag.is_some() {
                halves * base_ms * 120 / 100
            } else {
                halves * base_ms / 20
            };
        }
        // Transaction.getDuration: 120 ticks between two external containers,
        // 50 between character and furniture. Entries run concurrently.
        let ticks = if external_source && external_dest
            || !external_source && (self.source_bag.is_some() || !external_dest)
        {
            120
        } else {
            50
        };
        halves * base_ms * ticks / 100
    }
}
#[derive(PartialEq, Eq)]
pub(super) struct Batch {
    tx: u8,
    variant: Option<u16>,
    pub legs: Vec<Leg>,
    pub floor_views: BTreeMap<i32, Vec<[u8; 8]>>,
}
impl Batch {
    // The UI can combine the surrounding squares in an arbitrary order.
    // Echo that order on accepted drops, with stock single-square elision.
    // Never use a reported destination list to choose or authorize a tile.
    fn drop_view(x: i32, y: i32, squares: &[[u8; 8]]) -> Option<Vec<[u8; 8]>> {
        if !(2..=9).contains(&squares.len()) {
            return None;
        }
        let mut view = Vec::with_capacity(squares.len());
        for &pair in squares {
            let a = i32::from_be_bytes(pair[..4].try_into().ok()?);
            let b = i32::from_be_bytes(pair[4..].try_into().ok()?);
            if a.abs_diff(x) > 1 || b.abs_diff(y) > 1 {
                return None;
            }
            if !view.contains(&pair) {
                view.push(pair);
            }
        }
        (view.len() > 1).then_some(view)
    }
    fn publication_limit(&self) -> usize {
        // Removal, addition and at most one overlay per touched cabinet.
        let sites = self
            .legs
            .iter()
            .flat_map(|leg| [leg.from, leg.to])
            .flatten()
            .collect::<BTreeSet<_>>();
        self.legs.len() * 2 + sites.len() + FIXED_FRAMES
    }
    fn edits_bags(&self) -> bool {
        self.variant.is_some()
            || self
                .legs
                .iter()
                .any(|l| l.source_bag.is_some() || l.dest_bag.is_some())
    }
    fn parse(w: &WorldHost<'_>, peer: &crate::server::Peer, mut b: &[u8]) -> Option<Self> {
        // Diagnostic: name the failing stage. A bare None here rejects
        // every transfer with no server-side trace.
        macro_rules! stage {
            ($e:expr, $name:expr) => {{
                match $e {
                    Some(v) => v,
                    None => {
                        eprintln!(
                            "Transfer parse: stage={} len={} head={:02x?}",
                            $name,
                            b.len(),
                            &b[..b.len().min(16)]
                        );
                        return None;
                    }
                }
            }};
        }
        let mut actor_field = stage!(b.get(2..), "actor_field");
        stage!(
            crate::server::network_frame::ConnectionPlayer::parse(peer, &mut actor_field),
            "connection_player"
        );
        if b.len() == 30 && (b[12] == 4 || b[12] == 7 && b[15] == 4) {
            let r = Request::parse_with(
                b,
                |wire| {
                    DIRECTORY
                        .iter()
                        .find(|e| e.wire() == *wire)
                        .map(|e| e.key)
                        .or_else(|| w.storage.lookup(wire))
                },
            )?;
            if r.item <= 0 {
                return None;
            }
            return Some(Self {
                tx: r.tx,
                variant: None,
                floor_views: BTreeMap::new(),
                legs: vec![Leg {
                    item: r.item,
                    from: r.pickup.then_some(r.key),
                    to: (!r.pickup).then_some(r.key),
                    source_bag: None,
                    dest_bag: None,
                    source_world: None,
                    dest_world: None,
                    source_floor: None,
                    dest_floor: None,
                    world_pickup: false,
                }],
            });
        }
        let (h, rest) = b.split_at_checked(8)?;
        let tx = h[0];
        let n = u32::from_be_bytes(h[4..].try_into().ok()?) as usize;
        if tx == 0
            || TransactionState::decode(h[1])? != TransactionState::Request
            || !(1..=MAX_ENTRIES).contains(&n)
        {
            return None;
        }
        b = rest;
        let endpoint = |address: Address<'_>| -> Option<(Option<u16>, Option<i32>)> {
            // Storage endpoints resolve in both modes: catalog mode only
            // keeps the three audited cabinets in its own location store;
            // every other furniture/corpse/vehicle/bag leg is planned by
            // the storage path (see plan_transfer's branch rule).
            if let Address::VehicleBag(pos, id, slot, root) = address
                && root > 0
            {
                return Some((Some(w.storage.lookup_vehicle(pos, id, slot)?), Some(root)));
            }
            if let Address::Vehicle(pos, id, slot) = address {
                return Some((Some(w.storage.lookup_vehicle(pos, id, slot)?), None));
            }
            if let Address::Corpse(pos, index) = address {
                return Some((Some(w.storage.lookup_corpse(pos, index)?), None));
            }
            if let Address::Bag(0, id) = address
                && id > 0
            {
                return Some((None, Some(id)));
            }
            let key = address.resolve(|wire| {
                DIRECTORY
                    .iter()
                    .find(|e| e.wire() == *wire)
                    .map(|e| e.key)
                    .or_else(|| w.storage.lookup(wire))
            })?;
            Some((key, None))
        };
        let mut ids = BTreeSet::new();
        let mut legs = Vec::with_capacity(n);
        let mut floor_views = BTreeMap::new();
        let mut variant = None;
        for _ in 0..n {
            let (id, rest) = stage!(b.split_at_checked(4), "entry_id");
            b = rest;
            let wire_item = i32::from_be_bytes(id.try_into().ok()?);
            let mut source_world = None;
            let mut dest_world = None;
            let (item, from, source_bag, source_floor) = match stage!(Address::read(&mut b), "source_address") {
                Address::GroundItem((x, y, z), actual)
                    if wire_item == -1 || wire_item == actual =>
                {
                    (actual, None, None, Some((x, y, i32::from(z))))
                }
                Address::Floor((x, y, z), squares) if squares.len() <= 9 => {
                    floor_views.insert(wire_item, squares.to_vec());
                    (wire_item, None, None, Some((x, y, i32::from(z))))
                }
                Address::GroundItem((x, y, z), root) if root > 0 => {
                    source_world = Some((x, y, i32::from(z)));
                    (wire_item, None, Some(root), None)
                }
                address => {
                    let (site, bag) = stage!(endpoint(address), "source_endpoint");
                    (wire_item, site, bag, None)
                }
            };
            let (to, dest_bag, dest_floor) = match stage!(Address::read(&mut b), "dest_address") {
                // The optional floorXY list describes the UI's combined
                // view. It never chooses a placement square or a source ID.
                Address::Floor((x, y, z), squares) if source_floor.is_none() => {
                    if let Some(view) = Self::drop_view(x, y, squares) {
                        floor_views.insert(item, view);
                    }
                    (None, None, Some((x, y, i32::from(z))))
                }
                Address::GroundItem((x, y, z), root) if root > 0 => {
                    dest_world = Some((x, y, i32::from(z)));
                    (None, Some(root), None)
                }
                address => {
                    let (site, bag) = stage!(endpoint(address), "dest_endpoint");
                    (site, bag, None)
                }
            };
            if item <= 0 || !ids.insert(item) {
                return None;
            }
            if (from, source_bag, source_floor) == (to, dest_bag, dest_floor) {
                // Only a single authenticated local inventory loop can be
                // a clothing variant. No duration, direction or placement.
                if n != 1
                    || from.is_some()
                    || source_bag.is_some()
                    || source_floor.is_some()
                {
                    return None;
                }
                b = b.strip_prefix(&[1])?;
                variant = Some(storage::variants::registry(
                    &w.pack.items,
                    stock::text(&mut b, 128)?,
                )?);
            }
            legs.push(Leg {
                item,
                from,
                to,
                source_bag,
                dest_bag,
                source_world,
                dest_world,
                source_floor,
                dest_floor,
                world_pickup: wire_item == -1,
            });
        }
        // Placement and moveable extras have separate authority requirements.
        if !(if variant.is_some() {
            b.is_empty()
        } else {
            b == [0]
        }) {
            eprintln!(
                "Transfer parse: stage=trailer len={} head={:02x?}",
                b.len(),
                &b[..b.len().min(16)]
            );
            return None;
        }
        Some(Self {
            tx,
            variant,
            legs,
            floor_views,
        })
    }
    fn reply(&self, w: &WorldHost<'_>, state: u8, online: i16, duration: u64) -> Vec<u8> {
        if let [leg] = self.legs.as_slice()
            && let Some(r) = leg.single(self.tx)
            && (w.inventory.is_some() || matches!(w.storage.address(r.key), Address::Furniture(..)))
        {
            return if w.inventory.is_some() {
                r.reply(state, online, duration)
            } else {
                r.reply_with(state, online, duration, w.storage.wire(r.key))
            };
        }
        let mut f = crate::server::network_frame::PacketKind::ItemTransaction.start_packet();
        f.extend([self.tx, state]);
        f.extend(online.to_be_bytes());
        f.extend((self.legs.len() as u32).to_be_bytes());
        for leg in &self.legs {
            let wire_item = if leg.world_pickup { -1 } else { leg.item };
            f.extend(wire_item.to_be_bytes());
            for (endpoint, bag, floor, world) in [
                (leg.from, leg.source_bag, leg.source_floor, leg.source_world),
                (leg.to, leg.dest_bag, leg.dest_floor, leg.dest_world),
            ] {
                if let (Some(id), Some((x, y, z))) = (bag, world) {
                    Address::GroundItem((x, y, z as i8), id)
                        .write(&mut f)
                        .expect("bound world container");
                    continue;
                }
                if let Some((x, y, z)) = floor {
                    let square = (x, y, z as i8);
                    let address = if let Some(squares) = self.floor_views.get(&leg.item) {
                        Address::Floor(square, squares)
                    } else if leg.source_floor.is_some() {
                        Address::GroundItem(square, leg.item)
                    } else {
                        Address::Floor(square, &[])
                    };
                    address.write(&mut f).expect("bound floor endpoint");
                    continue;
                }
                let address = match endpoint {
                    None => bag.map_or(Address::Player(online), |id| Address::Bag(online, id)),
                    Some(k) if bag.is_some() => w
                        .storage
                        .vehicle_bag(k, bag.unwrap())
                        .expect("bound vehicle bag"),
                    Some(k) if w.inventory.is_some() => Entry::lookup(k).unwrap().address(),
                    Some(k) => w.storage.address(k),
                };
                address
                    .write(&mut f)
                    .expect("bound player or object address");
            }
        }
        if let Some(registry) = self.variant {
            let definition = w
                .pack
                .items
                .loot_definition(registry)
                .expect("bound variant");
            f.push(5);
            stock::utf(&mut f, format!("Base.{}", definition.name).as_bytes());
        } else {
            f.push(4);
        }
        f.extend(duration.to_be_bytes());
        f
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum Stamp {
    Catalog(usize, i64),
    Issued(Control, i64),
}
impl Stamp {
    fn current(&self, w: &WorldHost<'_>) -> Self {
        match *self {
            Self::Catalog(i, _) => {
                Self::Catalog(i, w.inventory.as_ref().unwrap().locations[i].revision)
            }
            Self::Issued(k, _) => Self::Issued(k, w.controls.revision(k)),
        }
    }
}
#[derive(Default, Clone, Copy)]
pub(super) struct Space {
    pub count: usize,
    pub weight: u64,
    pub bytes: usize,
}
pub(super) type Reservations = BTreeMap<u16, Space>;
#[derive(Clone, Copy, Default)]
struct Lightweight {
    last: Option<u16>,
    count: u8,
    committed_ms: u64,
}
impl Lightweight {
    fn pickup_discount(&mut self, registry: u16, eligible: bool, now: u64) -> bool {
        if !eligible || self.committed_ms != 0 && now.saturating_sub(self.committed_ms) >= 2000 {
            return false;
        }
        // The last type is written by updateItem, after the entire batch was timed.
        if self.last == Some(registry) && self.count < 19 {
            self.count += 1;
            true
        } else {
            self.count = 0;
            self.last = None;
            false
        }
    }
    fn quick_pickup(&mut self, registry: u16, eligible: bool, now: u64) -> bool {
        let recent = now.saturating_sub(self.committed_ms) < 2000;
        let quick = eligible && recent && self.last == Some(registry) && self.count < 19;
        if quick {
            self.count += 1;
        } else if !recent || self.last != Some(registry) || eligible {
            self.count = 0;
        }
        self.last = Some(registry);
        quick
    }
}
#[derive(Default)]
pub(super) struct Quote {
    pub stamps: Vec<Stamp>,
    pub explorations: BTreeSet<u16>,
    pub duration: u64,
    pub halves: u64,
    pub reserved: Reservations,
    pub floor_claims: BTreeMap<i32, Floor>,
    pub world_bags: BTreeMap<i32, Floor>,
    pub incoming: Personal,
    lightweight: Lightweight,
    quoted_ms: u64,
    stock_loot: bool,
    moved_types: Vec<u16>,
}
impl Quote {
    fn committed_streak(&self, ms: u64) -> Lightweight {
        let mut next = self.lightweight;
        for &registry in &self.moved_types {
            if next.last != Some(registry) {
                next.count = 0;
            }
            next.last = Some(registry);
        }
        if !self.stock_loot || !self.moved_types.is_empty() {
            next.committed_ms = ms;
        }
        next
    }

    pub(super) fn include(
        &mut self,
        leg: Leg,
        weight: u64,
        pickup_weight: u64,
        base_ms: u64,
        registry: u16,
        prior_fill: Option<(u64, u64)>,
    ) {
        let eligible = leg.world_pickup && pickup_weight <= 100;
        let quick = if self.stock_loot {
            // Player inventory drops take the dropOnFloor path before
            // updateItem reaches the ordinary transfer counter.
            if leg.dest_floor.is_none() || leg.from.is_some()
                || leg.source_bag.is_some() || leg.source_floor.is_some()
            {
                self.moved_types.push(registry);
            }
            self.lightweight.pickup_discount(registry, eligible, self.quoted_ms)
        } else {
            self.lightweight.quick_pickup(registry, eligible, self.quoted_ms)
        };
        if !quick {
            let ms = if self.stock_loot {
                leg.action_ms(base_ms, self.halves, prior_fill)
            } else if let Some((used, limit)) = prior_fill {
                self.halves * base_ms * 120 * used.max(limit * 2 / 5) / (100 * limit)
            } else {
                leg.duration(base_ms, self.halves)
            };
            self.duration = self.duration.max(ms);
        }
        if let Some(key) = leg.to {
            let s = self.reserved.entry(key).or_default();
            // A child adds mass and bytes but keeps the vehicle root slot.
            s.count += usize::from(leg.dest_bag.is_none());
            s.weight += weight;
        }
    }
}
struct Pending {
    request: Batch,
    quote: Quote,
    frames: usize,
    expires: u64,
    due: Option<u64>,
}
impl Pending {
    fn accepted(request: Batch, quote: Quote, now: u64) -> Self {
        Self {
            frames: request.publication_limit(),
            request,
            quote,
            expires: now.saturating_add(MAX_WAIT),
            due: None,
        }
    }

    // Only numeric server identities are included. Do not serialize a
    // client-provided extra string, account, network address or item image.
    fn schedule(&mut self, ms: u64) {
        // Transport acceptance, rather than receipt of client intent,
        // starts this interval. A repeated acknowledgement cannot extend it.
        if self.due.is_none() {
            let due = ms.saturating_add(self.quote.duration);
            self.due = Some(due);
            self.expires = due.saturating_add(MAX_WAIT);
        }
    }
    fn description(&self, online: i16) -> String {
        let start = self.due.map(|t| t.saturating_sub(self.quote.duration));
        let time = |t: Option<u64>| t.map_or_else(|| "null".to_owned(), |ms| ms.to_string());
        let entries = self
            .request
            .legs
            .iter()
            .map(|leg| leg.item.to_string())
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"ItemTransactionPacket":{{}},"Transaction":{{"id":{},"state":"Accept","player":{},"entries":[{}],"startTime":{},"endTime":{}}}}}"#,
            self.request.tx as i8,
            online,
            entries,
            time(start),
            time(self.due)
        )
    }
}
struct Receipt {
    request: Batch,
    result: Option<(Vec<Stamp>, u64)>,
}
#[derive(Default)]
pub(in crate::server) struct Transactions {
    actor: Option<(Admission, OwnerId, i16)>,
    pending: VecDeque<Pending>,
    recent: VecDeque<Receipt>,
    lightweight: Lightweight,
}
impl Transactions {
    pub(in crate::server) fn describe_pending(&self, online: i16) {
        println!("Pending inventory transfers: {}", self.pending.len());
        for p in &self.pending {
            println!("{}", p.description(online));
        }
    }
    // Reserve space across the generation. A burst of small pickups need
    // not occupy the same budget as many full multi-site transfers.
    fn permits(&self, request: &Batch, queued: usize) -> bool {
        let reserved: usize = self.pending.iter().map(|p| p.frames).sum();
        reserved + request.publication_limit() <= MAX_NOTIFICATIONS
            && queued + self.pending.len() + 2 <= MAX_NOTIFICATIONS
    }
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.iter().any(|w| w.due.is_some())
    }
    pub(in crate::server) fn transfer_effort(&self) -> impl Iterator<Item = survival::Exertion> + '_ {
        self.pending.iter().filter_map(|work| {
            Some(survival::Exertion::labor(work.due?, work.quote.duration, survival::met::LIGHT_WORK))
        })
    }
    pub(super) fn reserves_floor(&self, tile: Floor) -> bool {
        self.pending.iter().any(|pending| {
            pending
                .quote
                .floor_claims
                .values()
                .chain(pending.quote.world_bags.values())
                .any(|&reserved| reserved == tile)
        })
    }
    pub(super) fn reserves_equipment(&self, old: hands::Hands, next: hands::Hands) -> bool {
        self.pending.iter().any(|pending| {
            pending.request.legs.iter().any(|leg| {
                [Some(leg.item), leg.source_bag, leg.dest_bag]
                    .into_iter()
                    .flatten()
                    .any(|id| old.contains(&Some(id)) || next.contains(&Some(id)))
            })
        })
    }
    pub(super) fn touches_site(&self, key: u16) -> bool {
        self.pending.iter().any(|a| {
            a.request
                .legs
                .iter()
                .any(|leg| leg.from == Some(key) || leg.to == Some(key))
        })
    }
    pub(super) fn busy(&self) -> bool {
        !self.pending.is_empty()
    }
    pub(super) fn editing_bags(&self) -> bool {
        self.pending.iter().any(|a| a.request.edits_bags())
    }
    pub(in crate::server) fn queued(&mut self, f: &[u8], ms: u64) {
        if let [134, 0, 120, tx, ACCEPT, ..] = f
            && let Some(p) = self.pending.iter_mut().find(|a| a.request.tx == *tx)
        {
            p.schedule(ms);
        }
    }
    pub(super) fn incoming(&self) -> impl Iterator<Item = (&Issued, &(i32, Vec<u8>))> {
        self.pending.iter().flat_map(|a| a.quote.incoming.iter())
    }
    fn remember(&mut self, request: Batch, result: Option<(Vec<Stamp>, u64)>) {
        if self.recent.len() == 32 {
            self.recent.pop_front();
        }
        self.recent.push_back(Receipt { request, result });
    }
}
impl Peer {
    // The script can inspect timings but cannot insert a request, extend
    // its deadline, or write a lightweight pickup discount into a quote.
    pub(in crate::server) fn transaction_view(
        &self, lua: &mlua::Lua, app: &Application, online: i16,
    ) -> mlua::Result<Option<mlua::Table>> {
        let Some((id, admission)) = self.inventory_actor(app) else { return Ok(None) };
        let work = &self.transactions;
        if id.online()!=online || work.actor!=Some((admission,id.owner,online)) {
            return Ok(None);
        }
        let rows = lua.create_table_with_capacity(work.pending.len(),3)?;
        rows.raw_set("last",work.lightweight.last)?;
        rows.raw_set("count",work.lightweight.count)?;
        rows.raw_set("when",work.lightweight.committed_ms)?;
        for (i,p) in work.pending.iter().enumerate() {
            let row = lua.create_table_with_capacity(2,0)?;
            row.raw_set(1,p.request.tx as i8)?;
            row.raw_set(2,p.quote.duration as i32)?;
            rows.raw_set(i+1,row)?;
        }
        Ok(Some(rows))
    }
    pub(crate) fn inventory_actor(&self, app: &Application) -> Option<(Identity, Admission)> {
        let id = self.active()?;
        let Phase::Active { admission, .. } = self.phase else {
            return None;
        };
        app.owns_inventory(&admission, id.owner).then_some((id, admission))
    }
    fn bind_transfer_actor(&mut self, app: &Application) -> Option<Identity> {
        let (id, admission) = self.inventory_actor(app)?;
        let actor = (admission, id.owner, id.online());
        if self.transactions.actor != Some(actor) {
            self.cancel_transfer(false);
            self.transactions = Transactions {
                actor: Some(actor),
                ..Transactions::default()
            };
        }
        Some(id)
    }
    pub(in crate::server) fn cancel_transfer(&mut self, reply: bool) {
        while !self.transactions.pending.is_empty() {
            self.cancel_at(0, reply);
        }
    }
    fn cancel_at(&mut self, at: usize, reply: bool) {
        if let Some(p) = self.transactions.pending.remove(at) {
            let tx = p.request.tx;
            self.out
                .retain(|f| !f.starts_with(&[134, 0, 120, tx, ACCEPT]));
            self.transactions.remember(p.request, None);
            if reply {
                self.notify(reject(tx));
            }
        }
    }
}

enum Commit {
    Catalog(Vec<Transfer>, BTreeSet<u16>),
    Furniture(storage::Changes),
    Variant(storage::variants::Switch),
}
impl Inventory {
    // The original three-cabinet catalog persists separate item locations.
    // Derive the same final hand indices, equipped weight and save-size bound
    // that the reconnect projection will see, including a two-player swap.
    pub(super) fn catalog_projection(
        &self,
        body: &[u8],
        owner: OwnerId,
        next: &[Location],
        receiving: bool,
    ) -> Option<()> {
        let held = self.held(owner).map(|slot| {
            slot.filter(|id| next.iter().any(|l| l.owner == Some(owner) && l.id == *id))
        });
        let carried = self
            .catalog
            .items
            .iter()
            .zip(next)
            .filter_map(|(item, l)| (l.owner == Some(owner)).then_some(item));
        if receiving {
            let (limit, starter) = starter::carrying(body)?;
            let load = carried.clone().fold(starter, |total, item| {
                let factor = if held.contains(&Some(item.id)) { 3 } else { 10 };
                total + u64::from(item.weight) * factor
            });
            if load > limit {
                return None;
            }
        }
        starter::project_inventory(
            &mut body.to_vec(),
            carried.map(|item| (item.id, item.group.as_slice())),
            held,
        )
    }
}
impl Host<'_> {
    fn plan_transfer(
        &self,
        i: usize,
        r: &Batch,
        ms: u64,
        prior: Option<&Quote>,
    ) -> Option<(Quote, Commit)> {
        macro_rules! deny {
            ($reason:expr) => {{
                eprintln!(
                    "Plan denied: tx={} legs={} reason={}",
                    r.tx,
                    r.legs.len(),
                    $reason
                );
                return None;
            }};
        }
        let p = &self.live[i];
        let Some(id) = p.active() else { deny!("not_active") };
        let Phase::Active { admission, .. } = p.phase else {
            deny!("not_active_phase")
        };
        let seat = self.fleet.occupied(p.link);
        // Nested moves can change every ancestor's size, reduction and
        // serialized image. Keep their reservation exclusive to this player.
        if p.overflow {
            deny!("overflow")
        } else if p.out.len() >= MAX_NOTIFICATIONS {
            deny!("out_full")
        } else if r.publication_limit() > MAX_NOTIFICATIONS {
            deny!("publication_limit")
        } else if !self
            .survival
            .summary(id.owner)
            .is_some_and(|(_, hp)| hp > 0.)
        {
            deny!("dead")
        } else if self.trade.active_for(p.link) {
            deny!("trading")
        } else if seat.is_some() && self.world.inventory.is_some() {
            deny!("seated")
        } else if p.transactions.editing_bags() {
            deny!("editing_bags")
        } else if r.edits_bags() && !p.transactions.pending.is_empty() {
            deny!("bag_edit_pending")
        }
        let mut other = Reservations::new();
        let requested: BTreeSet<_> = r
            .legs
            .iter()
            .flat_map(|l| [Some(l.item), l.source_bag, l.dest_bag])
            .flatten()
            .collect();
        let mut squares = BTreeSet::new();
        for a in self.live.iter().flat_map(|peer| &peer.transactions.pending) {
            squares.extend(a.quote.floor_claims.values().copied());
            squares.extend(a.quote.world_bags.values().copied());
            if a.request
                .legs
                .iter()
                .flat_map(|l| [Some(l.item), l.source_bag, l.dest_bag])
                .flatten()
                .any(|id| requested.contains(&id))
            {
                deny!("pending_conflict")
            }
            for (&key, space) in &a.quote.reserved {
                let prior = other.entry(key).or_default();
                prior.count += space.count;
                prior.weight += space.weight;
                prior.bytes += space.bytes;
            }
        }
        let mut q = Quote {
            halves: match self.survival.transfer_halves(id.owner) {
                Some(v) => v,
                None => deny!("transfer_halves"),
            },
            lightweight: p.transactions.lightweight,
            quoted_ms: ms,
            stock_loot: self.world.pack.picker.is_some(),
            floor_claims: prior.map(|q| q.floor_claims.clone()).unwrap_or_default(),
            ..Quote::default()
        };
        // Catalog mode owns only the three audited DIRECTORY cabinets
        // (keys < 256). Any other endpoint — storage furniture, corpses,
        // vehicles, bags, floor — is planned by the storage path, which
        // also handles floors. Without this branch, every ordinary
        // container transfer failed in catalog mode.
        let catalog_only = self.world.inventory.is_some()
            && r.variant.is_none()
            && r.legs.iter().all(|leg| {
                leg.source_bag.is_none()
                    && leg.dest_bag.is_none()
                    && leg.source_floor.is_none()
                    && leg.dest_floor.is_none()
                    && leg.source_world.is_none()
                    && leg.dest_world.is_none()
                    && [leg.from, leg.to].into_iter().flatten().all(|key| key < 256)
            });
        let Some(inv) = (if catalog_only {
            self.world.inventory.as_ref()
        } else {
            None
        }) else {
            if let Some(registry) = r.variant {
                if seat.is_some() {
                    return None;
                }
                let change =
                    storage::variants::Switch::bind(&self.world, p, r.legs[0].item, registry)?;
                q.stamps
                    .extend(change.revisions.iter().map(|&(k, v)| Stamp::Issued(k, v)));
                return Some((q, Commit::Variant(change)));
            }
            let organizing = match self.survival.organizing(id.owner) {
                Some(v) => v,
                None => deny!("organizing"),
            };
            let changes = match storage::Changes::prepare(
                &self.world,
                p,
                r,
                &other,
                &squares,
                &self.fleet,
                organizing,
                &mut q,
            ) {
                Some(c) => c,
                None => deny!("changes_prepare"),
            };
            return Some((q, Commit::Furniture(changes)));
        };
        let mut next = inv.locations.clone();
        let mut actions = Vec::new();
        let mut touched = BTreeSet::new();
        for &leg in &r.legs {
            let index = inv
                .locations
                .binary_search_by_key(&leg.item, |l| l.id)
                .ok()?;
            let action = Transfer {
                index,
                from: leg.from,
                to: leg.to,
            };
            let old = next[index];
            next[index] = action.project(id.owner, old)?;
            q.stamps.push(Stamp::Catalog(index, old.revision));
            let item = &inv.catalog.items[index];
            q.include(
                leg,
                u64::from(item.weight),
                u64::from(item.weight),
                item.duration(),
                u16::from_be_bytes(item.group.get(8..10)?.try_into().ok()?),
                None,
            );
            touched.extend(leg.from);
            touched.extend(leg.to);
            actions.push(action);
        }
        for &key in &touched {
            let entry = Entry::lookup(key)?;
            let seen = p.downloads.seen_loot.get(&key)?;
            if !p.downloads.received_chunk(entry.chunk())
                || !self
                    .world
                    .app
                    .can_access(&admission, id.owner, entry.access)
                || !inv
                    .catalog
                    .contents(key, &inv.locations)
                    .iter()
                    .map(|item| item.id)
                    .eq(seen.iter().copied())
                || !inv.catalog.fits(
                    entry,
                    &next,
                    u32::try_from(other.get(&key).map_or(0, |s| s.weight)).ok()?,
                )
            {
                return None;
            }
        }
        // Reserve weight and serialization bytes only after checking world
        // capacity. A pending pickup must not free its source early, and a
        // pending deposit still counts against personal capacity.
        let mut receiving = r.legs.iter().any(|leg| leg.to.is_none());
        for leg in p.transactions.pending.iter().flat_map(|a| &a.request.legs) {
            if leg.to.is_none() {
                let at = next.binary_search_by_key(&leg.item, |l| l.id).ok()?;
                next[at].owner = Some(id.owner);
                receiving = true;
            }
        }
        let body = &self.world.records.get(&id.owner)?.profile.as_ref()?.body;
        inv.catalog_projection(body, id.owner, &next, receiving)?;
        Some((q, Commit::Catalog(actions, touched)))
    }
    fn quote_transfer(&mut self, i: usize, request: &Batch, ms: u64) -> io::Result<Option<Quote>> {
        let Some((quote, _)) = self.plan_transfer(i, request, ms, None) else {
            return Ok(None);
        };
        if quote.explorations.is_empty() {
            return Ok(Some(quote));
        }
        // The unordered first-open request can arrive after an ordered
        // transfer. Validate every leg before touching an unexplored site,
        // then reserve space only against the committed post-fill image.
        for key in quote.explorations {
            self.explore_site(i, key)?;
        }
        Ok(self
            .plan_transfer(i, request, ms, None)
            .map(|(quote, _)| quote)
            .filter(|quote| quote.explorations.is_empty()))
    }
    // Packet 33 is an immediate request for the actor's current hand slots.
    // It carries no item IDs, transfer transaction number or client inventory.
    pub(in crate::server) fn drop_held_items(
        &mut self,
        i: usize,
        input: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        if input.len() < 12 || input[..2] != [0, 0] {
            return Ok(false);
        }
        let flags = input[11];
        if flags & 4 != 0 {
            // The separate targeted action has a destination suffix. It cannot
            // be interpreted as an ordinary floor drop.
            return Ok(flags == 5 && input.len() == 21);
        }
        if input.len() != 12 || !(1..=3).contains(&flags) {
            return Ok(false);
        }
        let tile = (
            i32::from_be_bytes(input[2..6].try_into().map_err(|_| invalid())?),
            i32::from_be_bytes(input[6..10].try_into().map_err(|_| invalid())?),
            i32::from(input[10] as i8),
        );
        if self.world.inventory.is_some() { return Ok(true); }
        let Some(id) = self.live[i].bind_transfer_actor(&self.world.app) else {
            return Ok(false);
        };
        let p = &self.live[i];
        let Some((viewer, pos, _)) = self.world.viewer(p) else { return Ok(true) };
        if viewer.owner != id.owner || tile != pos.tile() || tile.2 < 0
            || self.fleet.occupied(p.link).is_some() || p.transactions.busy()
            || p.climb.is_some() || p.timed_work() || p.reading.in_progress() || !meals::delivered(p)
        {
            return Ok(true);
        }
        let hands = materials::held(&self.world.controls, id.owner);
        let mut request = Batch {
            tx: 0, variant: None, legs: Vec::with_capacity(2), floor_views: BTreeMap::new(),
        };
        for (slot, selected) in hands.into_iter().enumerate() {
            if flags & (1 << slot) == 0 { continue; }
            let Some(item) = selected else { continue };
            // A two-handed item is one root. Changes::prepare will clear both
            // references and write the floor placement in the same commit.
            if request.legs.iter().any(|leg| leg.item == item) { continue; }
            request.legs.push(Leg {
                item, from: None, to: None, source_bag: None, dest_bag: None,
                source_world: None, dest_world: None, source_floor: None,
                dest_floor: Some(tile), world_pickup: false,
            });
        }
        if request.legs.is_empty() || p.out.len() + request.publication_limit() > MAX_NOTIFICATIONS {
            return Ok(true);
        }
        let Some((quote, Commit::Furniture(changes))) = self.plan_transfer(i, &request, ms, None) else {
            return Ok(true);
        };
        // Do not spill a forced drop to a neighboring tile when the requested
        // floor is full, reserved or stale. An ordinary transfer may choose one.
        if !quote.explorations.is_empty()
            || request.legs.iter().any(|leg| quote.floor_claims.get(&leg.item) != Some(&tile))
        {
            return Ok(true);
        }
        if !changes.commit(self, i)? {
            let correction = self.world.material_equipment(id);
            self.live[i].notify(correction);
        }
        Ok(true)
    }
    pub(in crate::server) fn transaction(
        &mut self,
        i: usize,
        b: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(&tx) = b.first() else {
            return Ok(false);
        };
        let Some(id) = self.live[i].bind_transfer_actor(&self.world.app) else {
            eprintln!("Transfer denied: tx={tx} reason=bind_actor");
            return Ok(false);
        };
        // Reject/cancel has only tx and state; it is not a truncated Request.
        // Resolve it before attempting the request's ConnectionPlayer field.
        if b == [tx, REJECTED] {
            if let Some(at) = self.live[i].transactions.pending.iter()
                .position(|pending| pending.request.tx == tx) {
                self.live[i].cancel_at(at, false);
            }
            return Ok(true);
        }
        let parsed = Batch::parse(&self.world, &self.live[i], b);
        if parsed.is_none() {
            eprintln!(
                "Transfer denied: tx={tx} reason=parse len={} head={:02x?}",
                b.len(),
                &b[..b.len().min(16)]
            );
        }
        let p = &mut self.live[i];
        if let Some(at) = p
            .transactions
            .pending
            .iter()
            .position(|a| a.request.tx == tx)
        {
            if parsed.as_ref() != Some(&p.transactions.pending[at].request) {
                p.cancel_at(at, b != [tx, REJECTED]);
            }
            return Ok(true);
        }
        let Some(request) = parsed else {
            p.notify(reject(tx));
            return Ok(true);
        };
        if let Some(old) = p
            .transactions
            .recent
            .iter()
            .find(|old| old.request.tx == tx)
        {
            let reply = if old.request == request
                && let Some((stamps, duration)) = &old.result
                && stamps.iter().all(|s| s.current(&self.world) == *s)
                && (self.world.inventory.is_some()
                    || request.variant.is_some()
                    || request.legs.iter().all(|l| {
                        l.to.is_some()
                            || l.dest_bag.is_some()
                            || l.dest_floor.is_some()
                            || p.known_keys.contains(&l.item)
                    })) {
                request.reply(&self.world, DONE, id.online(), *duration)
            } else {
                reject(tx)
            };
            p.notify(reply);
            return Ok(true);
        }
        if p.transactions.permits(&request, p.out.len())
            && let Some(quote) = self.quote_transfer(i, &request, ms)?
            // First exploration can have appended notifications.
            && self.live[i].transactions.permits(&request, self.live[i].out.len())
        {
            let p = &mut self.live[i];
            p.notify(request.reply(&self.world, ACCEPT, id.online(), quote.duration));
            p.transactions
                .pending
                .push_back(Pending::accepted(request, quote, ms));
        } else {
            eprintln!(
                "Transfer denied: tx={tx} legs={} (quote/permits failed)",
                request.legs.len()
            );
            self.live[i].transactions.remember(request, None);
            self.live[i].notify(reject(tx));
        }
        Ok(true)
    }
    pub(in crate::server) fn advance_transfers(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let p = &mut self.live[i];
            if p.transactions.pending.is_empty() {
                continue;
            }
            let Some(id) = p
                .bind_transfer_actor(&self.world.app)
                .filter(|_| !p.overflow)
            else {
                p.cancel_transfer(false);
                continue;
            };
            while let Some(at) = p.transactions.pending.iter().position(|a| ms >= a.expires) {
                p.cancel_at(at, true);
            }
            // One durable commit per peer per tick. A long move must not
            // block a shorter disjoint request that is already due.
            let Some(at) = p.transactions.pending.iter().position(|a| {
                a.due.is_some_and(|due| ms >= due) && p.out.len() + a.frames <= MAX_NOTIFICATIONS
            }) else {
                continue;
            };
            let a = p.transactions.pending.remove(at).unwrap();
            let plan = self
                .plan_transfer(i, &a.request, a.quote.quoted_ms, Some(&a.quote))
                .filter(|(q, _)| {
                    q.explorations.is_empty()
                        && q.stamps == a.quote.stamps
                        && q.floor_claims == a.quote.floor_claims
                        && q.world_bags == a.quote.world_bags
                        && q.duration == a.quote.duration
                });
            let streak = plan.as_ref().map(|(q, _)| q.committed_streak(ms));
            let success = match plan {
                None => false,
                Some((_, Commit::Variant(change))) => change.commit(self, i)?,
                Some((_, Commit::Furniture(changes))) => changes.commit(self, i)?,
                Some((_, Commit::Catalog(actions, keys))) => {
                    self.commit_catalog(i, &actions, keys)?
                }
            };
            let p = &mut self.live[i];
            if success {
                p.transactions.lightweight = streak.expect("committed quote");
                let stamps = a
                    .quote
                    .stamps
                    .iter()
                    .map(|s| s.current(&self.world))
                    .collect();
                p.notify(
                    a.request
                        .reply(&self.world, DONE, id.online(), a.quote.duration),
                );
                p.transactions
                    .remember(a.request, Some((stamps, a.quote.duration)));
            } else {
                p.notify(reject(a.request.tx));
                p.transactions.remember(a.request, None);
            }
        }
        Ok(())
    }
    fn commit_catalog(
        &mut self,
        i: usize,
        actions: &[Transfer],
        keys: BTreeSet<u16>,
    ) -> io::Result<bool> {
        let Phase::Active { admission, .. } = self.live[i].phase else {
            return Ok(false);
        };
        let id = self.live[i].active().unwrap();
        let inv = self.world.inventory.as_mut().ok_or_else(invalid)?;
        let access = Entry::lookup(*keys.first().ok_or_else(invalid)?)
            .ok_or_else(invalid)?
            .access;
        let Some(next) = self
            .world
            .app
            .transfer_items(&admission, id.owner, access, &inv.locations, actions)
            .map_err(|e| io::Error::other(format!("inventory commit: {e:?}")))?
        else {
            return Ok(false);
        };
        let mut cleared = None;
        for (a, l) in actions.iter().zip(next) {
            inv.locations[a.index] = l;
            if let Some(frame) = inv.clear_transferred(id, l.id) {
                cleared = Some(frame);
            }
        }
        inv.catalog.looted.extend(&keys);
        let chunks: BTreeSet<_> = keys
            .into_iter()
            .map(|key| Entry::lookup(key).unwrap().chunk())
            .collect();
        for coord in chunks {
            inv.catalog
                .publish(&mut self.world.map, coord, &inv.locations);
        }
        for (j, peer) in self.live.iter_mut().enumerate() {
            if peer.active().is_none() {
                continue;
            }
            if let Some(frame) = &cleared {
                peer.notify(frame.clone());
            }
            if j == i {
                for a in actions.iter().filter(|a| a.from.is_none()) {
                    peer.notify(remove(&player(id.online()), inv.locations[a.index].id));
                }
            }
            inv.reconcile(peer);
        }
        for a in actions.iter().filter(|a| a.to.is_none()) {
            self.live[i].notify(add(&player(id.online()), &inv.catalog.items[a.index]));
        }
        Ok(true)
    }
}
