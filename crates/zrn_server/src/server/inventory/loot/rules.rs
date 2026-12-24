//! Sandbox values are read from the authenticated world, not from the player
//! requesting a container or from an unrelated server's runtime configuration.
use super::*;
use std::collections::HashSet;

// ContainerType resources normalize Base identifiers to lower-case, while
// the actual Lua distribution keys retain their original case.
pub(super) fn allows_generic(kind: &str) -> bool {
    let id = kind.to_ascii_lowercase();
    !matches!(
        id.strip_prefix("base:").unwrap_or(&id),
        "barbecue"
            | "barbecuepropane"
            | "bin"
            | "brazier"
            | "campfire"
            | "cashregister"
            | "clothingdryer"
            | "clothingdryerbasic"
            | "clothingrack"
            | "clothingwasher"
            | "coffeemaker"
            | "coffin"
            | "composter"
            | "dishwasher"
            | "doghouse"
            | "dumpster"
            | "fireplace"
            | "freezer"
            | "fridge"
            | "icecream"
            | "logs"
            | "mannequin"
            | "medicine"
            | "microwave"
            | "newspaper_dispatch"
            | "newspaper_herald"
            | "newspaper_knews"
            | "newspaper_times"
            | "plankstash"
            | "postbox"
            | "shelter"
            | "stonefurnace"
            | "stove"
            | "survivorcrate"
            | "tent"
            | "toaster"
            | "trough"
            | "vendinggt"
            | "vendingpop"
            | "vendingsnack"
            | "woodstove"
    )
}

