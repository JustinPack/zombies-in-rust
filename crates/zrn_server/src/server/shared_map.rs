//! Shared world-map symbols, distinct from annotations on a physical item.
//! A nonempty prepared catalog has no verified owner bindings. Keep that
//! data immutable and serve its original authenticated image unchanged.
mod audience;
mod store;
use super::*;
use audience::Audience;
use inventory::MapSymbol;
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 64 * 1024;
const ENTRIES: usize = 512;
const MAX_ENTRY: usize = 1536;
type Rows = BTreeMap<i32, Arc<Entry>>;

#[derive(Default,PartialEq,Eq)]
struct Groups {
    factions: HashMap<OwnerId,u32>,
    houses: HashMap<OwnerId,u32>,
}

#[derive(Default)]
pub(super) struct View {
    // Changes while the split request is in flight are held until the next
    // request. Earlier deltas would be ignored by WorldMapClient.
    known: BTreeMap<i32, i64>,
    pending: VecDeque<(i32, Option<i64>)>,
    private: BTreeSet<i32>,
    dirty: bool,
    after: u64,
}
impl View {
    fn pending(&self, id: i32) -> bool {
        self.pending.iter().any(|(key, _)| id == *key)
    }
    // Only this module sends packet 119. A deferred transport handoff
    // leaves both the pending queue and the prior authorization intact.
    pub(super) fn queued(&mut self, frame: &[u8]) {
        if frame.starts_with(&[134, 0, 119])
            && let Some((id, revision)) = self.pending.pop_front()
        {
            if let Some(revision) = revision {
                self.known.insert(id, revision);
            } else {
                self.known.remove(&id);
                self.private.remove(&id);
            }
            self.dirty = true;
        }
    }
}
pub(super) struct Catalog {
    groups: Groups,
    writable: bool,
    rows: Rows,
    vacant: BTreeSet<i32>,
    last: i32,
}

struct Entry {
    slot: i32,
    owner: OwnerId,
    author: String,
    revision: i64,
    symbol: MapSymbol,
    audience: Audience,
    original: Box<[u8]>,
}
struct Edit {
    id: i32,
    slot: i32,
    data: Vec<u8>,
    entry: Option<Arc<Entry>>,
    add: bool,
    private: bool,
}

fn read_id(b: &mut &[u8]) -> Option<i32> {
    i32::try_from(stock::int(b)?).ok()
}

fn write_layers(out: &mut Vec<u8>, layers: &[String]) {
    out.push(layers.len() as u8);
    for layer in layers {
        stock::utf(out, layer.as_bytes());
    }
}
impl Entry {
    // The durable words retain the exact incoming coordinates so loading
    // them again cannot accumulate roundoff from successive angle wraps.
    fn decode(
        data: &[u8],
        owner: OwnerId,
        records: &HashMap<OwnerId, Record>,
        slot: i32,
        revision: i64,
    ) -> Option<Self> {
        if data.len() > MAX_ENTRY {
            return None;
        }
        let mut b = data;
        let author = preparation::map_name(&mut b)?;
        if &*records.get(&owner)?.account.name != author {
            return None;
        }
        let audience = Audience::read(&mut b, records, true)?;
        let original = b;
        let layers = MapSymbol::read_layers(&mut b)?;
        let symbol = MapSymbol::read_symbol(&mut b, &layers, false)?;
        if !b.is_empty() || layers.len() != usize::from(symbol.layer.is_some()) {
            return None;
        }
        Some(Self {
            slot,
            owner,
            author: author.to_owned(),
            revision,
            symbol,
            audience,
            original: original.into(),
        })
    }
    fn info(&self, out: &mut Vec<u8>, id: i32) {
        out.extend(id.to_be_bytes());
        stock::utf(out, self.author.as_bytes());
        self.audience.write(out, false);
    }
    fn update(&self, id: i32, add: bool) -> Vec<u8> {
        let layers = self.symbol.layer.as_slice();
        let mut out = vec![134, 0, 119, if add { 3 } else { 5 }];
        write_layers(&mut out, layers);
        if !add {
            out.extend(id.to_be_bytes());
        }
        self.info(&mut out, id);
        let at = out.len();
        self.symbol
            .write_symbol(&mut out, layers)
            .expect("bound map layer");
        if !add {
            // The recipient retains the original symbol subtype.
            out.remove(at);
        }
        out
    }
}
fn snapshot(rows: &Rows) -> Option<Vec<u8>> {
    let layers: Vec<_> = rows
        .values()
        .filter_map(|entry| entry.symbol.layer.as_ref())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .cloned()
        .collect();
    if layers.len() > 255 || rows.len() > ENTRIES {
        return None;
    }
    let mut out = Vec::new();
    write_layers(&mut out, &layers);
    out.extend((rows.len() as u32).to_be_bytes());
    for (&id, entry) in rows {
        entry.info(&mut out, id);
        entry.symbol.write_symbol(&mut out, &layers)?;
        if out.len() > LIMIT {
            return None;
        }
    }
    Some(out)
}
impl Catalog {
    pub(super) fn writable(&self) -> bool {
        self.writable
    }
    pub(super) fn lobby(&self, assets: &Assets, p: &mut Peer) -> bool {
        if !self.writable {
            return assets.lobby_file(4, p);
        }
        let Some(who) = p.id else { return false };
        let visible: Rows = self
            .rows
            .iter()
            .filter(|(_, entry)| entry.visible(who.owner,&self.groups))
            .map(|(&id, entry)| (id, entry.clone()))
            .collect();
        let Some(image) = snapshot(&visible) else {
            return false;
        };
        if !assets.map_parts(p, &image) { return false; }
        p.public_map.known = visible.iter().map(|(&id, e)| (id, e.revision)).collect();
        true
    }

