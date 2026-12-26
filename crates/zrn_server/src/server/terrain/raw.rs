//! Cursor-only v251 raw chunk directory. No byte searches: a class without a
//! known extent invalidates the entire directory, including earlier columns.
use std::io;
mod vehicle;
pub(in crate::server) use vehicle::{CabinDirectory, CargoDoor, CargoSlot, PassengerWindow};

// Only ordinary furniture. Specialized appliances and script-controlled
// containers have their own access and item restrictions.
pub(super) fn storage_type(name: &[u8]) -> Option<&'static str> {
    const TYPES: &[&str] = &[
        "bin",
        "cardboardbox",
        "clothingrack",
        "counter",
        "crate",
        "desk",
        "dishescabinet",
        "displaycase",
        "dresser",
        "dumpster",
        "filingcabinet",
        "locker",
        "medicine",
        "metal_shelves",
        "militarycrate",
        "militarylocker",
        "overhead",
        "postbox",
        "shelves",
        "shelvesmag",
        "sidetable",
        "smallbox",
        "smallcrate",
        "toolcabinet",
        "wardrobe",
    ];
    TYPES.iter().copied().find(|t| t.as_bytes() == name)
}
// Original range from explored through looted, excluding capacity.
pub(in crate::server) type Storage = Option<(usize, usize, u16, &'static str)>;
#[derive(Debug, Clone, Copy)]
pub struct Object {
    pub square: i16,
    pub slot: u8,
    pub class: u8,
    pub start: usize,
    pub payload: usize,
    pub containers: u8,
    pub appliance: u8,
    pub storage: Storage,
}
pub(in crate::server) struct StorageSprite {
    header: usize,
    flags: u16,
    start: usize,
    end: usize,
    previous: u8,
}
impl Object {
    pub(in crate::server) fn cooker_storage(&self, bytes: &[u8]) -> Storage {
        if self.class != 16 || self.containers != 1 || !matches!(self.appliance, 4 | 8)
            || !crate::server::appliances::idle_cooker(self.appliance == 8, bytes.get(self.payload..)?)
        {
            return None;
        }
        let mut cursor = Cursor { bytes, at: self.start + 3 };
        let (count, kind, storage, _, _, _) = cursor.base_with_cold(Some(0))?;
        let (at, end, capacity, name) = storage?;
        // Restrict deposits to initially empty single compartments. Unknown
        // occupants can change appliance behavior even before the first move.
        (cursor.at == self.payload && count == 1 && kind == self.appliance
            && at + 4 == end && matches!(name, "stove" | "microwave"))
            .then_some((at, end, capacity, name))
    }
    pub(in crate::server) fn cold_storage(&self, bytes: &[u8], index: u8) -> Storage {
        if self.class != 0
            || index >= self.containers
            || !matches!((self.containers, self.appliance), (1, 1 | 2) | (2, 3))
        {
            return None;
        }
        let mut cursor = Cursor { bytes, at: self.start + 3 };
        let (count, kind, storage, _, _, _) = cursor.base_with_cold(Some(index))?;
        (cursor.at == self.payload && count == self.containers && kind == self.appliance)
            .then_some(storage?)
    }
    pub(in crate::server) fn storage_sprite_id(&self, bytes: &[u8]) -> Option<u32> {
        self.storage?;
        let start = self.start.checked_add(3)?;
        Some(super::word(bytes.get(start..)?.get(..4)?))
    }
    pub(in crate::server) fn storage_sprite(&self, bytes: &[u8]) -> Option<(u32, StorageSprite)> {
        self.storage?;
        let mut c = Cursor {
            bytes,
            at: self.start + 3,
        };
        let sprite = super::word(&bytes[c.at..]);
        let (_, _, _, slot, _, _) = c.base()?;
        (c.at == self.payload).then_some((sprite, slot?))
    }
}
impl StorageSprite {
    pub(in crate::server) fn has_original(&self) -> bool {
        self.flags & 256 != 0
    }
    pub(in crate::server) fn project(&self, name: &str, page: &mut super::StoragePage) {
        let mut flags = self.flags & !(256 | 512 | 1024);
        // An absent overlay can be at the end of the object. Anchor the
        // insertion inside this record to keep the next object's offset free.
        let mut data = vec![self.previous];
        if !name.is_empty() {
            flags |= 256 | 512;
            data.extend((name.len() as u16).to_be_bytes());
            data.extend(name.as_bytes());
        }
        page.edits
            .insert(self.header, (self.header + 2, flags.to_be_bytes().to_vec()));
        page.edits.insert(self.start - 1, (self.end, data));
    }
}
#[derive(Default, Debug)]
pub struct Directory {
    pub(super) maximum_level: i32,
    pub objects: Vec<Object>,
    pub corpses: Vec<Corpse>,
    pub total: usize,
    pub generator_list: usize,
    // Square object ranges, excluding the erosion prefix and tail.
    pub squares: Vec<(i16, usize, usize, usize)>,
    // Unobstructed exterior floor/overlay stacks eligible for a map seam.
    pub plain_ground: u64,
    // Ground-level static stacks with an optional contiguous item suffix.
    pub drop_surfaces: u64,
    pub level_surfaces: Vec<i16>,
    pub initial_drops: Vec<(u8, u8, usize)>,
    // Every container of a multi-container object, by (square, slot),
    // with `None` placeholders preserving the client container index.
    // `Object.storage` only ever records the single-container case.
    pub storages: std::collections::BTreeMap<(i16, u8), Vec<Storage>>,
}
#[derive(Debug, Clone, Copy)]
pub(in crate::server) struct Corpse {
    pub square: i16,
    pub index: u8,
    pub kind: &'static str,
    pub skeleton: bool,
    pub start: usize,
    pub end: usize,
    pub capacity: u16,
    pub equipment_end: usize,
}
impl Directory {
    // lightRoom is the first checked flag of an IsoLightSwitch payload.
    // Do not confuse nearby battery lamps with a room circuit.
    pub(super) fn room_switches<'a>(&'a self, base: &'a [u8]) -> impl Iterator<Item = Object> + 'a {
        self.objects
            .iter()
            .copied()
            .filter(move |o| o.class == 29 && (0..64).contains(&o.square) && base[o.payload] == 1)
    }
    pub fn get(&self, square: i16, slot: u16) -> Option<&Object> {
        let at = self
            .objects
            .binary_search_by_key(&(square, slot), |o| (o.square, u16::from(o.slot)))
            .ok()?;
        self.objects.get(at)
    }
}
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Cursor<'_> {
    fn take(&mut self, len: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(len)?;
        let bytes = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn flag(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    fn short(&mut self) -> Option<usize> {
        usize::try_from(i16::from_be_bytes(self.take(2)?.try_into().ok()?)).ok()
    }
    fn int(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn count(&mut self, max: usize) -> Option<usize> {
        let n = usize::try_from(self.int()?).ok()?;
        (n <= max).then_some(n)
    }
    fn string(&mut self) -> Option<()> {
        let n = self.short()?;
        self.skip(n)
    }
    fn block(&mut self, min: usize) -> Option<()> {
        let n = self.count(self.bytes.len())?;
        (n >= min).then_some(())?;
        self.skip(n)
    }
    // Only consume serialized primitives. Never execute a saved table.
    fn table(&mut self, depth: u8) -> Option<()> {
        if depth >= 16 {
            return None;
        }
        for _ in 0..self.count(65535)? {
            for value in [false, true] {
                match self.byte()? {
                    0 => self.string()?,
                    1 => self.skip(8)?,
                    2 if value => self.table(depth + 1)?,
                    3 if value => {
                        self.flag()?;
                    }
                    _ => return None,
                }
            }
        }
        Some(())
    }
    fn entity(&mut self) -> Option<()> {
        for _ in 0..self.byte()? {
            self.block(2)?;
        }
        Some(())
    }
    fn container_body(&mut self) -> Option<(usize, i32)> {
        self.flag()?;
        let groups = self.short()?;
        for _ in 0..groups {
            let n = self.count(65535)?.checked_sub(1)?;
            self.block(8)?;
            self.skip(n * 4)?;
        }
        self.flag()?;
        Some((groups, self.int()?))
    }
    fn container(&mut self, corpse: bool, cold: bool) -> Option<(u8, Storage, Vec<u8>)> {
        let length = self.short()?;
        let name: Vec<u8> = self.take(length)?.to_vec();
        let storage = if corpse {
            match name.as_slice() {
                b"inventorymale" => Some("inventorymale"),
                b"inventoryfemale" => Some("inventoryfemale"),
                _ => None,
            }
        } else if cold {
            match name.as_slice() {
                b"fridge" => Some("fridge"),
                b"freezer" => Some("freezer"),
                b"stove" => Some("stove"),
                b"microwave" => Some("microwave"),
                _ => None,
            }
        } else {
            storage_type(&name)
        };
        let kind = match name.as_slice() {
            b"fridge" => 1,
            b"freezer" => 2,
            b"stove" | b"toaster" | b"coffeemaker" => 4,
            b"microwave" => 8,
            b"clothingwasher" => 16,
            b"clothingdryer" => 32,
            _ => 0,
        };
        let at = self.at;
        let (groups, capacity) = self.container_body()?;
        Some((
            kind,
            storage
                // Larger sources must fit the bounded inventory slice. The
                // storage importer separately charges every expanded member.
                .filter(|_| (groups <= 128 || self.at - 4 - at <= 65_536)
                    && (1..=500).contains(&capacity))
                .map(|name| (at, self.at - 4, capacity as u16, name)),
            name,
        ))
    }
    fn erosion(&mut self) -> Option<()> {
        let flags = self.byte()?;
        if flags == 0 {
            return Some(());
        }
        if flags & 1 == 0 {
            return None;
        }
        self.skip(3)?;
        let n = match flags & !3 {
            0 => 0,
            4 => 1,
            8 => 2,
            16 => 3,
            32 => 4,
            64 => self.byte()?,
            _ => return None,
        };
        for _ in 0..n {
            let category = (self.byte()?, self.byte()?);
            self.skip(1)?;
            if self.byte()? & 128 != 0 {
                self.skip(1)?;
            }
            match category {
                (0, 0 | 1) => self.skip(4)?,
                (0, 2) => self.skip(3)?,
                (0, 3) => self.skip(5)?,
                (1, 0) => self.skip(9)?,
                (3, 0) => self.skip(1)?,
                (2, 0 | 1) => {
                    let n = if category.1 == 0 { 7 } else { 11 };
                    self.skip(if n == 7 { 8 } else { 11 })?;
                    if self.flag()? {
                        self.skip(n)?;
                    }
                }
                _ => return None,
            }
        }
        Some(())
    }
    fn base(&mut self) -> Option<(u8, u8, Storage, Option<StorageSprite>, Vec<Storage>, Vec<Vec<u8>>)> {
        self.base_with_cold(None)
    }
    fn base_with_cold(&mut self, cold: Option<u8>) -> Option<(u8, u8, Storage, Option<StorageSprite>, Vec<Storage>, Vec<Vec<u8>>)> {
        self.skip(4)?; // sprite
        let h = self.byte()?;
        if h & 128 != 0 || h & 3 == 2 {
            return None;
        }
        if h & 1 != 0 {
            let n = if h & 2 != 0 { 1 } else { self.byte()? };
            for _ in 0..n {
                self.skip(4)?;
                let f = self.byte()?;
                if f & 2 != 0 {
                    self.skip(15)?;
                }
                if f & 16 != 0 {
                    self.skip(4)?;
                }
            }
        }
        if h & 4 != 0 {
            let f = self.byte()?;
            match f & 15 {
                0 | 2 => (),
                4 => self.skip(1)?,
                8 => self.string()?,
                _ => return None,
            }
            match f & 240 {
                0 => (),
                16 => self.skip(4)?,
                32 => self.string()?,
                _ => return None,
            }
        }
        if h & 8 != 0 {
            self.skip(3)?;
        }
        if h & 64 == 0 {
            return Some((0, 0, None, None, Vec::new(), Vec::new()));
        }
        let header = self.at;
        let f = self.short()?;
        if f & 0x4000 != 0 {
            return None;
        }
        if f & 1 != 0 {
            let n = self.byte()?;
            self.skip(usize::from(n) * 8)?;
        }
        let containers = if f & 2 != 0 { self.byte()? } else { 0 };
        let mut appliance = 0;
        let mut storage = None;
        let mut all_sites = Vec::new();
        let mut all_names = Vec::new();
        for index in 0..containers {
            let (kind, site, cname) = self.container(false, cold.is_some())?;
            all_names.push(cname);
            appliance |= kind;
            // Keep every container, not just the selected one: a
            // multi-container object previously lost all of its storage
            // sites, so the client could address compartments the
            // server never registered.
            all_sites.push(site);
            if cold.map_or(containers == 1, |selected| selected == index) {
                storage = site;
            }
        }
        if f & 4 != 0 {
            self.table(0)?;
        }
        for bit in [16, 64, 128] {
            if f & bit != 0 {
                self.skip(4)?;
            }
        }
        let start = self.at;
        if f & 256 != 0 {
            if f & 512 != 0 {
                self.string()?;
            } else {
                self.skip(4)?;
            }
            if f & 1024 != 0 {
                self.skip(4)?;
            }
        }
        let overlay = storage.and_then(|(_, end, _, _)| {
            (start >= end + 4 && (f & 256 != 0 || f & (512 | 1024) == 0)).then(|| StorageSprite {
                header,
                flags: f as u16,
                start,
                end: self.at,
                previous: self.bytes[start - 1],
            })
        });
        if f & 4096 != 0 {
            self.entity()?;
        }
        if f & 8192 != 0 {
            self.string()?;
        }
        Some((containers, appliance, storage, overlay, all_sites, all_names))
    }
    fn device(&mut self) -> Option<()> {
        if self.flag()? {
            self.string()?;
            self.skip(48)?;
            if self.flag()? {
                self.skip(4)?;
                for _ in 0..self.count(4096)? {
                    self.string()?;
                    self.skip(4)?;
                }
            }
            self.skip(3)?;
            if self.flag()? {
                self.string()?;
            }
            self.flag()?;
        }
        Some(())
    }
    fn payload(&mut self, class: u8) -> Option<()> {
        match class {
            0 => (),
            6 => {
                self.skip(20)?;
                self.block(8)?;
                self.skip(8)?;
                if self.byte()? & 2 != 0 {
                    self.entity()?;
                }
            }
            8 => self.skip(14)?,
            9 | 10 => self.device()?,
            12 => {
                self.skip(14)?;
                for _ in 0..2 {
                    if self.flag()? {
                        self.skip(4)?;
                    }
                }
            }
            13 | 41 => self.skip(1)?,
            14 => self.skip(5)?,
            15 => self.skip(13)?,
            16 => self.skip(11)?,
            17 => self.skip(25)?,
            18 => {
                // IsoThumpable: most bits are values, only these append bytes.
                let bits = u64::from_be_bytes(self.take(8)?.try_into().ok()?);
                if bits >> 43 != 0 {
                    return None;
                }
                for bit in 0..43 {
                    if bits & (1u64 << bit) != 0 {
                        match bit {
                            3..=7 | 20 | 26..=29 | 31..=33 | 37 | 39 => self.skip(4)?,
                            21 | 22 | 42 => self.table(0)?,
                            30 => self.skip(2)?,
                            38 => self.string()?,
                            _ => (),
                        }
                    }
                }
            }
            20 => (),
            22 => self.skip(14)?,
            23 => self.skip(16)?,
            27 => {
                if !matches!(self.byte()?, 0 | 2 | 4 | 6) || self.byte()? != 4 {
                    return None;
                }
                self.skip(12)?;
            }
            26 => {
                self.skip(10)?;
                for _ in 0..4 {
                    if self.flag()? {
                        self.skip(4)?;
                    }
                }
                self.skip(4)?;
            }
            28 => self.skip(2)?,
            29 => {
                self.flag()?;
                self.skip(8)?;
                self.flag()?;
                if self.flag()? {
                    self.skip(2)?;
                    if self.flag()? {
                        self.string()?;
                    }
                    self.skip(20)?;
                }
                self.skip(12)?;
            }
            34 => self.skip(7)?,
            35 => self.skip(6)?,
            37 => {
                for _ in 0..self.count(4096)? {
                    self.string()?;
                    self.skip(4)?;
                }
                self.skip(4)?;
                if self.flag()? {
                    self.skip(8)?;
                }
                self.flag()?;
            }
            38 => {
                let (x, y) = (self.int()?, self.int()?);
                self.skip(4)?;
                if x <= 0 || y <= 0 {
                    self.string()?;
                    self.skip(14)?;
                    self.block(1)?;
                    self.skip(8)?;
                    for _ in 0..self.byte()? {
                        for _ in 0..self.byte()? {
                            self.block(8)?;
                        }
                        if self.flag()? {
                            return None;
                        }
                    }
                }
            }
            _ => return None,
        }
        Some(())
    }
    fn arrays(&mut self, count: usize) -> Option<()> {
        for _ in 0..count {
            let n = self.byte()?;
            self.skip(usize::from(n))?;
        }
        Some(())
    }
    fn visual(&mut self) -> Option<()> {
        let flags = self.byte()?;
        self.skip(3 + 3 * (flags & 14).count_ones() as usize)?;
        for _ in 0..(flags & 112).count_ones() {
            self.string()?;
        }
        self.arrays(3)?;
        for _ in 0..self.byte()? {
            let f = self.byte()?;
            for _ in 0..3 {
                self.string()?;
            }
            for (bit, n) in [(1, 3), (2, 1), (4, 1), (8, 4)] {
                if f & bit != 0 {
                    self.skip(n)?;
                }
            }
            if f & 16 != 0 {
                self.string()?;
            }
            self.arrays(6)?;
        }
        self.string()?;
        let colors = (self.byte()? & 6).count_ones();
        self.skip(3 * colors as usize)
    }
    fn body(&mut self, square: i16, index: usize, dir: &mut Directory) -> Option<()> {
        if self.take(2)? != [1, 11] {
            return None;
        }
        self.skip(24)?;
        if self.flag()? {
            self.table(0)?;
        }
        let female = self.byte()? != 0;
        self.skip(1)?;
        if self.flag()? {
            return None;
        } // animal body
        self.skip(4)?; // short object ID, type, network flag
        let outfit = self.int()?;
        if self.flag()? {
            self.skip(4)?;
            for _ in 0..3 {
                self.string()?;
            }
            self.skip(4)?;
            self.string()?;
            if self.count(1)? == 1 {
                for _ in 0..self.count(4096)? {
                    self.string()?;
                }
            }
            if self.int()? != 0 {
                return None;
            }
            self.string()?;
            self.skip(8)?;
        }
        if self.flag()? {
            return None;
        }
        self.visual()?;
        let mut inventory = None;
        if self.flag()? {
            self.skip(4)?;
            inventory = self.container(true, false)?.1;
            for _ in 0..2 {
                for _ in 0..self.byte()? {
                    self.string()?;
                    self.skip(2)?;
                }
            }
        }
        let equipment_end = self.at;
        self.skip(4)?;
        let reanimate = f32::from_bits(self.int()? as u32);
        self.skip(1)?;
        let skeleton = self.byte()? != 0;
        self.skip(6)?;
        self.string()?;
        self.string()?;
        self.skip(1)?;
        let fake_dead = self.byte()? != 0;
        // Static moving object indices are distinct from ordinary objects.
        // Without a persisted outfit, loaded human visuals have no outfit
        // name. Skeletons suppress every roll, including outfit distributions.
        if let Some((start, end, capacity, kind)) = inventory
            && index < 128
            && (self.bytes[start] == 1
                || self.bytes[start] == 0
                    && self.bytes[end - 1] == 0
                    && (kind == "inventoryfemale") == female
                    && !fake_dead
                    && reanimate.is_finite()
                    && reanimate <= 0.
                    && (skeleton || outfit == 0))
        {
            dir.corpses.push(Corpse {
                square,
                index: index as u8,
                kind,
                skeleton,
                start,
                end,
                capacity,
                equipment_end,
            });
        }
        if self.flag()? {
            let n = self.count(4096)?;
            self.skip(n * 44)?;
        }
        Some(())
    }
    fn square(&mut self, square: i16, dir: &mut Directory) -> Option<()> {
        self.erosion()?;
        let header = self.at;
        let h = self.byte()?;
        let count = match h & 0x8f {
            0 => 0,
            1 => 1,
            3 => 2,
            5 => 3,
            9 => self.short()?,
            _ => return None,
        };
        if count > 128 {
            return None;
        }
        let mut surface = count > 0;
        let mut plain = (0..64).contains(&square) && surface && h & 64 == 0;
        let mut first_drop = None;
        for slot in 0..count as u8 {
            let start = self.at;
            if self.byte()? & !6 != 0 || !self.flag()? {
                return None;
            }
            let class = self.byte()?;
            let (containers, appliance, storage, _, all_sites, all_names) = if matches!(class, 6 | 27) {
                (0, 0, None, None, Vec::new(), Vec::new())
            } else {
                self.base()?
            };
            let payload = self.at;
            self.payload(class)?;
            if class == 6 && self.bytes[start] == 4 && slot != 0 {
                first_drop.get_or_insert((slot, start));
            } else {
                surface &= first_drop.is_none() && class == 0 && self.bytes[start] == 0 && containers == 0;
            }
            plain &= class == 0
                && payload == start + 8
                && self.bytes[start] == 0
                && super::lots::allowed(super::word(&self.bytes[start + 3..]), slot == 0);
            dir.total += 1;
            if containers != 0 || matches!(class, 8 | 9 | 10 | 17 | 22 | 26 | 27 | 29) {
                dir.objects.push(Object {
                    square,
                    slot,
                    class,
                    start,
                    payload,
                    containers,
                    appliance,
                    storage: if class == 0 { storage } else { None },
                });
                if class == 0 && all_sites.iter().any(|s| s.is_some()) {
                    dir.storages.insert((square, slot), all_sites);
                } else if class == 0 && containers > 0 && all_sites.iter().all(|s| s.is_none()) {
                    eprintln!(
                        "Object without storage site: square={square} slot={slot} containers={containers} names={:?}",
                        all_names.iter().map(|n| String::from_utf8_lossy(n).into_owned()).collect::<Vec<_>>()
                    );
                }
            }
        }
        dir.squares.push((square, header, self.at, count));
        if plain {
            dir.plain_ground |= 1u64 << square;
        }
        // Static moving bodies occupy their own table after the ordinary
        // object array. Appending to that array cannot change their indices.
        // Continue to exclude other combinations of square extensions.
        surface &= h & 64 == 0 || self.bytes.get(self.at) == Some(&1);
        if surface && (0..64).contains(&square) && (count < 128 || first_drop.is_some()) {
            dir.drop_surfaces |= 1u64 << square;
            if let Some((slot, start)) = first_drop {
                dir.initial_drops.push((square as u8, slot, start));
            }
        } else if surface && count < 128 && first_drop.is_none() {
            dir.level_surfaces.push(square);
        }
        if h & 64 != 0 {
            let f = self.byte()?;
            if f & !31 != 0 {
                return None;
            }
            if f & 1 != 0 {
                for index in 0..self.short()? {
                    self.body(square, index, dir)?;
                }
            }
            if f & 2 != 0 {
                self.table(0)?;
            }
            if f & 8 != 0 {
                self.skip(12)?;
            }
        }
        self.skip(1)
    }
    fn chunk(&mut self) -> Option<Directory> {
        let mut dir = Directory::default();
        self.skip(17)?;
        self.flag()?;
        let modified = self.byte()?;
        if self.flag()? && modified != 15 {
            self.skip(4)?;
        }
        self.flag()?;
        self.skip(1)?;
        let partial = self.short()?;
        self.skip(partial * 12)?;
        let max = self.int()?;
        let min = self.int()?;
        if min < -32 || max > 31 || min > max {
            return None;
        }
        dir.maximum_level = max;
        let blood = self.count(1000)?;
        self.skip(blood * 9)?;
        for x in 0..8 {
            for y in 0..8 {
                let mut levels = u64::from_be_bytes(self.take(8)?.try_into().ok()?);
                while levels != 0 {
                    let z = levels.trailing_zeros() as i32 - 32;
                    if !(min..=max).contains(&z) {
                        return None;
                    }
                    self.square(x + y * 8 + z as i16 * 64, &mut dir)?;
                    levels &= levels - 1;
                }
            }
        }
        if self.flag()? {
            self.skip(17)?;
        }
        dir.generator_list = self.at;
        let generators = self.short()?;
        self.skip(generators * 9)?;
        if self.short()? != 0 {
            return None;
        }
        self.skip(4)?;
        let rooms = self.short()?;
        self.skip(rooms * 8)?;
        if self.at != self.bytes.len() {
            return None;
        }
        dir.objects.sort_unstable_by_key(|o| (o.square, o.slot));
        Some(dir)
    }
}
// Revisit the verified object ranges, including decorations omitted by the
// interactive directory. Never search arbitrary payload bytes for a tile ID.
impl Directory {
    pub(super) fn visit_sprites(
        &self,
        bytes: &[u8],
        visit: impl FnMut(i16, u32),
    ) -> Option<()> {
        self.visit_selected_sprites(bytes, None, visit)
    }
    pub(super) fn visit_selected_sprites(
        &self,
        bytes: &[u8],
        selected: Option<i16>,
        mut visit: impl FnMut(i16, u32),
    ) -> Option<()> {
        for &(square, header, end, count) in &self.squares {
            if selected.is_some_and(|wanted| square != wanted) { continue; }
            let mut c = Cursor { bytes, at: header };
            if c.byte()? & 0x8f == 9 {
                c.skip(2)?;
            }
            for _ in 0..count {
                c.skip(2)?;
                let class = c.byte()?;
                if !matches!(class, 6 | 27) {
                    let start = c.at;
                    c.base()?;
                    visit(square, super::word(&bytes[start..]));
                }
                c.payload(class)?;
            }
            if c.at != end {
                return None;
            }
        }
        Some(())
    }
}
// Revisit only a structurally indexed landing. Match getNewBarricadeIndex:
// prefer the facing curtain, otherwise the last solid floor. Static scenery
// may move by one slot, but never shift an opaque or addressable object.
pub(super) fn reverse_slot(
    bytes: &[u8],
    range: std::ops::Range<usize>,
    count: usize,
    floors: &std::collections::BTreeSet<u32>,
    curtain: Option<usize>,
) -> Option<(usize, u8)> {
    let mut c = Cursor {
        bytes,
        at: range.start,
    };
    let mut floor = None;
    let n = count - usize::from(curtain.is_some());
    for i in 0..n {
        if c.take(3)? != [0, 1, 0] {
            return None;
        }
        let id = super::word(&bytes[c.at..]);
        if c.base()?.0 != 0 {
            return None;
        }
        if floors.contains(&id) || super::lots::allowed(id, true) || n == 1 {
            floor = Some((c.at, (i + 1) as u8));
        } else if floors.is_empty() && !super::lots::allowed(id, false) && curtain.is_none() {
            return None;
        }
    }
    if let Some(at) = curtain {
        return (n > 0 && c.at == at && at + 22 == range.end).then_some((at, n as u8));
    }
    (c.at == range.end).then_some(floor?)
}
pub fn index(bytes: &[u8]) -> io::Result<Directory> {
    let mut c = Cursor { bytes, at: 0 };
    c.chunk()
        .ok_or_else(|| io::Error::other(format!("unsupported v251 chunk layout at {}", c.at)))
}
