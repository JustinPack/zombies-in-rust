//! Script-defined containers. The initial selection remains immutable when a
//! drink subsequently changes hands or is partially consumed.
use super::*;
use std::collections::BTreeSet;

const FLAGS: u32 = 0x0600_2000;
const WORLD_ROTATION: u32 = 1 << 30;

#[derive(Default)]
pub(super) struct Selection {
    allowed: BTreeSet<String>,
    pub(super) canonical_names: bool,
    digest: Option<[u8; 32]>,
}

impl Selection {
    pub(super) fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("fluids.txt");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        if !path.symlink_metadata()?.is_file() {
            return Err(invalid());
        }
        let mut data = String::new();
        std::fs::File::open(path)?
            .take(32769)
            .read_to_string(&mut data)?;
        let mut lines = data.lines();
        let canonical_names = match lines.next() {
            Some("PZ-FLUID-251.1") => false,
            Some("PZ-FLUID-251.2") => true,
            _ => {
                return Err(io::Error::other(
                    "stock-items: invalid fluid selection header",
                ));
            }
        };
        if data.len() > 32768 {
            return Err(io::Error::other(
                "stock-items: invalid fluid selection header",
            ));
        }
        let mut allowed = BTreeSet::new();
        for line in lines {
            let name = line.strip_prefix("Base.").ok_or_else(invalid)?;
            if !(1..=128).contains(&name.len())
                || name.starts_with("Test")
                || name.starts_with("Debug")
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || allowed
                    .last()
                    .is_some_and(|last: &String| last.as_str() >= name)
            {
                return Err(io::Error::other("stock-items: invalid fluid selection"));
            }
            allowed.insert(name.to_owned());
        }
        if allowed.is_empty() || allowed.len() > 256 {
            return Err(invalid());
        }
        let digest = ring::digest::digest(&SHA256, data.as_bytes());
        Ok(Self {
            allowed,
            canonical_names,
            digest: Some(digest.as_ref().try_into().unwrap()),
        })
    }
    pub(super) fn contains(&self, name: &str) -> bool {
        self.allowed.contains(name)
    }
    pub(super) fn finish(
        self,
        defs: &mut Definitions,
        names: &HashMap<&[u8], Option<Definition>>,
    ) -> io::Result<Option<[u8; 32]>> {
        for name in self.allowed {
            let id = defs.registry(&name).ok_or_else(invalid)?;
            let d = defs.entries.get_mut(&id).ok_or_else(invalid)?;
            if d.hidden
                || d.family != "normal"
                || matches!(id, 474 | 1097 | 1150 | 3179 | 3995 | 4398 | 4772)
            {
                return Err(invalid());
            }
            let spec = d.fluid.as_mut().ok_or_else(invalid)?;
            // Existing names keep their own semantics, even when the original
            // definition is too complex to resolve as a portable item.
            spec.alias = !names.contains_key(format!("{name}Empty").as_bytes());
        }
        if defs.stock_loot && self.canonical_names {
            bind_refills(defs, false)?;
        }
        Ok(self.digest)
    }
}

#[derive(Clone)]
pub(in crate::server) struct Fluid {
    pub name: String,
    legacy_name: Option<String>,
    pub drink_sound: String,
    pub transfer_rate: f32,
    pub clean_water: bool,
    pub hidden_amount: bool,
    pub capacity: f32,
    pub amount: f32,
    pub opened: bool,
    pub locked: bool,
    pub rain: f32,
    pub liquid: Option<&'static str>,
    pub custom_color: Option<[u8; 3]>,
    vessel_color: Option<[u8; 3]>,
    pub opening_recipe: Option<String>,
    pub durability: Option<String>,
    body: Vec<u8>,
    component_end: usize,
}

#[derive(Clone, Copy)]
pub(in crate::server) struct Contents<'a> {
    template: &'a Fluid,
    pub amount: f32,
}

impl std::ops::Deref for Contents<'_> {
    type Target = Fluid;
    fn deref(&self) -> &Fluid {
        self.template
    }
}

const COMPONENT: usize = 4 + 1 + 4 + 2; // cooldown, count, length, type
impl Contents<'_> {
    pub(super) fn filled_mass(&self, base: u32) -> u32 {
        base + (self.amount * 1000.).round() as u32
    }

    pub(in crate::server::inventory) fn water_ml(&self) -> Option<u32> {
        if !matches!(self.liquid, None | Some("Water")) {
            return None;
        }
        self.pour_ml()
    }

    pub(in crate::server::inventory) fn pour_ml(&self) -> Option<u32> {
        if !self.opened || self.locked || !self.portion_color()
            || self.liquid.is_some_and(|name| !beverage(name))
        {
            return None;
        }
        let ml = (self.amount * 1000.).round() as u32;
        (ml <= 50000 && ml as f32 / 1000. == self.amount).then_some(ml)
    }

    pub(in crate::server::inventory) fn write_component(&self, dst: &mut Vec<u8>) {
        let start = dst.len();
        dst.extend_from_slice(&self.body[COMPONENT..self.component_end]);
        if self.amount != self.template.amount {
            let pos = start + self.amount_offset() - COMPONENT;
            dst[pos..pos + 4].copy_from_slice(&self.amount.to_be_bytes());
        }
    }
}

#[derive(Clone)]
pub(in crate::server::inventory) struct Spec {
    fills: Vec<(u8, Fluid)>,
    initial: Vec<u8>,
    initial_range: Option<[f32; 2]>,
    random: bool,
    soda: Option<Soda>,
    pub(in crate::server::inventory) alias: bool,
}

// Draws store the script slot, not FluidType. Several named beverages
// share the same wire discriminator. Empty aliases still carry the
// original slot because the callback paints the vessel before Empty().
const SODA_SLOT: u8 = 192;
const SODA_EMPTY: i64 = 1 << 8;
// This is a private ledger slot. The component retains its original
// FluidType and color, and the sealed slot remains the only initial draw.
const UNCORKED: u8 = 250;

#[derive(Clone, Copy)]
enum Soda {
    Bottle,
    RareBottle,
    Can,
}

