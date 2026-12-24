//! Admit larger original site images after the existing directory is bound.
//! A newly readable group must not move the creation cursor, claim an old
//! item's ID or crowd an earlier source out of its metadata budget.
use super::*;

pub(super) fn large_source(bytes: &[u8], at: usize) -> bool {
    // The raw cursor already checked the explored byte and group directory.
    u16::from_be_bytes([bytes[at + 1], bytes[at + 2]]) > 128
}

pub(super) struct Furniture {
    pub kind: &'static str,
    pub sprite: Option<(u32, terrain::StorageSprite)>,
}

pub(super) enum Source {
    Furniture(Furniture),
    Body { end: usize, skeleton: bool },
}

pub(super) struct Candidate<'a> {
    pub bytes: &'a [u8],
    pub site: BoxSite,
    pub source: Source,
}

impl Storage {
    pub(super) fn bind_furniture(
        &mut self,
        mut site: BoxSite,
        source: Furniture,
        bytes: &[u8],
        pack: &Prepared,
        map: &Map,
        factor: f32,
    ) {
        let Furniture { kind, sprite } = source;
        let tile = site.tile;
        let initial = (bytes[site.range.start] != 0, bytes[site.range.end - 1] != 0);
        // Opaque groups retain their original offsets. Neither their weight
        // nor the overlay resulting from adding another item is known.
        if !site.writable() {
            site.distribution = None;
        } else if let Some(picker) = &pack.picker
            && let Some((sprite, slot)) = sprite
        {
            let room = map.furniture_room(tile);
            let name = room.and_then(|id| pack.room_geometry.room_name(id));
            if room.is_none() || name.is_some() {
                site.overlay = picker
                    .overlay_style(sprite, name, tile)
                    .map(|style| (slot, style));
            }
        }
        if site.distribution.is_some()
            && let Some(picker) = &pack.picker
            && picker.respawn().is_some()
            && let Some((zone, seen, built)) = picker.respawn_zone(tile)
        {
            site.zone = Some(zone);
            self.respawn.zones.insert(zone, (seen, built));
        }
        if matches!(kind, "fridge" | "freezer") {
            if crate::server::power::touches((tile.0 / 8, tile.1 / 8)) {
                let Control(_, xy, slot) = site.marker();
                self.cold_power
                    .insert(Control(82, xy, slot), site.location());
            }
            self.cooling.insert(
                site.location(),
                cold::Unit {
                    tile,
                    freezer: kind == "freezer",
                    factor,
                    intervals: Vec::new(),
                    initial,
                },
            );
        } else if matches!(kind, "stove" | "microwave") {
            self.cookers.insert(site.marker(), kind == "microwave");
        }
        if pack.items.cooling.is_some() && initial.0 {
            self.food_sources.insert(site.location(), initial.1);
        }
        self.sites.push(site);
    }

    pub(super) fn import_expanded(
        &mut self,
        mut pending: Vec<Candidate<'_>>,
        pack: &Prepared,
        map: &Map,
        factor: f32,
        mut budget: usize,
    ) {
        if pending.is_empty() {
            return;
        }
        pending.sort_unstable_by_key(|p| {
            let s = &p.site;
            (
                matches!(p.source, Source::Body { .. }),
                s.tile,
                s.slot,
                s.compartment,
            )
        });
        // Nested members and floor items are already in materials. Direct
        // originals join them only when the final site keys are assigned.
        let mut roots: BTreeSet<_> = self
            .sites
            .iter()
            .flat_map(|s| s.items.keys().copied())
            .collect();
        let defs = &pack.items;
        let home = defs
            .home_history()
            .and_then(|_| defs.registry("Base.VHS_Home"))
            .map(u16::to_be_bytes);
        for Candidate {
            bytes,
            mut site,
            source,
        } in pending
        {
            if self.sites.len() > usize::from(u16::MAX - FIRST)
                || budget < 129 * (2 * groups::MIN_GROUP + 256)
            {
                break;
            }
            let mut nested = BTreeMap::new();
            let mut reserved = BTreeSet::new();
            let range = site.range.clone();
            if site
                .import(&bytes[range], defs, None, &mut reserved, &mut nested)
                .is_none()
                || !reserved.is_empty()
                || !site.writable()
                || !site.fits(0)
            {
                continue;
            }
            // Never reinterpret a preexisting one-time recording or change
            // the authenticated history used for subsequent loot selection.
            if site.items.iter().chain(&nested).any(|(id, item)| {
                roots.contains(id)
                    || self.materials.contains_key(id)
                    || home.is_some_and(|code| item.group[8..].starts_with(&code))
            }) {
                continue;
            }
            let mut charge = site
                .items
                .values()
                .map(|i| 2 * i.group.len() + 256)
                .sum::<usize>()
                + nested.values().map(|i| i.group.len() + 384).sum::<usize>();
            if let Source::Body { end, skeleton } = &source {
                let Some(metadata) = site.attach_corpse(bytes, *end, *skeleton, pack) else {
                    continue;
                };
                charge += metadata;
            }
            let Some(left) = budget.checked_sub(charge) else {
                continue;
            };
            budget = left;
            roots.extend(site.items.keys().copied());
            self.materials.extend(nested);
            match source {
                Source::Body { .. } => self.sites.push(site),
                Source::Furniture(spec) => {
                    self.bind_furniture(site, spec, bytes, pack, map, factor)
                }
            }
        }
    }
}
