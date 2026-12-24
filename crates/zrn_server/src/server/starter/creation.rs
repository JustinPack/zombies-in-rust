//! The server issues a neutral starter descriptor. Proposals can select
//! cosmetic scalar fields but never supply clothing or asset names.
use super::*;
use crate::server::survival::progression;

// The supported build is the empty-selection branch in applyTraits.
// Both passive perks receive five levels and the descriptor stores
// learning boosts capped at three. No client-supplied perks are granted.
const PASSIVES: [&str; 2] = ["Fitness", "Strength"];
const LEVEL: u8 = 5;
const BOOST: u8 = 3;

pub(super) fn proposal(b: &mut &[u8]) -> Option<()> {
    (string(b, 64)? == "base:unemployed" && u32be(b)? == 0 && u32be(b)? == 0).then_some(())
}

#[derive(Clone, Copy)]
pub(in crate::server) enum Boosts {
    Empty,
    Passives,
}
impl Boosts {
    pub(super) fn decode(b: &mut &[u8]) -> Option<Self> {
        match u32be(b)? {
            0 => Some(Self::Empty),
            2 => {
                let first = string(b, 32)?;
                let a = u32be(b)?;
                let second = string(b, 32)?;
                let c = u32be(b)?;
                (a == u32::from(BOOST)
                    && c == a
                    && first != second
                    && PASSIVES.contains(&first)
                    && PASSIVES.contains(&second))
                .then_some(Self::Passives)
            }
            _ => None,
        }
    }
    pub(in crate::server) fn perk(&self, skill: &str) -> u8 {
        if matches!(self, Self::Passives) && PASSIVES.contains(&skill) {
            BOOST
        } else {
            0
        }
    }
}

fn finite(b: &mut &[u8]) -> Option<()> {
    f32::from_bits(u32be(b)?).is_finite().then_some(())
}
fn short_count(b: &mut &[u8]) -> Option<usize> {
    usize::try_from(i16::from_be_bytes(take(b, 2)?.try_into().ok()?)).ok()
}
fn worn_proposal(b: &mut &[u8]) -> Option<()> {
    for _ in 0..short_count(b)? {
        string(b, 128)?;
        string(b, 256)?;
        string(b, 512)?;
        for _ in 0..4 {
            finite(b)?;
        }
        take(b, 8)?;
        for _ in 0..4 {
            finite(b)?;
        }
    }
    Some(())
}
struct Look {
    hair: Option<[u8; 3]>,
    body_hair: u8,
    texture: u8,
}

fn visual_proposal(b: &mut &[u8], female: bool) -> Option<Look> {
    let bits = byte(b)?;
    if bits & !0x7e != 0 {
        return None;
    }
    let hair = if bits & 4 != 0 {
        Some(take(b, 3)?.try_into().ok()?)
    } else {
        None
    };
    // One picker controls the natural and current hair and beard colors.
    // Skin is selected by index, never by a skin tint or texture name.
    take(b, 3 * (bits & 10).count_ones() as usize)?;
    let body_hair = match byte(b)? {
        0 if !female => 0,
        0 | 255 => 255,
        _ => return None,
    };
    let texture = byte(b)?;
    if !matches!(texture, 0..=4 | 255) {
        return None;
    }
    byte(b)?; // rot stage belongs to the template
    for _ in 0..(bits & 112).count_ones() {
        string(b, 256)?;
    }
    arrays(b, 3)?;
    let count = i8::try_from(byte(b)?).ok()?;
    for _ in 0..count {
        let flags = byte(b)?;
        if flags & !31 != 0 {
            return None;
        }
        for _ in 0..3 {
            string(b, 256)?;
        }
        if flags & 1 != 0 {
            take(b, 3)?;
        }
        take(b, (flags & 6).count_ones() as usize)?;
        if flags & 8 != 0 {
            finite(b)?;
        }
        if flags & 16 != 0 {
            string(b, 256)?;
        }
        arrays(b, 6)?;
    }
    string(b, 256)?;
    let natural = byte(b)?;
    if natural & !6 != 0 {
        return None;
    }
    take(b, 3 * natural.count_ones() as usize)?;
    Some(Look {
        hair,
        body_hair,
        texture,
    })
}

pub(super) struct Appearance {
    pitch: f32,
    voice: u8,
    look: Look,
}

pub(super) fn choices(mut b: &[u8], female: bool) -> Option<Appearance> {
    let pitch = f32::from_bits(u32be(&mut b)?);
    if !pitch.is_finite() {
        return None;
    }
    let pitch = pitch.clamp(-100., 100.);
    let voice = (u32be(&mut b)? as i32).clamp(0, 3) as u8;
    worn_proposal(&mut b)?;
    let look = visual_proposal(&mut b, female)?;
    (short_count(&mut b)? == 0 && b.is_empty()).then_some(Appearance { pitch, voice, look })
}

impl Look {
    // Keep the prepared model strings, skin tint, three surface arrays and
    // rot state. All offsets here refer to the server-owned visual alone.
    fn customize(&self, original: &[u8]) -> Option<Vec<u8>> {
        let mut b = original;
        let flags = byte(&mut b)?;
        let prior = take(&mut b, 3 * (flags & 6).count_ones() as usize)?;
        let skin = take(&mut b, 3 * (flags & 8).count_ones() as usize)?;
        let mut visual = Vec::with_capacity(original.len() + 12);
        if let Some(rgb) = self.hair {
            visual.push(flags | 6);
            visual.extend(rgb);
            visual.extend(rgb);
        } else {
            visual.push(flags);
            visual.extend_from_slice(prior);
        }
        visual.extend_from_slice(skin);
        byte(&mut b)?;
        let texture = byte(&mut b)?;
        visual.push(self.body_hair);
        visual.push(if self.texture == 255 {
            texture
        } else {
            self.texture
        });
        let rest = b;
        byte(&mut b)?;
        for _ in 0..(flags & 112).count_ones() {
            string(&mut b, 128)?;
        }
        arrays(&mut b, 3)?;
        if byte(&mut b)? != 0 {
            return None;
        }
        string(&mut b, 128)?;
        visual.extend_from_slice(&rest[..rest.len() - b.len()]);
        if let Some(rgb) = self.hair {
            visual.push(6);
            visual.extend(rgb);
            visual.extend(rgb);
        } else {
            visual.extend_from_slice(b);
        }
        Some(visual)
    }
}

pub(super) fn apply(body: &mut Vec<u8>, appearance: Appearance) -> Option<()> {
    let kit = Kit::parse(body)?;
    if !matches!(kit.boosts, Boosts::Empty) {
        return None;
    }
    let mut table = (PASSIVES.len() as u32).to_be_bytes().to_vec();
    for skill in PASSIVES {
        put_text(&mut table, skill);
        table.extend(u32::from(BOOST).to_be_bytes());
    }
    let range = kit.boost_range;
    let visual = kit.visual;
    let fields = appearance.look.customize(body.get(visual.clone())?)?;
    let at = visual.start;
    body[at - 8..at - 4].copy_from_slice(&appearance.pitch.to_be_bytes());
    body[at - 4..at].copy_from_slice(&u32::from(appearance.voice).to_be_bytes());
    body.splice(visual, fields);
    body.splice(range, table);
    progression::starting_build(body, PASSIVES, LEVEL, appearance.voice)
}