impl Soda {
    fn recipe(name: &str) -> Option<Self> {
        match name {
            "PopBottle" => Some(Self::Bottle),
            "PopBottleRare" => Some(Self::RareBottle),
            "SodaCan" => Some(Self::Can),
            _ => None,
        }
    }
    fn callback(self) -> &'static str {
        match self {
            Self::Can => "ItemCodeOnCreate.onCreateSodaCan",
            _ => "ItemCodeOnCreate.onCreatePopBottle",
        }
    }
    fn bottle(self) -> bool {
        !matches!(self, Self::Can)
    }
    fn flavors(self) -> &'static [&'static str] {
        match self {
            Self::Bottle => &["Cola", "ColaDiet", "GingerAle", "SodaPop", "SodaLime", "SodaGrape"],
            Self::RareBottle => &["SodaBlueberry", "SodaBubblegum", "SodaPineapple", "SodaStrewberry"],
            Self::Can => &["SodaBlueberry", "SodaBubblegum", "SodaPop", "SodaLime", "SodaGrape",
                "SodaPineapple", "SodaStrewberry"],
        }
    }
    fn color_for_fluid(self, fluid: &str) -> Option<[u8; 3]> {
        // Bottle labels override four primary colors. Other labels use
        // the reference color of the stock beverage, including cans.
        let rgb: [f32; 3] = match (self.bottle(), fluid) {
            (true, "Cola") => [1., 0., 0.],
            (true, "GingerAle") => [0., 0., 1.],
            (true, "SodaLime") => [0., 1., 0.],
            (true, "SodaPop") => [1., 0.8, 0.],
            (_, "ColaDiet") => [0.235, 0.184, 0.137],
            (_, "SodaBlueberry") => [0., 0.749, 1.],
            (_, "SodaBubblegum") => [1., 0.714, 0.757],
            (_, "SodaPop") => [1., 0.647, 0.],
            (_, "SodaLime") => [0.596, 0.984, 0.596],
            (_, "SodaGrape") => [0.502, 0., 0.502],
            (_, "SodaPineapple") => [1., 1., 0.],
            (_, "SodaStrewberry") => [0.941, 0.502, 0.502],
            _ => return None,
        };
        Some(rgb.map(|v| ((v * 255. - 128.) as i8 as u8).wrapping_add(128)))
    }
    fn model(self, fluid: &str) -> Option<i32> {
        self.bottle().then_some(i32::from(fluid == "SodaPop"))
    }
    fn label(self, origin: i64) -> Option<([u8; 3], Option<i32>)> {
        let slot = (origin as u8).checked_sub(SODA_SLOT)?;
        let flavor = *self.flavors().get(usize::from(slot))?;
        Some((self.color_for_fluid(flavor)?, self.model(flavor)))
    }
    fn valid_label(self, fill: &Fluid, rgb: [u8; 3], model: Option<i32>) -> bool {
        self.flavors().iter().copied().any(|flavor| {
            (matches!(fill.liquid, None | Some("Water")) || fill.liquid == Some(flavor))
                && self.color_for_fluid(flavor) == Some(rgb) && self.model(flavor) == model
        })
    }
}

// C53 remains a plain ID for all previous definitions. For a script with a
// variable initial amount, preserve the original draw as well as the ID.
// A separate marker keeps a zero draw distinct from a forced empty alias.
const RANGED: i64 = 1 << 40;

// These signed initial fluids use FluidType.Modded. Their
// exact case-sensitive names, not local choice IDs, travel in
// FluidInstance.save. Only enrolled names reach the script VM.
const NAMED: &[&str] = &[
    "Brandy", "Champagne", "Cider", "CoffeeLiqueur", "Cola", "ColaDiet", "Cologne",
    "Curacao", "Gin", "GingerAle", "Grenadine", "JuiceApple", "JuiceCranberry",
    "JuiceFruitpunch", "JuiceGrape", "JuiceLemon", "JuiceOrange", "JuiceTomato",
    "MilkChocolate", "Perfume", "Port", "Rum", "Scotch", "Sherry", "SimpleSyrup",
    "Tequila", "Vermouth", "Vodka",
];

fn named_fill(item: &str, liquid: &str) -> Option<(u8, &'static str)> {
    let name = NAMED.iter().copied().find(|&name| name == liquid)?;
    let choice = if item == "Flask" {
        // Packed into the low byte of the immutable ranged draw.
        match name {
            "Gin" => 141,
            "Rum" => 142,
            "Scotch" => 143,
            "Vodka" => 144,
            _ => return None,
        }
    } else {
        127
    };
    Some((choice, name))
}

// Refills are derived after the entire signed catalog is known. Only
// liquids that can originate in this world get alternate vessel images.
// Never expose these slots to the initial draw or the script's recipe.
pub(super) fn bind_refills(defs: &mut Definitions, powder: bool) -> io::Result<()> {
    let mut admitted: BTreeSet<&'static str> = defs.entries.values()
        .filter_map(|d| d.fluid.as_ref())
        .flat_map(|spec| spec.initial.iter().filter_map(move |&id| spec.fill(id)))
        .filter(|v| v.opened && !v.locked && v.custom_color.is_none())
        .filter_map(|v| v.liquid)
        .filter(|&s| s != "Water" && beverage(s))
        .collect();
    if powder { admitted.insert("AnimalMilk"); }
    for d in defs.entries.values_mut() {
        let Some(spec) = d.fluid.as_mut() else { continue };
        if spec.soda.is_some() || spec.initial != [0] && !spec.alias { continue; }
        let blank = spec.fill(0).ok_or_else(invalid)?.clone();
        if blank.locked || !blank.opened || blank.item_color().is_some()
            || blank.opening_recipe.is_some()
            || spec.initial.iter().any(|&id| spec.fill(id).is_none_or(|v|
                v.custom_color.is_some() || v.liquid.is_some_and(|s| !beverage(s))))
        {
            continue;
        }
        for &name in &admitted {
            let Some(slot) = crate::server::inventory::Beverage::refill_slot(name) else { continue };
            if spec.fills.iter().any(|(_, v)| v.liquid == Some(name)) { continue; }
            if spec.fill(slot).is_some() { return Err(invalid()); }
            let mut full = blank.clone();
            full.liquid = Some(name);
            full.amount = full.capacity;
            full.body.clear();
            let wire = if name == "AnimalMilk" { 74 } else if full.named_liquid().is_some() { 127 } else {
                liquid(name).ok_or_else(invalid)?.0
            };
            full.serialize(&d.name, wire).ok_or_else(invalid)?;
            spec.fills.push((slot, full));
        }
    }
    Ok(())
}

