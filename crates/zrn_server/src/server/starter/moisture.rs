//! Only the three pristine garments in the issued kit qualify. Unknown
//! InventoryItem extensions may be retained by the kit, never rewritten.
use super::*;

struct Field {
    id: i32,
    length_at: usize,
    length: u32,
    header: usize,
    at: usize,
    wet: f32,
}
impl Field {
    fn locate(body: &[u8], item: &Worn<'_>) -> Option<Self> {
        if !item.intact {
            return None;
        }
        let length_at = item.id_offset.checked_sub(7)?;
        let mut data = body.get(length_at..)?;
        let length = u32be(&mut data)?;
        let mut b = take(&mut data, length as usize)?;
        take(&mut b, 3)?;
        let id = u32be(&mut b)? as i32;
        if byte(&mut b)? != 0x48 || take(&mut b, item.visual.len())? != item.visual {
            return None;
        }
        // No custom weight or entity extensions. Step over known color,
        // initialization, favorite, texture, model and rotation attributes.
        let extra = u32be(&mut b)?;
        if extra & !0x7200_4800 != 0 {
            return None;
        }
        if extra & 0x800 != 0 {
            take(&mut b, 3)?;
        }
        if extra & 0x1000_0000 != 0 {
            string(&mut b, 256)?;
        }
        if extra & 0x2000_0000 != 0 {
            take(&mut b, 4)?;
        }
        if extra & 0x4000_0000 != 0 {
            take(&mut b, 12)?;
        }
        let end = length_at + 4 + length as usize;
        let header = end - b.len();
        let bits = byte(&mut b)?;
        if bits & !31 != 0 {
            return None;
        }
        if bits & 1 != 0 {
            string(&mut b, 256)?;
        }
        take(&mut b, 4 * (bits & 6).count_ones() as usize)?;
        let at = end - b.len();
        let wet = if bits & 8 != 0 {
            f32::from_bits(u32be(&mut b)?)
        } else {
            0.
        };
        if bits & 16 != 0 {
            take(&mut b, 4)?;
        }
        (b.is_empty() && (0.0..=100.).contains(&wet)).then_some(Self {
            id,
            length_at,
            length,
            header,
            at,
            wet,
        })
    }
    fn replace(&self, body: &mut Vec<u8>, wet: f32) {
        if self.wet == wet {
            return;
        }
        let had = body[self.header] & 8 != 0;
        let n = if wet == 0. {
            body[self.header] &= !8;
            body.drain(self.at..self.at + 4);
            self.length - 4
        } else {
            body[self.header] |= 8;
            let old = if had { 4 } else { 0 };
            body.splice(self.at..self.at + old, wet.to_be_bytes());
            self.length + 4 - old as u32
        };
        body[self.length_at..self.length_at + 4].copy_from_slice(&n.to_be_bytes());
    }
}

