//! Packet 142 changes the placement of an existing ground object. The
//! class-6 envelope carries the offsets and its contained item carries the
//! rotation. Neither the item location nor the square's slot changes.
use super::*;

const ROTATION: u32 = 1 << 30;

fn key(id: i32, slot: i32) -> Control {
    Control(73, id, slot)
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub(super) values: [u32; 6],
    flags_at: usize,
    end: usize,
    flags: u32,
}
impl Pose {
    pub(super) fn bind(defs: &Definitions, item: &Stored, values: [u32; 6]) -> Option<Self> {
        for (i, word) in values.iter().enumerate() {
            let max = if i < 3 { 1. } else { 360. };
            if *word > f32::to_bits(max) {
                return None;
            }
        }
        let data = item.group.get(8..)?;
        let (flags_at, end, flags) = defs.ground_header(data)?;
        let fields = flags_at + 4 * usize::from(data[7] & 64 != 0);
        if end < fields + 12 * usize::from(flags & ROTATION != 0) {
            return None;
        }
        Some(Self {
            values,
            flags_at,
            end,
            flags,
        })
    }
    pub(super) fn drop_pose(
        w: &WorldHost<'_>,
        item: &Stored,
        offset: [u16; 2],
        rng: &mut loot::Random,
    ) -> Option<Self> {
        let [x, y] = offset.map(|v| (f32::from(v) / 1000.).to_bits());
        let mut pose = Self::bind(&w.pack.items, item, [x, y, 0, 0, 0, 0])?;
        // An ordinary drop resets X and Y and reuses an assigned yaw.
        let id = item.control.1;
        pose.values[5] = if let Some(word) = w.controls.get(key(id, 3)) {
            word as u32
        } else if pose.flags & ROTATION != 0 {
            let end = pose.end + 8;
            let z = u32::from_be_bytes(item.group[end - 4..end].try_into().ok()?);
            if z <= 360f32.to_bits() {
                z
            } else {
                (rng.below(360).ok()? as f32).to_bits()
            }
        } else {
            (rng.below(360).ok()? as f32).to_bits()
        };
        Some(pose)
    }
    // Keep the portable image unchanged. The existing flags and subclass
    // payload are copied intact around the new or replaced rotation triplet.
    pub(super) fn project(&self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 16);
        out.extend(&data[..self.flags_at]);
        out[7] |= 64;
        out.extend((self.flags | ROTATION).to_be_bytes());
        let start = self.flags_at + 4 * usize::from(data[7] & 64 != 0);
        let stop = self.end - 12 * usize::from(self.flags & ROTATION != 0);
        out.extend(&data[start..stop]);
        for value in &self.values[3..] {
            out.extend(value.to_be_bytes());
        }
        out.extend(&data[self.end..]);
        out
    }
    fn edits(self, id: i32, occurrence: i64) -> [(Control, i64); 4] {
        let [x, y, z, rx, ry, rz] = self.values;
        let pair = |hi, lo| (i64::from(hi) << 32) | i64::from(lo);
        [
            (key(id, 0), occurrence),
            (key(id, 1), pair(x, y)),
            (key(id, 2), pair(z, rx)),
            (key(id, 3), pair(ry, rz)),
        ]
    }
    pub(super) fn stage(
        self,
        id: i32,
        revision: i64,
        edits: &mut BTreeMap<Control, i64>,
    ) -> Option<()> {
        edits.extend(self.edits(id, revision.checked_add(1)?));
        Some(())
    }
    pub(super) fn retire(mut self, id: i32, edits: &mut BTreeMap<Control, i64>) {
        self.values[..5].fill(0);
        edits.extend(self.edits(id, 0));
    }
    pub(super) fn frame(self, (x, y, z): Tile, id: i32) -> Vec<u8> {
        let mut packet = crate::server::network_frame::PacketKind::SyncExtendedPlacement.start_packet();
        packet.extend(x.to_be_bytes());
        packet.extend(y.to_be_bytes());
        packet.push(z as i8 as u8);
        packet.extend(id.to_be_bytes());
        for value in self.values {
            packet.extend(value.to_be_bytes());
        }
        packet
    }
}

pub(super) fn recover(
    ground: &mut Ground,
    materials: &BTreeMap<i32, Stored>,
    defs: &Definitions,
    controls: &Controls,
) -> io::Result<()> {
    let mut active = BTreeMap::new();
    for (k @ Control(kind, id, slot), occurrence) in controls.entries() {
        if kind != 73 {
            continue;
        }
        if !(0..=3).contains(&slot) || controls.revision(k) != controls.revision(key(id, 0)) {
            return Err(invalid());
        }
        if slot != 0 {
            continue;
        }
        let item = materials.get(&id).ok_or_else(invalid)?;
        let mut values = [0; 6];
        for (i, pair) in values.chunks_exact_mut(2).enumerate() {
            let n = controls.get(key(id, i as i32 + 1)).ok_or_else(invalid)?;
            pair[0] = (n >> 32) as u32;
            pair[1] = n as u32;
        }
        if occurrence == 0 {
            if controls.get(item.control).is_none()
                || controls.revision(k) < 2
                || controls.revision(placement(id)) % 2 != 0
                || values[..5] != [0; 5]
                || values[5] > 360f32.to_bits()
            {
                return Err(invalid());
            }
            continue;
        }
        let pose = Pose::bind(defs, item, values).ok_or_else(invalid)?;
        active.insert(id, (occurrence, pose));
    }
    for pile in ground.0.values_mut().flat_map(|p| p.values_mut()) {
        for member in pile.items.values_mut() {
            if let Some((occurrence, pose)) = active.remove(&member.id) {
                if member.revision.checked_add(1) != Some(occurrence) {
                    return Err(invalid());
                }
                member.pose = Some(pose);
            }
        }
    }
    if !active.is_empty() {
        return Err(invalid());
    }
    Ok(())
}

