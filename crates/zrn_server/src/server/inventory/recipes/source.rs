//! Parse the deterministic item-only subset of the stock block grammar.
//! Unsupported declarations fail preparation rather than shedding effects.
use super::*;
use std::io::Read;
mod cans;

impl Catalog {
    pub(in crate::server::inventory) fn load(path: &Path, defs: &Definitions) -> io::Result<Self> {
        let mut out = Self::default();
        if !path.try_exists()? {
            return Ok(out);
        }
        if !path.symlink_metadata()?.is_dir() {
            return Err(bad_source());
        }
        let mut files = BTreeMap::new();
        let mut filenames = BTreeSet::new();
        for file in std::fs::read_dir(path)? {
            let file = file?;
            let name = file.file_name().into_string().map_err(|_| bad_source())?;
            if files.len() == 128
                || !file.file_type()?.is_file()
                || !name.strip_suffix(".txt").is_some_and(identifier)
                || !filenames.insert(name.to_ascii_lowercase())
            {
                return Err(bad_source());
            }
            files.insert(name, file.path());
        }
        let mut budget = 4u64 << 20;
        let mut digest = Context::new(&SHA256);
        let mut names = BTreeSet::new();
        let by_tag = TagIndex::new(defs);
        for (name, path) in files {
            let mut data = String::new();
            std::fs::File::open(path)?
                .take(budget + 1)
                .read_to_string(&mut data)?;
            budget = budget
                .checked_sub(data.len() as u64)
                .ok_or_else(bad_source)?;
            for bytes in [name.as_bytes(), data.as_bytes()] {
                digest.update(&(bytes.len() as u32).to_be_bytes());
                digest.update(bytes);
            }
            let file = strip_comments(&data).ok_or_else(bad_source)?;
            out.module(&file, defs, &by_tag, &mut names).ok_or_else(|| {
                io::Error::other(format!(
                    "stock-recipes: unsupported or ambiguous definition in {name}"
                ))
            })?;
        }
        if out.entries.is_empty() && out.legacy.is_empty() && out.entities.is_empty() {
            return Err(bad_source());
        }
        out.digest = Some(digest.finish().as_ref().try_into().unwrap());
        Ok(out)
    }

    fn module(
        &mut self,
        mut data: &str,
        defs: &Definitions,
        by_tag: &TagIndex<'_>,
        names: &mut BTreeSet<String>,
    ) -> Option<()> {
        let (header, b'{') = token(&mut data)? else {
            return None;
        };
        if !header.split_ascii_whitespace().eq(["module", "Base"]) {
            return None;
        }
        let start = self.entries.len() + self.legacy.len() + self.entities.len();
        loop {
            let (line, end) = token(&mut data)?;
            if (line, end) == ("", b'}') {
                return (data.trim().is_empty()
                    && self.entries.len() + self.legacy.len() + self.entities.len() > start)
                    .then_some(());
            }
            if let Some(name) = line.strip_prefix("recipe ") {
                let name = name.trim();
                if end != b'{'
                    || self.legacy.len() >= 1024
                    || !names.insert(format!("recipe:{}", name.to_ascii_lowercase()))
                {
                    return None;
                }
                self.legacy
                    .push(legacy::Legacy::parse_recipe(name, &mut data, defs)?);
                continue;
            }
            let mut words = line.split_ascii_whitespace();
            let (Some(kind), Some(name), None) = (words.next(), words.next(), words.next()) else {
                return None;
            };
            if end != b'{'
                || !identifier(name)
                || name.len() > 123
                || self.entries.len() + self.entities.len() >= 4096
            {
                return None;
            }
            if kind == "entity" {
                if !names.insert(format!("entity:{}", name.to_ascii_lowercase())) {
                    return None;
                }
                let recipe = Recipe::component(&mut data, defs, by_tag, name)?;
                self.entities.push((format!("Base.{name}"), recipe));
                continue;
            }
            if kind != "craftRecipe" || !names.insert(name.to_ascii_lowercase()) {
                return None;
            }
            let recipe = Recipe::parse(&mut data, defs, by_tag, name, false)?;
            self.record(defs, &recipe)?;
            if recipe.learned && (!recipe.any.is_empty() || !recipe.all.is_empty()) {
                self.automatic.push((name.to_owned(), self.entries.len()));
            }
            self.entries.push(recipe);
            self.names
                .insert(format!("Base.{name}"), self.entries.len() as i32);
        }
    }
}

fn bad_source() -> io::Error {
    io::Error::other("stock-recipes: invalid private script directory or source")
}

pub(super) fn identifier(value: &str) -> bool {
    value.len() <= 128 && crate::server::strings::variable(value)
}

fn strip_comments(mut data: &str) -> Option<String> {
    data = crate::server::strings::without_bom(data);
    let mut out = String::with_capacity(data.len());
    while let Some((prefix, tail)) = data.split_once("/*") {
        let (comment, next) = tail.split_once("*/")?;
        if prefix.contains("*/") || comment.contains("/*") {
            return None;
        }
        out.push_str(prefix);
        data = next;
    }
    out.push_str(data);
    out.bytes()
        .all(|c| c.is_ascii_graphic() || matches!(c, b' ' | b'\n' | b'\r' | b'\t'))
        .then_some(out)
}

// A comma terminates each value. A brace opens or closes a block. Reject
// trailing unterminated strings and nested blocks outside this grammar.
pub(super) fn token<'a>(data: &mut &'a str) -> Option<(&'a str, u8)> {
    let i = data.find([',', '{', '}'])?;
    if i > 4096 {
        return None;
    }
    let (line, rest) = data.split_at(i);
    *data = &rest[1..];
    Some((crate::server::strings::trimmed(line), rest.as_bytes()[0]))
}

fn number(value: &str, max: u32) -> Option<u32> {
    if !value.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|n| (1..=max).contains(n))
}

fn research(value: &str) -> Option<Vec<String>> {
    let mut result = Vec::new();
    for name in value.split(';') {
        if !known_perk(name) || result.iter().any(|prior| prior == name) {
            return None;
        }
        result.push(name.to_owned());
    }
    Some(result)
}

fn skills(value: &str, max: u32) -> Option<Vec<(String, u32)>> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for pair in value.split(';') {
        let (perk, amount) = pair.split_once(':')?;
        if !known_perk(perk) || !seen.insert(perk) {
            return None;
        }
        out.push((perk.to_owned(), number(amount, max)?));
    }
    Some(out)
}

// Only the exact stable IDs of craft and survival perks.
fn known_perk(perk: &str) -> bool {
    matches!(
        perk,
        "Cooking"
            | "Woodwork"
            | "Farming"
            | "Fishing"
            | "Trapping"
            | "PlantScavenging"
            | "Doctor"
            | "Electricity"
            | "Blacksmith"
            | "MetalWelding"
            | "Mechanics"
            | "Tailoring"
            | "Tracking"
            | "Husbandry"
            | "FlintKnapping"
            | "Masonry"
            | "Pottery"
            | "Carving"
            | "Butchering"
            | "Glassmaking"
    )
}

fn boolean(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

// Resolve tags once from the authenticated item dictionary. Keep a
// stable union of alternatives, without admitting unsupported items
// under a tag that would have rejected their explicit registry names.
struct TagIndex<'a>(BTreeMap<&'a str, Vec<u16>>);

impl<'a> TagIndex<'a> {
    fn new(defs: &'a Definitions) -> Self {
        let mut tags = BTreeMap::<&str, Vec<u16>>::new();
        for (id, item) in defs.scripts() {
            for tag in &item.tags {
                tags.entry(tag.as_str()).or_default().push(id);
            }
        }
        Self(tags)
    }
    fn choices(&self, defs: &Definitions, selector: &str, keep:bool) -> Option<Vec<u16>> {
        let mut result = Vec::new();
        if let Some(list) = selector.strip_prefix("tags[").and_then(|s| s.strip_suffix(']')) {
            for tag in list.split(';') {
                let members = self.0.get(tag)?;
                if members.len() > 256 {
                    return None;
                }
                for &id in members {
                    if result.contains(&id) {
                        continue;
                    }
                    let full = format!("Base.{}", defs.loot_definition(id)?.name);
                    if result.len() >= 256 || input_registry(defs,&full,keep)? != id {
                        return None;
                    }
                    result.push(id);
                }
            }
        } else {
            for name in selector.strip_prefix('[')?.strip_suffix(']')?.split(';') {
                let id = input_registry(defs,name,keep)?;
                if result.len() >= 32 || result.contains(&id) {
                    return None;
                }
                result.push(id);
            }
        }
        (!result.is_empty()).then_some(result)
    }
}

fn shape(word: &str) -> Option<i32> {
    word.strip_prefix("shapedIndex:")?.parse().ok()
}

// The ordinary input pool has twelve exact pairs. Some outputs are
// supplies that the unrestricted ordinary factory cannot issue by name.
fn unstack_product(defs: &Definitions, input: &str, output: &str) -> Option<u16> {
    let expected = match input {
        "Base.RippedSheetsBundle" => "Base.RippedSheets",
        "Base.RippedSheetsDirtyBundle" => "Base.RippedSheetsDirty",
        "Base.RippedSheetsSterilizedBundle" => "Base.AlcoholRippedSheets",
        "Base.DenimStripsBundle" => "Base.DenimStrips",
        "Base.DenimStripsDirtyBundle" => "Base.DenimStripsDirty",
        "Base.LeatherStripsBundle" => "Base.LeatherStrips",
        "Base.LeatherStripsDirtyBundle" => "Base.LeatherStripsDirty",
        "Base.TwigsBundle" => "Base.Twigs",
        "Base.SheetRopeBundle" => "Base.SheetRope",
        "Base.RopeStack" => "Base.Rope",
        "Base.BarbedWireStack" => "Base.BarbedWire",
        "Base.WireStack" => "Base.Wire",
        _ => return None,
    };
    if !defs.stock_loot || output != expected { return None; }
    let (id, d) = defs.loot_item(output)?;
    if d.name != expected.strip_prefix("Base.")? || d.hidden || d.fluid.is_some()
        || d.bag.is_some() || d.mechanics.is_some() { return None; }
    if d.dirty_strip() { return Some(id); }
    if !d.simple { return None; }
    match d.name.as_str() {
        "RippedSheets" | "DenimStrips" | "LeatherStrips" | "AlcoholRippedSheets" => {
            let base = if d.name == "AlcoholRippedSheets" { "RippedSheets" } else { d.name.as_str() };
            let replacement = format!("Base.{base}Dirty");
            if d.family != "normal" || d.bandage_power != 2. || d.after_use.as_deref() != Some(replacement.as_str()) {
                return None;
            }
        }
        "Wire" if d.family == "drainable" && d.drain?.max_uses() == 10 => (),
        _ if registry(defs, output)? == id => (),
        _ => return None,
    }
    defs.create_item(id, 1, None)?;
    Some(id)
}

// Stock unpacking includes drainable, medical, bulb and battery outputs.
// Keep this exception local to the exact box-to-product relation. A generic
// item mapper must still resolve ordinary, script-clean items on both sides.
fn boxed_product(defs: &Definitions, count: usize, input: &str, output: &str) -> Option<u16> {
    let expected = match (count, input) {
        (6, "Base.CandleBox") => "Base.Candle",
        (6, "Base.ColdpackBox") => "Base.Coldpack",
        (6, "Base.LightBulbBox") => "Base.LightBulb",
        (12, "Base.AdhesiveTapeBox") => "Base.Scotchtape",
        (12, "Base.AntibioticsBox") => "Base.Antibiotics",
        (12, "Base.BandageBox") => "Base.Bandage",
        (12, "Base.BatteryBox") => "Base.Battery",
        (12, "Base.CottonBallsBox") => "Base.CottonBalls",
        (12, "Base.DuctTapeBox") => "Base.DuctTape",
        (12, "Base.SutureNeedleBox") => "Base.SutureNeedle",
        _ => return None,
    };
    if !defs.stock_loot || output != expected { return None; }
    let (id, d) = defs.loot_item(output)?;
    if d.name != output.strip_prefix("Base.")? || d.hidden || !d.simple || d.fluid.is_some()
        || d.bag.is_some() || d.mechanics.is_some() { return None; }
    match output {
        "Base.Battery" if id == 3179 && d.drain?.max_uses() == 142 => (),
        "Base.LightBulb" if id == 1150 && d.white_bulb() => (),
        "Base.Antibiotics" if d.food?.whole_medicine() => (),
        "Base.DuctTape" | "Base.Candle" if d.drain.is_some() => (),
        "Base.Bandage" if d.family == "normal" => (),
        _ if registry(defs, output)? == id => (),
        _ => return None,
    }
    defs.create_item(id, 1, None)?;
    Some(id)
}
// The three numbered food types deliberately differ from their carton
// names. Only a signed, sealed stock food can enter a carton recipe.
fn carton_food(defs: &Definitions, name: &str) -> Option<u16> {
    if !defs.stock_loot { return None; }
    let (id, d) = defs.loot_item(name)?;
    let food = d.food?;
    if d.name != name.strip_prefix("Base.")? || d.hidden || !d.simple || !food.packaged
        || !food.cant_eat || d.fluid.is_some()
        || !(food.canned && (food.opening_recipe.is_some() || food.unopened_can())
            || d.name == "Macandcheese")
    { return None; }
    defs.create_item(id, 1, None)?;
    Some(id)
}

