//! Server-issued starter kit. Parse identity and the neutral build proposal.
//! The server constructs the descriptor and XP table.
//! Only bounded cosmetic choices are applied to the clean server template.
//! Incoming visuals, items, scores and saves are never adopted as images.
mod bake;
mod creation;
mod inactivity;
pub use bake::prepare_starter;
pub(super) use bake::assemble as assemble_starter;
mod moisture;
pub(super) use creation::Boosts;
pub(super) use inactivity::Inactivity;
pub(super) fn profile_names(body:&[u8])->Option<(&str,&str)> {
    let (_,offset)=Inactivity::prefix(body)?;
    let mut descriptor=body.get(offset+4..)?;
    let first=string(&mut descriptor,48)?;
    let last=string(&mut descriptor,48)?;
    (name(first)&&name(last)).then_some((first,last))
}
pub(super) use moisture::{ClothingWetnessSync, Garments};
use ring::digest::{SHA256, digest};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

pub struct Starter {
    bodies: [[Vec<u8>; 2]; 2],
    connected: [Vec<u8>; 4],
}
fn bad() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid stock starter pack; prepare a fresh world",
    )
}
fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = b.split_at_checked(n)?;
    *b = tail;
    Some(head)
}
fn u32be(b: &mut &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(take(b, 4)?.try_into().ok()?))
}
fn string<'a>(b: &mut &'a [u8], max: usize) -> Option<&'a str> {
    let n = u16::from_be_bytes(take(b, 2)?.try_into().ok()?) as usize;
    if n > max {
        return None;
    }
    std::str::from_utf8(take(b, n)?).ok()
}
fn put_text(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s.as_bytes())
}
fn name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.chars()
            .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '.'))
}
impl Starter {
    pub fn load(path: &Path, hash: &[u8]) -> io::Result<Self> {
        let mut b = Vec::new();
        const MAX: usize = 192 << 10;
        File::open(path)?.take(MAX as u64 + 1).read_to_end(&mut b)?;
        Self::decode(&b, hash)
    }
    fn decode(b: &[u8], hash: &[u8]) -> io::Result<Self> {
        const MAX: usize = 192 << 10;
        if !(72..=MAX).contains(&b.len()) {
            return Err(bad());
        }
        let (mut data, sum) = b.split_at(b.len() - 32);
        if digest(&SHA256, data).as_ref() != sum
            || take(&mut data, 8) != Some(b"PZSTART1")
            || take(&mut data, 32) != Some(hash)
        {
            return Err(bad());
        }
        let mut block = || {
            let n = u32be(&mut data).ok_or_else(bad)? as usize;
            Ok::<_, io::Error>(take(&mut data, n).ok_or_else(bad)?.to_vec())
        };
        let male = [block()?, block()?];
        let connected = [block()?, block()?, block()?, block()?];
        let female = [block()?, block()?];
        if !data.is_empty()
            || [&male, &female]
                .iter()
                .any(|s| s[0].len() != 32 || s[1].is_empty())
        {
            return Err(bad());
        }
        // Reject incompatible projections before opening any listener.
        if connected[2].is_empty() {
            return Err(bad());
        }
        for [head, tail] in [&male, &female] {
            let mut sample = head.clone();
            put_text(&mut sample, "Test");
            put_text(&mut sample, "Walker");
            sample.extend(tail);
            Kit::parse(&sample).ok_or_else(bad)?;
        }
        Ok(Self {
            bodies: [male, female],
            connected,
        })
    }
    pub(super) fn verify_inventory(&self) -> io::Result<()> {
        for [head, tail] in &self.bodies {
            let mut sample = head.clone();
            put_text(&mut sample, "Test");
            put_text(&mut sample, "Walker");
            sample.extend(tail);
            project_inventory(&mut sample, std::iter::empty(), [None; 2]).ok_or_else(bad)?;
        }
        Ok(())
    }
    pub fn create(&self, mut b: &[u8]) -> Option<Vec<u8>> {
        // 42.22.2: slot, spawn region, SurvivorDesc, proposed worn items and HumanVisual, traits.
        // Fixed-point spawn profiles skip region selection.
        if !(64..=16_384).contains(&b.len())
            || take(&mut b, 1)? != [0]
            || !matches!(string(&mut b, 64)?, "" | "Muldraugh, KY")
        {
            return None;
        }
        let _descriptor_id = u32be(&mut b)?;
        let first = string(&mut b, 48)?;
        let last = string(&mut b, 48)?;
        if !name(first) || !name(last) {
            return None;
        }
        let torso = string(&mut b, 32)?;
        let sex = u32be(&mut b)?;
        if !matches!((torso, sex), ("Male", 0) | ("Kate" | "Female", 1)) {
            return None;
        }
        creation::proposal(&mut b)?;
        if !matches!(string(&mut b, 32)?, "VoiceMale" | "VoiceFemale") {
            return None;
        }
        let appearance = creation::choices(b, sex == 1)?;
        let [head, tail] = &self.bodies[sex as usize];
        let mut body = Vec::with_capacity(head.len() + tail.len() + 104);
        body.extend_from_slice(head);
        put_text(&mut body, first);
        put_text(&mut body, last);
        body.extend_from_slice(tail);
        creation::apply(&mut body, appearance)?;
        let mut f = vec![0x86, 0, 5, 0];
        f.extend(body);
        Some(f)
    }
    pub(super) fn connected(
        &self,
        id: super::Identity,
        username: &str,
        profile: &super::StockProfile,
        clock: Option<&[u8]>,
        role: &[u8],
    ) -> Option<Vec<u8>> {
        let mut f = crate::server::network_frame::PacketKind::ConnectedPlayer.start_packet();
        if let Some(time) = clock {
            f.extend([0xff, 0xff, 0]);
            f.extend(id.online().to_be_bytes());
            f.extend(time);
        } else {
            f.extend(id.online().to_be_bytes());
        }
        let parts = &self.connected;
        f.extend(id.item_base().to_be_bytes()); // bare hands, distinct from the three worn items
        for v in profile.position.center() {
            f.extend(v.to_be_bytes());
        }
        put_text(&mut f, username);
        if clock.is_none() {
            let kit = Kit::parse(&profile.body)?;
            f.extend(kit.descriptor_visual);
            let (_, mask) = outfit(&profile.body)?;
            f.extend((mask.count_ones() as u16).to_be_bytes());
            for index in ORDER {
                if mask & (1 << index) != 0 {
                    f.extend(kit.items[index].visual);
                }
            }
        }
        f.extend(&parts[1]);
        f.extend(role);
        let (&flags, stats) = parts[2].split_first()?;
        f.push(flags);
        if clock.is_none() {
            // Observer ConnectedPacket carries the complete trait and XP
            // section, even if this particular survivor has no levels.
            f.extend(super::survival::xp(&profile.body)?);
        }
        // ConnectedPacket ends the tag section with hours survived and
        // zombie kills. The baked values only describe a new character.
        let (_, hours, _) = survival_offsets(&profile.body)?;
        f.extend(stats.get(..stats.len().checked_sub(12)?)?);
        f.extend(profile.body.get(hours..hours + 12)?);
        put_text(&mut f, username);
        f.extend(&parts[3]);
        Some(f)
    }
}