fn request(mut body: &[u8]) -> Option<(Tile, i32, [u32; 6])> {
    let x = stock::int(&mut body)? as i32;
    let y = stock::int(&mut body)? as i32;
    let (&z, mut body) = body.split_first()?;
    let id = i32::try_from(stock::int(&mut body)?).ok()?;
    let mut pose = [0; 6];
    for (i, slot) in pose.iter_mut().enumerate() {
        let f = f32::from_bits(stock::int(&mut body)?);
        if !f.is_finite() {
            return None;
        }
        let max = if i < 3 { 1. } else { 360. };
        *slot = if f <= 0. { 0 } else { f.min(max).to_bits() };
    }
    (id > 0 && body.is_empty()).then_some(((x, y, i32::from(z as i8)), id, pose))
}

impl Host<'_> {
    pub(in crate::server) fn extended_placement(
        &mut self,
        i: usize,
        input: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some((tile, id, values)) = request(input) else {
            return Ok(false);
        };
        let peer = &self.live[i];
        let w = &mut self.world;
        let Some((who, pos, _)) = w.viewer(peer) else {
            return Ok(false);
        };
        let Phase::Active { admission, .. } = peer.phase else {
            return Ok(false);
        };
        let here = pos.tile();
        let xy = coord(tile);
        if w.inventory.is_some()
            || peer.overflow
            || self.trade.active_for(peer.link)
            || self.fleet.occupied(peer.link).is_some()
            || peer.transactions.busy()
            || self
                .survival
                .summary(who.owner)
                .is_none_or(|(_, hp)| hp <= 0.)
            || !w.app.can_access(&admission, who.owner, here)
            || !peer.downloads.ground_visible(coord(here))
            || here.0.abs_diff(tile.0) > 1
            || here.1.abs_diff(tile.1) > 1
            || !reachable(w, peer, here, tile)
            || self
                .live
                .iter()
                .any(|p| p.transactions.reserves_floor(tile))
            || peer
                .out
                .iter()
                .any(|f| matches!(f.as_slice(), [134, 0, 129 | 132 | 142, ..]))
        {
            return Ok(true);
        }
        let Some(pile) = w.storage.ground.0.get(&xy).and_then(|p| p.get(&tile)) else {
            return Ok(true);
        };
        if !peer
            .downloads
            .seen_ground
            .get(&tile)
            .is_some_and(|seen| Arc::ptr_eq(seen, &pile.view))
            || ms < peer.placement_until
        {
            return Ok(true);
        }
        let mut pile = pile.clone();
        let Some(item) = pile.items.values_mut().find(|m| m.id == id) else {
            return Ok(true);
        };
        if w.controls.get(item.item.control) != (item.revision != 0).then_some(-location(tile))
            || w.storage.parents.contains_key(&id)
            || w.storage
                .materials
                .get(&id)
                .is_none_or(|s| s.group != item.item.group)
        {
            return Err(invalid());
        }
        let Some(pose) = Pose::bind(&w.pack.items, &item.item, values) else {
            return Ok(true);
        };
        self.live[i].placement_until = ms.saturating_add(100);
        if item.pose.is_some_and(|p| p.values == values) {
            return Ok(true);
        }
        item.pose = Some(pose);
        let edits = pose.edits(id, item.revision.checked_add(1).ok_or_else(invalid)?);
        let mut pages = Pages::new();
        pile.stage_pile(tile, &mut pages).ok_or_else(invalid)?;
        let page = pages.remove(&xy).ok_or_else(invalid)?;
        if !w.map.storage_fits(xy, &page) || !w.controls.try_set_many(w.app.store(), &edits)? {
            return Ok(true);
        }
        w.storage
            .ground
            .0
            .get_mut(&xy)
            .expect("visible pile")
            .insert(tile, pile);
        w.storage.install_page(&mut w.map, xy, page);
        for (index, peer) in self.live.iter_mut().enumerate() {
            if peer.active().is_none() {
                continue;
            }
            let updates = w
                .storage
                .ground
                .publish(peer, &[tile], None, &w.storage.materials);
            for packet in updates {
                // The sender already applied its own unmodified placement.
                if index != i || packet[3..] != *input {
                    peer.notify(packet);
                }
            }
        }
        Ok(true)
    }
}
