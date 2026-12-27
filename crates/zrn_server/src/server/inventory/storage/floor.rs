//! Server-owned world inventory objects. A drop appends a class-6 object
//! after an immutable static prefix. Removing an object shifts only other
//! managed drops, never a door, a furniture slot or a sparse state index.
mod clocks;
mod expiry;
mod pose;
use super::*;
use terrain::{FloorSlot, GroundView};

type Coord = (i32, i32);
pub(super) const GROUND: i64 = 1 << 46;
const CAPACITY: u64 = 50_000;
pub(super) fn on_ground(place: i64) -> bool {
    place <= -GROUND && place > -bags::PARENT
}
// The floor uses the unrounded weight for the already-full gate, then
// corrects the previous load to hundredths before adding the new item.
fn floor_has_room(used: u64, weight: u64) -> bool {
    let rounded = (used + 5) / 10 * 10;
    used < CAPACITY && (weight >= CAPACITY || rounded + weight <= CAPACITY)
}
fn coord((x, y, _): Tile) -> Coord {
    (x / 8, y / 8)
}
fn location((x, y, z): Tile) -> i64 {
    GROUND + ((i64::from(z) & 63) << 30) + (i64::from(x) << 15) + i64::from(y)
}
fn placement(id: i32) -> Control {
    Control(43, id, 0)
}
fn dropped(id: i32) -> Control {
    Control(44, id, 0)
}
// A radio also owns a paired special object. A generator becomes
// an IsoGenerator instead of a class-6 world inventory object.
fn special(defs: &Definitions, item: &Stored) -> bool {
    let registry = u16::from_be_bytes([item.group[8], item.group[9]]);
    defs.loot_definition(registry).is_some_and(|d| {
        d.family == "radio"
            || defs.stock_loot && (d.name.starts_with("Generator")
                || d.equipment.as_deref().is_some_and(|e| e.sprite.is_some())
                    && d.tags.iter().any(|tag| tag == "base:generator"))
    })
}

#[derive(Clone)]
enum Placement {
    New {
        offset: [u16; 2],
        hour: f32,
    },
    Recorded {
        offsets: [u8; 20],
        stamp: [u8; 9],
        original: bool,
        source_pose: Option<pose::Pose>,
    },
}
#[derive(Clone)]
struct Member {
    id: i32,
    alarm: Option<(definitions::Alarm, u16)>,
    pose: Option<pose::Pose>,
    revision: i64,
    placement: Placement,
    fluid: Option<std::ops::Range<usize>>,
    item: Stored,
}
impl Member {
    fn replace(&mut self, item: &Stored) {
        if self.item.group != item.group
            && let Placement::Recorded { original, .. } = &mut self.placement
        {
            *original = false;
        }
        self.item = item.clone();
    }
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend([1, 6]); // serializable IsoWorldInventoryObject
        let offset_start = out.len();
        let stamp = match &self.placement {
            Placement::Recorded { offsets, stamp, .. } => {
                out.extend(offsets);
                *stamp
            }
            Placement::New { offset, hour } => {
                for &v in offset {
                    out.extend((f32::from(v) / 1000.).to_be_bytes());
                }
                out.extend([0; 12]); // ground height and two sprite offsets
                let mut stamp = [0; 9];
                stamp[..8].copy_from_slice(&f64::from(*hour).to_be_bytes());
                stamp
            }
        };
        let base = &self.item.group[8..];
        // A recorded orientation belongs to the immutable source
        // and has no control 73 revision. A subsequent placement
        // supersedes it and retires through the usual journal.
        let source = match &self.placement {
            Placement::Recorded { original: true, source_pose, .. } => *source_pose,
            _ => None,
        };
        let projected = self.pose.or(source).map(|pose| {
            for (n, word) in pose.values[..3].iter().enumerate() {
                let at = offset_start + 4 * n;
                out[at..at + 4].copy_from_slice(&word.to_be_bytes());
            }
            pose.project(base)
        });
        let data = projected.as_deref().unwrap_or(base);
        if let Some(range) = &self.fluid {
            // Ownership transfers in the wire image only. All subsequent
            // destinations use the complete portable item at the same ID.
            out.extend(((data.len() - range.len()) as u32).to_be_bytes());
            out.extend(&data[..range.start - 1]);
            out.push(data[range.start - 1] - 1);
            out.extend(&data[range.end..]);
            out.extend(&stamp[..8]);
            out.extend([stamp[8] | 2, 1]);
            out.extend(&data[range.clone()]);
        } else {
            out.extend((data.len() as u32).to_be_bytes());
            out.extend(data);
            out.extend(stamp);
        }
    }
    fn add_frame(&self, (x, y, z): Tile, slot: i32) -> Vec<u8> {
        let mut out = crate::server::network_frame::PacketKind::AddItemToMap.start_packet();
        self.encode(&mut out);
        out.extend(crate::server::terrain::object_placement([x,y,z],slot,false,true));
        out
    }
}
fn remove_frame((x, y, z): Tile, slot: i16) -> Vec<u8> {
    crate::server::terrain::object_remove_frame([x,y,z],slot)
}