fn beverage(name: &str) -> bool {
    liquid(name).is_some() || name == "AnimalMilk"
        || NAMED.contains(&name) && !matches!(name, "Cologne" | "Perfume")
        || Soda::Can.flavors().contains(&name)
}

fn liquid(name: &str) -> Option<(u8, &'static str)> {
    Some(match name {
        "Water" => (1, "Water"),
        "Beer" => (5, "Beer"),
        "Whiskey" => (6, "Whiskey"),
        "SodaPop" => (7, "SodaPop"),
        "Coffee" => (8, "Coffee"),
        "Tea" => (9, "Tea"),
        "Wine" => (10, "Wine"),
        "Honey" => (14, "Honey"),
        "Mead" => (15, "Mead"),
        "CarbonatedWater" => (19, "CarbonatedWater"),
        "CowMilk" => (20, "CowMilk"),
        "SheepMilk" => (21, "SheepMilk"),
        _ => return None,
    })
}

fn setting(line: &str) -> Option<(&str, &str)> {
    line.strip_suffix(',')?.split_once(" = ")
}

fn read_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

// C53 selects an entry in this item's own signed list. Every choice
// still uses FluidType.HairDye on the wire, including on the floor.
fn hair_color(raw: &str) -> Option<[u8; 3]> {
    compact_channels(raw.strip_prefix("HairDye:1.0:")?)
}

fn compact_channels(raw: &str) -> Option<[u8; 3]> {
    let mut channels = raw.split(':');
    let mut rgb = [0; 3];
    for channel in &mut rgb {
        let v = channels.next()?.parse::<f32>().ok()?;
        if !(0.0..=1.0).contains(&v) {
            return None;
        }
        // Bits.packFloatUnitToByte truncates after applying the bias.
        *channel = ((v * 255.0 - 128.0) as i8 as u8).wrapping_add(128);
    }
    channels.next().is_none().then_some(rgb)
}

