//! A human body's gear tables refer to positions in the uncompressed
//! container list. Preserve the appearance payload and names, rebasing
//! references to remaining members after each complete transaction.
use super::*;

struct Link {
    offset: usize,
    item: Option<i32>,
}
pub(super) struct Body {
    pub(super) initial_looted: bool,
    pub(super) skeleton: bool,
    // Include opaque groups in the saved index space. They cannot move.
    order: Vec<(i32, bool)>,
    links: Vec<Link>,
}
impl Body {
    pub(super) fn linked(&self, id: i32) -> bool {
        self.links.iter().any(|link| link.item == Some(id))
    }
    pub(super) fn original_bags(
        &self,
        w: &WorldHost<'_>,
        picker: &loot::Picker,
        site: &BoxSite,
    ) -> Option<Vec<loot::OriginalBag>> {
        let mut bags = Vec::new();
        if !self.skeleton {
            // Preserve the original uncompressed order for RNG and events.
            for &(id, _) in &self.order {
                let item = site.items.get(&id)?;
                if let Some(registry) = item.bag_table(picker, &w.pack.items) {
                    bags.push(item.original_bag(w, registry)?);
                }
            }
        }
        Some(bags)
    }
    fn bind_links(site: &BoxSite, bytes: &[u8], end: usize, skeleton: bool) -> Option<Self> {
        let mut saved = bytes.get(site.range.start + 3..site.range.end)?;
        let mut order = Vec::new();
        // The directory and material decoder have checked the ranges and
        // uniqueness of all physical IDs, including compressed copies.
        for _ in 0..site.original_groups {
            let run = groups::read_run(&mut saved, 4096 - order.len())?;
            for id in run.ids() {
                order.push((id, site.items.contains_key(&id)));
            }
        }
        if saved.len() != 1 {
            return None;
        }
        let mut at = site.range.end - 1;
        let initial_looted = *bytes.get(at)? != 0;
        at += 5; // looted and capacity
        let mut links = Vec::new();
        for _ in 0..2 {
            let count = *bytes.get(at)?;
            if count > 127 {
                return None;
            }
            at += 1;
            for _ in 0..count {
                let name = u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize;
                at += 2 + name;
                let index = i16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?);
                if index != -1 {
                    let id = order.get(usize::try_from(index).ok()?)?.0;
                    links.push(Link {
                        offset: at,
                        item: Some(id),
                    });
                }
                at += 2;
            }
        }
        (at == end).then_some(Self {
            initial_looted,
            skeleton,
            order,
            links,
        })
    }
    pub(super) fn restore_links(&mut self, source: &BTreeMap<i32, Stored>, c: &Controls) {
        // Once the original wearer loses an item, depositing the same ID
        // back into the container must not automatically equip it again.
        let moved = |id: &i32| {
            source
                .get(id)
                .is_some_and(|item| c.get(item.control).is_some())
        };
        for link in &mut self.links {
            if link.item.as_ref().is_some_and(moved) {
                link.item = None;
            }
        }
    }
    pub(super) fn retire_links(
        &mut self,
        prior: &BTreeMap<i32, Stored>,
        next: &BTreeMap<i32, Stored>,
    ) {
        for link in &mut self.links {
            if link
                .item
                .is_some_and(|id| prior.contains_key(&id) && !next.contains_key(&id))
            {
                link.item = None;
            }
        }
    }
    pub(super) fn project_links(
        &self,
        page: &mut terrain::StoragePage,
        items: &BTreeMap<i32, Stored>,
        writable: bool,
    ) {
        if self.links.is_empty() {
            return;
        }
        let order: Vec<_> = if writable {
            items.keys().copied().collect()
        } else {
            self.order
                .iter()
                .filter_map(|&(id, managed)| (!managed || items.contains_key(&id)).then_some(id))
                .collect()
        };
        for link in &self.links {
            let index = link
                .item
                .and_then(|id| order.iter().position(|&item| item == id))
                .map_or(-1, |n| n as i16);
            page.edits
                .insert(link.offset, (link.offset + 2, index.to_be_bytes().to_vec()));
        }
    }
}
impl BoxSite {
    pub(super) fn attach_corpse(
        &mut self,
        bytes: &[u8],
        end: usize,
        skeleton: bool,
        pack: &Prepared,
    ) -> Option<usize> {
        let gear = Body::bind_links(self, bytes, end, skeleton)?;
        // There is no network address for a bag inside a corpse. A
        // remove/add replacement of an equipped bag would also detach
        // it on the client. Keep these sources immutable.
        if self.distribution.is_some()
            && (!self.writable()
                || !skeleton
                    && gear.links.iter().any(|link| {
                        link.item
                            .and_then(|id| self.items.get(&id))
                            .is_some_and(|item| {
                                pack.picker
                                    .as_ref()
                                    .is_some_and(|p| item.bag_table(p, &pack.items).is_some())
                            })
                    }))
        {
            return None;
        }
        let metadata = gear.order.len() * 16 + gear.links.len() * 32 + 256;
        self.corpse = Some(gear);
        Some(metadata)
    }
}
impl Storage {
    pub(super) fn import_corpses<'a>(
        &mut self,
        map: &'a Map,
        pack: &Prepared,
        budget: &mut usize,
        pending: &mut Vec<expanded::Candidate<'a>>,
    ) -> io::Result<()> {
        let faces = map.storage_faces();
        for (tile, body, bytes) in map.corpses() {
            let large = expanded::large_source(bytes, body.start);
            if large && pack.picker.is_none() {
                continue;
            }
            let distribution = if bytes[body.start] == 0 {
                let Some(picker) = &pack.picker else {
                    continue;
                };
                let intensity = if body.skeleton {
                    0
                } else {
                    if !picker.corpse_kind(body.kind) {
                        continue;
                    }
                    let Some(intensity) =
                        pack.room_geometry.loot_intensity((tile.0 / 8, tile.1 / 8))
                    else {
                        continue;
                    };
                    intensity
                };
                Some(loot::Site {
                    tile,
                    room: map.furniture_room(tile),
                    kind: body.kind,
                    intensity,
                })
            } else {
                None
            };
            if !(0..32768).contains(&tile.0)
                || !(0..32768).contains(&tile.1)
                || self.sites.len() > usize::from(u16::MAX - FIRST)
            {
                if large {
                    continue;
                }
                return Err(invalid());
            }
            let mut site = BoxSite {
                tile,
                slot: body.index,
                compartment: 0,
                range: body.start..body.end,
                original_groups: 0,
                sources: Vec::new(),
                capacity: body.capacity,
                clothing_rack: false,
                faces: faces(tile),
                items: BTreeMap::new(),
                looted: false,
                distribution,
                rolled: false,
                view: Arc::default(),
                zone: None,
                sprite_id: None,
                overlay: None,
                corpse: None,
                vehicle: None,
            };
            if large {
                pending.push(expanded::Candidate {
                    bytes,
                    site,
                    source: expanded::Source::Body {
                        end: body.equipment_end,
                        skeleton: body.skeleton,
                    },
                });
                continue;
            }
            let mut nested = BTreeMap::new();
            if site.populated()
                && site
                    .import(
                        &bytes[body.start..body.end],
                        &pack.items,
                        None,
                        &mut self.source_ids,
                        &mut nested,
                    )
                    .is_none()
            {
                continue;
            }
            let Some(metadata) = site.attach_corpse(bytes, body.equipment_end, body.skeleton, pack)
            else {
                continue;
            };
            *budget = budget.checked_sub(metadata).ok_or_else(invalid)?;
            for (id, item) in nested {
                *budget = budget
                    .checked_sub(item.group.len() + 384)
                    .ok_or_else(invalid)?;
                if self.materials.insert(id, item).is_some() {
                    return Err(invalid());
                }
            }
            for item in site.items.values() {
                *budget = budget
                    .checked_sub(2 * item.group.len() + 256)
                    .ok_or_else(invalid)?;
            }
            self.sites.push(site);
        }
        Ok(())
    }
    pub(in crate::server::inventory) fn lookup_corpse(
        &self,
        (x, y, z): (i32, i32, i8),
        index: i16,
    ) -> Option<u16> {
        self.corpses
            .get(&((x, y, i32::from(z)), u8::try_from(index).ok()?))
            .copied()
    }
}
