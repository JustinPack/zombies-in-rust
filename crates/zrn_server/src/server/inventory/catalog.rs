//! Audited directory for the private PZCHNK02 bake. The file has no
//! embedded object index. Never search for strings to infer boundaries.
use super::*;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

pub(super) type Coord = (i32, i32);
#[derive(Clone, Copy)]
pub(super) struct Entry {
    // Stable database key, not the object's position in this slice.
    pub key: u16,
    xy: Coord,
    object: i16,
    pub access: (i32, i32, i32),
    sprite: u32,
    name: &'static str,
    capacity: u32,
    // Vanilla registry ID, identical count, unit weight in thousandths.
    groups: &'static [(u16, u32, u32)],
}
pub(super) const DIRECTORY: &[Entry] = &[
    Entry {
        key: 0,
        xy: (10770, 10269),
        object: 2,
        access: (10770, 10270, 0),
        sprite: 0x7c09,
        name: "dresser",
        capacity: 20,
        groups: &[(3006, 1, 500), (3012, 1, 100), (3188, 1, 100)],
    },
    Entry {
        key: 1,
        xy: (10773, 10269),
        object: 2,
        access: (10773, 10270, 0),
        sprite: 0x7c3b,
        name: "wardrobe",
        capacity: 25,
        groups: &[(583, 1, 1000), (1293, 1, 200)],
    },
    Entry {
        key: 2,
        xy: (10770, 10274),
        object: 1,
        access: (10769, 10274, 0),
        sprite: 0x17424,
        name: "dishescabinet",
        capacity: 25,
        groups: &[(3995, 2, 1000), (583, 3, 1000), (3138, 1, 300)],
    },
];
impl Entry {
    pub fn chunk(self) -> Coord {
        (self.xy.0.div_euclid(8), self.xy.1.div_euclid(8))
    }
    pub fn address(self) -> Address<'static> {
        Address::Furniture((self.xy.0, self.xy.1, 0), self.object, 0)
    }
    pub fn wire(self) -> [u8; 14] {
        wire::furniture((self.xy.0, self.xy.1, 0), self.object, 0)
    }
    pub fn lookup(key: u16) -> Option<Self> {
        DIRECTORY.iter().copied().find(|e| e.key == key)
    }
}
pub(super) struct Item {
    pub id: i32,
    pub group: Vec<u8>,
    pub weight: u32,
    pub home: u16,
    order: usize,
}
impl Item {
    // 50 action ticks * 20 ms * actual weight for this starter.
    pub fn duration(&self) -> u64 {
        u64::from(self.weight.min(3000))
    }
}
#[derive(Default)]
struct Block {
    ranges: Vec<(u16, Range<usize>)>,
}
pub(super) struct Catalog {
    blocks: BTreeMap<Coord, Block>,
    pub items: Vec<Item>,
    pub looted: HashSet<u16>,
}
fn read<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (a, rest) = b.split_at_checked(N)?;
    *b = rest;
    a.try_into().ok()
}
fn parse(entry: Entry, raw: &[u8], offset: usize, items: &mut Vec<Item>) -> Option<Range<usize>> {
    let mut b = raw.get(offset..)?;
    if read::<3>(&mut b)? != [0, 1, 0]
        || u32::from_be_bytes(read(&mut b)?) != entry.sprite
        || read::<4>(&mut b)? != [0x60, 0, 2, 1]
        || u16::from_be_bytes(read(&mut b)?) as usize != entry.name.len()
    {
        return None;
    }
    b = b.strip_prefix(entry.name.as_bytes())?.strip_prefix(&[1])?;
    let start = raw.len() - b.len();
    if usize::from(u16::from_be_bytes(read(&mut b)?)) != entry.groups.len() {
        return None;
    }
    for &(registry, count, weight) in entry.groups {
        if u32::from_be_bytes(read(&mut b)?) != count || !(1..=64).contains(&count) {
            return None;
        }
        let size = u32::from_be_bytes(read(&mut b)?);
        if !(8..=4096).contains(&size) {
            return None;
        }
        let (data, rest) = b.split_at_checked(size as usize)?;
        b = rest;
        if data[..2] != registry.to_be_bytes() || data[2] != 255 {
            return None;
        }
        // The first item is serialized once, then the remaining IDs follow.
        // A singleton transfer must overwrite the ID inside its own payload.
        for n in 0..count {
            let bytes = if n == 0 {
                data[3..7].try_into().ok()?
            } else {
                read(&mut b)?
            };
            let id = i32::from_be_bytes(bytes);
            if id <= 0 || (0x6000_0000..0x6000_0200).contains(&id) {
                return None;
            }
            let mut group = 1u32.to_be_bytes().to_vec();
            group.extend(size.to_be_bytes());
            group.extend(data);
            group[11..15].copy_from_slice(&bytes);
            items.push(Item {
                id,
                group,
                weight,
                home: entry.key,
                order: items.len(),
            });
        }
    }
    if read::<1>(&mut b)? != [0] {
        return None;
    }
    let end = raw.len() - b.len();
    (u32::from_be_bytes(read(&mut b)?) == entry.capacity).then_some(start..end)
}