#[derive(Clone)]
struct Pile {
    slot: FloorSlot,
    items: BTreeMap<u32, Member>,
    source_mass: u64,
    view: Arc<GroundView>,
}
impl Pile {
    fn mass(&self) -> u64 {
        self.items.values().map(|m| m.item.weight()).sum()
    }
    fn fits(&self) -> bool {
        if usize::from(self.slot.count) + self.items.len() > 128 {
            return false;
        }
        let mass = self.mass();
        mass <= CAPACITY
            // Fully decoded older piles may already exceed capacity.
            // Permit withdrawals without forcing the caller to clear every
            // excess object in one transaction. New drops do not qualify.
            || mass <= self.source_mass && self.items.values().all(|m| m.revision == 0)
            || self.items.values().any(|m| {
                let weight = m.item.weight();
                floor_has_room(mass - weight, weight)
            })
    }
    // Admit the entire immutable suffix or leave this square read-only.
    // Releasing just a prefix would shift an opaque object's slot.
    fn source(
        slot: FloorSlot,
        mut bytes: &[u8],
        defs: &Definitions,
    ) -> Option<(Self, BTreeMap<i32, Stored>)> {
        let mut pile = Self::new(slot);
        let mut items = BTreeMap::new();
        for n in 1..=slot.initial {
            let (coords, tail) = bytes.strip_prefix(&[4, 1, 6])?.split_at_checked(20)?;
            let offsets: [u8; 20] = coords.try_into().ok()?;
            for (axis, pair) in coords.as_chunks::<4>().0.iter().enumerate() {
                let value = f32::from_be_bytes(*pair);
                if !value.is_finite() || axis < 3 && !(0.0..=1.0).contains(&value) {
                    return None;
                }
            }
            bytes = tail;
            let size = stock::int(&mut bytes)? as usize;
            if !(8..=56 * 1024 - 8).contains(&size) {
                return None;
            }
            let (data, tail) = bytes.split_at_checked(size)?;
            let (stamp, tail) = tail.split_at_checked(9)?;
            bytes = tail;
            let stamp: [u8; 9] = stamp.try_into().ok()?;
            let hour = f64::from_be_bytes(stamp[..8].try_into().ok()?);
            if !(-1.0..=175_200_024.0).contains(&hour) || stamp[8] & !7 != 0 {
                return None;
            }
            let portable = if stamp[8] & 2 != 0 {
                bytes = bytes.strip_prefix(&[1])?;
                let mut cursor = bytes;
                let len = stock::int(&mut cursor)? as usize;
                let (component, rest) = bytes.split_at_checked(len.checked_add(4)?)?;
                bytes = rest;
                Some(defs.recover_floor_fluid(data, component)?)
            } else {
                None
            };
            let raw = data;
            let supply = defs.portable_supply(raw)?;
            let data = supply.as_ref().map(|(body, _)| body.as_slice())
                .or(portable.as_deref()).unwrap_or(raw);
            let fluid = if portable.is_some() {
                defs.floor_component(data)?
            } else {
                None
            };
            let id = i32::from_be_bytes(data[3..7].try_into().ok()?);
            if !materials::source_id(id) {
                return None;
            }
            let item =
                if let Some(kind) = materials::material(data).or_else(|| defs.ground_kind(data)) {
                    materials::stored(id, kind, data)
                } else {
                    let (bag, children) = bags::decode(defs, id, data)?;
                    for (child, value) in children {
                        if items.insert(child, value).is_some() {
                            return None;
                        }
                    }
                    bag
                };
            if special(defs, &item) || items.insert(id, item.clone()).is_some() {
                return None;
            }
            let source_pose = if let Some((_, [rx, ry, rz])) = supply {
                let [x, y, z] = <[[u8; 4]; 3]>::try_from(offsets[..12].as_chunks::<4>().0)
                    .ok()?.map(u32::from_be_bytes);
                let pose = pose::Pose::bind(defs, &item, [x, y, z, rx, ry, rz])?;
                if pose.project(&item.group[8..]).as_slice() != raw {
                    return None;
                }
                Some(pose)
            } else {
                None
            };
            pile.items.insert(
                u32::from(n),
                Member {
                    id,
                    revision: 0,
                    pose: None,
                    alarm: alarms::saved(defs, &item),
                    item,
                    fluid,
                    placement: Placement::Recorded {
                        offsets,
                        stamp,
                        original: true,
                        source_pose,
                    },
                },
            );
        }
        pile.source_mass = pile.mass();
        (bytes.is_empty() && pile.fits()).then_some((pile, items))
    }
    fn new(slot: FloorSlot) -> Self {
        Self {
            slot,
            items: BTreeMap::new(),
            source_mass: 0,
            view: Arc::new(GroundView {
                members: Vec::new(),
                alarms: BTreeMap::new(),
                poses: BTreeMap::new(),
                revision: 0,
                bags: BTreeMap::new(),
            }),
        }
    }
    fn stage_pile(&self, tile: Tile, pages: &mut Pages) -> Option<()> {
        self.stage_members(tile, pages, None)
    }
    fn stage_members(
        &self,
        tile: Tile,
        pages: &mut Pages,
        replaced_child: Option<i32>,
    ) -> Option<()> {
        if !self.fits() {
            return None;
        }
        let mut bytes = Vec::new();
        let mut members = Vec::with_capacity(self.items.len());
        let revision = self.view.revision.checked_add(1)?;
        let mut bags = BTreeMap::new();
        for member in self.items.values() {
            if member.item.group.len() > 56 * 1024 {
                return None;
            }
            let identity = (member.id, member.revision);
            members.push(identity);
            if let Some(bag) = &member.item.bag {
                let prior = self
                    .view
                    .bags
                    .get(&member.id)
                    .filter(|_| self.view.members.contains(&identity));
                let contents = bag.contents().map(|id| {
                    let since = prior
                        .filter(|_| replaced_child != Some(id))
                        .and_then(|items| items.get(&id))
                        .copied()
                        .unwrap_or(revision);
                    (id, since)
                });
                bags.insert(member.id, contents.collect());
            }
            bytes.push(4); // world object flag in a square's object list
            member.encode(&mut bytes);
        }
        let page = pages.entry(coord(tile)).or_default();
        let view = Arc::new(GroundView {
            members,
            alarms: self
                .items
                .values()
                .filter_map(|m| Some((m.id, m.alarm?.0.pack())))
                .collect(),
            poses: self
                .items
                .values()
                .filter_map(|m| Some((m.id, m.pose?.values)))
                .collect(),
            revision,
            bags,
        });
        if self.slot.initial != 0
            && usize::from(self.slot.initial) == self.items.len()
            && self.items.values().all(|m| {
                m.pose.is_none()
                    && matches!(m.placement, Placement::Recorded { original: true, .. })
            })
        {
            // Snapshot only. Keep the verified compressed stream intact.
            page.ground.push((tile, view));
        } else {
            self.slot.project(page, tile, view, bytes);
        }
        Some(())
    }
}
#[derive(Default)]
pub(super) struct Ground(
    BTreeMap<Coord, BTreeMap<Tile, Pile>>,
    BTreeSet<Tile>,
    BTreeSet<Tile>,
    expiry::FoodQueue,
);
            #[derive(Default)]
            pub(super) struct GroundDelta {
pub(super) removals: Vec<Vec<u8>>,
pub(super) later: Vec<Vec<u8>>,
pub(super) views: Vec<(Tile, Arc<GroundView>)>,
            }
