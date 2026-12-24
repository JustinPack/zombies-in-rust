//! v251 Food subclass. Script values initialize new items, not imported
//! portions. The latter have their own hunger and nutrition in the save.
use super::*;
// Generated from the stock non-alcoholic beverage definitions. The
// first four effect channels are percentages, mood is already points.
// Nutrients follow the order in the saved player image, all per litre.
#[derive(Clone, Copy)]
pub(in crate::server) struct Beverage {
    pub name: &'static str,
    color: &'static str,
    pub effects: [f32; 5],
    pub nutrients: [f32; 4],
}

const BEVERAGES: &[Beverage] = &[
    Beverage { name: "Water", color: "LightSkyBlue",
        effects: [0.0, 0.0, 0.0, -50.0, 0.0], nutrients: [0.0, 0.0, 0.0, 0.0] },
    Beverage { name: "CarbonatedWater", color: "LightSkyBlue",
        effects: [0.0, 0.0, 0.0, -50.0, 0.0], nutrients: [0.0, 0.0, 0.0, 0.0] },
    Beverage { name: "CowMilk", color: "White",
        effects: [0.0, -50.0, 0.0, -50.0, 0.0], nutrients: [615.0, 33.0, 22.0, 46.0] },
    Beverage { name: "AnimalMilk", color: "White",
        effects: [0.0, -50.0, 0.0, -50.0, 0.0], nutrients: [615.0, 33.0, 22.0, 46.0] },
    Beverage { name: "SheepMilk", color: "White",
        effects: [0.0, -50.0, 0.0, -50.0, 0.0], nutrients: [823.0, 23.0, 17.0, 23.0] },
    Beverage { name: "Cola", color: "Cola",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "ColaDiet", color: "Cola",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [0.0, 0.0, 0.0, 0.0] },
    Beverage { name: "GingerAle", color: "Ginger",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "MilkChocolate", color: "Sienna",
        effects: [0.0, -20.0, 0.0, -15.0, -20.0], nutrients: [615.0, 33.0, 22.0, 46.0] },
    Beverage { name: "SodaBlueberry", color: "DeepSkyBlue",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "SodaBubblegum", color: "LightPink",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "SodaPop", color: "Orange",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "SodaLime", color: "PaleGreen",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "SodaGrape", color: "Purple",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "SodaPineapple", color: "Yellow",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "SodaStrewberry", color: "LightCoral",
        effects: [-2.0, -12.0, 0.0, -30.0, -10.0], nutrients: [400.0, 0.0, 0.0, 104.0] },
    Beverage { name: "Coffee", color: "Sienna",
        effects: [-10.0, -10.0, -20.0, -30.0, -50.0], nutrients: [10.0, 1.0, 0.0, 0.0] },
    Beverage { name: "Tea", color: "SandyBrown",
        effects: [-5.0, -10.0, -20.0, -30.0, -50.0], nutrients: [10.0, 0.0, 0.0, 0.0] },
    Beverage { name: "Honey", color: "Khaki",
        effects: [0.0, -10.0, -20.0, -20.0, -50.0], nutrients: [400.0, 0.0, 0.0, 0.0] },
    Beverage { name: "JuiceApple", color: "Khaki",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [480.0, 0.0, 0.0, 120.0] },
    Beverage { name: "JuiceCranberry", color: "Grenadine",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [400.0, 0.0, 0.0, 100.0] },
    Beverage { name: "JuiceFruitpunch", color: "FruitPunch",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [400.0, 0.0, 0.0, 100.0] },
    Beverage { name: "JuiceGrape", color: "Purple",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [400.0, 0.0, 0.0, 120.0] },
    Beverage { name: "JuiceLemon", color: "PaleGreen",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [400.0, 0.0, 0.0, 120.0] },
    Beverage { name: "JuiceOrange", color: "Orange",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [400.0, 0.0, 0.0, 120.0] },
    Beverage { name: "JuiceTomato", color: "Tomato",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [420.0, 0.0, 0.0, 130.0] },
    Beverage { name: "SimpleSyrup", color: "Tomato",
        effects: [0.0, -10.0, -20.0, -30.0, -50.0], nutrients: [0.0, 0.0, 0.0, 0.0] },
];

impl Beverage {
    // Existing C54 slot assignments are durable. Keep BEVERAGES
    // append-only, including Water's reserved position at 208.
    pub(in crate::server::inventory) fn refill_slot(name: &str) -> Option<u8> {
        let index = BEVERAGES.iter().position(|row| row.name == name)?;
        208u8.checked_add(u8::try_from(index).ok()?)
    }

    pub(in crate::server) fn for_name(name: &str) -> Option<Self> {
        BEVERAGES.iter().find(|row| row.name == name).copied()
    }

    pub(in crate::server) fn script_rows(lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let rows = lua.create_table_with_capacity(BEVERAGES.len(), 0)?;
        for drink in BEVERAGES {
            let row = lua.create_table_with_capacity(0, 4)?;
            row.raw_set("name", drink.name)?;
            row.raw_set("color", drink.color)?;
            row.raw_set("effects", lua.create_sequence_from(drink.effects)?)?;
            row.raw_set("nutrients", lua.create_sequence_from(drink.nutrients)?)?;
            rows.raw_push(row)?;
        }
        Ok(rows)
    }
}
mod cooking;
mod temperature;
pub(super) mod wild;
pub(super) use cooking::Oven;
pub(super) use temperature::Climate;

pub(super) const FOOD: i32 = 2_000_000;
const NEVER: i32 = 1_000_000_000;
pub(super) const EMPTY_VESSEL_WEIGHT: u32 = 200;
#[derive(Clone, Copy)]
pub(super) enum HerbEffect {
    Pain(f32),
    Cold(i32),
    Infection(f32),
    Sickness(i32),
}
#[derive(Clone, Copy)]
pub(in crate::server) struct Food {
    pub age: f32,
    pub last: f32,
    pub fresh: i32,
    pub rotten: i32,
    pub base: f32,
    pub hunger: f32,
    pub thirst: f32,
    pub unhappy: f32,
    pub boredom: f32,
    pub stress: f32,
    pub fatigue: f32,
    pub endurance: f32,
    // Same order as Nutrition.save, without body weight.
    pub nutrients: [f32; 4],
    pub heat: f32,
    pub frozen_update: f32,
    pub thermal: bool,
    pub freezable: bool,
    pub good_frozen: bool,
    pub melt: Option<&'static str>,
    pub rgb: [u8; 3],
    pub freezing_time: f32,
    pub frozen: bool,
    pub eat_time: u32,
    pub utensils: u8,
    pub packaged: bool,
    pub drink: bool,
    pub pop: bool,
    pub canned: bool,
    pub opening_recipe: Option<&'static str>,
    pub empty_tin: bool,
    pub(super) empty_jar: bool,
    pub(super) copied_jar: bool,
    pub(super) copied_bake: bool,
    pub(super) serving: Option<(&'static str, u32, bool)>,
    pub(super) herb: Option<HerbEffect>,
    pub cookable: bool,
    pub dangerous_uncooked: bool,
    pub egg: bool,
    pub(super) wild: Option<wild::WildFood>,
    pub(super) script_power: u8,
    pub oven: bool,
    pub cooked: bool,
    pub burnt: bool,
    pub cooked_in_microwave: bool,
    pub last_cook_minute: i32,
    pub cooking_time: f32,
    pub good_hot: bool,
    pub bad_cold: bool,
    pub bad_in_microwave: bool,
    pub remove_unhappiness: bool,
    pub remove_negative: bool,
    pub minutes_to_cook: f32,
    pub minutes_to_burn: f32,
    pub cant_eat: bool,
    pub(super) feed_seed: bool,
    pub(super) byproduct: bool,
    pub(super) preserves: bool,
    pub(super) name_cake: bool,
    pub(super) prepared: bool,
    pub(in crate::server) bake_into: Option<&'static str>,
}
impl Default for Food {
    fn default() -> Self {
        Self {
            age: 0.,
            last: -1.,
            fresh: NEVER,
            rotten: NEVER,
            base: 0.,
            hunger: 0.,
            thirst: 0.,
            unhappy: 0.,
            boredom: 0.,
            stress: 0.,
            fatigue: 0.,
            endurance: 0.,
            nutrients: [0.; 4],
            heat: 1.,
            frozen_update: -1.,
            thermal: false,
            freezable: true,
            good_frozen: false,
            melt: None,
            rgb: [255; 3],
            freezing_time: 0.,
            frozen: false,
            eat_time: 0,
            utensils: 0,
            packaged: false,
            drink: false,
            pop: false,
            canned: false,
            opening_recipe: None,
            empty_tin: false,
            empty_jar: false,
            copied_jar: false,
            copied_bake: false,
            serving: None,
            herb: None,
            cookable: false,
            dangerous_uncooked: false,
            egg: false,
            wild: None,
            script_power: 0,
            oven: false,
            cooked: false,
            burnt: false,
            cooked_in_microwave: false,
            last_cook_minute: 0,
            cooking_time: 0.,
            good_hot: false,
            bad_cold: false,
            bad_in_microwave: false,
            remove_unhappiness: false,
            remove_negative: false,
            minutes_to_cook: 60.,
            minutes_to_burn: 120.,
            cant_eat: false,
            feed_seed: false,
            byproduct: false,
            preserves: false,
            name_cake: false,
            prepared: false,
            bake_into: None,
        }
    }
}
fn float(b: &mut &[u8]) -> Option<f32> {
    let n = f32::from_bits(stock::int(b)?);
    n.is_finite().then_some(n)
}
impl Food {
    fn jar_name(name: &str) -> bool {
        matches!(name, "CannedBellPepper" | "CannedBroccoli" | "CannedCabbage"
            | "CannedCarrots" | "CannedEggplant" | "CannedLeek" | "CannedPotato"
            | "CannedRedRadish" | "CannedTomato" | "CannedRoe")
    }
    // CraftRecipeData.copyFoodFromSplit copies the source nutrition and
    // scales age within its fresh, stale or rotten range. The opened roe
    // declaration has a different nominal serving from the sealed jar.
    pub(super) fn inherit_jar(mut self, from: Self) -> Option<Self> {
        if !self.empty_jar || self.cookable || !self.thermal || !from.preserves
            || from.frozen || !from.valid() || from.fresh <= 0 || from.rotten <= 0
            || from.base != from.hunger || from.cooked_in_microwave { return None; }
        self.copied_jar = true;
        self.copy_single_serving(from)
    }