#[derive(Clone, Default)]
pub(in crate::server::inventory) struct Attributes {
    medical: bool,
    mechanics: bool,
    survival: bool,
    pub(super) obsolete: bool,
    spice: bool,
    clothing_extra: Option<String>,
    clothing_options: Option<String>,
    clothing_submenu: Option<String>,
    count: Option<u16>,
    unsupported: bool,
    pub(in crate::server::inventory) recipe_magazine: bool,
    pub(in crate::server::inventory) newspaper: bool,
    pub(in crate::server::inventory) publication: Option<&'static str>,
    pub(in crate::server::inventory) book_subjects: Option<String>,
    pub(in crate::server::inventory) magazine_subjects: Option<String>,
}
impl Attributes {
    pub(in crate::server::inventory) fn capture(&mut self, key: &str, value: &str) {
        let yes = value.eq_ignore_ascii_case("true");
        match key {
            "Medical" => self.medical = yes,
            "MechanicsItem" => self.mechanics = yes,
            "SurvivalGear" => self.survival = yes,
            "Spice" => self.spice = yes,
            "book_subject" => self.book_subjects = Some(value.to_owned()),
            "magazine_subject" => self.magazine_subjects = Some(value.to_owned()),
            key if key.eq_ignore_ascii_case("ClothingItemExtra") => self.clothing_extra = Some(value.to_owned()),
            key if key.eq_ignore_ascii_case("ClothingItemExtraOption") => self.clothing_options = Some(value.to_owned()),
            key if key.eq_ignore_ascii_case("ClothingExtraSubmenu") => self.clothing_submenu = Some(value.to_owned()),
            key if key.eq_ignore_ascii_case("Obsolete") => self.obsolete = yes,
            "count" | "Count" => self.count = Some(value.parse().unwrap_or(0)),
            "OnCreate" if value == "ItemCodeOnCreate.onCreateRecipeMagazine" => {
                self.recipe_magazine = true;
            }
            "OnCreate" => {
                const PAPERS: [&str; 5] = [
                    "onCreateRecentNewspaper", "onCreateDispatchNewNewspaper",
                    "onCreateHeraldNewNewspaper", "onCreateKnewsNewNewspaper",
                    "onCreateTimesNewNewspaper",
                ];
                let callback = value.strip_prefix("ItemCodeOnCreate.");
                if let Some(paper) = PAPERS.into_iter().find(|s| Some(*s) == callback) {
                    self.newspaper = true;
                    self.publication = Some(paper);
                    return;
                }
                self.unsupported = true;
                self.publication = match callback {
                    Some("onCreateDoodle") => Some("onCreateDoodle"),
                    Some("onCreateDoodleKids") => Some("onCreateDoodleKids"),
                    Some("onCreateOldNewspaper") => Some("onCreateOldNewspaper"),
                    Some("onCreateBrochure") => Some("onCreateBrochure"),
                    Some("onCreateFlier") => Some("onCreateFlier"),
                    Some("onCreateFlierNolan") => Some("onCreateFlierNolan"),
                    Some("onCreatePhoto") => Some("onCreatePhoto"),
                    Some("onCreateSecretPhoto") => Some("onCreateSecretPhoto"),
                    Some("onCreateVeryOldPhoto") => Some("onCreateVeryOldPhoto"),
                    Some("onCreateRacyPhoto") => Some("onCreateRacyPhoto"),
                    Some("onCreatePostcard") => Some("onCreatePostcard"),
                    Some("onCreateGenericMail") => Some("onCreateGenericMail"),
                    Some("onCreateLetterHandwritten") => Some("onCreateLetterHandwritten"),
                    Some("onCreateDogTagPet") => Some("onCreateDogTagPet"),
                    Some("onCreateSnowGlobe") => Some("onCreateSnowGlobe"),
                    Some("scratchTicketWinner") => Some("scratchTicketWinner"),
                    Some("onCreatePaperwork") => Some("onCreatePaperwork"),
                    Some("onCreateStockCertificate") => Some("onCreateStockCertificate"),
                    Some("onCreateHottieZ") => Some("onCreateHottieZ"),
                    Some("onCreateIDCard") => Some("onCreateIDCard"),
                    Some("onCreateIDCardMale") => Some("onCreateIDCardMale"),
                    Some("onCreateIDCardFemale") => Some("onCreateIDCardFemale"),
                    Some("onCreateBusinessCard") => Some("onCreateBusinessCard"),
                    Some("onCreateBusinessCardNolan") => Some("onCreateBusinessCardNolan"),
                    Some("onCreateRecipeClipping") => Some("onCreateRecipeClipping"),
                    Some("onCreateArmorSchematic") => Some("onCreateArmorSchematic"),
                    Some("onCreateBlacksmithToolsSchematic") => Some("onCreateBlacksmithToolsSchematic"),
                    Some("onCreateExplosivesSchematic") => Some("onCreateExplosivesSchematic"),
                    Some("onCreateMeleeWeaponSchematic") => Some("onCreateMeleeWeaponSchematic"),
                    Some("onCreateSurvivalSchematic") => Some("onCreateSurvivalSchematic"),
                    Some("onCreateCookwareSchematic") => Some("onCreateCookwareSchematic"),
                    Some("onCreateSewingPattern") => Some("onCreateSewingPattern"),
                    Some("onCreateSubjectBook") => Some("onCreateSubjectBook"),
                    Some("onCreateSubjectMagazine") => Some("onCreateSubjectMagazine"),
                    Some("onCreateComicBook") => Some("onCreateComicBook"),
                    Some("onCreateComicBookRetail") => Some("onCreateComicBookRetail"),
                    Some("onCreateTVMagazine") => Some("onCreateTVMagazine"),
                    Some("onCreateCatalogue") => Some("onCreateCatalogue"),
                    Some("onCreateRpgManual") => Some("onCreateRpgManual"),
                    _ => None,
                };
            }
            "SpawnWith" | "ItemConfig" | "RecordedMediaCat" => self.unsupported = true,
            _ => (),
        }
    }
}
impl definitions::Definition {
    pub(super) fn tagged(&self, tag: &str) -> bool {
        self.tags.iter().any(|s| s == tag)
    }
    pub(in crate::server) fn food_spice(&self) -> bool {
        // Item.isSpice has a broader type test. The Food
        // constructor copies just the declared Spice flag.
        self.food.is_some() && self.loot.spice
    }
    // Keep predicates independent: more than one may match a single item.
    fn memento_loot(&self) -> bool {
        self.tagged("base:ismemento") || self.category == "Memento"
    }
    fn medical_loot(&self) -> bool {
        self.loot.medical || matches!(self.category.as_str(), "FirstAid" | "FirstAidWeapon")
    }
    fn mechanics_loot(&self) -> bool {
        self.loot.mechanics
            || matches!(
                self.category.as_str(),
                "VehicleMaintenance" | "VehicleMaintenanceWeapon"
            )
    }
    fn material_loot(&self) -> bool {
        matches!(self.category.as_str(), "Material" | "MaterialWeapon")
    }
    fn farming_loot(&self) -> bool {
        self.tagged("base:farmingloot")
            || matches!(self.category.as_str(), "Gardening" | "GardeningWeapon")
    }
    fn tool_loot(&self) -> bool {
        matches!(self.category.as_str(), "Tool" | "ToolWeapon")
    }
    fn cookware_loot(&self) -> bool {
        matches!(self.category.as_str(), "Cooking" | "CookingWeapon")
    }
    fn survival_loot(&self) -> bool {
        self.loot.survival
            || matches!(
                self.category.as_str(),
                "Fishing" | "FishingWeapon" | "Trapping" | "Camping" | "FireSource"
            )
    }
    // ItemPickerJava checks these in order. Display category alone is not
    // sufficient: script booleans, tags and subclass all participate.
    fn loot_type(&self) -> &'static str {
        let c = self.category.as_str();
        if self.name == "Generator" || self.tagged("base:generator") {
            "GeneratorSpawning"
        } else if self.memento_loot() {
            "MementoLootNew"
        } else if self.medical_loot() {
            "MedicalLootNew"
        } else if self.mechanics_loot() {
            "MechanicsLootNew"
        } else if self.material_loot() {
            "MaterialLootNew"
        } else if self.farming_loot() {
            "FarmingLootNew"
        } else if self.tool_loot() {
            "ToolLootNew"
        } else if self.cookware_loot() {
            "CookwareLootNew"
        } else if self.survival_loot() {
            "SurvivalGearsLootNew"
        } else if self
            .food
            .is_some_and(|f| !f.canned && f.fresh != 1_000_000_000)
        {
            "FoodLootNew"
        } else if self.food.is_some() || c == "Food" {
            "CannedFoodLootNew"
        } else if self.family == "key" || self.tagged("base:keyring") {
            "KeyLootNew"
        } else if self.bag.is_some() || c == "Bag" {
            "ContainerLootNew"
        } else if c == "SkillBook" {
            "SkillBookLoot"
        } else if c == "RecipeResource" {
            "RecipeResourceLoot"
        } else if self.family == "literature" {
            "LiteratureLootNew"
        } else if self.family == "clothing" {
            "ClothingLootNew"
        } else if self.media_category.is_some() {
            "MediaLootNew"
        } else {
            "OtherLootNew"
        }
    }
    fn ignore_density(&self) -> bool {
        self.food.is_some() || self.tagged("base:ignorezombiedensity") || self.memento_loot()
    }

    pub(in crate::server::inventory) fn loot_fields(&self, fields: &mlua::Table) -> mlua::Result<()> {
        if self.loot.book_subjects.is_some() {
            fields.raw_set("bookSubjects", self.loot.book_subjects.as_deref())?;
        }
        if self.loot.magazine_subjects.is_some() {
            fields.raw_set("magazineSubjects", self.loot.magazine_subjects.as_deref())?;
        }
        if matches!(self.family, "literature" | "normal") && self.loot.publication.is_some() {
            fields.raw_set("publication", self.loot.publication)?;
        }
        // The selected group is ordered. The individual predicates
        // stay independent when an item qualifies for several.
        fields.raw_set("getLootType", loot_label(self.loot_type()))?;
        if let Some(extra) = &self.loot.clothing_extra {
            fields.raw_set("clothingExtra", extra.as_str())?;
        }
        if let Some(options) = &self.loot.clothing_options {
            fields.raw_set("clothingOptions", options.as_str())?;
        }
        if let Some(submenu) = &self.loot.clothing_submenu {
            fields.raw_set("clothingExtraSubmenu", submenu.as_str())?;
        }
        for (getter, flag) in [
            ("getObsolete", self.loot.obsolete),
            ("isSpice", self.food.is_some() || self.drain.is_some() && self.loot.spice),
            ("isMementoLoot", self.memento_loot()),
            ("isCookwareLoot", self.cookware_loot()),
            ("isMaterialLoot", self.material_loot()),
            ("isFarmingLoot", self.farming_loot()),
            ("isToolLoot", self.tool_loot()),
            ("isSurvivalGearLoot", self.survival_loot()),
            ("isMedicalLoot", self.medical_loot()),
            ("isMechanicsLoot", self.mechanics_loot()),
            ("ignoreZombieDensity", self.ignore_density()),
        ] {
            if flag {
                fields.raw_set(getter, true)?;
            }
        }
        Ok(())
    }
}

