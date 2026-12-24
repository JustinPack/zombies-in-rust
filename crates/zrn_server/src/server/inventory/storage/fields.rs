//! Personal item preferences are not a client-supplied inventory save.
//! Reconstruct gameplay fields from the durable item, never the inbound packet.
use super::*;
use annotations::Edit;

const NAME: usize = 304;
const NAME_WORDS: i32 = (NAME / 8) as i32;
const FAV: u32 = 16384;
const NAMED: u32 = 8 | 64;

#[derive(Clone, PartialEq, Eq)]
struct Fields {
    condition: u8,
    favorite: bool,
    name: String,
}
struct RequestFields {
    notes: Vec<String>,
    map: Option<documents::PaperMap>,
    recipe_title: Option<String>,
    ingredients: Option<BTreeMap<String, u8>>,
    no_label: bool,
    packed_jars: Option<u8>,
    print_keys: Option<[String; 3]>,
    fluid_echo: Option<Vec<u8>>,
    clean_visual: bool,
    id: i32,
    parent: Option<i32>,
    favorite: bool,
    name: String,
}

fn valid_name(s: &str) -> bool {
    s.len() <= NAME
        && s.encode_utf16().count() <= 100
        && s.trim() == s
        && s.chars()
            .all(|c| c.is_alphanumeric() || " .,'-_()".contains(c))
}
pub(in crate::server::inventory) fn preference_name(b: &mut &[u8]) -> Option<String> {
    let name = std::str::from_utf8(stock::text(b, NAME)?).ok()?;
    (!name.is_empty() && valid_name(name)).then(|| name.to_owned())
}

// Kahlua may enumerate the two tables in different orders.
// Recognize only the known string keys and derive the issue
// identifier independently of client-selected display text.
fn print_echo(b: &mut &[u8]) -> Option<[String; 3]> {
    fn string(b: &mut &[u8]) -> Option<String> {
        *b = b.strip_prefix(&[0])?;
        Some(std::str::from_utf8(stock::text(b, 256)?).ok()?.to_owned())
    }
    let (mut title, mut info, mut media, mut text, mut literature) =
        (None, None, None, None, None);
    for _ in 0..2 {
        match string(b)?.as_str() {
            "literatureTitle" if literature.is_none() => literature = Some(string(b)?),
            "printMedia" if title.is_none() => {
                *b = b.strip_prefix(&[2])?;
                if stock::int(b)? != 4 {
                    return None;
                }
                for _ in 0..4 {
                    let slot = match string(b)?.as_str() {
                        "title" => &mut title,
                        "info" => &mut info,
                        "id" => &mut media,
                        "text" => &mut text,
                        _ => return None,
                    };
                    if slot.replace(string(b)?).is_some() {
                        return None;
                    }
                }
            }
            _ => return None,
        }
    }
    let title = title?;
    let key = title.strip_prefix("Print_Media_")?.strip_suffix("_title")?.to_owned();
    if title != literature? || info? != format!("Print_Media_{key}_info")
        || text? != format!("Print_Text_{key}_info")
    {
        return None;
    }
    Some([title, media?, key])
}

