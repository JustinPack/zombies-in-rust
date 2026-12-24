//! Personal clothing leases. Ordinary wear and removal keep v251 item
//! indices stable. Script-defined bag changes replace a physical ID.
use super::*;
use std::collections::BTreeMap;

// Control ordinals are persistent. Human draw order is separate.
pub(super) const EYES: usize = 4;
pub(super) const LEFT_WRIST: usize = 5;
pub(super) const RIGHT_WRIST: usize = 6;
// These indices are persisted in C56. New locations append in slot order.
pub(super) const BELLY_BUTTON: usize = 7;
pub(super) const EARS: usize = 8;
pub(super) const EAR_TOP: usize = 9;
pub(super) const NOSE: usize = 10;
pub(super) const NECKLACE: usize = 11;
pub(super) const NECKLACE_LONG: usize = 12;
pub(super) const RIGHT_MIDDLE: usize = 13;
pub(super) const LEFT_MIDDLE: usize = 14;
pub(super) const LEFT_RING: usize = 15;
pub(super) const RIGHT_RING: usize = 16;
pub(super) const NECK: usize = 17;
pub(super) const LEFT_EYE: usize = 18;
pub(super) const RIGHT_EYE: usize = 19;
pub(super) const BAG_LOCATIONS: [&str; 20] = [
    "base:fannypackfront",
    "base:fannypackback",
    "base:satchel",
    "base:back",
    "base:eyes",
    "base:leftwrist",
    "base:rightwrist",
    "base:bellybutton",
    "base:ears",
    "base:eartop",
    "base:nose",
    "base:necklace",
    "base:necklace_long",
    "base:right_middlefinger",
    "base:left_middlefinger",
    "base:left_ringfinger",
    "base:right_ringfinger",
    "base:neck",
    "base:lefteye",
    "base:righteye",
];
pub(super) type Bags = [Option<i32>; BAG_LOCATIONS.len()];
    // BodyLocations.lua makes the two eye patches mutually exclusive.
    // Glasses remain an independent layer over either patch.
    pub(super) fn exclusive(slot: usize) -> Option<usize> {
        match slot {
            LEFT_EYE => Some(RIGHT_EYE),
            RIGHT_EYE => Some(LEFT_EYE),
            _ => None,
        }
    }
    pub(super) fn displace_exclusive(
        worn: &mut Bags, slot: usize, owner: i32, edits: &mut Vec<(Control, i64)>,
    ) -> Option<i32> {
        let other = exclusive(slot)?;
        let item = worn[other].take()?;
        edits.push((Control(56, owner, other as i32), 0));
        Some(item)
    }
// BodyLocations.lua interleaves the starter garments and these slots.
// WornItems.setItem orders entries by group index regardless of equip time.
pub(super) fn ordered(slots: Bags) -> impl Iterator<Item = (usize, i32)> {
    const ORDER: [usize; BAG_LOCATIONS.len()] = [
        BELLY_BUTTON, EARS, EAR_TOP, NOSE, LEFT_WRIST, RIGHT_WRIST,
        NECK, NECKLACE, NECKLACE_LONG, RIGHT_MIDDLE, LEFT_MIDDLE, LEFT_RING, RIGHT_RING,
        0, 1, 2, 3, LEFT_EYE, RIGHT_EYE, EYES,
    ];
    ORDER.into_iter().filter_map(move |index| slots[index].map(|id| (index, id)))
}
pub(super) fn bags(c: &Controls, owner: OwnerId) -> Bags {
    std::array::from_fn(|n| {
        c.get(Control(56, owner.0 as i32, n as i32))
            .filter(|&id| id != 0)
            .and_then(|id| i32::try_from(id).ok())
    })
}

// Packet 17 reports the sender's view. Compare by physical ID and
// location so an otherwise identical order cannot cause a resend loop.
#[derive(PartialEq, Eq)]
struct WornDescription<'a> {
    kind: &'a str,
    location: &'a str,
    texture: [i32; 2],
    tint: [u32; 4],
    patches: [Option<[u8; 3]>; 18],
}