impl Spec {
    pub(super) fn compile(
        name: &str, lines: &[&str], canonical_names: bool, stock_loot: bool,
    ) -> Option<Self> {
        let dye_count = match name {
            "HairDyeCommon" => 8,
            "HairDyeUncommon" => 9,
            "HairDyeRare" => 13,
            _ => 0,
        };
        let mut dye = false;
        let mut dish = false;
        let soda = Soda::recipe(name);
        let mut labeled = false;
        let pigment = stock_loot && canonical_names && name == "IndustrialDye";
        let mut template = Fluid {
            name: "FluidContainer".to_owned(),
            legacy_name: None,
            drink_sound: "DrinkingFromGeneric".to_owned(),
            transfer_rate: 1.,
            clean_water: false,
            hidden_amount: false,
            capacity: 1.,
            amount: 0.,
            opened: true,
            locked: false,
            rain: 0.,
            liquid: None,
            custom_color: None,
            vessel_color: None,
            opening_recipe: None,
            durability: None,
            body: Vec::new(),
            component_end: 0,
        };
        let mut lines = lines.iter().copied();
        loop {
            let line = lines.next()?;
            if line == "component FluidContainer" {
                break;
            }
            let (key, value) = setting(line)?;
            match key {
                "OpeningRecipe" => template.opening_recipe = Some(value.to_owned()),
                "UseWhileEquipped" if stock_loot && canonical_names
                    && name == "FeedingBottle" && value == "false" => (),
                "ColorRed" | "ColorGreen" | "ColorBlue" if stock_loot
                    && canonical_names && name == "Goblet_Gold" =>
                {
                    let slot = match key { "ColorRed" => 0, "ColorGreen" => 1, _ => 2 };
                    template.vessel_color.get_or_insert([255; 3])[slot] = value.parse().ok()?;
                }
                "ReplaceInPrimaryHand" | "ReplaceInSecondHand" if stock_loot
                    && canonical_names && matches!(name, "PetrolCan" | "JerryCan") =>
                {
                    HandModel::from_replacement(value)?;
                }
                "CanStoreWater" if stock_loot && canonical_names && value == "true"
                    && matches!(name, "PotForged" | "Canteen" | "CanteenClay") => (),
                // The component's own RainFactor is the saved value.
                "RainFactor" if stock_loot && canonical_names
                    && matches!(name, "BucketEmpty" | "PaintbucketEmpty" | "WateredCan") => (),
                "AttachmentType" if stock_loot && canonical_names && value == "Walkie"
                    && matches!(name, "CanteenClay" | "Canteen" | "CanteenMilitary" | "CanteenMilitaryFull") => (),
                "IconsForTexture" | "StaticModelsByIndex" | "WorldStaticModelsByIndex"
                    if stock_loot && canonical_names && IndexedModels::vessel(name) => (),
                "OnCreate" if stock_loot && canonical_names && !labeled
                    && soda.is_some_and(|kind| kind.callback() == value) => {
                    labeled = true;
                }
                "OnCreate" if stock_loot && canonical_names && dye_count != 0
                    && value == "ItemCodeOnCreate.onCreateHairDyeBottle" && !dye => {
                    dye = true;
                }
                "OnCreate" if stock_loot && canonical_names && name == "WaterDish"
                    && value == "ItemCodeOnCreate.onCreateRandomColor" && !dish => {
                    dish = true;
                }
                "IconColorMask"
                | "IconFluidMask"
                | "EatType"
                | "Eattime"
                | "PourType"
                | "FillFromDispenserSound"
                | "FillFromLakeSound"
                | "FillFromTapSound"
                | "FillFromToiletSound"
                | "CustomEatSound"
                | "CookingSound"
                | "CustomContextMenu"
                | "IsCookable"
                | "Packaged" => (),
                _ if recipes::plain_attribute(key, value) => (),
                _ => return None,
            }
        }
        if lines.next()? != "{" {
            return None;
        }
        let mut random = false;
        let mut choices = Vec::new();
        let mut bounds = None;
        loop {
            let line = lines.next()?;
            if line == "}" {
                break;
            }
            if line == "Fluids" {
                if lines.next()? != "{" || !choices.is_empty() {
                    return None;
                }
                loop {
                    let raw = lines.next()?;
                    if raw == "}" {
                        break;
                    }
                    let ("fluid", entry) = setting(raw)? else {
                        return None;
                    };
                    let fill = if let Some(kind) = soda {
                        let slot = choices.len();
                        let fluid = *kind.flavors().get(slot)?;
                        if entry.strip_suffix(":1.0")? != fluid { return None; }
                        (SODA_SLOT + slot as u8, fluid, None)
                    } else if dye {
                        let rgb = hair_color(entry)?;
                        let index = u8::try_from(choices.len()).ok()?;
                        (128u8.checked_add(index)?, "HairDye", Some(rgb))
                    } else if pigment {
                        let rgb = compact_channels(entry.strip_prefix("Dye:1.0:")?)?;
                        let index = u8::try_from(choices.len()).ok()?;
                        (160u8.checked_add(index)?, "Dye", Some(rgb))
                    } else if dish && entry == "TaintedWater:1.0" {
                        (4, "TaintedWater", None)
                    } else {
                        let key = entry.strip_suffix(":1.0")?;
                        let (id, fluid) = liquid(key).or_else(|| {
                            if stock_loot && canonical_names {
                                match (name, key) {
                                    ("PetrolCan" | "JerryCan", "Petrol") => Some((2, "Petrol")),
                                    ("Disinfectant", "RubbingAlcohol") => Some((3, "RubbingAlcohol")),
                                    ("Bleach", "Bleach") => Some((11, "Bleach")),
                                    ("CleaningLiquid2", "CleaningLiquid") => Some((22, "CleaningLiquid")),
                                    _ => named_fill(name, key),
                                }
                            } else {
                                None
                            }
                        })?;
                        (id, fluid, None)
                    };
                    if choices.iter().any(|&(id, _, _)| id == fill.0) {
                        return None;
                    }
                    choices.push(fill);
                }
                continue;
            }
            let (key, value) = setting(line)?;
            match key {
                "Capacity" => template.capacity = value.parse().ok()?,
                "ContainerName" => {
                    use crate::server::strings;
                    let trimmed = strings::trimmed(value);
                    template.name = if strings::contains_whitespace(trimmed) {
                        strings::remove_whitespace(trimmed)
                    } else {
                        trimmed.to_owned()
                    };
                    // Keep existing enrolled item images byte-identical.
                    template.legacy_name =
                        (!canonical_names && template.name != value).then(|| value.to_owned());
                }
                "Opened" => template.opened = read_bool(value)?,
                "InputLocked" => template.locked = read_bool(value)?,
                "RainFactor" => template.rain = value.parse().ok()?,
                "PickRandomFluid" => random = read_bool(value)?,
                "InitialPercent" | "InitialPercentMin" | "InitialPercentMax" if canonical_names => {
                    let v = value.parse::<f32>().ok()?;
                    if !v.is_finite() {
                        return None;
                    }
                    let range = bounds.get_or_insert([0., 1.]);
                    if key != "InitialPercentMax" {
                        range[0] = v;
                    }
                    if key != "InitialPercentMin" {
                        range[1] = v;
                    }
                }
                "CustomDrinkSound" => template.drink_sound = value.to_owned(),
                "TransferRate" => template.transfer_rate = value.parse().ok()?,
                "FillsWithCleanWater" => template.clean_water = read_bool(value)?,
                "HiddenAmount" => template.hidden_amount = read_bool(value)?,
                _ => return None,
            }
        }
        if let Some(line) = lines.next() {
            if line != "component Durability" || lines.next()? != "{" {
                return None;
            }
            let ("Material", material @ ("Metal_Light" | "Glass_Light")) = setting(lines.next()?)?
            else {
                return None;
            };
            if setting(lines.next()?)? != ("MaxHitPoints", "1.0")
                || lines.next()? != "}"
                || lines.next().is_some()
            {
                return None;
            }
            template.durability = Some(material.to_owned());
        }
        if !(0.05..=50.).contains(&template.capacity)
            || !template.transfer_rate.is_finite()
            || !(0.0..=1.).contains(&template.rain)
            || choices.len() > 1 && !random
            || choices.is_empty() && !template.opened
            || dye && (choices.len() != dye_count || !template.opened || template.locked)
            || pigment && (choices.len() != 32 || !template.opened || template.locked)
            || dish && (bounds.is_none() || choices.as_slice() != [(4, "TaintedWater", None)])
            || soda.is_some_and(|kind| !labeled || !random || !template.opened || template.locked
                || template.durability.is_some() || bounds.is_some()
                || template.capacity != (if kind.bottle() { 2. } else { 0.3 })
                || choices.len() != kind.flavors().len())
        {
            return None;
        }
        let mut initial = Vec::new();
        let mut fills = Vec::new();
        let initial_range = if let Some([lo, hi]) = bounds {
            // The Flask selects exactly one of five liquids after
            // drawing its amount. A mixed initial recipe is not
            // interchangeable with that random choice.
            let flask = name == "Flask" && random
                && choices.iter().map(|choice| choice.0).eq([141, 142, 143, 144, 6]);
            if !template.opened
                || template.locked
                || !flask && !matches!(choices.as_slice(), [(1 | 4 | 10 | 127, _, None)])
            {
                return None;
            }
            Some([lo.min(hi), lo.max(hi)].map(|p| p.clamp(0., 1.) * template.capacity))
        } else {
            None
        };
        for (id, fluid, color) in choices {
            let mut filled = template.clone();
            filled.liquid = Some(fluid);
            filled.custom_color = color;
            filled.amount = filled.capacity;
            let wire_type = match fluid {
                "HairDye" => 65,
                "Dye" => 64,
                "SodaPop" => 7,
                _ => id,
            };
            filled.serialize(name, wire_type)?;
            initial.push(id);
            fills.push((id, filled));
        }
        if initial.is_empty() {
            initial.push(0);
        }
        if let [(wire, sealed)] = fills.as_slice()
            && matches!((name, *wire), ("BeerBottle" | "BeerImported", 5) | ("Wine" | "Wine2" | "WineAged", 10))
            && !sealed.opened && !sealed.locked && initial_range.is_none() && !random
        {
            let mut open = sealed.clone();
            open.opened = true;
            open.body.clear();
            open.serialize(name, *wire)?;
            fills.push((UNCORKED, open));
        }
        template.opened = true;
        // Filling an open empty vessel is distinct from generating one.
        // Never add the water image to the script's initial lottery.
        if !template.locked && !initial.contains(&1) {
            let mut full = template.clone();
            full.liquid = Some("Water");
            full.amount = full.capacity;
            full.serialize(name, 1)?;
            fills.push((1, full));
        }
        template.serialize(name, 0)?;
        fills.push((0, template));
        Some(Self {
            fills,
            initial,
            initial_range,
            random,
            soda,
            alias: false,
        })
    }

