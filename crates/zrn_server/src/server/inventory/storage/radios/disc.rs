//! Direct portable CD actions. The player specifies two identities. Never
//! use the recording number or item type supplied by a device-state report.
use super::super::consolidation::Change;
use super::*;

fn tray(radio: i32) -> Control {
    Control(101, radio, 0)
}
fn inserted(disc: i32) -> Control {
    Control(102, disc, 0)
}
fn ejected(product: i32) -> Control {
    Control(103, product, 0)
}
fn relation(radio: i32, product: i32) -> i64 {
    (i64::from(radio) << 32) | i64::from(product)
}

// Media and battery actions use this same stock four-argument shape. A
// zero source denotes removal. The item to eject comes from device state.
pub(in crate::server::inventory::storage) fn parse_disc(
    online: i16,
    mut b: &[u8],
) -> Option<(i32, i32)> {
    fn arg(b: &mut &[u8], name: &[u8]) -> Option<u8> {
        *b = b.strip_prefix(&[1])?;
        if stock::text(b, 32)? != name {
            return None;
        }
        let (&tag, rest) = b.split_first()?;
        *b = rest;
        Some(tag)
    }
    if b.len() > 320 {
        return None;
    }
    stock::text(&mut b, 128)?;
    if stock::int(&mut b)? != 4 || arg(&mut b, b"character")? != 8 {
        return None;
    }
    b = b.strip_prefix(&online.to_be_bytes())?.strip_prefix(&[0])?;
    if arg(&mut b, b"isRemove")? != 5 {
        return None;
    }
    let (&remove, rest) = b.split_first()?;
    b = rest;
    let source = match (remove, arg(&mut b, b"secondaryItem")?) {
        (1, 27) => 0,
        (0, 6) if matches!(Address::read(&mut b)?, Address::Player(0)) => {
            let id = i32::try_from(stock::int(&mut b)?).ok()?;
            (id > 0).then_some(id)?
        }
        _ => return None,
    };
    let device = match arg(&mut b, b"parameter")? {
        0 => i32::from_be_bytes(b.try_into().ok()?),
        2 => {
            let n = f64::from_be_bytes(b.try_into().ok()?);
            if !n.is_finite() || n != f64::from(n as i32) {
                return None;
            }
            n as i32
        }
        _ => return None,
    };
    (device > 0 && device != source).then_some((source, device))
}

fn disc_index(defs: &Definitions, item: &Stored) -> Option<i16> {
    let data = item.group.get(8..)?;
    let d = defs.describe(data)?;
    let recording = d.recorded?;
    let registry = defs.registry("Base.Disc_Retail")?;
    // Ejection reconstructs a new item from the stock recording alone.
    // An original with extra metadata cannot round-trip through that step.
    let pristine = defs.recording_data(registry, item.control.1, d.condition, recording.index)?;
    (data == pristine.as_slice() && recording.media_type == 0).then_some(recording.index)
}

fn device(defs: &Definitions, item: &Stored) -> Option<RadioState> {
    let d = defs.describe(item.group.get(8..)?)?;
    let spec = d.definition.radio.as_ref()?;
    if !spec.enabled() || spec.media != 0 || d.condition == 0 {
        return None;
    }
    d.radio
}

fn set_media(defs: &Definitions, item: &mut Stored, index: Option<i16>) -> Option<RadioState> {
    let old = device(defs, item)?;
    if old.media_index.is_some() == index.is_some() {
        return None;
    }
    old.write_disc(&mut item.group, index)?;
    let new = device(defs, item)?;
    (new.media_index == index && settings(&old) == settings(&new) && old.power == new.power)
        .then_some(new)
}

fn make_disc(
    defs: &Definitions,
    id: i32,
    registry: u16,
    condition: u8,
    index: i16,
) -> Option<Stored> {
    let data = defs.recording_data(registry, id, condition, index)?;
    let item = materials::stored(id, defs.kind(&data)?, &data);
    (disc_index(defs, &item)? == index).then_some(item)
}

pub(in crate::server::inventory::storage) fn restore_ejection(
    storage: &Storage,
    defs: &Definitions,
    controls: &Controls,
    source: i64,
    id: i32,
    registry: u16,
    condition: u8,
) -> Option<Stored> {
    let source = i32::try_from(source).ok()?;
    // Previously created inputs have already been reconstructed in order.
    let old = storage.materials.get(&source)?;
    if controls.get(inserted(source))? as i32 != id
        || controls.get(old.control)? != 0
        || controls.get(Control(46, id, 0)).is_some()
        || controls.get(Control(96, id, 0)).is_some()
    {
        return None;
    }
    let index = disc_index(defs, old)?;
    let disc = make_disc(defs, id, registry, condition, index)?;
    if controls.revision(disc.control) == 1 && controls.get(disc.control)? <= 0 {
        return None;
    }
    Some(disc)
}