impl Ground {
    // A periodic update has no reported item to bind. Match the delivered
    // pile once and retain only its still-current physical roots.
    pub(super) fn delivered_roots<'a>(
        &'a self,
        w: &'a WorldHost<'_>,
        p: &Peer,
        tile: Tile,
    ) -> Option<impl Iterator<Item = &'a Stored> + use<'a>> {
        let pile = self.0.get(&coord(tile))?.get(&tile)?;
        if p.downloads.refreshing(coord(tile))
            || !p.downloads.ground_visible(coord(tile))
            || !Arc::ptr_eq(p.downloads.seen_ground.get(&tile)?, &pile.view)
        {
            return None;
        }
        let (storage, controls) = (&w.storage, &w.controls);
        Some(pile.items.values().filter_map(move |member| {
            let root = storage.materials.get(&member.id)?;
            (!storage.parents.contains_key(&member.id)
                && root.group == member.item.group
                && controls.get(root.control) == (member.revision != 0).then_some(-location(tile)))
                .then_some(root)
        }))
    }

    // Only a ground member already delivered at this revision can be a
    // target for a report. Return the bound square for a canonical reply.
    pub(super) fn reported_item(
        &self,
        w: &WorldHost<'_>,
        p: &Peer,
        anchor: Tile,
        root: i32,
        squares: &[[u8; 8]],
    ) -> Option<Tile> {
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let (who, pos, _) = w.viewer(p)?;
        let here = pos.tile();
        if squares.len() > 9
            || here.0.abs_diff(anchor.0) > 1
            || here.1.abs_diff(anchor.1) > 1
            || !w.app.can_access(&admission, who.owner, here)
            || !p.downloads.ground_visible(coord(here))
        {
            return None;
        }
        let tile = if squares.is_empty() {
            anchor
        } else {
            self.find_floor_item(w, p, anchor, root, squares)?
        };
        let pile = self.0.get(&coord(tile))?.get(&tile)?;
        if !reachable(w, p, here, tile)
            || !Arc::ptr_eq(p.downloads.seen_ground.get(&tile)?, &pile.view)
            || w.storage.parents.contains_key(&root)
        {
            return None;
        }
        let member = pile.items.values().find(|m| m.id == root)?;
        (w.controls.get(member.item.control) == (member.revision != 0).then_some(-location(tile))
            && w.storage.materials.get(&root)?.group == member.item.group)
            .then_some(tile)
    }

    // A combined floor view is a search scope only. Authenticate the
    // anchor and each candidate square, then locate the requested root
    // in the already delivered inventory without trusting a list index.
    fn find_floor_item(
        &self,
        w: &WorldHost<'_>,
        p: &Peer,
        anchor: Tile,
        id: i32,
        squares: &[[u8; 8]],
    ) -> Option<Tile> {
        let (_, pos, _) = w.viewer(p)?;
        let here = pos.tile();
        let [x, y, _] = pos.center();
        if (x - anchor.0 as f32).hypot(y - anchor.1 as f32) > 1.1 || !reachable(w, p, here, anchor)
        {
            return None;
        }
        let mut candidates = BTreeSet::new();
        if squares.is_empty() {
            candidates.insert(anchor);
        }
        for pair in squares {
            let x = i32::from_be_bytes(pair[..4].try_into().ok()?);
            let y = i32::from_be_bytes(pair[4..].try_into().ok()?);
            let tile = (x, y, anchor.2);
            if here.0.abs_diff(x) > 1
                || here.1.abs_diff(y) > 1
                || !reachable(w, p, here, tile)
                || !candidates.insert(tile)
            {
                return None;
            }
        }
        if squares.len() == 1 && !candidates.contains(&anchor) {
            return None;
        }
        candidates.into_iter().find(|tile| {
            self.0
                .get(&coord(*tile))
                .and_then(|list| list.get(tile))
                .is_some_and(|pile| pile.items.values().any(|m| m.id == id))
        })
    }
    pub(super) fn original_bags(&self) -> impl Iterator<Item = i32> + '_ {
        self.0
            .values()
            .flat_map(|list| list.values())
            .flat_map(|pile| pile.items.values())
            .filter(|m| m.revision == 0 && m.item.bag.is_some())
            .map(|m| m.id)
    }
    pub(super) fn install(
        &mut self,
        xy: Coord,
        page: &terrain::StoragePage,
        materials: &BTreeMap<i32, Stored>,
    ) {
        for (tile, view) in &page.ground {
            let pile = self.0.get_mut(&xy).unwrap().get_mut(tile).unwrap();
            pile.view = view.clone();
            self.3.update(*tile, pile, materials);
            if pile
                .items
                .values()
                .any(|m| m.alarm.is_some_and(|(a, _)| a.enabled))
            {
                self.2.insert(*tile);
            } else {
                self.2.remove(tile);
            }
            if view.members.is_empty() && pile.slot.initial == 0 {
                self.1.insert(*tile);
            } else {
                self.1.remove(tile);
            }
        }
    }
    pub(super) fn reconcile(
        &self,
        p: &mut Peer,
        materials: &BTreeMap<i32, Stored>,
) -> GroundDelta {
        if self.0.is_empty() {
        return GroundDelta::default();
        }
        let tiles: Vec<_> = p
            .downloads
            .subscriptions()
            .filter_map(|xy| self.0.get(&xy))
            .flat_map(|list| list.keys().copied())
            .collect();
    self.stage_delta(p, &tiles, materials)
    }
    // Publish every removal first. Descending indices address the receiver's
    // actual object list, which may have been pinned several transfers ago.
    pub(super) fn publish(
        &self,
        p: &mut Peer,
        tiles: &[Tile],
    before: Option<usize>,
        materials: &BTreeMap<i32, Stored>,
    ) -> Vec<Vec<u8>> {
    let delta = self.stage_delta(p, tiles, materials);
    if p.overflow { return Vec::new(); }
    let at = before.unwrap_or(p.out.len());
    for (i, frame) in delta.removals.into_iter().enumerate() {
        p.out.insert(at + i, frame);
    }
    p.downloads.seen_ground.extend(delta.views);
    delta.later
}
pub(super) fn stage_delta(
    &self,
    p: &mut Peer,
    tiles: &[Tile],
    materials: &BTreeMap<i32, Stored>,
) -> GroundDelta {
    let mut delta = GroundDelta::default();
    if p.overflow { return delta; }
    let available = MAX_NOTIFICATIONS.saturating_sub(p.out.len());
    let mut visited = BTreeSet::new();
    let later = &mut delta.later;
        for &tile in tiles {
            let xy = coord(tile);
            if !p.downloads.ground_visible(xy) {
                continue;
            }
            let pile = &self.0[&xy][&tile];
            let prior = p.downloads.seen_ground.get(&tile).cloned();
        if prior.as_ref().is_some_and(|v| Arc::ptr_eq(v, &pile.view)) || !visited.insert(tile) {
                continue;
            }
            let seen = prior.as_ref().map_or(&[][..], |v| v.members.as_slice());
            for (index, member) in seen.iter().enumerate().rev() {
                if pile.view.members.contains(member) {
                    continue;
                }
            delta.removals.push(remove_frame(tile, i16::from(pile.slot.count) + index as i16));
            }
            for (index, item) in pile.items.values().enumerate() {
                if !seen.contains(&(item.id, item.revision)) {
                    later.push(item.add_frame(tile, i32::from(pile.slot.count) + index as i32));
                    continue;
                }
                // Fresh objects already contain their complete inventory.
                if let Some(pose) = item.pose
                    && prior.as_ref().and_then(|v| v.poses.get(&item.id)) != Some(&pose.values)
                {
                    later.push(pose.frame(tile, item.id));
                }
                if let Some((alarm, _)) = item.alarm {
                    let old = prior.as_ref().and_then(|v| v.alarms.get(&item.id)).copied();
                    if old != Some(alarm.pack()) {
                        let stop = old.and_then(definitions::Alarm::unpack).is_some_and(|a| {
                            a.since >= 0.
                                && alarm.since < 0.
                                && (a.hour, a.minute, a.enabled)
                                    == (alarm.hour, alarm.minute, alarm.enabled)
                        });
                        later.push(clocks::frame(tile, item.id, alarm, stop));
                    }
                }
                // Existing objects receive only the direct child changes.
                let Some(next) = pile.view.bags.get(&item.id) else {
                    continue;
                };
                let previous = &prior.as_ref().expect("retained root").bags[&item.id];
                let address = Address::GroundItem((tile.0, tile.1, tile.2 as i8), item.id);
                let gone: Vec<_> = previous
                    .iter()
                    .filter_map(|(id, since)| (next.get(id) != Some(since)).then_some(id))
                    .collect();
                if !gone.is_empty() {
                    let mut frame = crate::server::network_frame::PacketKind::RemoveInventoryItemFromContainer.start_packet();
                    address.write(&mut frame).expect("bound world container");
                    frame.extend((gone.len() as u16).to_be_bytes());
                    for id in gone {
                        frame.extend(id.to_be_bytes());
                    }
                delta.removals.push(frame);
                }
                let mut added = next
                    .iter()
                    .filter_map(|(id, since)| {
                        (previous.get(id) != Some(since)).then(|| materials[id].group.as_slice())
                    })
                    .peekable();
                if added.peek().is_some() {
                    let mut frame = crate::server::network_frame::PacketKind::AddInventoryItemToContainer.start_packet();
                    address.write(&mut frame).expect("bound world container");
                    groups::encode(&mut frame, added);
                    later.push(frame);
                }
            }
        if later.len() + delta.removals.len() > available {
            p.overflow = true;
            return GroundDelta::default();
        }
        delta.views.push((tile, pile.view.clone()));
        }
    delta
    }
}