// Peers can enumerate Kahlua tables in a different order.
// Compare unique, exact item names and integral counts without
// ever importing the packet's table into the item.
fn ingredient_echo(b: &mut &[u8], count: u32) -> Option<(BTreeMap<String, u8>, Option<u8>)> {
    if !(1..=64).contains(&count) {
        return None;
    }
    let mut echo = BTreeMap::new();
    let mut total = 0;
    let mut mask = 0u8;
    let mut seen = 0u16;
    for _ in 0..count {
        *b = b.strip_prefix(&[0])?;
        let key = std::str::from_utf8(stock::text(b, 256)?).ok()?;
        if key == "numberOfPackedItems" {
            if seen & 4096 != 0 { return None; }
            *b = b.strip_prefix(&[1])?.strip_prefix(&12f64.to_be_bytes())?;
            seen |= 4096;
            continue;
        }
        if let Some(index) = key.strip_prefix("packedItem") {
            let i = index.parse::<usize>().ok()?;
            if i >= 12 || i.to_string() != index || seen & (1 << i) != 0 { return None; }
            *b = b.strip_prefix(&[0])?;
            let item = std::str::from_utf8(stock::text(b, 64)?).ok()?;
            if item == "Base.JarCrafted" && i < 6 { mask |= 1 << i; }
            if item != recipes::packed_type(mask, i) { return None; }
            seen |= 1 << i;
            continue;
        }
        if !key.starts_with("Base.") || key.len() == 5 {
            return None;
        }
        let (encoded, tail) = b.strip_prefix(&[1])?.split_at_checked(8)?;
        let n = f64::from_be_bytes(encoded.try_into().ok()?);
        if !(1.0..=64.0).contains(&n) || n.fract() != 0.
            || echo.insert(key.to_owned(), n as u8).is_some()
        {
            return None;
        }
        total += n as u32;
        *b = tail;
    }
    let layout = match seen {
        0 => None,
        8191 if total == 12 => Some(mask),
        _ => return None,
    };
    (total <= 64).then_some((echo, layout))
}
fn request(peer: &crate::server::Peer, mut b: &[u8], stock_loot: bool) -> Option<RequestFields> {
    if b.len() > documents::MAX_BODY {
        return None;
    }
    crate::server::network_frame::ConnectionPlayer::parse(peer, &mut b)?;
    let parent = match Address::read(&mut b)? {
        Address::Player(0) => None,
        Address::Bag(0, id) if id > 0 => Some(id),
        _ => return None,
    };
    let id = i32::try_from(stock::int(&mut b)?).ok()?;
    let (stats, rest) = b.split_at_checked(58)?;
    if id == 0 || stats[24] > 1 || stats[37] > 1 {
        return None;
    }
    // Six gameplay ints, tainted flag, three floats, color flag + ABGR,
    // three more floats and page count have no authority here.
    let (&named, tail) = rest.split_first()?;
    b = tail;
    let name = match named {
        0 => String::new(),
        1 => preference_name(&mut b)?,
        _ => return None,
    };
    let (&count, mut b) = b.split_first()?;
    let notes = documents::notes(&mut b, count)?;
    // No attached slot or patch changes. Only the complete
    // zeroed visual of factory-created cosmetics can be echoed.
    // A recipe magazine echoes one fixed string pair. Compare
    // it with the owned item's script before any mutation.
    b = b.strip_prefix(&[255, 255, 255, 255])?;
    if !stock::text(&mut b, 0)?.is_empty() || !stock::text(&mut b, 0)?.is_empty() {
        return None;
    }
    let (&has_fluid, tail) = b.split_first()?;
    let (fluid_echo, tail) = match has_fluid {
        0 => (None, tail),
        1 if stock_loot && notes.is_empty() => {
            // These vessels have no ModData, patches, visual or map.
            // Keep the component opaque until the personal ownership
            // path and the exact current serialized bytes are known.
            let (raw, suffix) = tail.split_at_checked(tail.len().checked_sub(5)?)?;
            if !(2..=512).contains(&raw.len())
                || !matches!(suffix, [0, 0 | 1, 0, 0, 0])
            {
                return None;
            }
            (Some(raw.to_vec()), suffix)
        }
        _ => return None,
    };
    let (&table, mut b) = tail.split_first()?;
    let mut ingredients = None;
    let mut no_label = false;
    let mut packed_jars = None;
    let (recipe_title, print_keys) = match table {
        0 => (None, None),
        1 if stock_loot && name.is_empty() && notes.is_empty() && fluid_echo.is_none()
            && b.starts_with(recipes::NO_LABEL) =>
        {
            b = b.strip_prefix(recipes::NO_LABEL)?;
            no_label = true;
            (None, None)
        }
        1 if stock_loot => match stock::int(&mut b)? {
            count if name.is_empty() && notes.is_empty() && fluid_echo.is_none()
                && b.strip_prefix(&[0]).and_then(|mut input| stock::text(&mut input, 256))
                    .is_some_and(|text| text.starts_with(b"Base.") || text.starts_with(b"packedItem")
                        || text == b"numberOfPackedItems") =>
            {
                    let (counts, layout) = ingredient_echo(&mut b, count)?;
                    ingredients = Some(counts);
                    packed_jars = layout;
                (None, None)
            }
            1 => {
                b = b.strip_prefix(&[0])?;
                if stock::text(&mut b, 32)? != b"literatureTitle" {
                    return None;
                }
                b = b.strip_prefix(&[0])?;
                let value = std::str::from_utf8(stock::text(&mut b, 256)?).ok()?;
                (Some(value.to_owned()), None)
            }
            2 if name.is_empty() => (None, Some(print_echo(&mut b)?)),
            _ => return None,
        },
        _ => return None,
    };
    let [favorite @ (0 | 1), visual @ (0 | 1), tail @ ..] = b else {
        return None;
    };
    let clean_visual = *visual == 1;
    let tail = if clean_visual {
        if !stock_loot || !notes.is_empty() || recipe_title.is_some() || fluid_echo.is_some() {
            return None;
        }
        tail.strip_prefix(&[0; VISUAL_PARTS])?
    } else {
        tail
    };
    let tail = tail.strip_prefix(&[0])?; // no patch records
    let map = match tail {
        [0] => None,
        [1, data @ ..] if !clean_visual => Some(documents::PaperMap::decode_edit(data)?),
        _ => return None,
    };
    Some(RequestFields {
        notes,
        map,
        recipe_title,
        ingredients,
        no_label,
        packed_jars,
        print_keys,
        fluid_echo,
        clean_visual,
        id,
        parent,
        name,
        favorite: *favorite != 0,
    })
}
fn key(id: i32, slot: i32) -> Control {
    Control(27, id, slot)
}
// A sole result has ordinal one and owns its recipe receipt.
// Restore rebuilds this table from consumed IDs before C27.
fn crafted_output(c: &Controls, id: i32) -> bool {
    let output = Control(46, id, 0);
    let recipe = Control(47, id, 0);
    id > 0 && c.revision(output) == 1 && c.revision(recipe) == 1
        && c.get(output) == Some((1i64 << 32) | i64::from(id))
        && c.get(recipe).is_some_and(|value| value > 0)
}
// A boxed lamp supply retains its special material identity. C46 is
// checked against the signed source and output mapping before replaying
// C27. No other instance acquires field editing through this path.
fn boxed_supply(c: &Controls, item: &Stored, state: &definitions::ItemState<'_>) -> bool {
    let Control(23, id, kind) = item.control else { return false; };
    let registry = match kind {
        materials::BATTERY if state.definition.name == "Battery" => 3179,
        materials::BULB if state.definition.white_bulb() => 1150,
        _ => return false,
    };
    c.revision(Control(46, id, 0)) == 1
        && c.get(Control(25, id, registry)) == Some(i64::from(state.condition))
        && materials::material(&item.group[8..]) == Some(kind)
}

