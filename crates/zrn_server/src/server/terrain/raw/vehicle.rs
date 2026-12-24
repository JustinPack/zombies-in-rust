//! Bounded vehicle part directory for the authenticated parked fleet.
//! Keep the original envelope and advance over every part before exposing
//! an inventory range. Later parts can contain the door for an earlier bed.
use super::Cursor;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(in crate::server) struct CargoSlot {
    pub index: u8,
    pub start: usize,
    pub end: usize,
    pub capacity: u16,
    pub glove_box: bool,
    pub seat: Option<u8>,
    pub outside: bool,
    pub enterable: bool,
    pub door: Option<CargoDoor>,
}

// Fixed-width fields in the immutable vehicle save. Cargo replacement
// happens later, so none of these offsets depend on changed group sizes.
#[derive(Clone, Copy)]
pub(in crate::server) struct CargoDoor {
    pub part: u8,
    pub name: (usize, usize),
    pub open: usize,
    pub entered: usize,
    pub window: Option<PassengerWindow>,
}

#[derive(Clone, Copy)]
pub(in crate::server) struct PassengerWindow {
    pub part: u8,
    pub name: (usize, usize),
    pub open: usize,
}
impl PassengerWindow {
    // Openability and the child relation are script properties. A V3
    // binding must also match the exact pair of stock saved side parts.
    fn paired(self, door: CargoDoor, bytes: &[u8]) -> bool {
        let Some(side) = bytes[door.name.0..door.name.1].strip_prefix(b"Door") else {
            return false;
        };
        matches!(
            side,
            b"FrontLeft"
                | b"FrontRight"
                | b"MiddleLeft"
                | b"MiddleRight"
                | b"RearLeft"
                | b"RearRight"
        ) && bytes[self.name.0..self.name.1].strip_prefix(b"Window") == Some(side)
    }
}

#[derive(Clone, Copy, Default)]
struct Door {
    present: bool,
    locked: bool,
    closed: bool,
    binding: Option<CargoDoor>,
}