    pub(in crate::server::inventory) fn draw(
        &self,
        empty: bool,
        rng: &mut loot::Random,
    ) -> io::Result<i64> {
        if self.soda.is_some() {
            let slot = rng.below(self.initial.len() as u32)? as usize;
            return Ok(i64::from(self.initial[slot]) | if empty { SODA_EMPTY } else { 0 });
        }
        if empty {
            return Ok(0);
        }
        if let Some([lo, hi]) = self.initial_range {
            // readFromScript asks for an amount in the guard and asks
            // again when adding the actual fluid. Do not reuse the first.
            let (amount, slot) = if rng.fraction(lo, hi)? > 0. {
                let amount = rng.fraction(lo, hi)?;
                let slot = if self.initial.len() == 1 {
                    0
                } else {
                    rng.below(self.initial.len() as u32)? as usize
                };
                (amount, slot)
            } else {
                (0., 0)
            };
            return Ok(RANGED | (i64::from(amount.to_bits()) << 8) | i64::from(self.initial[slot]));
        }
        Ok(i64::from(
            self.initial[rng.below(self.initial.len() as u32)? as usize],
        ))
    }

    pub(in crate::server::inventory) fn empty_draw(&self, origin: i64) -> bool {
        match self.soda {
            Some(_) => origin & !255 == SODA_EMPTY && self.initial.contains(&(origin as u8)),
            None => origin == 0,
        }
    }