    // InheritCooked scales elapsed minutes to the output script. Each
    // biscuit or cookie retains its own script nutrition. Muffins additionally
    // split the batch's current effects and inherit its temperature.
    pub(super) fn baked_serving(mut self, batch: Self) -> Option<Self> {
        if !batch.valid() || !batch.oven || !batch.cookable || !batch.cooked
            || batch.frozen || batch.burnt || batch.cooked_in_microwave || batch.stage() == 2
            || batch.last > self.last || self.age != 0. || !self.thermal || self.cookable
            || self.cant_eat || self.cooked || self.burnt
        { return None; }
            if self.base == -0.07 && batch.base == -0.3 && batch.baking_batch() {
                let scale = 1.0f32 / 6.;
                self.base = batch.base * scale;
                self.hunger = batch.hunger * scale;
                self.nutrients = batch.nutrients.map(|v| v * scale);
                self.unhappy = batch.effective_unhappy() * scale;
                self.boredom = batch.mood(batch.boredom) * scale;
                self.thirst = batch.effective_thirst() * scale;
                self.heat = batch.heat;
                if self.freezable {
                    self.freezing_time = batch.freezing_time;
                    self.frozen = batch.frozen;
                }
            } else if self.base != -0.05 || batch.base != -0.23 {
                return None;
            }
        self.copied_bake = true;
        self.cooked = true;
        self.cooking_time = self.minutes_to_cook * (batch.cooking_time / batch.minutes_to_cook);
        if self.rotten != NEVER && batch.age > 0. { self.copy_age(batch)?; }
        self.frozen_update = self.last;
        self.valid().then_some(self)
    }
    pub(super) fn served_beans(mut self, from: Self) -> Option<Self> {
        if self.serving != Some(("Base.Bowl", 500, false)) || !self.oven || !self.cookable
            || !from.valid() || !from.empty_tin || from.frozen || from.burnt || from.cooked_in_microwave
            || from.stage() == 2 || from.base != self.base || from.hunger != from.base
            || from.nutrients != self.nutrients || from.last > self.last
        { return None; }
        self.last_cook_minute = 0;
        self.cooked_in_microwave = false;
        self.copy_single_serving(from)
    }

    fn copy_single_serving(mut self, from: Self) -> Option<Self> {
        self.base = from.base;
        self.hunger = from.hunger;
        self.nutrients = from.nutrients;
        self.unhappy = from.unhappy;
        self.thirst = from.thirst;
        self.boredom = from.boredom;
        self.heat = from.heat;
        if self.freezable {
            self.freezing_time = from.freezing_time;
            self.frozen = from.frozen;
        }
        self.frozen_update = self.last;
        self.cooked = from.cooked && !from.burnt;
        self.burnt = from.burnt;
        let span = if from.burnt { from.minutes_to_burn } else { from.minutes_to_cook };
        let cooked = self.minutes_to_cook * (from.cooking_time / span);
        self.cooking_time = if from.burnt && cooked >= self.minutes_to_burn
            || self.cooked && cooked >= self.minutes_to_cook
            || !from.burnt && !self.cooked && cooked < self.minutes_to_cook
        { cooked } else { 0. };
        self.copy_age(from)?;
        self.valid().then_some(self)
    }
    // CraftRecipeData visits flagged ingredients in slot order, keeping the
    // first food on an age tie. A recipe may inherit age without freezing time.
    // InheritFoodAge on ScoopIceCream applies only to the tub. Neither
    // the cone nor the tub transfers its temperature or frozen flag.
    pub(super) fn scooped(mut self, source: Self) -> Option<Self> {
        if !self.thermal || self.age != 0. || self.melt != Some("Base.ConeIcecreamMelted")
            || source.melt != Some("Base.IcecreamMelted") || !source.thermal
            || source.stage() == 2 || !source.valid() || source.last > self.last { return None; }
        if source.age > 0. { self.copy_age(source)?; }
        self.frozen_update = self.last;
        self.valid().then_some(self)
    }

    pub(super) fn combined_age(mut self, pair: [Self; 2]) -> Option<Self> {
        if !self.thermal || self.age != 0. || self.empty_vessel().is_some()
            || pair.iter().any(|f| !f.thermal || !f.valid() || f.frozen || f.stage() == 2
                || f.cant_eat || f.base != f.hunger || f.last > self.last)
        { return None; }
        let mut oldest = 0.;
        for source in pair {
            if source.age > oldest {
                self.copy_age(source)?;
                oldest = source.age;
            }
        }
        self.frozen_update = self.last;
        self.valid().then_some(self)
    }

    pub(super) fn copy_age(&mut self, from: Self) -> Option<()> {
        if self.rotten == NEVER || from.age == 0. { return Some(()); }
        if from.fresh <= 0 || from.rotten <= 0 || self.fresh <= 0 || self.rotten <= 0 { return None; }
        let stale = from.age >= from.fresh as f32;
        self.age = if from.age >= from.rotten as f32 {
            let age = self.rotten as f32 * (from.age / from.rotten as f32);
            if age >= self.rotten as f32 { age } else { self.age }
        } else {
            let age = self.fresh as f32 * (from.age / from.fresh as f32);
            if (age >= self.fresh as f32) == stale { age } else { self.age }
        };
        Some(())
    }

    // The package callback splits a single pasta item into sixths and
    // keeps only one serving. Weight and condition remain those of its type.
    pub(super) fn macaroni_serving(mut self) -> Option<Self> {
        if !self.packaged || self.cookable || self.base != -0.6 || self.hunger != self.base
            || self.nutrients != [3360., 112., 16., 656.] { return None; }
        let scale = 1.0f32 / 6.;
        self.hunger *= scale;
        self.base *= scale;
        self.unhappy *= scale;
        self.thirst *= scale;
        self.boredom *= scale;
        for n in &mut self.nutrients { *n *= scale; }
        self.valid().then_some(self)
    }