fn carton_pair(defs: &Definitions, output: &str, input: &str, pack: bool) -> Option<(u16, u16)> {
    let (food, carton) = if pack { (input, output) } else { (output, input) };
    let name = food.strip_prefix("Base.")?;
    let stem = match name {
        "CannedCarrots2" => "CannedCarrots",
        "CannedPotato2" => "CannedPotato",
        "CannedTomato2" => "CannedTomato",
        "TinnedBeans" | "CannedBolognese" | "CannedChili" | "CannedCornedBeef" | "CannedCorn"
        | "CannedFruitCocktail" | "CannedFruitBeverage" | "CannedMilk" | "CannedMushroomSoup"
        | "CannedPeaches" | "CannedPeas" | "CannedPineapple" | "CannedSardines" | "TinnedSoup"
        | "TunaTin" | "Dogfood" | "MysteryCan" | "DentedCan" | "WaterRationCan" | "Macandcheese" => name,
        _ => return None,
    };
    if carton.strip_prefix("Base.")?.strip_suffix("_Box")? != stem { return None; }
    let a = carton_food(defs, food)?;
    let b = registry(defs, carton)?;
    Some(if pack { (b, a) } else { (a, b) })
}
impl OutputMapping {
    fn load_mapper(
        &mut self, data: &mut &str, defs: &Definitions, package: usize, carton: Option<bool>,
        unstack: bool,
    ) -> Option<()> {
        if self.default.is_some() || !self.entries.is_empty() {
            return None;
        }
        loop {
            let (line, end) = token(data)?;
            if (line, end) == ("", b'}') {
                return (self.default.is_some() || !self.entries.is_empty()).then_some(());
            }
            if end != b',' {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            if let Some(pack) = carton {
                let (output, input) = carton_pair(defs, key.trim(), value.trim(), pack)?;
                if self.entries.len() >= 23 || self.entries.iter().any(|(id, pattern)| {
                    *id == output || pattern.contains(&input)
                }) { return None; }
                self.entries.push((output, vec![input]));
                continue;
            }
            if key.trim().eq_ignore_ascii_case("default") {
                if package != 0 || self.default.replace(registry(defs, value.trim())?).is_some() {
                    return None;
                }
                continue;
            }
            let result = if unstack {
                unstack_product(defs, value.trim(), key.trim())?
            } else if package == 0 {
                registry(defs, key.trim())?
            } else {
                boxed_product(defs, package, value.trim(), key.trim())?
            };
            let mut pattern = Vec::new();
            for input in value.trim().split(';') {
                if pattern.len() >= LIMIT {
                    return None;
                }
                pattern.push(registry(defs, input.strip_prefix("item$").unwrap_or(input))?);
            }
            if self.entries.len() >= LIMIT || pattern.is_empty() {
                return None;
            }
            self.entries.push((result, pattern));
        }
    }
}

impl Recipe {
    fn component(data: &mut &str, defs: &Definitions, by_tag: &TagIndex<'_>, name: &str) -> Option<Self> {
        // Consume the complete entity. Unknown siblings, templates and
        // additional blocks must never be silently discarded.
        let (header, b'{') = token(data)? else {
            return None;
        };
        let mut words = header.split_ascii_whitespace();
        if !words.next()?.eq_ignore_ascii_case("component")
            || words.next()? != "CraftRecipe"
            || words.next().is_some()
        {
            return None;
        }
        let mut recipe = Self::parse(data, defs, by_tag, name, true)?;
        if token(data)? != ("", b'}') {
            return None;
        }
        recipe.tags.push("EntityRecipe".to_owned());
        Some(recipe)
    }

    // The material is a drainable, but these two recipes destroy the
    // entire input. There is exactly one empty bag in the output list.
    fn plain_sack(defs: &Definitions) -> Option<u16> {
        if !defs.stock_loot { return None; }
        let (sack, d) = defs.loot_item("Base.EmptySandbag")?;
        let bag = d.bag?;
        if d.family != "container" || d.name != "EmptySandbag" || !d.simple || d.hidden
            || d.maximum != 1 || d.weight != 500 || bag.restricted || bag.slot.is_some()
            || (bag.capacity, bag.reduction, bag.size) != (15, 50, 0)
            || !d.tags.iter().any(|t| t == "base:burlapbag")
        { return None; }
        defs.create_item(sack, 1, None)?;
        Some(sack)
    }