// These subclasses carry identity or settings which packet 149
// does not transmit. Only a proven factory image may be edited.
fn factory_device(state: &definitions::ItemState<'_>) -> bool {
    let d = state.definition;
    d.physical_padlock() && state.key.is_some()
        || d.family == "alarmclock" && state.alarm.is_some()
        || state.radio.is_some()
        || d.media_category.is_some() && !d.simple
}
impl Fields {
    fn read(state: &definitions::ItemState<'_>) -> Option<Self> {
        if state.print_title.is_some() || state.signed_craft() || state.definition.dirty_strip()
            || state.food.is_some_and(|f| f.name_cake) {
            return Some(Self {
                condition: state.condition,
                favorite: state.favorite,
                name: String::new(),
            });
        }
        // Never rewrite an opaque document, even on a favorite-only change.
        // A non-custom saved name or remote state cannot be reconstructed here.
        if (!state.definition.simple && state.definition.bag.is_none()
            && state.fluid.is_none() && state.definition.cosmetic_slot().is_none()
            && state.wet_cooldown.is_none() && !factory_device(state))
            || state.definition.family == "literature" && state.book.is_none()
            || state.definition.family == "map" && state.map.is_none()
            || state.flags & 1024 != 0
            || !matches!(state.flags & NAMED, 0 | NAMED)
        {
            return None;
        }
        let name = if state.flags & NAMED == 0 {
            String::new()
        } else {
            state
                .custom_name
                .clone()
                .filter(|n| !n.is_empty() && valid_name(n))?
        };
        Some(Self {
            condition: state.condition,
            favorite: state.favorite,
            name,
        })
    }
    fn save(&self, id: i32, c: &Controls) -> Vec<(Control, i64)> {
        let mut edits = vec![(
            key(id, 0),
            i64::from(self.condition)
                | (i64::from(self.favorite) << 7)
                | ((self.name.len() as i64) << 8),
        )];
        let mut bytes = [0u8; NAME];
        bytes[..self.name.len()].copy_from_slice(self.name.as_bytes());
        for (i, word) in bytes.as_chunks::<8>().0.iter().enumerate() {
            let k = key(id, 1 + i as i32);
            let v = i64::from_be_bytes(*word);
            if c.get(k).unwrap_or(0) != v {
                edits.push((k, v));
            }
        }
        edits
    }
    fn load(id: i32, c: &Controls) -> Option<Self> {
        let header = u32::try_from(c.get(key(id, 0))?).ok()?;
        let n = (header >> 8) as usize;
        let mut bytes = Vec::with_capacity(NAME);
        for i in 1..=NAME_WORDS {
            bytes.extend(c.get(key(id, i)).unwrap_or(0).to_be_bytes());
        }
        if bytes.get(n..)?.iter().any(|&v| v != 0) {
            return None;
        }
        bytes.truncate(n);
        let name = String::from_utf8(bytes).ok()?;
        valid_name(&name).then_some(Self {
            condition: (header & 127) as u8,
            favorite: header & 128 != 0,
            name,
        })
    }
    fn rewrite(
        &self,
        state: &definitions::ItemState<'_>,
        item: &mut Stored,
        recomposing: bool,
        document: Option<&Edit>,
    ) -> Option<()> {
        let prior = Self::read(state)?;
        if matches!(item.control.2, materials::BATTERY | materials::BULB) {
            if self.condition != prior.condition || document.is_some() || !self.name.is_empty()
                || !prior.name.is_empty() || state.flags & !FAV != 0x0200_2000
                || materials::material(&item.group[8..]) != Some(item.control.2)
            { return None; }
            let at = 8 + state.flags_at;
            let flags = (state.flags & !FAV) | (u32::from(self.favorite) * FAV);
            item.group.get_mut(at..at + 4)?.copy_from_slice(&flags.to_be_bytes());
            return (materials::material(&item.group[8..]) == Some(item.control.2)).then_some(());
        }
        if item.control.2 < definitions::ORDINARY || self.condition > state.definition.maximum {
            return None;
        }
        if factory_device(state) && (self.condition != prior.condition || document.is_some()
            || state.recorded.is_some() && !self.name.is_empty())
        {
            // Loading a clip reinstates its translated display name.
            return None;
        }
        if state.print_title.is_some() || state.signed_craft() || state.definition.dirty_strip()
            || state.food.is_some_and(|f| f.name_cake) {
            if self.condition != prior.condition || !self.name.is_empty() || document.is_some() {
                return None;
            }
            // Keep the complete signed table and any following
            // subclass fields byte-identical to the bound item.
            let at = 8 + state.flags_at;
            let flags = (state.flags & !FAV) | (u32::from(self.favorite) * FAV);
            item.group.get_mut(at..at + 4)?.copy_from_slice(&flags.to_be_bytes());
            return Some(());
        }
        let data = &item.group[8..];
        let header = data[7];
        let condition_at = 8 + 4 * usize::from(header & 1 != 0);
        let after_condition = condition_at + usize::from(header & 4 != 0);
        let table = state.recipe_title.as_deref().map(definitions::recipe_table);
        let mut tail = state.flags_at
            + 4 * usize::from(header & 64 != 0)
            + table.as_ref().map_or(0, Vec::len)
            + 2 * usize::from(state.flags & 4 != 0);
        if !prior.name.is_empty() {
            tail += 2 + prior.name.len();
        }
        let mut out = item.group[..8 + condition_at].to_vec();
        out[15] = (header & !4) | 64;
        if self.condition != state.definition.maximum {
            out[15] |= 4;
            out.push(self.condition);
        }
        out.extend_from_slice(data.get(after_condition..state.flags_at)?);
        let mut flags = state.flags & !(FAV | NAMED);
        if self.favorite {
            flags |= FAV;
        }
        if !self.name.is_empty() {
            flags |= NAMED;
        }
        if flags != 0 {
            out.extend(flags.to_be_bytes());
        } else {
            out[15] &= !64;
        }
        if let Some(bytes) = table {
            out.extend(bytes);
        }
        if flags & 4 != 0 {
            out.extend(state.repaired.to_be_bytes());
        }
        if !self.name.is_empty() {
            stock::utf(&mut out, self.name.as_bytes());
        }
        if let Some(document) = document {
            out.extend_from_slice(data.get(tail..state.base_end)?);
            document.append(state, &mut out)?;
        } else {
            out.extend_from_slice(data.get(tail..)?);
        }
        let size = out.len() - 8;
        // During recovery, an edited bag still carries its original contents
        // here. Enforce the final limit after restoring child locations, not
        // against a mix of the new name and the old (possibly fuller) bag.
        let limit = if state.book.is_some() || state.map.is_some() {
            documents::MAX_BODY
        } else {
            512
        };
        if item.bag.is_none() && size > limit || item.bag.is_some() && size > 16384 && !recomposing
        {
            return None;
        }
        out[4..8].copy_from_slice(&(size as u32).to_be_bytes());
        item.group = out;
        Some(())
    }
    fn frame(
        &self,
        online: i16,
        id: i32,
        parent: Option<i32>,
        state: &definitions::ItemState<'_>,
    ) -> Vec<u8> {
        let mut f = crate::server::network_frame::PacketKind::SyncItemFields.start_packet();
        f.extend(online.to_be_bytes());
        parent
            .map_or(Address::Player(online), |p| Address::Bag(online, p))
            .write(&mut f)
            .expect("personal address");
        for v in [
            id,
            i32::from(self.condition),
            0,
            -1,
            state.uses,
            0,
            i32::from(state.repaired),
        ] {
            f.extend(v.to_be_bytes());
        }
        f.extend([0; 13]);
        f.push(u8::from(state.custom_tint.is_some()));
        let [red, green, blue] = state.custom_tint.unwrap_or([255; 3]);
        f.extend([255, blue, green, red]);
        if let Some(meal) = state.food {
            f.extend(meal.hunger.to_be_bytes());
            let base = (state.definition.weight as f32 / 1000.).to_be_bytes();
            f.extend(base);
            f.extend(if meal.empty_vessel().is_some() {
                (state.weight as f32 / 1000.).to_be_bytes()
            } else { base });
        } else {
            f.extend([0; 8]);
            // Packet 149 carries InventoryItem.getWeight(), excluding fluid.
            let weight = if state.fluid.is_some() {
                state.definition.weight
            } else {
                state.weight
            };
            f.extend((weight as f32 / 1000.).to_be_bytes());
        }
        f.extend(
            state
                .book
                .as_ref()
                .map_or(0, |book| book.read)
                .to_be_bytes(),
        );
        let display = if state.food.is_some_and(|f| f.name_cake) {
            state.custom_name.as_deref().unwrap_or_default()
        } else { self.name.as_str() };
        f.push(u8::from(!display.is_empty()));
        if !display.is_empty() {
            stock::utf(&mut f, display.as_bytes());
        }
        let pages = state
            .book
            .as_ref()
            .map_or(&[][..], |book| book.notes.as_slice());
        f.push(pages.len() as u8);
        for page in pages {
            stock::utf(&mut f, page.as_bytes());
        }
        f.extend((-1i32).to_be_bytes());
        f.extend([0; 4]);
        f.push(u8::from(state.fluid.is_some()));
        if let Some(fluid) = state.fluid {
            fluid.write_component(&mut f);
        }
        f.push(u8::from(state.signed_craft() || state.recipe_title.is_some()
            || state.print_keys.is_some()));
        if let Some((title, media, issue)) = state.print_keys {
            f.extend(definitions::print_table(title, media, issue));
        } else if let Some(title) = &state.recipe_title {
            f.extend(definitions::recipe_table(title));
        } else if state.no_label {
            f.extend_from_slice(recipes::NO_LABEL);
        } else if let Some(counts) = state.craft_counts() {
            recipes::ingredient_table(&mut f, counts, state.packed_jars);
        }
        let cosmetic = state.definition.cosmetic_slot().is_some();
        f.extend([u8::from(self.favorite), u8::from(cosmetic)]);
        if cosmetic {
            f.extend([0; VISUAL_PARTS]);
        }
        f.extend([0, u8::from(state.map.is_some())]);
        if let Some(map) = &state.map {
            f.extend_from_slice(&map.data);
        }
        f
    }
}
const VISUAL_PARTS: usize = 18; // BloodBodyPartType.MAX.index()