impl Storage {
    pub(super) fn import_ground(
        &mut self,
        map: &Map,
        defs: &Definitions,
        budget: &mut usize,
    ) -> io::Result<()> {
        let mut animals = BTreeSet::new();
        let mut online = BTreeSet::new();
        for (tile, slot, bytes) in map.floor_sources() {
            if map.floor_slot(tile).is_none() {
                continue;
            }
            let Some((pile, items)) = Pile::source(slot, bytes, defs) else {
                continue;
            };
            for (id, item) in items {
                if defs.is_animal(&item.group[8..]) {
                    let a = defs
                        .describe(&item.group[8..])
                        .and_then(|s| s.animal)
                        .ok_or_else(invalid)?;
                    if a.item != id
                        || !animals.insert(a.animal_id)
                        || a.online >= 0 && !online.insert(a.online)
                    {
                        return Err(invalid());
                    }
                }
                *budget = budget
                    .checked_sub(2 * item.group.len() + 512)
                    .ok_or_else(invalid)?;
                factory::note_source(&mut self.source_ids, id);
                if self.materials.insert(id, item).is_some() {
                    return Err(invalid());
                }
            }
            if self
                .ground
                .0
                .entry(coord(tile))
                .or_default()
                .insert(tile, pile)
                .is_some()
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
    // A world-object removal names an index, so replaying it on re-entry
    // could remove an unrelated drop. Withdraw unsent deltas at the same
    // time as the subscription. A fresh download owns the next image.
    pub(in crate::server) fn prune_evicted(&self, p: &mut Peer) {
        let tile_of = |frame: &[u8]| -> Option<Tile> {
            let number = |b: &[u8]| Some(i32::from_be_bytes(b.get(..4)?.try_into().ok()?));
            match frame {
                [134, 0, 129, 1, 6, ..] if frame.len() >= 23 => {
                    let tail = &frame[frame.len() - 18..];
                    let tile = (number(tail)?, number(&tail[4..])?, number(&tail[8..])?);
                    self.ground.0.get(&coord(tile))?.get(&tile)?;
                    Some(tile)
                }
                [134, 0, 141 | 142, rest @ ..] if rest.len() >= 14 => {
                    Some((number(rest)?, number(&rest[4..])?, i32::from(rest[8] as i8)))
                }
                [134, 0, 132, rest @ ..] if rest.len() == 11 => {
                    let tile = (number(rest)?, number(&rest[4..])?, i32::from(rest[8] as i8));
                    let slot = u16::from_be_bytes([rest[9], rest[10]]);
                    let pile = self.ground.0.get(&coord(tile))?.get(&tile)?;
                    (slot >= u16::from(pile.slot.count)).then_some(tile)
                }
                [134, 0, 125 | 126 | 127 | 136, rest @ ..] => {
                    let mut body = rest;
                    let key = match Address::read(&mut body)? {
                        Address::Corpse(pos, index) => self.lookup_corpse(pos, index)?,
                        Address::GroundItem((x, y, z), _) => return Some((x, y, i32::from(z))),
                        Address::Floor((x, y, z), _) => return Some((x, y, i32::from(z))),
                        Address::Furniture(..) => self.lookup(rest.get(..14)?.try_into().ok()?)?,
                        _ => return None,
                    };
                    Some(self.site(key)?.tile)
                }
                [134, 0, 211, rest @ ..] => {
                    let key = self.lookup(&wire::overlay_target(rest)?)?;
                    Some(self.site(key)?.tile)
                }
                _ => None,
            }
        };
        p.out.retain(|frame| {
            tile_of(frame).is_none_or(|tile| p.downloads.received_chunk(coord(tile)))
        });
    }
    pub(in crate::server) fn reclaim_ground(&mut self, map: &mut Map) {
        let Ground(pages, empty, ..) = &mut self.ground;
        empty.retain(|&tile| {
            let xy = coord(tile);
            let list = pages.get_mut(&xy).expect("empty ground page");
            let pile = &list[&tile];
            if !map.release_floor(tile, pile.slot) {
                return true;
            }
            list.remove(&tile);
            if list.is_empty() {
                pages.remove(&xy);
            }
            false
        });
    }
    pub(super) fn restore_ground(
        &mut self,
        map: &mut Map,
        defs: &Definitions,
        c: &Controls,
        pages: &mut Pages,
    ) -> io::Result<()> {
        self.validate_floor_expiry(map, c)?;
        for pile in self
            .ground
            .0
            .values_mut()
            .flat_map(|list| list.values_mut())
        {
            // Original members have no location row until their first
            // transfer. A later drop has its own placement and serial.
            pile.items
                .retain(|_, member| c.get(member.item.control).is_none());
            for member in pile.items.values_mut() {
                if self.parents.contains_key(&member.id) {
                    return Err(invalid());
                }
                member.replace(self.materials.get(&member.id).ok_or_else(invalid)?);
                member.alarm = alarms::saved(defs, &member.item);
            }
        }
        for (key @ Control(kind, id, slot), value) in c.entries() {
            if kind == 23 && value <= -GROUND && value > -bags::PARENT {
                if c.get(placement(id)).is_none_or(|v| v <= 0) {
                    return Err(invalid());
                }
            }
            if kind != 43 && kind != 44 {
                continue;
            }
            let record = self.materials.get(&id).ok_or_else(invalid)?;
            let revision = c.revision(key);
            if slot != 0
                || value < 0
                || revision != c.revision(placement(id))
                || revision != c.revision(dropped(id))
                || revision > c.revision(record.control)
                || revision % 2 == 0 && value != 0
            {
                return Err(invalid());
            }
            if kind == 44 || revision % 2 == 0 {
                continue;
            }
            let position = c.get(dropped(id)).ok_or_else(invalid)?;
            let xy = position >> 32;
            // Preserve all original ground-level receipts. The unused
            // high bits above the placement serial hold a signed level.
            if value >> 58 != 0 || xy >> 30 != 0 {
                return Err(invalid());
            }
            let z = (((value >> 52) as i32 + 32) & 63) - 32;
            let tile = ((xy >> 15) as i32, (xy & 32767) as i32, z);
            let slot = map.floor_slot(tile).ok_or_else(invalid)?;
            let order = (value >> 20) as u32;
            let offset = [((value >> 10) & 1023) as u16, (value & 1023) as u16];
            let hour = f32::from_bits(position as u32);
            let member = Member {
                id,
                revision,
                alarm: alarms::saved(defs, record),
                pose: None,
                placement: Placement::New { offset, hour },
                fluid: defs
                    .floor_component(&record.group[8..])
                    .ok_or_else(invalid)?,
                item: record.clone(),
            };
            if order <= u32::from(slot.initial)
                || special(defs, record)
                || slot.initial != 0
                    && !self
                        .ground
                        .0
                        .get(&coord(tile))
                        .is_some_and(|p| p.contains_key(&tile))
                || offset.iter().any(|&v| v >= 1000)
                || !(0.0..=175_200_024.0).contains(&hour)
                || c.get(record.control) != Some(-location(tile))
                || self.parents.contains_key(&id)
                || c.get(Control(33, id, 0))
                    .is_some_and(|v| v & (1 << 20) != 0)
            {
                return Err(invalid());
            }
            let pile = self
                .ground
                .0
                .entry(coord(tile))
                .or_default()
                .entry(tile)
                .or_insert_with(|| Pile::new(slot));
            if pile.items.insert(order, member).is_some() || pile.items.len() > 127 {
                return Err(invalid());
            }
        }
        pose::recover(&mut self.ground, &self.materials, defs, c)?;
        for (&xy, list) in &self.ground.0 {
            map.prepare_surface(xy);
            for (&tile, pile) in list {
                pile.stage_pile(tile, pages).ok_or_else(invalid)?;
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Plan(BTreeMap<Tile, Pile>);
pub(super) fn reachable(w: &WorldHost<'_>, p: &Peer, here: Tile, tile: Tile) -> bool {
    if !w.permits_loot(p,tile) {return false}
    use crate::world::Direction::*;
    if here.2 != tile.2 || !p.downloads.ground_visible(coord(tile)) {
        return false;
    }
    // The player's own tile is always reachable: furniture occupying
    // it (e.g. a spawn square) must not block floor drops there.
    if here == tile {
        return true;
    }
    if w.app.world().occupied(tile) {
        return false;
    }
    let edge = |a: Tile, b: Tile| {
        let dir = match (b.0 - a.0, b.1 - a.1) {
            (-1, 0) => West,
            (1, 0) => East,
            (0, -1) => North,
            (0, 1) => South,
            _ => return false,
        };
        w.app.world().crossing_open(a.0, a.1, a.2, dir) == Some(true)
            && w.app.world().crossing_open(b.0, b.1, b.2, dir.opposite()) == Some(true)
    };
    if here.0.abs_diff(tile.0) == 1 && here.1.abs_diff(tile.1) == 1 {
        // Never reach through a diagonal corner or across an unloaded face.
        [(here.0, tile.1, tile.2), (tile.0, here.1, tile.2)]
            .into_iter()
            .all(|side| {
                w.map.floor_slot(side).is_some()
                    && p.downloads.ground_visible(coord(side))
                    && edge(here, side)
                    && edge(side, tile)
            })
    } else {
        edge(here, tile)
    }
}
fn choose_drop(
    w: &WorldHost<'_>,
    p: &Peer,
    here: Tile,
    id: i32,
    prior: Option<Tile>,
    reserved: &BTreeSet<Tile>,
    displaced: &BTreeMap<Tile, (transfer::Space, u64)>,
    extra: &mut BTreeMap<Tile, transfer::Space>,
) -> Option<Tile> {
    let weight = w.storage.materials.get(&id)?.weight();
    let nearby = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (here.0 + dx, here.1 + dy, here.2)));
    for tile in std::iter::once(here).chain(nearby.filter(|&t| t != here)) {
        // A competing drop can finish while this one is queued. Keep the
        // accepted square even if a higher-priority candidate is free now.
        if prior.is_some_and(|expected| tile != expected) {
            continue;
        }
        let Some(slot) = w.map.floor_slot(tile) else {
            continue;
        };
        if reserved.contains(&tile) || !reachable(w, p, here, tile) {
            continue;
        }
        let pile = w
            .storage
            .ground
            .0
            .get(&coord(tile))
            .and_then(|list| list.get(&tile));
        if slot.initial != 0 && pile.is_none() {
            continue;
        }
        let added = extra.entry(tile).or_default();
        let used = pile.map_or(0, Pile::mass);
        let (vacated, inserted) = displaced.get(&tile).copied().unwrap_or_default();
        let projected = (used + added.weight + inserted).checked_sub(vacated.weight)?;
        if usize::from(slot.count) + pile.map_or(0, |p| p.items.len()) + added.count
            >= 128 + vacated.count
            || !floor_has_room(projected, weight)
        {
            continue;
        }
        added.count += 1;
        added.weight += weight;
        return Some(tile);
    }
    eprintln!(
        "choose_drop: no candidate here={here:?} slot_here={} reachable_here={} reserved_here={}",
        w.map.floor_slot(here).is_some(),
        reachable(w, p, here, here),
        reserved.contains(&here),
    );
    None
}
impl Plan {
    fn bind_tile(&mut self, w: &WorldHost<'_>, p: &Peer, tile: Tile) -> Option<()> {
        let Some(slot) = w.map.floor_slot(tile) else {
            eprintln!("Ground bind denied: tile={tile:?} reason=no_floor_slot");
            return None;
        };
        if let std::collections::btree_map::Entry::Vacant(entry) = self.0.entry(tile) {
            let current = w
                .storage
                .ground
                .0
                .get(&coord(tile))
                .and_then(|list| list.get(&tile));
            let seen = p.downloads.seen_ground.get(&tile);
            let pile = match (current, seen) {
                (Some(pile), Some(view)) if Arc::ptr_eq(view, &pile.view) => pile.clone(),
                (None, None) if slot.initial == 0 => Pile::new(slot),
                _ => {
                    eprintln!("Ground bind denied: tile={tile:?} reason=pile_view_mismatch initial={} current={} seen={} same_view={}",
                        slot.initial, current.is_some(), seen.is_some(),
                        current.zip(seen).is_some_and(|(pile, view)| Arc::ptr_eq(view, &pile.view)));
                    return None;
                }
            };
            entry.insert(pile);
        }
        Some(())
    }
    pub(super) fn bind(
        &mut self,
        w: &WorldHost<'_>,
        p: &Peer,
        batch: &Batch,
        reserved: &BTreeSet<Tile>,
        q: &mut transfer::Quote,
    ) -> Option<()> {
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        // A child removed from a bag and put next to it on the floor
        // consumes one object slot but does not increase the tile load.
        // Include all fixed endpoints even if a later leg frees the space.
        let mut displaced = BTreeMap::<Tile, (transfer::Space, u64)>::new();
        let mut sources = BTreeMap::new();
        for leg in &batch.legs {
            if let Some(anchor) = leg.source_floor {
                let tile = if let Some(squares) = batch.floor_views.get(&leg.item) {
                    w.storage
                        .ground
                        .find_floor_item(w, p, anchor, leg.item, squares)?
                } else {
                    // A bag addressed by its own positive ID resolves to its
                    // contents. Only the sentinel can take that world root.
                    if !leg.world_pickup && w.storage.materials.get(&leg.item)?.bag.is_some() {
                        return None;
                    }
                    anchor
                };
                sources.insert(leg.item, tile);
            }
            if let Some(tile) = leg.source_world.or_else(|| sources.get(&leg.item).copied()) {
                let space = &mut displaced.entry(tile).or_default().0;
                space.weight += w.storage.materials.get(&leg.item)?.weight();
                space.count += usize::from(leg.source_floor.is_some());
            }
            if let Some(tile) = leg.dest_world {
                displaced.entry(tile).or_default().1 +=
                    w.storage.materials.get(&leg.item)?.weight();
            }
        }
        // A deposit into a bag already on the ground has its own strict
        // floor ceiling. The oversized exception belongs only to a direct
        // drop. A move between two bags on one tile adds no new mass.
        for (&tile, &(vacated, inserted)) in &displaced {
            if inserted != 0 {
                let pile = w.storage.ground.0.get(&coord(tile))?.get(&tile)?;
                if pile.mass().checked_sub(vacated.weight)? + inserted > CAPACITY {
                    return None;
                }
            }
        }
        let mut extra = BTreeMap::new();
        for leg in &batch.legs {
            let direct = sources.get(&leg.item).copied().or(leg.dest_floor);
            if direct.is_none() && leg.source_world.is_none() && leg.dest_world.is_none() {
                continue;
            }
            let (id, pos, _) = w.viewer(p)?;
            let here = pos.tile();
            if !w.app.can_access(&admission, id.owner, here) {
                eprintln!("Ground denied: reason=binding here={here:?}");
                return None;
            }
            if !p.downloads.ground_visible(coord(here)) {
                eprintln!("Ground denied: reason=ground_not_visible here={here:?}");
                return None;
            }
            for (bag, square) in [
                (leg.source_bag, leg.source_world),
                (leg.dest_bag, leg.dest_world),
            ] {
                let Some(tile) = square else { continue };
                let root = bag?;
                if reserved.contains(&tile) || !reachable(w, p, here, tile) {
                    return None;
                }
                self.bind_tile(w, p, tile)?;
                let member = self.0[&tile].items.values().find(|m| m.id == root)?;
                if member.item.bag.is_none()
                    || w.storage.parents.contains_key(&root)
                    || w.controls.get(member.item.control)
                        != (member.revision != 0).then_some(-location(tile))
                {
                    return None;
                }
                if q.world_bags.insert(root, tile).is_none() {
                    for key in [placement(root), dropped(root), Control(73, root, 0)] {
                        q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
                    }
                }
            }
            let Some(tile) = direct else { continue };
            let tile = if leg.dest_floor.is_some() {
                if tile != here {
                    eprintln!(
                        "Ground denied: reason=drop_tile_mismatch dest={tile:?} here={here:?}"
                    );
                    return None;
                }
                match choose_drop(
                    w,
                    p,
                    here,
                    leg.item,
                    q.floor_claims.get(&leg.item).copied(),
                    reserved,
                    &displaced,
                    &mut extra,
                ) {
                    Some(t) => t,
                    None => {
                        eprintln!("Ground denied: reason=choose_drop here={here:?}");
                        return None;
                    }
                }
            } else {
                if reserved.contains(&tile) || !reachable(w, p, here, tile) {
                    eprintln!("Ground denied: reason=unreachable tile={tile:?} here={here:?}");
                    return None;
                }
                tile
            };
            q.floor_claims.insert(leg.item, tile);
            self.bind_tile(w, p, tile)?;
            for key in [
                placement(leg.item),
                dropped(leg.item),
                Control(73, leg.item, 0),
            ] {
                q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
            }
        }
        Some(())
    }
    pub(super) fn replace_bag(&mut self, tile: Tile, root: i32, item: &Stored) -> Option<()> {
        let pile = self.0.get_mut(&tile)?;
        let member = pile.items.values_mut().find(|m| m.id == root)?;
        member.replace(item);
        Some(())
    }
    pub(super) fn take(
        &mut self,
        tile: Tile,
        id: i32,
        edits: &mut BTreeMap<Control, i64>,
    ) -> Option<Stored> {
        let pile = self.0.get_mut(&tile)?;
        let order = pile
            .items
            .iter()
            .find_map(|(&n, m)| (m.id == id).then_some(n))?;
        let member = pile.items.remove(&order)?;
        if let Some(pose) = member.pose {
            pose.retire(id, edits);
        }
        if member.revision != 0 {
            edits.insert(placement(id), 0);
            edits.insert(dropped(id), 0);
        }
        Some(member.item)
    }
    pub(super) fn put(
        &mut self,
        w: &WorldHost<'_>,
        tile: Tile,
        id: i32,
        item: &Stored,
        edits: &mut BTreeMap<Control, i64>,
    ) -> Option<i64> {
        if item.control.0 != 23
            || special(&w.pack.items, item)
            || w.controls.get(placement(id)).unwrap_or(0) != 0
        {
            return None;
        }
        let pile = self.0.get_mut(&tile)?;
        let order = pile
            .items
            .keys()
            .next_back()
            .copied()
            .unwrap_or(u32::from(pile.slot.initial))
            .max(u32::from(pile.slot.initial))
            .checked_add(1)?;
        let mut rng = loot::Random::new();
        let offset = [rng.below(1000).ok()? as u16, rng.below(1000).ok()? as u16];
        let hour = w.clock.food_time().1;
        let revision = w.controls.revision(placement(id)).checked_add(1)?;
        let pose = pose::Pose::drop_pose(w, item, offset, &mut rng);
        if let Some(pose) = pose {
            pose.stage(id, revision, edits)?;
        } else if w.controls.get(Control(73, id, 0)).is_some() {
            return None;
        }
        let flags = ((i64::from(tile.2) & 63) << 52)
            | (i64::from(order) << 20)
            | (i64::from(offset[0]) << 10)
            | i64::from(offset[1]);
        edits.insert(placement(id), flags);
        edits.insert(
            dropped(id),
            (((location(tile) - GROUND) & 0x3fff_ffff) << 32) | i64::from(hour.to_bits()),
        );
        pile.items.insert(
            order,
            Member {
                id,
                revision,
                pose,
                alarm: alarms::saved(&w.pack.items, item),
                placement: Placement::New { offset, hour },
                fluid: w.pack.items.floor_component(&item.group[8..])?,
                item: item.clone(),
            },
        );
        Some(location(tile))
    }
    pub(super) fn stage(&self, pages: &mut Pages) -> Option<()> {
        for (&tile, pile) in &self.0 {
            pile.stage_pile(tile, pages)?;
        }
        Some(())
    }
    pub(super) fn apply(self, ground: &mut Ground) -> Vec<Tile> {
        self.0
            .into_iter()
            .map(|(tile, pile)| {
                ground.0.entry(coord(tile)).or_default().insert(tile, pile);
                tile
            })
            .collect()
    }
}