    fn propose(
        &self,
        p: &Peer,
        records: &HashMap<OwnerId, Record>,
        kind: u8,
        mut b: &[u8],
        c: &Controls,
    ) -> Option<Edit> {
        let who = p.active()?.owner;
        let author: &str = &records.get(&who)?.account.name;
        if b.len() > MAX_ENTRY || !matches!(kind, 3..=7) {
            return None;
        }
        let layers = if matches!(kind, 3 | 5) {
            MapSymbol::read_layers(&mut b)?
        } else {
            Vec::new()
        };
        let given = read_id(&mut b)?;
        let (slot, id, prior) = if kind == 3 {
            if given != 0
                || self.rows.len() >= ENTRIES
                || self.rows.values().filter(|e| e.owner == who).count() >= 128
            {
                return None;
            }
            let slot = self
                .vacant
                .first()
                .copied()
                .unwrap_or(self.rows.len() as i32 + 1);
            (slot, self.last.checked_add(1)?, None)
        } else {
            let entry = self.rows.get(&given)?;
            if entry.owner != who
                || entry.author != author
                || p.public_map.pending(given)
                || p.public_map.known.get(&given) != Some(&entry.revision)
            {
                return None;
            }
            (entry.slot, given, Some(entry))
        };
        let mut data = Vec::new();
        let entry = if matches!(kind, 4 | 6) {
            if !b.is_empty() {
                return None;
            }
            None
        } else {
            let audience = if kind == 5 {
                prior?.audience.clone()
            } else {
                // The share operation carries the target ID twice. Neither
                // that ID nor the author may be rebound by this update.
                if kind == 7 && read_id(&mut b)? != given {
                    return None;
                }
                if preparation::map_name(&mut b)? != author {
                    return None;
                }
                Audience::read(&mut b, records, false)?
            };
            stock::utf(&mut data, author.as_bytes());
            audience.write(&mut data, true);
            if kind == 7 {
                if !b.is_empty() {
                    return None;
                }
                data.extend_from_slice(&prior?.original);
            } else {
                write_layers(&mut data, &layers);
                if let Some(entry) = prior {
                    data.push(u8::from(entry.symbol.layer.is_none()));
                }
                data.extend_from_slice(b);
            }
            let revision = c.revision(Control(110, slot, 2)).checked_add(1)?;
            Some(Arc::new(Entry::decode(
                &data, who, records, slot, revision,
            )?))
        };
        Some(Edit {
            id,
            slot,
            entry,
            data,
            add: kind == 3,
            private: kind == 6,
        })
    }