// Each insertion consumes exactly one disc. Its immutable device ID may
// acquire one ejected successor. The sum of those revisions must equal the
// device's tray revision, including completed insert/remove cycles.
pub(super) fn restore_discs(
    storage: &mut Storage,
    defs: &Definitions,
    c: &Controls,
) -> io::Result<()> {
    let mut trays = BTreeMap::<i32, (i64, Option<i32>)>::new();
    for (key @ Control(kind, id, slot), value) in c.entries() {
        if !(101..=103).contains(&kind) {
            continue;
        }
        if id <= 0 || slot != 0 || value < 0 {
            return Err(invalid());
        }
        match kind {
            101 => {
                trays.entry(id).or_default();
            }
            102 => {
                let radio = (value >> 32) as i32;
                let next = value as i32;
                let disc = storage.materials.get(&id).ok_or_else(invalid)?;
                if radio <= 0
                    || next < 0
                    || c.revision(key) != 1 + i64::from(next != 0)
                    || c.get(disc.control) != Some(0)
                    || c.revision(disc.control) < 2
                    || disc_index(defs, disc).is_none()
                    || [33, 45, 48, 95]
                        .into_iter()
                        .any(|k| c.get(Control(k, id, 0)).is_some())
                {
                    return Err(invalid());
                }
                let (changes, loaded) = trays.entry(radio).or_default();
                *changes += c.revision(key);
                if next == 0 {
                    if loaded.replace(id).is_some() {
                        return Err(invalid());
                    }
                } else if c.get(ejected(next)) != Some(i64::from(id)) {
                    return Err(invalid());
                }
            }
            103 => {
                let old = i32::try_from(value).map_err(|_| invalid())?;
                let reg = defs.registry("Base.Disc_Retail").ok_or_else(invalid)?;
                if old <= 0
                    || old == id
                    || c.revision(key) != 1
                    || c.get(inserted(old)).map(|n| n as i32) != Some(id)
                    || c.get(Control(25, id, i32::from(reg))).is_none()
                {
                    return Err(invalid());
                }
            }
            _ => unreachable!(),
        }
    }
    for (id, (changes, loaded)) in trays {
        if changes == 0
            || changes != c.revision(tray(id))
            || c.get(tray(id)) != Some(i64::from(loaded.unwrap_or(0)))
        {
            return Err(invalid());
        }
        let index = match loaded {
            Some(source) => {
                Some(disc_index(defs, &storage.materials[&source]).ok_or_else(invalid)?)
            }
            None => None,
        };
        let radio = storage.materials.get_mut(&id).ok_or_else(invalid)?;
        if c.get(radio.control).is_none_or(|at| at == 0)
            || device(defs, radio).is_none_or(|r| r.media_index.is_some())
        {
            return Err(invalid());
        }
        if index.is_some() {
            set_media(defs, radio, index).ok_or_else(invalid)?;
        }
    }
    Ok(())
}

pub(in crate::server::inventory::storage) fn prepare_disc(
    w: &WorldHost<'_>,
    peer: &Peer,
    who: Identity,
    from: i32,
    into: i32,
) -> Option<([i64; 8], Change)> {
    if !meals::delivered(peer)
        || !peer.known_keys.contains(&into)
        || peer
            .out
            .iter()
            .any(|f| matches!(f.as_slice(), [134, 1, 39, ..] | [134, 0, 19, ..]))
    {
        return None;
    }
    let c = &w.controls;
    let defs = &w.pack.items;
    let owner = who.owner.0 as i64;
    let hands = materials::held(c, who.owner);
    let mut radio = w.storage.materials.get(&into)?.clone();
    let prior = device(defs, &radio)?;
    if prior.on || w.storage.parents.contains_key(&into) || c.get(radio.control)? != owner {
        return None;
    }
    let current = i32::try_from(c.get(tray(into)).unwrap_or(0)).ok()?;
    let remove = from == 0;
    if (current > 0) != remove || prior.media_index.is_some() != remove {
        return None;
    }
    let source = if remove { current } else { from };
    let disc = w.storage.materials.get(&source)?;
    let index = disc_index(defs, disc)?;
    if w.storage.parents.contains_key(&source) || hands.contains(&Some(source)) {
        return None;
    }
    let stamp = [
        radio.control,
        tune(into),
        tray(into),
        inserted(source),
        disc.control,
        Control(27, source, 0),
        Control(24, owner as i32, 0),
        Control(24, owner as i32, 1),
    ]
    .map(|key| c.revision(key));
    let mut image = issued(w, who.owner);
    image.remove(&radio.token)?;
    let mut records = BTreeMap::new();
    let mut edits = Vec::new();
    if remove {
        if prior.media_index != Some(index)
            || c.get(disc.control)? != 0
            || c.get(inserted(source))? != relation(into, 0)
            || c.carried(owner as i32).count() >= materials::MAX_CARRIED
        {
            return None;
        }
        let id = w.storage.available_ids(c).next()?;
        let (registry, d) = defs.loot_item("Base.Disc_Retail")?;
        let product = make_disc(defs, id, registry, d.maximum, index)?;
        if image
            .insert(product.token, (id, product.group.clone()))
            .is_some()
        {
            return None;
        }
        edits.extend([
            (tray(into), 0),
            (inserted(source), relation(into, id)),
            (ejected(id), i64::from(source)),
            (Control(25, id, i32::from(registry)), i64::from(d.maximum)),
            (product.control, owner),
        ]);
        records.insert(id, product);
    } else {
        if !peer.known_keys.contains(&source)
            || c.get(disc.control)? != owner
            || c.get(inserted(source)).is_some()
        {
            return None;
        }
        image.remove(&disc.token)?;
        edits.extend([
            (tray(into), i64::from(source)),
            (inserted(source), relation(into, 0)),
            (disc.control, 0),
        ]);
    }
    let next = set_media(defs, &mut radio, (!remove).then_some(index))?;
    image.insert(radio.token, (into, radio.group.clone()));
    records.insert(into, radio);
    let profile = w.records.get(&who.owner)?.profile.as_ref()?;
    can_receive(&profile.body, &image, hands, remove)?;
    let update = part_frame(who, hands, into, 7, &next);
    Some((
        stamp,
        Change {
            records,
            edits,
            frames: vec![update],
            hands: false,
        },
    ))
}
