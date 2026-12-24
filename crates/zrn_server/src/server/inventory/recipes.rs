//! Bound in-hand craft definitions. A request selects a recipe and physical
//! IDs. Counts, results, duration and base XP always come from the host.
mod legacy;
mod source;
mod views;
use super::*;
use ring::digest::{Context, SHA256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const LIMIT: usize = 64;
const CRAFT_FLAGS: u32 = 0x0200_2001; // initialized, zero wet cooldown, ModData
// One string key, one Kahlua boolean. The four wet-cooldown bytes
// belong to the saved item, outside this table.
pub(super) const NO_LABEL: &[u8] = b"\0\0\0\x01\0\0\x07NoLabel\x03\x01";

#[derive(Clone, Copy)]
enum TableAction {
    Draw,
    Roll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::server) enum Announcement {
    Card,
    Die { sides: u32, item: String },
}

impl TableAction {
    fn callback(self) -> &'static str {
        match self {
            Self::Draw => "RecipeCodeOnCreate.drawRandomCard",
            Self::Roll => "RecipeCodeOnCreate.rollDice",
        }
    }

    fn announcement(self, d: &definitions::Definition) -> Option<Announcement> {
        match self {
            Self::Draw => matches!(d.name.as_str(), "CardDeck" | "TarotCardDeck").then_some(Announcement::Card),
            Self::Roll => {
                if !d.tags.iter().any(|t| t == "base:dice") {
                    return None;
                }
                let sides = [4, 6, 8, 10, 12, 20, 100].into_iter().find(|n| {
                    let key = if *n == 100 { "base:d00".to_owned() } else { format!("base:d{n}") };
                    d.tags.iter().any(|tag| tag == &key)
                })?;
                Some(Announcement::Die { sides, item: d.name.clone() })
            }
        }
    }
}

pub(in crate::server) fn card_name(index: u8) -> String {
    let suit = ["Clubs", "Diamonds", "Hearts", "Spades"][usize::from(index % 52 / 13)];
    let rank = ["Ace", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Jack", "Queen", "King"]
        [usize::from(index % 13)];
    let article = match rank {
        "Ace" | "Jack" | "Queen" | "King" => "the",
        "Eight" => "an",
        _ => "a",
    };
    format!("{article} {rank} of {suit}")
}

// These stock actions have no custom time or posture override.
// Strain-bearing actions also apply the saved actor's skill below.
// Keep the simulation effort and VM script together for each definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BoundAction {
    name: &'static str,
    effort: &'static str,
    body: &'static str,
}
fn bound_action(name: &str) -> Option<BoundAction> {
    let (name, effort, body) = match name {
        "DismantleElectrical" => ("DismantleElectrical", "LightDomestic",
            "timedAction DismantleElectrical { metabolics = LightDomestic, actionAnim = disassembleElectrical, sound = Dismantle, prop1 = Base.Screwdriver, prop2 = Base.Receiver, }"),
        "DrawCard" => ("DrawCard", "SedentaryActivity",
            "timedAction DrawCard { metabolics = SedentaryActivity, actionAnim = Making, sound = PlayingCardsDraw, }"),
        "EmptyPan" => ("EmptyPan", "SedentaryActivity",
            "timedAction EmptyPan { metabolics = SedentaryActivity, actionAnim = Pour, sound = EmptyPan, }"),
        "MakeCoffee" => ("MakeCoffee", "SedentaryActivity",
            "timedAction MakeCoffee { metabolics = SedentaryActivity, actionAnim = Making, prop2 = Base.CraftingMetalPart, sound = MakeCoffee, }"),
        "MakeSheetSlingBag" => ("MakeSheetSlingBag", "SedentaryActivity",
            "timedAction MakeSheetSlingBag { metabolics = SedentaryActivity, actionAnim = Making, prop2 = Base.CraftingMetalPart, sound = CraftSheetSlingBag, }"),
        "Making" => ("Making", "SedentaryActivity",
            "timedAction Making { metabolics = SedentaryActivity, actionAnim = Making, prop2 = Base.CraftingMetalPart, }"),
        "MakingElectrical" => ("MakingElectrical", "LightDomestic",
            "timedAction MakingElectrical { metabolics = LightDomestic, actionAnim = MakingElectrical, prop2 = Base.Receiver, }"),
        "MakingJewellery" => ("MakingJewellery", "Default",
            "timedAction MakingJewellery { metabolics = Default, actionAnim = MakingJewellery, prop1 = Base.Pliers, prop2 = Base.Ring_Gold_Ground, }"),
        "SewingCloth" => ("SewingCloth", "SedentaryActivity",
            "timedAction SewingCloth { metabolics = SedentaryActivity, actionAnim = SewingCloth, sound = Sewing, prop2 = Base.CraftingSock, muscleStrainFactor = 0.005, muscleStrainSkill = Tailoring, muscleStrainParts = Neck, }"),
        "Knitting" => ("Knitting", "SedentaryActivity",
            "timedAction Knitting { metabolics = SedentaryActivity, actionAnim = Knitting, prop2 = Base.CraftingKnitting_Prop, muscleStrainFactor = 0.01, muscleStrainSkill = Tailoring, muscleStrainParts = Neck, sound = Knitting, }"),
        "MixingBowl" => ("MixingBowl", "HeavyDomestic",
            "timedAction MixingBowl { metabolics = HeavyDomestic, actionAnim = MixingBowl, sound = CraftPrepareCooking, prop1 = Base.Spoon, prop2 = Base.CraftingBowl, muscleStrainFactor = 0.0025, muscleStrainSkill = Strength, muscleStrainParts = Hand_R;ForeArm_R;UpperArm_R, }"),
        "OpenBeerBottle" => ("OpenBeerBottle", "SedentaryActivity",
            "timedAction OpenBeerBottle { metabolics = SedentaryActivity, actionAnim = OpenBeerBottle, sound = OpenBeerBottle, }"),
        "OpenPopCan" => ("OpenPopCan", "SedentaryActivity",
            "timedAction OpenPopCan { metabolics = SedentaryActivity, actionAnim = OpenPopCan, sound = OpenCan, }"),
        "OpenTinCan" => ("OpenTinCan", "LightDomestic",
            "timedAction OpenTinCan { metabolics = LightDomestic, actionAnim = OpenTinCan, sound = OpenCannedFoodWithCanOpener, prop1 = Base.CanOpener, }"),
        "PackingBox" => ("PackingBox", "SedentaryActivity",
            "timedAction PackingBox { metabolics = SedentaryActivity, actionAnim = PackingBox, prop2 = Base.CraftingParcel, }"),
        "PackingBox_Small" => ("PackingBox_Small", "SedentaryActivity",
            "timedAction PackingBox_Small { metabolics = SedentaryActivity, actionAnim = PackingBox_Small, prop2 = Base.CraftingParcel_Small, }"),
        "PutInBag" => ("PutInBag", "SedentaryActivity",
            "timedAction PutInBag { metabolics = SedentaryActivity, actionAnim = PackSack, sound = CraftPackUnpack, prop2 = Base.CraftingSack_OPEN, }"),
        "PutInSmallBag" => ("PutInSmallBag", "SedentaryActivity",
            "timedAction PutInSmallBag { metabolics = SedentaryActivity, actionAnim = PutInSmallBag, sound = CraftPackUnpack, prop2 = Base.CraftingSmallBag_OPEN, }"),
        "PutSeedsInPacket" => ("PutSeedsInPacket", "SedentaryActivity",
            "timedAction PutSeedsInPacket { metabolics = SedentaryActivity, actionAnim = PutSeedsInPacket, sound = OpenSeedPacket, }"),
        "RollDice" => ("RollDice", "StandingAtRest",
            "timedAction RollDice { metabolics = StandingAtRest, actionAnim = RollDice, sound = PlayingDiceRollSingle, }"),
        "Sew" => ("Sew", "SedentaryActivity",
            "timedAction Sew { metabolics = SedentaryActivity, actionAnim = Making, }"),
        "Threshing" => ("Threshing", "LightDomestic",
            "timedAction Threshing { metabolics = LightDomestic, actionAnim = Threshing, }"),
        "UnPackBox" => ("UnPackBox", "SedentaryActivity",
            "timedAction UnPackBox { metabolics = SedentaryActivity, actionAnim = UnPackBox, prop2 = Base.CraftingParcel, }"),
        "UnPackBox_Small" => ("UnPackBox_Small", "SedentaryActivity",
            "timedAction UnPackBox_Small { metabolics = SedentaryActivity, actionAnim = UnPackBox_Small, prop2 = Base.CraftingParcel_Small, }"),
        "UnPackSack" => ("UnPackSack", "SedentaryActivity",
            "timedAction UnPackSack { metabolics = SedentaryActivity, actionAnim = UnPackSack, sound = CraftPackUnpack, prop2 = Base.CraftingSack_OPEN, }"),
        "UnPackSmallBag" => ("UnPackSmallBag", "SedentaryActivity",
            "timedAction UnPackSmallBag { metabolics = SedentaryActivity, actionAnim = UnPackSmallBag, sound = CraftPackUnpack, prop2 = Base.CraftingSmallBag_OPEN, }"),
        "UncorkBottle" => ("UncorkBottle", "LightDomestic",
            "timedAction UncorkBottle { metabolics = LightDomestic, actionAnim = UncorkBottle, prop1 = Base.CorkScrew_Hand, sound = CorkPopWine, }"),
        _ => return None,
    };
    Some(BoundAction { name, effort, body })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FoodPack { Candy, Pasta, Buns, HotDogs, Frozen, Baked }

type PackSpec = (FoodPack, &'static str, u32, &'static str, &'static [&'static str],
    &'static str, &'static [(&'static str, &'static str)]);