    // Coalesce changes to a single image for a slow viewer. Removals come
    // first. The durable slot can be reused but the wire ID never is.
    // The queue still belongs to this host until queued() runs.
    // Drop stale additions and edits without advancing the viewer's
    // delivered revisions. Preserve removals in their original order.
    fn revoke_pending(&self,p:&mut Peer) {
        // A partially delivered snapshot cannot be edited in place.
        // Stop delivery if a row has lost its original visibility.
        if p.file==4 && p.lobby_data.pending() && let Some(who)=p.id
            && p.public_map.known.keys().any(|id|
                !self.rows.get(id).is_some_and(|entry| entry.visible(who.owner,&self.groups))) {
            p.lobby_data.abandon();
            p.overflow=true;
            return;
        }
        if p.public_map.pending.is_empty() {return}
        let Some(id)=p.id else {return};
        let mut previous=std::mem::take(&mut p.public_map.pending);
        let mut retained=VecDeque::new();
        p.out.retain(|frame| {
            if !frame.starts_with(&[134,0,119]) {return true}
            let Some((key,rev))=previous.pop_front() else {return false};
            if rev.is_some_and(|version|!self.rows.get(&key).is_some_and(|entry|
                entry.revision==version && entry.visible(id.owner,&self.groups))) {
                return false;
            }
            retained.push_back((key,rev));
            true
        });
        p.public_map.pending=retained;
        p.public_map.dirty=true;
    }
    fn synchronize(&self, p: &mut Peer) {
        let Some(who) = p.id else { return };
        if !p.public_map.dirty
            || p.file < 5
            || p.overflow
            || !matches!(p.phase, Phase::Loading | Phase::Active { .. })
        {
            return;
        }
        for _ in 0..4 {
            if p.out.len() >= MAX_NOTIFICATIONS / 2 || p.public_map.pending.len() >= 8 {
                return;
            }
            if let Some(id) = p.public_map.known.keys().copied().find(|k| {
                !self
                    .rows
                    .get(k)
                    .is_some_and(|entry| entry.visible(who.owner,&self.groups))
                    && !p.public_map.pending(*k)
            }) {
                let private = p.public_map.private.remove(&id);
                let mut out = vec![134, 0, 119, if private { 6 } else { 4 }];
                out.extend(id.to_be_bytes());
                p.notify(out);
                p.public_map.pending.push_back((id, None));
                continue;
            }
            let Some((&id, entry)) = self.rows.iter().find(|(id, entry)| {
                entry.visible(who.owner,&self.groups)
                    && p.public_map.known.get(*id) != Some(&entry.revision)
                    && !p.public_map.pending(**id)
            }) else {
                p.public_map.dirty = false;
                return;
            };
            p.notify(entry.update(id, !p.public_map.known.contains_key(&id)));
            p.public_map.pending.push_back((id, Some(entry.revision)));
        }
    }
}
impl Host<'_> {
    pub(super) fn refresh_map_groups(&mut self) {
        let include=self.world.pack.assets.settings.faction && self.world.pack.assets.settings.war;
        self.world.safehouses.set_war_groups(self.factions.membership().filter(|_|include));
        if !self.world.public_map.writable {return}
        let mut groups=Groups::default();
        if self.world.pack.assets.settings.faction {
            groups.factions.extend(self.factions.membership());
        }
        groups.houses.extend(self.world.safehouses.membership());
        let map=&mut self.world.public_map;
        if map.groups==groups {return}
        map.groups=groups;
        for peer in &mut self.live {
            if peer.file<4 {continue}
            map.revoke_pending(peer);
            peer.public_map.dirty=true;
            map.synchronize(peer);
        }
    }
    // The operator console is the only authorized caller. One commit
    // retires all matching slots, even when their author is offline.
    pub(super) fn remove_map_symbols(&mut self, author: &str) -> io::Result<bool> {
        let w = &mut self.world;
        if !w.public_map.writable {
            return Ok(false);
        }
        let mut rows = w.public_map.rows.clone();
        let mut changes = Vec::new();
        let mut removed = Vec::new();
        for (&id, entry) in &w.public_map.rows {
            if entry.author != author {
                continue;
            }
            let edit = Edit {
                id,
                slot: entry.slot,
                add: false,
                private: false,
                data: Vec::new(),
                entry: None,
            };
            changes.extend(edit.changes(&w.controls));
            removed.push(entry.slot);
            rows.remove(&id);
        }
        let count = removed.len();
        if count > 0 {
            if !w.controls.try_set_many(w.app.store(), &changes)? {
                return Ok(false);
            }
            w.public_map.rows = rows;
            w.public_map.vacant.extend(removed);
            for p in &mut self.live {
                p.public_map.dirty |= p.file >= 4;
                w.public_map.revoke_pending(p);
            }
            self.map_tick();
        }
        println!("removed {count} symbols");
        Ok(true)
    }
    pub(super) fn map_tick(&mut self) {
        for p in &mut self.live {
            self.world.public_map.synchronize(p);
        }
    }
    pub(super) fn map_request(
        &mut self,
        i: usize,
        kind: u8,
        data: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let p = &mut self.live[i];
        if p.active().is_none() {
            return Ok(false);
        }
        let w = &mut self.world;
        if !w.public_map.writable
            || p.file != 5
            || p.overflow
            || ms.saturating_add(700) < p.public_map.after
            || p.out.len() >= MAX_NOTIFICATIONS / 2
        {
            return Ok(true);
        }
        // Permit short bursts of separate annotations without an
        // unbounded stream of writes to the shared controls store.
        p.public_map.after = ms.max(p.public_map.after).saturating_add(100);
        let Some(edit) = w.public_map.propose(p, &w.records, kind, data, &w.controls) else {
            return Ok(true);
        };
        let mut rows = w.public_map.rows.clone();
        if let Some(entry) = &edit.entry {
            rows.insert(edit.id, entry.clone());
        } else {
            rows.remove(&edit.id);
        }
        // Bound the union to keep every filtered subset within the
        // same response and layer limits, even after sharing changes.
        if snapshot(&rows).is_none() {
            return Ok(true);
        }
        let changes = edit.changes(&w.controls);
        if !w.controls.try_set_many(w.app.store(), &changes)? {
            return Ok(true);
        }
        let map = &mut w.public_map;
        map.rows = rows;
        if edit.add {
            map.last = edit.id;
            map.vacant.remove(&edit.slot);
        } else if edit.entry.is_none() {
            map.vacant.insert(edit.slot);
        }
        for p in &mut self.live {
            if p.file >= 4 {
                p.public_map.dirty = true;
                if edit.private
                    && (p.public_map.known.contains_key(&edit.id) || p.public_map.pending(edit.id))
                {
                    p.public_map.private.insert(edit.id);
                }
                map.revoke_pending(p);
                map.synchronize(p);
            }
        }
        Ok(true)
    }
}