fn reported_patches(bytes: &mut &[u8]) -> Option<[Option<[u8; 3]>; 18]> {
    let (&count, rest) = bytes.split_first()?;
    let mut slots = [None; 18];
    if usize::from(count) > slots.len() {
        return None;
    }
    let (rows, rest) = rest.split_at_checked(4 * usize::from(count))?;
    for &[part, level, fabric, hole] in rows.as_chunks::<4>().0 {
        if level > 10 || !(1..=3).contains(&fabric) || hole > 1
            || slots.get_mut(usize::from(part))?.replace([level, fabric, hole]).is_some()
        {
            return None;
        }
    }
    *bytes = rest;
    Some(slots)
}

fn clothing_report(mut bytes: &[u8]) -> Option<BTreeMap<i32, WornDescription<'_>>> {
    let (&count, tail) = bytes.split_first()?;
    if count > i8::MAX as u8 { return None; }
    bytes = tail;
    let mut entries = BTreeMap::new();
    for _ in 0..count {
        let id = stock::int(&mut bytes)? as i32;
        let kind = std::str::from_utf8(stock::text(&mut bytes, 256)?).ok()?;
        let location = std::str::from_utf8(stock::text(&mut bytes, 128)?).ok()?;
        if kind.is_empty() || location.is_empty() || entries.contains_key(&id) {
            return None;
        }
        let texture = [stock::int(&mut bytes)? as i32, stock::int(&mut bytes)? as i32];
        let mut tint = [0; 4];
        for channel in &mut tint {
            *channel = stock::int(&mut bytes)?;
            if !(0.0..=1.0).contains(&f32::from_bits(*channel)) { return None; }
        }
        let patches = reported_patches(&mut bytes)?;
        entries.insert(id, WornDescription { kind, location, texture, tint, patches });
    }
    bytes.is_empty().then_some(entries)
}

pub(super) fn bag_description(slot: usize, name: &str, data: &[u8]) -> Option<Vec<u8>> {
    let mut row = data.get(3..7)?.to_vec();
    let full = format!("Base.{name}");
    stock::utf(&mut row, full.as_bytes());
    stock::utf(&mut row, BAG_LOCATIONS.get(slot)?.as_bytes());
    let mut tint = [255; 3];
    let (mut base, mut choice) = (-1i32, -1i32);
    if data.get(7)? & 8 != 0 {
        let visual = definitions::Visual::read(data)?;
        if visual.full != full {
            return None;
        }
        tint = visual.tint.unwrap_or(tint);
        base = i32::from(visual.base);
        choice = i32::from(visual.choice);
    }
    row.extend(choice.to_be_bytes());
    row.extend(base.to_be_bytes());
    for channel in tint {
        row.extend((f32::from(channel) / 255.).to_be_bytes());
    }
    row.extend(1f32.to_be_bytes());
    row.push(0); // InventoryContainer or pristine cosmetic with no patches
    Some(row)
}