    fn initial_contents(&self, origin: i64, allow_empty: bool) -> Option<Contents<'_>> {
        if self.empty_draw(origin) && (allow_empty || self.initial.contains(&0)) {
            return Some(Contents {
                template: self.fill(0)?,
                amount: 0.,
            });
        }
        let id = origin as u8;
        if !self.initial.contains(&id) {
            return None;
        }
        let template = self.fill(id)?;
        let Some([lo, hi]) = self.initial_range else {
            return (i64::from(id) == origin).then_some(Contents {
                template,
                amount: template.amount,
            });
        };
        if origin >> 40 != 1 {
            return None;
        }
        let amount = f32::from_bits((origin >> 8) as u32);
        if amount.is_sign_negative() || !(lo..=hi).contains(&amount) {
            return None;
        }
        if id == 1 {
            // Keep the existing integral-mL water ledger. Carry the float
            // draw in the origin and round only once, before weighing.
            let mut ml = (amount * 1000.).round() as u32;
            if template.capacity - ml as f32 / 1000. < 0.001 {
                ml = (template.capacity * 1000.).round() as u32;
            }
            return self.water(ml);
        }
        if amount < 0.0001 {
            return Some(Contents {
                template: self.fill(0)?,
                amount: 0.,
            });
        }
        Some(Contents { template, amount })
    }

    pub(in crate::server::inventory) fn initial_mass(&self, origin: i64, base: u32) -> Option<u32> {
        Some(self.initial_contents(origin, true)?.filled_mass(base))
    }

    // The script view retains the initial lottery, independently of
    // subsequent pours and empty aliases. Refillable fallbacks are absent.
    pub(in crate::server::inventory) fn script_fields(
        &self,
        lua: &mlua::Lua,
        fields: &mlua::Table,
    ) -> mlua::Result<()> {
        let Some(first) = self.initial.first().and_then(|id| self.fill(*id)) else {
            return Ok(());
        };
        fields.raw_set("fluidDrinkSound", first.drink_sound.as_str())?;
        fields.raw_set("fluidCleanWater", first.clean_water)?;
        let script = lua.create_table_with_capacity(0, 12)?;
        script.raw_set("name", first.name.as_str())?;
        script.raw_set("capacity", first.capacity)?;
        script.raw_set("opened", first.opened)?;
        script.raw_set("locked", first.locked)?;
        script.raw_set("rain", first.rain)?;
        script.raw_set("hidden", first.hidden_amount)?;
        script.raw_set("rate", first.transfer_rate)?;
        script.raw_set("random", self.random)?;
        if let Some([lo, hi]) = self.initial_range {
            script.raw_set("lo", lo)?;
            script.raw_set("hi", hi)?;
        }
        let choices = lua.create_table_with_capacity(self.initial.len(), 0)?;
        for &id in &self.initial {
            let Some(fill) = self.fill(id) else { continue };
            let Some(name) = fill.liquid else { continue };
            let row = lua.create_table_with_capacity(0, 2)?;
            row.raw_set("kind", name)?;
            if let Some(color) = fill.custom_color {
                row.raw_set("rgb", lua.create_sequence_from(color)?)?;
            }
            choices.raw_push(row)?;
        }
        script.raw_set("choices", choices)?;
        fields.raw_set("fluidScript", script)
    }

    pub(in crate::server::inventory) fn fill(&self, id: u8) -> Option<&Fluid> {
        self.fills
            .iter()
            .find(|(n, _)| *n == id)
            .map(|(_, fill)| fill)
    }

    fn portion(&self, slot: u8, ml: u32) -> Option<Contents<'_>> {
        if slot == 0 {
            return self.water(ml);
        }
        let full = self.fill(slot)?;
        if slot == 1 || !beverage(full.liquid?) || !full.portion_color()
            || !full.opened || full.locked || full.liquid == Some("Water")
        {
            return None;
        }
        let template = if ml == 0 { self.fill(0)? } else { full };
        let amount = ml as f32 / 1000.;
        let remaining = template.capacity - amount;
        if remaining < 0. || remaining != 0. && remaining < 0.001 {
            return None;
        }
        let result = Contents { template, amount };
        (result.pour_ml()? == ml).then_some(result)
    }

    fn water(&self, ml: u32) -> Option<Contents<'_>> {
        let template = self.fill(u8::from(ml != 0))?;
        let amount = ml as f32 / 1000.;
        let remaining = template.capacity - amount;
        // Stock amount caching snaps sub-millilitre headroom to full.
        if ml > 50000 || remaining < 0. || remaining != 0. && remaining < 0.001 {
            return None;
        }
        let result = Contents { template, amount };
        (result.water_ml()? == ml).then_some(result)
    }

    pub(super) fn soda_callback(name: &str, value: &str) -> bool {
        Soda::recipe(name).is_some_and(|kind| kind.callback() == value)
    }
    pub(super) fn is_soda(&self) -> bool {
        self.soda.is_some()
    }
    pub(super) fn bottle_models(&self) -> Option<usize> {
        self.soda.filter(|kind| kind.bottle()).map(|_| 2)
    }
    pub(super) fn saved(
        &self, header: u8, flags: u32, body: &[u8], tint: Option<[u8; 4]>, model: Option<i32>,
    ) -> Option<Contents<'_>> {
        let contents = self.saved_body(header, flags, body, tint)?;
        if let Some(kind) = self.soda {
            let [r, g, b, _] = tint?;
            if !kind.valid_label(contents.template, [r, g, b], model) {
                return None;
            }
        }
        Some(contents)
    }
    fn saved_body(
        &self, header: u8, flags: u32, body: &[u8], tint: Option<[u8; 4]>,
    ) -> Option<Contents<'_>> {
        if !matches!(header & !16, 0x40 | 0x44) || flags & !(2048 | 16384 | WORLD_ROTATION) != FLAGS {
            return None;
        }
        let (rgb, body) = if flags & 2048 != 0 {
            let (packed, tail) = body.split_first_chunk::<3>()?;
            (Some(packed.map(|v| v.wrapping_add(128))), tail)
        } else {
            (None, body)
        };
        // A dish's color belongs to the item. Hair dye is the
        // callback that also copies fluid RGB onto the bottle.
        let rgb = if self.soda.is_some() {
            let [r, g, b] = rgb?;
            if tint != Some([r, g, b, 255]) { return None; }
            None
        } else if self.initial == [4] {
            if let Some([r, g, b]) = rgb {
                let color = u32::from_be_bytes([0, r, g, b]);
                if tint != Some([r, g, b, 255]) || color == 0xffffff
                    || !PALETTE_RGB[..PALETTE_RGB.len() - 1].contains(&color)
                {
                    return None;
                }
            } else if tint.is_some() {
                return None;
            }
            None
        } else if tint.is_some() {
            return None;
        } else {
            rgb
        };
        // On a world pickup the item retains its three rotation floats.
        // They follow every component, outside the serialized entity.
        let body = if flags & WORLD_ROTATION != 0 {
            let (components, angles) = body.split_at_checked(body.len().checked_sub(12)?)?;
            if angles
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&raw| !(0.0..=360.0).contains(&f32::from_be_bytes(raw)))
            {
                return None;
            }
            components
        } else {
            body
        };
        if let Some(template) = self
            .fills
            .iter()
            .map(|(_, state)| state)
            .find(|state| state.item_color() == rgb && state.body == body
                && state.liquid != Some("TaintedWater"))
        {
            return Some(Contents {
                template,
                amount: template.amount,
            });
        }
        // Colored choices must match both copies of the compact channels.
        if rgb.is_some() {
            return None;
        }
        // Match the species, every other component, the script
        // and durability tail before interpreting a partial fill.
        if let Some([lo, hi]) = self.initial_range {
            for &id in self.initial.iter().filter(|&&id| id != 1) {
                let initial = self.fill(id)?;
                let at = initial.amount_offset();
                if body.get(..at) == Some(&initial.body[..at])
                    && body.get(at + 4..) == Some(&initial.body[at + 4..])
                {
                    let amount = f32::from_be_bytes(body[at..at + 4].try_into().ok()?);
                    if amount >= 0.0001 && (lo..=hi).contains(&amount) {
                        return Some(Contents { template: initial, amount });
                    }
                }
            }
        }
        // Every mutable fill must be representable in whole mL.
        for &(slot, ref template) in &self.fills {
            if slot <= 1 || !template.liquid.is_some_and(beverage) || !template.portion_color() {
                continue;
            }
            let at = template.amount_offset();
            if body.get(..at) != Some(&template.body[..at])
                || body.get(at+4..) != Some(&template.body[at+4..])
            {
                continue;
            }
            let amount = f32::from_be_bytes(body.get(at..at+4)?.try_into().ok()?);
            let result = self.portion(slot, (amount * 1000.).round() as u32)?;
            return (amount > 0. && result.amount == amount).then_some(result);
        }
        let full = self.fill(1)?;
        let at = full.amount_offset();
        if body.get(..at)? != &full.body[..at] || body.get(at + 4..)? != &full.body[at + 4..] {
            return None;
        }
        let amount = f32::from_be_bytes(body[at..at + 4].try_into().ok()?);
        let water = self.water((amount * 1000.).round() as u32)?;
        (amount > 0. && water.amount == amount).then_some(water)
    }
}