struct Worn<'a> {
    id_offset: usize,
    visual: &'a [u8],
    blood: &'a [u8],
    dirt: &'a [u8],
    intact: bool,
}
struct Kit<'a> {
    descriptor_visual: &'a [u8],
    visual: std::ops::Range<usize>,
    blood: &'a [u8],
    boost_range: std::ops::Range<usize>,
    boosts: Boosts,
    items: Vec<Worn<'a>>,
    count_offset: usize,
    items_end: usize,
}
fn byte(b: &mut &[u8]) -> Option<u8> {
    Some(take(b, 1)?[0])
}
fn visual_marks<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let count = byte(b)?;
    if count > 127 {
        return None;
    }
    take(b, usize::from(count))
}
fn arrays(b: &mut &[u8], count: usize) -> Option<()> {
    for _ in 0..count {
        visual_marks(b)?;
    }
    Some(())
}
impl<'a> Kit<'a> {
    // Read only the server-issued v251 kit. No slicing by name searches,
    // no client-provided opaque item or save bytes in a remote announcement.
    fn parse(body: &'a [u8]) -> Option<Self> {
        let (_, descriptor) = Inactivity::prefix(body)?;
        let mut b = body.get(descriptor + 4..)?;
        if !name(string(&mut b, 48)?) || !name(string(&mut b, 48)?) {
            return None;
        }
        let torso = string(&mut b, 32)?;
        if !matches!((torso, u32be(&mut b)?), ("Male", 0) | ("Kate", 1)) {
            return None;
        }
        if string(&mut b, 64)? != "base:unemployed" || u32be(&mut b)? != 0 {
            return None;
        }
        let start = body.len() - b.len();
        let boosts = Boosts::decode(&mut b)?;
        let boost_range = start..body.len() - b.len();
        string(&mut b, 32)?;
        take(&mut b, 8)?;
        let start = body.len() - b.len();
        let flags = byte(&mut b)?;
        if flags & !0x7e != 0 {
            return None;
        }
        take(&mut b, 3 * (1 + (flags & 14).count_ones() as usize))?;
        for _ in 0..(flags & 0x70).count_ones() {
            string(&mut b, 128)?;
        }
        let blood = visual_marks(&mut b)?;
        arrays(&mut b, 2)?;
        if byte(&mut b)? != 0 {
            return None;
        } // no body overlays
        string(&mut b, 128)?;
        let colors = byte(&mut b)?;
        if colors & !6 != 0 {
            return None;
        }
        take(&mut b, 3 * colors.count_ones() as usize)?;
        let visual = start..body.len() - b.len();
        let descriptor_visual = &body[descriptor..visual.end];
        if string(&mut b, 16)? != "none" || take(&mut b, 3)? != [1, 0, 3] {
            return None;
        }
        let count_offset = body.len() - b.len() - 2;
        let mut items = Vec::new();
        for expected in [
            "Base.Tshirt_PoloTINT",
            "Base.Trousers_Denim",
            "Base.Shoes_Black",
        ] {
            if u32be(&mut b)? != 1 {
                return None;
            }
            let size = u32be(&mut b)? as usize;
            let id_offset = body.len() - b.len() + 3;
            let mut item = take(&mut b, size)?;
            take(&mut item, 7)?; // registry, save type, item ID
            if byte(&mut item)? != 0x48 {
                return None;
            }
            let start = item;
            let mask = byte(&mut item)?;
            if mask & !31 != 0 || string(&mut item, 64)? != expected {
                return None;
            }
            string(&mut item, 128)?;
            string(&mut item, 128)?;
            for (bit, n) in [(1, 3), (2, 1), (4, 1), (8, 4)] {
                if mask & bit != 0 {
                    take(&mut item, n)?;
                }
            }
            if mask & 16 != 0 {
                string(&mut item, 128)?;
            }
            let layer_blood = visual_marks(&mut item)?;
            let dirt = visual_marks(&mut item)?;
            let mut intact = true;
            for _ in 0..4 {
                intact &= visual_marks(&mut item)?.iter().all(|v| *v == 0);
            }
            items.push(Worn {
                id_offset,
                visual: &start[..start.len() - item.len()],
                blood: layer_blood,
                dirt,
                intact,
            });
        }
        Some(Self {
            descriptor_visual,
            visual,
            blood,
            boost_range,
            boosts,
            items,
            count_offset,
            items_end: body.len() - b.len(),
        })
    }
}