// Compare against the immutable C119 creation, applying only
// server-journaled preferences. Existing garment images cannot
// become editable or wearable by submitting a clean visual.
pub(super) fn authentic_eyewear(
    defs: &Definitions, c: &Controls, id: i32, item: &Stored,
) -> Option<()> {
    let data = item.group.get(8..)?;
    let state = defs.describe(data)?;
    let registry = u16::from_be_bytes(data.first_chunk::<2>().copied()?);
    let hour = u32::try_from(c.get(Control(119, id, 0))?.checked_sub(1)?).ok()?;
    if c.get(Control(25, id, i32::from(registry))) != Some(i64::from(state.condition)) {
        return None;
    }
    let original = state.definition.new_accessory(
        registry, id, state.condition, f32::from_bits(hour),
    )?;
    matches_preferences(defs, c, id, item, &original)
}

fn clock_image(
    defs: &Definitions, c: &Controls, id: i32, registry: u16, condition: u8,
    watch_hour: Option<f32>, restoring: bool,
) -> Option<Vec<u8>> {
    let draw = definitions::Alarm::unpack(c.get(Control(71, id, 0))?)?;
    let mut body = if let Some(hour) = watch_hour {
        defs.loot_definition(registry)?.new_watch(registry, id, condition, hour, draw)?
    } else {
        draw.initial(defs, registry, id, condition)?
    };
    // C70 is replayed after preferences. Only compare it against the live image.
    if !restoring && let Some(v) = c.get(alarms::key(id)) {
        let start = body.len().checked_sub(17)?;
        body[start..].copy_from_slice(&definitions::Alarm::unpack(v)?.bytes());
    }
    Some(body)
}

