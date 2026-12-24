//! Subclass trailers are separate from InventoryItem fields. Decoding
//! failure leaves an existing ordinary record opaque and byte-preserved.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::server) struct Alarm {
    pub hour: i32,
    pub minute: i32,
    pub enabled: bool,
    pub since: f32,
    pub suppress: i32,
}

fn integer(b: &mut &[u8]) -> Option<i32> {
    Some(stock::int(b)? as i32)
}

impl Definition {
    pub(in crate::server::inventory) fn physical_padlock(&self) -> bool {
        self.family == "key"
            && self.name == "Padlock"
            && self.padlock
            && !self.digital_padlock
            && self.weight == 300
            && self.maximum == 10
            && self.tags.iter().any(|tag| tag == "base:lock")
    }

    pub(in crate::server::inventory) fn padlock_serial(
        &self,
        rng: &mut loot::Random,
    ) -> io::Result<Option<i32>> {
        if self.physical_padlock() {
            Ok(Some(rng.below(10_000_000)? as i32))
        } else {
            Ok(None)
        }
    }
}

impl Definitions {
    pub(in crate::server::inventory) fn padlock_data(
        &self,
        registry: u16,
        id: i32,
        condition: u8,
        serial: i32,
    ) -> Option<Vec<u8>> {
        let d = self.loot_definition(registry)?;
        if !d.physical_padlock()
            || registry == 1097
            || id <= 0
            || condition > d.maximum
            || !(0..10_000_000).contains(&serial)
        {
            return None;
        }
        let mut data = registry.to_be_bytes().to_vec();
        data.push(255);
        data.extend(id.to_be_bytes());
        data.push(0x40);
        if condition != d.maximum {
            data[7] |= 4;
            data.push(condition);
        }
        // Key owns its private serial. The distinct InventoryItem keyId
        // remains unset, so there is no second copy in base flag 256.
        data.extend(0x0200_2000u32.to_be_bytes());
        data.extend(0f32.to_be_bytes());
        data.extend(serial.to_be_bytes());
        data.push(2);
        (self.describe(&data)?.key == Some((serial, 2))).then_some(data)
    }
}

impl Alarm {
    pub(in crate::server::inventory) fn random(
        d: &Definition,
        rng: &mut loot::Random,
    ) -> io::Result<Option<Self>> {
        let watch = d.watch_slot().is_some();
        if watch && !d.digital_watch() {
            return Ok(Some(Self {
                hour: -1, minute: -1, enabled: false, since: -1., suppress: -1,
            }));
        }
        if !watch && d.family != "alarmclock" {
            return Ok(None);
        }
        Ok(Some(Self {
            hour: rng.below(23)? as i32,
            minute: (rng.below(59)? / 10 * 10) as i32,
            enabled: rng.below(if watch { 15 } else { 6 })? == 1,
            since: -1.,
            suppress: -1,
        }))
    }