const ORDER: [usize; 3] = [0, 2, 1];
const LOCATIONS: [&str; 3] = ["base:tshirt", "base:pants", "base:shoes"];
fn worn_table(mask: u8) -> Vec<u8> {
    let mut table = vec![mask.count_ones() as u8];
    for i in ORDER {
        if mask & (1 << i) != 0 {
            put_text(&mut table, LOCATIONS[i]);
            table.extend((i as u16).to_be_bytes());
        }
    }
    table
}
pub(super) fn inventory_layout(body: &[u8]) -> Option<(usize, Boosts)> {
    let kit = Kit::parse(body)?;
    Some((kit.items_end, kit.boosts))
}
pub(super) fn worn_at(body: &[u8], start: usize) -> Option<(u8, usize)> {
    let tail = body.get(start..)?;
    static TABLES: std::sync::OnceLock<[Vec<u8>; 8]> = std::sync::OnceLock::new();
    let tables = TABLES.get_or_init(|| std::array::from_fn(|i| worn_table(i as u8)));
    tables.iter().enumerate().find_map(|(i, table)| {
        tail.starts_with(table)
            .then_some((i as u8, start + table.len()))
    })
}
// HumanVisual sums unit fractions. Clothing instead averages percentages
// over each BloodLocation, in the order declared for the issued layers.
#[derive(Default)]
pub(super) struct Stains {
    pub(super) blood: [f32; 4],
    pub(super) dirty: [u32; 3],
    pub(super) bloody: [u32; 3],
}
pub(super) fn admitted_blood(body: &[u8]) -> Option<Stains> {
    let kit = Kit::parse(body)?;
    let mut result = Stains::default();
    let parts: [&[usize]; 3] = [&[6, 7, 17, 4, 5], &[10, 11, 12, 13, 14], &[15, 16]];
    for (index, covered) in parts.into_iter().enumerate() {
        let item = kit.items.get(index)?;
        for &part in covered {
            let amount = |marks: &[u8]| f32::from(marks.get(part).copied().unwrap_or_default()) / 255.;
            let blood = amount(item.blood);
            result.blood[index] += blood * 100.;
            if blood > 0.25 { result.bloody[index] |= 1 << part; }
            if amount(item.dirt) > 0.15 { result.dirty[index] |= 1 << part; }
        }
        result.blood[index] /= covered.len() as f32;
    }
    result.blood[3] = kit.blood.iter().take(18).map(|&v| f32::from(v) / 255.).sum();
    Some(result)
}