pub(super) fn authentic_cosmetic(
    defs: &Definitions, c: &Controls, id: i32, item: &Stored, restoring: bool,
) -> Option<()> {
    let data = item.group.get(8..)?;
    let state = defs.describe(data)?;
    if state.definition.watch_slot().is_none() {
        return authentic_eyewear(defs, c, id, item);
    }
    let registry = u16::from_be_bytes(*data.first_chunk::<2>()?);
    if c.get(Control(25, id, i32::from(registry))) != Some(i64::from(state.condition)) {
        return None;
    }
    let hour = u32::try_from(c.get(Control(119, id, 0))?.checked_sub(1)?).ok()?;
    let body = clock_image(defs, c, id, registry, state.condition, Some(f32::from_bits(hour)), restoring)?;
    matches_preferences(defs, c, id, item, &body)
}

fn authentic_device(
    defs: &Definitions, c: &Controls, id: i32, item: &Stored, restoring: bool,
) -> Option<()> {
    let data = item.group.get(8..)?;
    let state = defs.describe(data)?;
    let registry = u16::from_be_bytes(*data.first_chunk::<2>()?);
    let condition = state.condition;
    if !defs.stock_loot || !factory_device(&state)
        || c.get(Control(25, id, i32::from(registry))) != Some(i64::from(condition))
    {
        return None;
    }
    let original = if state.definition.physical_padlock() {
        let serial = i32::try_from(c.get(Control(118, id, 0))?.checked_sub(1)?).ok()?;
        defs.padlock_data(registry, id, condition, serial)?
    } else if let Some(radio) = &state.radio {
        let draw = c.get(Control(80, id, 0))?;
        let body = definitions::Radio::initial(defs, registry, id, condition, draw)?;
        if restoring {
            body
        } else {
            radios::preference_body(defs, body, radio)?
        }
    } else if state.definition.family == "alarmclock" {
        clock_image(defs, c, id, registry, condition, None, restoring)?
    } else if let Some(v) = c.get(Control(100, id, 0)) {
        let index = i16::try_from(v.checked_sub(1)?).ok()?;
        defs.recording_data(registry, id, condition, index)?
    } else {
        defs.blank_media_data(registry, id, condition)?
    };
    matches_preferences(defs, c, id, item, &original)
}

pub(super) fn matches_preferences(
    defs: &Definitions, c: &Controls, id: i32, item: &Stored, original: &[u8],
) -> Option<()> {
    let data = item.group.get(8..)?;
    if c.get(key(id, 0)).is_none() {
        return (original == data).then_some(());
    }
    if !defs.stock_loot {
        return None;
    }
    let fields = Fields::load(id, c)?;
    let mut projection = item.clone();
    projection.group.truncate(8);
    projection.group.extend_from_slice(original);
    fields.rewrite(&defs.describe(original)?, &mut projection, false, None)?;
    (projection.group == item.group).then_some(())
}