fn component(body: &mut Vec<u8>, id: u16, data: &[u8]) {
    body.extend(((data.len() + 2) as u32).to_be_bytes());
    body.extend(id.to_be_bytes());
    body.extend_from_slice(data);
}

impl Fluid {
    pub(super) fn item_color(&self) -> Option<[u8; 3]> {
        self.vessel_color.or_else(|| self.custom_color.filter(|_| self.liquid == Some("HairDye")))
    }
    fn named_liquid(&self) -> Option<&'static str> {
        self.liquid.filter(|name| NAMED.contains(name)
            || *name != "SodaPop" && Soda::Can.flavors().contains(name))
    }
    fn portion_color(&self) -> bool {
        self.custom_color.is_none() || self.liquid == Some("Wine") && self.opened
            && self.opening_recipe.as_deref() == Some("OpenBottleOfWine")
    }

    fn amount_offset(&self) -> usize {
        COMPONENT + 2 + 4 * usize::from(self.capacity != 1.) + 2
            + self.named_liquid().map_or(0, |name| 1 + name.len())
            + 3 * usize::from(self.custom_color.is_some())
    }
    fn serialize(&mut self, name: &str, fluid_id: u8) -> Option<()> {
        // The entity factory appends script info after script components.
        self.body.extend(0f32.to_be_bytes()); // wet cooldown
        self.body.push(2 + u8::from(self.durability.is_some()));
        let mut data = vec![0, 0];
        let mut bits: u16 = 32 * u16::from(self.locked) + 64 * u16::from(self.opened);
        if self.capacity != 1. {
            bits |= 1;
            data.extend(self.capacity.to_be_bytes());
        }
        if self.liquid.is_some() {
            bits |= 6;
            if let Some(name) = self.named_liquid() {
                data.push(2);
                stock::utf(&mut data, name.as_bytes());
            } else if let Some(rgb) = self.custom_color {
                data.extend([5, fluid_id]);
                data.extend(rgb.map(|v| v.wrapping_sub(128)));
            } else {
                data.extend([1, fluid_id]);
            }
            data.extend(self.amount.to_be_bytes());
        }
        let stored_name = self.legacy_name.as_deref().unwrap_or(&self.name);
        if stored_name != "FluidContainer" {
            bits |= 128;
            stock::utf(&mut data, stored_name.as_bytes());
        }
        if self.hidden_amount {
            bits |= 256;
        }
        if self.rain > 0. {
            bits |= 512;
            data.extend(self.rain.to_be_bytes());
        }
        data[..2].copy_from_slice(&bits.to_be_bytes());
        component(&mut self.body, 2, &data);
        self.component_end = self.body.len();
        if let Some(material) = &self.durability {
            let mut durability = 4u16.to_be_bytes().to_vec();
            stock::utf(&mut durability, material.as_bytes());
            component(&mut self.body, 21, &durability);
        }
        let mut info = vec![1, 1];
        stock::utf(&mut info, format!("Base.{name}").as_bytes());
        component(&mut self.body, 9, &info);
        (self.body.len() + 13 <= 512).then_some(())
    }
}

impl ItemState<'_> {
    // Keep condition and item ID exactly as saved. The replacement body is
    // built from the authenticated script, never a caller-supplied component.
    pub(in crate::server::inventory) fn set_water(
        &self,
        group: &mut Vec<u8>,
        ml: u32,
    ) -> Option<()> {
        self.fluid?.water_ml()?;
        self.set_portion(group, 0, ml)
    }

    // Slot numbers are local to the signed vessel definition. Two
    // bottles may encode the same drink with different slot IDs.
    pub(in crate::server::inventory) fn pour_slot(&self, name: &str) -> Option<u8> {
        let current = self.fluid?;
        current.pour_ml()?;
        if current.liquid.is_some_and(|value| value != name) { return None; }
        if name == "Water" { return Some(0); }
        if !beverage(name) { return None; }
        let spec = self.definition.fluid.as_ref()?;
        let (slot, _) = spec.fills.iter().find(|(id, fluid)| {
            *id > 1 && fluid.liquid == Some(name) && fluid.portion_color()
                && fluid.opened && !fluid.locked
        })?;
        Some(*slot)
    }

    pub(in crate::server::inventory) fn pour_name(&self, slot: u8) -> Option<&'static str> {
        let name = if slot == 0 { "Water" } else {
            self.definition.fluid.as_ref()?.fill(slot)?.liquid?
        };
        (self.pour_slot(name)? == slot).then_some(name)
    }

    pub(in crate::server::inventory) fn pour_color(&self, slot: u8) -> Option<[u8; 3]> {
        self.definition.fluid.as_ref()?.fill(slot)?.custom_color
    }

    pub(in crate::server::inventory) fn refill_slots(&self) -> impl Iterator<Item = u8> + '_ {
        self.definition.fluid.iter().flat_map(|spec| spec.fills.iter())
            .filter_map(|&(slot, _)| (slot > 1).then_some(slot))
    }

    pub(in crate::server::inventory) fn set_portion(
        &self, group: &mut Vec<u8>, slot: u8, ml: u32,
    ) -> Option<()> {
        self.pour_name(slot)?;
        let target = self.definition.fluid.as_ref()?.portion(slot, ml)?;
        self.replace_contents(group, target)
    }

    pub(in crate::server::inventory) fn open_bottle(&self, group: &mut Vec<u8>) -> Option<()> {
        let sealed = self.fluid?;
        let template = self.definition.fluid.as_ref()?.fill(UNCORKED)?;
        if sealed.opened || sealed.locked || sealed.liquid != template.liquid
            || sealed.custom_color != template.custom_color || sealed.amount != template.capacity
            || !template.opened || template.locked { return None; }
        self.replace_contents(group, Contents { template, amount: sealed.amount })
    }

    fn replace_contents(&self, group: &mut Vec<u8>, target: Contents<'_>) -> Option<()> {
        let rotation: Option<[u8; 12]> = if self.flags & WORLD_ROTATION != 0 {
            Some(group.get(group.len().checked_sub(12)?..)?.try_into().ok()?)
        } else {
            None
        };
        let prefix = self.fluid_prefix();
        if prefix + target.body.len() + 4 * usize::from(self.model_index.is_some())
            + 12 * usize::from(rotation.is_some()) > 512
        {
            return None;
        }
        group.truncate(8 + prefix);
        group.extend_from_slice(&target.body[..COMPONENT]);
        target.write_component(group);
        group.extend_from_slice(&target.body[target.component_end..]);
        if let Some(index) = self.model_index {
            group.extend(index.to_be_bytes());
        }
        if let Some(angles) = rotation {
            group.extend(angles);
        }
        let len = group.len().checked_sub(8)?;
        group[4..8].copy_from_slice(&(len as u32).to_be_bytes());
        Some(())
    }

    // The script entity follows the optional custom name and
    // compact item RGB. Its own offsets are relative to this point.
    fn fluid_prefix(&self) -> usize {
        self.flags_at + 4
            + self.custom_name.as_ref().map_or(0, |s| 2 + s.len())
            + 3 * usize::from(self.flags & 2048 != 0)
    }
}