// Validate the HumanVisual slice carried by packet 16 against the same
// structural bounds used for the server-issued profile segment.
pub(super) fn valid_human_visual(mut b: &[u8]) -> bool {
    let Some(flags) = byte(&mut b) else { return false };
    if flags & !0x7e != 0 { return false; }
    if take(&mut b, 3 * (1 + (flags & 14).count_ones() as usize)).is_none() { return false; }
    for _ in 0..(flags & 0x70).count_ones() {
        if string(&mut b, 128).is_none() { return false; }
    }
    if visual_marks(&mut b).is_none() || arrays(&mut b, 2).is_none() { return false; }
    if byte(&mut b) != Some(0) { return false; }
    if string(&mut b, 128).is_none() { return false; }
    let Some(colors) = byte(&mut b) else { return false };
    if colors & !6 != 0 { return false; }
    take(&mut b, 3 * colors.count_ones() as usize).is_some() && b.is_empty()
}
pub(super) fn human_visual_range(body: &[u8]) -> Option<std::ops::Range<usize>> {
    Kit::parse(body).map(|kit| kit.visual)
}

pub(super) struct AdmittedVisuals<'a> {
    pub(super) human: &'a [u8],
    pub(super) issued: [(i32, &'a [u8]); 3],
}
pub(super) fn admitted_visual(body: &[u8]) -> Option<AdmittedVisuals<'_>> {
    let kit = Kit::parse(body)?;
    let issued = |slot: usize| {
        let item = kit.items.get(slot)?;
        let id = i32::from_be_bytes(body.get(item.id_offset..item.id_offset + 4)?.try_into().ok()?);
        Some((id, item.visual))
    };
    Some(AdmittedVisuals {
        human: body.get(kit.visual.clone())?,
        issued: [issued(0)?, issued(1)?, issued(2)?],
    })
}