    pub(in crate::server::inventory) fn initial(
        self,
        defs: &Definitions,
        registry: u16,
        id: i32,
        condition: u8,
    ) -> Option<Vec<u8>> {
        let d = defs.loot_definition(registry)?;
        if d.family != "alarmclock"
            || !matches!(d.name.as_str(), "Pocketwatch" | "AlarmClock2")
            || id <= 0
            || condition > d.maximum
            || !(0..23).contains(&self.hour)
            || self.since != -1.
            || self.suppress != -1
        {
            return None;
        }
        let mut data = registry.to_be_bytes().to_vec();
        data.push(255);
        data.extend(id.to_be_bytes());
        if condition == d.maximum {
            data.push(0x40);
        } else {
            data.extend([0x44, condition]);
        }
        data.extend(0x0200_0000u32.to_be_bytes());
        data.extend(self.bytes());
        (defs.describe(&data)?.alarm == Some(self)).then_some(data)
    }
    fn checked(self) -> Option<Self> {
        let valid_time =
            (0..24).contains(&self.hour) && (0..60).contains(&self.minute) && self.minute % 10 == 0;
        let unset = self.hour == -1 && self.minute == -1 && !self.enabled;
        ((valid_time || unset)
            && (self.suppress == -1 || (0..60).contains(&self.suppress) && self.suppress % 10 == 0)
            && (self.since == -1. || (self.enabled && self.since.is_finite() && self.since >= 0.)))
            .then_some(self)
    }
    pub(super) fn decode(d: &Definition, flags: u32, b: &[u8]) -> Option<Self> {
        d.alarm.as_ref()?;
        let mut b = trailer(flags, b)?;
        if d.family == "alarmclockclothing" {
            let mask = byte(&mut b)?;
            if mask & !63 != 0 {
                return None;
            }
            if mask & 1 != 0 {
                stock::text(&mut b, 512)?;
            }
            for _ in 0..(mask & 30).count_ones() {
                if !f32::from_bits(stock::int(&mut b)?).is_finite() {
                    return None;
                }
            }
            if mask & 32 != 0 {
                let patches = usize::from(byte(&mut b)?);
                if patches > 17 {
                    return None;
                }
                take(&mut b, patches * 8)?;
            }
        }
        let saved = Self {
            hour: integer(&mut b)?,
            minute: integer(&mut b)?,
            enabled: match byte(&mut b)? {
                0 => false,
                1 => true,
                _ => return None,
            },
            since: f32::from_bits(stock::int(&mut b)?),
            suppress: integer(&mut b)?,
        }
        .checked()?;
        b.is_empty().then_some(saved)
    }
    pub(in crate::server::inventory) fn bytes(self) -> [u8; 17] {
        let mut out = [0u8; 17];
        out[..4].copy_from_slice(&self.hour.to_be_bytes());
        out[4..8].copy_from_slice(&self.minute.to_be_bytes());
        out[8] = u8::from(self.enabled);
        out[9..13].copy_from_slice(&self.since.to_be_bytes());
        out[13..].copy_from_slice(&self.suppress.to_be_bytes());
        out
    }
    pub(in crate::server::inventory) fn pack(self) -> i64 {
        i64::from(self.hour + 1)
            | (i64::from(self.minute + 1) << 5)
            | (i64::from(self.suppress + 1) << 11)
            | (i64::from(self.enabled) << 17)
            | (i64::from(self.since.to_bits()) << 18)
    }
    pub(in crate::server::inventory) fn unpack(v: i64) -> Option<Self> {
        let saved = Self {
            hour: (v & 31) as i32 - 1,
            minute: ((v >> 5) & 63) as i32 - 1,
            suppress: ((v >> 11) & 63) as i32 - 1,
            enabled: v & (1 << 17) != 0,
            since: f32::from_bits(u32::try_from(v >> 18).ok()?),
        }
        .checked()?;
        (saved.pack() == v).then_some(saved)
    }
}

pub(super) fn key(d: &Definition, flags: u32, b: &[u8]) -> Option<(i32, i8)> {
    if d.family != "key" {
        return None;
    }
    let mut b = trailer(flags, b)?;
    let id = integer(&mut b)?;
    let copies = byte(&mut b)? as i8;
    // The Java loader randomizes -1. Never turn this sentinel into a
    // reusable authority or derive a building code from the physical ID.
    (b.is_empty() && id != -1 && copies >= 0).then_some((id, copies))
}

// At entry, fields up to and including custom weight have been consumed.
pub(super) fn trailer(flags: u32, mut b: &[u8]) -> Option<&[u8]> {
    for (flag, width) in [
        (256, 4),
        (1024, 8),
        (2048, 3),
        (4096, 0),
        (8192, 4),
        (32768, 0),
        (2097152, 4),
        (4194304, 2),
        (16777216, 4),
        (268435456, 0),
        (536870912, 4),
        (1073741824, 12),
    ] {
        if flags & flag != 0 {
            if width == 0 {
                stock::text(&mut b, 512)?;
            } else {
                take(&mut b, width)?;
            }
        }
    }
    Some(b)
}
