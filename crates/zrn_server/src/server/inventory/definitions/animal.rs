//! The carried Animal script's nominal mass is not the weight of a saved
//! animal. Only an authenticated breed and a complete single v251 record
//! can be admitted. Keep the exact original subclass bytes during travel.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
const PIN: &str = "02bacb6e6512ce6fbeab075d055d0dc0385323bbe5561e6eb589de5cc4c73064";
const DATA: [(&str, &str); 3] = [
    (
        "MouseDefinitions.lua",
        "e5d6dc30eee0acc0ef6c9531e82dbbfe5046815f7795ebad6a2e388464ba53ab",
    ),
    (
        "RatDefinitions.lua",
        "e309b30fb55a5ce4d54b0143d825a61cc96d33e5b03318070e0aefc5519cbb98",
    ),
    (
        "RabbitDefinitions.lua",
        "9d30026d5b7b540463577e6f8bbb2fa546f3e02f8fc960edbd14bb089013ef93",
    ),
];
// Only declarative fields used by a carried animal. Resolve aliases in
// the same order as the pinned assignments. No source is run in the VM.
#[derive(Clone)]
enum TraitValue {
    Number(f32),
    Label(String),
    Labels(Vec<String>),
    Flag(bool),
}
type AnimalProfiles = BTreeMap<String, BTreeMap<String, TraitValue>>;
fn collect_profile(profiles: &mut AnimalProfiles, source: &str) -> Option<()> {
    fn member(field: &str) -> Option<(&str, &str)> {
        let (name, key) = if let Some(value) = field.strip_prefix("AnimalDefinitions.animals[\"") {
            value.split_once("\"].")?
        } else {
            field.strip_prefix("AnimalDefinitions.stages[\"")?
                .split_once("\"].stages[\"")?.1.split_once("\"].")?
        };
        match key {
            "ageToGrow" | "nextStage" | "nextStageMale" | "minAge" | "maxAgeGeriatric"
            | "minSize" | "maxSize" | "minWeight" | "maxWeight" | "group" | "trailerBaseSize"
            | "hungerMultiplier" | "thirstMultiplier" | "healthLossMultiplier" | "eatTypeTrough"
            | "minMilk" | "maxMilk" | "canBePet" | "canBePicked" | "canClimbStairs"
            | "mate" | "minAgeForBaby" | "babyType" | "corpseSize" | "corpseLength"
            | "collisionSize"
            | "timeBeforeNextPregnancy" | "pregnantPeriod" | "feedByHandAnim"
            | "dung" | "hungerBoost" | "thirstBoost" | "stressAboveGround"
            | "minEnclosureSize" | "eatFromMother" | "dungChancePerDay"
            | "babyNbr" | "bodyModel" | "bodyModelSkel" | "textureSkeleton"
            | "bodyModelFleece" | "bodyModelHeadless" | "bodyModelSkelNoHead"
            | "textureSkeletonBloody" | "textureSkinned" | "textureRotten"
            | "shadoww" | "shadowbm" | "shadowfm"
            | "minBlood" | "maxBlood" | "female" | "male" | "wild" | "animset"
            | "udder" | "hutches" | "eatingTypeNbr" | "needMom" | "happyAnim"
            | "thirstHungerTrigger" | "turnDelta" | "distToEat" | "wanderMul"
            | "canBeAttached" | "canThump" | "eatGrass"
            | "milkAnimPreset" | "alwaysFleeHumans" | "fleeZombies" | "canBeAlerted"
            | "spottingDist" | "addTrackingXp" | "attackIfStressed" | "attackDist" | "attackTimer"
            | "idleTypeNbr" | "idleEmoteChance" | "periodicRun" | "sitRandomly"
            | "sittingTypeNbr" | "idleSoundRadius" | "idleSoundVolume"
            | "enterHutchTime" | "exitHutchTime" | "wildFleeTimeUntilDeadTimer" | "canBeFeedByHand"
            | "canBeMilked" | "fertilizedTimeMax" | "canClimbFences" => Some((name, key)),
            _ => None,
        }
    }
    let mut groups: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (index, line) in source.lines().enumerate() {
        let line = line.split("--").next()?.trim().trim_end_matches(';');
        let Some((field, value)) = line.split_once('=') else { continue };
        if let Some((group, _)) = field.trim().strip_prefix("AnimalDefinitions.genome[\"")
            .and_then(|s| s.split_once("\"].genes[\""))
        {
            let name = value.trim().strip_prefix('"')?.strip_suffix('"')?.trim().to_owned();
            let names = groups.entry(group).or_default();
            if !names.contains(&name) { names.push(name); }
        }
        let Some((name, key)) = member(field.trim()) else { continue };
        let value = value.trim();
        let parsed = if let Some((from, key)) = member(value) {
            profiles.get(from)?.get(key)?.clone()
        } else if let Some(label) = value.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            TraitValue::Label(label.to_owned())
        } else if let Ok(on) = value.parse::<bool>() {
            TraitValue::Flag(on)
        } else {
            let number = value.split('*').try_fold(1.0f32, |a, v| Some(a * v.trim().parse::<f32>().ok()?))?;
            if !number.is_finite() { return None; }
            TraitValue::Number(number)
        };
        let row = profiles.entry(name.to_owned()).or_default();
        if key == "ageToGrow" {
            row.insert("stageOrder".to_owned(), TraitValue::Number(index as f32));
        }
        row.insert(key.to_owned(), parsed);
    }
    for row in profiles.values_mut() {
        if let Some(TraitValue::Label(group)) = row.get("group")
            && let Some(labels) = groups.get(group.as_str())
        {
            row.insert("genes".to_owned(), TraitValue::Labels(labels.clone()));
        }
    }
    Some(())
}
impl Definitions {
    pub(in crate::server) fn script_animals(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let out = lua.create_table()?;
        if let Some(catalog) = &self.animals {
            for (name, fields) in &catalog.profiles {
                let row = lua.create_table_with_capacity(0, fields.len())?;
                if let Some((base, _)) = catalog.types.get(name) {
                    row.raw_set("baseEncumbrance", *base)?;
                }
                for (key, value) in fields {
                    match value {
                        TraitValue::Label(s) => row.raw_set(key.as_str(), s.as_str())?,
                        TraitValue::Labels(values) => row.raw_set(key.as_str(), lua.create_sequence_from(values.iter().map(String::as_str))?)?,
                        TraitValue::Flag(b) => row.raw_set(key.as_str(), *b)?,
                        TraitValue::Number(v) => row.raw_set(key.as_str(), *v)?,
                    }
                }
                out.raw_set(name.as_str(), row)?;
            }
        }
        Ok(out)
    }
}
struct BreedFields {
    group: String,
    name: String,
    labels: BTreeMap<String, String>,
    adjustments: BTreeMap<String, [f32; 2]>,
    sounds: BTreeMap<String, BreedSound>,
}
type BreedSound = BTreeMap<String, TraitValue>;
// Resolve only the flat, local sound declarations in the signed files.
// A breed receives a declaration only through a matching assignment.
fn collect_breed_sounds(rows: &mut [BreedFields], source: &str) -> Option<()> {
    let mut sets = BTreeMap::<&str, BTreeMap<String, BreedSound>>::new();
    let mut current = None;
    for line in source.lines() {
        let line = line.split("--").next()?.trim().trim_end_matches(';');
        if line == "}" {
            current = None;
            continue;
        }
        let Some((left, right)) = line.split_once('=') else { continue };
        let (left, right) = (left.trim(), right.trim());
        if let Some(key) = left.strip_prefix("local ")
            && key.ends_with("_sounds") && right == "{"
        {
            sets.insert(key, BTreeMap::new());
            current = Some(key);
        } else if let Some(key) = current {
            let fields = right.trim_end_matches(',').strip_prefix('{')?.strip_suffix('}')?;
            let mut sound = BreedSound::new();
            for field in fields.split(',').filter(|field| !field.trim().is_empty()) {
                let (attr, value) = field.split_once('=')?;
                let (attr, value) = (attr.trim(), value.trim());
                let token = match attr {
                    "name" | "slot" => TraitValue::Label(value.strip_prefix('"')?.strip_suffix('"')?.to_owned()),
                    "intervalMin" | "intervalMax" | "priority" => TraitValue::Number(value.parse::<i32>().ok()? as f32),
                    _ => continue,
                };
                sound.insert(attr.to_owned(), token);
            }
            if sound.contains_key("name") {
                sets.get_mut(key)?.insert(left.to_owned(), sound);
            }
        } else if let Some((_, breed)) = left.strip_prefix("AnimalDefinitions.animals[\"")
            .and_then(|s| s.split_once("\"].breeds[\""))
            && let Some(name) = breed.strip_suffix("\"].sounds")
            && let Some(row) = rows.iter_mut().find(|row| row.name == name)
            && let Some(set) = sets.get(right)
        {
            row.sounds.clone_from(set);
        }
    }
    Some(())
}
// The breed key is its identity. In the enrolled rabbit definitions one
// label is reused for two different keys, but both are valid saved breeds.
fn collect_breeds(rows: &mut Vec<BreedFields>, source: &str) -> Option<BTreeSet<String>> {
    let first = rows.len();
    let mut names = BTreeSet::new();
    for line in source.lines() {
        let Some((field, value)) = line.split("--").next()?.trim().trim_end_matches(';').split_once('=') else {
            continue;
        };
        let Some((group, rest)) = field.trim().strip_prefix("AnimalDefinitions.breeds[\"")
            .and_then(|s| s.split_once("\"].breeds[\"")) else { continue };
        let Some((key, attr)) = rest.split_once("\"].") else { continue };
        if names.insert(key.to_owned()) {
            rows.push(BreedFields {
                group: group.to_owned(),
                name: key.to_owned(),
                labels: BTreeMap::new(),
                adjustments: BTreeMap::new(),
                sounds: BTreeMap::new(),
            });
        }
        let row = rows.iter_mut().find(|v| v.group == group && v.name == key)?;
        let value = value.trim();
        if matches!(attr, "texture" | "textureMale" | "textureBaby" | "rottenTexture"
            | "milkType" | "woolType" | "featherItem" | "headItem" | "leather")
            || attr.starts_with("invIcon")
        {
            let value = value.strip_prefix('"')?.strip_suffix('"')?;
            row.labels.insert(attr.to_owned(), value.to_owned());
        } else if let Some((name, attr)) = attr.strip_prefix("forcedGenes[\"")
            .and_then(|s| s.split_once("\"]."))
        {
            let slot = match attr {
                "minValue" => 0,
                "maxValue" => 1,
                _ => continue,
            };
            let amount = value.parse::<f32>().ok()?;
            if !amount.is_finite() { return None; }
            row.adjustments.entry(name.to_ascii_lowercase()).or_default()[slot] = amount;
        }
    }
    collect_breed_sounds(&mut rows[first..], source)?;
    Some(names)
}
impl Definitions {
    pub(in crate::server) fn script_breeds(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let result = lua.create_table()?;
        let Some(catalog) = &self.animals else { return Ok(result); };
        for row in &catalog.breeds {
            let entry = lua.create_table()?;
            entry.raw_set("group", row.group.as_str())?;
            entry.raw_set("name", row.name.as_str())?;
            for (key, value) in &row.labels {
                entry.raw_set(key.as_str(), value.as_str())?;
            }
            let adjustments = lua.create_table()?;
            for (key, [low, high]) in &row.adjustments {
                let field = lua.create_table()?;
                field.raw_set("minValue", *low)?;
                field.raw_set("maxValue", *high)?;
                adjustments.raw_set(key.as_str(), field)?;
            }
            entry.raw_set("adjustments", adjustments)?;
            let sounds = lua.create_table()?;
            for (id, attributes) in &row.sounds {
                let fields = lua.create_table()?;
                for (key, value) in attributes {
                    match value {
                        TraitValue::Label(s) => fields.raw_set(key.as_str(), s.as_str())?,
                        TraitValue::Number(n) => fields.raw_set(key.as_str(), *n as i32)?,
                        _ => continue,
                    }
                }
                sounds.raw_set(id.as_str(), fields)?;
            }
            entry.raw_set("sounds", sounds)?;
            result.raw_push(entry)?;
        }
        Ok(result)
    }
}
pub(super) struct Catalog {
    types: BTreeMap<String, (f32, BTreeSet<String>)>,
    profiles: AnimalProfiles,
    breeds: Vec<BreedFields>,
    hash: [u8; 32],
}
fn pinned(path: &std::path::Path, pin: &str, h: &mut Context) -> io::Result<String> {
    let mut data = String::new();
    std::fs::File::open(path)?
        .take(1 << 20)
        .read_to_string(&mut data)?;
    let digest = ring::digest::digest(&SHA256, data.as_bytes());
    if !digest
        .as_ref()
        .iter()
        .enumerate()
        .all(|(i, b)| u8::from_str_radix(&pin[2 * i..2 * i + 2], 16) == Ok(*b))
    {
        return Err(io::Error::other(
            "stock-items: unexpected animal definition",
        ));
    }
    h.update(digest.as_ref());
    Ok(data)
}
fn key(s: &str) -> Option<&str> {
    s.strip_prefix("AnimalDefinitions.animals[\"")?
        .strip_suffix("\"].baseEncumbrance")
}
impl Catalog {
    pub(super) fn load(dir: &std::path::Path, files: &mut Vec<String>) -> io::Result<Option<Self>> {
        let item = dir.join("animal.txt");
        let mut hash = Context::new(&SHA256);
        let mut types = BTreeMap::new();
        let mut profiles = AnimalProfiles::new();
        let mut breed_fields = Vec::new();
        if !item.try_exists()? {
            for (filename, _) in DATA {
                if dir.join(filename).try_exists()? {
                    return Err(invalid());
                }
            }
            return Ok(None);
        }
        files.push(pinned(&item, PIN, &mut hash)?);
        for (filename, pin) in DATA {
            let path = dir.join(filename);
            if !path.try_exists()? {
                continue;
            }
            // Extract only known scalar assignments. Never evaluate Lua.
            let source = pinned(&path, pin, &mut hash)?;
            collect_profile(&mut profiles, &source).ok_or_else(invalid)?;
            let breeds = collect_breeds(&mut breed_fields, &source).ok_or_else(invalid)?;
            let mut mass = BTreeMap::<String, f32>::new();
            for line in source.lines() {
                let line = line.split("--").next().unwrap_or("").trim();
                let Some((field, value)) = line.trim_end_matches(';').split_once(" = ") else {
                    continue;
                };
                if let Some(kind) = key(field) {
                    let weight = if let Some(other) = key(value) {
                        *mass.get(other).ok_or_else(invalid)?
                    } else {
                        value.parse::<f32>().map_err(|_| invalid())?
                    };
                    if !(0.01..=500.).contains(&weight)
                        || mass.insert(kind.to_owned(), weight).is_some()
                    {
                        return Err(invalid());
                    }
                }
            }
            if breeds.is_empty() || mass.is_empty() {
                return Err(invalid());
            }
            for (kind, weight) in mass {
                if types.insert(kind, (weight, breeds.clone())).is_some() {
                    return Err(invalid());
                }
            }
        }
        if types.is_empty() {
            return Err(invalid());
        }
        Ok(Some(Self {
            types,
            profiles,
            breeds: breed_fields,
            hash: hash.finish().as_ref().try_into().unwrap(),
        }))
    }
    pub(super) fn bind(&self, h: &mut Context) {
        h.update(b"stock-animals-v1");
        h.update(&self.hash)
    }
}
struct Allele {
    name: String,
    value: f32,
    ratio: f32,
    dominant: bool,
    disorder: String,
}
impl Allele {
    fn read_allele(b: &mut &[u8]) -> Option<Self> {
        Some(Self {
            name: text(b)?,
            value: finite(b)?,
            ratio: finite(b)?,
            dominant: flag(b)?,
            disorder: text(b)?,
        })
    }
    fn allele_row(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let row = lua.create_table_with_capacity(0, 6)?;
        row.raw_set("name", self.name.as_str())?;
        row.raw_set("currentValue", self.value)?;
        row.raw_set("trueRatioValue", self.ratio)?;
        row.raw_set("dominant", self.dominant)?;
        row.raw_set("geneticDisorder", self.disorder.as_str())?;
        // Used isn't a saved bit. A freshly loaded pair falls back to
        // its second value unless a script explicitly selects the first.
        row.raw_set("used", false)?;
        Ok(row)
    }
}
struct Gene {
    id: i32,
    name: String,
    pair: [Allele; 2],
}
fn read_genome(b: &mut &[u8], count: u32) -> Option<Box<[Gene]>> {
    if count > 128 { return None; }
    let mut fields = Vec::with_capacity(count as usize);
    for _ in 0..count {
        fields.push(Gene {
            id: word(b)?,
            name: text(b)?,
            pair: [Allele::read_allele(b)?, Allele::read_allele(b)?],
        });
    }
    let mut seen = BTreeSet::new();
    if !fields.iter().all(|v| seen.insert(v.name.as_str())) { return None; }
    Some(fields.into_boxed_slice())
}
impl Details {
    pub(in crate::server) fn script_genome(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let entries = lua.create_table_with_capacity(self.genome.len(), 0)?;
        for field in &self.genome {
            let entry = lua.create_table_with_capacity(0, 4)?;
            entry.raw_set("id", field.id)?;
            entry.raw_set("name", field.name.as_str())?;
            entry.raw_set("allele1", field.pair[0].allele_row(lua)?)?;
            entry.raw_set("allele2", field.pair[1].allele_row(lua)?)?;
            entries.raw_push(entry)?;
        }
        Ok(entries)
    }
}
// Acquisition and travel keep the original subclass bytes. Detached
// frames also need the zone, maternal reference and migration data.
pub(in crate::server) struct Details {
    genome: Box<[Gene]>,
    zone_id: [i8; 16],
    attach_mother: i32,
    milk_removed: i32,
    virtual_id: f64,
    migration_group: String,
    pub base: f32,
    pub position: [f32; 3],
    pub direction: u32,
    pub stats: [f32; 24],
    pub hours: f64,
    pub last_pregnancy: i64,
    pub last_milk: i64,
    pub last_impregnate: i32,
    pub pregnant: bool,
    pub pregnancy_time: i32,
    pub can_milk: bool,
    pub milk: f32,
    pub max_milk: f32,
    pub preferred: i8,
    pub fertilized_time: i32,
    pub fertilized: bool,
    pub stress: f32,
    pub acceptance: Vec<(i16, f32)>,
    pub weight: f32,
    pub clutch: i32,
    pub pet_timer: f32,
}
pub(in crate::server) struct State {
    pub kind: String,
    pub breed: String,
    pub details: Box<Details>,
    pub name: Option<String>,
    pub female: bool,
    pub age: u32,
    pub size: f32,
    pub wild: bool,
    pub animal_id: i32,
    pub online: i16,
    pub item: i32,
    pub health: f32,
    pub mass: u32,
}
fn word(b: &mut &[u8]) -> Option<i32> {
    Some(stock::int(b)? as i32)
}
fn finite(b: &mut &[u8]) -> Option<f32> {
    let f = f32::from_bits(stock::int(b)?);
    f.is_finite().then_some(f)
}
fn real(b: &mut &[u8]) -> Option<f64> {
    let n = f64::from_be_bytes(take(b, 8)?.try_into().ok()?);
    n.is_finite().then_some(n)
}
fn flag(b: &mut &[u8]) -> Option<bool> {
    match byte(b)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
fn text(b: &mut &[u8]) -> Option<String> {
    let v = std::str::from_utf8(stock::text(b, 256)?).ok()?;
    (!v.chars().any(char::is_control)).then(|| v.to_owned())
}
impl State {
    pub(in crate::server) fn project_animal(
        self, lua: &mlua::Lua, api: &mlua::Table, row: &mlua::Table,
    ) -> mlua::Result<()> {
        let a = self;
        let animal = lua.create_table()?;
        let info = *a.details;
        let fields = info.script_genome(lua)?;
        animal.raw_set("zoneId", lua.create_sequence_from(info.zone_id)?)?;
        animal.raw_set("attachMother", info.attach_mother)?;
        animal.raw_set("milkRemoved", info.milk_removed)?;
        animal.raw_set("virtualId", info.virtual_id)?;
        animal.raw_set("migrationGroup", info.migration_group.as_str())?;
        let acceptance = lua.create_table()?;
        for (id, level) in info.acceptance {
            acceptance.raw_set(id, level)?;
        }
        animal.raw_set("acceptance", acceptance)?;
        animal.raw_set("base", info.base)?;
        animal.raw_set("position", lua.create_sequence_from(info.position)?)?;
        animal.raw_set("direction", info.direction)?;
        animal.raw_set("stats", lua.create_sequence_from(info.stats)?)?;
        animal.raw_set("hours", info.hours)?;
        animal.raw_set("lastPregnancy", info.last_pregnancy)?;
        animal.raw_set("lastMilk", info.last_milk)?;
        animal.raw_set("lastImpregnate", info.last_impregnate)?;
        animal.raw_set("pregnant", info.pregnant)?;
        animal.raw_set("pregnancy_time", info.pregnancy_time)?;
        animal.raw_set("can_milk", info.can_milk)?;
        animal.raw_set("milk", info.milk)?;
        animal.raw_set("max_milk", info.max_milk)?;
        animal.raw_set("preferred", info.preferred)?;
        animal.raw_set("fertilized_time", info.fertilized_time)?;
        animal.raw_set("fertilized", info.fertilized)?;
        animal.raw_set("stress", info.stress)?;
        animal.raw_set("weight", info.weight)?;
        animal.raw_set("clutch", info.clutch)?;
        animal.raw_set("pet_timer", info.pet_timer)?;
        animal.raw_set("kind", a.kind)?;
        animal.raw_set("breed", a.breed)?;
        animal.raw_set("name", a.name)?;
        animal.raw_set("female", a.female)?;
        animal.raw_set("age", a.age)?;
        animal.raw_set("size", a.size)?;
        animal.raw_set("wild", a.wild)?;
        animal.raw_set("id", a.animal_id)?;
        animal.raw_set("online", a.online)?;
        animal.raw_set("item", a.item)?;
        animal.raw_set("health", a.health)?;
        api.raw_get::<mlua::Function>("attachAnimal")?
            .call::<()>((row.clone(), animal.clone(), fields))?;
        row.raw_set("animal", animal)?;
        Ok(())
    }

    pub(super) fn decode(c: &Catalog, item: i32, b: &[u8]) -> Option<Self> {
        let (state, used) = Self::read_prefix(c, item, b)?;
        (used == b.len()).then_some(state)
    }

    fn read_prefix(c: &Catalog, item: i32, mut b: &[u8]) -> Option<(Self, usize)> {
        let available = b.len();
        // This is the non-serializing overload: no IsoObject class header.
        let zone_id = <[u8; 16]>::try_from(take(&mut b, 16)?).ok()?.map(|v| v as i8);
        let position = [finite(&mut b)?, finite(&mut b)?, finite(&mut b)?];
        let direction = stock::int(&mut b)?;
        if direction >= 8 {
            return None;
        }
        let mut stats = [0.; 24];
        for value in &mut stats {
            *value = finite(&mut b)?;
        }
        let kind = text(&mut b)?;
        let breed = text(&mut b)?;
        let (base, breeds) = c.types.get(&kind)?;
        if !breeds.contains(&breed) {
            return None;
        }
        let name = text(&mut b)?;
        if stock::int(&mut b)? != 0 || word(&mut b)? != item {
            return None;
        } // empty ModData and the item's own ID
        let female = flag(&mut b)?;
        let animal_id = word(&mut b)?;
        let fields = stock::int(&mut b)?;
        if animal_id < 0 {
            return None;
        }
        let genome = read_genome(&mut b, fields)?;
        if flag(&mut b)? {
            return None;
        } // tree tether
        let age = stock::int(&mut b)?;
        let hours = real(&mut b)?;
        if age > i32::MAX as u32 || hours < 0. {
            return None;
        }
        take(&mut b, 8)?;
        let size = finite(&mut b)?;
        let mass = (*base * size * 1000.).round();
        let attach_mother = word(&mut b)?;
        if !(1.0..=500_000.).contains(&mass) || attach_mother > 0 || flag(&mut b)? {
            return None;
        }
        let pregnant = flag(&mut b)?;
        let pregnancy_time = if pregnant { word(&mut b)? } else { 0 };
        let can_milk = flag(&mut b)?;
        let milk = finite(&mut b)?;
        let max_milk = finite(&mut b)?;
        let milk_removed = word(&mut b)?;
        let preferred = byte(&mut b)? as i8;
        // The admitted definitions have neither wool nor daily eggs.
        let fertilized_time = word(&mut b)?;
        let fertilized = flag(&mut b)?;
        let stress = finite(&mut b)?;
        let count = stock::int(&mut b)?;
        if count > 256 {
            return None;
        }
        let mut acceptance = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let id = i16::from_be_bytes(take(&mut b, 2)?.try_into().ok()?);
            acceptance.push((id, finite(&mut b)?));
        }
        let weight = finite(&mut b)?;
        let last_pregnancy = i64::from_be_bytes(take(&mut b, 8)?.try_into().ok()?);
        let last_milk = i64::from_be_bytes(take(&mut b, 8)?.try_into().ok()?);
        let last_impregnate = word(&mut b)?;
        let health = finite(&mut b)?;
        let virtual_id = real(&mut b)?;
        let migration_group = text(&mut b)?;
        let clutch = word(&mut b)?;
        if health <= 0. || flag(&mut b)? {
            return None;
        } // no hook attachment
        let pet_timer = finite(&mut b)?;
        let wild = flag(&mut b)?;
        let online = i16::from_be_bytes(take(&mut b, 2)?.try_into().ok()?);
        if online < -1 {
            return None;
        }
        Some((Self {
            kind,
            breed,
            details: Box::new(Details {
                genome,
                zone_id,
                attach_mother,
                milk_removed,
                virtual_id,
                migration_group,
                base: *base,
                position,
                direction,
                stats,
                hours,
                last_pregnancy,
                last_milk,
                last_impregnate,
                pregnant,
                pregnancy_time,
                can_milk,
                milk: milk.max(0.).min(max_milk),
                max_milk,
                preferred,
                fertilized_time,
                fertilized,
                stress,
                acceptance,
                weight,
                clutch,
                pet_timer,
            }),
            name: (!name.is_empty()).then_some(name),
            female,
            age,
            size,
            wild,
            animal_id,
            online,
            item,
            health,
            mass: mass as u32,
        }, available - b.len()))
    }
}
impl Definitions {
    pub(in crate::server) fn script_animal_prefix(
        &self, registry: u16, item: i32, bytes: &[u8],
    ) -> Option<(State, usize)> {
        let d = self.entries.get(&registry)?;
        if d.family != "animal" || d.name != "Animal" || d.hidden || bytes.len() > 16384 {
            return None;
        }
        State::read_prefix(self.animals.as_ref()?, item, bytes)
    }

    pub(in crate::server::inventory) fn has_animals(&self) -> bool {
        self.animals.is_some()
    }

    pub(in crate::server::inventory) fn is_animal(&self, data: &[u8]) -> bool {
        self.animals.is_some()
            && data.first_chunk().is_some_and(|id| {
                self.entries
                    .get(&u16::from_be_bytes(*id))
                    .is_some_and(|d| d.family == "animal")
            })
    }
    pub(in crate::server::inventory) fn ground_kind(&self, data: &[u8]) -> Option<i32> {
        if !self.is_animal(data) {
            return self.kind(data);
        }
        let animal = self.describe(data)?.animal?;
        Some(ORDINARY + animal.mass as i32)
    }
}