fn outfit(body: &[u8]) -> Option<(usize, u8)> {
    let (start, mask, _) = super::survival::outfit_offsets(body)?;
    Some((start, mask))
}
pub(super) fn dressed(body: &[u8]) -> Option<u8> {
    Some(outfit(body)?.1)
}
pub(super) fn dress(body: &mut Vec<u8>, mask: u8) -> Option<()> {
    if mask > 7 {
        return None;
    }
    let (start, _, hands) = super::survival::outfit_offsets(body)?;
    body.splice(start..hands, worn_table(mask));
    (outfit(body)? == (start, mask)).then_some(())
}
// Group index ranges relative to the three canonical starter clothes.
// Both save projection and packet 17 use these same insertion points.
pub(super) fn wear_layer(name: &str) -> u8 {
    match name {
        "base:bellybutton" | "base:ears" | "base:eartop" | "base:nose" => 0,
        "base:leftwrist" | "base:rightwrist" | "base:neck" | "base:necklace" | "base:necklace_long"
        | "base:right_middlefinger" | "base:left_middlefinger"
        | "base:left_ringfinger" | "base:right_ringfinger" => 1,
        _ => 2,
    }
}

// Regenerate clothing descriptions from the server-issued ItemVisual, never
// from a remote type name, tint, patch list or item ID.
pub(super) fn clothing(body: &[u8], online: i16) -> Option<Vec<u8>> {
    clothing_with_wrists(body, online, &[], &[])
}
pub(super) fn clothing_with_wrists(
    body: &[u8], online: i16, early: &[Vec<u8>], wrists: &[Vec<u8>],
) -> Option<Vec<u8>> {
    if early.len() > 4 || wrists.len() > 9 { return None; }
    let kit = Kit::parse(body)?;
    let mask = dressed(body)?;
    let mut out = crate::server::network_frame::PacketKind::SyncClothing.start_packet();
    out.extend(online.to_be_bytes());
    out.push(mask.count_ones() as u8 + (early.len() + wrists.len()) as u8);
    for row in early { out.extend_from_slice(row); }
    for index in ORDER {
        // Watches, necklaces and rings precede Shoes even if Shoes is empty.
        if index == 2 {
            for row in wrists {
                out.extend_from_slice(row);
            }
        }
        if mask & (1 << index) == 0 {
            continue;
        }
        let item = &kit.items[index];
        out.extend(body.get(item.id_offset..item.id_offset + 4)?);
        let mut v = item.visual;
        let bits = byte(&mut v)?;
        put_text(&mut out, string(&mut v, 64)?);
        put_text(&mut out, LOCATIONS[index]);
        string(&mut v, 128)?;
        string(&mut v, 128)?;
        let tint = if bits & 1 != 0 {
            take(&mut v, 3)?
        } else {
            &[255; 3]
        };
        let mut texture = |bit: u8| {
            if bits & bit != 0 {
                Some(i32::from(byte(&mut v)? as i8))
            } else {
                Some(-1)
            }
        };
        let base = texture(2)?;
        out.extend(texture(4)?.to_be_bytes());
        out.extend(base.to_be_bytes());
        for &c in tint {
            out.extend((f32::from(c) / 255.).to_be_bytes());
        }
        out.extend(1f32.to_be_bytes());
        out.push(0);
    }
    Some(out)
}

/// End of compressed inventory, hours survived and Nutrition.save in the
/// original v251 player. Never call on a client or inventory projection.
pub(super) fn survival_offsets(body: &[u8]) -> Option<(usize, usize, usize)> {
    let end = Kit::parse(body)?.items_end;
    let (start, _, hands) = super::survival::outfit_offsets(body)?;
    let hours = start.checked_sub(12)?;
    (hours >= end && body.get(hands..hands + 4)? == [255; 4]).then_some((end, hours, hands + 8))
}

/// Capacity from the actual ItemContainer save, not the Strength-derived
/// encumbrance threshold. All three verified starter scripts inherit 1.0.
/// Return capacity and occupied weight in ten-thousandths of a unit.
pub(super) fn carrying(body: &[u8]) -> Option<(u64, u64)> {
    let at = Kit::parse(body)?.items_end + 1;
    let capacity = u32::from_be_bytes(body.get(at..at + 4)?.try_into().ok()?);
    let worn = u64::from(dressed(body)?.count_ones());
    (1..=500).contains(&capacity).then_some((
        u64::from(capacity) * 10_000,
        worn * 3000 + (3 - worn) * 10_000,
    ))
}