// Body-relative offsets into the committed parked save. This is also
// valid when a variable-size compartment has a separate replacement
// image. Only the storage projection can supply those contents.
pub(in crate::server) struct CabinDirectory {
    pub header: usize,
    pub paint: usize,
    pub siren: usize,
    pub intensities: Vec<(usize, usize)>,
    pub tow: Option<(usize, usize, usize)>,
    pub entered: usize,
    pub parts: Vec<PartHeader>,
}
pub(in crate::server) struct PartHeader {
    pub name: (usize, usize),
    pub created: bool,
    pub has_cargo: bool,
    pub item: Option<(usize,usize)>,
    pub updated: usize,
    pub stats: usize,
    pub mod_data: Option<(usize,usize)>,
    pub light: Option<usize>,
    pub installed: bool,
    pub condition: i32,
    pub door: Option<usize>,
    pub window: Option<usize>,
}
impl CargoSlot {
    // Fleet already interpreted the moving object and script header.
    // The next byte is engine state. All offsets remain body-relative.
    pub(in crate::server) fn read(
        bytes: &[u8],
        at: usize,
        passengers: u8,
        mounts: &[(u8, u8, u8)],
        extended: bool,
    ) -> Option<(Vec<Self>, CabinDirectory)> {
        let mut c = Cursor { bytes, at };
        if c.flag()? {
            return None;
        }
        let header = c.at;
        c.skip(7 * 4 + 1)?;
        for _ in 0..4 {
            c.flag()?;
        }
        c.skip(2)?;
        let count = c.short()?;
        if !(1..=128).contains(&count) {
            return None;
        }
        let mut names = BTreeSet::new();
        let mut trunk = None;
        let mut rear = None;
        let mut opened = None;
        let mut open_bed = None;
        let mut trailer_bed = None;
        let mut slots = Vec::new();
        let mut seats = 0;
        let mut installed_seats = 0;
        let mut doors = vec![None; count];
        let mut windows = vec![None; count];
        let mut parts = Vec::with_capacity(count);
        for index in 0..count {
            let len = c.short()?;
            let start = c.at;
            c.skip(len)?;
            let name = &bytes[start..c.at];
            if name.is_empty() || !names.insert(name) {
                return None;
            }
            let seat = mounts
                .iter()
                .position(|&(part, _, _)| usize::from(part) == index);
            if seat.is_some() && !name.starts_with(b"Seat") {
                return None;
            }
            let (slot, door, window, part) =
                c.vehicle_part(name, index as u8, seat.map(|n| n as u8), extended)?;
            let installed = part.installed;
            parts.push(part);
            windows[index] = window;
            if name.starts_with(b"Door") && (door.present || !installed) {
                doors[index] = Some(door);
            }
            slots.extend(slot);
            if name.starts_with(b"Seat") {
                seats += 1;
                installed_seats += u8::from(installed);
            }
            match name {
                b"TrunkDoor" => trunk = Some(door),
                b"DoorRear" => rear = Some(door),
                b"TrunkDoorOpened" => opened = Some(door),
                b"TruckBedOpen" => open_bed = Some(index as u8),
                b"TrailerTrunk" => trailer_bed = Some(index as u8),
                _ => {}
            }
        }
        // Seat ordinals refer to the script passenger list, never the
        // order in which Seat* parts happen to appear in the save.
        if !mounts.is_empty() {
            if seats != passengers
                || installed_seats != passengers
                || slots.iter().filter(|s| s.seat.is_some()).count() != mounts.len()
            {
                return None;
            }
            for slot in &mut slots {
                if let Some(seat) = slot.seat {
                    let (_, door, window) = mounts[usize::from(seat)];
                    slot.outside = if door == u8::MAX {
                        slot.enterable = !names.contains(b"DoorFrontLeft".as_slice());
                        slot.enterable
                    } else {
                        let door = doors.get(usize::from(door))?.as_ref()?;
                        slot.door = door.binding;
                        slot.enterable = !door.locked;
                        !door.closed && !door.locked
                    };
                    if window != u8::MAX {
                        let door = slot.door.as_mut()?;
                        let child = windows.get(usize::from(window))?.as_ref()?;
                        if !child.paired(*door, bytes) {
                            return None;
                        }
                        door.window = Some(*child);
                    }
                }
            }
        }
        // Keep earlier closed-but-unlocked records bound for recovery.
        // Outside access needs an open or absent door. A glove box is
        // currently exposed only to front seat passengers.
        let trailer = passengers == 0;
        let exposed = trunk.is_none() && rear.is_none() && opened.is_none();
        let ordinary_bed = names.contains(b"TruckBed".as_slice());
        if trailer
            && (!extended
                || !exposed
                || seats != 0
                || ordinary_bed
                || open_bed.is_some()
                || trailer_bed.is_none()
                || names.contains(b"GloveBox".as_slice()))
        {
            return None;
        }
        let door = trunk.or(rear).or(opened).unwrap_or_default();
        slots.retain_mut(|slot| {
            if trailer_bed == Some(slot.index) || open_bed == Some(slot.index) {
                // A regular bed takes precedence even if its contents
                // cannot be decoded. Do not reinterpret a door-gated bed
                // as an open one on an unfamiliar body.
                slot.outside = true;
                extended && exposed && !ordinary_bed && (trailer_bed == Some(slot.index)) == trailer
            } else if slot.seat.is_some() {
                true
            } else if slot.glove_box {
                // The older catalog does not map seats to part ordinals.
                // Require a complete set of installed seats for glove boxes.
                seats == passengers && installed_seats == passengers
            } else {
                slot.door = door.binding;
                slot.enterable = door.binding.is_some();
                slot.outside = !door.closed && !door.locked;
                !trunk.or(rear).is_some_and(|d| d.locked)
            }
        });
        if trailer && slots.len() != 1 {
            return None;
        }
        for _ in 0..4 {
            c.flag()?;
        }
        let paint = c.at;
        c.skip(4 * 4 + 4 + 2 + 4)?; // colors, engine power and saved IDs
        let alarmed = c.flag()?;
        c.skip(8)?;
        c.string()?;
        let siren = c.at;
        c.skip(8)?;
        if c.flag()? {
            c.block(8)?;
        }
        let blood = c.byte()?;
        if blood > 127 {
            return None;
        }
        let mut intensities = Vec::with_capacity(usize::from(blood));
        for _ in 0..blood {
            let start = c.at;
            c.string()?;
            intensities.push((start, c.at));
            c.skip(1)?;
        }
        let towing = c.flag()?;
        let mut tow = None;
        if towing {
            c.skip(4)?;
            let start = c.at;
            c.string()?;
            let other = c.at;
            c.string()?;
            tow = Some((start, other, c.at));
            c.skip(4)?;
        }
        let towed_by = c.int()?;
        c.skip(4)?;
        if trailer && (alarmed || towing || towed_by != -1) {
            return None;
        }
        let entered = c.at;
        for _ in 0..3 {
            c.flag()?;
        }
        // Exclude trailers carrying live animals.
        if c.int()? != 1 || c.flag()? || c.at != bytes.len() {
            return None;
        }
        for slot in &mut slots {
            if alarmed {
                if slot.door.is_some_and(|door| door.window.is_some()) {
                    return None;
                }
                slot.door = None;
            } else if let Some(door) = &mut slot.door {
                door.entered = entered;
            }
        }
        Some((slots, CabinDirectory { header, paint, siren, intensities, tow, entered, parts }))
    }
}