    fn sew_sack(data: &mut &str, defs: &Definitions, by_tag: &TagIndex<'_>) -> Option<Self> {
        let sack = Self::plain_sack(defs)?;
        for expected in [("timedAction", "SewingCloth"), ("time", "200"), ("Tags", "InHandCraft"),
            ("category", "Tailoring"), ("xpAward", "Tailoring:8")] {
            let (line, b',') = token(data)? else { return None; };
            let (name, value) = line.split_once('=')?;
            if (name.trim(), value.trim()) != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (fabric, b',') = token(data)? else { return None; };
        let (tool, b',') = token(data)? else { return None; };
        let (thread, b',') = token(data)? else { return None; };
        if !fabric.split_ascii_whitespace().eq(["item", "1", "[Base.BurlapPiece]"])
            || !tool.split_ascii_whitespace().eq(["item", "1", "tags[base:sewingneedle]", "mode:keep"])
            || !thread.split_ascii_whitespace().eq(["item", "1", "tags[base:thread;base:twine]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (product, b',') = token(data)? else { return None; };
        if !product.split_ascii_whitespace().eq(["item", "1", "Base.EmptySandbag"])
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        let cloth = registry(defs, "Base.BurlapPiece")?;
        if defs.loot_definition(cloth)?.weight != 500 { return None; }
        let tools = by_tag.choices(defs, "tags[base:sewingneedle]", true)?;
        for &id in &tools {
            let needle = defs.loot_definition(id)?;
            if needle.family != "normal" || needle.weight != 10
                || !matches!(needle.name.as_str(), "Needle" | "Needle_Bone" | "Needle_Brass" | "Needle_Forged")
            { return None; }
        }
        let mut spools = Vec::new();
        for tag in ["base:thread", "base:twine"] {
            for &id in by_tag.0.get(tag).into_iter().flatten() {
                if spools.contains(&id) { continue; }
                let d = defs.loot_definition(id)?;
                let drain = d.drain?;
                let expected = match d.name.as_str() {
                    "FishingLine" => (300, 10), "PremiumFishingLine" => (100, 4),
                    "DentalFloss" => (100, 5), "Twine" => (500, 5), "Thread" => (100, 20),
                    "Thread_Aramid" | "Thread_Sinew" => (200, 10),
                    _ => return None,
                };
                if !d.simple || d.hidden || d.family != "drainable"
                    || (d.weight, drain.max_uses()) != expected || drain.keep || drain.switch
                    || drain.equip || drain.replacement.is_some() { return None; }
                spools.push(id);
            }
        }
        if !(1..=7).contains(&spools.len()) { return None; }
        let mut out = Self {
            time: 200, action: Some(bound_action("SewingCloth")?), category: Some("Tailoring".to_owned()),
            tags: vec!["InHandCraft".to_owned()], xp: skills("Tailoring:8", 10_000)?,
            sack: Some(sack), sew: true, output_lines: 1, ..Self::default()
        };
        for (line, choices, keep) in [(fabric, vec![cloth], false), (tool, tools, true), (thread, spools, false)] {
            out.push_line(defs, line, 1, true, choices.iter().copied())?;
            out.inputs.push(Slot { choices: choices.into(), keep, damaged: None, allow_favorite: keep,
                allow_destroyed: false, wear: 0, same_kind: false });
            out.sizes.push(1);
        }
        out.push_line(defs, product, 1, false, [sack])?;
        out.outputs.push(Product::Fixed(sack));
        Some(out)
    }

    fn empty_sack(data: &mut &str, defs: &Definitions, clay: bool) -> Option<Self> {
        let sack = Self::plain_sack(defs)?;
        let mut rule = Self {
            action: Some(bound_action("UnPackSack")?), time: 15, category: Some("Packing".to_owned()),
            tags: vec!["InHandCraft".to_owned()], sack: Some(sack),
            output_lines: if clay { 2 } else { 1 }, ..Self::default()
        };
        for expected in [("timedAction","UnPackSack"), ("time","15"),
            ("Tags","InHandCraft"), ("category","Packing")] {
            let (line,b',') = token(data)? else { return None; };
            let (name,value) = line.split_once('=')?;
            if (name.trim(), value.trim()) != expected { return None; }
        }
        if token(data)? != ("inputs",b'{') { return None; }
        let (line,b',') = token(data)? else { return None; };
        let declared = if clay { "item 1 [Base.Claybag] flags[IsFull] mode:destroy" }
            else { "item 1 [Base.Dirtbag;Base.Gravelbag;Base.Sandbag] mode:destroy" };
        if !line.split_ascii_whitespace().eq(declared.split_ascii_whitespace()) { return None; }
        let mut choices = Vec::new();
        for name in declared.split_ascii_whitespace().nth(2)?.strip_prefix('[')?.strip_suffix(']')?.split(';') {
            let (id, source) = defs.loot_item(name)?;
            let drain = source.drain?;
            if source.name != name.strip_prefix("Base.")? || !source.simple || source.hidden
                || source.weight != 2000 || drain.keep || drain.equip || drain.switch
                || drain.max_uses() != (if clay { 8 } else { 4 }) || drain.replacement != Some(sack)
            { return None; }
            choices.push(id);
        }
        rule.push_line(defs,line,1,true,choices.iter().copied())?;
        rule.inputs.push(Slot {
            choices: choices.into(), keep: false, damaged: None, allow_favorite: false,
            allow_destroyed: false, wear: 0, same_kind: false,
        });
        rule.sizes.push(1);
        if token(data)? != ("",b'}') || token(data)? != ("outputs",b'{') { return None; }
        if clay {
            let (output,b',') = token(data)? else { return None; };
            let id = registry(defs,"Base.Clay")?;
            if !output.split_ascii_whitespace().eq(["item","8","Base.Clay"])
                || defs.loot_definition(id)?.weight != 300 { return None; }
            rule.push_line(defs,output,8,false,[id])?;
            rule.outputs.extend(std::iter::repeat_n(Product::Fixed(id),8));
        }
        let (output,b',') = token(data)? else { return None; };
        if !output.split_ascii_whitespace().eq(["item","1","Base.EmptySandbag"])
            || token(data)? != ("",b'}') || token(data)? != ("",b'}') { return None; }
        rule.push_line(defs,output,1,false,[sack])?;
        rule.outputs.push(Product::Fixed(sack));
        Some(rule)
    }

    // Each declaration consumes a single physical tray. The food output
    // is repeated six times before returning the empty vessel. Keep the
    // mapping in script order for the Lua view as well as the receipt.
    fn baked_servings(data: &mut &str, defs: &Definitions, name: &str) -> Option<Self> {
        let cookies = name == "Get6Cookies";
        let muffins = name == "Get6Muffins";
        const MUFFINS: [(&str, &str); 2] = [
            ("Base.BakingTray_Muffin_Recipe", "Base.MuffinGeneric"),
            ("Base.BakingTray_Muffin", "Base.MuffinGeneric"),
        ];
        const PAIRS: [(&str, &str); 6] = [
            ("Base.Muffintray_Biscuit", "Base.Biscuit"),
            ("Base.CookiesChocolateDough", "Base.CookiesChocolate"),
            ("Base.CookieChocolateChipDough", "Base.CookieChocolateChip"),
            ("Base.CookiesOatmealDough", "Base.CookiesOatmeal"),
            ("Base.CookiesSugarDough", "Base.CookiesSugar"),
            ("Base.CookiesShortbreadDough", "Base.CookiesShortbread"),
        ];
        if !defs.stock_loot { return None; }
        let tooltip = "Tooltip_Recipe_MustCookedGet";
        for expected in [("timedAction", "Making"), ("time", "60"),
            ("OnCreate", "RecipeCodeOnCreate.name_muffins"), ("Tooltip", tooltip),
            ("category", "Cooking"), ("Tags", "InHandCraft;Cooking")] {
            if expected.0 == "OnCreate" && !muffins { continue; }
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if (key.trim(), value.trim()) != expected { return None; }
        }
        let pairs = if cookies { &PAIRS[1..] } else if muffins { &MUFFINS[..] } else { &PAIRS[..1] };
        let vessel = if cookies { "Base.BakingTray" } else { "Base.MuffinTray" };
        let tray = registry(defs, vessel)?;
        if defs.loot_definition(tray)?.weight != 1000 { return None; }
        let mut recipe = Self {
            action: Some(bound_action("Making")?), time: 60, category: Some("Cooking".to_owned()),
            tags: vec!["InHandCraft".to_owned(), "Cooking".to_owned()], tooltip: Some(tooltip.to_owned()),
            food_pack: Some(FoodPack::Baked), mapped_count: 6, return_tray: Some(tray), output_lines: 2,
            muffins,
            ..Self::default()
        };
        let mut choices = Vec::new();
        let mut results = Vec::new();
        for &(batch, serving) in pairs {
            let (from, d) = defs.loot_item(batch)?;
            let (to, output) = defs.loot_item(serving)?;
            let f = d.food?;
            let g = output.food?;
            if d.name != batch.strip_prefix("Base.")? || output.name != serving.strip_prefix("Base.")?
                || !d.simple || !output.simple || d.hidden || output.hidden || !f.oven || !f.cookable
                || !f.thermal || f.empty_vessel() != Some(vessel) || f.cant_eat == cookies
                || (f.minutes_to_cook, f.minutes_to_burn) != (30., 60.)
                || f.hunger != f.base || !g.thermal || g.cookable || g.cant_eat || g.hunger != g.base
                || muffins && (!f.baking_batch() || f.base != -0.3 || g.base != -0.07 || (g.fresh, g.rotten) != (5, 8))
                || !muffins && (f.base != -0.23 || f.nutrients[0] != 6. * g.nutrients[0] || g.base != -0.05)
                || output.weight != 100 || g.empty_vessel().is_some() || g.unserved()
                || recipe.opened.insert(from, to).is_some() || !muffins && results.contains(&to)
            { return None; }
            choices.push(from);
                if !results.contains(&to) { results.push(to); }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (input, b',') = token(data)? else { return None; };
        let selector = pairs.iter().map(|p| p.0).collect::<Vec<_>>().join(";");
        let mapper = if cookies { " mappers[cookieTypes]" } else { "" };
        let inherit = if muffins { "InheritFood" } else { "InheritFoodAge;InheritCooked" };
        let expected = format!("item 1 [{selector}]{mapper} flags[IsCookedFoodItem;{inherit};ItemCount]");
        if !input.split_ascii_whitespace().eq(expected.split_ascii_whitespace())
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        recipe.push_line(defs, input, 1, true, choices.iter().copied())?;
        recipe.inputs.push(Slot {
            choices: choices.into(), keep: false, damaged: None, allow_favorite: false,
            allow_destroyed: false, wear: 0, same_kind: false,
        });
        recipe.sizes.push(1);
        let (output, b',') = token(data)? else { return None; };
        let (empty, b',') = token(data)? else { return None; };
        let target = if cookies { "mapper:cookieTypes" } else { pairs[0].1 };
        if !output.split_ascii_whitespace().eq(["item", "6", target])
            || !empty.split_ascii_whitespace().eq(["item", "1", vessel])
            || token(data)? != ("", b'}') { return None; }
        recipe.push_line(defs, output, 6, false, results)?;
        recipe.push_line(defs, empty, 1, false, [tray])?;
        if cookies {
            if token(data)? != ("itemMapper cookieTypes", b'{') { return None; }
            for &(batch, serving) in pairs {
                let (line, b',') = token(data)? else { return None; };
                let (to, from) = line.split_once('=')?;
                if (to.trim(), from.trim()) != (serving, batch) { return None; }
            }
            if token(data)? != ("", b'}') { return None; }
        }
        (token(data)? == ("", b'}')).then_some(recipe)
    }

    fn open_food_pack(data: &mut &str, defs: &Definitions, spec: PackSpec) -> Option<Self> {
        let (kind, action, duration, input, outputs, mapper, pairs) = spec;
        if !defs.stock_loot { return None; }
        let pasta = kind == FoodPack::Pasta;
        let duration_text = duration.to_string();
        for (name, expected) in [("timedAction", action), ("time", duration_text.as_str()),
            ("OnCreate", "RecipeCodeOnCreate.openMacAndCheese"),
            ("Tags", "InHandCraft;Cooking;CanBeDoneInDark"), ("category", "Cooking")] {
            if name == "OnCreate" && !pasta { continue; }
            let (line, b',') = token(data)? else { return None; };
            let (field, value) = line.split_once('=')?;
            if (field.trim(), value.trim()) != (name, expected) { return None; }
        }
        let mut recipe = Self {
            time: duration, category: Some("Cooking".to_owned()), action: Some(bound_action(action)?),
            tags: ["InHandCraft", "Cooking", "CanBeDoneInDark"].map(str::to_owned).to_vec(),
            dark: true, food_pack: Some(kind), output_lines: outputs.len(),
            favorite_source: pasta.then_some(0), ..Self::default()
        };
        let resolve = |name: &str, before: bool| -> Option<u16> {
            let (id, d) = defs.loot_item(name)?;
            let food = d.food?;
            if name.strip_prefix("Base.")? != d.name || !d.simple || d.hidden || !food.thermal
                || d.fluid.is_some() || food.unserved() != before || food.cant_eat != before
                || !before && (food.base >= 0. || food.empty_vessel().is_some())
                || name == "Base.Macaroni" && !d.tags.iter().any(|tag| tag == "base:pasta")
            { return None; }
            Some(id)
        };
        if token(data)? != ("inputs", b'{') { return None; }
        let (line, b',') = token(data)? else { return None; };
        if !line.split_ascii_whitespace().eq(input.split_ascii_whitespace())
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let names = input.split_ascii_whitespace().nth(2)?.strip_prefix('[')?.strip_suffix(']')?;
        let choices = names.split(';').map(|s| resolve(s, true)).collect::<Option<Vec<_>>>()?;
        recipe.push_line(defs, line, 1, true, choices.iter().copied())?;
        recipe.inputs.push(Slot {
            choices: choices.into(), keep: false, damaged: None, allow_favorite: pasta,
            allow_destroyed: false, wear: 0, same_kind: false,
        });
        recipe.sizes.push(1);
        for &(target, source) in pairs {
            recipe.opened.insert(resolve(source, true)?, resolve(target, false)?);
        }
        for &declared in outputs {
            let (line, b',') = token(data)? else { return None; };
            if !line.split_ascii_whitespace().eq(declared.split_ascii_whitespace()) { return None; }
            let mut parts = declared.split_ascii_whitespace().skip(1);
            let n = parts.next()?.parse::<usize>().ok()?;
            let output = parts.next()?;
            if mapper.is_empty() {
                let id = resolve(output, false)?;
                recipe.outputs.extend(std::iter::repeat_n(Product::Fixed(id), n));
                recipe.push_line(defs, line, n, false, [id])?;
            } else {
                let types = pairs.iter().map(|(target, _)| resolve(target, false)).collect::<Option<Vec<_>>>()?;
                recipe.push_line(defs, line, n, false, types)?;
                recipe.mapped_count = n;
            }
        }
        if token(data)? != ("", b'}') { return None; }
        if !mapper.is_empty() {
            let (header, b'{') = token(data)? else { return None; };
            if header.strip_prefix("itemMapper ")?.trim() != mapper { return None; }
            for &(target, source) in pairs {
                let (line, b',') = token(data)? else { return None; };
                let (to, from) = line.split_once('=')?;
                if (to.trim(), from.trim()) != (target, source) { return None; }
            }
            if token(data)? != ("", b'}') { return None; }
        }
        (token(data)? == ("", b'}')).then_some(recipe)
    }

    // Both recipes declare the same 55 triples in different orders. Use
    // the signed item references for matching, including the numbered packet
    // names and the plural SunflowerSeeds. A packet and its empty wrapper must
    // still teach the same growing season.
    fn seed_set(defs: &Definitions, packet: &str) -> Option<(u16, u16, u16)> {
        let key = packet.strip_prefix("Base.")?;
        let crop = key.strip_suffix("BagSeed2").or_else(|| key.strip_suffix("BagSeed"))?;
        if !identifier(crop) { return None; }
        let seed = if crop == "Sunflower" { "Base.SunflowerSeeds".to_owned() }
            else { format!("Base.{crop}Seed") };
        let (loose, d) = defs.loot_item(&seed)?;
        if d.name != seed.strip_prefix("Base.")? || !d.simple || d.hidden
            || !d.tags.iter().any(|tag| tag == "base:isseed") { return None; }
        if let Some(food) = d.food {
            if d.family != "food" || !matches!(d.weight, 20 | 100) || !food.planting_seed()
                || food.cookable != (crop == "Pumpkin") { return None; }
        } else if d.weight != 20 || registry(defs, &seed)? != loose { return None; }
        let (full, a) = defs.loot_item(packet)?;
        let (empty, b) = defs.loot_item(&format!("{packet}_Empty"))?;
        for (def, mass) in [(a, 100), (b, 20)] {
            let book = def.literature()?;
            if !def.simple || def.hidden || def.family != "literature" || def.weight != mass
                || !def.tags.iter().any(|s| s == "base:fastread")
                || book.style.as_deref() != Some("photo") || book.writable || book.pages != -1
                || !book.skill.is_empty() { return None; }
        }
        let [lesson] = a.literature()?.recipes.as_deref()? else { return None; };
        if !lesson.ends_with(" growing season") || a.literature()?.recipes != b.literature()?.recipes
            || a.name != key || b.name != format!("{key}_Empty") { return None; }
        Some((full, loose, empty))
    }

    fn thresh_grain(data: &mut &str, defs: &Definitions) -> Option<Self> {
        if !defs.stock_loot { return None; }
        for expected in [("timedAction", "Threshing"), ("time", "50"),
            ("Tags", "InHandCraft;Farming"), ("category", "Farming")] {
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if (key.trim(), value.trim()) != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (input, b',') = token(data)? else { return None; };
        if !input.split_ascii_whitespace().eq(["item", "1",
            "[Base.BarleySheafDried;Base.RyeSheafDried;Base.WheatSheafDried]",
            "mappers[grain]", "mode:destroy", "flags[Prop1]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (output, b',') = token(data)? else { return None; };
        if !output.split_ascii_whitespace().eq(["item", "1", "mapper:grain"])
            || token(data)? != ("", b'}') || token(data)? != ("itemMapper grain", b'{') { return None; }
        let mut choices = Vec::new();
        let mut products = Vec::new();
        let mut mapping = OutputMapping { positions: vec![0], used: true, ..OutputMapping::default() };
        for crop in ["Barley", "Rye", "Wheat"] {
            let (line, b',') = token(data)? else { return None; };
            let (left, right) = line.split_once('=')?;
            let (seed, dried) = (left.trim(), right.trim());
            if seed != format!("Base.{crop}Seed") || dried != format!("Base.{crop}SheafDried") { return None; }
            let (from, a) = defs.loot_item(dried)?;
            let (to, b) = defs.loot_item(seed)?;
            if !a.simple || !b.simple || a.hidden || b.hidden || a.name != dried.strip_prefix("Base.")?
                || b.name != seed.strip_prefix("Base.")? || a.weight != 1000 || b.weight != 20
                || !a.food?.feed_seed || !b.food?.feed_seed || !b.tags.iter().any(|s| s=="base:isseed") { return None; }
            choices.push(from);
            products.push(to);
            mapping.entries.push((to, vec![from]));
        }
        if token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        let mut recipe=Self {
            time: 50, category: Some("Farming".to_owned()), action: Some(bound_action("Threshing")?),
            tags: vec!["InHandCraft".to_owned(), "Farming".to_owned()],
            collect_seeds: true, output_lines: 1, sizes: vec![1],
            outputs: vec![Product::Mapped("grain".to_owned())], ..Self::default()
        };
        recipe.mappings.insert("grain".to_owned(), mapping);
        recipe.push_line(defs, input, 1, true, choices.iter().copied())?;
        recipe.push_line(defs, output, 1, false, products)?;
        recipe.inputs.push(Slot { choices: choices.into(), keep: false, damaged: None,
            allow_favorite: false, allow_destroyed: false, same_kind: false, wear: 0 });
        Some(recipe)
    }
    fn collect_seeds(data: &mut &str, defs: &Definitions, poppy: bool) -> Option<Self> {
        if !defs.stock_loot { return None; }
        let (source, output, mass, count, hunger) = if poppy {
            ("Base.PoppyPodsDried", "Base.PoppySeed", 100, 1, -0.01)
        } else { ("Base.SunflowerHeadDried", "Base.SunflowerSeeds", 200, 10, -0.05) };
        let (from, before) = defs.loot_item(source)?;
        let (to, after) = defs.loot_item(output)?;
        let meal = after.food?;
        if before.name != source.strip_prefix("Base.")? || after.name != output.strip_prefix("Base.")?
            || !before.simple || !after.simple || before.hidden || after.hidden
            || before.weight != mass || after.weight != 100 || !before.food?.unserved()
            || !meal.planting_seed() || meal.cant_eat || meal.cookable || meal.base != hunger
            || !after.tags.iter().any(|s| s == "base:isseed") { return None; }
        for expected in [("timedAction", "Making"), ("time", "50"),
            ("Tags", "InHandCraft;Farming"), ("category", "Farming")] {
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if (key.trim(), value.trim()) != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (input, b',') = token(data)? else { return None; };
        let name = format!("[{source}]");
        if !input.split_ascii_whitespace().eq(["item", "1", name.as_str(), "mode:destroy", "flags[Prop2]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (line, b',') = token(data)? else { return None; };
        let amount = count.to_string();
        if !line.split_ascii_whitespace().eq(["item", amount.as_str(), output])
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        let mut recipe = Self {
            time: 50, category: Some("Farming".to_owned()), action: Some(bound_action("Making")?),
            tags: vec!["InHandCraft".to_owned(), "Farming".to_owned()],
            sizes: vec![1], inputs: vec![Slot {
                choices: vec![from].into(), keep: false, damaged: None, allow_favorite: false,
                allow_destroyed: false, wear: 0, same_kind: false,
            }],
            collect_seeds: true, output_lines: 1, outputs: vec![Product::Fixed(to); count],
            ..Self::default()
        };
        recipe.push_line(defs, input, 1, true, [from])?;
        recipe.push_line(defs, line, count, false, [to])?;
        Some(recipe)
    }
    fn seed_packets(data: &mut &str, defs: &Definitions, packing: bool) -> Option<Self> {
        if !defs.stock_loot { return None; }
        const CROPS: usize = 55;
        let (time, tags) = if packing { ("10", "InHandCraft;Farming") }
            else { ("20", "InHandCraft;Farming;CanBeDoneInDark") };
        for expected in [("timedAction", "PutSeedsInPacket"), ("time", time),
            ("Tags", tags), ("category", "Farming")] {
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if (key.trim(), value.trim()) != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let mut recipe = Self {
            time: time.parse().ok()?, dark: !packing, seed_pack: Some(packing),
            action: Some(bound_action("PutSeedsInPacket")?), category: Some("Farming".to_owned()),
            tags: tags.split(';').map(str::to_owned).collect(), ..Self::default()
        };
        let sources: &[(usize, &str)] = if packing {
            &[(5, "mappers[seedType] flags[IsExclusive;ItemCount] mode:destroy"), (1, "flags[Prop2] mappers[seedType]")]
        } else { &[(1, "mappers[seedTypes;packetTypes]")] };
        for &(count, suffix) in sources {
            let (line, b',') = token(data)? else { return None; };
            let mut words = line.split_ascii_whitespace();
            if words.next()? != "item" || number(words.next()?, 5)? as usize != count { return None; }
            let selector = words.next()?.strip_prefix('[')?.strip_suffix(']')?;
            if !words.eq(suffix.split_ascii_whitespace()) { return None; }
            let mut choices = Vec::with_capacity(CROPS);
            for name in selector.split(';') {
                let (id, d) = defs.loot_item(name)?;
                if choices.len() >= CROPS || choices.contains(&id) || name.strip_prefix("Base.")? != d.name {
                    return None;
                }
                choices.push(id);
            }
            if choices.len() != CROPS { return None; }
            recipe.push_line(defs, line, count, true, choices.iter().copied())?;
            let slot = Slot { choices: choices.into(), keep: false, damaged: None,
                allow_favorite: false, allow_destroyed: false, same_kind: false, wear: 0 };
            recipe.inputs.extend((0..count).map(|i| Slot { same_kind: i > 0, ..slot.clone() }));
            recipe.sizes.push(count as u8);
        }
        if token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let targets: &[(usize, &str)] = if packing { &[(1,"seedType")] }
            else { &[(5,"seedTypes"), (1,"packetTypes")] };
        let mut lines = Vec::new();
        for &(count, key) in targets {
            let (line, b',') = token(data)? else { return None; };
            let mut words = line.split_ascii_whitespace();
            if words.next()? != "item" || number(words.next()?, 5)? as usize != count
                || words.next()?.strip_prefix("mapper:")? != key || words.next().is_some() { return None; }
            lines.push(line);
        }
        if token(data)? != ("", b'}') { return None; }
        for (&(count, key), line) in targets.iter().zip(lines) {
            let (header, b'{') = token(data)? else { return None; };
            if !header.split_ascii_whitespace().eq(["itemMapper", key]) { return None; }
            let mut mapping = OutputMapping {
                positions: if packing { vec![0, 5] } else { vec![0] }, used: true, ..OutputMapping::default()
            };
            let mut seen = BTreeSet::new();
            let mut products = Vec::with_capacity(CROPS);
            for _ in 0..CROPS {
                let (row, b',') = token(data)? else { return None; };
                let (output, inputs) = row.split_once('=')?;
                let (output, inputs) = (output.trim(), inputs.trim());
                let (full, loose, empty) = Self::seed_set(defs, if packing { output } else { inputs })?;
                let (result, pattern) = if packing { (full, vec![loose, empty]) }
                    else { (if key == "seedTypes" { loose } else { empty }, vec![full]) };
                if !seen.insert(full) || products.contains(&result)
                    || defs.loot_item(output)?.0 != result
                    || inputs.split(';').count() != pattern.len() { return None; }
                for ((source, &expected), &slot) in inputs.split(';').zip(&pattern).zip(&mapping.positions) {
                    if defs.loot_item(source)?.0 != expected || !recipe.inputs[slot].choices.contains(&expected)
                        || mapping.entries.iter().any(|(_, prior)| prior.contains(&expected)) { return None; }
                }
                mapping.entries.push((result, pattern));
                products.push(result);
            }
            if token(data)? != ("", b'}') { return None; }
            recipe.mappings.insert(key.to_owned(), mapping);
            recipe.push_line(defs, line, count, false, products)?;
            recipe.outputs.extend(std::iter::repeat_n(Product::Mapped(key.to_owned()), count));
            recipe.output_lines += 1;
        }
        (token(data)? == ("", b'}')).then_some(recipe)
    }
    fn cooking(data: &mut &str, defs: &Definitions, action: &str, time: u32) -> Option<Self> {
        if !defs.stock_loot { return None; }
        let duration = time.to_string();
        for expected in [("timedAction", action), ("time", duration.as_str()),
            ("Tags", "InHandCraft;Cooking"), ("category", "Cooking")] {
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if (key.trim(), value.trim()) != expected { return None; }
        }
        let xp = if action == "MixingBowl" {
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if key.trim() != "xpAward" || value.trim() != "Cooking:3" { return None; }
            skills(value.trim(), 10_000)?
        } else { Vec::new() };
        if token(data)? != ("inputs", b'{') { return None; }
        Some(Self {
            time, xp, category: Some("Cooking".to_owned()), action: Some(bound_action(action)?),
            tags: vec!["InHandCraft".to_owned(), "Cooking".to_owned()],
            output_lines: 1, ..Self::default()
        })
    }

    // CakeBatter is an ordinary item in the stock scripts. InheritFoodAge
    // has no Food source here, so CakePrep starts at the committed hour.
    fn place_cake(data: &mut &str, defs: &Definitions) -> Option<Self> {
        if !defs.stock_loot { return None; }
        for expected in [("timedAction", "MixingBowl"), ("time", "30"), ("category", "Cooking"),
            ("Tags", "InHandCraft;Cooking"), ("xpAward", "Cooking:3")] {
            let (line, b',') = token(data)? else { return None; };
            let (name, value) = line.split_once('=')?;
            if (name.trim(), value.trim()) != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let pan = registry(defs, "Base.BakingPan")?;
        let (batter, mix) = defs.loot_item("Base.CakeBatter")?;
        let (cake, tray) = defs.loot_item("Base.CakePrep")?;
        let (bowl, vessel) = defs.loot_item("Base.Bowl")?;
        if defs.loot_definition(pan)?.weight != 1000
            || !mix.simple || mix.hidden || mix.name != "CakeBatter" || mix.family != "normal" || mix.weight != 300
            || !tray.simple || tray.hidden || !tray.food?.name_cake || tray.cake_title.is_none()
            || tray.food?.empty_vessel() != Some("Base.BakingPan")
            || vessel.hidden || vessel.weight != 500 || vessel.name != "Bowl" { return None; }
        let body = defs.fluid_data(bowl, 1, vessel.maximum, 0, false, None)?;
        let empty = defs.describe(&body)?.fluid?;
        if empty.name != "Bowl" || empty.capacity != 0.3 || empty.pour_ml()? != 0 { return None; }
        let mut out = Self {
            time: 30, action: Some(bound_action("MixingBowl")?), category: Some("Cooking".to_owned()),
            tags: vec!["InHandCraft".to_owned(), "Cooking".to_owned()], xp: skills("Cooking:3", 10_000)?,
            output_lines: 2, place_cake: true, ..Self::default()
        };
        for (id, expected) in [(pan, "item 1 [Base.BakingPan] mode:destroy flags[IsEmpty]"),
            (batter, "item 1 [Base.CakeBatter] flags[InheritFoodAge]")] {
            let (line, b',') = token(data)? else { return None; };
            if !line.split_ascii_whitespace().eq(expected.split_ascii_whitespace()) { return None; }
            out.push_line(defs, line, 1, true, [id])?;
            out.inputs.push(Slot { choices: vec![id].into(), keep: false, damaged: None, allow_favorite: false,
                allow_destroyed: false, wear: 0, same_kind: false });
            out.sizes.push(1);
        }
        if token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        for (id, name) in [(cake, "Base.CakePrep"), (bowl, "Base.Bowl")] {
            let (line, b',') = token(data)? else { return None; };
            if !line.split_ascii_whitespace().eq(["item", "1", name]) { return None; }
            out.push_line(defs, line, 1, false, [id])?;
            out.outputs.push(Product::Fixed(id));
        }
        (token(data)? == ("", b'}') && token(data)? == ("", b'}')).then_some(out)
    }

    fn knit_doily(data: &mut &str, defs: &Definitions, by_tag: &TagIndex<'_>) -> Option<Self> {
        if !defs.stock_loot { return None; }
        for expected in [
            ("timedAction", "Knitting"), ("time", "200"), ("Tags", "InHandCraft"),
            ("category", "Tailoring"), ("SkillRequired", "Tailoring:1"),
            ("xpAward", "Tailoring:9"), ("NeedToBeLearn", "true"),
        ] {
            let (line, b',') = token(data)? else { return None; };
            let (name, value) = line.split_once('=')?;
            if (name.trim(), value.trim()) != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (tool, b',') = token(data)? else { return None; };
        let (input, b',') = token(data)? else { return None; };
        if !tool.split_ascii_whitespace().eq(["item", "1", "tags[base:knittingneedles]", "mode:keep"])
            || !input.split_ascii_whitespace().eq(["item", "1", "[Base.Yarn]", "flags[InheritColor]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (product, b',') = token(data)? else { return None; };
        if !product.split_ascii_whitespace().eq(["item", "1", "Base.Doily"])
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        let tools = by_tag.choices(defs, "tags[base:knittingneedles]", true)?;
        for id in &tools {
            let d = defs.loot_definition(*id)?;
            if !matches!(d.name.as_str(), "KnittingNeedles" | "KnittingNeedles_Bone" | "KnittingNeedles_Wood")
                || d.weight != 300 || d.family != "normal" { return None; }
        }
        let (yarn, material) = defs.loot_item("Base.Yarn")?;
        let doily = registry(defs, "Base.Doily")?;
        if material.family != "normal" || material.hidden || material.weight != 300
            || defs.loot_definition(doily)?.weight != 100 { return None; }
        let (_, sample) = defs.create_variant(yarn, 1, None, Some(3))?;
        defs.describe(&sample)?.yarn_tint(&sample)?;
        defs.create_item(doily, 1, None)?;
        let mut out = Self {
            time: 200, action: Some(bound_action("Knitting")?), category: Some("Tailoring".to_owned()),
            tags: vec!["InHandCraft".to_owned()], required: skills("Tailoring:1", 10)?,
            xp: skills("Tailoring:9", 10_000)?, learned: true, knit: true, output_lines: 1,
            ..Self::default()
        };
        for (line, choices, keep) in [(tool, tools, true), (input, vec![yarn], false)] {
            out.push_line(defs, line, 1, true, choices.iter().copied())?;
            out.inputs.push(Slot { choices: choices.into(), keep, damaged: None, allow_favorite: keep,
                allow_destroyed: false, wear: 0, same_kind: false });
            out.sizes.push(1);
        }
        out.push_line(defs, product, 1, false, [doily])?;
        out.outputs.push(Product::Fixed(doily));
        Some(out)
    }

    fn powder_milk(data: &mut &str, defs: &Definitions, recipe: PowderMilk) -> Option<Self> {
        if !defs.stock_loot { return None; }
        let (duration, selector, water, quantity) = match recipe {
            PowderMilk::Bottle => ("20", "[Base.FeedingBottle]", "1.0", "1"),
            PowderMilk::Bucket => ("70", "tags[base:bucket]", "10.0", "10"),
        };
        for (key, value) in [("timedAction", "Making"), ("Icon", "Item_WaterDrop"), ("time", duration),
            ("Tags", "InHandCraft;Cooking;CanBeDoneInDark"), ("category", "Cooking"),
            ("OnCreate", "RecipeCodeOnCreate.makeMilkFromPowder")] {
            let (line, b',') = token(data)? else { return None; };
            let (k,v) = line.split_once('=')?;
            if (k.trim(), v.trim()) != (key, value) { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (parent, b',') = token(data)? else { return None; };
        let (liquid, b',') = token(data)? else { return None; };
        let (powder, b',') = token(data)? else { return None; };
        if !parent.split_ascii_whitespace().eq(["item", "1", selector, "mode:keep"])
            || !liquid.split_ascii_whitespace().eq(["-fluid", water, "[Water]"])
            || !powder.split_ascii_whitespace().eq(["item", quantity, "[Base.AnimalMilkPowder]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{')
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        let mut vessels = Vec::new();
        for (id, def) in defs.scripts() {
            if !recipe.milk_vessel(def) { continue; }
            let Some(body) = defs.fluid_data(id, 1, def.maximum, 0, false, None) else { continue; };
            let vessel = defs.describe(&body)?.fluid?;
            if vessel.pour_ml() == Some(0) && vessel.capacity == recipe.uses() as f32
                && vessel.opening_recipe.is_none() && !vessel.locked { vessels.push(id); }
        }
        let (bag, def) = defs.loot_item("Base.AnimalMilkPowder")?;
        let spec = def.drain?;
        if def.name != "AnimalMilkPowder" || def.hidden || !def.simple || def.weight != 1300
            || spec.max_uses() != 20 || !spec.cant_eat || spec.equip || spec.switch || spec.keep
            || spec.replacement.is_some() || !(1..=LIMIT).contains(&vessels.len()) { return None; }
        let mut out = Self {
            time: duration.parse().ok()?, action: Some(bound_action("Making")?),
            tags: ["InHandCraft", "Cooking", "CanBeDoneInDark"].into_iter().map(str::to_owned).collect(),
            category: Some("Cooking".to_owned()), dark: true, icon: Some("Item_WaterDrop".to_owned()),
            powder: Some(recipe), ..Self::default()
        };
        for (line, count, choices, keep) in [(parent, 1, vessels, true),
            (powder, recipe.uses() as usize, vec![bag], false)] {
            out.push_line(defs, line, count, true, choices.iter().copied())?;
            if keep { out.consume_from_last(liquid.strip_prefix('-')?)?; }
            out.inputs.push(Slot { choices: choices.into(), keep, damaged: None, allow_favorite: keep,
                allow_destroyed: false, wear: 0, same_kind: false });
            out.sizes.push(1);
        }
        Some(out)
    }

    fn open_bottle(data: &mut &str, defs: &Definitions, style: BottleOpening) -> Option<Self> {
        if !defs.stock_loot { return None; }
        let (action, duration, tag, choices) = match style {
            BottleOpening::Beer => ("OpenBeerBottle", "15", "base:bottleopener",
                "[Base.BeerBottle;Base.BeerImported]"),
            BottleOpening::Wine => ("UncorkBottle", "30", "base:corkscrew",
                "[Base.Wine;Base.Wine2;Base.WineAged]"),
        };
        for (name, expected) in [("timedAction", action), ("time", duration), ("AllowBatchCraft", "false"),
            ("Tags", "InHandCraft;Cooking;CanBeDoneInDark"), ("category", "Cooking")] {
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if key.trim() != name || value.trim() != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (tool, b',') = token(data)? else { return None; };
        let (bottle, b',') = token(data)? else { return None; };
        if !tool.split_ascii_whitespace().eq(["item", "1", &format!("tags[{tag}]"), "mode:keep"])
            || !bottle.split_ascii_whitespace().eq(["item", "1", choices, "mode:keep",
                "flags[DontPutBack;IsSealed;Prop2;Unseal;ItemCount]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let mut tools = Vec::new();
        for (id, entry) in defs.scripts() {
            if entry.family == "normal" && entry.tags.iter().any(|s| s == tag)
                && registry(defs, &format!("Base.{}", entry.name)) == Some(id) {
                tools.push(id);
            }
        }
        let mut vessels = Vec::new();
        for name in choices[1..choices.len()-1].split(';') {
            let Some((id, entry)) = defs.loot_item(name) else { continue; };
            if entry.name != name.strip_prefix("Base.")? || entry.hidden || entry.family != "normal" { return None; }
            let origin = if style == BottleOpening::Beer { 5 } else { 10 };
            let bytes = defs.fluid_data(id, 1, entry.maximum, origin, false, None)?;
            style.sealed(&defs.describe(&bytes)?)?;
            vessels.push(id);
        }
        if tools.is_empty() || tools.len() > LIMIT || vessels.is_empty() { return None; }
        let mut recipe = Self {
            time: duration.parse().ok()?, action: Some(bound_action(action)?), batch: Some(false),
            tags: ["InHandCraft", "Cooking", "CanBeDoneInDark"].into_iter().map(str::to_owned).collect(),
            category: Some("Cooking".to_owned()), dark: true, unseal: Some(style), ..Self::default()
        };
        for (line, members) in [(tool, tools), (bottle, vessels)] {
            recipe.push_line(defs, line, 1, true, members.iter().copied())?;
            recipe.inputs.push(Slot {
                choices: members.into(), keep: true, damaged: None, allow_favorite: true,
                allow_destroyed: false, wear: 0, same_kind: false,
            });
            recipe.sizes.push(1);
        }
        if style == BottleOpening::Wine {
            let (line, b',') = token(data)? else { return None; };
            if !line.split_ascii_whitespace().eq(["item", "1", "Base.Cork"]) { return None; }
            let cork = registry(defs, "Base.Cork")?;
            recipe.push_line(defs, line, 1, false, [cork])?;
            recipe.outputs.push(Product::Fixed(cork));
            recipe.output_lines = 1;
        }
        (token(data)? == ("", b'}') && token(data)? == ("", b'}')).then_some(recipe)
    }

    fn case_recipe(data: &mut &str, defs: &Definitions, case: DrinkCase) -> Option<Self> {
        use DrinkCase::*;
        if !defs.stock_loot { return None; }
        let (action, selector, mapped, flags) = match case {
            OpenBeer => ("Making", "[Base.BeerPack;Base.BeerCanPack]", Some("itemType"),
                "mappers[itemType] flags[AllowFavorite;InheritFavorite]"),
            PackBeer => ("PackingBox", "[Base.BeerBottle]", None,
                "mode:destroy flags[AllowFavorite;InheritFavorite;IsSealed;ItemCount]"),
            OpenWine => ("UnPackBox", "[Base.WineWhite_Boxed;Base.WineRed_Boxed]", Some("wineType"),
                "mappers[wineType] flags[AllowFavorite;InheritFavorite]"),
            PackWine => ("PackingBox", "[Base.Wine;Base.Wine2]", Some("wineType"),
                "mappers[wineType] flags[AllowFavorite;InheritFavorite;IsExclusive;ItemCount;IsSealed]"),
        };
        let tags = if case == PackWine { "InHandCraft;Cooking" } else { "InHandCraft;Cooking;CanBeDoneInDark" };
        for (name, expected) in [("timedAction", action), ("time", "80"), ("Tags", tags),
            ("category", "Packing"), ("recipeGroup", "OpenBox")].into_iter().take(4 + usize::from(case == OpenWine)) {
            let (line, b',') = token(data)? else { return None; };
            let (key, value) = line.split_once('=')?;
            if key.trim() != name || value.trim() != expected { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (input, b',') = token(data)? else { return None; };
        let (used, made): (usize, usize) = if case.packing() { (6, 1) } else { (1, 6) };
        let count = used.to_string();
        if !input.split_ascii_whitespace().eq(["item", &count, selector].into_iter().chain(flags.split_ascii_whitespace()))
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (output, b',') = token(data)? else { return None; };
        let key = mapped.map_or_else(|| "Base.BeerPack".to_owned(), |key| format!("mapper:{key}"));
        if !output.split_ascii_whitespace().eq(["item", &made.to_string(), &key])
            || token(data)? != ("", b'}') { return None; }
        if let Some(mapper) = mapped {
            let (header, b'{') = token(data)? else { return None; };
            if !header.split_ascii_whitespace().eq(["itemMapper", mapper]) { return None; }
        }
        let mut sources = Vec::new();
        let mut targets = Vec::new();
        let mut rules = OutputMapping { positions: vec![0], used: true, ..OutputMapping::default() };
        let pairs: &[(&str, &str)] = match case {
            OpenWine | PackWine => &[("Base.WineWhite_Boxed", "Base.Wine"), ("Base.WineRed_Boxed", "Base.Wine2")],
            OpenBeer => &[("Base.BeerPack", "Base.BeerBottle"), ("Base.BeerCanPack", "Base.BeerCan")],
            PackBeer => &[("Base.BeerPack", "Base.BeerBottle")],
        };
        for &(box_key, bottle_key) in pairs {
            let box_id = registry(defs, box_key)?;
            let (bottle_id, bottle) = defs.loot_item(bottle_key)?;
            if bottle.hidden || bottle.family != "normal" || bottle.name != bottle_key.strip_prefix("Base.")? { return None; }
            let fill = case.origin(&bottle.name)?;
            let body = defs.fluid_data(bottle_id, 1, bottle.maximum, fill, false, None)?;
            case.check_drink(&defs.describe(&body)?)?;
            let (from, to, before, after) = if case.packing() {
                (bottle_id, box_id, bottle_key, box_key)
            } else { (box_id, bottle_id, box_key, bottle_key) };
            if mapped.is_some() {
                let (entry, b',') = token(data)? else { return None; };
                let (result, pattern) = entry.split_once('=')?;
                if result.trim() != after || pattern.trim() != before { return None; }
                rules.entries.push((to, vec![from]));
            }
            sources.push(from);
            targets.push(to);
        }
        if mapped.is_some() && token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        let mut recipe = Self {
            time: 80, category: Some("Packing".to_owned()), action: Some(bound_action(action)?),
            group: (case == OpenWine).then_some("OpenBox"),
            tags: tags.split(';').map(str::to_owned).collect(), dark: case != PackWine,
            favorite_source: Some(0), output_lines: 1, drink_case: Some(case), ..Self::default()
        };
        recipe.push_line(defs, input, used, true, sources.iter().copied())?;
        let choices: Arc<[u16]> = sources.into();
        for position in 0..used {
            recipe.inputs.push(Slot {
                choices: choices.clone(), keep: false, damaged: None,
                allow_favorite: true, allow_destroyed: false, wear: 0, same_kind: position != 0,
            });
        }
        recipe.sizes.push(used as u8);
        let product = if let Some(mapper) = mapped {
            recipe.mappings.insert(mapper.to_owned(), rules);
            Product::Mapped(mapper.to_owned())
        } else { Product::Fixed(*targets.first()?) };
        recipe.push_line(defs, output, made, false, targets)?;
        recipe.outputs = vec![product; made];
        Some(recipe)
    }

    fn mixing_bowls(defs: &Definitions) -> Option<Vec<u16>> {
        let mut bowls = Vec::new();
        for key in ["Base.Bowl", "Base.ClayBowl"] {
            let (id, d) = defs.loot_item(key)?;
            if d.name != key.strip_prefix("Base.")? || d.family != "normal" || d.hidden
                || d.weight != 500 || !d.tags.iter().any(|tag| tag == "base:bowl")
            { return None; }
            let body = defs.fluid_data(id, 1, d.maximum, 0, false, None)?;
            let vessel = defs.describe(&body)?.fluid?;
            if vessel.name != "Bowl" || vessel.capacity != 0.3 || vessel.pour_ml()? != 0 { return None; }
            bowls.push(id);
        }
        Some(bowls)
    }

    fn scoop(data: &mut &str, defs: &Definitions) -> Option<Self> {
        let mut recipe = Self::cooking(data, defs, "MixingBowl", 30)?;
        let mut spoons = Vec::new();
        for (id, item) in defs.scripts() {
            if item.family == "normal" && item.tags.iter().any(|t| t == "base:spoon")
                && registry(defs, &format!("Base.{}", item.name)) == Some(id) {
                spoons.push(id);
            }
        }
        if !(1..=64).contains(&spoons.len()) { return None; }
        let ingredient = |name: &str, weight, hunger, dates: (i32, i32), nutrition: [f32; 4]| {
            let (id, def) = defs.loot_item(name)?;
            let f = def.food?;
            (def.simple && !def.hidden && def.weight == weight && def.name == name.strip_prefix("Base.")?
                && f.thermal && !f.cant_eat && !f.cookable && !f.canned && f.empty_vessel().is_none()
                && f.base == hunger && f.hunger == hunger && (f.fresh, f.rotten) == dates
                && f.nutrients == nutrition).then_some((id, f))
        };
        let (cone, shell) = ingredient("Base.Cone", 100, -0.05, (15, 20), [15., 2., 5., 10.])?;
        let (tub, ice) = ingredient("Base.Icecream", 200, -0.3, (1, 2), [1680., 26., 84., 180.])?;
        let (output, meal) = ingredient("Base.ConeIcecream", 200, -0.15, (1, 2), [470., 20., 44., 120.])?;
        if shell.melt.is_some() || !ice.packaged || !ice.good_frozen || !meal.good_frozen
            || ice.stress != -0.05 || ice.unhappy != -10. || meal.unhappy != -10.
            || ice.melt != Some("Base.IcecreamMelted") || meal.melt != Some("Base.ConeIcecreamMelted")
        { return None; }
        for (spec, count, choices, keep) in [
            ("item 1 tags[base:spoon] mode:keep", 1, spoons, true),
            ("item 1 [Base.Cone] flags[AllowFrozenItem;ItemCount]", 1, vec![cone], false),
            ("item 10 [Base.Icecream] flags[AllowFrozenItem;InheritFoodAge]", 10, vec![tub], false),
        ] {
            let (line, b',') = token(data)? else { return None; };
            if !line.split_ascii_whitespace().eq(spec.split_ascii_whitespace()) { return None; }
            recipe.push_line(defs, line, count, true, choices.iter().copied())?;
            recipe.inputs.push(Slot {
                choices: choices.into(), keep, damaged: None,
                allow_favorite: false, allow_destroyed: false, wear: 0, same_kind: false,
            });
            recipe.sizes.push(1);
        }
        if token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (out, b',') = token(data)? else { return None; };
        if !out.split_ascii_whitespace().eq(["item", "1", "Base.ConeIcecream"])
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        recipe.push_line(defs, out, 1, false, [output])?;
        recipe.outputs.push(Product::Fixed(output));
        recipe.measured_recipe = Some(MeasuredRecipe::Scoop);
        Some(recipe)
    }

    // The -fluid line is a child of the destroyed bowl. The dry line
    // measures hunger points from one box.
    fn breakfast(data: &mut &str, defs: &Definitions, mix: MeasuredRecipe) -> Option<Self> {
        let mut recipe = Self::cooking(data, defs, "MixingBowl", 20)?;
        let bowls = Self::mixing_bowls(defs)?;
        let ingredient = |key: &str, grams, hunger: f32, dates: (i32, i32), nutrition: [f32; 4]| {
            let (reg, def) = defs.loot_item(key)?;
            let f = def.food?;
            (def.name == key.strip_prefix("Base.")? && def.simple && !def.hidden && def.weight == grams
                && f.thermal && !f.cant_eat && !f.canned && f.hunger == hunger && f.base == hunger
                && (f.fresh, f.rotten) == dates && f.nutrients == nutrition
                && f.portion()[2..7] == [0.; 5]).then_some((reg, f))
        };
        let ((source, raw), (output, meal), liquid, portion, target) = match mix {
            MeasuredRecipe::Scoop => return None,
            MeasuredRecipe::Oats => (
                ingredient("Base.OatsRaw", 800, -0.5, (180, 365), [1500., 75., 45., 405.])?,
                ingredient("Base.Oatmeal", 800, -0.1, (1, 2), [300., 15., 9., 81.])?,
                "-fluid 0.3 categories[Water] mode:mixture", "item 10 [Base.OatsRaw]", "Base.Oatmeal",
            ),
            MeasuredRecipe::Cereal => (
                ingredient("Base.Cereal", 200, -0.4, (1_000_000_000, 1_000_000_000), [2360., 52., 26., 572.])?,
                ingredient("Base.CerealBowl", 800, -0.2, (4, 7), [295., 6.5, 3.25, 71.5])?,
                "-fluid 0.3 [CowMilk;SheepMilk]", "item 5 [Base.Cereal]", "Base.CerealBowl",
            ),
        };
        if !raw.packaged || raw.cookable || raw.thirst != 0. || raw.empty_vessel().is_some()
            || match mix {
                MeasuredRecipe::Oats => !meal.good_hot || !meal.cookable || !meal.oven || meal.thirst != 0.
                    || (meal.minutes_to_cook, meal.minutes_to_burn) != (5., 30.),
                MeasuredRecipe::Scoop => return None,
                MeasuredRecipe::Cereal => meal.cookable || meal.thirst != -0.15,
            }
            || meal.serving != Some(("Base.Bowl", 500, false)) { return None; }
        let (dish, b',') = token(data)? else { return None; };
        let (fill, b',') = token(data)? else { return None; };
        let (box_line, b',') = token(data)? else { return None; };
        if !dish.split_ascii_whitespace().eq(["item", "1", "[Base.Bowl;Base.ClayBowl]", "mode:destroy", "flags[ItemCount]"])
            || !fill.split_ascii_whitespace().eq(liquid.split_ascii_whitespace())
            || !box_line.split_ascii_whitespace().eq(portion.split_ascii_whitespace())
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (out, b',') = token(data)? else { return None; };
        if !out.split_ascii_whitespace().eq(["item", "1", target])
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        for (line, count, choices) in [(dish, 1, bowls), (box_line, mix.uses() as usize, vec![source])] {
            recipe.push_line(defs, line, count, true, choices.iter().copied())?;
            if count == 1 { recipe.consume_from_last(fill.strip_prefix('-')?)?; }
            recipe.inputs.push(Slot {
                choices: choices.into(), keep: false, damaged: None,
                allow_favorite: false, allow_destroyed: false, wear: 0, same_kind: false,
            });
            recipe.sizes.push(1);
        }
        recipe.push_line(defs, out, 1, false, [output])?;
        recipe.outputs.push(Product::Fixed(output));
        recipe.measured_recipe = Some(mix);
        Some(recipe)
    }

    // MakeBowlOfBeans consumes both ItemCount sources. Crafting suppresses
    // the usual replacement on using the tin. The filled bowl retains its
    // own vessel, heating schedule and CookedFood flags.
    fn bean_bowl(data: &mut &str, defs: &Definitions) -> Option<Self> {
        let mut recipe = Self::cooking(data, defs, "MixingBowl", 80)?;
        let bowls = Self::mixing_bowls(defs)?;
        let ingredient = |key: &str, weight, times| {
            let (registry, d) = defs.loot_item(key)?;
            let f = d.food?;
            (d.name == key.strip_prefix("Base.")? && d.simple && !d.hidden && d.weight == weight
                && f.thermal && f.oven && f.cookable && !f.cant_eat
                && (f.fresh, f.rotten) == (2, 4) && f.base == -0.24 && f.hunger == f.base
                && f.unhappy == 10. && f.boredom == 0. && f.thirst == 0.
                && f.nutrients == [170., 7., 1., 33.]
                && (f.minutes_to_cook, f.minutes_to_burn) == times).then_some((registry, f))
        };
        let (source, tin) = ingredient("Base.OpenBeans", 800, (10., 30.))?;
        let (output, meal) = ingredient("Base.BeanBowl", 1500, (20., 40.))?;
        if !tin.canned || !tin.empty_tin || !tin.remove_unhappiness || !meal.remove_negative
            || !meal.good_hot || meal.serving != Some(("Base.Bowl", 500, false)) { return None; }
        for (key, flags, choices) in [
            ("[Base.Bowl;Base.ClayBowl]", "mode:destroy flags[ItemCount]", bowls),
            ("[Base.OpenBeans]", "flags[InheritFood;ItemCount]", vec![source]),
        ] {
            let (line, b',') = token(data)? else { return None; };
            if !line.split_ascii_whitespace().eq(["item", "1", key].into_iter()
                .chain(flags.split_ascii_whitespace())) { return None; }
            recipe.push_line(defs, line, 1, true, choices.iter().copied())?;
            recipe.inputs.push(Slot {
                choices: choices.into(), keep: false, damaged: None,
                allow_favorite: false, allow_destroyed: false, wear: 0, same_kind: false,
            });
            recipe.sizes.push(1);
        }
        if token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (line, b',') = token(data)? else { return None; };
        if !line.split_ascii_whitespace().eq(["item", "1", "Base.BeanBowl"])
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        recipe.push_line(defs, line, 1, false, [output])?;
        recipe.outputs.push(Product::Fixed(output));
        recipe.serve_beans = true;
        Some(recipe)
    }
    // This stock recipe uses each whole food as an ItemCount input. Only
    // age carries over. Nutrition, weight and temperature use the output script.
    fn hot_dog(data: &mut &str, defs: &Definitions) -> Option<Self> {
        let mut recipe = Self::cooking(data, defs, "Making", 15)?;
        let food = |key: &str, hunger: f32| {
            let (registry, d) = defs.loot_item(key)?;
            let f = d.food?;
            (d.name == key.strip_prefix("Base.")? && d.simple && !d.hidden
                && f.thermal && !f.cant_eat && f.empty_vessel().is_none()
                && (f.fresh, f.rotten) == (3, 6) && f.base == hunger && f.hunger == hunger)
                .then_some(registry)
        };
        for key in ["Base.BunsHotdog_single", "Base.Hotdog_single"] {
            let (line, b',') = token(data)? else { return None; };
            let selector = format!("[{key}]");
            if !line.split_ascii_whitespace().eq(["item", "1", selector.as_str(),
                "flags[InheritFoodAge;ItemCount]"]) { return None; }
            let id = food(key, -0.1)?;
            recipe.push_line(defs, line, 1, true, [id])?;
            recipe.inputs.push(Slot {
                choices: vec![id].into(), keep: false, damaged: None,
                allow_favorite: false, allow_destroyed: false, wear: 0, same_kind: false,
            });
            recipe.sizes.push(1);
        }
        if token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (line, b',') = token(data)? else { return None; };
        let key = "Base.Hotdog";
        if !line.split_ascii_whitespace().eq(["item", "1", key])
            || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        let target = food(key, -0.2)?;
        recipe.push_line(defs, line, 1, false, [target])?;
        recipe.outputs.push(Product::Fixed(target));
        recipe.inherit_age = true;
        Some(recipe)
    }

    // ItemCount consumes one physical batch, even on an inedible muffin tray.
    // Its script determines the returned vessel independently of the mapper.
    fn empty_tray(data: &mut &str, defs: &Definitions) -> Option<Self> {
        const BATCHES: [&str; 8] = [
            "Base.CookiesChocolateDough", "Base.CookieChocolateChipDough",
            "Base.CookiesOatmealDough", "Base.CookiesSugarDough",
            "Base.CookiesShortbreadDough", "Base.BakingTray_Muffin",
            "Base.BakingTray_Muffin_Recipe", "Base.Muffintray_Biscuit",
        ];
        let mut recipe = Self::cooking(data, defs, "EmptyPan", 40)?;
        let (input, b',') = token(data)? else { return None; };
        let selector = format!("[{}]", BATCHES.join(";"));
        if !input.split_ascii_whitespace().eq(["item", "1", selector.as_str(),
            "flags[AllowRottenItem;ItemCount]", "mappers[trayType]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (output, b',') = token(data)? else { return None; };
        if !output.split_ascii_whitespace().eq(["item", "1", "mapper:trayType"])
            || token(data)? != ("", b'}') || token(data)? != ("itemMapper trayType", b'{') { return None; }
        let mut choices = Vec::new();
        let mut products = Vec::new();
        for key in BATCHES {
            let (line, b',') = token(data)? else { return None; };
            let (vessel, batch) = line.split_once('=')?;
            let vessel = vessel.trim();
            let name = key.strip_prefix("Base.")?;
            let (from, d) = defs.loot_item(key)?;
            let food = d.food?;
            let to = registry(defs, vessel)?;
            if batch.trim() != key || d.name != name || !d.simple || d.hidden
                || !food.thermal || !food.oven || !food.cookable
                || !matches!(vessel, "Base.BakingTray" | "Base.MuffinTray")
                || food.serving != Food::serving_vessel(name) || food.empty_vessel() != Some(vessel)
                || defs.loot_definition(to)?.weight != 1000 || recipe.opened.insert(from, to).is_some()
            { return None; }
            choices.push(from);
            if !products.contains(&to) { products.push(to); }
        }
        if products.len() != 2 || token(data)? != ("", b'}') || token(data)? != ("", b'}') { return None; }
        recipe.empty_tray = true;
        recipe.push_line(defs, input, 1, true, choices.iter().copied())?;
        recipe.inputs.push(Slot {
            choices: choices.into(), keep: false, damaged: None,
            allow_favorite: false, allow_destroyed: false, wear: 0, same_kind: false,
        });
        recipe.sizes.push(1);
        recipe.push_line(defs, output, 1, false, products)?;
        Some(recipe)
    }

    // OpenJarOfFood declares one mapped food. The callback also returns
    // one ordinary lid. Its condition defaults to nine for an unmarked jar.
    fn open_jar(data: &mut &str, defs: &Definitions) -> Option<Self> {
        if !defs.stock_loot { return None; }
        for field in ["timedAction=Making", "time=30", "OnCreate=RecipeCodeOnCreate.applyLidCondition",
            "Tags=InHandCraft;Cooking;CanBeDoneInDark", "category=Cooking"] {
            let (line, b',') = token(data)? else { return None; };
            let (name, value) = line.split_once('=')?;
            if field.split_once('=')? != (name.trim(), value.trim()) { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (input, b',') = token(data)? else { return None; };
        if !input.split_ascii_whitespace().eq(["item", "1", "tags[base:preservedfood]",
            "flags[AllowRottenItem;InheritFood;ItemCount]", "mappers[foodType]"])
            || token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        let (output, b',') = token(data)? else { return None; };
        if !output.split_ascii_whitespace().eq(["item", "1", "mapper:foodType"])
            || token(data)? != ("", b'}') || token(data)? != ("itemMapper foodType", b'{') { return None; }
        let lid = registry(defs, "Base.JarLid")?;
        if defs.loot_definition(lid)?.maximum != 10 { return None; }
        let mut recipe = Self {
            time: 30, category: Some("Cooking".to_owned()), action: Some(bound_action("Making")?),
            tags: ["InHandCraft", "Cooking", "CanBeDoneInDark"].map(str::to_owned).to_vec(),
            dark: true, jar_lid: Some(lid), output_lines: 1, ..Self::default()
        };
        let mut choices = Vec::new();
        let mut products = Vec::new();
        loop {
            let (line, end) = token(data)?;
            if (line, end) == ("", b'}') { break; }
            let (after, before) = line.split_once('=')?;
            let (before, after) = (before.trim(), after.trim());
            let (from, sealed) = defs.loot_item(before)?;
            let (to, opened) = defs.loot_item(after)?;
            if end != b',' || choices.len() >= 10 || !sealed.simple || !opened.simple
                || sealed.hidden || opened.hidden || sealed.weight != opened.weight
                || sealed.name != before.strip_prefix("Base.")? || opened.name != after.strip_prefix("Base.")?
                || after.strip_suffix("_Open") != Some(before)
                || !sealed.tags.iter().any(|t| t == "base:preservedfood")
                || !sealed.food?.jar_script(&sealed.name) || !opened.food?.open_jar_script(&opened.name)
                || !sealed.food?.thermal || !opened.food?.thermal
                || recipe.opened.insert(from, to).is_some() || products.contains(&to)
            { return None; }
            choices.push(from);
            products.push(to);
        }
        if choices.len() != 10 || token(data)? != ("", b'}') { return None; }
        recipe.push_line(defs, input, 1, true, choices.iter().copied())?;
        recipe.inputs.push(Slot {
            choices: choices.into(), keep: false, damaged: None,
            allow_favorite: false, allow_destroyed: false, wear: 0, same_kind: false,
        });
        recipe.sizes.push(1);
        recipe.push_line(defs, output, 1, false, products)?;
        Some(recipe)
    }

    // A charge exchange is neither a free battery output nor an ordinary
    // consumed ingredient. Admit only these bound, single-action declarations.
    fn portable_battery(data: &mut &str, defs: &Definitions, eject: bool) -> Option<Self> {
        if !defs.stock_loot { return None; }
        let fields = if eject {
            ["timedAction=DismantleElectrical", "time=30", "AllowBatchCraft=false"]
        } else {
            ["timedAction=MakingElectrical", "time=30", "OnCreate=RecipeCodeOnCreate.torchBatteryInsert"]
        };
        for expected in fields.into_iter().chain([
            "Tags=InHandCraft;CanBeDoneInDark;CanBeDoneWhileWalking", "category=Electrical",
        ]) {
            let (field, b',') = token(data)? else { return None; };
            let (key, value) = field.split_once('=')?;
            if expected.split_once('=')? != (key.trim(), value.trim()) { return None; }
        }
        if token(data)? != ("inputs", b'{') { return None; }
        let (line, b',') = token(data)? else { return None; };
        let flags = if eject {
            ["mode:keep", "flags[NotEmpty;ItemCount;InheritUsesAndEmpty]"]
        } else {
            ["flags[IsEmpty;AllowFavorite;ItemCount]", "mode:keep"]
        };
        if !line.split_ascii_whitespace().eq(["item", "1", "tags[base:flashlight;base:usesbattery]"]
            .into_iter().chain(flags)) { return None; }
        let mut receivers = Vec::new();
        for name in ["Torch", "HandTorch", "PenLight", "FlashLight_AngleHead", "FlashLight_AngleHead_Army",
            "Lantern_CraftedElectric", "Flashlight_Crafted", "SheepElectricShears"] {
            let Some((registry, d)) = defs.loot_item(&format!("Base.{name}")) else { continue; };
            if d.name != name || !d.simple || d.hidden || d.family != "drainable"
                || d.fluid.is_some()
                || d.mechanics.is_some_and(|part| name != "SheepElectricShears"
                    || part.condition_normal != 40. || part.vehicle_type != 0 || part.max_capacity.is_some())
                || !d.tags.iter().any(|tag| matches!(tag.as_str(), "base:flashlight" | "base:usesbattery"))
                || d.drain.is_none_or(|s| !s.keep || s.consolidate || s.replacement.is_some()
                    || !(1..=1024).contains(&s.max_uses()))
            { continue; }
            receivers.push(registry);
        }
        let (cell, d) = defs.loot_item("Base.Battery")?;
        if cell != 3179 || !d.simple || d.hidden || d.drain?.max_uses() != 142 { return None; }
        let mut out = Self {
            time: 30, category: Some("Electrical".to_owned()), batch: eject.then_some(false),
            action: Some(bound_action(if eject { "DismantleElectrical" } else { "MakingElectrical" })?),
            tags: ["InHandCraft", "CanBeDoneInDark", "CanBeDoneWhileWalking"].map(str::to_owned).to_vec(),
            walking: true, dark: true, cell_ejection: Some(eject), ..Self::default()
        };
        out.push_line(defs, line, 1, true, receivers.iter().copied())?;
        out.inputs.push(Slot {
            choices: receivers.into(), keep: true, damaged: None, allow_favorite: true,
            allow_destroyed: false, wear: 0, same_kind: false,
        });
        out.sizes.push(1);
        if !eject {
            let (cell_line, b',') = token(data)? else { return None; };
            if !cell_line.split_ascii_whitespace().eq(["item", "1", "[Base.Battery]", "flags[ItemCount]", "mode:destroy"]) {
                return None;
            }
            out.push_line(defs, cell_line, 1, true, [cell])?;
            out.inputs.push(Slot {
                choices: vec![cell].into(), keep: false, damaged: None,
                allow_favorite: false, allow_destroyed: false, wear: 0, same_kind: false,
            });
            out.sizes.push(1);
        }
        if token(data)? != ("", b'}') || token(data)? != ("outputs", b'{') { return None; }
        if eject {
            let (cell_line, b',') = token(data)? else { return None; };
            if !cell_line.split_ascii_whitespace().eq(["item", "1", "Base.Battery"]) { return None; }
            out.push_line(defs, cell_line, 1, false, [cell])?;
            out.outputs.push(Product::Fixed(cell));
            out.output_lines = 1;
        }
        (token(data)? == ("", b'}') && token(data)? == ("", b'}')).then_some(out)
    }
    fn parse(
        data: &mut &str, defs: &Definitions, by_tag: &TagIndex<'_>,
        name: &str, component: bool,
    ) -> Option<Self> {
        if !component && name == "PlaceCakeInBakingPan" { return Self::place_cake(data, defs); }
        if !component && name == "SewSack" { return Self::sew_sack(data, defs, by_tag); }
        if !component && name == "KnitDoily" { return Self::knit_doily(data, defs, by_tag); }
        if !component && let Some(milk) = PowderMilk::from_name(name) { return Self::powder_milk(data, defs, milk); }
        if !component && let Some(style) = BottleOpening::from_name(name) { return Self::open_bottle(data, defs, style); }
        if !component && let Some(case) = DrinkCase::from_name(name) { return Self::case_recipe(data, defs, case); }
        if !component && let Some(spec) = FoodPack::spec(name) {
            return Self::open_food_pack(data, defs, spec);
        }
        if !component && name == "ThreshGrain" { return Self::thresh_grain(data, defs); }
        if !component && matches!(name, "CollectSunflowerSeeds" | "CollectPoppySeeds") {
            return Self::collect_seeds(data, defs, name == "CollectPoppySeeds");
        }
        if !component && matches!(name, "OpenPacketOfSeeds" | "PutSeedsInPacket") {
            return Self::seed_packets(data, defs, name == "PutSeedsInPacket");
        }
        if !component && name == "OpenJarOfFood" { return Self::open_jar(data, defs); }
        if !component && matches!(name, "EmptySack" | "EmptySackClay") {
            return Self::empty_sack(data, defs, name == "EmptySackClay");
        }
        if !component && name == "EmptyTray" { return Self::empty_tray(data, defs); }
        if !component && matches!(name, "Get6Biscuits" | "Get6Cookies" | "Get6Muffins") {
            return Self::baked_servings(data, defs, name);
        }
        if !component && name == "MakeHotDog" { return Self::hot_dog(data, defs); }
        if !component && let Some(mix) = MeasuredRecipe::from_name(name) {
            return if mix == MeasuredRecipe::Scoop { Self::scoop(data, defs) } else { Self::breakfast(data, defs, mix) };
        }
        if !component && name == "MakeBowlOfBeans" { return Self::bean_bowl(data, defs); }
        if !component && matches!(name, "InsertBattery" | "RemoveBattery") {
            return Self::portable_battery(data, defs, name == "RemoveBattery");
        }
        let mut out = Self {
            time: 50,
            ..Self::default()
        };
        let mut fields = BTreeSet::new();
        let mut tags = BTreeSet::new();
        let water_can = !component && defs.stock_loot && name == "OpenWaterRationCan";
        let mystery_can = !component && defs.stock_loot && name == "OpenUnlabeledCan";
        let mut mystery_callback = false;
        let mut empty_block = false;
        let mut opening = (!component && (water_can || mystery_can || matches!(name, "OpenCannedFood" | "OpenCannedFood2")))
            .then(cans::Opening::default);
        let unstack = !component && defs.stock_loot && name == "unstack_items";
        out.unstack = unstack;
        let package = match (component, name) {
            (false, "UnpackBox6") => 6,
            _ if unstack => 12,
            (false, "UnpackBox12") => 12,
            _ => 0,
        };
        let mut queued_output = None;
        if !component && defs.stock_loot {
            out.carton = match name {
                "PackCannedFood" => Some(true),
                "OpenBoxOfCannedFood" => Some(false),
                _ => None,
            };
            out.fixed_pack = match name {
                "OpenBoxOfJars" => Some(FixedPack::Jars),
                "UnpackBoxOfAdhesiveBandages" => Some(FixedPack::Dressings),
                "UnbundleMoney" => Some(FixedPack::Money),
                _ => None,
            };
        }
        loop {
            match token(data)? {
                ("", b'}') => break,
                ("inputs", b'{') if opening.is_some() => {
                    opening.as_mut()?.inputs(&mut out, data, defs, name)?;
                }
                ("outputs", b'{') if water_can || mystery_can => {
                    if empty_block || token(data)? != ("", b'}') { return None; }
                    empty_block = true;
                }
                ("outputs", b'{') if opening.is_some() => {
                    opening.as_mut()?.outputs(data, defs)?;
                }
                (header, b'{') if header.starts_with("itemMapper ") => {
                    if let Some(opening) = &mut opening {
                        opening.mapper(header, data, defs)?;
                    } else if !component {
                        let key = header.strip_prefix("itemMapper ")?.trim();
                        let carton = out.carton;
                        out.mapper_mut(key)?.load_mapper(data, defs, package, carton, unstack)?;
                    } else {
                        return None;
                    }
                }
                ("inputs", b'{') if out.inputs.is_empty() && out.outputs.is_empty() => {
                    out.read_io(data, defs, by_tag, true)?;
                }
                ("outputs", b'{') if !out.inputs.is_empty() && queued_output.is_none() => {
                    // The stock grammar permits itemMapper blocks after outputs.
                    // Remember the complete block and resolve it once all maps exist.
                    queued_output = Some(*data);
                    loop {
                        match token(data)? {
                            ("", b'}') => break,
                            (line, b',') if !line.is_empty() => (),
                            _ => return None,
                        }
                    }
                }
                (line, b',') => {
                    let (key, value) = line.split_once('=')?;
                    let (key, value) = (key.trim(), value.trim());
                    if crate::server::strings::nonblank(Some(value)).is_none()
                        || value.contains('=')
                        || !fields.insert(key.to_ascii_lowercase())
                    {
                        return None;
                    }
                    match key {
                        "OnCreate" if mystery_can && value == "RecipeCodeOnCreate.openMysteryCan" => {
                            mystery_callback = true;
                        }
                        "OnCreate" if water_can && value == "RecipeCodeOnCreate.openWaterCan" => {
                            out.water_ration = true;
                        }
                        "OnCreate"
                            if opening.is_some() && value == "RecipeCodeOnCreate.openAndEat" =>
                        {
                            out.open_and_eat = true;
                        }
                        "OnCreate" if !component && name == "PutJarsInBox" && defs.stock_loot
                            && value == "RecipeCodeOnCreate.placeItemTypeInBox" => out.pack_jars = true,
                        "OnCreate" if out.fixed_pack == Some(FixedPack::Jars)
                            && value == "RecipeCodeOnCreate.unpackItemTypeFromBox" => (),
                        "OnCreate" if package > 0 && !unstack && value == "RecipeCodeOnCreate.unpackBox" => {
                            out.unpack_box = true;
                        }
                        "OnCreate" if !component && opening.is_none() => {
                            out.table_action = Some(match value {
                                "RecipeCodeOnCreate.drawRandomCard" => TableAction::Draw,
                                "RecipeCodeOnCreate.rollDice" => TableAction::Roll,
                                _ => return None,
                            });
                        }
                        "timedAction" if !component && identifier(value) && !matches!(value, "Knitting" | "SewingCloth") => {
                            out.action = Some(bound_action(value)?);
                        }
                        "time" => out.time = number(value, 60_000)?,
                        "SkillRequired" => out.required = skills(value, 10)?,
                        "xpAward" => out.xp = skills(value, 10_000)?,
                        "needToBeLearn" => out.learned = boolean(value)?,
                        k if k.eq_ignore_ascii_case("AutoLearnAny") => out.any = skills(value, 10)?,
                        k if k.eq_ignore_ascii_case("AutoLearnAll") => out.all = skills(value, 10)?,
                        k if k.eq_ignore_ascii_case("ResearchSkillLevel") => {
                            out.research_level = Some(value.parse().ok()?);
                        }
                        k if k.eq_ignore_ascii_case("ResearchAny") => {
                            out.research_any = research(value)?
                        }
                        k if k.eq_ignore_ascii_case("ResearchAll") => {
                            out.research_all = research(value)?
                        }
                        k if k.eq_ignore_ascii_case("MetaRecipe")
                            && value.len() <= 128
                            && !value.chars().any(char::is_control) =>
                        {
                            out.meta = Some(value.to_owned());
                        }
                        k if k.eq_ignore_ascii_case("Tags") => {
                            for tag in value.split(';').map(str::trim) {
                                if !tags.insert(tag) {
                                    return None;
                                }
                                out.tags.push(tag.to_owned());
                                match tag {
                                    "CanBeDoneInDark" => out.dark = true,
                                    "CanBeDoneWhileWalking" => out.walking = true,
                                    "Cooking" if out.carton == Some(false) || water_can || mystery_can => (),
                                    "InHandCraft"
                                    | "CanBeDoneFromFloor"
                                    | "Packing"
                                    | "RightClickOnly"
                                    | "CannotBeResearched"
                                    | "CanAlwaysBeResearched" => (),
                                    _ => return None,
                                }
                            }
                        }
                        "AllowBatchCraft" => out.batch = Some(boolean(value)?),
                        "CanWalk" => out.can_walk = boolean(value)?,
                        k if k.eq_ignore_ascii_case("icon") && identifier(value) => {
                            let stem = value.strip_prefix("Item_").unwrap_or(value);
                            out.icon = Some(format!("Item_{stem}"));
                        }
                        k if k.eq_ignore_ascii_case("Animation") && identifier(value) => {
                            out.animation = Some(value.to_owned());
                        }
                        "recipeGroup" if value == "OpenBox" => out.group = Some("OpenBox"),
                        "category" if identifier(value) => out.category = Some(value.to_owned()),
                        "Tooltip" if identifier(value) => out.tooltip = Some(value.to_owned()),
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
        if let Some(mut block) = queued_output {
            out.read_io(&mut block, defs, by_tag, false)?;
        }
        if out.pack_jars {
            let lid = registry(defs, "Base.JarLid")?;
            let carton = registry(defs, "Base.BoxOfJars")?;
            if out.sizes != [6, 6] || out.inputs.len() != 12 || out.inputs.iter().any(|s| s.keep)
                || !matches!(out.outputs.as_slice(), [Product::Fixed(id)] if *id == carton)
                || out.inputs[6..].iter().any(|s| s.choices.as_ref() != [lid] || s.damaged != Some(false))
                || out.inputs[..6].iter().any(|s| s.choices.iter().any(|id|
                    defs.loot_definition(*id).is_none_or(|d| d.fluid.is_none())))
                || out.action.map(|t| t.name) != Some("PackingBox") || out.time != 15
                || out.favorite_source != Some(0) || out.condition_source.is_some() || out.hand_source.is_some()
            { return None; }
        }
        if let Some(pack) = out.fixed_pack {
            pack.check(defs, &out, fields.contains("oncreate"))?;
        }
        if let Some(pack) = out.carton {
            let map = out.mappings.get("canSorts")?;
            let first = out.inputs.first()?;
            let (count, made, action) = if pack { (6, 1, "PackingBox") } else { (1, 6, "UnPackBox") };
            if out.inputs.len() != count || out.sizes != [count as u8] || out.output_lines != 1
                || out.outputs.len() != made || first.choices.len() != 23
                || map.entries.len() != 23 || map.positions != [0] || out.mappings.len() != 1
                || out.action.map(|a| a.name) != Some(action) || out.time != 100
                || out.hand_source.is_some() || out.condition_source.is_some()
                || out.favorite_source != Some(0) || out.table_action.is_some() || first.keep
                || out.inputs.iter().skip(1).any(|slot| !slot.same_kind)
                || first.choices.iter().any(|id| map.resolve_output(&[*id]).is_none())
            { return None; }
        }
        if package != 0 {
            let [input] = out.inputs.as_slice() else { return None; };
            let mapping = out.mappings.get("itemType")?;
            let (pairs, action, time) = if unstack { (12, "Making", 100) }
                else { (if package == 6 { 3 } else { 7 }, "UnPackBox", 5) };
            if out.unpack_box == unstack || input.keep || input.choices.len() != pairs || mapping.entries.len() != pairs
                || mapping.positions != [0] || out.mappings.len() != 1 || out.output_lines != 1
                || out.outputs.len() != package || out.favorite_source != Some(0)
                || out.hand_source.is_some() || out.condition_source.is_some() || !tags.contains("Packing")
                || out.action.map(|t| t.name) != Some(action) || out.time != time
                || out.outputs.iter().any(|item| !matches!(item, Product::Mapped(key) if key == "itemType"))
                || input.choices.iter().any(|id| mapping.resolve_output(&[*id]).is_none())
            { return None; }
        }
        if out.mappings.values().any(|m| !m.used || component) {
            return None;
        }
        if component {
            return (!out.inputs.is_empty() && !tags.contains("InHandCraft")).then_some(out);
        }
        if let Some(opening) = opening {
            if water_can && (!empty_block || !out.water_ration) { return None; }
            if mystery_can && (!empty_block || !mystery_callback) { return None; }
            opening.finish(&mut out, defs, name)?;
            out.output_lines = usize::from(!(water_can || mystery_can));
            return tags.contains("InHandCraft").then_some(out);
        }
        if let Some(action) = out.table_action {
            if out.condition_source.is_some() || out.favorite_source.is_some() || out.hand_source.is_some() {
                return None;
            }
            // No inventory product or item cost. Validate every
            // signed choice, including all members of a tag.
            let [slot] = out.inputs.as_slice() else { return None };
            if !slot.keep || !out.outputs.is_empty() || !tags.contains("InHandCraft") {
                return None;
            }
            for &id in slot.choices.iter() {
                action.announcement(defs.loot_definition(id)?)?;
            }
            return Some(out);
        }
        (out.inputs.iter().any(|slot| !slot.keep)
            && out.output_lines > 0
            && tags.contains("InHandCraft"))
        .then_some(out)
    }

    fn read_io(
        &mut self, data: &mut &str, defs: &Definitions, by_tag: &TagIndex<'_>, input: bool,
    ) -> Option<()> {
        let mut bindings = BTreeSet::new();
        loop {
            let (line, end) = token(data)?;
            if (line, end) == ("", b'}') {
                return (if input {
                    !self.inputs.is_empty()
                } else {
                    self.output_lines > 0
                })
                .then_some(());
            }
            let mut words = line.split_ascii_whitespace();
            if end != b',' || words.next()? != "item" {
                return None;
            }
            let limit = if !input && self.fixed_pack == Some(FixedPack::Money) { 100 } else { LIMIT };
            let count = number(words.next()?, limit as u32)? as usize;
            let name = words.next()?;
            if input {
                if self.inputs.len() + count > LIMIT {
                    return None;
                }
                let mut keep = false;
                let mut mode = false;
                let mut flags = BTreeSet::new();
                let mut damaged = None;
                let mut shaped = None;
                let mut mapped = BTreeSet::new();
                let mut wear = 0;
                for arg in words {
                    match arg {
                        "mode:use" | "mode:destroy" if !mode => mode = true,
                        "mode:keep" if !mode => {
                            keep = true;
                            mode = true;
                        }
                        s if s.starts_with("flags[") && flags.is_empty() => {
                            for flag in s.strip_prefix("flags[")?.strip_suffix(']')?.split(';') {
                                if !flags.insert(flag) {
                                    return None;
                                }
                                match flag {
                                    "ItemCount" | "HandcraftOnly" | "NoBrokenItems"
                                    | "AllowFavorite" | "AllowDestroyedItem"
                            | "InheritEquipped" | "InheritFavorite" | "InheritCondition"
                                    | "IsExclusive" | "RecordInput" | "DontRecordInput" => (),
                                    "MayDegradeHeavy" if wear == 0 => wear = 1,
                                    "MayDegrade" if wear == 0 => wear = 2,
                                    "MayDegradeLight" if wear == 0 => wear = 3,
                                    "MayDegradeVeryLight" if wear == 0 => wear = 6,
                                    "Prop1" | "Prop2" | "ToolLeft" | "ToolRight"
                                        if bindings.insert(flag) => (),
                                    "IsDamaged" | "IsUndamaged" if damaged.is_none() => {
                                        damaged = Some(flag == "IsDamaged");
                                    }
                                    _ => return None,
                                }
                            }
                        }
                        s if s.starts_with("mappers[") && mapped.is_empty()
                            && (count == 1 || count == 6 && self.carton == Some(true)) => {
                            for key in s.strip_prefix("mappers[")?.strip_suffix(']')?.split(';') {
                                if !mapped.insert(key) {
                                    return None;
                                }
                            }
                        }
                        s if shaped.is_none() => shaped = Some(shape(s)?),
                        _ => return None,
                    }
                }
                let choices = if self.pack_jars && self.inputs.is_empty() {
                    if name != "tags[base:jar]" || count != 6 || !flags.contains("ItemCount") { return None; }
                    let mut jars = Vec::new();
                    for kind in ["Base.EmptyJar", "Base.JarCrafted"] {
                        let Some((id, d)) = defs.loot_item(kind) else { continue; };
                        if d.hidden || !d.tags.iter().any(|t| t == "base:jar")
                            || defs.fluid_data(id, 1, d.maximum, 0, false, None).is_none() { continue; }
                        jars.push(id);
                    }
                    if jars.is_empty() { return None; }
                    jars
                } else if self.carton == Some(true) {
                    if keep || count != 6 || !flags.contains("IsExclusive") { return None; }
                    let mut choices = Vec::new();
                    for food in name.strip_prefix('[')?.strip_suffix(']')?.split(';') {
                        let id = carton_food(defs, food)?;
                        if choices.len() >= 23 || choices.contains(&id) { return None; }
                        choices.push(id);
                    }
                    choices
                } else {
                    by_tag.choices(defs, name, keep)?
                };
                if keep && count>1 && !flags.contains("ItemCount") && choices.iter().any(|id|
                    defs.loot_definition(*id).is_some_and(|d|d.drain.is_some())) {
                    // A multi-use requirement can bind fewer physical
                    // items. This path admits only exact item counts.
                    return None;
                }
                if !mapped.is_empty() {
                    // Replay can derive one unambiguous script item per
                    // consumed line. Retained tools are separate receipts.
                    if keep {
                        return None;
                    }
                    let slot = self.inputs.iter().filter(|s| !s.keep).count();
                    for key in mapped {
                        self.mapper_mut(key)?.positions.push(slot);
                    }
                }
                if keep
                    && choices.iter().any(|&id| {
                        defs.loot_definition(id)
                            .is_none_or(|d| d.tags.iter().any(|tag| tag == "base:breakonsmithing"))
                    })
                {
                    return None;
                }
                if wear != 0 && (!keep || choices.iter().any(|id| {
                    defs.loot_definition(*id).and_then(|d| d.tool_wear_chance(wear, 0)).is_none()
                })) { return None; }
                let slot = Slot {
                    choices: choices.into(),
                    keep,
                    wear,
                    damaged,
                    allow_favorite: keep || flags.contains("AllowFavorite"),
                    allow_destroyed: flags.contains("AllowDestroyedItem"),
                    same_kind: false,
                };
                self.push_line(defs, line, count, true, slot.choices.iter().copied())?;
                // Select the first applied member of each flagged input.
                if flags.contains("InheritEquipped") {
                    self.hand_source.get_or_insert(self.inputs.len());
                }
                if flags.contains("InheritFavorite") {
                    self.favorite_source.get_or_insert(self.inputs.len());
                }
                if flags.contains("InheritCondition") {
                    if keep {return None;}
                    self.condition_source.get_or_insert(self.inputs.iter().filter(|s|!s.keep).count());
                }
                self.inputs.extend((0..count).map(|index| Slot {
                    same_kind: index > 0 && flags.contains("IsExclusive"),
                    ..slot.clone()
                }));
                self.sizes.push(count as u8);
            } else {
                let (mut shaped, mut flags) = (false, BTreeSet::new());
                for word in words {
                    if word.starts_with("flags[") && flags.is_empty() {
                        for flag in word.strip_prefix("flags[")?.strip_suffix(']')?.split(';') {
                            if !matches!(flag,"HandcraftOnly"|"DontInheritCondition")
                                || !flags.insert(flag) {return None;}
                        }
                    } else if !shaped {
                        shape(word)?;
                        shaped = true;
                    } else {
                        return None;
                    }
                }
                if self.outputs.len() + count > limit {
                    return None;
                }
                if flags.contains("DontInheritCondition") {
                    self.keep_output_condition.extend(self.outputs.len()..self.outputs.len()+count);
                }
                if let Some(key) = name.strip_prefix("mapper:") {
                    let mapping = self.mappings.get_mut(key)?;
                    let choices = mapping.default.into_iter()
                        .chain(mapping.entries.iter().map(|entry| entry.0))
                        .collect::<Vec<_>>();
                    if choices.is_empty() || mapping.used
                        || mapping.entries.iter().any(|(_, pattern)| {
                            pattern.len() > mapping.positions.len()
                        })
                    {
                        return None;
                    }
                    mapping.used = true;
                    self.push_line(defs, line, count, false, choices)?;
                    self.outputs.extend(std::iter::repeat_n(Product::Mapped(key.to_owned()), count));
                } else {
                    let result = match self.fixed_pack {
                        Some(pack) => pack.output(defs, name)?,
                        None => registry(defs, name)?,
                    };
                    self.push_line(defs, line, count, false, [result])?;
                    self.outputs.extend(std::iter::repeat_n(Product::Fixed(result), count));
                }
                self.output_lines += 1;
            }
        }
    }
}

// A retained drainable is not an ordinary ingredient. Its
// signed declaration and full state must remain reproducible
// and the grammar must not request any destructive operation.
fn input_registry(defs:&Definitions,name:&str,keep:bool)->Option<u16> {
    if let Some(id)=registry(defs,name) {return Some(id);}
    if !keep || !defs.stock_loot {return None;}
    let key=name.strip_prefix("Base.")?;
    let (id,d)=defs.loot_item(name)?;
    if d.name!=key || !identifier(key) || !d.simple || d.hidden || d.family!="drainable"
        || d.drain.is_none() || d.fluid.is_some() || d.mechanics.is_some()
        || matches!(id,474|1097|1150|3179|3995|4398|4772)
        || matches!(d.category.as_str(),"Ammo"|"Weapon")
        || d.tags.iter().any(|s|matches!(s.as_str(),"base:ammocase"|"base:firearmloot"|"base:generator"))
    {return None;}
    let (_,data)=defs.create_item(id,1,None)?;
    let state=defs.describe(&data)?;
    (state.uses>0 && state.definition.drain.is_some() && !state.activated).then_some(id)
}

fn registry(defs: &Definitions, name: &str) -> Option<u16> {
    let key = name.strip_prefix("Base.")?;
    if !identifier(key) {
        return None;
    }
    let (id, d) = defs.loot_item(name)?;
    if !d.simple
        || !d.craft_plain
        || d.family != "normal"
        || d.hidden
        || d.name != key
        || matches!(id, 474 | 1097 | 1150 | 3179 | 3995 | 4398 | 4772)
        || matches!(d.category.as_str(), "Ammo" | "Weapon")
        || d.tags.iter().any(|s| {
            matches!(
                s.as_str(),
                "base:ammocase" | "base:firearmloot" | "base:generator" | "base:vermin"
            )
        })
    {
        return None;
    }
    Some(id)
}