// Match the pristine issued order across physiology and event snapshots.
pub(in crate::server) struct Layer {
    pub area: f32,
    pub absorption: f32,
    pub insulation: f32,
    pub wind: f32,
    pub running: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::server) struct Garments {
    ids: [i32; 3],
    pub(in crate::server) wet: [f32; 3],
}
// Inventory identity follows the physical item, even if a save
// reorders the slots or the player no longer carries the kit.
pub(in crate::server) struct ClothingWetnessSync {
    last: u64,
    previous: Option<Garments>,
}
fn wet_step(value: f32) -> u8 {
    // PZMath.ceil uses float addition before truncation.
    (value + 0.999_999_9_f32) as u8
}
impl ClothingWetnessSync {
    pub(in crate::server) fn new(ms: u64) -> Self {
        Self { last: ms, previous: None }
    }
    pub(in crate::server) fn update(
        &mut self, ms: u64, online: i16, current: Option<Garments>,
    ) -> Option<Vec<u8>> {
        let elapsed = ms.saturating_sub(self.last);
        if elapsed <= 3000 {
            return None;
        }
        self.last = if elapsed > 9000 { ms } else { self.last.saturating_add(3000) };
        let previous = std::mem::replace(&mut self.previous, current);
        let current = current?;
        let mut sent = current.ids.map(|id| {
            previous.and_then(|old| {
                let i = old.ids.iter().position(|&other| other == id)?;
                Some(wet_step(old.wet[i]))
            }).unwrap_or(0)
        });
        current.wetness_frame(online, &mut sent)
    }
}
impl Garments {
    pub(in crate::server) const LAYERS: [Layer; 3] = [
        Layer {
            area: 5.,
            absorption: 1.,
            insulation: 0.2,
            wind: 0.05,
            running: 1.,
        },
        Layer {
            area: 5.,
            absorption: 1.,
            insulation: 0.7,
            wind: 0.55,
            running: 0.98,
        },
        Layer {
            area: 2.,
            absorption: 0.75,
            insulation: 0.25,
            wind: 0.25,
            running: 0.95,
        },
    ];
    pub(in crate::server) fn identity(&self, i: usize) -> (i32, &'static str, &'static str) {
        (self.ids[i], bake::KIT[i], LOCATIONS[i])
    }
    pub(in crate::server) fn display_weight(&self, i: usize) -> f32 {
        // None of the three templates overrides Weight or WeightWet.
        // Equipped and carried mass are based on dry actual weight.
        1. + 0.25 * (self.wet[i] / 100.)
    }
    fn fields(body: &[u8]) -> Option<[Field; 3]> {
        let kit = Kit::parse(body)?;
        let field = |index: usize| Field::locate(body, &kit.items[index]);
        Some([field(0)?, field(1)?, field(2)?])
    }
    pub(in crate::server) fn from_kit(body: &[u8]) -> Option<Self> {
        let fields = Self::fields(body)?;
        Some(Self {
            ids: std::array::from_fn(|i| fields[i].id),
            wet: fields.map(|field| field.wet),
        })
    }
    pub(in crate::server) fn save_moisture(&self, body: &[u8]) -> Option<Vec<u8>> {
        let fields = Self::fields(body)?;
        let mut changed = body.to_vec();
        // Work backwards so conditional fields cannot shift earlier offsets.
        for (i, field) in fields.iter().enumerate().rev() {
            if field.id != self.ids[i] || !(0.0..=100.).contains(&self.wet[i]) {
                return None;
            }
            field.replace(&mut changed, self.wet[i]);
        }
        (Self::from_kit(&changed)? == *self).then_some(changed)
    }
    pub(in crate::server) fn wring_time(body: &[u8], id: i32) -> Option<u64> {
        let garments = Self::from_kit(body)?;
        let index = garments.ids.iter().position(|&physical| physical == id)?;
        let wet = garments.wet[index];
        (wet > 10. && dressed(body)? & (1 << index) == 0).then_some((wet * 5.).ceil() as u64 * 20)
    }
    pub(in crate::server) fn wring(
        body: &[u8],
        id: i32,
        online: i16,
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        let mut garments = Self::from_kit(body)?;
        let index = garments.ids.iter().position(|&physical| physical == id)?;
        Self::wring_time(body, id)?;
        // Resolve the special shoes slot from the issued item order.
        // Loose garments may have dried further during the action.
        garments.wet[index] = garments.wet[index].min(if index == 2 { 60. } else { 10. });
        let changed = garments.save_moisture(body)?;
        let mut last = garments.wet.map(wet_step);
        last[index] = u8::MAX;
        let frame = garments.wetness_frame(online, &mut last)?;
        Some((changed, frame))
    }
    pub(in crate::server) fn wetness_frame(
        &self,
        online: i16,
        sent: &mut [u8; 3],
    ) -> Option<Vec<u8>> {
        let mut frame = crate::server::network_frame::PacketKind::ClothingWetness.start_packet();
        frame.extend(online.to_be_bytes());
        frame.push(0);
        for ((id, wet), prior) in self.ids.into_iter().zip(self.wet).zip(sent) {
            let now = wet_step(wet);
            if *prior != now {
                frame[5] += 1;
                frame.extend(id.to_be_bytes());
                frame.extend(wet.to_be_bytes());
                *prior = now;
            }
        }
        (frame[5] != 0).then_some(frame)
    }
}