impl FoodPack {
    // Generated from the five in-hand declarations in recipes_cooking.
    // All lines are matched against the loaded script before use.
    fn spec(name: &str) -> Option<PackSpec> {
        Some(match name {
            "OpenBagOfFrozenFood" => (FoodPack::Frozen, "UnPackSmallBag", 15,
                "item 1 [Base.Frozen_ChickenNuggets;Base.Frozen_FishFingers;Base.Frozen_FrenchFries;Base.Frozen_TatoDots] flags[AllowFrozenItem;InheritFoodAge;InheritFreezingTime;AllowRottenItem] mappers[foodType]",
                &["item 3 mapper:foodType"], "foodType", &[
                    ("Base.ChickenNuggets", "Base.Frozen_ChickenNuggets"),
                    ("Base.FishFingers", "Base.Frozen_FishFingers"),
                    ("Base.FrenchFries", "Base.Frozen_FrenchFries"),
                    ("Base.TatoDots", "Base.Frozen_TatoDots"),
                ]),
            "OpenCandyPackage" => (FoodPack::Candy, "UnPackSmallBag", 20,
                "item 1 [Base.CandyPackage]",
                &["item 5 Base.Lollipop", "item 5 Base.MintCandy"], "", &[
                ]),
            "OpenPackOfBuns" => (FoodPack::Buns, "UnPackSmallBag", 15,
                "item 1 [Base.BunsHamburger;Base.BunsHotdog] flags[AllowFrozenItem;InheritFoodAge;InheritFreezingTime] mappers[bunType]",
                &["item 4 mapper:bunType"], "bunType", &[
                    ("Base.BunsHamburger_single", "Base.BunsHamburger"),
                    ("Base.BunsHotdog_single", "Base.BunsHotdog"),
                ]),
            "OpenHotdogPack" => (FoodPack::HotDogs, "UnPackSmallBag", 15,
                "item 1 [Base.HotdogPack] flags[AllowFrozenItem;InheritFoodAge;InheritFreezingTime]",
                &["item 4 Base.Hotdog_single"], "", &[
                ]),
            "open_mac_and_cheese" => (FoodPack::Pasta, "Making", 80,
                "item 1 [Base.Macandcheese] flags[AllowFavorite;InheritFavorite;Prop2]",
                &["item 1 Base.Macaroni", "item 1 Base.cheese_powdered"], "", &[
                ]),
            _ => return None,
        })
    }
    pub(super) fn allows(self, source: Food) -> bool {
        if self == Self::Baked {
            return source.valid() && source.thermal && source.cooked && !source.burnt
                && !source.cooked_in_microwave && !source.frozen && source.stage() != 2
                && matches!(source.empty_vessel(), Some("Base.BakingTray" | "Base.MuffinTray"));
        }
        source.unserved() && source.thermal && source.valid()
            && (self == Self::Frozen || source.stage() != 2)
            && (!source.frozen || matches!(self, Self::Frozen | Self::Buns | Self::HotDogs))
    }
    pub(super) fn serving(self, source: Food, mut target: Food, ordinal: usize) -> Option<Food> {
        if !self.allows(source) || !target.thermal || target.cant_eat || target.base >= 0.
            || target.empty_vessel().is_some() || target.age != 0. { return None; }
        match self {
            Self::Baked if ordinal < 6 => return target.baked_serving(source),
            Self::Baked => return None,
            Self::Frozen | Self::Buns | Self::HotDogs => {
                target.copy_age(source)?;
                if target.freezable {
                    target.frozen = source.frozen;
                    target.freezing_time = source.freezing_time;
                }
            }
            Self::Pasta if ordinal == 0 => target = target.macaroni_serving()?,
            _ => (),
        }
        target.frozen_update = target.last;
        target.valid().then_some(target)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FixedPack { Jars, Dressings, Money }

impl FixedPack {
    fn output(self, defs: &Definitions, name: &str) -> Option<u16> {
        let (registry, d) = defs.loot_item(name)?;
        if d.hidden || name.strip_prefix("Base.")? != d.name || d.family != "normal" {
            return None;
        }
        match (self, name) {
            (Self::Jars, "Base.EmptyJar") => {
                let image = defs.fluid_data(registry, 1, d.maximum, 0, false, None)?;
                defs.describe(&image)?.fluid?;
            }
            (Self::Jars, "Base.JarLid") | (Self::Dressings, "Base.Bandaid")
            | (Self::Money, "Base.Money") => {
                defs.create_item(registry, 1, None)?;
            }
            _ => return None,
        }
        Some(registry)
    }

    fn check(self, defs: &Definitions, rule: &Recipe, callback: bool) -> Option<()> {
        let (source, expected): (&str, &[(&str, usize)]) = match self {
            Self::Jars => ("Base.BoxOfJars", &[("Base.EmptyJar", 6), ("Base.JarLid", 6)]),
            Self::Dressings => ("Base.AdhesiveBandageBox", &[("Base.Bandaid", 24)]),
            Self::Money => ("Base.MoneyBundle", &[("Base.Money", 100)]),
        };
        let [input] = rule.inputs.as_slice() else { return None; };
        if input.keep || input.choices.as_ref() != [defs.registry(source)?]
            || callback != (self == Self::Jars) || rule.table_action.is_some()
            || !rule.mappings.is_empty() || rule.hand_source.is_some()
            || rule.condition_source.is_some() || rule.favorite_source != Some(0)
            || !rule.tags.iter().any(|tag| tag == "Packing")
        { return None; }
        let mut items = rule.outputs.iter();
        for &(name, count) in expected {
            let registry = self.output(defs, name)?;
            for _ in 0..count {
                if !matches!(items.next()?, Product::Fixed(id) if *id == registry) { return None; }
            }
        }
        items.next().is_none().then_some(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PowderMilk { Bucket, Bottle }

impl PowderMilk {
    pub(super) fn from_name(name: &str) -> Option<Self> {
        match name {
            "MakeMilkFromPowderBucket" => Some(Self::Bucket),
            "MakeMilkFromPowderBottle" => Some(Self::Bottle),
            _ => None,
        }
    }
    pub(super) fn uses(self) -> i32 {
        match self { Self::Bucket => 10, Self::Bottle => 1 }
    }
    pub(super) fn ml(self) -> u32 { self.uses() as u32 * 1000 }
    pub(super) fn milk_vessel(self, d: &definitions::Definition) -> bool {
        !d.hidden && d.family == "normal" && d.fluid.is_some() && match self {
            Self::Bottle => d.name == "FeedingBottle" && d.weight == 100,
            Self::Bucket => d.tags.iter().any(|tag| tag == "base:bucket"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BottleOpening { Beer, Wine }

impl BottleOpening {
    pub(super) fn from_name(name: &str) -> Option<Self> {
        match name {
            "OpenBottleOfBeer" => Some(Self::Beer),
            "OpenBottleOfWine" => Some(Self::Wine),
            _ => None,
        }
    }
    pub(super) fn sealed(self, state: &definitions::ItemState<'_>) -> Option<()> {
        let f = state.fluid?;
        let d = state.definition;
        let (grams, capacity, container, liquid, recipe) = match (self, d.name.as_str()) {
            (Self::Beer, "BeerBottle" | "BeerImported") =>
                (400, 0.3, "BottleBeer", "Beer", Some("OpenBottleOfBeer")),
            (Self::Wine, "Wine" | "Wine2") =>
                (300, 1., "BottleGlass", "Wine", Some("OpenBottleOfWine")),
            (Self::Wine, "WineAged") => (1000, 1., "BottleGlass", "Wine", None),
            _ => return None,
        };
        (!f.opened && !f.locked && f.name == container && f.liquid == Some(liquid)
            && f.opening_recipe.as_deref() == recipe && f.amount == capacity && f.capacity == capacity
            && d.weight == grams && state.condition > 0 && state.repaired == 0).then_some(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DrinkCase { OpenBeer, PackBeer, OpenWine, PackWine }

impl DrinkCase {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "OpenPackOfBeer" => Self::OpenBeer,
            "PackBeerBottles" => Self::PackBeer,
            "OpenBoxOfWine" => Self::OpenWine,
            "PackBoxOfWine" => Self::PackWine,
            _ => return None,
        })
    }
    pub(super) fn packing(self) -> bool { matches!(self, Self::PackBeer | Self::PackWine) }
    pub(super) fn origin(self, name: &str) -> Option<i64> {
        match (self, name) {
            (Self::OpenBeer | Self::PackBeer, "BeerBottle") | (Self::OpenBeer, "BeerCan") => Some(5),
            (Self::OpenWine | Self::PackWine, "Wine" | "Wine2") => Some(10),
            _ => None,
        }
    }
    pub(super) fn check_drink(self, state: &definitions::ItemState<'_>) -> Option<()> {
        let d = state.definition;
        let f = state.fluid?;
        let (grams, amount, container, liquid, open) = match d.name.as_str() {
            "BeerBottle" => (400, 0.3, "BottleBeer", "Beer", Some("OpenBottleOfBeer")),
            "BeerCan" => (300, 0.3, "CanBeer", "Beer", None),
            "Wine" | "Wine2" => (300, 1., "BottleGlass", "Wine", Some("OpenBottleOfWine")),
            _ => return None,
        };
        self.origin(&d.name)?;
        (d.weight == grams && f.capacity == amount && f.amount == amount
            && f.name == container && f.liquid == Some(liquid) && !f.locked
            && f.opened == open.is_none() && f.opening_recipe.as_deref() == open
            && state.custom_name.is_none() && state.condition == d.maximum && state.repaired == 0).then_some(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MeasuredRecipe { Oats, Cereal, Scoop }

impl MeasuredRecipe {
    pub(super) fn from_name(name: &str) -> Option<Self> {
        match name {
            "MakeBowlOfOatmeal" => Some(Self::Oats),
            "MakeBowlOfCereal" => Some(Self::Cereal),
            "ScoopIceCream" => Some(Self::Scoop),
            _ => None,
        }
    }
    pub(super) fn uses(self) -> i32 {
        match self { Self::Oats | Self::Scoop => 10, Self::Cereal => 5 }
    }
    pub(super) fn full_bowl(self, state: &definitions::ItemState<'_>) -> bool {
        state.fluid.is_some_and(|f| f.pour_ml() == Some(300) && match self {
            Self::Oats => f.liquid == Some("Water"),
            Self::Cereal => matches!(f.liquid, Some("CowMilk" | "SheepMilk")),
            Self::Scoop => false,
        })
    }
    pub(super) fn source(self, state: &definitions::ItemState<'_>) -> bool {
        match self {
            Self::Oats => state.definition.name == "OatsRaw" && state.model_index.is_none(),
            Self::Cereal => state.definition.name == "Cereal" && matches!(state.model_index, Some(0..=4)),
            Self::Scoop => state.definition.name == "Icecream" && state.model_index.is_none(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::server) struct Plan {
    pub recipe: i32,
    pub effort: Option<(&'static str, &'static str)>,
    pub consume: Vec<i32>,
    pub kept: Vec<i32>,
    pub wear: Vec<(i32, u32)>,
    // Zero-based manual IO keys index this array. No internal IO lines.
    pub sizes: Vec<u8>,
    pub outputs: Vec<u16>,
    pub conditions: Vec<u8>,
    pub inherit_favorite: bool,
    pub inherit_hand: Option<i32>,
    pub xp: Vec<(String, u32)>,
    pub duration: u32,
    pub dark: bool,
    pub walking: bool,
    pub open_and_eat: bool,
    pub announcement: Option<Announcement>,
    pub cell_ejection: Option<bool>,
    pub unpack_box: bool,
    pub unstack: bool,
    pub jar_pack: bool,
    pub open_jar: bool,
    pub empty_tray: bool,
    pub sack: Option<u16>,
    pub spool: Option<i32>,
    pub inherit_age: bool,
    pub serve_beans: bool,
    pub measured: Option<i32>,
    pub(super) drink_case: Option<DrinkCase>,
    pub(super) unseal: Option<BottleOpening>,
    pub(super) powder: Option<PowderMilk>,
    pub seed_pack: Option<bool>,
    pub collect_seeds: bool,
    pub(super) food_pack: Option<FoodPack>,
    pub water_ration: bool,
    pub mystery: Vec<u16>,
    pub carton: Option<bool>,
}

#[derive(Default)]
pub(super) struct Catalog {
    digest: Option<[u8; 32]>,
    names: HashMap<String, i32>,
    entries: Vec<Recipe>,
    // These are named components on entity scripts. They may be queried
    // from literature, but never receive a handcraft or creation ID.
    entities: Vec<(String, Recipe)>,
    automatic: Vec<(String, usize)>,
    legacy: Vec<legacy::Legacy>,
    variants: usize,
    counts: HashMap<u16, HashMap<Vec<u8>, Vec<(String, u8)>>>,
    jar_masks: HashMap<Vec<u8>, u8>,
    knitted: Option<(u16, Vec<u8>, Vec<(String, u8)>)>,
    unlabeled: BTreeSet<u16>,
    pub(super) pasta_output: Option<u16>,
    pub(super) baked_outputs: BTreeMap<u16, f32>,
    pub(super) age_output: Option<u16>,
    bean_output: Option<u16>,
    measured_outputs: BTreeSet<u16>,
}

#[derive(Clone)]
struct Slot {
    choices: Arc<[u16]>,
    keep: bool,
    damaged: Option<bool>,
    allow_favorite: bool,
    allow_destroyed: bool,
    wear: u32,
    // All but the first member of one exclusive line must
    // repeat that line's registry, including in replay.
    same_kind: bool,
}

impl Slot {
    fn accepts(&self, registry: u16, prior: Option<u16>) -> bool {
        self.choices.contains(&registry) && (!self.same_kind || prior == Some(registry))
    }
}

#[derive(Clone)]
enum Product {
    Fixed(u16),
    Mapped(String),
}

#[derive(Default)]
struct OutputMapping {
    positions: Vec<usize>,
    default: Option<u16>,
    entries: Vec<(u16, Vec<u16>)>,
    used: bool,
}

impl OutputMapping {
    // Resolve in declaration order. Each term must claim a different
    // registered input, in recipe order, even for repeated types.
    fn resolve_output(&self, consumed: &[u16]) -> Option<&u16> {
        'patterns: for (result, pattern) in &self.entries {
            let mut claimed = [false; LIMIT];
            for item in pattern {
                let Some(&position) = self.positions.iter().find(|&&i| {
                    consumed.get(i) == Some(item) && !claimed[i]
                }) else {
                    continue 'patterns;
                };
                claimed[position] = true;
            }
            return Some(result);
        }
        self.default.as_ref()
    }
}

#[derive(Default)]
struct Recipe {
    lines: Arc<Vec<views::lines::Line>>,
    mappings: BTreeMap<String, OutputMapping>,
    icon: Option<String>,
    animation: Option<String>,
    meta: Option<String>,
    any: Vec<(String, u32)>,
    all: Vec<(String, u32)>,
    research_level: Option<i32>,
    research_all: Vec<String>,
    research_any: Vec<String>,
    category: Option<String>,
    group: Option<&'static str>,
    tooltip: Option<String>,
    batch: Option<bool>,
    can_walk: bool,
    tags: Vec<String>,
    output_lines: usize,
    required: Vec<(String, u32)>,
    xp: Vec<(String, u32)>,
    inputs: Vec<Slot>,
    sizes: Vec<u8>,
    outputs: Vec<Product>,
    time: u32,
    learned: bool,
    dark: bool,
    walking: bool,
    opened: BTreeMap<u16, u16>,
    open_and_eat: bool,
    table_action: Option<TableAction>,
    action: Option<BoundAction>,
    cell_ejection: Option<bool>,
    unpack_box: bool,
    unstack: bool,
    fixed_pack: Option<FixedPack>,
    pack_jars: bool,
    jar_lid: Option<u16>,
    empty_tray: bool,
    sack: Option<u16>,
    inherit_age: bool,
    serve_beans: bool,
    measured_recipe: Option<MeasuredRecipe>,
    drink_case: Option<DrinkCase>,
    unseal: Option<BottleOpening>,
    powder: Option<PowderMilk>,
    knit: bool,
    sew: bool,
    place_cake: bool,
    seed_pack: Option<bool>,
    collect_seeds: bool,
    food_pack: Option<FoodPack>,
    mapped_count: usize,
    return_tray: Option<u16>,
    muffins: bool,
    water_ration: bool,
    mystery: Vec<u16>,
    carton: Option<bool>,
    condition_source: Option<usize>,
    keep_output_condition: BTreeSet<usize>,
    favorite_source: Option<usize>,
    hand_source: Option<usize>,
}

// A portable ordinary item can still carry usage effects. Exclude the
// complete definition on any unrecognized field, including replacements.
pub(super) fn plain_attribute(key: &str, value: &str) -> bool {
    match key {
        "ItemType" => value == "base:normal",
        "count" => value == "1",
        "DisplayCategory"
        | "ConditionMax"
        | "ConditionLowerChanceOneIn"
        | "Weight"
        | "Tags"
        | "Icon"
        | "StaticModel"
        | "WorldStaticModel"
        | "Tooltip"
        | "Researchablerecipes"
        | "DoubleClickRecipe"
        | "MetalValue"
        | "FireFuelRatio"
        | "AlwaysWelcomeGift"
        | "SurvivalGear"
        | "CanStack"
        | "Medical"
        | "PlaceOneSound"
        | "PlaceMultipleSound"
        | "DropSound"
        | "UnequipSound" => true,
        _ => false,
    }
}

// Six jar types in input order, followed by six matching lids.
// The mask is private. The item table carries the stock string keys.
fn jar_mask(defs: &Definitions, consumed: &[u16]) -> Option<u8> {
    if consumed.len() != 12 { return None; }
    let mut mask = 0;
    for (i, id) in consumed.iter().enumerate() {
        match (i, defs.loot_definition(*id)?.name.as_str()) {
            (0..=5, "EmptyJar") | (6..=11, "JarLid") => (),
            (0..=5, "JarCrafted") => mask |= 1 << i,
            _ => return None,
        }
    }
    Some(mask)
}

pub(super) fn packed_type(mask: u8, i: usize) -> &'static str {
    if i >= 6 { "Base.JarLid" }
    else if mask & (1 << i) != 0 { "Base.JarCrafted" }
    else { "Base.EmptyJar" }
}

pub(super) fn ingredient_table(out: &mut Vec<u8>, counts: &[(String, u8)], jars: Option<u8>) {
    let total = counts.len() + if jars.is_some() { 13 } else { 0 };
    out.extend((total as u32).to_be_bytes());
    if let Some(mask) = jars {
        for i in 0..12 {
            out.push(0);
            stock::utf(out, format!("packedItem{i}").as_bytes());
            out.push(0);
            stock::utf(out, packed_type(mask, i).as_bytes());
            if i == 0 {
                out.push(0);
                stock::utf(out, b"numberOfPackedItems");
                out.push(1);
                out.extend(12f64.to_be_bytes());
            }
        }
    }
    for (key, n) in counts {
        out.push(0);
        stock::utf(out, key.as_bytes());
        out.push(1);
        out.extend(f64::from(*n).to_be_bytes());
    }
}
impl Catalog {
    pub(super) fn bind(&self, h: &mut Context) {
        if let Some(digest) = &self.digest {
            h.update(b"stock-recipes-v1");
            h.update(digest);
        }
    }

    fn recipe(&self, id: i32) -> Option<&Recipe> {
        self.entries.get(usize::try_from(id.checked_sub(1)?).ok()?)
    }

    pub(super) fn knit_counts(
        &self, registry: u16, header: u8, flags: u32, body: &[u8], rgb: [u8; 3],
    ) -> Option<&[(String, u8)]> {
        let (product, table, counts) = self.knitted.as_ref()?;
        let after = body.strip_prefix(table.as_slice())?;
        (*product == registry && matches!(header, 0x50 | 0x54) && flags == (CRAFT_FLAGS | 2048)
            && after.strip_suffix(&[0; 4])? == rgb.map(|c| c.wrapping_sub(128)))
            .then_some(counts.as_slice())
    }

    pub(super) fn jar_layout(&self, body: &[u8]) -> Option<u8> {
        self.jar_masks.get(body).copied()
    }
    pub(super) fn counts(
        &self,
        registry: u16,
        header: u8,
        flags: u32,
        body: &[u8],
    ) -> Option<&[(String, u8)]> {
        if !matches!(header,0x40|0x44) || flags != CRAFT_FLAGS {
            return None;
        }
        self.counts.get(&registry)?.get(body).map(Vec::as_slice)
    }

    pub(super) fn unlabeled_can(&self, registry: u16, header: u8, flags: u32, body: &[u8]) -> bool {
        self.unlabeled.contains(&registry) && matches!(header, 0x40 | 0x41)
            && flags == CRAFT_FLAGS
            && body.strip_prefix(NO_LABEL).is_some_and(|rest| rest.starts_with(&[0; 4]))
    }

    pub(super) fn milk_enabled(&self) -> bool {
        self.entries.iter().any(|r| r.powder.is_some())
    }

    pub(super) fn two_ingredients(&self, id: u16) -> bool {
        self.age_output == Some(id) || self.bean_output == Some(id) || self.measured_outputs.contains(&id)
    }

    // A refilled packet has exactly two source types in its ModData,
    // followed by the ordinary wet cooldown and the literature payload.
    pub(super) fn seed_counts(
        &self, registry: u16, header: u8, flags: u32, b: &mut &[u8],
    ) -> Option<&[(String, u8)]> {
        if !matches!(header, 0x40 | 0x44) || flags != CRAFT_FLAGS { return None; }
        let input = *b;
        if stock::int(b)? != 2 { return None; }
        for count in [5f64, 1f64] {
            *b = b.strip_prefix(&[0])?;
            stock::text(b, 128)?;
            *b = b.strip_prefix(&[1])?.strip_prefix(&count.to_be_bytes())?;
        }
        let end = input.len() - b.len() + 4;
        self.counts.get(&registry)?.get(input.get(..end)?).map(Vec::as_slice)
    }

    pub(super) fn sack_counts(
        &self, registry: u16, flags: u32, b: &mut &[u8],
    ) -> Option<&[(String, u8)]> {
        if flags != CRAFT_FLAGS { return None; }
        let rows = u32::from_be_bytes(*b.first_chunk::<4>()?);
        if !(1..=2).contains(&rows) { return None; }
        self.unit_counts(registry, b, rows)
    }

    // Opened food and collected poppy seeds have one ingredient key.
    // A two-source meal has two. Match the complete table and wet cooldown.
    pub(super) fn can_counts(
        &self,
        registry: u16,
        header: u8,
        flags: u32,
        b: &mut &[u8],
    ) -> Option<&[(String, u8)]> {
        if !matches!(header, 0x40 | 0x41) || flags != CRAFT_FLAGS {
            return None;
        }
        let count = if self.two_ingredients(registry) { 2 } else { 1 };
        self.unit_counts(registry, b, count)
        }

        fn unit_counts(&self, registry: u16, b: &mut &[u8], count: u32) -> Option<&[(String, u8)]> {
        let input = *b;
        if stock::int(b)? != count { return None; }
        for _ in 0..count {
            *b = b.strip_prefix(&[0])?;
            stock::text(b, 128)?;
            *b = b.strip_prefix(&[1])?.strip_prefix(&1f64.to_be_bytes())?;
        }
        let end = input.len() - b.len() + 4;
        self.counts
            .get(&registry)?
            .get(input.get(..end)?)
            .map(Vec::as_slice)
    }

    // ISHandcraftAction annotates a sole output with the number of physical
    // ingredients used per script type. Repeated keys retain their first slot.
    fn record(&mut self, defs: &Definitions, recipe: &Recipe) -> Option<()> {
        if recipe.cell_ejection.is_some() || recipe.water_ration || recipe.unseal.is_some() || recipe.powder.is_some() {
            return Some(());
        }
        if recipe.seed_pack == Some(true) {
            // Compile only the signed pairs. The cross product also contains
            // thousands of different-crop packet/seed combinations.
            let mapping = recipe.mappings.get("seedType")?;
            self.variants += mapping.entries.len();
            if self.variants > 8192 { return None; }
            for (packet, pattern) in &mapping.entries {
                let &[seed, empty] = pattern.as_slice() else { return None; };
                let consumed = [seed, seed, seed, seed, seed, empty];
                if !recipe.matches_inputs(false, &consumed)
                    || !recipe.accepts_product(defs, &consumed, None, &[*packet]) { return None; }
                let (body, counts) = Self::ingredients(defs, &consumed, None)?;
                self.counts.entry(*packet).or_default().insert(body, counts);
            }
            return Some(());
        }
        if recipe.inherit_age {
            let [Product::Fixed(id)] = recipe.outputs.as_slice() else { return None; };
            if self.age_output.replace(*id).is_some() { return None; }
        }
            if recipe.serve_beans {
                let [Product::Fixed(id)] = recipe.outputs.as_slice() else { return None; };
                if self.bean_output.replace(*id).is_some() { return None; }
            }
            if recipe.measured_recipe.is_some() {
                let [Product::Fixed(id)] = recipe.outputs.as_slice() else { return None; };
                if !self.measured_outputs.insert(*id) { return None; }
            }
        if let Some(kind) = recipe.food_pack {
            if kind == FoodPack::Baked {
                for (&from, &to) in &recipe.opened {
                    let base = if recipe.muffins {
                        defs.loot_definition(from)?.food?.base * (1.0 / 6.0)
                    } else {
                        defs.loot_definition(to)?.food?.base
                    };
                    if self.baked_outputs.insert(to, base).is_some_and(|old| old != base) { return None; }
                }
            }
            if kind == FoodPack::Pasta {
                let Product::Fixed(registry) = recipe.outputs.first()? else { return None; };
                defs.loot_definition(*registry)?.food?.macaroni_serving()?;
                self.pasta_output = Some(*registry);
            }
            return Some(());
        }
        if !recipe.mystery.is_empty() {
            self.unlabeled.extend(recipe.mystery.iter().copied());
            return Some(());
        }
        if !recipe.opened.is_empty() {
            self.variants += recipe.opened.len();
            if self.variants > 8192 {
                return None;
            }
            for (&sealed, &opened) in &recipe.opened {
                let (body, counts) = Self::ingredients(defs, &[sealed], None)?;
                self.counts.entry(opened).or_default().insert(body, counts);
            }
            return Some(());
        }
        if recipe.outputs.len() != 1 {
            return Some(());
        }
        // Compile the accepted tables up front. Even after a restart the
        // decoder only compares against a finite set of host-derived bytes.
        let mut variants = 1;
        for slot in recipe.inputs.iter().filter(|slot| !slot.keep && !slot.same_kind) {
            variants *= slot.choices.len();
            if variants > 256 {
                return None;
            }
        }
        self.variants += variants;
        if self.variants > 8192 {
            return None;
        }
        let mut consumed = Vec::with_capacity(recipe.inputs.len());
        for mut index in 0..variants {
            consumed.clear();
            for slot in recipe.inputs.iter().filter(|slot| !slot.keep) {
                if slot.same_kind {
                    consumed.push(*consumed.last()?);
                } else {
                    consumed.push(slot.choices[index % slot.choices.len()]);
                    index /= slot.choices.len();
                }
            }
            let output = recipe.output_types(&consumed)?;
            let [registry] = output.as_slice() else {
                return None;
            };
            let packed = if recipe.pack_jars { Some(jar_mask(defs, &consumed)?) } else { None };
            let (body, counts) = Self::ingredients(defs, &consumed, packed)?;
            if recipe.knit {
                let table = body.strip_suffix(&[0; 4])?.to_vec();
                if self.knitted.replace((*registry, table, counts)).is_some() { return None; }
                continue;
            }
            if let Some(mask) = packed { self.jar_masks.insert(body.clone(), mask); }
            self.counts.entry(*registry).or_default().insert(body, counts);
        }
        Some(())
    }

    fn ingredients(defs: &Definitions, consumed: &[u16], packed: Option<u8>) -> Option<(Vec<u8>, Vec<(String, u8)>)> {
        let mut counts: Vec<(String, u8)> = Vec::new();
        for &id in consumed {
            let key = format!("Base.{}", defs.loot_definition(id)?.name);
            if let Some((_, n)) = counts.iter_mut().find(|(name, _)| *name == key) {
                *n += 1;
            } else {
                counts.push((key, 1));
            }
        }
        let mut body = Vec::new();
        ingredient_table(&mut body, &counts, packed);
        body.extend(0f32.to_be_bytes());
        if body.len() + 13 > 512 {
            return None;
        }
        Some((body, counts))
    }
}

impl definitions::ItemState<'_> {
    pub(super) fn signed_craft(&self) -> bool {
        self.no_label || self.craft_counts.is_some()
    }
    pub(in crate::server) fn craft_counts(&self) -> Option<&[(String, u8)]> {
        self.craft_counts
    }
}

impl Recipe {
    fn mapper_mut(&mut self, key: &str) -> Option<&mut OutputMapping> {
        if !source::identifier(key) || (self.mappings.len() >= LIMIT && !self.mappings.contains_key(key)) {
            return None;
        }
        Some(self.mappings.entry(key.to_owned()).or_default())
    }

    // Restore the ordered product list from signed declarations and the
    // consumed input registries. No client-provided result participates.
    fn products(&self, defs: &Definitions, consumed: &[u16], packed: Option<u8>) -> Option<Vec<u16>> {
        if let Some(mask) = packed {
            if self.fixed_pack != Some(FixedPack::Jars) || mask > 63 { return None; }
            return (0..12).map(|i| defs.registry(packed_type(mask, i))).collect();
        }
        self.output_types(consumed)
    }

    fn accepts_product(&self, defs: &Definitions, consumed: &[u16], packed: Option<u8>, produced: &[u16]) -> bool {
        if !self.mystery.is_empty() {
            return packed.is_none() && matches!(produced, [id] if self.mystery.contains(id));
        }
        self.products(defs, consumed, packed).as_deref() == Some(produced)
    }

    fn output_types(&self, consumed: &[u16]) -> Option<Vec<u16>> {
        if !self.opened.is_empty() {
            let [can] = consumed else { return None };
            let mut products = vec![*self.opened.get(can)?; self.mapped_count.max(1)];
            products.extend(self.jar_lid);
            products.extend(self.return_tray);
            return Some(products);
        }
        let mut results = BTreeMap::new();
        for (key, mapping) in &self.mappings {
            results.insert(key.as_str(), *mapping.resolve_output(consumed)?);
        }
        self.outputs.iter().map(|product| match product {
            Product::Fixed(id) => Some(*id),
            Product::Mapped(name) => results.get(name.as_str()).copied(),
        }).collect()
    }
    fn matches_inputs(&self, keep: bool, ids: &[u16]) -> bool {
        let mut ids = ids.iter();
        let mut prior = None;
        for slot in self.inputs.iter().filter(|slot| slot.keep == keep) {
            let Some(&id) = ids.next() else { return false };
            if !slot.accepts(id, prior) {
                return false;
            }
            prior = Some(id);
        }
        ids.next().is_none()
    }

    fn duration(&self, mut skill: impl FnMut(&str) -> Option<u8>, at_hand: bool) -> Option<(u32, u32)> {
        let mut highest = 0;
        let mut required = 0;
        let mut deficit = false;
        for (name, rank) in &self.required {
            let level = u32::from(skill(name)?);
            if level > 10 || rank.saturating_sub(level) > u32::from(at_hand) {
                return None;
            }
            deficit |= level < *rank;
            required = required.max(*rank);
            highest = highest.max(level);
        }
        if at_hand && !deficit {
            return None;
        }
        // World skill gates use requirements only. Time also credits the
        // owner's actual ranks in XP and either auto-learning list.
        for (name, _) in self.xp.iter().chain(&self.any).chain(&self.all) {
            highest = highest.max(u32::from(skill(name)?));
        }
        if highest > 10 {
            return None;
        }
        // Stock truncates before applying surplus levels, then the timed
        // action scales the adjusted script time by five.
        // The book permits the action. It never promotes the actual skill.
        let ticks = (self.time - highest.saturating_sub(required) * (self.time / 20)).checked_mul(5)?;
        Some((ticks, highest))
    }
}

impl Definitions {
    pub(in crate::server) fn has_auto_learn(&self) -> bool {
        !self.recipes.automatic.is_empty()
    }

    pub(in crate::server) fn auto_learn(
        &self,
        mut known: BTreeSet<String>,
        inventive: bool,
        level: impl Fn(&str) -> u8,
    ) -> Vec<&str> {
        let meets = |(key, rank): &(String, u32)| {
            u32::from(level(key)) >= rank.saturating_sub(u32::from(inventive)).max(1)
        };
        let mut add = Vec::new();
        // Keep source order, including the effect of a meta recipe learned
        // by an earlier definition in this same pass.
        for (name, index) in &self.recipes.automatic {
            let r = &self.recipes.entries[*index];
            if known.contains(name) || r.meta.as_ref().is_some_and(|m| known.contains(m)) {
                continue;
            }
            if r.any.iter().any(&meets) || !r.all.is_empty() && r.all.iter().all(&meets) {
                known.insert(name.clone());
                add.push(name.as_str());
            }
        }
        add
    }

    pub(super) fn craft_meta(&self, full: &str) -> Option<&str> {
        self.recipes
            .recipe(*self.recipes.names.get(full)?)?
            .meta
            .as_deref()
    }
    pub(in crate::server::inventory) fn cell_receiver(
        &self, recipe: i32, registry: u16, eject: bool,
    ) -> Option<definitions::Drain> {
        let rule = self.recipes.recipe(recipe)?;
        let receiver = rule.inputs.first()?;
        if rule.cell_ejection != Some(eject) || !receiver.keep || !receiver.accepts(registry, None) {
            return None;
        }
        self.loot_definition(registry)?.drain
    }
    pub(in crate::server) fn plan_handcraft<'a>(
        &self,
        full_type: &str,
        ids: &[i32],
        mut item: impl FnMut(i32) -> Option<&'a [u8]>,
        mut skill: impl FnMut(&str) -> Option<u8>,
        learned: bool,
        at_hand: bool,
    ) -> Option<Plan> {
        let index = *self.recipes.names.get(full_type)?;
        let recipe = self.recipes.recipe(index)?;
        if ids.len() != recipe.inputs.len()
            || recipe.learned && !learned
            || at_hand && !recipe.learned
        {
            return None;
        }
        let (duration, highest) = recipe.duration(&mut skill, at_hand)?;
        // CraftUtil gates plan creation on luaCallOnTest(); the base
        // CraftRecipeData predicate is unconditionally true.
        if !crate::native_methods::migrated_0cd3c0e465d9a69c0518() {
            return None;
        }
        let mut wear = Vec::new();
        let mut seen = BTreeSet::new();
        let mut kept = Vec::new();
        let mut consume = Vec::new();
        let mut registries = Vec::new();
        let mut prior = None;
        let mut announcement = None;
        let mut inherit_favorite=false;
        let mut input_conditions=Vec::new();
        let mut packed = None;
        for (position, (&id, slot)) in ids.iter().zip(&recipe.inputs).enumerate() {
            if id <= 0 || !seen.insert(id) {
                return None;
            }
            let data = item(id)?;
            let state = self.describe(data)?;
            let registry = u16::from_be_bytes([data[0], data[1]]);
            let tool=slot.keep && state.definition.drain.is_some();
            // unpackBox reads drainableN overrides out of ModData. A fresh
            // stock box carries none. Never restore a partially filled package
            // as a full one when a custom table or earlier packing is present.
            if recipe.fixed_pack == Some(FixedPack::Jars) {
                packed = state.packed_jars;
            }
            if (recipe.unpack_box || recipe.unstack || recipe.fixed_pack == Some(FixedPack::Jars) && packed.is_none())
                && (state.flags & 1 != 0 || state.craft_counts.is_some()) {
                return None;
            }
            if let Some(eject) = recipe.cell_ejection {
                let spec = state.definition.drain?;
                if !slot.accepts(registry, prior) || data.get(3..7)? != id.to_be_bytes()
                    || state.activated || state.condition == 0 || state.repaired != 0
                    || !(0..=spec.max_uses()).contains(&state.uses)
                    || state.favorite && !slot.allow_favorite
                { return None; }
                if position == 0 {
                    self.cell_receiver(index, registry, eject)?;
                    if eject != (state.uses != 0) { return None; }
                    kept.push(id);
                } else {
                    if eject || registry != 3179 || state.uses == 0 { return None; }
                    consume.push(id);
                    registries.push(registry);
                }
                continue;
            }
            if !slot.accepts(registry, prior)
                || data[3..7] != id.to_be_bytes()
                || state.favorite && !slot.allow_favorite
                || slot.damaged.is_some_and(|v| v != (state.condition < state.definition.maximum))
                || state.activated
                || state.condition == 0 && !slot.allow_destroyed
                || if tool || recipe.jar_lid.is_some() || recipe.empty_tray || recipe.inherit_age || recipe.serve_beans
                    || recipe.return_tray.is_some() || recipe.sack.is_some() || recipe.seed_pack == Some(true)
                    || recipe.collect_seeds || (recipe.measured_recipe.is_some() || recipe.powder.is_some()) && !slot.keep {
                    state.uses<=0
                } else {state.uses!=1}
            {
                return None;
            }
            prior = Some(registry);
            if Some(position)==recipe.favorite_source { inherit_favorite=state.favorite; }
            if let Some(action) = recipe.table_action {
                announcement = Some(action.announcement(state.definition)?);
            }
            if tool {
                if !self.stock_loot || state.repaired!=0 || data[7] & !0x45!=0
                    || state.flags & !0x0200_60c8!=0 || state.food.is_some() {
                    return None;
                }
            } else if recipe.sew {
                if state.repaired != 0 || state.food.is_some() || state.fluid.is_some() { return None; }
                match position {
                    0 | 1 if data[7] & !0x44 == 0 && state.uses == 1 && state.flags & !0x0200_6000 == 0 => (),
                    2 if data[7] & !0x55 == 0 && state.flags & !0x0200_2880 == 0
                        && state.uses <= state.definition.drain?.max_uses()
                        && (data[7] & 16 == 0 && state.flags & 2048 == 0
                            || state.definition.name == "Thread" && state.custom_tint.is_some()) => (),
                    _ => return None,
                }
            } else if let Some(sack) = recipe.sack {
                let d = state.definition.drain?;
                if position != 0 || d.replacement != Some(sack) || state.uses > d.max_uses()
                    || recipe.outputs.len() > 1 && state.uses != d.max_uses()
                    || state.repaired != 0 || data[7] & !0x45 != 0 || state.flags & !0x0200_6080 != 0
                { return None; }
            } else if let Some(milk) = recipe.powder {
                if state.repaired != 0 || state.condition != state.definition.maximum { return None; }
                match position {
                    0 if milk.milk_vessel(state.definition) && state.fluid?.water_ml()? == milk.ml()
                        && state.fluid?.capacity == milk.uses() as f32 => (),
                    1 if (milk.uses()..=20).contains(&state.uses) && data[7] & !0x45 == 0
                        && state.flags & !0x0200_6080 == 0 && state.definition.name == "AnimalMilkPowder" => (),
                    _ => return None,
                }
            } else if let Some(style) = recipe.unseal {
                if position == 1 { style.sealed(&state)?; }
                else if position != 0 || state.fluid.is_some() || state.food.is_some()
                    || state.repaired != 0 || state.flags & !0x0200_6000 != 0 || data[7] & !0x44 != 0 { return None; }
            } else if let Some(case) = recipe.drink_case.filter(|case| case.packing()) {
                case.check_drink(&state)?;
            } else if let Some(mix) = recipe.measured_recipe {
                if state.repaired != 0 || state.condition != state.definition.maximum { return None; }
                match position {
                    0 if mix == MeasuredRecipe::Scoop && slot.keep && state.food.is_none()
                        && state.flags & !0x0200_6000 == 0 && data[7] & !0x44 == 0 => (),
                    1 if mix == MeasuredRecipe::Scoop && state.definition.name == "Cone"
                        && state.food?.portion() == state.definition.food?.portion()
                        && state.flags & !0x0200_6000 == 0 && data[7] & !0x45 == 0 => (),
                    0 if mix.full_bowl(&state) => (),
                    _ if position + 1 == ids.len() && mix.source(&state) && state.food?.uses() >= mix.uses()
                        && state.flags & !0x2200_6000 == 0 && data[7] & !0x45 == 0 => (),
                    _ => return None,
                }
            } else if recipe.collect_seeds || recipe.seed_pack.is_some() {
                self.check_seed_input(index, position, data[7], &state, state.food)?;
            } else if recipe.pack_jars && position < 6 || recipe.serve_beans && position == 0 {
                if state.fluid?.pour_ml()? != 0 || state.repaired != 0 || state.condition != state.definition.maximum {
                    return None;
                }
            } else if let Some(food) = state.food {
                let packing = recipe.carton == Some(true);
                let jar = recipe.jar_lid.is_some();
                let packet = recipe.food_pack.is_some();
                if recipe.serve_beans {
                    if position != 1 || !food.empty_tin || food.base != state.definition.food?.base || food.hunger != food.base
                        || food.frozen || food.burnt || food.stage() == 2 || food.cooked_in_microwave
                        || state.flags & 1 != 0 && state.craft_counts.is_none() && !state.no_label { return None; }
                }
                if recipe.inherit_age && (food.base != state.definition.food?.base || food.hunger != food.base) {
                    return None;
                }
                if packet && (recipe.return_tray.is_none() && !food.unserved()
                    || food.portion() != state.definition.food?.portion()) { return None; }
                if jar && (!food.preserves || food.portion() != state.definition.food?.portion()
                    || food.base != state.definition.food?.base || food.cooked_in_microwave
                    || state.favorite || state.flags & 1 != 0)
                { return None; }
                if slot.keep
                    || !packing && !packet && !recipe.water_ration && !recipe.inherit_age && !recipe.serve_beans
                        && recipe.mystery.is_empty() && !recipe.opened.contains_key(&registry)
                    || packing && !(food.packaged && food.cant_eat)
                    || state.flags & !(0x0200_6000 | u32::from(recipe.serve_beans)) != 0
                    || data[7] & !(if jar || recipe.empty_tray || recipe.inherit_age || recipe.serve_beans
                        || recipe.return_tray.is_some() { 0x45 } else { 0x44 }) != 0
                    || state.repaired != 0
                    || state.condition != state.definition.maximum
                {
                    return None;
                }
            } else if recipe.knit && !slot.keep {
                state.yarn_tint(data)?;
            } else if state.craft_counts.is_none() {
                // Refuse any opaque tail, per-player exclusion table, special
                // fields or nonstandard state even on an eligible registry.
                let expected = state.flags_at + 4 * usize::from(data[7] & 64 != 0);
                let tail = data.get(expected..)?;
                if data[7] & !0x44 != 0
                    || state.flags & !0x0200_6000 != 0
                    || (state.flags & 8192 != 0 && tail != [0; 4])
                    || (state.flags & 8192 == 0 && !tail.is_empty())
                {
                    return None;
                }
            }
            if slot.keep {
                if slot.wear != 0 {
                    if !self.stock_loot || state.craft_counts.is_some() || state.condition == 0 { return None; }
                    let maintenance = u32::from(skill("Maintenance")?);
                    if maintenance > 10 { return None; }
                    let chance = state.definition.tool_wear_chance(slot.wear, highest + maintenance)?;
                    wear.push((id, chance));
                }
                kept.push(id);
            } else {
                consume.push(id);
                registries.push(registry);
                input_conditions.push((state.condition,state.definition.maximum));
            }
        }
        if inherit_favorite && !self.stock_loot {return None;}
        let outputs=recipe.products(self, &registries, packed)?;
        if packed.is_some() { inherit_favorite = false; }
        let conditions=self.handcraft_conditions(index,&outputs,|i|input_conditions.get(i).copied())?;
        Some(Plan {
            recipe: index,
            effort: recipe.action.map(|a| (a.effort, a.name)),
            consume,
            kept,
            wear,
            sizes: recipe.sizes.clone(),
            outputs,
            conditions,
            inherit_favorite,
            inherit_hand: recipe.hand_source.map(|i|ids[i]),
            xp: recipe.xp.clone(),
            duration,
            dark: recipe.dark,
            walking: recipe.walking,
            open_and_eat: recipe.open_and_eat,
            announcement,
            cell_ejection: recipe.cell_ejection,
            unpack_box: recipe.unpack_box,
            unstack: recipe.unstack,
            jar_pack: recipe.fixed_pack == Some(FixedPack::Jars),
            open_jar: recipe.jar_lid.is_some(),
            empty_tray: recipe.empty_tray,
            sack: recipe.sack,
            spool: if recipe.sew { Some(*ids.last()?) } else { None },
            inherit_age: recipe.inherit_age,
            serve_beans: recipe.serve_beans,
            measured: if recipe.measured_recipe.is_some() { Some(*ids.last()?) } else { None },
            drink_case: recipe.drink_case,
            unseal: recipe.unseal,
            powder: recipe.powder,
            seed_pack: recipe.seed_pack,
            collect_seeds: recipe.collect_seeds,
            food_pack: recipe.food_pack,
            water_ration: recipe.water_ration,
            mystery: recipe.mystery.clone(),
            carton: recipe.carton,
        })
    }

    // Both the live plan and receipt reconstruction derive condition from
    // the same signed input line. A tool retained by the player can change
    // later, so only consumed inputs can be durable condition sources.
    pub(in crate::server::inventory) fn handcraft_conditions(
        &self,
        recipe: i32,
        products: &[u16],
        source: impl FnOnce(usize)->Option<(u8,u8)>,
    ) -> Option<Vec<u8>> {
        let rule=self.recipes.recipe(recipe)?;
        if let Some(lid) = rule.jar_lid {
            let [target, returned] = products else { return None; };
            if *returned != lid || !rule.opened.values().any(|id| id == target) { return None; }
            return Some(vec![self.loot_definition(*target)?.maximum, 9]);
        }
        let inherited=match rule.condition_source {
            Some(at)=>Some(source(at)?),
            None=>None,
        };
        products.iter().enumerate().map(|(i,&registry)| {
            let def=self.loot_definition(registry)?;
            let maximum=def.maximum;
            let Some((current,prior_max))=inherited else {return Some(maximum)};
            if prior_max==0 || current>prior_max {return None;}
            if rule.keep_output_condition.contains(&i) || def.tags.iter().any(|tag|tag=="base:dontinheritcondition") {
                return Some(maximum);
            }
            Some(if maximum==prior_max {current} else {
                (f32::from(maximum)*(f32::from(current)/f32::from(prior_max))) as u8
            })
        }).collect()
    }
    // Replay uses the recipe and immutable registries. Current character
    // knowledge, levels and later item locations are intentionally irrelevant.
    pub(in crate::server) fn validate_handcraft_with_kept(
        &self,
        recipe: i32,
        consumed: &[u16],
        kept: &[u16],
        produced: &[u16],
        packed: Option<u8>,
    ) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| {
            // ItemRecipe.testItem is the base-class item-acceptance
            // predicate; it is unconditionally true.
            crate::native_methods::migrated_0b44998aec28ddfbfe72()
                && r.cell_ejection.is_none() && r.table_action.is_none() && r.accepts_product(self, consumed, packed, produced)
                && r.matches_inputs(false, consumed)
                && r.matches_inputs(true, kept)
        })
    }

    pub(in crate::server::inventory) fn seed_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.collect_seeds || r.seed_pack.is_some())
    }

    // Live selection and restored receipts share the same whole-item rule.
    // A partially consumed, heated or frozen seed cannot refill a packet.
    pub(in crate::server::inventory) fn check_seed_input(
        &self, recipe: i32, position: usize, header: u8,
        state: &definitions::ItemState<'_>, meal: Option<Food>,
    ) -> Option<()> {
        let rule = self.recipes.recipe(recipe)?;
        if state.repaired != 0 || state.condition != state.definition.maximum || state.favorite
            || state.activated || state.flags & !0x0200_6001 != 0 || header & !0x45 != 0
            || state.flags & 1 != 0 && state.craft_counts.is_none() { return None; }
        if rule.collect_seeds {
            let raw = meal?;
            let sheaf = raw.feed_seed && state.definition.name.ends_with("SheafDried") && raw.planting_seed();
            if position != 0 || state.uses != state.definition.food?.uses() || !(raw.unserved() || sheaf)
                || raw.frozen || raw.stage() == 2
                || state.flags & 1 != 0 || raw.portion() != state.definition.food?.portion() { return None; }
        } else if !(rule.seed_pack?) || position == 5 {
            let book = state.book.as_ref()?;
            if state.uses != 1 || book.recipes != state.definition.literature()?.recipes
                || book.locked_by.is_some() || !book.notes.is_empty()
                || state.flags & 1 != 0 && position == 5 { return None; }
        } else if let Some(raw) = state.definition.food {
            let food = meal?;
            if !food.planting_seed() || food.portion() != raw.portion()
                || food.cooking_time != 0. || state.uses != raw.uses() { return None; }
        } else if state.uses != 1 || state.flags & 1 != 0 { return None; }
        Some(())
    }

    pub(in crate::server::inventory) fn cake_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.place_cake)
    }

    pub(in crate::server::inventory) fn sewing_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.sew)
    }

    pub(in crate::server::inventory) fn sack_recipe(&self, recipe: i32) -> Option<u16> {
        self.recipes.recipe(recipe)?.sack
    }

    pub(in crate::server::inventory) fn packet_recipe(&self, recipe: i32) -> Option<FoodPack> {
        self.recipes.recipe(recipe)?.food_pack
    }

    pub(in crate::server::inventory) fn jar_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.jar_lid.is_some())
    }

    pub(in crate::server::inventory) fn age_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.inherit_age)
    }

    pub(in crate::server::inventory) fn powder_recipe(&self, recipe: i32) -> Option<PowderMilk> {
        self.recipes.recipe(recipe)?.powder
    }

    pub(in crate::server::inventory) fn bottle_opening(&self, recipe: i32) -> Option<BottleOpening> {
        self.recipes.recipe(recipe)?.unseal
    }

    pub(in crate::server::inventory) fn drink_case(&self, recipe: i32) -> Option<DrinkCase> {
        self.recipes.recipe(recipe)?.drink_case
    }

    pub(in crate::server::inventory) fn measured_recipe(&self, recipe: i32) -> Option<MeasuredRecipe> {
        self.recipes.recipe(recipe)?.measured_recipe
    }

    pub(in crate::server::inventory) fn beans_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.serve_beans)
    }

    pub(in crate::server::inventory) fn tray_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.empty_tray)
    }

    pub(in crate::server::inventory) fn ration_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.water_ration)
    }

    pub(in crate::server::inventory) fn stamp_open_jar(
        &self, recipe: i32, from: u16, source: Food, group: &mut Vec<u8>,
    ) -> Option<Food> {
        let rule = self.recipes.recipe(recipe)?;
        rule.jar_lid?;
        let target = *rule.opened.get(&from)?;
        let sealed = self.loot_definition(from)?.food?;
        let data = group.get(8..)?;
        let state = self.describe(data)?;
        let image = state.food?;
        if group[..4] != 1u32.to_be_bytes() || group[4..8] != (data.len() as u32).to_be_bytes()
            || data[..2] != target.to_be_bytes() || !self.fresh_food_header(data, &state)?
            || state.condition != state.definition.maximum || !matches!(data[7], 0x40 | 0x41)
            || image.age != 0. || image.portion() != state.definition.food?.portion()
            || source.base != sealed.base || source.portion() != sealed.portion()
        { return None; }
        let food = image.inherit_jar(source)?;
        let mut output = group[..15].to_vec();
        output.push(if food.uses() == 1 { 0x40 } else { 0x41 });
        if food.uses() != 1 { output.extend(food.uses().to_be_bytes()); }
        output.extend(CRAFT_FLAGS.to_be_bytes());
        output.extend(Catalog::ingredients(self, &[from], None)?.0);
        food.encode(&mut output);
        let len = output.len() - 8;
        if len > 512 { return None; }
        output[4..8].copy_from_slice(&(len as u32).to_be_bytes());
        let decoded = self.describe(&output[8..])?;
        if decoded.food?.portion() != food.portion() || decoded.craft_counts().is_none() { return None; }
        *group = output;
        Some(food)
    }

    // Food without an initial wet cooldown has no timer field until
    // the ingredient table is inserted. Permit only the exact signed
    // factory prefix, leaving the already applied clock in the subclass.
    fn fresh_food_header(&self, data: &[u8], state: &definitions::ItemState<'_>) -> Option<bool> {
        let reg = u16::from_be_bytes(data.first_chunk::<2>()?.to_owned());
        let id = i32::from_be_bytes(data.get(3..7)?.try_into().ok()?);
        let (_, initial) = self.create_item(reg, id, Some(state.condition))?;
        let baseline = self.describe(&initial)?;
        Some(matches!(state.flags, 0x0200_0000 | 0x0200_2000)
            && data.get(..state.base_end)? == initial.get(..baseline.base_end)?)
    }

    pub(in crate::server::inventory) fn knit_recipe(&self, recipe: i32) -> bool {
        self.recipes.recipe(recipe).is_some_and(|r| r.knit)
    }

    // InheritColor writes both the RGBA header and the custom RGB field.
    // Ingredient counts precede the RGB and the zero wet timer follows it.
    pub(in crate::server::inventory) fn stamp_doily(
        &self, recipe: i32, yarn: &[u8], group: &mut Vec<u8>,
    ) -> Option<()> {
        if !self.knit_recipe(recipe) { return None; }
        let rgb = self.describe(yarn)?.yarn_tint(yarn)?;
        let (product, table, _) = self.recipes.knitted.as_ref()?;
        let raw = group.get(8..)?;
        let id = i32::from_be_bytes(raw.get(3..7)?.try_into().ok()?);
        if raw != self.create_item(*product, id, None)?.1 || raw.get(7) != Some(&0x40)
            || group[..4] != 1u32.to_be_bytes() || group[4..8] != (raw.len() as u32).to_be_bytes()
        { return None; }
        let mut out = group[..15].to_vec();
        let packed = rgb.map(|c| c.wrapping_sub(128));
        out.push(0x50);
        out.extend(packed);
        out.push(127);
        out.extend((CRAFT_FLAGS | 2048).to_be_bytes());
        out.extend_from_slice(table);
        out.extend(packed);
        out.extend([0; 4]);
        let length = out.len() - 8;
        out[4..8].copy_from_slice(&(length as u32).to_be_bytes());
        let state = self.describe(&out[8..])?;
        if state.custom_tint != Some(rgb) || state.craft_counts().is_none() { return None; }
        *group = out;
        Some(())
    }

    pub(in crate::server) fn stamp_handcraft(
        &self,
        recipe: i32,
        consumed: &[u16],
        group: &mut Vec<u8>,
    ) -> Option<()> {
        let data = group.get(8..)?;
        let registry = u16::from_be_bytes(data.first_chunk::<2>()?.to_owned());
        let id = i32::from_be_bytes(data.get(3..7)?.try_into().ok()?);
        let recipe = self.recipes.recipe(recipe)?;
        let mystery = !recipe.mystery.is_empty();
        if recipe.cell_ejection.is_some() || recipe.water_ration
            || !recipe.accepts_product(self, consumed, None, &[registry])
            || !recipe.matches_inputs(false, consumed)
            || group[..4] != 1u32.to_be_bytes()
            || group[4..8] != (data.len() as u32).to_be_bytes()
        {
            return None;
        }
        let packed = if recipe.pack_jars { Some(jar_mask(self, consumed)?) } else { None };
        let body = if mystery {
            let mut table = NO_LABEL.to_vec();
            table.extend([0; 4]);
            table
        } else {
            Catalog::ingredients(self, consumed, packed)?.0
        };
        let state = self.describe(data)?;
        if mystery || recipe.inherit_age || recipe.serve_beans || recipe.measured_recipe.is_some() || recipe.collect_seeds
            || !recipe.opened.is_empty() && !recipe.empty_tray {
            let food = state.food?;
            let valid_target = if recipe.inherit_age || recipe.serve_beans || recipe.measured_recipe.is_some() {
                self.recipes.two_ingredients(registry)
            } else if recipe.collect_seeds {
                (state.definition.name == "PoppySeed" || food.feed_seed) && food.planting_seed()
            } else { food.empty_tin };
            if !valid_target
                || food.portion() != state.definition.food?.portion()
                || state.condition != state.definition.maximum
                || !self.fresh_food_header(data, &state)?
                || !matches!(data[7], 0x40 | 0x41)
                || food.age != 0.
            {
                return None;
            }
        } else if data != self.create_item(registry, id, Some(state.condition))?.1
            || state.base_end != 12 + usize::from(state.condition!=state.definition.maximum)
            || data.len() != state.base_end && recipe.sack != Some(registry)
                && !(recipe.seed_pack == Some(true) && state.book.is_some())
            || !matches!(data[7],0x40|0x44)
        {
            return None;
        }
        let mut output = group[..8 + state.flags_at].to_vec();
        output.extend(CRAFT_FLAGS.to_be_bytes());
        output.extend_from_slice(&body);
        output.extend_from_slice(&data[state.base_end..]);
        let size = output.len() - 8;
        output[4..8].copy_from_slice(&(size as u32).to_be_bytes());
        let decoded = self.describe(&output[8..])?;
        if decoded.no_label != mystery || !mystery && decoded.craft_counts().is_none() { return None; }
        *group = output;
        Some(())
    }
}