/// Append ordered CompressIdenticalItems runs to a *copy* of
/// the issued body. Keeping the original three entries first preserves all
/// saved worn-item indices. Never feed this projection back into the base.
pub(super) fn project_inventory<'a>(
    body: &mut Vec<u8>,
    groups: impl Iterator<Item = (i32, &'a [u8])>,
    hands: [Option<i32>; 2],
) -> Option<()> {
    project_equipped(body, groups, hands, &[])
}
pub(super) fn project_equipped<'a>(
    body: &mut Vec<u8>,
    groups: impl Iterator<Item = (i32, &'a [u8])>,
    hands: [Option<i32>; 2],
    bags: &[(&str, u16)],
) -> Option<()> {
    let kit = Kit::parse(body)?;
    let (at, end) = (kit.count_offset, kit.items_end);
    // The worn table varies, but the saved hand indices follow it.
    let (worn, mask, hand_at) = super::survival::outfit_offsets(body)?;
    if worn < end || body.get(hand_at..hand_at + 4)? != [255; 4] {
        return None;
    }
    let mut early = Vec::new();
    let mut wrists = Vec::new();
    let mut tail = Vec::new();
    for &(name, index) in bags {
        let rows = match wear_layer(name) {
            0 => &mut early,
            1 => &mut wrists,
            _ => &mut tail,
        };
        put_text(rows, name);
        rows.extend(index.to_be_bytes());
    }
    let worn_count = body[worn].checked_add(u8::try_from(bags.len()).ok()?)?;
    let budget = super::inventory::groups::PROFILE_BYTES
        .checked_sub(body.len())?
        .checked_sub(early.len())?
        .checked_sub(wrists.len())?
        .checked_sub(tail.len())?;
    let image = super::inventory::groups::profile(groups, hands, bags, budget)?;
    if bags.iter().any(|&(_, index)| !(3..image.members).contains(&index)) {
        return None;
    }
    for (n, index) in image.hands.into_iter().enumerate() {
        let pos = hand_at + n * 2;
        body[pos..pos + 2].copy_from_slice(&index.to_be_bytes());
    }
    body[at..at + 2].copy_from_slice(&image.groups.to_be_bytes());
    if !bags.is_empty() {
        body[worn] = worn_count;
        body.splice(hand_at..hand_at, tail);
        if !wrists.is_empty() {
            let at = worn + worn_table(mask & 1).len();
            body.splice(at..at, wrists);
        }
        if !early.is_empty() {
            body.splice(worn + 1..worn + 1, early);
        }
    }
    body.splice(end..end, image.bytes);
    Some(())
}

pub(super) fn worn_ids(body: &[u8]) -> Option<Vec<(i32, u16)>> {
    starter_items(body)?
        .into_iter()
        .map(|data| {
            let id = i32::from_be_bytes(data.get(3..7)?.try_into().ok()?);
            let registry = u16::from_be_bytes(data.get(..2)?.try_into().ok()?);
            Some((id, registry))
        })
        .collect()
}

pub(super) fn starter_items(body: &[u8]) -> Option<Vec<&[u8]>> {
    Kit::parse(body)?
        .items
        .into_iter()
        .map(|item| {
            let start = item.id_offset.checked_sub(3)?;
            let size = u32::from_be_bytes(body.get(start - 4..start)?.try_into().ok()?) as usize;
            body.get(start..start.checked_add(size)?)
        })
        .collect()
}

pub(super) fn personalize(body: &mut [u8], id: super::Identity) -> Option<()> {
    let offsets = Kit::parse(body)?
        .items
        .into_iter()
        .map(|i| i.id_offset)
        .collect::<Vec<_>>();
    let (_, descriptor) = Inactivity::prefix(body)?;
    body[descriptor..descriptor + 4].copy_from_slice(&(10_000 + id.owner.0 as u32).to_be_bytes());
    for (n, offset) in offsets.into_iter().enumerate() {
        body[offset..offset + 4].copy_from_slice(&(id.item_base() + 1 + n as u32).to_be_bytes());
    }
    Some(())
}