impl Cursor<'_> {
    fn vehicle_part(
        &mut self,
        name: &[u8],
        index: u8,
        seat: Option<u8>,
        extended: bool,
    ) -> Option<(Option<CargoSlot>, Door, Option<PassengerWindow>, PartHeader)> {
        let part_name = (self.at.checked_sub(name.len())?, self.at);
        let created = self.flag()?;
        let updated = self.at;
        self.skip(4)?;
        let installed = self.flag()?;
        let item = if installed {
            let start=self.at;
            self.block(8)?;
            Some((start+4,self.at))
        } else {None};
        let mut slot = None;
        let has_cargo=self.flag()?;
        if has_cargo {
            let len = self.short()?;
            let matching = self.take(len)? == name;
            let glove_box = name == b"GloveBox";
            let bed = name == b"TruckBed"
                || extended && matches!(name, b"TruckBedOpen" | b"TrailerTrunk");
            let start = self.at;
            let (groups, capacity) = self.container_body()?;
            if matching
                && (glove_box || (bed || seat.is_some()) && installed)
                && created
                && self.bytes[start] == 1
                // Extended catalogs use the full vehicle save envelope
                // and the storage decoder's expanded-member byte budget.
                && (extended || groups <= 64)
                && (1..=500).contains(&capacity)
            {
                slot = Some(CargoSlot {
                    index,
                    start,
                    end: self.at - 4,
                    capacity: capacity as u16,
                    glove_box,
                    seat,
                    outside: false,
                    enterable: false,
                    door: None,
                });
            }
        }
        let mod_data = if self.flag()? {
            let start = self.at;
            self.table(0)?;
            Some((start,self.at))
        } else { None };
        self.device()?;
        let light = if self.flag()? {
            let start = self.at;
            self.flag()?;
            self.skip(20)?;
            Some(start)
        } else { None };
        let mut door = Door::default();
        let mut door_at = None;
        if self.flag()? {
            door.present = true;
            let open = self.at;
            door_at = Some(open);
            door.closed = !self.flag()? && installed;
            door.locked = self.flag()? && installed;
            let broken = self.flag()?;
            if created
                && installed
                && !door.locked
                && !broken
                && name.len() <= 64
                && name.is_ascii()
            {
                door.binding = Some(CargoDoor {
                    part: index,
                    name: part_name,
                    open,
                    entered: 0,
                    window: None,
                });
            }
        }
        let mut window = None;
        let mut window_at = None;
        let health = if self.flag()? {
            let saved = self.byte()?;
            let open = self.at;
            window_at = Some(open);
            self.flag()?;
            if created
                && installed
                && !door.present
                && slot.is_none()
                && name.starts_with(b"Window")
            {
                window = Some(PassengerWindow {
                    part: index,
                    name: part_name,
                    open,
                });
            }
            i32::from(saved)
        } else {
            0
        };
        let condition = self.int()?;
        if !(1..=100).contains(&condition) {
            slot = None;
            door.binding = None;
            window = None;
        } else if health != condition {
            // The full save carries both window health and part condition.
            // Never publish a partial image that would change one on load.
            window = None;
        }
        let stats = self.at;
        self.skip(16)?;
        if self.flag()? {
            self.entity()?;
        }
        Some((slot, door, window, PartHeader {
            created, item, has_cargo,
            updated, stats, mod_data, light,
            name: part_name, installed, condition, door: door_at, window: window_at,
        }))
    }
}