pub(super) fn inherit_bag_fields(
    defs: &Definitions,
    c: &Controls,
    source: &Stored,
    target: &mut Stored,
    edits: &mut Vec<(Control, i64)>,
) -> Option<()> {
    let fields = Fields::read(&defs.describe(&source.group[8..])?)?;
    let state = defs.describe(&target.group[8..])?;
    let prior = target.group.len();
    fields.rewrite(&state, target, false, None)?;
    let bag = target.bag.as_mut()?;
    bag.start = (bag.start + target.group.len()).checked_sub(prior)?;
    edits.extend(fields.save(target.control.1, c));
    Some(())
}

pub(super) fn wear_tool(
    defs: &Definitions, c: &Controls, item: &mut Stored, edits: &mut Vec<(Control, i64)>,
) -> Option<()> {
    let state = defs.describe(item.group.get(8..)?)?;
    if state.craft_counts().is_some() || state.definition.family != "normal"
        || !state.definition.craft_plain || item.bag.is_some() { return None; }
    let mut fields = Fields::read(&state)?;
    fields.condition = fields.condition.checked_sub(1)?;
    fields.rewrite(&state, item, false, None)?;
    let after = defs.describe(&item.group[8..])?;
    if Fields::read(&after)? != fields || after.weight != state.weight { return None; }
    edits.extend(fields.save(item.control.1, c));
    Some(())
}