#[derive(PartialEq, Eq)]
struct Outfit {
    admission: Admission,
    wring_at: Option<u64>,
    previous: u8,
    next: u8,
    slots: Bags,
    revisions: Vec<(Control, i64)>,
    edits: Vec<(Control, i64)>,
}
impl WorldHost<'_> {
    pub(super) fn clothing_frame(
        &self,
        who: Identity,
        body: &[u8],
        slots: Bags,
    ) -> Option<Vec<u8>> {
        self.clothing_with_variant(who, body, slots, None)
    }
    pub(super) fn clothing_with_variant(
        &self,
        who: Identity,
        body: &[u8],
        slots: Bags,
        variant: Option<(i32, &str, &[u8])>,
    ) -> Option<Vec<u8>> {
        let mut early = Vec::new();
        let mut wrists = Vec::new();
        let mut remaining = Vec::new();
        for (slot, item) in ordered(slots) {
            let row = if let Some((id, name, data)) = variant
                && id == item
            {
                bag_description(slot, name, data)?
            } else {
                let (actual, _, name, data) = self.storage
                    .wearable_bag(&self.pack.items, &self.controls, who.owner, item)?;
                if actual != slot {
                    return None;
                }
                bag_description(slot, name, data)?
            };
            match starter::wear_layer(BAG_LOCATIONS[slot]) {
                0 => early.push(row),
                1 => wrists.push(row),
                _ => remaining.push(row),
            }
        }
        let mut frame = if early.is_empty() && wrists.is_empty() {
            starter::clothing(body, who.online())?
        } else {
            starter::clothing_with_wrists(body, who.online(), &early, &wrists)?
        };
        for row in remaining {
            frame.extend(row);
            frame[5] += 1;
        }
        Some(frame)
    }

    fn bind_outfit(&self, peer: &Peer, r: Request) -> Option<Outfit> {
        let (who, admission) = peer.inventory_actor(&self.app)?;
        let body = &self.records.get(&who.owner)?.profile.as_ref()?.body;
        let previous = starter::dressed(body)?;
        let mut outfit = Outfit {
            admission,
            wring_at: None,
            previous,
            next: previous,
            slots: bags(&self.controls, who.owner),
            revisions: Vec::new(),
            edits: Vec::new(),
        };
        if let Some(registry) = r.variant {
            let change = storage::variants::Switch::bind(self, peer, r.item, registry)?;
            outfit.revisions = change.revisions;
            return Some(outfit);
        }
        let owner = who.owner.0 as i32;
        let mut bind = |key: Control| outfit.revisions.push((key, self.controls.revision(key)));
        for slot in 0..BAG_LOCATIONS.len() as i32 {
            bind(Control(56, owner, slot));
        }
        if r.wring {
            let (x, y, _) = self.viewer(peer)?.1.tile();
            if self.inventory.is_some()
                || peer.transactions.busy()
                || peer.climb.is_some()
                || !peer.downloads.received_chunk((x.div_euclid(8), y.div_euclid(8)))
                || materials::held(&self.controls, who.owner).contains(&Some(r.item))
            {
                return None;
            }
            starter::Garments::wring_time(body, r.item)?;
            bind(Control(24, owner, 0));
            bind(Control(24, owner, 1));
            outfit.wring_at = Some(peer.moves);
            return Some(outfit);
        }
        if let Some(index) = starter::worn_ids(body)?
            .iter()
            .position(|&(uid, _)| uid == r.item)
        {
            let bit = 1u8 << index;
            outfit.next = if r.wear {
                previous | bit
            } else {
                previous & !bit
            };
            return (previous != outfit.next).then_some(outfit);
        }
        if self.inventory.is_some()
            || peer.transactions.busy()
            || !peer.known_keys.contains(&r.item)
            || peer
                .out
                .iter()
                .any(|f| matches!(f.as_slice(), [134, 0, 125 | 126 | 149, ..]))
        {
            return None;
        }
        let (slot, location, name, data) =
            self.storage
                .wearable_bag(&self.pack.items, &self.controls, who.owner, r.item)?;
        bag_description(slot, name, data)?;
        let old = outfit.slots[slot];
        if (old == Some(r.item)) == r.wear {
            return None;
        }
        bind(location);
        let removed = if r.wear {
            displace_exclusive(&mut outfit.slots, slot, owner, &mut outfit.edits)
        } else {
            None
        };
        for id in [Some(r.item), old, removed].into_iter().flatten() {
            bind(Control(26, id, 0));
            bind(Control(27, id, 0));
        }
        let mut hands = materials::held(&self.controls, who.owner);
        for (index, hand) in hands.iter_mut().enumerate() {
            let key = Control(24, owner, index as i32);
            bind(key);
            if *hand == Some(r.item) {
                *hand = None;
                outfit.edits.push((key, 0));
            }
        }
        outfit.slots[slot] = r.wear.then_some(r.item);
        outfit.edits.push((
            Control(56, owner, slot as i32),
            i64::from(outfit.slots[slot].unwrap_or_default()),
        ));
        let mut image = issued(self, who.owner);
        image.worn = outfit.slots;
        can_receive(body, &image, hands, true)?;
        Some(outfit)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    tx: u8,
    item: i32,
    wear: bool,
    wring: bool,
    variant: Option<u16>,
}
struct Pending {
    request: Request,
    outfit: Outfit,
    duration: u64,
    due: Option<u64>,
    expires: u64,
}
#[derive(Default)]
pub(in crate::server) struct Wardrobe {
    pending: Option<Pending>,
    history: VecDeque<(Request, bool)>,
    correction: u64,
}
impl Wardrobe {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.request.tx as i8,action.duration))
    }
}
const DURATION: u64 = 1000;
impl Wardrobe {
    pub(in crate::server) fn wring_effort(&self) -> Option<survival::Exertion> {
        let work = self.pending.as_ref()?;
        if !work.request.wring {
            return None;
        }
        Some(survival::Exertion::labor(work.due?, work.duration, survival::met::HEAVY_DOMESTIC))
    }
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.as_ref().is_some_and(|w| w.due.is_some())
    }
    pub(in crate::server) fn queued(&mut self, frame: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.due.is_none()
            && ms < work.expires
            && frame.starts_with(&[134, 0, 122, work.request.tx, 2])
        {
            let due = ms.saturating_add(work.duration);
            work.due = Some(due);
            work.expires = due.saturating_add(MAX_WAIT);
        }
    }
    fn remember(&mut self, r: Request, ok: bool) {
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history.push_back((r, ok));
    }
}
fn response(tx: u8, online: i16, state: u8) -> Vec<u8> {
    response_with_duration(tx, online, state, DURATION)
}
fn response_with_duration(tx: u8, online: i16, state: u8, duration: u64) -> Vec<u8> {
    let mut out = crate::server::network_frame::PacketKind::NetTimedAction.start_packet();
    out.extend([tx, state]);
    out.extend(online.to_be_bytes());
    if state == 2 {
        out.extend(duration.to_be_bytes());
    }
    out
}
fn key<'a>(b: &mut &'a [u8], name: &[u8]) -> Option<()> {
    *b = b.strip_prefix(&[1])?;
    (stock::text(b, 32)? == name).then_some(())
}
fn variant_args(mut b: &[u8], online: i16, defs: &Definitions) -> Option<(i32, u16)> {
    stock::text(&mut b, 128)?;
    if stock::int(&mut b)? != 3 {
        return None;
    }
    let (mut character, mut item, mut variant) = (false, None, None);
    for _ in 0..3 {
        b = b.strip_prefix(&[1])?;
        match stock::text(&mut b, 32)? {
            b"character" if !character => {
                let [hi,lo] = online.to_be_bytes();
                b = b.strip_prefix(&[8,hi,lo,0])?;
                character = true;
            }
            b"item" if item.is_none() => {
                b = b.strip_prefix(&[6,7,0,0])?;
                item = Some(i32::try_from(stock::int(&mut b)?).ok()?);
            }
            b"extra" if variant.is_none() => {
                b = b.strip_prefix(&[1])?;
                variant = Some(storage::variants::registry(defs, stock::text(&mut b,128)?)?);
            }
            _ => return None,
        }
    }
    (character && b.is_empty()).then_some((item?,variant?))
}
pub(super) fn args(mut b: &[u8], online: i16, wear: bool) -> Option<i32> {
    stock::text(&mut b, 128)?;
    if stock::int(&mut b)? != if wear { 2 } else { 4 } {
        return None;
    }
    key(&mut b, b"character")?;
    let [hi, lo] = online.to_be_bytes();
    b = b.strip_prefix(&[8, hi, lo, 0])?;
    key(&mut b, b"item")?;
    b = b.strip_prefix(&[6, 7, 0, 0])?;
    let item = stock::int(&mut b)? as i32;
    if !wear {
        key(&mut b, b"maxTimeInit")?;
        // The caller's animation time never controls the server deadline.
        match b.split_first()? {
            (2, tail) => {
                let (n, t) = tail.split_at_checked(8)?;
                let n = f64::from_be_bytes(n.try_into().ok()?);
                if !(0.0..=1000.).contains(&n) {
                    return None;
                }
                b = t;
            }
            (0, tail) => {
                b = tail;
                if stock::int(&mut b)? > 1000 {
                    return None;
                }
            }
            (27, tail) => b = tail,
            _ => return None,
        }
        key(&mut b, b"reason")?;
        match b.split_first()? {
            (27, tail) => b = tail,
            (1, tail) => {
                b = tail;
                stock::text(&mut b, 128)?;
            }
            _ => return None,
        }
    }
    b.is_empty().then_some(item)
}
impl Peer {
    pub(in crate::server) fn cancel_clothing(&mut self) {
        if let Some(work) = self.wardrobe.pending.take() {
            self.out.retain(|frame| {
                !frame.starts_with(&[134, 0, 122, work.request.tx, 2])
            });
            self.wardrobe.remember(work.request, false);
            if let Some(id) = self.active() {
                self.notify(response(work.request.tx, id.online(), 0));
            }
        }
    }
}
impl Host<'_> {
    pub(in crate::server) fn clothing_request(
        &mut self,
        i: usize,
        frame: &[u8],
        ms: u64,
    ) -> Option<bool> {
        let peer = &mut self.live[i];
        let id = peer.active()?;
        let online = id.online();
        let body = &self.world.records[&id.owner].profile.as_ref()?.body;
        match frame {
            [134, 0, 17, payload @ ..] => {
                let mut rows = payload;
                if crate::server::network_frame::ConnectionPlayer::parse(peer, &mut rows).is_none() {
                    return Some(false);
                }
                if peer.inventory_actor(&self.world.app).is_none() { return Some(false); }
                if ms < peer.wardrobe.correction || peer.overflow || peer.out.len() >= MAX_NOTIFICATIONS {
                    return Some(true);
                }
                let Some(reported) = clothing_report(rows) else { return Some(false) };
                let slots = bags(&self.world.controls, id.owner);
                let packet = self.world.clothing_frame(id, body, slots)?;
                // Timed actions own all wear, variant and patch changes. Never
                // construct a garment from a remote appearance description.
                if clothing_report(packet.get(5..)?)? != reported {
                    peer.wardrobe.correction = ms.saturating_add(500);
                    peer.notify(packet);
                }
                return Some(true);
            }
            [134, 0, 17, ..] => return Some(false),
            [134, 0, 121 | 122, tx, 0, 0, 0]
                if peer
                    .wardrobe
                    .pending
                    .as_ref()
                    .is_some_and(|w| w.request.tx == *tx) =>
            {
                peer.cancel_clothing();
                return Some(true);
            }
            _ => (),
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = frame else {
            return None;
        };
        let mut b = tail;
        let tx = *tx;
        let req = match stock::text(&mut b, 64)? {
            name @ (b"ISWearClothing" | b"ISUnequipAction" | b"ISWringClothing") => {
                let wear = name == b"ISWearClothing";
                let wring = name == b"ISWringClothing";
                args(b, online, wear || wring).map(|item| Request {tx,item,wear,wring,variant:None})
            }
            b"ISClothingExtraAction" => variant_args(b, online, &self.world.pack.items)
                .map(|(item,registry)| Request {tx,item,wear:true,wring:false,variant:Some(registry)}),
            _ => return None,
        };
        let Some(req) = req else {
            peer.notify(response(tx, online, 0));
            return Some(true);
        };
        if let Some((old, ok)) = peer.wardrobe.history.iter().find(|(r, _)| r.tx == tx) {
            peer.notify(response(tx, online, if *old == req && *ok { 3 } else { 0 }));
            return Some(true);
        }
        if let Some(p) = &peer.wardrobe.pending
            && p.request.tx == tx
        {
            if p.request != req {
                peer.cancel_clothing();
            }
            return Some(true);
        }
        let Some(outfit) = self.world.bind_outfit(peer, req).filter(|_| {
            tx != 0
                && !self.trade.active_for(peer.link)
                && !self.survival.sleeping(id.owner)
                && !peer.overflow
                && self.fleet.occupied(peer.link).is_none()
                && peer.out.len() < 64
                && self
                    .survival
                    .summary(id.owner)
                    .is_some_and(|(_, hp)| hp > 0.)
        }) else {
            peer.wardrobe.remember(req, false);
            peer.notify(response(tx, online, 0));
            return Some(true);
        };
        let duration = if req.variant.is_some() && outfit.slots.contains(&Some(req.item)) {
            20
        } else {
            let base = if req.wring {
                starter::Garments::wring_time(body, req.item)?
            } else {
                DURATION
            };
            let Some(duration) = self.survival.treatment_time(id, body, base) else {
                peer.wardrobe.remember(req, false);
                peer.notify(response(tx, online, 0));
                return Some(true);
            };
            duration
        };
        peer.cancel_clothing();
        peer.cancel_transfer(true);
        peer.cancel_action(true);
        peer.wardrobe.pending = Some(Pending {
            request: req,
            outfit,
            duration,
            due: None,
            expires: ms.saturating_add(MAX_WAIT),
        });
        peer.notify(response_with_duration(tx, online, 2, duration));
        Some(true)
    }
    pub(in crate::server) fn advance_clothing(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let peer = &mut self.live[i];
            let Some(work) = &peer.wardrobe.pending else {
                continue;
            };
            let Some(id) = peer.active() else {
                peer.wardrobe.pending = None;
                continue;
            };
            if ms >= work.expires
                || self.trade.active_for(peer.link)
                || self.survival.sleeping(id.owner)
                || self.fleet.occupied(peer.link).is_some()
            {
                peer.cancel_clothing();
                continue;
            }
            if work.due.is_none_or(|due| ms < due) || peer.out.len() >= MAX_NOTIFICATIONS - 3 {
                continue;
            }
            if work.request.variant.is_some() && peer.out.len() > MAX_NOTIFICATIONS - 5 {
                continue;
            }
            if peer.overflow
                || self
                    .survival
                    .summary(id.owner)
                    .is_none_or(|(_, hp)| hp <= 0.)
                || self.world.bind_outfit(peer, work.request).as_ref() != Some(&work.outfit)
            {
                peer.cancel_clothing();
                continue;
            }
            if let Some(registry) = work.request.variant {
                let req = work.request;
                let Some(change) = storage::variants::Switch::bind(&self.world, peer, req.item, registry) else {
                    peer.cancel_clothing();
                    continue;
                };
                peer.wardrobe.pending = None;
                let ok = change.commit(self,i)?;
                let peer = &mut self.live[i];
                peer.wardrobe.remember(req,ok);
                peer.notify(response(req.tx,id.online(),if ok { 3 } else { 0 }));
                continue;
            }
            let w = &mut self.world;
            let body = &w.records[&id.owner]
                .profile
                .as_ref()
                .ok_or_else(invalid)?
                .body;
            if work.request.wring {
                let req = work.request;
                let Some((next, packet)) = starter::Garments::wring(body, req.item, id.online())
                    .filter(|(next, _)| w.profile_fits(id.owner, next))
                else {
                    peer.cancel_clothing();
                    continue;
                };
                if &next != body {
                    let layout = self.survival.relayout(id.owner, &next)?;
                    w.app.store().update_characters([
                        (id.owner, body.as_slice(), next.as_slice()),
                    ]).map_err(io::Error::other)?;
                    w.records.get_mut(&id.owner).ok_or_else(invalid)?
                        .profile.as_mut().ok_or_else(invalid)?.body = next;
                    layout();
                }
                peer.wardrobe.pending = None;
                peer.wardrobe.remember(req, true);
                peer.notify(packet);
                peer.notify(response(req.tx, id.online(), 3));
                continue;
            }
            let mut next = body.clone();
            let outfit = &work.outfit;
            let hands_changed = outfit.edits.iter().any(|(k, _)| k.0 == 24);
            if outfit.previous != outfit.next {
                starter::dress(&mut next, outfit.next).ok_or_else(invalid)?;
                if !w.profile_fits(id.owner, &next) {
                    peer.cancel_clothing();
                    continue;
                }
            }
            let packet = w
                .clothing_frame(id, &next, outfit.slots)
                .ok_or_else(invalid)?;
            if outfit.previous != outfit.next {
                let layout = self.survival.relayout(id.owner, &next)?;
                w.app
                    .store()
                    .update_characters([(id.owner, body.as_slice(), next.as_slice())])
                    .map_err(io::Error::other)?;
                w.records
                    .get_mut(&id.owner)
                    .ok_or_else(invalid)?
                    .profile
                    .as_mut()
                    .ok_or_else(invalid)?
                    .body = next;
                layout();
            } else if !w.controls.try_set_many(w.app.store(), &outfit.edits)? {
                peer.cancel_clothing();
                continue;
            }
            let req = peer.wardrobe.pending.take().unwrap().request;
            peer.wardrobe.remember(req, true);
            let hands = hands_changed.then(|| w.material_equipment(id));
            if let Some(frame) = &hands {
                peer.notify(frame.clone());
            }
            peer.notify(packet.clone());
            peer.notify(response(req.tx, id.online(), 3));
            if let Some(frame) = &hands {
                self.broadcast(i, frame);
            }
            self.broadcast(i, &packet);
            self.script_player_event(id, "OnClothingUpdated");
        }
        Ok(())
    }
}
