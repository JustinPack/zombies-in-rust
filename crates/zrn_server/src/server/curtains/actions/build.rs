//! Packet 123 is BuildAction, not NetTimedAction. Decode the one stock
//! ISBuildIsoEntity recipe we implement, never resolve a script by name.
use super::*;
fn read<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (v, rest) = b.split_at_checked(N)?;
    *b = rest;
    v.try_into().ok()
}
fn coord(b: &mut &[u8], range: std::ops::Range<i32>) -> Option<i32> {
    let n = f32::from_be_bytes(read(b)?);
    (n.is_finite() && n.fract() == 0. && range.contains(&(n as i32))).then_some(n as i32)
}
fn field(b: &mut &[u8], key: &[u8], tag: u8) -> Option<()> {
    *b = b.strip_prefix(&[1])?;
    if text(b)? != key {
        return None;
    }
    *b = b.strip_prefix(&[tag])?;
    Some(())
}
// The client supplies a list of UI containers. Consume their bounded wire
// extents, but do not grant access or use any of them as a material source.
fn containers(b: &mut &[u8]) -> Option<()> {
    let n = u32::from_be_bytes(read(b)?);
    if n > 64 {
        return None;
    }
    for _ in 0..n {
        let [9, kind] = read(b)? else { return None };
        let len = match kind {
            0 => 0,
            1 | 3 => 11,
            2 | 4 | 6 => 13,
            5 => 17,
            7 | 8 => {
                if read::<2>(b)? != [0, 0] {
                    return None;
                }
                if kind == 8 { 4 } else { 0 }
            }
            9 => {
                let [.., n] = read::<10>(b)?;
                if n > 64 {
                    return None;
                }
                usize::from(n) * 8
            }
            _ => return None,
        };
        *b = b.get(len..)?;
    }
    Some(())
}
pub(super) fn parse(mut b: &[u8], who: i16) -> Option<Request> {
    // PacketTypes instantiates a fresh BuildActionPacket only when
    // shouldInstantiate() is true; the stock override is true.
    if !crate::native_methods::migrated_71941900246bdd950fcd() {
        return None;
    }
    let [tx, 1, 0, 0] = read(&mut b)? else {
        return None;
    };
    if tx == 0 {
        return None;
    }
    let tile = (
        coord(&mut b, 0..32768)?,
        coord(&mut b, 0..32768)?,
        coord(&mut b, -32..32)?,
    );
    let [north] = read(&mut b)?;
    let sprite = text(&mut b)?;
    let count = u32::from_be_bytes(read(&mut b)?);
    if !matches!(count, 2 | 3) {
        return None;
    }
    field(&mut b, b"Type", 1)?;
    if text(&mut b)? != b"ISBuildIsoEntity" {
        return None;
    }
    const NAME: &[u8] = b"BarricadePlanks";
    if count == 3 {
        field(&mut b, b"Name", 1)?;
        if text(&mut b)? != NAME {
            return None;
        }
    }
    field(&mut b, b"Arguments", 4)?;
    if u32::from_be_bytes(read(&mut b)?) != 4 {
        return None;
    }
    field(&mut b, b"character", 8)?;
    if read::<2>(&mut b)? != who.to_be_bytes() || read::<1>(&mut b)? != [0] {
        return None;
    }
    field(&mut b, b"objectInfo", 18)?;
    if text(&mut b)? != NAME {
        return None;
    }
    field(&mut b, b"nSprite", 2)?;
    let (dir, expected) = match f64::from_be_bytes(read(&mut b)?) {
        1.0 => (1, b"carpentry_01_8"),
        2.0 => (2, b"carpentry_01_9"),
        3.0 => (3, b"carpentry_01_0"),
        4.0 => (4, b"carpentry_01_1"),
        _ => return None,
    };
    // getSprite can fall back to the parent object's absent cursor sprite.
    // In all cases the entity face is authoritative, never the display name.
    if (!sprite.is_empty() && sprite != expected)
        || north > 1
        || (dir != 4 && north != u8::from(dir == 2))
    {
        return None;
    }
    field(&mut b, b"containers", 26)?;
    containers(&mut b)?;
    b.is_empty().then_some(Request {
        tx,
        action: Action::Boards(doors::Work::Build),
        site: (tile, dir),
    })
}