pub(super) fn inherit_favorite(
    defs: &Definitions,
    item: &mut Stored,
    edits: &mut Vec<(Control, i64)>,
) -> Option<()> {
    let state = defs.describe(&item.group[8..])?;
    let mut fields = Fields::read(&state)?;
    fields.favorite = true;
    fields.rewrite(&state, item, false, None)?;
    edits.push((key(item.control.1, 0), 128 | i64::from(fields.condition)));
    Some(())
}
pub(super) fn serving_frame(
    online: i16,
    id: i32,
    state: &definitions::ItemState<'_>,
) -> Option<Vec<u8>> {
    if state.print_keys.is_some() || state.signed_craft() && (state.food?.empty_tin || state.food?.empty_jar) {
        return Some(Fields {
            condition: state.condition,
            favorite: state.favorite,
            name: String::new(),
        }.frame(online, id, None, state));
    }
    Some(Fields::read(state)?.frame(online, id, None, state))
}
pub(super) fn water_frame(
    online: i16,
    id: i32,
    state: &definitions::ItemState<'_>,
) -> Option<Vec<u8>> {
    state.fluid?.pour_ml()?;
    Some(
        Fields {
            condition: state.condition,
            favorite: state.favorite,
            name: state.custom_name.clone().unwrap_or_default(),
        }
        .frame(online, id, None, state),
    )
}
impl Storage {
    pub(super) fn restore_fields(&mut self, defs: &Definitions, c: &Controls) -> io::Result<()> {
        for (k @ Control(kind, id, slot), value) in c.entries() {
            if kind == 52
                && (slot != 0
                    || c.revision(k) != 1
                    || !(0..1_000_000).contains(&value)
                    || c.get(Control(30, id, 0)).is_none())
            {
                return Err(invalid());
            }
            if kind == 30 {
                let n = c.get(Control(30, id, 0)).ok_or_else(invalid)?;
                if !(1..=documents::MAX_CONTENT as i64).contains(&n)
                    || !(0..=documents::WORDS).contains(&slot)
                    || value != 0 && slot > 0 && (i64::from(slot) - 1) * 8 >= n
                    || c.get(key(id, 0)).is_none()
                {
                    return Err(invalid());
                }
            }
            if kind == 27 && (!(0..=NAME_WORDS).contains(&slot) || c.get(key(id, 0)).is_none()) {
                return Err(invalid());
            }
            if kind != 27 {
                continue;
            }
            if slot != 0 {
                continue;
            }
            let item = self.materials.get_mut(&id).ok_or_else(invalid)?;
            if c.get(item.control).is_none() {
                return Err(invalid());
            }
            let state = defs.describe(&item.group[8..]).ok_or_else(invalid)?;
            let cosmetic = state.definition.cosmetic_slot().is_some();
            if matches!(item.control.2, materials::BATTERY | materials::BULB)
                && (!defs.stock_loot || !boxed_supply(c, item, &state))
            {
                return Err(invalid());
            }
            if state.definition.dirty_strip() && (!defs.stock_loot || c.revision(Control(46, id, 0)) != 1) {
                return Err(invalid());
            }
            if state.signed_craft() && (!defs.stock_loot || !crafted_output(c, id)) {
                return Err(invalid());
            }
            if state.print_title.is_some() && (!defs.stock_loot || c.get(Control(42, id, 0)).is_none()) {
                return Err(invalid());
            }
            if (state.fluid.is_some() || cosmetic) && !defs.stock_loot {
                return Err(invalid());
            }
            if (state.fluid.is_some() || cosmetic)
                && Fields::load(id, c).is_none_or(|fields| fields.condition != state.condition)
            {
                return Err(invalid());
            }
            let old = item.group.len();
            let document = if c.get(Control(30, id, 0)).is_some() {
                Some(Edit::load(id, &state, c).ok_or_else(invalid)?)
            } else {
                None
            };
            Fields::load(id, c)
                .and_then(|v| {
                    v.rewrite(
                        &state,
                        item,
                        c.get(bags::marker(id)) == Some(1),
                        document.as_ref(),
                    )
                })
                .ok_or_else(invalid)?;
            if cosmetic {
                authentic_cosmetic(defs, c, id, item, true).ok_or_else(invalid)?;
            }
            if state.wet_cooldown.is_some() && c.get(Control(121, id, 0)).is_none() {
                return Err(invalid());
            }
            if factory_device(&state) {
                authentic_device(defs, c, id, item, true).ok_or_else(invalid)?;
            }
            if let Some(bag) = item.bag.as_mut() {
                bag.start = (bag.start + item.group.len())
                    .checked_sub(old)
                    .ok_or_else(invalid)?;
            }
        }
        Ok(())
    }
}
impl Host<'_> {
    pub(in crate::server) fn item_fields(
        &mut self,
        i: usize,
        b: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(intent) = request(&self.live[i], b, self.world.pack.picker.is_some()) else {
            return Ok(true);
        };
        let writing = self.journal_current(i, intent.id, ms);
        if writing == Some(false) {
            self.live[i].cancel_reading(true);
            return Ok(true);
        }
        let peer = &mut self.live[i];
        if writing.is_none() && ms < peer.fields_until {
            return Ok(true);
        }
        peer.fields_until = ms.saturating_add(150);
        self.change_fields(i, intent.id, Some(intent), None)?;
        if writing.is_some() {
            self.live[i].cancel_reading(false);
        }
        Ok(true)
    }
    pub(in crate::server) fn set_condition(
        &mut self,
        owner: OwnerId,
        id: i32,
        value: u8,
    ) -> io::Result<bool> {
        let Some(i) = self
            .live
            .iter()
            .position(|p| p.active().is_some_and(|a| a.owner == owner))
        else {
            return Ok(false);
        };
        self.change_fields(i, id, None, Some(value))
    }
    fn change_fields(
        &mut self,
        i: usize,
        id: i32,
        intent: Option<RequestFields>,
        condition: Option<u8>,
    ) -> io::Result<bool> {
        let p = &self.live[i];
        let Some((who, _)) = p.inventory_actor(&self.world.app) else {
            return Ok(false);
        };
        let w = &mut self.world;
        if w.inventory.is_some()
            || !meals::delivered(p)
            || !self
                .survival
                .summary(who.owner)
                .is_some_and(|(_, health)| health > 0.)
            || p.overflow
            || p.out.len() >= MAX_NOTIFICATIONS
            || self.trade.active_for(p.link)
            || p.transactions.busy()
        {
            return Ok(false);
        }
        let s = &w.storage;
        let parent = s.parents.get(&id).copied();
        if intent.as_ref().is_some_and(|r| r.parent != parent) {
            return Ok(false);
        }
        let mut root = id;
        while let Some(&ancestor) = s.parents.get(&root) {
            root = ancestor;
        }
        if !p.known_keys.contains(&root)
            || s.materials
                .get(&root)
                .and_then(|m| w.controls.get(m.control))
                != Some(who.owner.0 as i64)
        {
            return Ok(false);
        }
        let Some(mut item) = s.materials.get(&id).cloned() else {
            return Ok(false);
        };
        let Some(state) = w.pack.items.describe(&item.group[8..]) else {
            return Ok(false);
        };
        let Some(prior) = Fields::read(&state) else {
            return Ok(false);
        };
        let cosmetic = state.definition.cosmetic_slot().is_some();
        let supply = matches!(item.control.2, materials::BATTERY | materials::BULB);
        if supply && (!w.pack.items.stock_loot || condition.is_some()
            || !boxed_supply(&w.controls, &item, &state))
        {
            return Ok(false);
        }
        if state.definition.dirty_strip() && (!w.pack.items.stock_loot || condition.is_some()
            || w.controls.revision(Control(46, id, 0)) != 1)
        {
            return Ok(false);
        }
        if state.signed_craft() && (!w.pack.items.stock_loot || condition.is_some()
            || !crafted_output(&w.controls, id))
        {
            return Ok(false);
        }
        if state.print_title.is_some() && (!w.pack.items.stock_loot || condition.is_some()
            || w.controls.get(Control(42, id, 0)).is_none())
        {
            return Ok(false);
        }
        if (state.fluid.is_some() || cosmetic) && (!w.pack.items.stock_loot || condition.is_some()) {
            return Ok(false);
        }
        if cosmetic && authentic_cosmetic(&w.pack.items, &w.controls, id, &item, false).is_none() {
            return Ok(false);
        }
        if state.wet_cooldown.is_some()
            && (condition.is_some() || w.controls.get(Control(121, id, 0)).is_none())
        {
            return Ok(false);
        }
        if factory_device(&state) && (condition.is_some()
            || authentic_device(&w.pack.items, &w.controls, id, &item, false).is_none())
        {
            return Ok(false);
        }
        let mut fields = prior.clone();
        let mut document = None;
        if let Some(req) = intent {
            if req.recipe_title != state.recipe_title || req.clean_visual != cosmetic {
                return Ok(false);
            }
            if req.packed_jars != state.packed_jars || req.no_label != state.no_label { return Ok(false); }
            match (state.craft_counts(), req.ingredients.as_ref()) {
                (None, None) => (),
                (Some(expected), Some(echo)) if expected.len() == echo.len()
                    && expected.iter().all(|(key, count)| echo.get(key) == Some(count)) => (),
                _ => return Ok(false),
            }
            let keys = req.print_keys.as_ref().map(|[title, media, issue]| {
                (title.as_str(), media.as_str(), issue.as_str())
            });
            if keys != state.print_keys {
                return Ok(false);
            }
            let component = state.fluid.map(|contents| {
                let mut bytes = Vec::new();
                contents.write_component(&mut bytes);
                bytes
            });
            if req.fluid_echo != component {
                return Ok(false);
            }
            let Some(proposal) = Edit::proposal(&state, req.notes, req.map) else {
                return Ok(false);
            };
            document = proposal;
            fields.favorite = req.favorite;
            fields.name = req.name;
            if state.food.is_some_and(|f| f.name_cake) && state.custom_name.as_deref() == Some(fields.name.as_str()) {
                fields.name.clear();
            }
            if let Some(book) = &state.book
                && (document.is_some() || fields.name != prior.name)
            {
                // Packet 149 has no lock field. The only new server lock is
                // generated on first authorship for a write-once script.
                let once = state
                    .definition
                    .tags
                    .iter()
                    .any(|t| t == "base:lockonwrite");
                if book.locked_by.as_deref().is_some_and(|owner| {
                    once || owner != w.records[&who.owner].account.name.as_str()
                }) || once && book.notes.iter().any(|page| !page.is_empty())
                {
                    self.live[i].notify(prior.frame(who.online(), id, parent, &state));
                    return Ok(false);
                }
                if once && book.writable {
                    let seal = loot::Random::new().below(1_000_000)?;
                    let edit =
                        document.get_or_insert_with(|| Edit::Pages(book.notes.clone(), None));
                    let Edit::Pages(_, value) = edit else {
                        return Ok(false);
                    };
                    *value = Some(seal);
                }
            }
        }
        if let Some(value) = condition {
            if value == 0
                && ((state.activated && state.definition.drain.is_some())
                    || clothing::bags(&w.controls, who.owner).contains(&Some(id)))
            {
                return Ok(false);
            }
            fields.condition = value;
        }
        if fields == prior && document.is_none() {
            // An unchanged preference is still a chance to correct divergent
            // client fields, but must not advance the durable revision.
            if condition.is_none() && (supply || item.control.2 >= definitions::ORDINARY) {
                self.live[i].notify(prior.frame(who.online(), id, parent, &state));
            }
            return Ok(supply || item.control.2 >= definitions::ORDINARY);
        }
        if state.radio.is_some() && !fields.name.is_empty() {
            // An edited preset list can be shorter than the initial
            // list. Reserve room for the name on the initial radio
            // as well, since the preset journal is restored later.
            let reg = u16::from_be_bytes([item.group[8], item.group[9]]);
            let original = w.controls.get(Control(80, id, 0)).and_then(|draw| {
                definitions::Radio::initial(&w.pack.items, reg, id, state.condition, draw)
            });
            if original.is_none_or(|body| body.len() + 2 + fields.name.len() > 512) {
                return Ok(false);
            }
        }
        if fields
            .rewrite(&state, &mut item, false, document.as_ref())
            .is_none()
        {
            return Ok(false);
        }
        let Some(final_state) = w.pack.items.describe(&item.group[8..]) else {
            return Ok(false);
        };
        if Fields::read(&final_state).as_ref() != Some(&fields) {
            return Ok(false);
        }
        let mut edits = fields.save(id, &w.controls);
        if let Some(edit) = document
            && edit.save(id, &w.controls, &mut edits).is_none()
        {
            return Ok(false);
        }
        if let Some(parent) = parent
            && w.controls.get(item.control).is_none()
        {
            edits.push((item.control, -bags::PARENT - i64::from(parent)));
        }
        let Some((root, records)) = s.edit_path(item, &mut edits) else {
            return Ok(false);
        };
        let mut personal = issued(w, who.owner);
        let changed = &records[&root];
        let Some(group) = personal.get_mut(&changed.token) else {
            return Ok(false);
        };
        group.1.clone_from(&changed.group);
        let held = materials::held(&w.controls, who.owner);
        let Some(profile) = &w.records[&who.owner].profile else {
            return Ok(false);
        };
        if can_receive(&profile.body, &personal, held, false).is_none()
            || !w.controls.try_set_many(w.app.store(), &edits)?
        {
            return Ok(false);
        }
        w.storage.materials.extend(records);
        self.live[i].notify(fields.frame(who.online(), id, parent, &final_state));
        if held.contains(&Some(root)) {
            let frame = w.material_equipment(who);
            self.broadcast(i, &frame);
        }
        Ok(true)
    }
}
