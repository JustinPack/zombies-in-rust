//! NetTimedAction takes constructor parameters in declaration order. The
//! manual input map is unordered and its keys are zero-based IO indices.
use super::*;

fn byte(b: &mut &[u8]) -> Option<u8> {
    let (&v, rest) = b.split_first()?;
    *b = rest;
    Some(v)
}
fn param(b: &mut &[u8], name: &[u8]) -> Option<u8> {
    (byte(b)? == 1 && stock::text(b, 64)? == name).then_some(())?;
    byte(b)
}
fn number(tag: u8, b: &mut &[u8]) -> Option<f64> {
    match tag {
        0 => Some(f64::from(stock::int(b)? as i32)),
        2 => {
            let (data, tail) = b.split_at_checked(8)?;
            *b = tail;
            Some(f64::from_be_bytes(data.try_into().ok()?))
        }
        28 => Some(f64::from(f32::from_bits(stock::int(b)?))),
        _ => None,
    }
}
fn items(b: &mut &[u8], limit: usize) -> Option<Vec<i32>> {
    let count = stock::int(b)? as usize;
    if count == 0 || count > limit {
        return None;
    }
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        if byte(b)? != 6 || !matches!(Address::read(b)?, Address::Player(0)) {
            return None;
        }
        let id = i32::try_from(stock::int(b)?).ok()?;
        if id == 0 {
            return None;
        }
        ids.push(id);
    }
    Some(ids)
}
fn manual(tag: u8, b: &mut &[u8]) -> Option<(Vec<i32>, Vec<u8>)> {
    match tag {
        27 => return Some(Default::default()),
        5 if byte(b)? == 0 => return Some(Default::default()),
        4 => (),
        _ => return None,
    }
    let count = stock::int(b)? as usize;
    if count > 64 {
        return None;
    }
    let mut slots = vec![None; count];
    let mut remaining = 64;
    for _ in 0..count {
        let index = number(byte(b)?, b)?;
        if !(0.0..count as f64).contains(&index) || index.fract() != 0.0 || byte(b)? != 26 {
            return None;
        }
        let input = items(b, remaining)?;
        remaining -= input.len();
        if slots[index as usize].replace(input).is_some() {
            return None;
        }
    }
    let mut ids = Vec::new();
    let mut sizes = Vec::new();
    for slot in slots {
        let input = slot?;
        sizes.push(input.len() as u8);
        ids.extend(input);
    }
    Some((ids, sizes))
}
pub(super) fn parse(tx: u8, online: i16, mut b: &[u8]) -> Option<Request> {
    if tx == 0 || b.len() > 8192 {
        return None;
    }
    stock::text(&mut b, 128)?;
    if stock::int(&mut b)? != 10 || param(&mut b, b"character")? != 8 {
        return None;
    }
    // Type 8 writes the complete PlayerID, including the local player index.
    b = b.strip_prefix(&online.to_be_bytes())?.strip_prefix(&[0])?;
    if param(&mut b, b"craftRecipe")? != 25 {
        return None;
    }
    let full = std::str::from_utf8(stock::text(&mut b, 128)?)
        .ok()?
        .to_owned();
    if full.strip_prefix("Base.")?.is_empty() || full.chars().any(char::is_control) {
        return None;
    }
    // The list of nearby containers is a search hint. It confers no
    // access. Only direct carried inputs are accepted below.
    let mut personal = false;
    match param(&mut b, b"containers")? {
        27 => (),
        26 => {
            let n = stock::int(&mut b)?;
            if n > 128 {
                return None;
            }
            for _ in 0..n {
                if byte(&mut b)? != 9 {
                    return None;
                }
                personal |= matches!(Address::read(&mut b)?, Address::Player(0));
            }
        }
        _ => return None,
    }
    if param(&mut b, b"isoObject")? != 27 || param(&mut b, b"craftBench")? != 27 {
        return None;
    }
    let (chosen, sizes) = manual(param(&mut b, b"manualInputs")?, &mut b)?;
    let ids = match param(&mut b, b"items")? {
        26 => {
            let listed = items(&mut b, 64)?;
            if !chosen.is_empty() && listed != chosen {
                return None;
            }
            listed
        }
        27 if !chosen.is_empty() => chosen,
        _ => return None,
    };
    let reference = match param(&mut b, b"recipeItem")? {
        27 => None,
        6 if personal && matches!(Address::read(&mut b)?, Address::Player(0)) => {
            let id = i32::try_from(stock::int(&mut b)?).ok()?;
            if id == 0 || ids.contains(&id) {
                return None;
            }
            Some(id)
        }
        _ => return None,
    };
    if ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
        || number(param(&mut b, b"variableInputRatio")?, &mut b)? != 1.
    {
        return None;
    }
    let eat = number(param(&mut b, b"eatPercentage")?, &mut b)?;
    if ![0., 25., 50., 100.].contains(&eat) || !b.is_empty() {
        return None;
    }
    Some(Request {
        tx,
        full,
        ids,
        sizes,
        reference,
        eat: eat as u8,
    })
}