impl Definitions {
    pub(in crate::server) fn named_fluids(&self) -> Vec<String> {
        self.entries.values().filter_map(|d| d.fluid.as_ref())
            .flat_map(|spec| spec.fills.iter())
            .filter_map(|(_, state)| state.named_liquid())
            .collect::<BTreeSet<_>>()
            .into_iter().map(str::to_owned).collect()
    }

    // A portable vessel owns its FluidContainer. A dropped vessel keeps
    // the remaining script and durability components, while the square's
    // world object owns this one length-prefixed component.
    pub(in crate::server::inventory) fn floor_component(
        &self,
        item: &[u8],
    ) -> Option<Option<std::ops::Range<usize>>> {
        let registry = u16::from_be_bytes(item.get(..2)?.try_into().ok()?);
        if self
            .entries
            .get(&registry)
            .and_then(|d| d.fluid.as_ref())
            .is_none()
        {
            return Some(None);
        }
        let state = self.describe(item)?;
        let body = state.fluid_prefix();
        let end = body + state.fluid?.component_end;
        Some(Some(body + 5..end))
    }

    pub(in crate::server::inventory) fn recover_floor_fluid(
        &self,
        item: &[u8],
        component: &[u8],
    ) -> Option<Vec<u8>> {
        if !matches!(*item.get(7)? & !16, 0x40 | 0x44) || item.len() + component.len() > 512 {
            return None;
        }
        let flags_at = 8 + usize::from(item[7] & 4 != 0) + 4 * usize::from(item[7] & 16 != 0);
        let flags = u32::from_be_bytes(item.get(flags_at..flags_at + 4)?.try_into().ok()?);
        let mut tail = item.get(flags_at + 4..)?;
        if flags & 8 != 0 {
            storage::preference_name(&mut tail)?;
        }
        let count_at = item.len() - tail.len() + 4 + 3 * usize::from(flags & 2048 != 0);
        let count = *item.get(count_at)?;
        if !matches!(count, 1 | 2) {
            return None;
        }
        let mut portable = Vec::with_capacity(item.len() + component.len());
        portable.extend(&item[..count_at]);
        portable.push(count + 1);
        portable.extend(component);
        portable.extend(&item[count_at + 1..]);
        // Validate the joined image against the original script template,
        // including the component type, size, quantity and all trailing data.
        let range = self.floor_component(&portable)??;
        (range.start == count_at + 1 && range.len() == component.len()).then_some(portable)
    }

    pub(in crate::server::inventory) fn fluid_data(
        &self,
        registry: u16,
        id: i32,
        condition: u8,
        fill: i64,
        loot: bool,
        appearance: Option<u8>,
    ) -> Option<Vec<u8>> {
        let d = self.entries.get(&registry)?;
        let spec = d.fluid.as_ref()?;
        if id <= 0 || condition > d.maximum {
            return None;
        }
        let contents = spec.initial_contents(fill, loot)?;
        let mut out = registry.to_be_bytes().to_vec();
        out.push(255);
        out.extend(id.to_be_bytes());
        if condition == d.maximum {
            out.push(0x40);
        } else {
            out.extend([0x44, condition]);
        }
        let (appearance, model) = match d.indexed.as_deref() {
            Some(_) if spec.soda.is_some() => return None,
            Some(models) if IndexedModels::vessel(&d.name) => {
                let index = appearance?;
                if usize::from(index) >= models.model_count()? {
                    return None;
                }
                (None, Some(i32::from(index)))
            }
            Some(_) => return None,
            None => (appearance, None),
        };
        let (color, model, tinted) = match (spec.soda, d.palette, appearance, contents.item_color()) {
            (Some(kind), None, None, None) => {
                let (rgb, index) = kind.label(fill)?;
                (Some(rgb), index, true)
            }
            (None, Some(Palette::Standard), Some(index), None) if spec.initial == [4] => {
                let rgb = Palette::Standard.channels(index)?;
                ((rgb != [255; 3]).then_some(rgb), model, true)
            }
            (None, None, None, rgb) => (rgb, model, false),
            _ => return None,
        };
        if let Some(rgb) = color.filter(|_| tinted) {
            out[7] |= 16;
            out.extend(rgb.map(|v| v.wrapping_sub(128)));
            out.push(127);
        }
        let flags = FLAGS | if model.is_some() { 1 << 29 } else { 0 };
        if let Some(rgb) = color {
            out.extend((flags | 2048).to_be_bytes());
            out.extend(rgb.map(|v| v.wrapping_sub(128)));
        } else {
            out.extend(flags.to_be_bytes());
        }
        out.extend_from_slice(&contents.body[..COMPONENT]);
        contents.write_component(&mut out);
        out.extend_from_slice(&contents.body[contents.component_end..]);
        if let Some(index) = model {
            out.extend(index.to_be_bytes());
        }
        Some(out)
    }
}
