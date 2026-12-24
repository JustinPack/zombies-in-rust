//! Stock PlayerRequestPacket / TradingManager. A pair is bound to transport
//! generations and admissions, never just the two recyclable online IDs.
use super::*;

// PacketType ordinals 261..266, high byte 1.
const REQUEST: u8 = 5;
const ACCEPT_TRADE: u8 = 6;
const REJECT: u8 = 7;
const OFFER: u8 = 8;
const WITHDRAW: u8 = 9;
const STATE: u8 = 10;
const CLOSE: u8 = 0;
const SEAL: u8 = 1;
const UNSEAL: u8 = 2;
const FINAL: u8 = 3;
const LIMIT: usize = 20; // ISTradingUI.MaxItems

#[derive(Clone, Copy, PartialEq, Eq)]
enum TradeUpdate {
    Request,
    Accept,
    Reject,
    Add(i32),
    Withdraw(i32),
    State(u8),
}

fn trade_update(kind: u8, body: &[u8]) -> Option<(i16, TradeUpdate)> {
    // Local slot zero identifies the requesting connection. The
    // destination short is an online ID, never a persistent owner.
    let [0, 0, hi, lo, tail @ ..] = body else { return None };
    let change = match (kind, tail) {
        (REQUEST, []) => TradeUpdate::Request,
        (ACCEPT_TRADE, []) => TradeUpdate::Accept,
        (REJECT, []) => TradeUpdate::Reject,
        (OFFER, bytes) => TradeUpdate::Add(i32::from_be_bytes(bytes.try_into().ok()?)),
        (WITHDRAW, bytes) => TradeUpdate::Withdraw(i32::from_be_bytes(bytes.try_into().ok()?)),
        (STATE, [state @ (CLOSE | SEAL | UNSEAL | FINAL)]) => TradeUpdate::State(*state),
        _ => return None,
    };
    Some((i16::from_be_bytes([*hi, *lo]), change))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Issued(Issued),
    Carried(usize, Location),
}
#[derive(PartialEq, Eq)]
struct Offer {
    id: i32,
    source: Source,
    group: Vec<u8>,
    revisions: Vec<(Control, i64)>,
}
/// A connection can reserve only one counterparty. The serialized host
/// selects the requesting generation for the duration of packet dispatch;
/// admission guards must not consider unrelated pairs to be reservations.
#[derive(Default)]
pub(in crate::server) struct Book {
    pairs: Vec<Trade>,
    current: Option<Connection>,
}
impl Book {
    pub(in crate::server) fn select(&mut self, link: Option<Connection>) {
        self.current = link;
    }
    pub(in crate::server) fn is_some(&self) -> bool {
        self.current.is_some_and(|link| self.reserved(link))
    }
    fn reserved(&self, link: Connection) -> bool {
        self.pairs.iter().any(|t| t.links.contains(&link))
    }
    pub(crate) fn active_for(&self, link: Connection) -> bool {
        self.pairs
            .iter()
            .any(|t| t.accepted && t.links.contains(&link))
    }
}
struct Trade {
    links: [Connection; 2],
    admissions: [Admission; 2],
    ids: [Identity; 2],
    accepted: bool,
    offers: [Vec<Offer>; 2],
    sealed: [bool; 2],
    expires: u64,
}
impl Offer {
    fn issued(
        w: &WorldHost<'_>,
        owner: OwnerId,
        token: Issued,
        id: i32,
        group: Vec<u8>,
    ) -> Option<Self> {
        let mut revisions = Vec::new();
        let mut bind = |key| revisions.push((key, w.controls.revision(key)));
        let who = owner.0 as i32;
        if clothing::bags(&w.controls, owner).contains(&Some(id)) {
            return None;
        }
        if storage::radios::powered(&w.controls, id) {
            return None;
        }
        match token {
            Issued::Key(code) => {
                bind(Control(2, code, who));
                bind(Control(7, code, who));
            }
            Issued::Sheet(_) => bind(Control(12, id, 0)),
            Issued::Part(_, battery) => bind(Control(18, id, battery.into())),
            Issued::Material(_, kind, _) | Issued::Bag(_, kind, ..) => {
                // ISTradingUI only lists eligible direct inventory roots. A
                // child is represented by its containing bag's saved image.
                if let Some(state) = w.pack.items.describe(group.get(8..)?) {
                    if state.animal.is_some()
                        || state.favorite
                        || state.definition.hidden
                        || (state.activated && state.definition.family == "drainable")
                    {
                        return None;
                    }
                }
                bind(Control(23, id, kind));
                // The root's bag marker advances for child edits as well.
                // Comparing saved bytes alone misses an edit followed by a
                // reversal, which still invalidates the previous agreement.
                for k in [26, 27, 28, 30, 33, 35, 54, 55, 62, 63, 70] {
                    bind(Control(k, id, 0));
                }
                for k in [54, 55, 115] {
                    bind(Control(k, id, 1));
                }
                bind(Control(81, id, 0));
                bind(Control(81, id, 1));
                bind(Control(101, id, 0));
                bind(Control(104, id, 0));
                bind(Control(107, id, 0));
                bind(Control(107, id, 1));
                bind(Control(107, id, 2));
                if matches!(token, Issued::Bag(..)) {
                    bind(Control(85, id, 0)); // capacity exception
                    bind(Control(95, id, 0)); // replaced by a front/back variant
                    for slot in 0..clothing::BAG_LOCATIONS.len() as i32 {
                        bind(Control(56, who, slot));
                    }
                } else if w.controls.get(Control(119, id, 0)).is_some() {
                    for slot in clothing::EYES..clothing::BAG_LOCATIONS.len() {
                        bind(Control(56, who, slot as i32));
                    }
                }
            }
        }
        Some(Self {
            id,
            source: Source::Issued(token),
            group,
            revisions,
        })
    }
    fn unchanged(&self, controls: &Controls) -> bool {
        self.revisions
            .iter()
            .all(|&(key, rev)| controls.revision(key) == rev)
    }
}
fn pending_inventory(p: &Peer) -> bool {
    p.transactions.busy()
        || p.out.iter().any(|f| {
            matches!(
                f.as_slice(),
                [134, 0, 125..=127, 7 | 8, ..] | [134, 0, 136 | 143 | 149 | 220, ..]
            )
        })
}
fn message(kind: u8, from: Identity, to: Identity, body: &[u8]) -> Vec<u8> {
    let mut f = vec![134, 1, kind];
    f.extend(from.online().to_be_bytes());
    f.extend(to.online().to_be_bytes());
    f.extend(body);
    f
}
pub(super) fn delta(p: &mut Peer, online: i16, remove: &[i32], add: &[&[u8]]) {
    for (kind, count) in [(126, remove.len()), (125, add.len())] {
        if count == 0 {
            continue;
        }
        let mut f = vec![134, 0, kind];
        f.extend(player(online));
        if kind == 126 {
            f.extend((count as u16).to_be_bytes());
            for id in remove {
                f.extend(id.to_be_bytes());
            }
        } else {
            groups::encode(&mut f, add.iter().copied());
        }
        p.notify(f);
    }
}
impl WorldHost<'_> {
    // Includes grants that changed after the starter/profile was queued but
    // before admission. Issue private deltas, never another copy on reconnect.
    pub(in crate::server) fn sync_issued(&self, p: &mut Peer) -> bool {
        self.sync_issued_change(p, None)
    }

    pub(in crate::server::inventory) fn sync_issued_change(
        &self, p: &mut Peer, replacement: Option<(i32, i32)>,
    ) -> bool {
        let Some(id) = p.active() else { return false };
        let keys = issued(self, id.owner);
        let current: Vec<_> = keys.values().map(|v| v.0).collect();
        if current == p.known_keys {
            return false;
        }
        // Membership checks are independent of the stable wire order.
        let before: std::collections::BTreeSet<_> = p.known_keys.iter().copied().collect();
        let after: std::collections::BTreeSet<_> = current.iter().copied().collect();
        let remove: Vec<_> = p
            .known_keys
            .iter()
            .copied()
            .filter(|key| !after.contains(key))
            .collect();
        let add: Vec<_> = keys
            .values()
            .filter(|(key, _)| !before.contains(key))
            .map(|(_, b)| b.as_slice())
            .collect();
        if let Some((from, to)) = replacement
            && remove.as_slice() == [from]
            && let [group] = add.as_slice()
            && !before.contains(&to) && after.contains(&to)
        {
            p.notify(storage::replace_at(Address::Player(id.online()), from, group));
        } else {
            delta(p, id.online(), &remove, &add);
        }
        p.known_keys = current;
        true
    }
    fn offer(&self, p: &Peer, item: i32) -> Option<Offer> {
        let who = p.active()?;
        if pending_inventory(p) {
            return None;
        }
        if let Some(inv) = &self.inventory {
            if inv.held(who.owner).contains(&Some(item)) {
                return None;
            }
            let (index, &location) = inv
                .locations
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == item && s.owner == Some(who.owner))?;
            return Some(Offer {
                id: item,
                source: Source::Carried(index, location),
                group: inv.catalog.items[index].group.clone(),
                revisions: Vec::new(),
            });
        }
        if !p.known_keys.contains(&item)
            || materials::held(&self.controls, who.owner).contains(&Some(item))
        {
            return None;
        }
        let (token, (id, group)) = issued(self, who.owner)
            .into_iter()
            .find(|(_, (id, _))| *id == item)?;
        Offer::issued(self, who.owner, token, id, group)
    }
    fn issued_exchange(&self, t: &Trade, peers: [&Peer; 2]) -> Option<Vec<(Issued, i32, i32)>> {
        let mut transfers = Vec::new();
        for (side, peer) in peers.into_iter().enumerate() {
            let owner = t.ids[side].owner;
            let hands = materials::held(&self.controls, owner);
            let mut after = issued(self, owner);
            if !peer
                .known_keys
                .iter()
                .copied()
                .eq(after.values().map(|v| v.0))
            {
                return None;
            }
            for offer in &t.offers[side] {
                let Source::Issued(token) = offer.source else {
                    return None;
                };
                let (id, group) = after.remove(&token)?;
                if hands.contains(&Some(id))
                    || Offer::issued(self, owner, token, id, group).as_ref() != Some(offer)
                {
                    return None;
                }
                transfers.push((token, owner.0 as i32, t.ids[1 - side].owner.0 as i32));
            }
            let incoming = &t.offers[1 - side];
            for offer in incoming {
                let Source::Issued(token) = offer.source else {
                    return None;
                };
                if after
                    .insert(token, (offer.id, offer.group.clone()))
                    .is_some()
                {
                    return None;
                }
            }
            let body = &self.records.get(&owner)?.profile.as_ref()?.body;
            can_receive(body, &after, hands, !incoming.is_empty())?;
        }
        Some(transfers)
    }
    fn complete_exchange(&mut self, t: &Trade, peers: [&Peer; 2]) -> io::Result<bool> {
        if t.offers.iter().all(Vec::is_empty) || peers.iter().any(|p| pending_inventory(p)) {
            return Ok(false);
        }
        // Never split a mixed exchange across the controls CAS and the item
        // transaction. Each path checks both final images before writing.
        let Some(inv) = &self.inventory else {
            let Some(transfers) = self.issued_exchange(t, peers) else {
                return Ok(false);
            };
            return self.transfer_issued(&transfers);
        };
        let mut next = inv.locations.clone();
        let mut items = Vec::new();
        for (side, peer) in peers.into_iter().enumerate() {
            for offer in &t.offers[side] {
                let Source::Carried(index, old) = offer.source else {
                    return Ok(false);
                };
                if self.offer(peer, offer.id).as_ref() != Some(offer) || next[index] != old {
                    return Ok(false);
                }
                let Some(revision) = old.revision.checked_add(2) else {
                    return Ok(false);
                };
                next[index] = Location {
                    owner: Some(t.ids[1 - side].owner),
                    revision,
                    ..old
                };
                items.push(old);
            }
        }
        for side in 0..2 {
            let owner = t.ids[side].owner;
            let Some(profile) = &self.records[&owner].profile else {
                return Ok(false);
            };
            if inv
                .catalog_projection(&profile.body, owner, &next, !t.offers[1 - side].is_empty())
                .is_none()
            {
                return Ok(false);
            }
        }
        self.app.trade_items(t.admissions, &inv.locations, &items)?;
        self.inventory.as_mut().expect("bound catalog").locations = next;
        Ok(true)
    }
}
impl Trade {
    fn request(peers: [&Peer; 2], ms: u64) -> Option<Self> {
        let admission = |p: &Peer| match p.phase {
            Phase::Active { admission, .. } => Some(admission),
            _ => None,
        };
        Some(Self {
            links: peers.map(|p| p.link),
            admissions: [admission(peers[0])?, admission(peers[1])?],
            ids: [peers[0].active()?, peers[1].active()?],
            accepted: false,
            offers: Default::default(),
            sealed: [false; 2],
            expires: ms.saturating_add(30_000),
        })
    }
    fn reset_agreements(&mut self) {
        self.sealed = [false; 2];
    }
    fn reply(&self, kind: u8, side: usize, body: &[u8]) -> Vec<u8> {
        message(kind, self.ids[side], self.ids[1 - side], body)
    }
    fn offer_frame(&self, side: usize, offer: &Offer) -> Option<Vec<u8>> {
        // Input transfers only an ID. Send the other side exactly
        // one server-owned image bound to that physical ID.
        let mut bytes = offer.group.as_slice();
        let run = groups::read_run(&mut bytes, 1)?;
        if !bytes.is_empty() || run.ids().next()? != offer.id { return None; }
        let mut frame = self.reply(OFFER, side, &[]);
        groups::write_sized(&mut frame, run.body);
        Some(frame)
    }
    fn bound(&self, p: &Peer, side: usize) -> bool {
        p.link == self.links[side]
            && matches!(p.phase, Phase::Active { admission, .. } if admission == self.admissions[side])
            && p.active().is_some_and(|id| {
                id.owner == self.ids[side].owner && id.slot == self.ids[side].slot
            })
    }
    fn binding(&self, h: &Host<'_>, ms: u64) -> Option<[usize; 2]> {
        if ms >= self.expires
            || self
                .offers
                .iter()
                .flatten()
                .any(|o| !o.unchanged(&h.world.controls))
        {
            return None;
        }
        let players = h.world.app.trading_players(self.admissions)?;
        let mut indices = [0; 2];
        for (side, index) in indices.iter_mut().enumerate() {
            *index = h.live.iter().position(|p| self.bound(p, side))?;
            let p = &h.live[*index];
            let owner = self.ids[side].owner;
            if p.overflow
                || players[side].0 != owner
                || h.survival.sleeping(owner)
                || p.workout.effort().is_some()
                || h.fleet.occupied(p.link).is_some()
                || !h
                    .survival
                    .summary(owner)
                    .is_some_and(|(_, health)| health > 0.)
            {
                return None;
            }
        }
        // Tile reachability alone cannot authorize a trade against a player
        // outside the receiving peer's completed terrain subscriptions.
        for (side, &index) in indices.iter().enumerate() {
            let (_, position, _) = h.world.viewer(&h.live[indices[1 - side]])?;
            let (x, y, _) = position.tile();
            if !h.live[index]
                .downloads
                .received_chunk((x.div_euclid(8), y.div_euclid(8)))
            {
                return None;
            }
        }
        Some(indices)
    }
    fn cancel(&self, h: &mut Host<'_>) {
        for side in 0..2 {
            if let Some(p) = h.live.iter_mut().find(|p| self.bound(p, side)) {
                // Reject releases the requester's waiting panel. Only the
                // close event can dismiss the responder's pending modal.
                p.notify(if self.accepted || side == 1 {
                    self.reply(STATE, 1 - side, &[CLOSE])
                } else {
                    self.reply(REJECT, 1, &[])
                });
            }
        }
    }
}
impl Host<'_> {
    pub(in crate::server) fn sync_key_changes(&mut self) {
        for i in 0..self.live.len() {
            if self.world.sync_issued(&mut self.live[i]) {
                self.cancel_trade_for(self.live[i].link);
            }
        }
    }
    pub(in crate::server) fn cancel_trade_for(&mut self, link: Connection) {
        if let Some(index) = self
            .trade
            .pairs
            .iter()
            .position(|t| t.links.contains(&link))
        {
            self.trade.pairs.swap_remove(index).cancel(self);
        }
    }
    pub(in crate::server) fn check_trade(&mut self, ms: u64) {
        for index in (0..self.trade.pairs.len()).rev() {
            if self.trade.pairs[index].binding(self, ms).is_none() {
                self.trade.pairs.swap_remove(index).cancel(self);
            }
        }
    }
    pub(in crate::server) fn trade_packet(
        &mut self,
        i: usize,
        kind: u8,
        body: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some((sender, _)) = self.live[i].inventory_actor(&self.world.app) else {
            return Ok(false);
        };
        let Some((dest, update)) = trade_update(kind, body) else {
            return Ok(false);
        };
        let Some((j, other)) = self.live.iter().enumerate().find_map(|(j, p)| {
            p.inventory_actor(&self.world.app).map(|(id, _)| id)
                .filter(|id| j != i && id.online() == dest)
                .map(|id| (j, id))
        }) else {
            return Ok(true);
        };
        self.check_trade(ms);
        if update == TradeUpdate::Request {
            if self.trade.reserved(self.live[i].link) {
                return Ok(true);
            }
            if self.trade.reserved(self.live[j].link) {
                self.live[i].notify(message(REJECT, other, sender, &[]));
                return Ok(true);
            }
            let Some(trade) = Trade::request([&self.live[i], &self.live[j]], ms) else {
                return Ok(false);
            };
            if trade.binding(self, ms).is_none() || self.live[j].out.len() >= MAX_NOTIFICATIONS {
                self.live[i].notify(trade.reply(REJECT, 1, &[]));
                return Ok(true);
            }
            self.live[j].notify(trade.reply(kind, 0, &[]));
            self.trade.pairs.push(trade);
            return Ok(true);
        }
        let Some(index) = self.trade.pairs.iter().position(|t| {
            t.links.contains(&self.live[i].link) && t.links.contains(&self.live[j].link)
        }) else {
            return Ok(true);
        };
        let mut t = self.trade.pairs.swap_remove(index);
        let Some(indices) = t.binding(self, ms) else {
            t.cancel(self);
            return Ok(true);
        };
        let side = usize::from(i == indices[1]);
        if i != indices[side] || j != indices[1 - side] {
            self.trade.pairs.push(t);
            return Ok(true);
        }
        if update == TradeUpdate::State(CLOSE) {
            t.cancel(self);
            return Ok(true);
        }
        if !t.accepted {
            if side != 1 || !matches!(update, TradeUpdate::Accept | TradeUpdate::Reject) {
                self.trade.pairs.push(t);
                return Ok(true);
            }
            self.live[j].notify(t.reply(kind, side, &[]));
            if update == TradeUpdate::Reject {
                return Ok(true);
            }
            t.accepted = true;
            for k in indices {
                self.live[k].cancel_transfer(true);
                self.live[k].cancel_meal(true);
                self.live[k].cancel_reading(true);
                self.live[k].cancel_consolidation(true);
                self.live[k].cancel_handcraft(true);
                self.live[k].cancel_treatment(true);
                self.live[k].cancel_clothing();
                self.live[k].cancel_action(true);
                self.live[k].climb = None;
            }
        } else if let TradeUpdate::Add(item) | TradeUpdate::Withdraw(item) = update {
            let existing = t.offers[side].iter().position(|o| o.id == item);
            if kind == OFFER && existing.is_none() {
                let Some(offer) = self.world.offer(&self.live[i], item) else {
                    t.cancel(self);
                    return Ok(true);
                };
                // Different serials of a single building can be swapped.
                // Grant uniqueness is checked against the final images.
                if t.offers[side].len() >= LIMIT || t.offers[1 - side].iter().any(|o| o.id == item)
                {
                    t.cancel(self);
                    return Ok(true);
                }
                let Some(frame) = t.offer_frame(side, &offer) else {
                    t.cancel(self);
                    return Ok(true);
                };
                self.live[j].notify(frame);
                t.offers[side].push(offer);
                t.reset_agreements();
            } else if kind == WITHDRAW
                && let Some(at) = existing
            {
                t.offers[side].remove(at);
                t.reset_agreements();
                self.live[j].notify(t.reply(WITHDRAW, side, &item.to_be_bytes()));
            } else {
                self.trade.pairs.push(t);
                return Ok(true);
            }
        } else if let TradeUpdate::State(state) = update {
            if state == FINAL {
                if !t.sealed.iter().all(|v| *v)
                    || indices
                        .iter()
                        .any(|&k| self.live[k].out.len() + 3 > MAX_NOTIFICATIONS)
                    || !self
                        .world
                        .complete_exchange(&t, indices.map(|k| &self.live[k]))?
                {
                    t.cancel(self);
                    return Ok(true);
                }
                self.live[j].notify(t.reply(STATE, side, &[state]));
                for (k, index) in indices.into_iter().enumerate() {
                    let peer = &mut self.live[index];
                    if self.world.inventory.is_none() {
                        self.world.sync_issued(peer);
                        continue;
                    }
                    let removed: Vec<_> = t.offers[k].iter().map(|o| o.id).collect();
                    let added: Vec<_> =
                        t.offers[1 - k].iter().map(|o| o.group.as_slice()).collect();
                    delta(peer, t.ids[k].online(), &removed, &added);
                }
                return Ok(true);
            }
            // Do not seal a new offer while its update is backpressured.
            if state == SEAL
                && self.live[i]
                    .out
                    .iter()
                    .any(|f| matches!(f.as_slice(), [134, 1, OFFER | WITHDRAW, ..]))
            {
                t.cancel(self);
                return Ok(true);
            }
            if t.sealed[side] == (state == SEAL) {
                self.trade.pairs.push(t);
                return Ok(true);
            }
            t.sealed[side] = state == SEAL;
            self.live[j].notify(t.reply(STATE, side, &[state]));
        } else {
            self.trade.pairs.push(t);
            return Ok(true);
        }
        t.expires = ms.saturating_add(120_000);
        self.trade.pairs.push(t);
        Ok(true)
    }
}