fn loot_label(key: &str) -> &str {
    if key == "GeneratorSpawning" {
        return "Generator";
    }
    key.strip_suffix("LootNew").unwrap_or_else(|| crate::server::strings::trim_suffix(key, "Loot"))
}

// GeneratorSpawning is an ordinal selection among configurable
// factors. Ordinary groups already carry their final multiplier.
fn generator_factor(
    level: u32,
    number: impl Fn(&str, f64, f64, f64) -> Option<f64>,
) -> Option<f32> {
    let n = match level {
        1 => 0.,
        2 => number("InsaneLootFactor", 0.05, 0., 0.2)?,
        3 => number("ExtremeLootFactor", 0.2, 0.05, 0.6)?,
        4 => number("RareLootFactor", 0.6, 0.2, 1.)?,
        5 => number("NormalLootFactor", 1., 0.6, 2.)?,
        6 => number("CommonLootFactor", 2., 1., 3.)?,
        7 => number("AbundantLootFactor", 3., 2., 4.)?,
        _ => return None,
    };
    Some(n as f32)
}
pub(super) struct Rules {
    respawn: Respawn,
    pub(super) rolls: f64,
    pub(super) voronoi: bool,
    multipliers: HashMap<String, f32>,
    removed: HashSet<String>,
    disabled: bool,
    empty_population: bool,
    density: f32,
    maximum: u32,
    days: u32,
}
#[derive(Clone, Copy)]
pub(in crate::server::inventory) struct Respawn {
    pub interval: u32,
    pub seen_hours: u32,
    pub max_items: usize,
    pub prevent_construction: bool,
}
impl Picker {
    pub(in crate::server) fn script_settings(
        self: &std::sync::Arc<Self>,
        lua: &mlua::Lua,
    ) -> mlua::Result<mlua::Table> {
        let settings = lua.create_table()?;
        self.script_overlay_settings(lua, &settings)?;
        let factors = lua.create_table()?;
        let options = lua.create_table()?;
        for (key, value) in &self.rules.multipliers {
            factors.raw_set(loot_label(key), *value)?;
            if key != "GeneratorSpawning" {
                options.raw_set(loot_label(key), key.as_str())?;
            }
        }
        settings.raw_set("factorOptions", options)?;
        let removed = lua.create_table()?;
        for name in &self.rules.removed {
            removed.raw_set(name.as_str(), true)?;
        }
        settings.raw_set("factors", factors)?;
        settings.raw_set("removed", removed)?;
        settings.raw_set("emptyPopulation", self.rules.empty_population)?;
        settings.raw_set("rollsMultiplier", self.rules.rolls)?;
        settings.raw_set("weight", lua.create_function(|_, (weight, count): (f32, i32)| {
            Ok(weight * count as f32)
        })?)?;
        settings.raw_set("regional", lua.create_function(|lua, region: Option<String>| {
            let editions = definitions::Edition::regional(region.as_deref().unwrap_or_default());
            lua.create_sequence_from(editions.iter().map(|edition| edition.name))
        })?)?;
        settings.raw_set("allowsGeneric", lua.create_function(|_, name: String| {
            Ok(allows_generic(&name))
        })?)?;
        let mut excluded: Vec<_> = self.no_fill.iter().flatten().map(String::as_str).collect();
        excluded.sort_unstable();
        settings.raw_set("excludedRooms", lua.create_sequence_from(excluded)?)?;
        settings.raw_set("populationEffect", self.rules.density)?;
        let mut names: Vec<_> = self.rooms.keys()
            .map(|id| self.geography.config.resolve(*id)).collect();
        names.sort_unstable();
        settings.raw_set("roomNames", lua.create_sequence_from(names)?)?;
        settings.raw_set("procedures", lua.create_sequence_from(
            self.script_procedures.keys().map(String::as_str),
        )?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("room", lua.create_function(move |lua, name: String| {
            let labels = &picker.geography.config;
            let Some(room) = labels.lookup(&name).and_then(|id| picker.rooms.get(&id)) else {
                return Ok(None);
            };
            let mut kinds: Vec<_> = room.containers.keys().map(|id| labels.resolve(*id)).collect();
            kinds.sort_unstable();
            let row = lua.create_table()?;
            row.raw_set("isShop", room.shop)?;
            row.raw_set("fillRand", room.fill_rand)?;
            row.raw_set("kinds", lua.create_sequence_from(kinds)?)?;
            for (key, value) in &room.info {
                row.raw_set(key.as_str(), value.as_str())?;
            }
            Ok(Some(row))
        })?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("lookupProcedure", lua.create_function(move |lua, name: String| {
            let Some(&id) = picker.script_procedures.get(&name) else { return Ok(None) };
            picker.lists[usize::from(id) - 1].script_distribution(lua, false)
        })?)?;
        // VM overrides use the same hash-bucket iteration as
        // signed rolls, without allocating any host list IDs.
        settings.raw_set("procedure", lua.create_function(|_, rows: mlua::Table| {
            let mut pool = Pool::default();
            if rows.raw_len() > 8192 {
                return Err(mlua::Error::runtime("invalid procedure list"));
            }
            let mut names = Vec::with_capacity(rows.raw_len());
            for i in 1..=rows.raw_len() {
                let row = rows.raw_get::<mlua::Table>(i)?;
                let name = row.raw_get::<String>(1)?;
                if name.len() > 256 {
                    return Err(mlua::Error::runtime("invalid procedure name"));
                }
                let weight = row.raw_get::<i32>(2)?;
                pool.put_named(i as u16, tables::procedure_hash(&name), weight);
                names.push(name);
            }
            let id = pool.weighted(&mut Random::new()).map_err(mlua::Error::external)?;
            Ok(id.checked_sub(1).and_then(|i| names.get(usize::from(i))).cloned())
        })?)?;
        settings.raw_set("chance", lua.create_function(
            |_, (base, factor, density, time): (f32, f32, f32, f32)| {
                let limit = (base * 100. * factor + density) * time;
                if !limit.is_finite() {
                    return Err(mlua::Error::runtime("invalid loot chance"));
                }
                Ok(limit)
            },
        )?)?;
        // Resolve exact room/container labels in the immutable
        // signed index instead of copying every room into Lua.
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("contains", lua.create_function(
            move |_, (room, kind): (String, Option<String>)| {
                Ok(picker.contains_distribution(&room, kind.as_deref()))
            },
        )?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("shop", lua.create_function(
            move |_, (room, kind): (String, Option<String>)| {
                Ok(picker.shop_distribution(&room, kind.as_deref()))
            },
        )?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("distribution", lua.create_function(
            move |lua, (room, kind, name, junk): (String, String, Option<String>, bool)| {
                picker.script_container(lua, &room, &kind, name.as_deref(), junk)
            },
        )?)?;
        settings.raw_set("bagNames", lua.create_sequence_from(self.script_bags.keys().map(String::as_str))?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("bag", lua.create_function(move |lua, name: String| {
            match picker.script_bags.get(&name) {
                Some(dist) => dist.script_distribution(lua, false),
                None => Ok(None),
            }
        })?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("hasZone", lua.create_function(
            move |_, (x, y, name): (i32, i32, String)| {
                Ok(picker.geography.has_zone(x, y, &name))
            },
        )?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("groundZones",lua.create_function(
            move |lua,(x,y,full):(i32,i32,bool)| picker.geography.script_zones(lua,x,y,full)
        )?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("buildings", lua.create_function(
            move |lua, (x, y): (i32, i32)| {
                lua.create_sequence_from(picker.geography.building_names(x, y))
            },
        )?)?;
        let picker = std::sync::Arc::clone(self);
        settings.raw_set("zone", lua.create_function(
            move |_, (x, y, region): (i32, i32, bool)| {
                let kind = if region { "Region" } else { "ZombiesType" };
                Ok(picker.geography.first_zone(x, y, kind).map(str::to_owned))
            },
        )?)?;
        // Keep scripted chance queries independent of a live
        // furniture draw's random sequence.
        let picker = std::sync::Arc::clone(self);
        let mut random = Random::new();
        settings.raw_set("zombieIntensity", lua.create_function_mut(move |_, raw: u8| {
            picker.rules.loot_zombie_intensity(raw, &mut random).map_err(mlua::Error::external)
        })?)?;
        Ok(settings)
    }

    pub(super) fn shop_distribution(&self, room: &str, kind: Option<&str>) -> bool {
        let names = &self.geography.config;
        let Some(dist) = names.lookup(room).and_then(|id| self.rooms.get(&id)) else {
            return false;
        };
        dist.shop || kind.is_some_and(|kind| {
            [kind, "other", "all"].into_iter()
                .filter_map(|s| names.lookup(s))
                .find(|id| dist.containers.contains_key(id))
                .is_some_and(|id| dist.shops.contains(&id))
        })
    }
    fn contains_distribution(&self, room: &str, kind: Option<&str>) -> bool {
        let names = &self.geography.config;
        let Some(room) = names.lookup(room).and_then(|id| self.rooms.get(&id)) else {
            return false;
        };
        kind.is_none_or(|key| {
            names.lookup(key).is_some_and(|id| room.containers.contains_key(&id))
        })
    }

    pub(in crate::server) fn can_spawn(&self, registry: u16) -> bool {
        self.listed.contains(&registry)
    }

    pub(in crate::server) fn current_multiplier(&self, seconds: u64) -> f32 {
        self.rules.diminished(seconds)
    }

    pub(in crate::server::inventory) fn site_intensity(&self, site: Site) -> u8 {
        self.geography.cutoff(site, self.rules.voronoi)
    }

    pub(in crate::server::inventory) fn respawn(&self) -> Option<Respawn> {
        let policy = self.rules.respawn;
        (policy.interval > 0 && policy.max_items > 0 && self.has_respawn_zones()).then_some(policy)
    }
}
pub(in crate::server) fn sandbox_values(mut b: &[u8]) -> Option<HashMap<&str, &[u8]>> {
    b = b.strip_prefix(b"SAND")?;
    if stock::int(&mut b)? != 251 || stock::int(&mut b)? != 6 {
        return None;
    }
    let n = stock::int(&mut b)?;
    if n > 4096 {
        return None;
    }
    let mut values = HashMap::new();
    for _ in 0..n {
        let key = std::str::from_utf8(stock::text(&mut b, 1024)?).ok()?;
        let value = stock::text(&mut b, 32767)?;
        if values.insert(key, value).is_some() {
            return None;
        }
    }
    Some(values)
}
pub(in crate::server) fn day_night_cycle(sandbox: &[u8]) -> Option<u8> {
    let values = sandbox_values(sandbox)?;
    match values.get("DayNightCycle").copied() {
        None | Some(b"1") => Some(1),
        Some(b"2") => Some(2),
        Some(b"3") => Some(3),
        _ => None,
    }
}
pub(in crate::server) fn literature_cooldown(sandbox: &[u8]) -> Option<u32> {
    let values = sandbox_values(sandbox)?;
    let Some(raw) = values.get("LiteratureCooldown") else {
        return Some(90);
    };
    let n = std::str::from_utf8(raw).ok()?.parse::<u32>().ok()?;
    (1..=365).contains(&n).then_some(n)
}
pub(in crate::server) fn reveal_recipes(sandbox: &[u8]) -> Option<bool> {
    let values = sandbox_values(sandbox)?;
    match values.get("SeeNotLearntRecipe") {
        None => Some(true),
        Some(s) if s.eq_ignore_ascii_case(b"true") => Some(true),
        Some(s) if s.eq_ignore_ascii_case(b"false") => Some(false),
        _ => None,
    }
}
pub(in crate::server::inventory) fn fridge_factor(sandbox: &[u8]) -> Option<(f32, Option<u32>)> {
    let values = sandbox_values(sandbox)?;
    let removal = match values.get("DaysForRottenFoodRemoval") {
        None => None,
        Some(value) => {
            let days: f64 = std::str::from_utf8(value).ok()?.parse().ok()?;
            if days.fract() != 0. || !(-1.0..=f64::from(i32::MAX)).contains(&days) {
                return None;
            }
            (days >= 0.).then_some(days as u32)
        }
    };
    let Some(value) = values.get("FridgeFactor") else {
        return Some((0.2, removal));
    };
    let n: f64 = std::str::from_utf8(value).ok()?.parse().ok()?;
    if n.fract() != 0. || !(1.0..=6.).contains(&n) {
        return None;
    }
    Some(([0.4, 0.3, 0.2, 0.1, 0.03, 0.][n as usize - 1], removal))
}
impl Rules {
    pub(super) fn parse(b: &[u8]) -> Option<Self> {
        let values = sandbox_values(b)?;
        let num = |name: &str, default: f64, min: f64, max: f64| -> Option<f64> {
            let Some(raw) = values.get(name) else {
                return Some(default);
            };
            let v = std::str::from_utf8(raw).ok()?.parse().ok()?;
            (min..=max).contains(&v).then_some(v)
        };
        let mut multipliers = HashMap::new();
        for key in [
            "FoodLootNew",
            "CannedFoodLootNew",
            "LiteratureLootNew",
            "SkillBookLoot",
            "RecipeResourceLoot",
            "MedicalLootNew",
            "MechanicsLootNew",
            "MaterialLootNew",
            "FarmingLootNew",
            "ToolLootNew",
            "CookwareLootNew",
            "SurvivalGearsLootNew",
            "MementoLootNew",
            "MediaLootNew",
            "OtherLootNew",
            "KeyLootNew",
            "ContainerLootNew",
            "ClothingLootNew",
        ] {
            multipliers.insert(key.to_owned(), num(key, 0.6, 0., 4.)? as f32);
        }
        let removed = std::str::from_utf8(
            values
                .get("LootItemRemovalList")
                .copied()
                .unwrap_or_default(),
        )
        .ok()?
        .split(',')
        .map(|s| s.split_ascii_whitespace().collect::<String>())
        .filter(|s| !s.is_empty())
        .collect();
        let disabled = num("Zombies", 4., 1., 6.)? == 6.;
        let integer = |key: &str, default| {
            let n = num(key, default, 0., f64::from(i32::MAX))?;
            (n.fract() == 0.).then_some(n as u32)
        };
        let generator = generator_factor(integer("GeneratorSpawning", 5.)?, num)?;
        multipliers.insert("GeneratorSpawning".to_owned(), generator);
        Some(Self {
            respawn: Respawn {
                interval: integer("HoursForLootRespawn", 0.)?,
                max_items: integer("MaxItemsForLootRespawn", 5.)? as usize,
                seen_hours: integer("SeenHoursPreventLootRespawn", 0.)?,
                prevent_construction: match values.get("ConstructionPreventsLootRespawn").copied() {
                    None | Some(b"true" | b"1") => true,
                    Some(b"false" | b"0") => false,
                    _ => return None,
                },
            },
            rolls: num("RollsMultiplier", 1., 0.1, 100.)?,
            voronoi: match values.get("ZombieVoronoiNoise").copied() {
                None | Some(b"true" | b"1") => true,
                Some(b"false" | b"0") => false,
                _ => return None,
            },
            multipliers,
            removed,
            disabled,
            empty_population: disabled
                || num("ZombieConfig.PopulationMultiplier", 0.65, 0., 4.)? == 0.,
            density: num("ZombiePopLootEffect", 10., 0., 20.)? as f32,
            maximum: num("MaximumDiminishedLoot", 0., 0., 100.)? as u32,
            days: num("DaysUntilMaximumDiminishedLoot", 3650., 0., 3650.)? as u32,
        })
    }
    pub(super) fn diminished(&self, seconds: u64) -> f32 {
        // The regional branch is guarded by a null region. Stock squares
        // without a Region zone return "General", not null.
        let percent = if self.days == 0 {
            self.maximum
        } else {
            self.maximum * (seconds / 86400).clamp(1, u64::from(self.days)) as u32 / self.days
        };
        1. - percent as f32 / 100.
    }
    fn loot_zombie_intensity(&self, raw: u8, rng: &mut Random) -> io::Result<f32> {
        let scale = f32::from(raw) / 255.;
        let intensity = if rng.below(300)? as f32 <= scale * 10. {
            120.
        } else {
            0.06 + 11.94 * scale
        };
        Ok(if self.disabled { 400. } else { intensity })
    }
    pub(super) fn intensity(&self, raw: u8, rng: &mut Random) -> io::Result<f32> {
        if self.density == 0. {
            return Ok(0.);
        }
        Ok(self.loot_zombie_intensity(raw, rng)?.min(8.) * self.density)
    }
    pub(super) fn candidate(
        &self,
        defs: &Definitions,
        name: &str,
        chance: f32,
        junk: bool,
    ) -> Option<Candidate> {
        let (registry, d, name, empty_alias) = defs.factory_item(name)?;
        // Distributions can mention any subclass. Never replace an unknown
        // item with a different one, renormalize its odds or run an initializer.
        let bound_book=defs.has_volumes(registry);
        if (!d.simple
            && d.fluid.is_none()
            && d.family != "alarmclock"
            && !d.physical_padlock()
            && d.cosmetic_slot().is_none()
            && !d.radio.as_ref().is_some_and(|spec| spec.enabled())
            && !defs.retail_media(d)
            && !(d.home_video() && defs.home_history().is_some())
            || d.loot.newspaper
            || d.tagged("base:regional"))
            && !defs.printable_paper(d) && !bound_book
            || d.bag.is_some_and(|b| {
                b.restricted || !(1..=50).contains(&b.capacity) || b.reduction > 100
            })
            || d.loot.unsupported && !bound_book
            || d.loot.obsolete
            || d.category == "Ammo"
            || d.tagged("base:vermin") && d.food.is_none_or(|f| {
                !super::super::food::Food::vermin_script(&d.name)
                    || !f.thermal || !f.oven || !f.cookable
            })
            || d.tagged("base:ammocase")
            || d.tagged("base:firearmloot")
            || matches!(registry, 1097 | 4398 | 4772)
            || registry == 1150 && !d.white_bulb()
            || registry == 3179 && (d.drain.is_none() || d.name != "Battery")
            || d.tagged("base:spawncooked")
                && !d.food.is_some_and(|f| f.oven && f.cookable
                    && (matches!(d.name.as_str(), "CakeSlice" | "Pie") || f.preserves))
            || self.removed.contains(name)
            || self.removed.contains(&d.name)
            || !chance.is_finite()
            || chance < 0.
        {
            return None;
        }
        let multiplier = *self.multipliers.get(d.loot_type())?;
        if multiplier == 0. {
            return None;
        }
        let count = d.loot.count.unwrap_or(1);
        if count == 0 {
            return None;
        }
        let mut base = if junk { 1.4 } else { 1. };
        if !empty_alias && self.empty_population && d.tagged("base:morewhennozombies") {
            base *= 2.;
        }
        let threshold = chance * base * 100. * if junk { 1. } else { multiplier };
        Some(Candidate {
            registry,
            empty_alias,
            threshold,
            density: !junk && (empty_alias || !d.ignore_density()),
            capacity: u64::from(count) * u64::from(d.weight),
            wear: d.tagged("base:showcondition") && !matches!(registry, 474 | 3179 | 3995),
        })
    }
}
impl Roll {
    pub(super) fn drain_uses(
        &self,
        d: &definitions::Definition,
        nested: bool,
        shop: bool,
        laundry: bool,
        rng: &mut Random,
    ) -> io::Result<Option<i32>> {
        let Some(drain) = d.drain else {
            return Ok(None);
        };
        let maximum = drain.max_uses();
        let less = d.tagged("base:lessfull");
        let randomize = |rng: &mut Random| -> io::Result<i32> {
            // randomizeUses skips the amount draw on single-use
            // items, leaving the next loot choice at this draw.
            if maximum == 1 {
                return Ok(1);
            }
            let first = rng.below(maximum as u32)?;
            let n = if less {
                first.min(rng.below(maximum as u32)?)
            } else {
                first
            };
            Ok(1 + n as i32)
        };
        let mut uses = maximum;
        if (nested || !shop && !self.trash)
            && (less && rng.below(100)? < 80 || rng.below(100)? < 40)
        {
            uses = randomize(rng)?;
        }
        for (enabled, chance) in [(self.trash, 90), (self.worn, 75)] {
            if enabled {
                uses = if rng.below(100)? < chance {
                    1
                } else {
                    randomize(rng)?
                };
            }
        }
        if (nested || !laundry) && d.tagged("base:spawnfullunlesslaundry") {
            uses = maximum;
        }
        Ok(Some(uses))
    }
}