    pub(super) fn open_jar_script(&self, name: &str) -> bool {
        let expiry = if name == "CannedRoe_Open" { (3, 5) } else { (2, 4) };
        name.strip_suffix("_Open").is_some_and(Self::jar_name)
            && (self.fresh, self.rotten) == expiry
            && !self.cant_eat && !self.canned && !self.preserves && !self.cookable
            && !self.empty_tin && self.opening_recipe.is_none() && self.wild.is_none()
    }
    pub(super) fn bakeware(name: &str) -> bool {
        matches!(name, "Base.BakingPan" | "Base.BakingTray" | "Base.MuffinTray" | "Base.RoastingPan")
    }
    pub(super) fn tray_script(name: &str) -> Option<(f32, i32)> {
        match name {
            "BakingTray_Muffin" | "BakingTray_Muffin_Recipe" => Some((-0.3, 10)),
            "Muffintray_Biscuit" => Some((-0.23, 5)),
            _ => None,
        }
    }
    // A batch may be heated or spoiled in its tray. The signed
    // script keeps CantEat set even after the first cook.
    pub(super) fn baking_batch(&self) -> bool {
        self.serving == Some(("Base.MuffinTray", 1000, false))
            && self.cant_eat && self.cookable && self.thermal && self.oven
            && !self.preserves && !self.canned && !self.dangerous_uncooked
            && !self.cooked_in_microwave && self.opening_recipe.is_none()
    }
    // Inedible harvests and unopened packages age like food.
    // The script supplies no negative hunger or serving action.
    pub(super) fn unserved_script(name: &str) -> Option<(i32, i32, bool)> {
        Some(match name {
            "SunflowerHead" => (10, 13, false),
            "Macandcheese" => (180, 365, true),
            "Frozen_ChickenNuggets" | "Frozen_FishFingers" | "Frozen_FrenchFries"
            | "Frozen_TatoDots" => (3, 5, false),
            "BunsHamburger" | "BunsHotdog" | "HotdogPack" => (3, 6, true),
            "Poppies" | "PoppyPods" | "Comfrey" | "Plantain" => (6, 10, false),
            "Flax" | "Hops" | "Tobacco" => (7, 14, false),
            "FlaxRippled" | "HopsDried" | "SunflowerHeadDried" | "PoppyPodsDried"
            | "ComfreyDried" | "PlantainDried" => (NEVER, NEVER, false),
            "CandyPackage" => (NEVER, NEVER, true),
            _ => return None,
        })
    }
    // Stock animal byproducts use the Food image for age and
    // freezing, even when the script omits the CantEat field.
    pub(super) fn animal_product(name: &str) -> Option<(u32, i32, i32, &'static str)> {
        Some(match name {
            "ChickenFeather" | "TurkeyFeather"
                => (1, NEVER, NEVER, "base:feather"),
            "Dung_Turkey" | "Dung_Chicken" | "Dung_Mouse"
            | "Dung_Rat"
                => (10, NEVER, NEVER, "base:iscompostable"),
            "Dung_Rabbit" | "Dung_Raccoon"
                => (100, NEVER, NEVER, "base:iscompostable"),
            "Chicken_Rooster_Head_Brown" | "Chicken_Rooster_Head_White"
                => (200, 5, 7, "base:animalhead"),
            "Chicken_Chick_Head" | "Chicken_Hen_Brown_Head" | "Chicken_Hen_White_Head"
                => (400, 5, 7, "base:animalhead"),
            "Raccoon_Kit_Head" | "Rabbit_Kitten_Head_Appalachian" | "Rabbit_Kitten_Head_CottonTail"
            | "Rabbit_Kitten_Head_Swamp"
                => (500, 5, 7, "base:animalhead"),
            "Dung_Deer" | "Dung_Sheep"
                => (500, NEVER, NEVER, "base:iscompostable"),
            "Dung_Pig"
                => (700, NEVER, NEVER, "base:iscompostable"),
            "Sheep_Lamb_Head_White" | "Sheep_Lamb_Head_Black" | "Pig_Piglet_Head_Pink"
            | "Pig_Piglet_Head_Black"
                => (800, 5, 7, "base:animalhead"),
            "Turkey_Hen_Head" | "Turkey_Gobbler_Head" | "Turkey_Poult_Head"
            | "Raccoon_Sow_Head" | "Raccoon_Boar_Head" | "Rabbit_Head_Appalachian"
            | "Rabbit_Head_CottonTail" | "Rabbit_Head_Swamp" | "Deer_Fawn_Head"
                => (1000, 5, 7, "base:animalhead"),
            "Dung_Cow"
                => (1000, NEVER, NEVER, "base:iscompostable"),
            "Calf_Head_Angus" | "Calf_Head_Simmental" | "Calf_Head_Holstein"
                => (1200, 5, 7, "base:animalhead"),
            "Sheep_Ewe_Head_White" | "Sheep_Ram_Head_White" | "Sheep_Ewe_Head_Black"
            | "Sheep_Ram_Head_Black"
                => (1300, 5, 7, "base:animalhead"),
            "Pig_Sow_Head_Pink" | "Pig_Boar_Head_Pink" | "Pig_Sow_Head_Black"
            | "Pig_Boar_Head_Black"
                => (1400, 5, 7, "base:animalhead"),
            "Deer_Doe_Head" | "Deer_Buck_Head"
                => (1500, 5, 7, "base:animalhead"),
            "Cow_Head_Angus" | "Bull_Head_Angus" | "Cow_Head_Simmental"
            | "Bull_Head_Simmental" | "Cow_Head_Holstein" | "Bull_Head_Holstein"
                => (2000, 5, 7, "base:animalhead"),
            _ => return None,
        })
    }
    pub(super) fn dung_script(name: &str) -> bool {
        matches!(Self::animal_product(name), Some((_, _, _, "base:iscompostable")))
    }
    // Dried seed crops and sheaves retain a food quantity for recipes and
    // feeding, while their scripts deny eating them directly.
    pub(super) fn feed_seed_hunger(name: &str) -> Option<f32> {
        Some(match name {
            "BarleySeed" | "RyeSeed" | "WheatSeed"
            | "BarleySheafDried" | "RyeSheafDried" | "WheatSheafDried" => -0.05,
            "CornSeed" => -0.04,
            "SoybeansSeed" | "GreenpeasSeed" => -0.01,
            _ => return None,
        })
    }
    pub(super) fn planting_seed(&self) -> bool {
        self.feed_seed == self.cant_eat && !self.canned && !self.preserves && !self.byproduct
            && !self.dangerous_uncooked && self.empty_vessel().is_none() && self.opening_recipe.is_none()
            && self.herb.is_none() && self.melt.is_none() && self.wild.is_none()
            && self.fresh == NEVER && self.rotten == NEVER && self.base < 0. && self.hunger == self.base
            && !self.burnt && !self.cooked && !self.frozen && !self.cooked_in_microwave
    }
    pub(super) fn unserved(&self) -> bool {
        (self.cant_eat || self.byproduct) && !self.canned && !self.preserves && !self.cookable
            && self.opening_recipe.is_none() && self.empty_vessel().is_none()
            && self.melt.is_none() && self.wild.is_none() && self.herb.is_none()
            && self.base == 0. && self.hunger == 0. && self.thirst == 0.
    }
    // These cans have no OpeningRecipe. Their contents cannot
    // supply an edible serving or an empty-vessel receipt.
    pub(super) fn unopened_can(&self) -> bool {
        self.canned && self.packaged && self.cant_eat && !self.cookable
            && self.opening_recipe.is_none() && self.empty_vessel().is_none()
            && self.base == 0. && self.hunger == 0. && self.thirst == 0.
            && self.fresh == NEVER && self.rotten == NEVER
    }
    // The stock game uses the food action for this one-use
    // effect. Its food record has no divisible nutrient portion.
    pub(super) fn whole_medicine(&self) -> bool {
        matches!(self.herb, Some(HerbEffect::Infection(power)) if power == 50.)
            && !self.freezable && !self.cookable && !self.cant_eat
            && !self.canned && !self.preserves && !self.byproduct
            && self.wild.is_none() && self.empty_vessel().is_none()
            && self.fresh == NEVER && self.rotten == NEVER
            && self.base == 0. && self.portion() == [0.; 11]
    }
    pub(super) fn herb_field(&mut self, name: &str, key: &str, value: &str) -> bool {
        let effect = match (name, key, value) {
            ("Antibiotics", "Medical", "true")
            | ("Antibiotics", "CustomContextMenu", "Take") => return true,
            ("Antibiotics", "ReduceInfectionPower", "50.0") => HerbEffect::Infection(50.),
            ("BlackSage" | "BlackSageDried", "painReduction", "7") => HerbEffect::Pain(7.),
            ("CommonMallow" | "CommonMallowDried", "fluReduction", "5") => HerbEffect::Cold(5),
            ("Marigold" | "MarigoldDried", "ReduceInfectionPower", "1.0") => HerbEffect::Infection(1.),
            ("LemonGrass", "FoodSicknessChange", "-12") => HerbEffect::Sickness(-12),
            ("GingerRoot", "FoodSicknessChange", "-1") => HerbEffect::Sickness(-1),
            _ => return false,
        };
        self.herb = Some(effect);
        true
    }
    pub(in crate::server) fn pain_reduction(&self) -> f32 {
        if let Some(HerbEffect::Pain(value)) = self.herb { value } else { 0. }
    }
    pub(in crate::server) fn flu_reduction(&self) -> i32 {
        if let Some(HerbEffect::Cold(value)) = self.herb { value } else { 0 }
    }
    pub(in crate::server) fn raw_food_sickness(&self) -> i32 {
        // Ginger is the only divisible serving here. Its signed
        // effect is -1, so any remaining share truncates to zero.
        match self.herb {
            Some(HerbEffect::Sickness(n)) if self.hunger == self.base => n,
            _ => 0,
        }
    }
    pub(in crate::server) fn food_sickness_change(&self) -> i32 {
        let raw = self.raw_food_sickness() as f32;
        let adjusted = if self.burnt {
            raw / 3.
        } else {
            match self.stage() {
                1 => raw / 1.3,
                2 => raw / 2.2,
                _ if self.cooked => raw * 1.3,
                _ => raw,
            }
        };
        adjusted as i32
    }
    pub(in crate::server) fn reduce_infection_power(&self) -> f32 {
        let Some(HerbEffect::Infection(power)) = self.herb else { return 0. };
        if self.burnt {
            (power / 3.).trunc()
        } else {
            match self.stage() {
                1 => (power / 1.3).trunc(),
                2 => (power / 2.2).trunc(),
                _ if self.cooked => power * 1.3,
                _ => power,
            }
        }
    }
    // Signed ReplaceOnUse pairs, empty mass in grams, and the
    // exact rice/pasta names whose first cook resets shelf life.
    pub(super) fn serving_vessel(name: &str) -> Option<(&'static str, u32, bool)> {
        Some(match name {
            "HotDrink" => ("Base.Mugl", 200, false),
            "HotDrinkTea" => ("Base.Teacup", 200, false),
            "HotDrinkTeaCeramic" => ("Base.CeramicTeacup", 200, false),
            "HotDrinkClay" => ("Base.ClayMug", 200, false),
            "HotDrinkSpiffo" => ("Base.MugSpiffo", 200, false),
            "HotDrinkWhite" => ("Base.MugWhite", 200, false),
            "HotDrinkTumbler" => ("Base.GlassTumbler", 200, false),
            "HotDrinkMetal" => ("Base.MetalCup", 500, false),
            "HotDrinkCopper" => ("Base.CopperCup", 500, false),
            "HotDrinkGold" => ("Base.GoldCup", 500, false),
            "HotDrinkSilver" => ("Base.SilverCup", 500, false),
            "BakingTray_Muffin" | "BakingTray_Muffin_Recipe" | "Muffintray_Biscuit" =>
                ("Base.MuffinTray", 1000, false),
            "PanFriedVegetables2" =>
                ("Base.RoastingPan", 1300, false),
            "CakePrep" | "CakeRaw" | "PiePrep" | "PieWholeRaw" | "PieWholeRawSweet" =>
                ("Base.BakingPan", 1000, false),
            "CookieChocolateChipDough" | "CookiesChocolateDough" | "CookiesOatmealDough"
            | "CookiesShortbreadDough" | "CookiesSugarDough" =>
                ("Base.BakingTray", 1000, false),
            "BeanBowl" | "CerealBowl" | "FruitSalad" | "NoodleSoup"
            | "Oatmeal" | "RamenBowl" | "Salad" | "SeedPasteBowl"
            | "SoupBowl" | "StewBowl" =>
                ("Base.Bowl", 500, false),
            "PastaBowl" | "RiceBowl" =>
                ("Base.Bowl", 500, true),
            "BucketOfSoup" | "BucketOfStew" =>
                ("Base.Bucket", 1000, false),
            "FruitSaladClay" | "PastaBowlClay" | "RiceBowlClay" | "SaladClay"
            | "SoupBowlClay" | "StewBowlClay" =>
                ("Base.ClayBowl", 500, false),
            "MayonnaiseFull" =>
                ("Base.MayonnaiseEmpty", 100, false),
            "PotOfSoup" | "PotOfSoupRecipe" | "PotOfStew" | "SugarBeetPulpPot"
            | "SugarBeetSugarPot" | "SugarBeetSyrupPot" | "WaterPotForgedPasta" =>
                ("Base.Pot", 1000, false),
            "PastaPot" | "RicePot" | "WaterPotPasta" | "WaterPotRice" =>
                ("Base.Pot", 1000, true),
            "PastaPotForged" | "PotForgedSoupRecipe" | "PotForgedStew" | "RicePotForged"
            | "WaterPotForgedRice" =>
                ("Base.PotForged", 1000, false),
            "RemouladeFull" =>
                ("Base.RemouladeEmpty", 100, false),
            _ => return None,
        })
    }
    fn reset_on_cook(&self) -> bool {
        self.serving.is_some_and(|(_, _, reset)| reset)
    }
    pub(super) fn sugar_pot(&self, syrup: bool) -> bool {
        self.thermal && !self.cookable && !self.canned && !self.cant_eat && !self.good_frozen
            && self.serving == Some(("Base.Pot", 1000, false))
            && self.base == -0.3 && self.hunger == self.base && self.bad_in_microwave
            && self.nutrients == [387., 0., 0., 100.]
            && if syrup {
                self.melt == Some("Base.SugarBeetSugarPot") && (self.fresh,self.rotten)==(1,2)
                    && self.unhappy == 30.
            } else {
                self.melt.is_none() && (self.fresh,self.rotten)==(NEVER,NEVER) && self.unhappy == 0.
            }
    }