impl Catalog {
    pub fn import(map: &Map) -> io::Result<Option<Self>> {
        if map.audit() != crate::server::terrain::Audit::Original {
            return Ok(None);
        }
        let mut blocks = BTreeMap::new();
        let mut items = Vec::new();
        let mut keys = HashSet::new();
        let mut addresses = HashSet::new();
        for &entry in DIRECTORY {
            if !keys.insert(entry.key)
                || !addresses.insert(entry.wire())
                || entry.access.2 != 0
                || entry.xy.0.abs_diff(entry.access.0) + entry.xy.1.abs_diff(entry.access.1) != 1
            {
                return Err(invalid());
            }
            let coord = entry.chunk();
            let block = blocks.entry(coord).or_insert_with(Block::default);
            let raw = map.base(coord).ok_or_else(invalid)?;
            let object = map
                .object(entry.xy, u8::try_from(entry.object).map_err(|_| invalid())?)
                .filter(|o| o.class == 0 && o.containers == 1)
                .ok_or_else(invalid)?;
            let range = parse(entry, raw, object.start, &mut items)
                .filter(|range| range.end + 4 == object.payload)
                .ok_or_else(invalid)?;
            if block
                .ranges
                .last()
                .is_some_and(|(_, prior)| prior.end > range.start)
            {
                return Err(invalid());
            }
            block.ranges.push((entry.key, range));
        }
        items.sort_by_key(|i| i.id);
        if items.windows(2).any(|p| p[0].id == p[1].id)
            || items.iter().map(|i| i.group.len()).sum::<usize>() > 32768
        {
            return Err(invalid());
        }
        Ok(Some(Self {
            blocks,
            items,
            looted: HashSet::new(),
        }))
    }
    pub fn chunks(&self) -> impl Iterator<Item = Coord> + '_ {
        self.blocks.keys().copied()
    }
    pub fn contents(&self, key: u16, locations: &[Location]) -> Vec<&Item> {
        let mut list: Vec<_> = self
            .items
            .iter()
            .zip(locations)
            .filter_map(|(i, l)| (l.owner.is_none() && l.container == key).then_some(i))
            .collect();
        list.sort_by_key(|i| i.order);
        list
    }
    pub fn fits(&self, entry: Entry, locations: &[Location], extra: u32) -> bool {
        self.contents(entry.key, locations)
            .iter()
            .map(|i| i.weight)
            .sum::<u32>()
            + extra
            <= entry.capacity * 1000
    }
    pub fn publish(&self, map: &mut Map, coord: Coord, locations: &[Location]) {
        let block = &self.blocks[&coord];
        let mut changes = Vec::new();
        let mut snapshots = Vec::new();
        for (key, range) in &block.ranges {
            let contents = self.contents(*key, locations);
            snapshots.push((*key, contents.iter().map(|i| i.id).collect()));
            if !self.looted.contains(key) {
                continue;
            }
            let mut raw = (contents.len() as u16).to_be_bytes().to_vec();
            for item in contents {
                raw.extend(&item.group)
            }
            raw.push(1);
            changes.push((range.clone(), raw));
        }
        map.publish_loot(coord, snapshots, changes);
    }
}