// The wire table is built entirely from the revalidated kept item and
// host entropy. A request cannot set the speaker, roll or translated name.
pub(super) fn say_text(
    online: i16, announcement: &recipes::Announcement,
    translations: Option<&crate::server::lua::TranslationCatalog>,
) -> io::Result<Vec<u8>> {
    let mut random = loot::Random::new();
    let (kind, entries) = match announcement {
        recipes::Announcement::Card => {
            let card = recipes::card_name(random.below(52)? as u8);
            (4., vec![("text", card)])
        }
        recipes::Announcement::Die { sides, item } => {
            let roll = 1 + random.below(*sides)?;
            let fallback = match item.as_str() {
                "Dice" => "Dice".to_owned(),
                "Dice_00" => "Dice - Percentile".to_owned(),
                "Dice_Bone" => "Dice - Bone".to_owned(),
                "Dice_Wood" => "Dice - Wood".to_owned(),
                _ => format!("Dice - {sides}-sided"),
            };
            let label = translations
                .and_then(|catalog| catalog.dice_roll_label(item, &fallback))
                .unwrap_or_else(|| format!("With a {fallback}"));
            (1., vec![("rollText", roll.to_string()), ("diceNameText", label)])
        }
    };
    let mut out = crate::server::network_frame::PacketKind::ClientCommand.start_packet();
    stock::utf(&mut out, b"recipe");
    stock::utf(&mut out, b"SayText");
    out.push(1);
    out.extend((2 + entries.len() as u32).to_be_bytes());
    for (key, value) in [("onlineID", f64::from(online)), ("type", kind)] {
        out.push(0);
        stock::utf(&mut out, key.as_bytes());
        out.push(1);
        out.extend(value.to_be_bytes());
    }
    for (key, value) in entries {
        out.push(0);
        stock::utf(&mut out, key.as_bytes());
        out.push(0);
        stock::utf(&mut out, value.as_bytes());
    }
    Ok(out)
}

// The client queues ISEatFoodAction after seeing the created physical ID.
// This command never performs a serving or changes nutrition on its own.
pub(super) fn open_mystery_can(id: i32) -> Vec<u8> {
    let mut out = crate::server::network_frame::PacketKind::ClientCommand.start_packet();
    stock::utf(&mut out, b"recipe");
    stock::utf(&mut out, b"OpenMysteryCan");
    out.push(1);
    out.extend(1u32.to_be_bytes());
    out.push(0);
    stock::utf(&mut out, b"itemId");
    out.push(1);
    out.extend(f64::from(id).to_be_bytes());
    out
}

pub(super) fn open_and_eat(online: i16, id: i32, percent: u8) -> Vec<u8> {
    let mut out = crate::server::network_frame::PacketKind::ClientCommand.start_packet();
    stock::utf(&mut out, b"recipe");
    stock::utf(&mut out, b"openAndEat");
    out.push(1);
    out.extend(3u32.to_be_bytes());
    for (key, value) in [
        ("onlineID", f64::from(online)),
        ("itemId", f64::from(id)),
        ("eatPercentage", f64::from(percent) / 100.),
    ] {
        out.push(0);
        stock::utf(&mut out, key.as_bytes());
        out.push(1);
        out.extend(value.to_be_bytes());
    }
    out
}

pub(super) fn reply(tx: u8, online: i16, status: u8, duration: u64) -> Vec<u8> {
    let mut f = vec![134, 0, 122, tx, status];
    f.extend(online.to_be_bytes());
    if status == 2 {
        f.extend(duration.to_be_bytes());
    }
    f
}