    pub(super) fn hot_drink(&self) -> bool {
        self.drink && self.base == 0. && self.hunger == 0.
            && (-0.2..0.).contains(&self.thirst)
            && self.cookable && self.thermal && self.oven
            && !self.cant_eat && !self.canned && !self.dangerous_uncooked
            && self.serving.is_some() && self.opening_recipe.is_none()
    }
    pub(in crate::server) fn empty_vessel(&self) -> Option<&'static str> {
        if self.empty_tin {
            Some("Base.TinCanEmpty")
        } else if let Some((name, _, _)) = self.serving {
            Some(name)
        } else {
            self.empty_jar.then_some("Base.EmptyJar")
        }
    }
    pub(super) fn jar_script(&self, name: &str) -> bool {
        Self::jar_name(name)
            && self.thermal && self.oven && self.cookable && self.cant_eat
            && !self.canned && !self.dangerous_uncooked && self.melt.is_none()
            && self.opening_recipe.is_none() && self.wild.is_none()
            && (self.fresh, self.rotten) == (30, 60)
            && self.minutes_to_cook == 60. && self.minutes_to_burn == 120.
    }
    // Stock declarations grouped by their uncooked risk and by
    // the effect removed on cooking. The field parser still
    // rejects unsupported callbacks and replacement recipes.
    pub(super) fn insect_script(name: &str) -> Option<bool> {
        match name {
            "Millipede" | "Millipede2" => Some(true),
            "MonarchCaterpillar" | "SwallowtailCaterpillar" => Some(false),
            _ => None,
        }
    }
    pub(in crate::server) fn food_power(&self) -> u8 {
        self.script_power.max(self.wild_power())
    }
    pub(super) fn vermin_script(name: &str) -> bool {
        matches!(name, "Cockroach" | "Maggots" | "DeadMouse" | "DeadMouseSkinned"
            | "DeadMousePups" | "DeadMousePupsSkinned" | "DeadRat" | "DeadRatSkinned"
            | "DeadRatBaby" | "DeadRatBabySkinned" | "RatKing")
    }
    // Paired fish configuration indexed by the signed OnCreate
    // species. Values are maximum cm, maximum kg and hunger divisor.
    pub(super) fn fish_profile(name: &str) -> Option<(u16, f64, f64)> {
        Some(match name {
            "LargemouthBass" => (51, 2.8, 2.0),
            "SmallmouthBass" => (41, 2.3, 2.0),
            "SpottedBass" => (38, 1.8, 2.0),
            "StripedBass" => (76, 9.0, 4.0),
            "Walleye" => (80, 9.0, 4.0),
            "Sauger" => (45, 1.9, 2.0),
            "BlackCrappie" => (25, 1.0, 2.0),
            "WhiteCrappie" => (30, 1.0, 2.0),
            "Bluegill" => (20, 1.4, 2.0),
            "RedearSunfish" => (20, 1.4, 2.0),
            "GreenSunfish" => (20, 1.4, 2.0),
            "BlueCatfish" => (117, 32.0, 6.0),
            "ChannelCatfish" => (30, 2.3, 6.0),
            "FlatheadCatfish" => (140, 27.0, 6.0),
            "Muskellunge" => (101, 18.0, 6.0),
            "WhiteBass" => (38, 1.5, 2.0),
            "YellowPerch" => (30, 1.0, 2.0),
            "FreshwaterDrum" => (76, 4.5, 4.0),
            "AligatorGar" => (180, 45.0, 6.0),
            "Paddlefish" => (150, 27.0, 6.0),
            _ => return None,
        })
    }
    pub(super) fn stock_cookable(&self, name: &str) -> bool {
        if self.melt.is_some() || self.wild.is_some() || self.egg
            || self.empty_vessel().is_some() || self.cant_eat
        {
            return false;
        }
        if Self::vermin_script(name) {
            return !self.remove_negative
                && self.dangerous_uncooked == !matches!(name, "Cockroach" | "Maggots");
        }
        if self.script_power != 0 {
            return !self.remove_negative && Self::insect_script(name) == Some(self.dangerous_uncooked);
        }
        if let Some(target) = self.bake_into {
            return Self::baking_output(name) == Some(target)
                && !self.dangerous_uncooked && !self.remove_negative;
        }
        match (self.dangerous_uncooked, self.remove_negative) {
            (false, false) => matches!(name,
                "Acorn" | "AmericanLadyCaterpillar" | "BaguetteSandwich" | "BaloneySlice"
                | "BandedWoolyBearCaterpillar" | "ChickenNuggets" | "Cricket" | "FishFingers"
                | "FriedOnionRingsCraft" | "Grasshopper" | "HalloweenPumpkin" | "Ham"
                | "HamSlice" | "Hotdog_single" | "Mussels" | "Oysters"
                | "Pillbug" | "Popcorn" | "SalamiSlice" | "Sandwich"
                | "SawflyLarva" | "ShrimpFriedCraft" | "SilkMothCaterpillar" | "Smore"
                | "SquidCalamari" | "Termites" | "Worm"),
            (false, true) => matches!(name, "BreadDough" | "PizzaRecipe"),
            (true, false) => matches!(name,
                "BaitFish" | "Centipede" | "Centipede2" | "ChickenWhole"
                | "DeadBird" | "DeadRabbit" | "DeadSquirrel" | "Dough"
                | "FishFillet" | "Leech" | "Salmon" | "Slug"
                | "Slug2" | "Snail" | "Tadpole" | "TurkeyWhole"),
            (true, true) => false,
        }
    }
    pub(super) fn plain_cookable(&self, name: &str) -> bool {
        if self.remove_negative {
            return false;
        }
        if self.wild.is_some() {
            return self.herbalist_type() == Some("Mushroom") && !self.dangerous_uncooked;
        }
        if self.dangerous_uncooked {
            return self.melt.is_none()
                && self.egg == matches!(name, "Egg" | "TurkeyEgg" | "WildEggs")
                && matches!(
                    name,
                    "Egg"
                        | "TurkeyEgg"
                        | "WildEggs"
                        | "Bacon"
                        | "BaconRashers"
                        | "BaconBits"
                        | "Sausage"
                        | "TVDinner"
                        | "MeatPatty"
                        | "MincedMeat"
                        | "Chicken"
                        | "ChickenFillet"
                        | "ChickenWings"
                        | "TurkeyLegs"
                        | "TurkeyFillet"
                        | "TurkeyWings"
                        | "MuttonChop"
                        | "PorkChop"
                        | "Pork"
                        | "Beef"
                        | "Venison"
                        | "Steak"
                        | "FrogMeat"
                        | "Rabbitmeat"
                        | "Smallanimalmeat"
                        | "Smallbirdmeat"
                        | "Shrimp"
                        | "Crayfish"
                        | "Lobster"
                );
        }
        self.melt.is_none()
            && matches!(
                name,
                "Tomato"
                    | "Potato"
                    | "Cabbage"
                    | "PumpkinSeed"
                    | "BagelPlain"
                    | "BagelPoppy"
                    | "BagelSesame"
                    | "Avocado"
                    | "BellPepper"
                    | "Broccoli"
                    | "BrusselSprouts"
                    | "Carrots"
                    | "Cauliflower"
                    | "Corn"
                    | "Eggplant"
                    | "Garlic"
                    | "Greenpeas"
                    | "Kale"
                    | "Leek"
                    | "Onion"
                    | "PepperHabanero"
                    | "PepperJalapeno"
                    | "Pumpkin"
                    | "PumpkinSliced"
                    | "PumpkinSmashed"
                    | "Spinach"
                    | "Squash"
                    | "SugarBeet"
                    | "SweetPotato"
                    | "Turnip"
                    | "Zucchini"
                    | "MushroomsButton"
                    | "Tofu"
                    | "FrenchFries"
                    | "TatoDots"
                    | "TortillaChipsBaked"
                    | "Marshmallows"
                    | "CakeSlice"
                    | "Pie"
            )
    }
    // Reject scripts that introduce non-food components, transformations,
    // callback effects, poisoning or cooking state not handled by this codec.
    pub(super) fn field(&mut self, key: &str, value: &str) -> Option<()> {
        let number = || value.parse::<f32>().ok().filter(|n| n.is_finite());
        match key {
            "ItemType" if value == "base:food" => (),
            "HungerChange" => {
                self.base = number()? / 100.;
                self.hunger = self.base;
            }
            "ThirstChange" => self.thirst = number()? / 100.,
            "StressChange" => self.stress = number()? / 100.,
            "FatigueChange" | "fatigueChange" => self.fatigue = number()? / 100.,
            "EnduranceChange" | "enduranceChange" => self.endurance = number()? / 100.,
            "UnhappyChange" => self.unhappy = number()?,
            "BoredomChange" => self.boredom = number()?,
            "DaysFresh" => self.fresh = value.parse().ok()?,
            "DaysTotallyRotten" => self.rotten = value.parse().ok()?,
            "Calories" => self.nutrients[0] = number()?,
            "Proteins" => self.nutrients[1] = number()?,
            "Lipids" => self.nutrients[2] = number()?,
            "Carbohydrates" => self.nutrients[3] = number()?,
            "Eattime" | "EatTime" => self.eat_time = value.parse().ok()?,
            "EatType" => {
                self.pop = value == "popcan";
                self.utensils = match value {
                    "2handbowl" => 1,
                    "Can" | "Candrink" | "2hand" | "Plate" => 2,
                    _ => 0,
                };
            }
            "CustomContextMenu" if value == "Drink" => self.drink = true,
            "Packaged" => self.packaged = value.eq_ignore_ascii_case("true"),
            "CantBeFrozen" => self.freezable = !value.eq_ignore_ascii_case("true"),
            "ReplaceOnRotten" if self.thermal => {
                self.melt = Some(match value {
                    "Base.ConeIcecreamMelted" => "Base.ConeIcecreamMelted",
                    "Base.IcecreamMelted" => "Base.IcecreamMelted",
                    "Base.Creamocle_Melted" => "Base.Creamocle_Melted",
                    "Base.FudgeePop_Melted" => "Base.FudgeePop_Melted",
                    "Base.IcecreamSandwich_Melted" => "Base.IcecreamSandwich_Melted",
                    "Base.Popsicle_Melted" => "Base.Popsicle_Melted",
                    _ => return None,
                });
            }
            "ColorRed" if self.thermal => self.rgb[0] = value.parse().ok()?,
            "ColorGreen" if self.thermal => self.rgb[1] = value.parse().ok()?,
            "ColorBlue" if self.thermal => self.rgb[2] = value.parse().ok()?,
            "CannedFood" if value == "true" => self.canned = true,
            "OpeningRecipe" if self.canned => {
                self.opening_recipe = Some(match value {
                    "OpenCannedFood" => "OpenCannedFood",
                    "OpenCannedFood2" => "OpenCannedFood2",
                    _ => return None,
                })
            }
            "OnCooked" if self.oven && value == "RecipeCodeOnCooked.cannedFood" => {
                self.preserves = true
            }
            "CantEat" if (self.canned || self.preserves) && value == "true" => self.cant_eat = true,
            "ReplaceOnUse" if self.canned && value == "Base.TinCanEmpty" => self.empty_tin = true,
            "ReplaceOnUse" if value == "Base.EmptyJar" => self.empty_jar = true,
            "HerbalistType" if self.herbalist_type() == Some(value) => (),
            "OnEat" if self.wild.is_some() && value == "RecipeCodeOnEat.consumeWildFoodGeneric" => {
                ()
            }
            "IsCookable"
                if (self.canned || self.oven || self.wild.is_some()) && value == "true" =>
            {
                self.cookable = true
            }
            "DangerousUncooked" if self.oven && value == "true" => self.dangerous_uncooked = true,
            "MinutesToCook" if self.cookable || self.oven => self.minutes_to_cook = number()?,
            "MinutesToBurn" if self.cookable || self.oven => self.minutes_to_burn = number()?,
            "CookingSound" if self.cookable || self.oven => (),
            "RemoveNegativeEffectOnCooked" if self.oven && value == "true" => {
                self.remove_negative = true;
            }
            "RemoveUnhappinessWhenCooked" if self.cookable || self.oven => {
                self.remove_unhappiness = value.parse().ok()?;
            }
            "BadInMicrowave" => self.bad_in_microwave = value.eq_ignore_ascii_case("true"),
            "GoodHot" => self.good_hot = value.eq_ignore_ascii_case("true"),
            "BadCold" => self.bad_cold = value.eq_ignore_ascii_case("true"),
            "CantEat" | "IsCookable" | "DangerousUncooked"
                if value.eq_ignore_ascii_case("false") =>
            {
                ()
            }
            "Weight"
            | "Icon"
            | "WorldStaticModel"
            | "StaticModel"
            | "EvolvedRecipe"
            | "EvolvedRecipeName"
            | "FoodType"
            | "CustomEatSound"
            | "Spice"
            | "Tooltip"
            | "FishingLure"
            | "SoundMap"
            | "AnimalFeedType"
            | "SurvivalGear"
            | "DoubleClickRecipe"
            | "Researchablerecipes" => (),
            _ => return None,
        }
        Some(())
    }
    pub(super) fn packed_tint(&self) -> Option<[u8; 3]> {
        // The script sets the base RGB channels. The separate custom
        // color flag also carries alpha and is never set by this factory.
        (self.rgb != [255; 3]).then(|| {
            self.rgb
                .map(|v| ((f32::from(v) / 255. * 255. - 128.) as i8) as u8)
        })
    }
    pub(super) fn valid(&self) -> bool {
        let sealed = self.opening_recipe.is_some() || self.unopened_can();
        let serving = if sealed || self.whole_medicine() {
            self.base == 0. && self.hunger == 0. && self.fresh == NEVER && self.rotten == NEVER
        } else if self.feed_seed {
            self.cant_eat && !self.cookable && !self.byproduct && !self.canned && !self.preserves
                && self.base < 0. && self.base >= -0.05 && self.base == self.hunger
                && self.fresh == NEVER && self.rotten == NEVER
        } else if (self.cant_eat || self.byproduct) && !self.preserves && !self.baking_batch() {
            self.unserved()
        } else if self.base == 0. {
            self.hot_drink()
        } else {
            self.base < 0.
                && self.base >= -10.
                && self.hunger >= self.base - 0.00001
                && self.hunger < 0.
        };
        serving
            && (!self.canned || self.packaged && self.empty_tin != sealed)
            && (!self.cant_eat || self.feed_seed || sealed || self.preserves || self.unserved() || self.baking_batch())
            && (self.script_power == 0 || self.script_power == 1 && self.wild.is_none()
                && self.base == -0.01 && self.hunger == self.base && self.cookable)
            && (self.herb.is_none() || self.whole_medicine() || !self.cookable && !self.cant_eat
                && self.empty_vessel().is_none()
                && if matches!(self.herb, Some(HerbEffect::Sickness(-1))) {
                    self.base == -0.05 && self.hunger >= self.base
                } else {
                    self.base == -0.01 && self.hunger == self.base
                })
            && (!self.preserves || self.cant_eat && self.oven && self.cookable
                && !self.cooked_in_microwave && !self.canned)
            && (!self.dangerous_uncooked || self.oven && self.cookable && !self.canned)
            && (self.minutes_to_cook > 0. || self.prepared && self.minutes_to_cook == 0.)
            && self.minutes_to_burn > self.minutes_to_cook
            && (0..60).contains(&self.last_cook_minute)
            && (0.0..=1e9).contains(&self.cooking_time)
            && (self.cooking_time > 0. || self.last_cook_minute == 0)
            && (!self.copied_jar || self.empty_jar && !self.cookable && self.last_cook_minute == 0)
            && (!self.copied_bake || self.thermal && !self.cookable && self.cooked && !self.burnt
                && self.last_cook_minute == 0 && (self.base == -0.05 || self.base == -0.3 * (1.0 / 6.0))
                && !self.cooked_in_microwave)
            && (self.cooking_time == 0. || self.copied_jar || self.copied_bake || self.oven && self.cookable && !sealed)
            && (!self.burnt || self.cooking_time >= self.minutes_to_burn || self.copied_jar && self.cooking_time == 0.)
            && (!self.cooked
                || self.prepared && self.burnt
                || (self.minutes_to_cook..=self.minutes_to_burn).contains(&self.cooking_time))
            && (self.cooking_time <= self.minutes_to_cook || self.cooked || self.burnt)
            && (!self.cooked_in_microwave
                || self.bad_in_microwave && (self.cooked || self.burnt || self.prepared))
            && self.fresh >= 0
            && self.fresh <= self.rotten
            && self.rotten <= NEVER
            && (0.0..=1e9).contains(&self.age)
            && (-1.0..=2e8).contains(&self.last)
            && (-1.0..=2e8).contains(&self.frozen_update)
            && (0.0..=3.).contains(&self.heat)
            && (0.0..=100.).contains(&self.freezing_time)
            && (self.freezing_time == 0. || self.thermal && self.freezable)
            && (self.freezing_time != 0. || !self.frozen)
            && (self.freezing_time != 100. || self.frozen)
            && self.eat_time <= 3000
            && self.nutrients.iter().all(|n| (0.0..=100_000.).contains(n))
            && [self.thirst, self.fatigue, self.endurance, self.stress]
                .iter()
                .all(|n| n.abs() <= 10.)
            && self.unhappy.abs() <= 1000.
            && self.boredom.abs() <= 1000.
    }
    pub(super) fn decode(self, mut b: &[u8]) -> Option<Self> {
        let mut f = Self {
            age: float(&mut b)?,
            last: float(&mut b)?,
            thermal: self.thermal,
            freezable: self.freezable,
            good_frozen: self.good_frozen,
            melt: self.melt,
            rgb: self.rgb,
            eat_time: self.eat_time,
            utensils: self.utensils,
            packaged: self.packaged,
            drink: self.drink,
            pop: self.pop,
            canned: self.canned,
            opening_recipe: self.opening_recipe,
            empty_tin: self.empty_tin,
            empty_jar: self.empty_jar,
            copied_jar: self.copied_jar,
            copied_bake: self.copied_bake,
            serving: self.serving,
            herb: self.herb,
            cant_eat: self.cant_eat,
            feed_seed: self.feed_seed,
            byproduct: self.byproduct,
            preserves: self.preserves,
            name_cake: self.name_cake,
            prepared: self.prepared,
            bake_into: self.bake_into,
            cookable: self.cookable,
            dangerous_uncooked: self.dangerous_uncooked,
            egg: self.egg,
            wild: self.wild,
            script_power: self.script_power,
            oven: self.oven,
            good_hot: self.good_hot,
            bad_cold: self.bad_cold,
            bad_in_microwave: self.bad_in_microwave,
            remove_unhappiness: self.remove_unhappiness,
            remove_negative: self.remove_negative,
            minutes_to_cook: self.minutes_to_cook,
            minutes_to_burn: self.minutes_to_burn,
            ..Self::default()
        };
        let (&h, tail) = b.split_first()?;
        b = tail;
        if h & 0x80 != 0 {
            return None;
        }
        if h & 1 != 0 {
            for n in &mut f.nutrients {
                *n = float(&mut b)?;
            }
        }
        for (bit, v) in [
            (2, &mut f.hunger),
            (4, &mut f.base),
            (8, &mut f.unhappy),
            (16, &mut f.boredom),
            (32, &mut f.thirst),
        ] {
            if h & bit != 0 {
                *v = float(&mut b)?;
            }
        }
        let bits = if h & 64 != 0 { stock::int(&mut b)? } else { 0 };
        if bits
            & !(1
                | 2
                | 4
                | 8
                | 16
                | 32
                | 64
                | 128
                | 512
                | 2048
                | 4096
                | 8192
                | 16384
                | 32768
                | 262144
                | 524288
                | 1048576
                | 8388608
                | 16777216
                | 33554432
                | 268435456)
            != 0
            || bits & (2 | 4 | 8 | 16 | 8388608) != 0
                && !(self.copied_jar || self.copied_bake || self.oven && self.cookable)
            || bits & (262144 | 524288) != 0 && (!self.thermal || !self.freezable)
            || (bits & 32 != 0) != self.cookable
            || (bits & 64 != 0) != self.dangerous_uncooked
        {
            return None;
        }
        if bits & 1 != 0 {
            f.heat = float(&mut b)?;
        }
        if bits & 2 != 0 {
            f.last_cook_minute = i32::try_from(stock::int(&mut b)?).ok()?;
        }
        if bits & 4 != 0 {
            f.cooking_time = float(&mut b)?;
        }
        f.cooked = bits & 8 != 0;
        f.burnt = bits & 16 != 0;
        f.cooked_in_microwave = bits & 8388608 != 0;
        // Wild foods carry a paired detection byte. A declared
        // script effect has a power byte alone. Neither may be
        // synthesized or changed by a saved item image.
        let selected = self.wild_power() != 0;
        if (bits & 128 != 0) != selected || (bits & 512 != 0) != (self.food_power() != 0) {
            return None;
        }
        if selected {
            b = b.strip_prefix(&[self.detection_level() as u8])?;
        }
        if self.food_power() != 0 {
            b = b.strip_prefix(&[self.food_power()])?;
        }
        if bits & 2048 != 0 {
            f.fresh = i32::try_from(stock::int(&mut b)?).ok()?;
        }
        if bits & 4096 != 0 {
            f.rotten = i32::try_from(stock::int(&mut b)?).ok()?;
        }
        // The signed script and serving size determine the exact
        // effects. Age adjustment applies only at consumption.
        if (bits & 8192 != 0) != (self.pain_reduction() != 0.)
            || (bits & 16384 != 0) != (self.flu_reduction() != 0)
            || (bits & 32768 != 0) != (f.raw_food_sickness() != 0)
            || bits & 8192 != 0 && float(&mut b)? != self.pain_reduction()
            || bits & 16384 != 0 && stock::int(&mut b)? != self.flu_reduction() as u32
            || bits & 32768 != 0 && stock::int(&mut b)? != f.raw_food_sickness() as u32
        {
            return None;
        }
        if bits & 262144 != 0 {
            f.freezing_time = float(&mut b)?;
        }
        f.frozen = bits & 524288 != 0;
        f.frozen_update = if bits & 1048576 != 0 {
            float(&mut b)?
        } else {
            0.
        };
        if bits & 16777216 != 0 {
            f.fatigue = float(&mut b)?;
        }
        if bits & 33554432 != 0 {
            f.endurance = float(&mut b)?;
        }
        if bits & 268435456 != 0 {
            f.stress = float(&mut b)?;
        }
        let expiry = if f.preserves && (f.cooked || f.burnt) {
            (730, 1560)
        } else if f.reset_on_cook() && (f.cooked || f.burnt) && (f.fresh, f.rotten) == (1, 2) {
            // A direct picker setter keeps script expiry. Only the
            // minute update applies the short shelf life.
            (1, 2)
        } else {
            (self.fresh, self.rotten)
        };
        (b.is_empty()
            && f.valid()
            && (self.base != 0. || self.hot_drink() || f.portion() == self.portion())
            && f.base == self.base
            && (f.fresh, f.rotten) == expiry)
            .then_some(f)
    }
    pub(super) fn encode(&self, b: &mut Vec<u8>) {
        b.extend(self.age.to_be_bytes());
        b.extend(self.last.to_be_bytes());
        let at = b.len();
        b.push(0);
        if self.nutrients.iter().any(|v| *v != 0.) {
            b[at] |= 1;
            for n in self.nutrients {
                b.extend(n.to_be_bytes());
            }
        }
        for (flag, n) in [
            (2, self.hunger),
            (4, self.base),
            (8, self.unhappy),
            (16, self.boredom),
            (32, self.thirst),
        ] {
            if n != 0. {
                b[at] |= flag;
                b.extend(n.to_be_bytes());
            }
        }
        let pos = b.len();
        b.extend([0; 4]);
        let mut bits = 32 * u32::from(self.cookable) | 64 * u32::from(self.dangerous_uncooked);
        if self.heat != 1. {
            bits |= 1;
            b.extend(self.heat.to_be_bytes());
        }
        if self.last_cook_minute != 0 {
            bits |= 2;
            b.extend(self.last_cook_minute.to_be_bytes());
        }
        if self.cooking_time != 0. {
            bits |= 4;
            b.extend(self.cooking_time.to_be_bytes());
        }
        bits |= u32::from(self.cooked) * 8
            | u32::from(self.burnt) * 16
            | u32::from(self.cooked_in_microwave) * 8388608;
        if self.wild_power() != 0 {
            bits |= 128;
            b.push(self.detection_level() as u8);
        }
        if self.food_power() != 0 {
            bits |= 512;
            b.push(self.food_power());
        }
        for (bit, n) in [(2048, self.fresh), (4096, self.rotten)] {
            if n != NEVER {
                bits |= bit;
                b.extend(n.to_be_bytes());
            }
        }
        if self.pain_reduction() != 0. {
            bits |= 8192;
            b.extend(self.pain_reduction().to_be_bytes());
        }
        if self.flu_reduction() != 0 {
            bits |= 16384;
            b.extend(self.flu_reduction().to_be_bytes());
        }
        if self.raw_food_sickness() != 0 {
            bits |= 32768;
            b.extend(self.raw_food_sickness().to_be_bytes());
        }
        if self.frozen {
            bits |= 524288;
        }
        for (bit, n) in [
            (262144, self.freezing_time),
            (1048576, self.frozen_update),
            (16777216, self.fatigue),
            (33554432, self.endurance),
            (268435456, self.stress),
        ] {
            if n != 0. {
                bits |= bit;
                b.extend(n.to_be_bytes());
            }
        }
        if bits == 0 {
            b.truncate(pos);
        } else {
            b[at] |= 64;
            b[pos..pos + 4].copy_from_slice(&bits.to_be_bytes());
        }
    }
    pub(in crate::server) fn aged(mut self, clock: &clock::Clock) -> Self {
        if self.thermal {
            return self.advance(clock, None, &[]);
        }
        let (start, now, speed) = clock.food_time();
        let last = if self.last < 0. {
            start
        } else {
            self.last.min(now)
        };
        self.age = (f64::from(self.age) + f64::from(now - last) * f64::from(speed) / 24.) as f32;
        self.last = now;
        self
    }
    pub(in crate::server) fn stage(&self) -> u8 {
        if self.age >= self.rotten as f32 {
            2
        } else if self.age >= self.fresh as f32 {
            1
        } else {
            0
        }
    }
    pub(in crate::server) fn effective_hunger(&self) -> f32 {
        if self.hunger == 0. { return self.hunger; }
        if self.cooked { return self.hunger * 1.3; }
        let divisor = if self.burnt {
            3.
        } else {
            match self.stage() {
                0 => return self.hunger,
                1 => 1.3,
                _ => 2.2,
            }
        };
        (self.hunger.abs() / divisor).max(0.01).copysign(self.hunger)
    }
    pub(in crate::server) fn effective_endurance(&self) -> f32 {
        if self.burnt {
            self.endurance / 3.
        } else if self.stage() == 1 {
            self.endurance / 2.
        } else if self.cooked {
            self.endurance * 2.
        } else {
            self.endurance
        }
    }
    pub(in crate::server) fn effective_thirst(&self) -> f32 {
        if self.burnt {
            self.thirst / 5.
        } else if self.cooked {
            self.thirst / 2.
        } else {
            self.thirst
        }
    }
    pub(super) fn uses(&self) -> i32 {
        if self.base == 0. {
            return 1;
        }
        (self.hunger * 100.).abs() as i32
    }
    pub(in crate::server) fn effective_stress(&self) -> f32 {
        if self.burnt {
            self.stress / 4.
        } else if self.cooked && self.stage() == 0 {
            self.stress * 1.3
        } else {
            self.stress / [1., 1.3, 2.][self.stage() as usize]
        }
    }
    pub(in crate::server) fn mood(&self, n: f32) -> f32 {
        let frozen = if self.frozen && !self.good_frozen {
            30.
        } else {
            0.
        };
        let burnt = if self.burnt { 20. } else { 0. };
        n + frozen + burnt + 10. * f32::from(self.stage())
    }
    pub(in crate::server) fn effective_unhappy(&self) -> f32 {
        let value = self.mood(self.unhappy);
        if self.cookable && self.cooked && self.bad_cold && self.heat < 1.3 {
            value + 2.
        } else if self.cookable && self.cooked && self.good_hot && self.heat > 1.3 {
            value - 2.
        } else {
            value
        }
    }
    pub(super) fn mass(&self, base: u32) -> u32 {
        if self.base == 0. && !self.hot_drink() {
            return base;
        }
        if let Some((_, tare, _)) = self.serving {
            // A serving can have a lower script weight than its
            // empty bowl. Interpolate without saturating the delta.
            let used = if self.base == 0. {
                (self.effective_thirst() * 100. / -20.).clamp(0., 1.)
            } else {
                (self.hunger / self.base).clamp(0., 1.)
            };
            return ((base as f32 - tare as f32) * used + tare as f32).round() as u32;
        }
        let tare = if self.empty_vessel().is_some() { EMPTY_VESSEL_WEIGHT } else { 0 };
        tare + (base.saturating_sub(tare) as f32 * (self.hunger / self.base).clamp(0., 1.)).round()
            as u32
    }
    pub(super) fn duration(&self, requested: f32, utensil: bool) -> u64 {
        if self.pop {
            return 3200;
        }
        if self.eat_time != 0 {
            return u64::from(self.eat_time) * 20;
        }
        let hunger = (self.base * requested * 100.).abs();
        let mut loops = if hunger >= 80. {
            3
        } else if hunger >= 30. {
            2
        } else {
            1
        };
        if utensil && loops > 1 {
            loops -= 1;
        }
        let mut quantity = hunger;
        let ticks = if self.drink {
            quantity = (self.thirst * requested * 100.).abs();
            if quantity >= 6. {
                loops = 3;
            } else if quantity >= 3. {
                loops = 2;
            }
            171
        } else {
            232
        };
        if quantity == 0. {
            9200
        } else {
            ticks * loops * 20
        }
    }
    pub(super) fn fraction(&self, requested: f32) -> f32 {
        // A partial request cannot be represented in C28 for a
        // zero-hunger, zero-thirst item. Never divide 0 by 0 or
        // publish an effect without retiring the item with it.
        if self.whole_medicine() {
            return if requested == 1. { 1. } else { 0. };
        }
        if self.hot_drink() {
            let share = requested.clamp(0., 1.);
            // Unlike hunger portions, a drink request is a
            // fraction of what remains in this cup.
            return if self.effective_thirst() * (1. - share) > -0.01 { 1. } else { share };
        }
        let fraction = (self.base * requested / self.hunger).clamp(0., 1.);
        if self.hunger * (1. - fraction) > -0.01 {
            1.
        } else {
            fraction
        }
    }
    pub(super) fn portion(&self) -> [f32; 11] {
        let [calories, proteins, lipids, carbs] = self.nutrients;
        // C28 slot zero is the quantity and zero denotes final
        // consumption. Keep hunger first for every older record.
        let (quantity, other) = if self.hot_drink() {
            (self.thirst, self.hunger)
        } else {
            (self.hunger, self.thirst)
        };
        [
            quantity,
            other,
            self.unhappy,
            self.boredom,
            self.stress,
            self.fatigue,
            self.endurance,
            calories,
            proteins,
            lipids,
            carbs,
        ]
    }
    // ItemUser requests an integral number of uses. Food.setCurrentUses
    // first divides that difference by 100, then scales each effect in
    // binary32. Only the integer use count decides when to discard the box.
    pub(super) fn measured_remainder(self, uses: i32) -> Option<Option<Self>> {
        if uses <= 0 || self.uses() < uses || self.base >= 0. || self.hot_drink()
            || self.script_power != 0 || self.herb.is_some() || !self.valid() { return None; }
        let factor = 1. - (uses as f32 / 100. / self.hunger).abs();
        if (self.hunger * factor * 100.).abs() < 1. { return Some(None); }
        let remaining = self.with_portion(self.portion().map(|v| v * factor), 1)?;
        (remaining.uses() > 0 && remaining.uses() < self.uses()).then_some(Some(remaining))
    }
    pub(super) fn with_portion(mut self, mut values: [f32; 11], steps: i64) -> Option<Self> {
        if self.base == 0. && !self.hot_drink()
            || self.script_power != 0
            || !matches!(self.herb, None | Some(HerbEffect::Sickness(-1)))
        {
            return None;
        }
        let ratio = values[0] / self.portion()[0];
        // Each serving multiplies each component separately in binary32.
        // Recovery compares against the origin, not the preceding serving.
        // Allow accumulated rounding but never a sign flip or a gain.
        let tolerance = (steps as f32 + 2.) * (2. * f32::EPSILON);
        if !(1..=16384).contains(&steps)
            || !(0.0..1.0).contains(&ratio)
            || self.portion().into_iter().zip(values).any(|(old, new)| {
                !new.is_finite()
                    || new.abs() > old.abs()
                    || old * new < 0.
                    || (new - old * ratio).abs() > tolerance * old.abs().max(1.)
            })
        {
            return None;
        }
        if self.hot_drink() {
            values.swap(0, 1);
        }
        [
            self.hunger,
            self.thirst,
            self.unhappy,
            self.boredom,
            self.stress,
            self.fatigue,
            self.endurance,
        ] = values[..7].try_into().ok()?;
        self.nutrients = values[7..].try_into().ok()?;
        self.valid().then_some(self)
    }
}
