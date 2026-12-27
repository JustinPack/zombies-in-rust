//! Resolve prepared item IDs via the *world's* dictionary. A script's order
//! on disk is not an ID. No code, Lua, or class initialization is performed.
use super::*;
use ring::digest::{Context, SHA256};
use std::io::Read;
mod animal;
mod weapon;
mod device;
mod eyewear;
mod radio;
pub(super) use radio::{Spec as Radio, State as RadioState};
mod drain;
pub(super) use device::Alarm;
mod cooling;
mod fluid;
mod newspaper;
mod recording;
pub(in crate::server) use drain::Drain;
pub(super) use newspaper::{Edition, book_receipt, print_table};

const SOURCES: [&str; 7] = [
    "alarmclock",
    "alarmclockclothing",
    "clothing",
    "key",
    "literature",
    "map",
    "normal",
];
const FOOD_PIN: &str = "408f2091bca9b1059ff8a8fb067076dcda7412903c84007656334ba6ac662e03";
const DRAIN_PIN: &str = "3a09884c339a3074d1fb6d7aa09c04fed9f6680ad47e9934840e03dd9cc8e4a0";
const CONTAINERS: &str = "426c10dbd5b009372f3b6d3113a26a8550cb78286788df1194682d4316f182e0";
const PIN: &str = "b36746159cc0ffa7163e05d54b351f3e6bf340594f0cba6ac9a19867f752d83a";
// These are physical items, not recipes or grants. They keep their exact
// serialized state and cannot be consumed by a special material action.
pub(super) const ORDINARY: i32 = 1_000_000;
#[derive(Default)]
pub(in crate::server) struct Definitions {
    entries: HashMap<u16, Definition>,
    names: HashMap<String, u16>,
    pub(super) stock_loot: bool,
    containers: bool,
    foods: bool,
    wild: Option<food::wild::WildSelection>,
    drainables: bool,
    weapons: bool,
    pub(in crate::server) radios: Option<radio::Catalog>,
    animals: Option<animal::Catalog>,
    issues: Option<newspaper::Issues>,
    volumes: HashMap<u16,Vec<newspaper::Volume>>,
    periodicals: HashMap<u16,newspaper::Periodicals>,
    comics: HashMap<u16,newspaper::Comics>,
    recordings: Option<recording::Recordings>,
    pub(super) recipes: recipes::Catalog,
    fluids: Option<[u8; 32]>,
    pub(super) cooling: Option<cooling::Selection>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Acceptance {
    #[default]
    Any,
    KeyRing,
    Wallet,
}
#[derive(Clone, Copy, Default)]
pub(super) struct BagSpec {
    pub slot: Option<usize>,
    pub acceptance: Acceptance,
    pub capacity: u32,
    pub reduction: u8,
    pub size: u32,
    pub restricted: bool,
}
impl BagSpec {
    fn write_empty(self, data: &mut Vec<u8>, name: &str) -> Option<()> {
        if !(1..=50).contains(&self.capacity) || self.reduction > 100 {
            return None;
        }
        data.extend((-1i32).to_be_bytes());
        data.extend(u32::from(self.reduction).to_be_bytes());
        stock::utf(data, name.as_bytes());
        data.extend([0; 4]); // unexplored, empty groups, not looted
        data.extend(self.capacity.to_be_bytes());
        Some(())
    }
}
#[derive(Clone, Default)]
pub(in crate::server) struct Equipment {
    pub model: Option<String>,
    pub world_model: Option<String>,
    pub attachment: Option<String>,
    pub metal: f32,
    pub both_hands: bool,
    pub can_bandage: bool,
    pub alcoholic: bool,
    pub sprite: Option<String>,
    pub trap: bool,
    pub lure: bool,
    pub rain_cover: bool,
    pub no_sprint: bool,
    pub call: Option<String>,
    pub call_multiplier: Option<f32>,
}

impl Equipment {
    fn equipment_field(&mut self, key: &str, value: &str) -> Option<()> {
        let yes = value.eq_ignore_ascii_case("true");
        match key {
            "StaticModel" => self.model = Some(value.to_owned()),
            "WorldStaticModel" => self.world_model = Some(value.to_owned()),
            "AttachmentType" => self.attachment = Some(value.trim().to_owned()),
            "MetalValue" => self.metal = value.parse::<f32>().ok().filter(|v| v.is_finite())?,
            "RequiresEquippedBothHands" => self.both_hands = yes,
            "CanBandage" => self.can_bandage = yes,
            "Alcoholic" => self.alcoholic = yes,
            "WorldObjectSprite" => self.sprite = Some(value.to_owned()),
            "Trap" => self.trap = yes,
            "FishingLure" => self.lure = yes,
            "ProtectFromRainWhenEquipped" => self.rain_cover = yes,
            "EquippedNoSprint" => self.no_sprint = yes,
            "ShoutType" => self.call = Some(value.to_owned()),
            "ShoutMultiplier" => {
                let n = value.parse::<f32>().ok()?;
                if !n.is_finite() {
                    return None;
                }
                self.call_multiplier = Some(n);
            }
            // These set the hand animation, which has no saved payload.
            "primaryAnimMask" | "secondaryAnimMask" => (),
            _ => return None,
        }
        Some(())
    }
}

// These numbers belong to the pinned script. They do not occupy bytes
// in each portable item and must never be supplied by a transfer.
#[derive(Clone, Copy, Default)]
pub(in crate::server) struct Mechanics {
    pub vehicle_type: i32,
    pub max_capacity: Option<i32>,
    pub affects_capacity: bool,
    pub damage_chance: i32,
    pub durability: f32,
    pub brake_force: f32,
    pub condition_normal: f32,
    pub condition_offroad: f32,
    pub wheel_friction: f32,
    pub compression: f32,
    pub damping: f32,
    pub engine_loudness: f32,
}

impl Mechanics {
    fn part_field(&mut self, key: &str, value: &str) -> Option<()> {
        let number = || value.parse::<f32>().ok().filter(|v| v.is_finite());
        match key {
            "MechanicsItem" => (),
            "VehicleType" => self.vehicle_type = value.parse().ok()?,
            "MaxCapacity" => self.max_capacity = Some(value.parse().ok()?),
            "ConditionAffectsCapacity" => self.affects_capacity = value.eq_ignore_ascii_case("true"),
            "ChanceToSpawnDamaged" => self.damage_chance = value.parse().ok()?,
            "Durability" => self.durability = number()?,
            "brakeForce" => self.brake_force = value.parse::<i32>().ok()? as f32,
            "ConditionLowerStandard" => self.condition_normal = number()?,
            "ConditionLowerOffroad" => self.condition_offroad = number()?,
            "wheelFriction" => self.wheel_friction = number()?,
            "suspensionCompression" => self.compression = number()?,
            "suspensionDamping" => self.damping = number()?,
            "engineLoudness" => self.engine_loudness = number()?,
            _ => return None,
        }
        Some(())
    }
}

#[derive(Clone, Copy)]
enum ScriptValue<'a> {
    Int(i32),
    Bool(bool),
    Float(f32),
    Text(Option<&'a str>),
}

// The catalog generator accepts straight-line, typed script getters
// only. These properties cannot change mutable inventory state.
const SCRIPT_PROPERTIES: &[(&str, &str, ScriptValue<'static>)] = &[
    ("acceptitemfunction", "initialAcceptItemFunction", ScriptValue::Text(None)),
    ("activateditem", "initialActivatedItem", ScriptValue::Bool(false)),
    ("aimreleasesound", "getAimReleaseSound", ScriptValue::Text(None)),
    ("alcoholic", "isAlcoholic", ScriptValue::Bool(false)),
    ("alwaysknockdown", "isAlwaysKnockdown", ScriptValue::Bool(false)),
    ("alwayswelcomegift", "isAlwaysWelcomeGift", ScriptValue::Bool(false)),
    ("anglefalloff", "isAngleFalloff", ScriptValue::Bool(false)),
    ("animalfeedtype", "animalFeedType", ScriptValue::Text(None)),
    ("attachmentreplacement", "initialAttachmentReplacement", ScriptValue::Text(None)),
    ("attachmentsprovided", "initialAttachmentsProvided", ScriptValue::Text(None)),
    ("bitedefense", "initialBiteDefense", ScriptValue::Float(0.0f32)),
    ("bloodlocation", "bloodLocationNames", ScriptValue::Text(None)),
    ("bodylocation", "bodyLocationId", ScriptValue::Text(None)),
    ("boredomchange", "getBoredomChange", ScriptValue::Float(0.0f32)),
    ("breaksound", "getBreakSound", ScriptValue::Text(None)),
    ("bringtobearsound", "getBringToBearSound", ScriptValue::Text(None)),
    ("bulletdefense", "initialBulletDefense", ScriptValue::Float(0.0f32)),
    ("bullethitarmoursound", "getBulletHitArmourSound", ScriptValue::Text(None)),
    ("bulletoutsound", "getBulletOutSound", ScriptValue::Text(None)),
    ("canbandage", "isCanBandage", ScriptValue::Bool(false)),
    ("canbarricade", "initialCanBarricade", ScriptValue::Bool(false)),
    ("canbeequipped", "equipLocationId", ScriptValue::Text(None)),
    ("canhaveholes", "initialCanHaveHoles", ScriptValue::Bool(true)),
    ("cannedfood", "initialCannedFood", ScriptValue::Bool(false)),
    ("cantattackwithlowestendurance", "isCantAttackWithLowestEndurance", ScriptValue::Bool(false)),
    ("chancetofall", "getChanceToFall", ScriptValue::Int(0)),
    ("closesound", "getCloseSound", ScriptValue::Text(None)),
    ("clothingitem", "getClothingItem", ScriptValue::Text(None)),
    ("colorblue", "initialColorBlue", ScriptValue::Int(255)),
    ("colorgreen", "initialColorGreen", ScriptValue::Int(255)),
    ("colorred", "initialColorRed", ScriptValue::Int(255)),
    ("combatspeedmodifier", "initialCombatSpeedModifier", ScriptValue::Float(1.0f32)),
    ("conditionaffectscapacity", "isConditionAffectsCapacity", ScriptValue::Bool(false)),
    ("conditionlowerchanceonein", "getConditionLowerChance", ScriptValue::Int(10)),
    ("consolidateoption", "initialConsolidateOption", ScriptValue::Text(None)),
    ("cookingsound", "getCookingSound", ScriptValue::Text(None)),
    ("corpsesicknessdefense", "getCorpseSicknessDefense", ScriptValue::Float(0.0f32)),
    ("cosmetic", "isCosmetic", ScriptValue::Bool(false)),
    ("count", "getCount", ScriptValue::Int(1)),
    ("countdownsound", "getCountDownSound", ScriptValue::Text(None)),
    ("customeatsound", "getCustomEatSound", ScriptValue::Text(None)),
    ("damagedsound", "getDamagedSound", ScriptValue::Text(None)),
    ("dangerousuncooked", "isDangerousUncooked", ScriptValue::Bool(false)),
    ("daysfresh", "getDaysFresh", ScriptValue::Int(1000000000)),
    ("daystotallyrotten", "getDaysTotallyRotten", ScriptValue::Int(1000000000)),
    ("digtype", "getDigType", ScriptValue::Text(None)),
    ("disappearonuse", "isDisappearOnUse", ScriptValue::Bool(true)),
    ("discomfortmodifier", "initialDiscomfortModifier", ScriptValue::Float(0.0f32)),
    ("displayname", "scriptDisplayName", ScriptValue::Text(None)),
    ("doordamage", "getDoorDamage", ScriptValue::Int(1)),
    ("doorhitsound", "getDoorHitSound", ScriptValue::Text(Some("BaseballBatHit"))),
    ("doubleclickrecipe", "getDoubleClickRecipe", ScriptValue::Text(None)),
    ("dropsound", "getDropSound", ScriptValue::Text(None)),
    ("eattime", "getEatTime", ScriptValue::Int(0)),
    ("eattype", "getEatType", ScriptValue::Text(None)),
    ("ejectammosound", "getEjectAmmoSound", ScriptValue::Text(None)),
    ("ejectammostartsound", "getEjectAmmoStartSound", ScriptValue::Text(None)),
    ("ejectammostopsound", "getEjectAmmoStopSound", ScriptValue::Text(None)),
    ("endurancechange", "getEnduranceChange", ScriptValue::Float(0.0f32)),
    ("endurancemod", "getEnduranceMod", ScriptValue::Float(1.0f32)),
    ("equipsound", "getEquipSound", ScriptValue::Text(None)),
    ("evolvedrecipename", "initialEvolvedRecipeName", ScriptValue::Text(None)),
    ("explosionsound", "getExplosionSound", ScriptValue::Text(None)),
    ("fabrictype", "getFabricType", ScriptValue::Text(None)),
    ("fatiguechange", "initialFatigueChange", ScriptValue::Float(0.0f32)),
    ("fillfromdispensersound", "getFillFromDispenserSound", ScriptValue::Text(None)),
    ("fillfromlakesound", "getFillFromLakeSound", ScriptValue::Text(None)),
    ("fillfromtapsound", "getFillFromTapSound", ScriptValue::Text(None)),
    ("fillfromtoiletsound", "getFillFromToiletSound", ScriptValue::Text(None)),
    ("firefuelratio", "getFireFuelRatio", ScriptValue::Float(0.0f32)),
    ("foodsicknesschange", "getFoodSicknessChange", ScriptValue::Int(0)),
    ("headconditionlowerchancemultiplier", "getHeadConditionLowerChanceMultiplier", ScriptValue::Float(1.0f32)),
    ("hearingmodifier", "getHearingModifier", ScriptValue::Float(1.0f32)),
    ("herbalisttype", "getHerbalistType", ScriptValue::Text(None)),
    ("hungerchange", "getHungerChange", ScriptValue::Float(0.0f32)),
    ("icon", "getIcon", ScriptValue::Text(Some("None"))),
    ("iconcolormask", "initialIconColorMask", ScriptValue::Text(None)),
    ("iconfluidmask", "getIconFluidMask", ScriptValue::Text(None)),
    ("impactsound", "getImpactSound", ScriptValue::Text(Some("BaseballBatHit"))),
    ("insertammosound", "getInsertAmmoSound", ScriptValue::Text(None)),
    ("insertammostartsound", "getInsertAmmoStartSound", ScriptValue::Text(None)),
    ("insertammostopsound", "getInsertAmmoStopSound", ScriptValue::Text(None)),
    ("insulation", "getInsulation", ScriptValue::Float(0.0f32)),
    ("inversecoughprobability", "initialInverseCoughProbability", ScriptValue::Int(0)),
    ("inversecoughprobabilitysmoker", "initialInverseCoughProbabilitySmoker", ScriptValue::Int(0)),
    ("iscookable", "isIsCookable", ScriptValue::Bool(false)),
    ("itemaftercleaning", "getItemAfterCleaning", ScriptValue::Text(None)),
    ("itemconfig", "getItemConfigKey", ScriptValue::Text(None)),
    ("itemwhendry", "initialItemWhenDry", ScriptValue::Text(None)),
    ("knockbackonnodeath", "isKnockBackOnNoDeath", ScriptValue::Bool(true)),
    ("knockdownmod", "getKnockdownMod", ScriptValue::Float(1.0f32)),
    ("lvlskilltrained", "getLevelSkillTrained", ScriptValue::Int(-1)),
    ("makeuptype", "initialMakeUpType", ScriptValue::Text(None)),
    ("manuallyremovespentrounds", "isManuallyRemoveSpentRounds", ScriptValue::Bool(false)),
    ("maxdamage", "getMaxDamage", ScriptValue::Float(1.5f32)),
    ("maxhitcount", "getMaxHitCount", ScriptValue::Int(1000)),
    ("maxitemsize", "getMaxItemSize", ScriptValue::Float(0.0f32)),
    ("maxmilk", "initialMaxMilk", ScriptValue::Int(0)),
    ("maxrange", "getMaxRange", ScriptValue::Float(1.0f32)),
    ("mechanicsitem", "initialMechanicsItem", ScriptValue::Bool(false)),
    ("mediacategory", "getRecordedMediaCat", ScriptValue::Text(None)),
    ("medical", "initialMedical", ScriptValue::Bool(false)),
    ("metalvalue", "initialMetalValue", ScriptValue::Float(0.0f32)),
    ("milkreplaceitem", "initialMilkReplaceItem", ScriptValue::Text(None)),
    ("minangle", "getMinAngle", ScriptValue::Float(1.0f32)),
    ("mindamage", "getMinDamage", ScriptValue::Float(0.0f32)),
    ("minimumswingtime", "getMinimumSwingTime", ScriptValue::Float(0.0f32)),
    ("minutestoburn", "getMinutesToBurn", ScriptValue::Int(120)),
    ("minutestocook", "getMinutesToCook", ScriptValue::Int(60)),
    ("multiplehitconditionaffected", "isMultipleHitConditionAffected", ScriptValue::Bool(true)),
    ("neckprotectionmodifier", "initialNeckProtectionModifier", ScriptValue::Float(1.0f32)),
    ("noiseduration", "getNoiseDuration", ScriptValue::Int(0)),
    ("npcsoundboost", "getNPCSoundBoost", ScriptValue::Float(1.0f32)),
    ("numberofpages", "getNumberOfPages", ScriptValue::Int(-1)),
    ("numlevelstrained", "getNumLevelsTrained", ScriptValue::Int(1)),
    ("onbreak", "getOnBreak", ScriptValue::Text(None)),
    ("oncreate", "getLuaCreate", ScriptValue::Text(None)),
    ("onlyacceptcategory", "initialOnlyAcceptCategory", ScriptValue::Text(None)),
    ("opensound", "getOpenSound", ScriptValue::Text(None)),
    ("othercharactervolumeboost", "getOtherCharacterVolumeBoost", ScriptValue::Float(0.0f32)),
    ("otherhandrequire", "initialOtherHandRequire", ScriptValue::Text(None)),
    ("otherhanduse", "initialOtherHandUse", ScriptValue::Bool(false)),
    ("palettesstart", "getPalettesStart", ScriptValue::Text(Some(""))),
    ("physicsobject", "getPhysicsObject", ScriptValue::Text(None)),
    ("placemultiplesound", "getPlaceMultipleSound", ScriptValue::Text(None)),
    ("placeonesound", "getPlaceOneSound", ScriptValue::Text(None)),
    ("poisondetectionlevel", "getPoisonDetectionLevel", ScriptValue::Int(0)),
    ("pourtype", "getPourType", ScriptValue::Text(None)),
    ("pushbackmod", "getPushBackMod", ScriptValue::Float(1.0f32)),
    ("putinsound", "getPutInSound", ScriptValue::Text(None)),
    ("ranged", "isRanged", ScriptValue::Bool(false)),
    ("rangefalloff", "isRangeFalloff", ScriptValue::Bool(false)),
    ("readtype", "getReadType", ScriptValue::Text(None)),
    ("reduceinfectionpower", "initialReduceInfectionPower", ScriptValue::Float(0.0f32)),
    ("removeonbroken", "initialRemoveOnBroken", ScriptValue::Bool(true)),
    ("replaceondeplete", "getReplaceOnDeplete", ScriptValue::Text(None)),
    ("replaceonextinguish", "getReplaceOnExtinguish", ScriptValue::Text(None)),
    ("replaceonuse", "getReplaceOnUse", ScriptValue::Text(None)),
    ("replacewhenunequip", "getReplaceWhenUnequip", ScriptValue::Text(None)),
    ("requireinhandorinventory", "initialRequireInHandOrInventory", ScriptValue::Text(None)),
    ("runspeedmodifier", "initialRunSpeedModifier", ScriptValue::Float(1.0f32)),
    ("scratchdefense", "initialScratchDefense", ScriptValue::Float(0.0f32)),
    ("shareendurance", "isShareEndurance", ScriptValue::Bool(false)),
    ("shellfallsound", "getShellFallSound", ScriptValue::Text(None)),
    ("shoutmultiplier", "getShoutMultiplier", ScriptValue::Float(1.0f32)),
    ("shouttype", "getShoutType", ScriptValue::Text(None)),
    ("skilltrained", "getSkillTrained", ScriptValue::Text(Some(""))),
    ("soundradius", "getSoundRadius", ScriptValue::Int(0)),
    ("soundvolume", "getSoundVolume", ScriptValue::Int(0)),
    ("spawnwith", "getSpawnWith", ScriptValue::Text(None)),
    ("splatbloodonnodeath", "isSplatBloodOnNoDeath", ScriptValue::Bool(false)),
    ("splatnumber", "getSplatNumber", ScriptValue::Int(2)),
    ("spritename", "getSpriteName", ScriptValue::Text(None)),
    ("staticmodel", "initialStaticModel", ScriptValue::Text(None)),
    ("staticmodelon", "getStaticModelOn", ScriptValue::Text(None)),
    ("stomppower", "initialStompPower", ScriptValue::Float(1.0f32)),
    ("strainmodifier", "getStrainModifier", ScriptValue::Float(1.0f32)),
    ("stresschange", "getStressChange", ScriptValue::Float(0.0f32)),
    ("survivalgear", "initialSurvivalGear", ScriptValue::Bool(false)),
    ("swingamountbeforeimpact", "getSwingAmountBeforeImpact", ScriptValue::Float(0.0f32)),
    ("swinganim", "getSwingAnim", ScriptValue::Text(Some("Rifle"))),
    ("swingsound", "getSwingSound", ScriptValue::Text(Some("BaseballBatSwing"))),
    ("swingtime", "getSwingTime", ScriptValue::Float(1.0f32)),
    ("temperature", "getTemperature", ScriptValue::Float(0.0f32)),
    ("thirstchange", "getThirstChange", ScriptValue::Float(0.0f32)),
    ("tohitmodifier", "getToHitModifier", ScriptValue::Float(1.0f32)),
    ("tooltip", "getTooltip", ScriptValue::Text(None)),
    ("unequipsound", "getUnequipSound", ScriptValue::Text(None)),
    ("unhappychange", "getUnhappyChange", ScriptValue::Float(0.0f32)),
    ("useendurance", "isUseEndurance", ScriptValue::Bool(true)),
    ("useself", "isUseSelf", ScriptValue::Bool(false)),
    ("usewhileequipped", "isUseWhileEquipped", ScriptValue::Bool(true)),
    ("usewhileunequipped", "isUseWhileUnequipped", ScriptValue::Bool(false)),
    ("vehicletype", "initialVehicleType", ScriptValue::Int(0)),
    ("visionmodifier", "getVisionModifier", ScriptValue::Float(1.0f32)),
    ("visualaid", "isVisualAid", ScriptValue::Bool(false)),
    ("waterresistance", "getWaterresist", ScriptValue::Float(0.0f32)),
    ("weaponhitarmoursound", "getWeaponHitArmourSound", ScriptValue::Text(None)),
    ("weaponsprite", "getWeaponSprite", ScriptValue::Text(None)),
    ("weaponweight", "getWeaponWeight", ScriptValue::Float(1.0f32)),
    ("weightempty", "getWeightEmpty", ScriptValue::Float(0.0f32)),
    ("weightwet", "getWeightWet", ScriptValue::Float(0.0f32)),
    ("wet", "initialWet", ScriptValue::Bool(false)),
    ("wetcooldown", "initialWetCooldown", ScriptValue::Float(0.0f32)),
    ("windresistance", "getWindresist", ScriptValue::Float(0.0f32)),
    ("withdrainable", "getWithDrainable", ScriptValue::Text(None)),
    ("withoutdrainable", "getWithoutDrainable", ScriptValue::Text(None)),
    ("worldobjectsprite", "getWorldObjectSprite", ScriptValue::Text(None)),
    ("worldrender", "initialWorldRender", ScriptValue::Bool(true)),
    ("worldstaticmodel", "initialWorldStaticModel", ScriptValue::Text(None)),
];

// The VM owns slot 16 on each script Item. Snapshot one typed field, apply
// the exact accessor, then publish its result on that same detached receiver.
fn item_scalar_accessors(lua: &mlua::Lua, row: &mlua::Table, getter: &str) -> mlua::Result<()> {
    fn install<T: mlua::FromLua + mlua::IntoLua + 'static>(
        lua: &mlua::Lua, row: &mlua::Table, setter: &'static str,
        assign: fn(&mut T, T), read: Option<fn(&T) -> T>,
    ) -> mlua::Result<()> {
        row.raw_set("setter", setter)?;
        row.raw_set("assignSlot", lua.create_function(move |_, (mut slot, value): (T, T)| {
            assign(&mut slot, value);
            Ok(slot)
        })?)?;
        if let Some(read) = read {
            row.raw_set("readSlot", lua.create_function(move |_, slot: T| Ok(read(&slot)))?)?;
        }
        Ok(())
    }
    // Borrow the Lua string itself, including non-UTF8 bytes. No string
    // conversion or interning in a second identity domain is required.
    #[derive(Clone, Copy)]
    struct Text<'a>(&'a mlua::String);
    impl PartialEq for Text<'_> {
        fn eq(&self, other: &Self) -> bool { std::ptr::eq(self.0, other.0) }
    }
    impl Eq for Text<'_> {}
    match getter {
        "getDoorDamage" => install::<i32>(lua, row, "setDoorDamage",
            crate::native_methods::migrated_538258d1e4963ac991b5, None),
        "getDoorHitSound" => install::<Option<mlua::String>>(lua, row, "setDoorHitSound",
            |slot, value| {
            let mut text = slot.as_ref().map(Text);
            crate::native_methods::migrated_18ee4a4014835b99c57c(&mut text, value.as_ref().map(Text));
            *slot = text.map(|v| v.0.clone());
        }, None),
        "getEnduranceMod" => install::<f32>(lua, row, "setEnduranceMod",
            crate::native_methods::migrated_677473b3287923d89146, None),
        "getImpactSound" => install::<Option<mlua::String>>(lua, row, "setImpactSound",
            |slot, value| {
            let mut text = slot.as_ref().map(Text);
            crate::native_methods::migrated_c25fbec8e5f82911b0bb(&mut text, value.as_ref().map(Text));
            *slot = text.map(|v| v.0.clone());
        }, Some(|slot| crate::native_methods::migrated_c1e1cf4df7ccd3319bb1(&slot.as_ref().map(Text)).map(|v| v.0.clone()))),
        "getKnockdownMod" => install::<f32>(lua, row, "setKnockdownMod",
            crate::native_methods::migrated_a2933c7dd73201b2de2c, None),
        "getMaxDamage" => install::<f32>(lua, row, "setMaxDamage",
            crate::native_methods::migrated_10c49c3f2cb5d4b61ccb, None),
        "getMaxHitCount" => install::<i32>(lua, row, "setMaxHitCount",
            crate::native_methods::migrated_c4f44f1d2ad76f66515e, None),
        "getMaxRange" => install::<f32>(lua, row, "setMaxRange",
            crate::native_methods::migrated_8e07ebce0fec029b5e78, None),
        "getMinAngle" => install::<f32>(lua, row, "setMinAngle",
            crate::native_methods::migrated_b0e789528ae6079dc13a, None),
        "getMinDamage" => install::<f32>(lua, row, "setMinDamage",
            crate::native_methods::migrated_6ea893b13f4ab833cf0c, None),
        "getMinimumSwingTime" => install::<f32>(lua, row, "setMinimumSwingTime",
            crate::native_methods::migrated_11854afe13b6562157dc, None),
        "getNPCSoundBoost" => install::<f32>(lua, row, "setNPCSoundBoost",
            crate::native_methods::migrated_d368dd599c1003f7c82b, None),
        "getOtherCharacterVolumeBoost" => install::<f32>(lua, row, "setOtherCharacterVolumeBoost",
            crate::native_methods::migrated_e522f564ad5edc2c285a, None),
        "getPhysicsObject" => install::<Option<mlua::String>>(lua, row, "setPhysicsObject",
            |slot, value| {
            let mut text = slot.as_ref().map(Text);
            crate::native_methods::migrated_d3bb52d708791ca94d12(&mut text, value.as_ref().map(Text));
            *slot = text.map(|v| v.0.clone());
        }, Some(|slot| crate::native_methods::migrated_949b5a5875a5f6e90fc6(&slot.as_ref().map(Text)).map(|v| v.0.clone()))),
        "getPushBackMod" => install::<f32>(lua, row, "setPushBackMod",
            crate::native_methods::migrated_92bd3628d1e16299cef9, None),
        "getSoundRadius" => install::<i32>(lua, row, "setSoundRadius",
            crate::native_methods::migrated_01d52643a9fdc2c8051d, None),
        "getSoundVolume" => install::<i32>(lua, row, "setSoundVolume",
            crate::native_methods::migrated_85e087975df97de25d9a, None),
        "getSplatNumber" => install::<i32>(lua, row, "setSplatNumber",
            crate::native_methods::migrated_005cb0bf70061bb9a840, None),
        "getSwingAmountBeforeImpact" => install::<f32>(lua, row, "setSwingAmountBeforeImpact",
            crate::native_methods::migrated_a8027fafdd85beff9183, None),
        "getSwingAnim" => install::<Option<mlua::String>>(lua, row, "setSwingAnim",
            |slot, value| {
            let mut text = slot.as_ref().map(Text);
            crate::native_methods::migrated_f3701ca9d9cf5642250e(&mut text, value.as_ref().map(Text));
            *slot = text.map(|v| v.0.clone());
        }, None),
        "getSwingSound" => install::<Option<mlua::String>>(lua, row, "setSwingSound",
            |slot, value| {
            let mut text = slot.as_ref().map(Text);
            crate::native_methods::migrated_ef88024c1cbe8e33fdfd(&mut text, value.as_ref().map(Text));
            *slot = text.map(|v| v.0.clone());
        }, None),
        "getSwingTime" => install::<f32>(lua, row, "setSwingTime",
            crate::native_methods::migrated_8f9d1bd36ceb623f5bb3, None),
        "getToHitModifier" => install::<f32>(lua, row, "setToHitModifier",
            crate::native_methods::migrated_64d52df86ace47ea7e2f, None),
        "getWeaponSprite" => install::<Option<mlua::String>>(lua, row, "setWeaponSprite",
            |slot, value| {
            let mut text = slot.as_ref().map(Text);
            crate::native_methods::migrated_d84288ae2c24b9d86446(&mut text, value.as_ref().map(Text));
            *slot = text.map(|v| v.0.clone());
        }, None),
        "getWeaponWeight" => install::<f32>(lua, row, "setWeaponWeight",
            crate::native_methods::migrated_3ebed6ca6f69ec2a8787, Some(crate::native_methods::migrated_14f75fe8816d9009c8a9)),
        "isAlwaysKnockdown" => install::<bool>(lua, row, "setAlwaysKnockdown",
            crate::native_methods::migrated_ea82a7c849c622ba8e4f, Some(crate::native_methods::migrated_7f70b888b8e7e3ac30c6)),
        "isAngleFalloff" => install::<bool>(lua, row, "setAngleFalloff",
            crate::native_methods::migrated_d76fc43b4f502ffe76eb, Some(crate::native_methods::migrated_67d47bd71fdeea716ce5)),
        "isCantAttackWithLowestEndurance" => install::<bool>(lua, row, "setCantAttackWithLowestEndurance",
            crate::native_methods::migrated_67affe669053e4bc4b26, Some(crate::native_methods::migrated_814e7b6d7883c09a0a1b)),
        "isKnockBackOnNoDeath" => install::<bool>(lua, row, "setKnockBackOnNoDeath",
            crate::native_methods::migrated_9815415133898f4601d4, Some(crate::native_methods::migrated_aa6c839205b5ec3bfdc9)),
        "isMultipleHitConditionAffected" => install::<bool>(lua, row, "setMultipleHitConditionAffected",
            crate::native_methods::migrated_b3ce2c0a5171baf188b3, Some(crate::native_methods::migrated_fd40a4dedb0f952da735)),
        "isRangeFalloff" => install::<bool>(lua, row, "setRangeFalloff",
            crate::native_methods::migrated_6fd0dd9051cc95ae1bd7, Some(crate::native_methods::migrated_13b456291730a7041c12)),
        "isRanged" => install::<bool>(lua, row, "setRanged",
            crate::native_methods::migrated_9335a42c752e805f94a4, Some(crate::native_methods::migrated_15365efd854175d3d14b)),
        "isShareEndurance" => install::<bool>(lua, row, "setShareEndurance",
            crate::native_methods::migrated_a1bcab8ee0d142b3c110, Some(crate::native_methods::migrated_127c493e99723612f1e8)),
        "isSplatBloodOnNoDeath" => install::<bool>(lua, row, "setSplatBloodOnNoDeath",
            crate::native_methods::migrated_dc6ea628152f7eb3965f, Some(crate::native_methods::migrated_5e467d81944b22201637)),
        "isUseEndurance" => install::<bool>(lua, row, "setUseEndurance",
            crate::native_methods::migrated_ace5c4ce54a97dc90b59, Some(crate::native_methods::migrated_3e800f9db8ead5f7a885)),
        _ => Ok(()),
    }
}

impl ScriptValue<'_> {
    fn write(self, table: &mlua::Table, name: &str, text: Option<&str>) -> mlua::Result<()> {
        match self {
            Self::Int(n) => table.raw_set(name, text.and_then(|s| s.parse().ok()).unwrap_or(n)),
            Self::Bool(b) => table.raw_set(name, text.map(|s| s.eq_ignore_ascii_case("true")).unwrap_or(b)),
            Self::Float(x) => {
                let parsed = text.and_then(|s| s.trim_end_matches(['f', 'F']).parse::<f32>().ok());
                table.raw_set(name, parsed.unwrap_or(x))
            }
            Self::Text(s) => table.raw_set(name, text.or(s)),
        }
    }
}

impl Definitions {
    pub(in crate::server) fn property_defaults(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let methods = lua.create_table()?;
        for &(parameter, getter, fallback) in SCRIPT_PROPERTIES {
            let row = lua.create_table()?;
            fallback.write(&row, "default", None)?;
            row.raw_set("parameter",parameter)?;
            row.raw_set("valueKind",match fallback {
                ScriptValue::Int(_)=>"int",ScriptValue::Bool(_)=>"bool",
                ScriptValue::Float(_)=>"float",ScriptValue::Text(_)=>"text",
            })?;
            item_scalar_accessors(lua, &row, getter)?;
            methods.raw_set(getter, row)?;
        }
        Ok(methods)
    }
}

#[derive(Clone)]
pub(in crate::server) struct Definition {
    script_source: &'static str,
    script_values: Vec<(usize, String)>,
    sound_parameters: Vec<(String, String)>,
    pub(super) cake_title: Option<String>,
    evolved_recipes: Vec<String>,
    palette_choices: Vec<String>,
    vehicle_models: Vec<[String; 3]>,
    recipe_fields: Vec<(u8, String)>,
    attribute_fields: Vec<(u8, String)>,
    sound_map: Vec<(String, String)>,
    pub(in crate::server) food_type: Option<String>,
    pub name: String,
    pub category: String,
    pub media_category: Option<String>,
    pub equipment: Option<Box<Equipment>>,
    pub mechanics: Option<Mechanics>,
    normal_rgb: [u8; 3],
    palette: Option<Palette>,
    indexed: Option<Box<IndexedModels>>,
    pub tags: Vec<String>,
    pub maximum: u8,
    pub(super) bandage_power: f32,
    pub(in crate::server) after_use: Option<String>,
    pub(super) after_cleaning: Option<String>,
    pub hidden: bool,
    pub drain: Option<Drain>,
    pub replacement: Option<String>,
    pub family: &'static str,
    pub alarm: Option<(String, u16)>,
    pub radio: Option<radio::Spec>,
    pub padlock: bool,
    pub digital_padlock: bool,
    pub(in crate::server) weight: u32,
    pub(in crate::server) food: Option<Food>,
    book: Option<documents::Book>,
    map_id: Option<String>,
    pub(super) wearable_model: Option<String>,
    hand_models: [Option<Box<HandModel>>; 2],
    eyewear: Option<eyewear::Script>,
    pub(super) bag_variant: Option<String>,
    pub(super) bag_option: Option<String>,
    pub(in crate::server) bag_submenu: Option<String>,
    pub(in crate::server) bag_covers_back: bool,
    pub(super) simple: bool,
    pub(super) craft_plain: bool,
    pub(super) fluid: Option<fluid::Spec>,
    pub(super) loot: loot::Attributes,
    pub(super) bag: Option<BagSpec>,
}

pub(in crate::server) struct ItemState<'a> {
    pub alarm: Option<Alarm>,
    pub wet_cooldown: Option<f32>,
    pub item_capacity: f32,
    pub mechanics: Option<Mechanics>,
    pub normal_rgb: Option<[u8; 3]>,
    pub saved_rgba: Option<[u8; 4]>,
    pub(super) custom_tint: Option<[u8; 3]>,
    pub model_index: Option<i32>,
    pub radio: Option<radio::State>,
    pub animal: Option<animal::State>,
    pub key: Option<(i32, i8)>,
    pub definition: &'a Definition,
    pub condition: u8,
    pub weight: u32,
    pub uses: i32,
    pub favorite: bool,
    pub activated: bool,
    pub(super) base_end: usize,
    pub(super) flags_at: usize,
    pub(super) flags: u32,
    pub repaired: u16,
    pub custom_name: Option<String>,
    pub recipe_title: Option<String>,
    pub print_title: Option<String>,
    pub print_keys: Option<(&'a str, &'a str, &'a str)>,
    pub recorded: Option<&'a recording::Recording>,
    pub fluid: Option<fluid::Contents<'a>>,
    pub(super) craft_counts: Option<&'a [(String, u8)]>,
    pub no_label: bool,
    pub(super) packed_jars: Option<u8>,
    pub food: Option<Food>,
    pub book: Option<documents::Book>,
    pub map: Option<documents::PaperMap>,
    pub map_media: Option<String>,
}
const SAVED_WORLD_ROTATION: u32 = 1 << 30;
// v251 standard color order. Each channel is the decoded byte
// from truncating (f32 * 255 - 128) toward zero, then adding 128.
// A color callback uses control 120 for the index, never mutable RGB.
const PALETTE_RGB: [u32; 142] = [
    0xffffff, 0xc0c0c0, 0x808080, 0xff0000, 0x800000, 0xffff00, 0x808000, 0x00ff00,
    0x008000, 0x00ffff, 0x008080, 0x0000ff, 0x000080, 0xff00ff, 0x800080, 0xffa400,
    0xffc0ca, 0xa42b2b, 0xdcdcdc, 0xd2d2d2, 0xa9a9a9, 0x6a6a6a, 0x788799, 0x708090,
    0x2f5050, 0xcd5d5d, 0xef8080, 0xf98072, 0xe9957a, 0xff9f7a, 0xdc143c, 0xb12222,
    0x8a0000, 0xffb6c1, 0xff6ab4, 0xff1492, 0xc61685, 0xdb7092, 0xff7f51, 0xff6347,
    0xff4600, 0xff8b00, 0xffd600, 0xffffdf, 0xfff9cd, 0xf9f9d2, 0xffeed4, 0xffe3b5,
    0xffdab8, 0xede8aa, 0xefe68b, 0xbcb76c, 0xe6e6f9, 0xd7bed7, 0xdd9fdd, 0xed82ed,
    0xda70d5, 0xb955d2, 0x9270db, 0x663399, 0x892ce1, 0x9300d2, 0x9932cc, 0x8a008a,
    0x4b0082, 0x6b5bcd, 0x483d8a, 0x7b69ed, 0xacff2f, 0x7fff00, 0x7cfb00, 0x32cd32,
    0x97fa97, 0x90ed90, 0x00f99a, 0x00ff7f, 0x3cb371, 0x2e8a57, 0x228a22, 0x006400,
    0x9acd32, 0x6c8e23, 0x556c2f, 0x66cdaa, 0x8fbb8a, 0x20b1aa, 0x008a8a, 0xdfffff,
    0xaeeded, 0x7fffd3, 0x41dfd0, 0x48d1cc, 0x00ced1, 0x609e9f, 0x4782b4, 0xafc4de,
    0xafdfe6, 0xacd7e6, 0x86ceeb, 0x86cef9, 0x00beff, 0x1f90ff, 0x6494ec, 0x426ae0,
    0x0000cd, 0x00008a, 0x191970, 0xfff8dc, 0xffebcd, 0xffe3c4, 0xffdeac, 0xf5deb3,
    0xdeb886, 0xd2b48b, 0xbb8f8f, 0xf4a360, 0xdaa420, 0xb8850b, 0xcd853f, 0xd26a1f,
    0x8a4613, 0x9f532d, 0xfff9f9, 0xefffef, 0xf5fff9, 0xefffff, 0xeff8ff, 0xf8f8ff,
    0xf5f5f5, 0xfff5ed, 0xf5f5dc, 0xfcf5e6, 0xfff9ef, 0xffffef, 0xf9ebd6, 0xf9efe6,
    0xffeff5, 0xffe3e0, 0xab545e, 0x3c2f23, 0xaf6500, 0xcd3d48,
];
#[derive(Clone, Copy)]
enum Palette {
    Standard,
    Fabric,
    Paint,
    Plane,
}
impl Palette {
    fn callback(name: &str, value: &str) -> Option<Self> {
        match (name, value.strip_prefix("ItemCodeOnCreate.")?) {
            ("UmbrellaTINTED" | "GuitarPick" | "Rubberducky" | "ToyCar" | "Thread" | "WaterDish", "onCreateRandomColor") => Some(Self::Standard),
            ("Lipstick", "onCreateLipstick") | ("Yarn" | "FabricRoll_Cotton", "onCreateFabricRoll") => Some(Self::Fabric),
            ("SprayPaint", "onCreateSprayPaint") => Some(Self::Paint),
            ("ToyPlane", "onCreateToyPlane") => Some(Self::Plane),
            _ => None,
        }
    }
    fn weights(self) -> &'static [(u8, u32)] {
        match self {
            Self::Standard => &[],
            Self::Fabric => &[(3, 30), (14, 30), (8, 10), (11, 10), (9, 10), (20, 10)],
            Self::Paint => &[(20, 10), (0, 10), (3, 10), (11, 10), (8, 10)],
            Self::Plane => &[(20, 10), (0, 10), (3, 10), (11, 10), (8, 10), (43, 10), (80, 10)],
        }
    }
    fn draw_color(self, random: &mut loot::Random) -> io::Result<u8> {
        let weights = self.weights();
        if weights.is_empty() {
            // GetRandomColor passes size - 1 as the exclusive bound.
            return Ok(random.below((PALETTE_RGB.len() - 1) as u32)? as u8);
        }
        let mut roll = random.below(weights.iter().map(|&(_, n)| n).sum())?;
        for &(index, weight) in weights {
            if roll < weight {
                return Ok(index);
            }
            roll -= weight;
        }
        Err(invalid())
    }
    fn channels(self, index: u8) -> Option<[u8; 3]> {
        let weights = self.weights();
        if usize::from(index) >= PALETTE_RGB.len() - 1
            || !weights.is_empty() && !weights.iter().any(|&(i, _)| i == index)
        {
            return None;
        }
        let [_, r, g, b] = PALETTE_RGB[usize::from(index)].to_be_bytes();
        Some([r, g, b])
    }
}
#[derive(Clone)]
struct HandModel {
    model: String,
    mask: String,
}
impl HandModel {
    const ALTERNATES: [&'static str; 2] = ["RightHand", "LeftHand"];
    fn from_replacement(pair: &str) -> Option<Box<Self>> {
        let mut parts = pair.split_ascii_whitespace();
        let model = parts.next()?;
        let mask = parts.next()?;
        if parts.next().is_some() || model.len() > 128 || mask.len() > 128
            || !crate::server::strings::variable(model)
            || !crate::server::strings::variable(mask)
        {
            return None;
        }
        Some(Box::new(Self { model: model.to_owned(), mask: mask.to_owned() }))
    }
    fn script_replacement(&self, lua: &mlua::Lua, slot: usize) -> mlua::Result<mlua::Table> {
        let row = lua.create_table()?;
        row.raw_set("clothingItemName", self.model.as_str())?;
        row.raw_set("maskVariableName", ["RightHandMask", "LeftHandMask"][slot])?;
        row.raw_set("maskVariableValue", self.mask.as_str())?;
        Ok(row)
    }
}
// Static model lists are an independent visual path. No avatar,
// clothing asset texture set or optional client textures are needed.
#[derive(Clone, Default)]
struct IndexedModels {
    held: Vec<String>,
    world: Vec<String>,
    icons: Vec<String>,
    default_held: Option<String>,
    default_world: Option<String>,
}
impl IndexedModels {
    fn vessel(name: &str) -> bool {
        matches!(name, "Mugl" | "CanteenMilitary" | "CanteenMilitaryFull" | "Canteen")
    }
    fn eligible(family: &str, name: &str) -> bool {
        family == "normal" && Self::vessel(name) || matches!((family, name),
            ("normal", "CocktailUmbrella" | "MilitaryMedal" | "Crystal" | "Crystal_Large"
                | "Clitter" | "LargeStone" | "Badge" | "DogTag_Pet" | "DogTag_Pet_Blank" | "Pillow_Heart"
                | "Pillow_Star" | "ToyBadge")
            | ("container", "Wallet" | "Wallet_Female" | "Wallet_Male" | "KeyRing_Kitty")
            | ("literature", "MagazineCrossword" | "MagazineWordsearch" | "Note" | "Card_Christmas" | "Card_Valentine")
            | ("food", "Cereal" | "HotDrink")
            | ("key", "Key1")
        )
    }
    fn model_field(&mut self, key: &str, value: &str) -> io::Result<bool> {
        let values = match key {
            "StaticModelsByIndex" => &mut self.held,
            "WorldStaticModelsByIndex" => &mut self.world,
            "IconsForTexture" => &mut self.icons,
            "StaticModel" => {
                self.default_held = Some(value.to_owned());
                return Ok(false);
            }
            "WorldStaticModel" => {
                self.default_world = Some(value.to_owned());
                return Ok(false);
            }
            _ => return Ok(false),
        };
        if !values.is_empty() {
            return Err(invalid());
        }
        for entry in value.trim_end_matches(';').split(';') {
            let entry = crate::server::strings::trimmed(entry);
            if entry.is_empty() || entry.len() > 256 || entry.chars().any(char::is_control)
                || values.len() >= 141
            {
                return Err(invalid());
            }
            values.push(entry.to_owned());
        }
        Ok(true)
    }
    fn model_count(&self) -> Option<usize> {
        let size = self.held.len().max(self.world.len());
        (size != 0 && (self.held.is_empty() || self.held.len() == size)
            && (self.icons.is_empty() || self.icons.len() >= size))
            .then_some(size)
    }
    fn script_models(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let models = lua.create_table()?;
        for (name, list) in [
            ("StaticModelsByIndex", &self.held),
            ("WorldStaticModelsByIndex", &self.world),
            ("IconsForTexture", &self.icons),
        ] {
            if !list.is_empty() {
                models.raw_set(name, lua.create_sequence_from(list.iter().map(String::as_str))?)?;
            }
        }
        models.raw_set("StaticModel", self.default_held.as_deref())?;
        models.raw_set("WorldStaticModel", self.default_world.as_deref())?;
        Ok(models)
    }
}
impl Definition {
    pub(super) fn appearance_draw(&self, random: &mut loot::Random) -> io::Result<Option<u8>> {
        if let Some(models) = &self.indexed {
            let count = models.model_count().ok_or_else(invalid)?;
            return Ok(Some(random.below(count as u32)? as u8));
        }
        self.palette.map(|p| p.draw_color(random)).transpose()
    }
    fn initialize_color(&self, index: u8, data: &mut Vec<u8>) -> Option<()> {
        let rgb = self.palette?.channels(index)?;
        let packed = rgb.map(|v| v.wrapping_sub(128));
        let mut flags = 0x0200_2000u32;
        if let Some(drain) = self.drain {
            let uses = drain.max_uses();
            if drain.custom_mass(self.weight, uses).is_some() {
                return None;
            }
            if uses != 1 {
                data[7] |= 1;
                data.splice(8..8, uses.to_be_bytes());
            }
        }
        if rgb != [255; 3] {
            data[7] |= 16;
            data.extend(packed);
            data.push(127);
            flags |= 2048;
        }
        data.extend(flags.to_be_bytes());
        if flags & 2048 != 0 {
            data.extend(packed);
        }
        data.extend(0f32.to_be_bytes());
        Some(())
    }
}
fn valid_world_rotation(angles: &[u8]) -> bool {
    angles.len() == 12 && angles.as_chunks::<4>().0.iter()
        .all(|&raw| (0.0..=360.0).contains(&f32::from_be_bytes(raw)))
}

impl ItemState<'_> {
    // Only stock fabric draws can transfer a tint to a crafted item.
    // A crafted Doily has no independent palette selection or C120.
    pub(super) fn yarn_tint(&self, data: &[u8]) -> Option<[u8; 3]> {
        let rgb = self.custom_tint?;
        if self.definition.name != "Yarn" || !matches!(self.definition.palette, Some(Palette::Fabric))
            || self.condition != self.definition.maximum || self.favorite || self.repaired != 0
            || data.get(7) != Some(&0x50) || self.flags != 0x0200_2800 || self.uses != 1
            || data.get(self.flags_at + 7..)? != [0; 4]
            || !Palette::Fabric.weights().iter().any(|&(id, _)| Palette::Fabric.channels(id) == Some(rgb))
        { return None; }
        Some(rgb)
    }

    pub(in crate::server) fn is_custom_weight(&self) -> bool {
        self.flags & 128 != 0
    }
}
impl Definition {
    pub(in crate::server) fn bandage_power(&self) -> f32 {
        self.bandage_power
    }

    pub(super) fn dirty_strip(&self) -> bool {
        let Some(base) = self.name.strip_suffix("Dirty") else { return false; };
        !self.simple && !self.hidden && self.family == "normal"
            && matches!(base, "RippedSheets" | "DenimStrips" | "LeatherStrips")
            && self.bandage_power == 0.5
            && self.tags.iter().any(|t| t == "base:reusablebandage")
            && self.after_cleaning.as_deref().and_then(|name| name.strip_prefix("Base.")) == Some(base)
    }

    fn capture_property(&mut self, name: &str, value: &str) {
        if name.eq_ignore_ascii_case("VehiclePartModel") {
            let mut fields = value.split_ascii_whitespace();
            if let (Some(part), Some(slot), Some(model), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            {
                self.vehicle_models.push([part.to_owned(), slot.to_owned(), model.to_owned()]);
            }
            return;
        }
        if name.eq_ignore_ascii_case("SoundParameter") {
            let mut fields=value.split_ascii_whitespace();
            if let (Some(key),Some(text))=(fields.next(),fields.next()) {
                self.sound_parameters.push((key.to_owned(),text.to_owned()));
            }
            return;
        }
        if name.eq_ignore_ascii_case("Palettes") {
            let names = value.trim_end_matches('/');
            if !names.is_empty() || value.is_empty() {
                self.palette_choices.extend(names.split('/').map(|v| v.trim().to_owned()));
            }
            return;
        }
        if name.eq_ignore_ascii_case("EvolvedRecipe") {
            self.evolved_recipes.extend(value.trim_end_matches(';').split(';').map(|v|v.trim().to_owned()));
            return;
        }
        // Keep declaration order for overlapping replacement keys.
        let recipe_field = match name.to_ascii_lowercase().as_str() {
            "replaceonuseon" => Some(1),
            "replacetypes" => Some(2),
            "researchablerecipes" => Some(3),
            _ => None,
        };
        if let Some(kind) = recipe_field {
            self.recipe_fields.push((kind, value.trim().to_owned()));
            return;
        }
        if name.eq_ignore_ascii_case("SoundMap") {
            let mut pair = value.split_ascii_whitespace();
            if let (Some(id), Some(sound), None) = (pair.next(), pair.next(), pair.next()) {
                self.sound_map.push((id.to_owned(), sound.to_owned()));
            }
            return;
        }
        if name.ends_with("Sound") && crate::server::strings::nonblank(Some(value)).is_none() {
            return;
        }
        let attribute = match name.to_ascii_lowercase().as_str() {
            "sharpness" => Some(0),
            "headcondition" => Some(1),
            "headconditionmax" => Some(2),
            "quality" => Some(3),
            "timesheadrepaired" => Some(4),
            "originx" => Some(5),
            "originy" => Some(6),
            "originz" => Some(7),
            _ => None,
        };
        if let Some(id) = attribute {
            self.attribute_fields.push((id, value.trim().to_owned()));
            if id == 1 {
                self.attribute_fields.push((4, "0".to_owned()));
            }
            return;
        }
        if name.eq_ignore_ascii_case("KeepOnDeplete") {
            // Both aliases assign the same field in source order.
            let inverse = if value.trim().eq_ignore_ascii_case("true") { "false" } else { "true" };
            self.capture_property("DisappearOnUse", inverse);
            return;
        }
        if name.eq_ignore_ascii_case("FoodType") {
            self.food_type = Some(value.trim().to_owned());
        }
        let key = name.to_ascii_lowercase();
        let start = SCRIPT_PROPERTIES.partition_point(|p| p.0 < key.as_str());
        for (index, property) in SCRIPT_PROPERTIES.iter().enumerate().skip(start) {
            if property.0 != key.as_str() { break; }
            self.script_values.push((index, value.trim().to_owned()));
        }
    }

    pub(in crate::server::inventory) fn drink_ticks(&self, drink: super::Beverage, ml: u32) -> u64 {
        let kind = self.script_values.iter().rev().find_map(|(i, raw)| {
            (SCRIPT_PROPERTIES[*i].0 == "eattype").then_some(raw.as_str())
        });
        if kind == Some("popcan") { return 160; }
        let hunger = drink.effects[1].abs() * (ml as f32 / 1000.);
        if hunger == 0. { 460 } else if hunger >= 80. { 696 } else if hunger >= 30. { 464 } else { 232 }
    }

    pub(super) fn bag_run_delta(&self) -> Option<f32> {
        self.bag.as_ref()?;
        let speed = self.script_values.iter().rev().find_map(|(i, raw)| {
            (SCRIPT_PROPERTIES[*i].0 == "runspeedmodifier").then_some(raw)
        });
        let modifier = speed.map_or(Some(1.), |s| s.parse::<f32>().ok())?;
        modifier.is_finite().then_some(modifier - 1.)
    }
    pub(super) fn tool_wear_chance(&self, factor: u32, skill: u32) -> Option<u32> {
        if self.family != "normal" || !self.craft_plain || !matches!(factor, 1 | 2 | 3 | 6)
            || skill > 20 { return None; }
        let configured = self.script_values.iter().rev().find_map(|(index, text)| {
            (SCRIPT_PROPERTIES[*index].0 == "conditionlowerchanceonein").then_some(text)
        });
        let base = configured.map_or(Some(10), |s| s.parse::<u32>().ok())?;
        base.checked_mul(factor)?.checked_add(skill)
    }

    pub(super) fn wear_effects(&self) -> (f32, f32) {
        let mut discomfort = 0.;
        let mut defense = 0.;
        for (index, value) in &self.script_values {
            let target = match SCRIPT_PROPERTIES[*index].0 {
                "discomfortmodifier" => &mut discomfort,
                "corpsesicknessdefense" => &mut defense,
                _ => continue,
            };
            if let Ok(modifier) = value.parse::<f32>() && modifier.is_finite() {
                *target = modifier;
            }
        }
        (discomfort, defense)
    }

    pub(in crate::server) fn script_fields(&self, lua: &mlua::Lua) -> mlua::Result<Option<mlua::Table>> {
        let fields = lua.create_table_with_capacity(0, self.script_values.len() + 2)?;
        fields.raw_set("scriptFile",format!("{}.txt",self.script_source))?;
        if !self.sound_parameters.is_empty() {
            let entries=lua.create_table_with_capacity(0,self.sound_parameters.len())?;
            for (name,text) in &self.sound_parameters {
                entries.raw_set(name.as_str(),text.as_str())?;
            }
            fields.raw_set("soundParameters",entries)?;
        }
        if !self.palette_choices.is_empty() {
            fields.raw_set("paletteChoices",lua.create_sequence_from(self.palette_choices.iter().map(String::as_str))?)?;
        }
        if !self.evolved_recipes.is_empty() {
            fields.raw_set("evolvedRecipes",lua.create_sequence_from(self.evolved_recipes.iter().map(String::as_str))?)?;
        }
        if !self.vehicle_models.is_empty() {
            let models = lua.create_table_with_capacity(self.vehicle_models.len(), 0)?;
            for [part, slot, model] in &self.vehicle_models {
                let entry = lua.create_table_with_capacity(0, 3)?;
                entry.raw_set("partId", part.as_str())?;
                entry.raw_set("partModelId", slot.as_str())?;
                entry.raw_set("modelId", model.as_str())?;
                models.raw_push(entry)?;
            }
            fields.raw_set("vehiclePartModels", models)?;
        }
        self.loot_fields(&fields)?;
        if self.food.is_some() && let Some((length, weight, factor)) = Food::fish_profile(&self.name) {
            let profile = lua.create_table_with_capacity(3, 0)?;
            profile.raw_set(1, length)?;
            profile.raw_set(2, weight)?;
            profile.raw_set(3, factor)?;
            fields.raw_set("fishProfile", profile)?;
        }
        if self.food.is_some_and(|f| f.byproduct && f.cant_eat) {
            fields.raw_set("isDung", true)?;
        }
        if let Some(f) = self.food && f.script_power != 0 {
            fields.raw_set("getPoisonPower", f32::from(f.script_power))?;
        }
        if let Some(models) = &self.indexed {
            fields.raw_set("indexedModels", models.script_models(lua)?)?;
        }
        if self.simple && self.bag.is_some() {
            for (slot, key) in ["replacePrimaryHand", "replaceSecondHand"].into_iter().enumerate() {
                if let Some(model) = &self.hand_models[slot] {
                    fields.raw_set(key, model.script_replacement(lua, slot)?)?;
                }
            }
        }
        if !self.sound_map.is_empty() {
            let sounds = lua.create_table_with_capacity(0, self.sound_map.len())?;
            for (id, sound) in &self.sound_map {
                sounds.raw_set(id.as_str(), sound.as_str())?;
            }
            fields.raw_set("sounds", sounds)?;
        }
        if let Some(spec) = &self.fluid {
            spec.script_fields(lua, &fields)?;
        }
        if !self.attribute_fields.is_empty() {
            let values = lua.create_table_with_capacity(self.attribute_fields.len() * 2, 0)?;
            for (id, value) in &self.attribute_fields {
                values.raw_push(*id)?;
                values.raw_push(value.as_str())?;
            }
            fields.raw_set("attributes", values)?;
        }
        if let Some(drain)=&self.drain {
            fields.raw_set("ticksPerEquipUse",drain.ticks)?;
        }
        for (index, text) in &self.script_values {
            let (_, getter, kind) = SCRIPT_PROPERTIES[*index];
            kind.write(&fields, getter, Some(text.as_str()))?;
        }
        if !self.recipe_fields.is_empty() {
            let rules = lua.create_table_with_capacity(self.recipe_fields.len() * 2, 0)?;
            for (i, (kind, text)) in self.recipe_fields.iter().enumerate() {
                rules.raw_set(2 * i + 1, *kind)?;
                rules.raw_set(2 * i + 2, text.as_str())?;
            }
            fields.raw_set("recipeFields", rules)?;
        }
        Ok(Some(fields))
    }

    pub(in crate::server) fn has_empty_alias(&self) -> bool {
        self.fluid.as_ref().is_some_and(|fluid| fluid.alias)
    }

    // The lamp supply ledger gives the untinted Base item its own 300 g
    // material class. It only admits live bulbs with the stock wet timer.
    pub(super) fn white_bulb(&self) -> bool {
        self.simple
            && self.name == "LightBulb"
            && self.family == "normal"
            && self.maximum == 100
            && self.weight == 300
    }

    pub(super) fn lamp_tint(&self) -> Option<crate::server::lamps::Tint> {
        if self.simple && self.family == "normal" && self.maximum == 10 && self.weight == 300 {
            return crate::server::lamps::Tint::named(&self.name);
        }
        None
    }

    pub(in crate::server) fn script_map_id(&self) -> Option<&str> {
        self.map_id.as_deref()
    }
    // In the dedicated script environment no client LootMaps.Init table
    // is installed. MapDefinitions.pickRandom returns its fallback ID.
    fn initial_map_id(&self) -> Option<&str> {
        self.script_map_id()
            .or_else(|| (self.family == "map" && self.name == "Map").then_some("Default"))
    }
    pub(in crate::server) fn literature(&self) -> Option<&documents::Book> {
        self.book.as_ref()
    }
    // The private catalogue can resolve a subject and issue in
    // the VM without claiming an authenticated display label for
    // a saved item. Only script_preview calls this encoder.
    pub(super) fn preview_publication(&self, registry: u16, handle: i32) -> Option<Vec<u8>> {
        if self.loot.publication.is_none() || self.hidden || handle >= 0 {
            return None;
        }
        let mut bytes = registry.to_be_bytes().to_vec();
        bytes.push(255);
        bytes.extend(handle.checked_neg()?.to_be_bytes());
        if self.family == "normal" && matches!(
            (self.name.as_str(), self.loot.publication?, self.indexed.is_some()),
            ("DogTag_Pet", "onCreateDogTagPet", true) | ("SnowGlobe", "onCreateSnowGlobe", false)
                | ("Badge", "onCreateIDCard", true)
                | ("CreditCard" | "CreditCard_Stolen", "onCreateIDCard", false)
        ) {
            bytes.push(0);
            return Some(bytes);
        }
        // Hollow editions run the book callback on a container.
        // Do not turn the script-only label into saved ownership.
        if self.family == "container" && self.loot.publication == Some("onCreateSubjectBook") {
            let bag = self.bag?;
            if !bag.restricted || bag.slot.is_some() || bag.acceptance != Acceptance::Any
                || bag.capacity != 2 || bag.size != 1600 || bag.reduction != 0
                || self.weight != 1000 || self.wearable_model.is_some()
                || !self.tags.iter().any(|tag| tag == "base:bagsfillexception")
            {
                return None;
            }
            bytes.push(0x40);
            bytes.extend(0x0200_0000u32.to_be_bytes());
            bag.write_empty(&mut bytes, &self.name)?;
            return Some(bytes);
        }
        let book = self.book.as_ref()?;
        if self.family != "literature" || book.writable || !book.skill.is_empty()
            || book.recipes.is_some() || book.pages != -1 || self.indexed.is_some()
        {
            return None;
        }
        bytes.push(0x40);
        bytes.extend(0x0200_0000u32.to_be_bytes());
        book.encode(&mut bytes);
        Some(bytes)
    }

    pub(in crate::server) fn equip_location(&self) -> Option<&'static str> {
        if let Some(slot) = self.cosmetic_slot() {
            return Some(clothing::BAG_LOCATIONS[slot]);
        }
        Some(clothing::BAG_LOCATIONS[self.bag?.slot?])
    }
    // The carrier has a clothing asset for its held shape, without
    // a wearable body location. Never assign it a synthetic slot.
    fn hand_carrier(&self) -> bool {
        let [Some(right), Some(left)] = &self.hand_models else {
            return false;
        };
        self.family == "container" && self.bag.is_some_and(|b| b.slot.is_none() && !b.restricted)
            && !self.tags.iter().any(|t| matches!(t.as_str(), "base:firearmloot" | "base:ammocase"))
            && right.mask == "holdingbagright" && left.mask == "holdingbagleft"
            && left.model == right.model.replace("_RHand", "_LHand")
            && self.wearable_model.as_deref().is_some_and(|base| {
                matches!(base, "Bag_GardenBasket_RHand" | "Bag_PicnicBasket_RHand"
                    | "Bag_ProtectiveCase_RHand" | "Bag_ProtectiveCase_RHand_Green"
                    | "Bag_ProtectiveCaseSmall_RHand" | "Bag_ProtectiveCaseSmall_RHand_Green"
                    | "Bag_ProtectiveCaseBulky_RHand" | "Bag_ProtectiveCaseBulky_RHand_Green"
                    | "Bag_ProtectiveCaseBulky_RHand_Hazard") && right.model == base
                    || base == "Bag_DoctorBag" && right.model == "Bag_DoctorBag_RHand"
            })
    }
    pub(in crate::server) fn hand_alternate<'a>(
        &'a self,
        slot: usize,
        image: &Visual,
    ) -> Option<(&'static str, &'a str)> {
        if !self.simple || self.bag?.restricted || image.full.strip_prefix("Base.")? != self.name
            || image.decal.is_some() || image.base != -1 || image.choice != -1
        {
            return None;
        }
        let prior = if image.alternate.is_empty() {
            self.wearable_model.as_deref()?
        } else {
            let prior = HandModel::ALTERNATES.iter().position(|&label| label == image.alternate)?;
            self.hand_models[prior].as_deref()?.model.as_str()
        };
        if prior != image.model {
            return None;
        }
        let replacement = self.hand_models.get(slot)?.as_deref()?;
        Some((HandModel::ALTERNATES[slot], replacement.model.as_str()))
    }

    pub(super) fn fishing_preview(&self) -> bool {
        self.food.is_some() && (self.name == "Chum" || Food::fish_profile(&self.name).is_some())
    }
    fn carcass_preview(&self) -> bool {
        self.family == "food" && self.name == "CorpseAnimal" && self.category == "Corpse"
            && self.tags.iter().any(|tag| tag == "base:animalcorpse")
            && self.food.is_some_and(|food| food.base == 0. && !food.cookable
                && (food.fresh,food.rotten)==(5,7))
    }
    pub(super) fn detached_food(&self) -> bool {
        self.fishing_preview() || self.carcass_preview()
    }
    fn field(&mut self, key: &str, value: &str, stock_loot: bool) -> io::Result<()> {
        if stock_loot && self.family == "normal" && matches!(self.name.as_str(), "PetrolCan" | "JerryCan")
            && matches!(key, "ReplaceInPrimaryHand" | "ReplaceInSecondHand")
        {
            self.hand_models[usize::from(key == "ReplaceInSecondHand")] =
                HandModel::from_replacement(value);
            self.simple = false;
            return Ok(());
        }
        if stock_loot && IndexedModels::eligible(self.family, &self.name)
            && self.indexed.get_or_insert_with(Default::default).model_field(key, value)?
        {
            return Ok(());
        }
        if stock_loot && matches!(self.family, "normal" | "drainable")
            && key == "OnCreate" && let Some(palette) = Palette::callback(&self.name, value)
        {
            self.palette = Some(palette);
            return Ok(());
        }
        if stock_loot && self.family == "normal" && key == "OnCreate"
            && (fluid::Spec::soda_callback(&self.name, value)
                || value == "ItemCodeOnCreate.onCreateHairDyeBottle"
                    && matches!(self.name.as_str(), "HairDyeCommon" | "HairDyeUncommon" | "HairDyeRare"))
        {
            // Only an explicitly selected and compiled fluid spec can
            // authorize this callback. It cannot fall back to plain loot.
            self.simple = false;
            return Ok(());
        }
        self.loot.capture(key, value);
        if self.eyewear.is_some() {
            match key {
                "ClothingItemExtra" => self.bag_variant = Some(value.to_owned()),
                "ClothingItemExtraOption" => self.bag_option = Some(value.to_owned()),
                _ => (),
            }
        }
        if let Some(spec) = &mut self.eyewear {
            spec.capture(key, value);
        }
        if key == "MediaCategory" {
            self.media_category = Some(value.to_owned());
        }
        if let Some(spec) = &mut self.radio
            && !matches!(key, "DisplayCategory" | "Tags" | "ConditionMax")
        {
            spec.field(key, value).ok_or_else(invalid)?;
            return Ok(());
        }
        if let Some((sound, radius)) = &mut self.alarm {
            match key {
                "SoundRadius" => *radius = value.parse().map_err(|_| invalid())?,
                "AlarmSound" => *sound = value.to_owned(),
                _ => (),
            }
        }
        if self.family == "key" {
            match key {
                "Padlock" => self.padlock = value.eq_ignore_ascii_case("true"),
                "DigitalPadlock" => self.digital_padlock = value.eq_ignore_ascii_case("true"),
                _ => (),
            }
        }
        self.craft_plain &= recipes::plain_attribute(key, value);
        if key == "Hidden" {
            self.hidden = value.eq_ignore_ascii_case("true");
        }
        if let Some(drain) = &mut self.drain
            && !matches!(key, "DisplayCategory" | "Tags" | "ConditionMax")
        {
            if key == "ReplaceOnDeplete" {
                self.replacement = Some(value.to_owned());
            } else if stock_loot && self.name == "AnimalMilkPowder"
                && key == "CantEat" && value == "true"
            {
                drain.cant_eat = true;
            } else if stock_loot && matches!(key, "MechanicsItem" | "VehicleType" | "ChanceToSpawnDamaged" | "ConditionLowerStandard") {
                self.mechanics
                    .get_or_insert_with(Mechanics::default)
                    .part_field(key, value)
                    .ok_or_else(invalid)?;
            } else {
                self.simple &= (stock_loot || key != "UseWorldItem") && drain.field(key, value).is_some();
            }
            return Ok(());
        }
        if let Some(book) = &mut self.book
            && !matches!(key, "DisplayCategory" | "Tags" | "ConditionMax")
        {
            if !(stock_loot && key == "OnCreate"
                && value == "ItemCodeOnCreate.onCreateRecipeMagazine")
            {
                self.simple &= book.field(key, value).is_some();
            }
            return Ok(());
        }
        if self.family == "map" {
            match key {
                "Map" => {
                    self.map_id = Some(value.to_owned());
                    return Ok(());
                }
                "ItemType" if value == "base:map" => return Ok(()),
                _ => (),
            }
        }
        if let Some(food) = &mut self.food
            && !matches!(key, "DisplayCategory" | "Tags" | "ConditionMax")
        {
            if stock_loot && food.herb_field(&self.name, key, value) {
                return Ok(());
            }
            if stock_loot {
                match (self.name.as_str(), key, value) {
                    (name, "IsDung", "true") if Food::dung_script(name) => {
                        food.byproduct = true;
                        return Ok(());
                    }
                    (name, "CantEat", "true") if Food::feed_seed_hunger(name).is_some() => {
                        food.cant_eat = true;
                        food.feed_seed = true;
                        return Ok(());
                    }
                    (name, "CantEat", "true") if Food::unserved_script(name).is_some()
                        || Food::dung_script(name)
                        || Food::tray_script(name).is_some() =>
                    {
                        food.cant_eat = true;
                        return Ok(());
                    }
                    // The drainable constructor consumes these
                    // settings. Sugar uses the Food constructor.
                    ("Sugar" | "SugarBrown", "WeightEmpty", "0.1")
                    | ("Sugar" | "SugarBrown", "UseWhileEquipped", "false")
                    | ("Sugar", "UseDelta", "0.16") => return Ok(()),
                    (name, "PoisonPower", "1") if Food::insect_script(name).is_some() => {
                        food.script_power = 1;
                        return Ok(());
                    }
                    ("CakePrep", "OnCooked", "RecipeCodeOnCooked.nameCakePrep") if food.oven => {
                        food.name_cake = true;
                        self.cake_title = Some("CakeRaw".to_owned());
                        return Ok(());
                    }
                    ("SugarBeetSyrupPot", "ReplaceOnRotten", "Base.SugarBeetSugarPot") if food.thermal => {
                        food.melt = Some("Base.SugarBeetSugarPot");
                        return Ok(());
                    }
                    (name, "ReplaceOnCooked", target)
                        if Food::baking_output(name) == Some(target) && food.oven =>
                    {
                        food.bake_into = Food::baking_output(name);
                        return Ok(());
                    }
                    _ => (),
                }
            }
            if stock_loot && let Some(vessel) = Food::serving_vessel(&self.name) {
                match key {
                    "ReplaceOnUse" if value == vessel.0 => {
                        food.serving = Some(vessel);
                        return Ok(());
                    }
                    // PourType is a script property. UseDelta is
                    // not used in the Food constructor.
                    "PourType" if matches!(value, "bowl" | "Pot" | "Bucket" | "Mug") => return Ok(()),
                    "UseDelta" if self.name == "RemouladeFull" && value == "0.16" => return Ok(()),
                    "CookingSound" if matches!(self.name.as_str(), "SugarBeetSyrupPot" | "SugarBeetSugarPot")
                        && value == "BoilingFood" => return Ok(()),
                    "CookingSound" if self.name == "PanFriedVegetables2"
                        && value == "FryingFood" => return Ok(()),
                    _ => (),
                }
            }
            self.simple &= food.field(key, value).is_some();
            return Ok(());
        }
        if let Some(bag) = &mut self.bag {
            match key {
                "ReplaceInPrimaryHand" | "ReplaceInSecondHand" if stock_loot => {
                    self.hand_models[usize::from(key == "ReplaceInSecondHand")] = HandModel::from_replacement(value);
                }
                "CanBeEquipped" => {
                        bag.slot = clothing::BAG_LOCATIONS[..clothing::EYES]
                            .iter()
                            .position(|s| *s == value)
                }
                "ClothingItemExtra" => self.bag_variant = Some(value.to_owned()),
                "ClothingItemExtraOption" => self.bag_option = Some(value.to_owned()),
                "ClothingExtraSubmenu"
                    if value.len() <= 128 && !value.chars().any(char::is_control) =>
                {
                    self.bag_submenu = Some(value.to_owned());
                }
                "BloodLocation" => self.bag_covers_back = value == "Bag",
                "Capacity" => bag.capacity = value.parse().map_err(|_| invalid())?,
                "WeightReduction" => bag.reduction = value.parse().map_err(|_| invalid())?,
                "MaxItemSize" => {
                    bag.size = (value.parse::<f32>().map_err(|_| invalid())? * 1000.).round() as u32
                }
                "AcceptItemFunction" if value == "AcceptItemFunction.KeyRing" => {
                    bag.acceptance = Acceptance::KeyRing
                }
                "AcceptItemFunction" if value == "AcceptItemFunction.Wallet" => {
                    bag.acceptance = Acceptance::Wallet
                }
                "AcceptItemFunction" | "OnlyAcceptCategory" | "OnCreate" => {
                    bag.restricted = true;
                    self.simple = false;
                }
                "ItemType" if value != "base:container" => return Err(invalid()),
                "DisplayCategory" | "Tags" | "ConditionMax" => (),
                "ClothingItem"
                    if self.wearable_model.is_none()
                        && value.len() <= 128
                        && crate::server::strings::variable(value) =>
                {
                    self.wearable_model = Some(value.to_owned());
                }
                "ClothingItem"
                | "StaticModelsByIndex"
                | "WorldStaticModelsByIndex"
                | "IconsForTexture"
                | "ItemConfig" => self.simple = false,
                _ => return Ok(()),
            }
            if !matches!(key, "DisplayCategory" | "Tags" | "ConditionMax") {
                return Ok(());
            }
        }
        match key {
            "BandagePower" => self.bandage_power = value.parse().map_err(|_| invalid())?,
            "ReplaceOnUse" => self.after_use = Some(value.to_owned()),
            "ItemAfterCleaning" => {
                self.after_cleaning = Some(value.to_owned());
                // Keep used dressings out of ordinary creation. Issuing one
                // requires a treatment receipt or a matching signed bundle.
                self.simple = false;
            }
            "ConditionMax" => {
                self.maximum = value
                    .parse::<u8>()
                    .ok()
                    .filter(|v| (1..=127).contains(v))
                    .ok_or_else(invalid)?
            }
            "Tags" => self.tags.extend(
                value
                    .split(';')
                    .map(crate::server::strings::trimmed)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            ),
            "DisplayCategory" => self.category = value.to_owned(),
            "ItemType" => self.simple &= value == "base:normal",
            // These fields are script metadata on ordinary items.
            // They do not instantiate the clothing or food subclass.
            "BloodLocation" | "BodyLocation" | "CanHaveHoles" | "ChanceToFall"
            | "Insulation" | "WindResistance" if stock_loot && self.family == "normal"
                && matches!(self.name.as_str(), "Animal_BowtieGold" | "Animal_BowtieRed" | "Animal_BowtieGreen") => (),
            "Calories" | "Carbohydrates" | "Lipids" | "Proteins" if stock_loot
                && self.family == "normal" && matches!(self.name.as_str(), "CakeBatter" | "PieDough") => (),
            "EatType" | "IconFluidMask" | "IsCookable" if stock_loot
                && self.family == "normal" && self.name == "RoastingPan" => (),
            "DigType" if stock_loot && self.family == "normal"
                && self.name == "MasonsTrowel_Wood" && value == "Trowel" => (),
            "VehiclePartModel" if stock_loot && self.family == "normal"
                && self.vehicle_models.last().is_some_and(|[part, slot, model]| {
                    part == "HoodOrnament" && slot == "Default" && model == &self.name
                }) => (),
            "IconColorMask" if stock_loot && self.family == "normal"
                && matches!(self.name.as_str(), "UmbrellaTINTED" | "Rubberducky" | "ToyCar" | "ToyPlane") => (),
            "ColorRed" | "ColorGreen" | "ColorBlue" if self.family == "normal" => {
                let n = match key {
                    "ColorRed" => 0,
                    "ColorGreen" => 1,
                    _ => 2,
                };
                self.normal_rgb[n] = value.parse().map_err(|_| invalid())?;
                if let Some(tint) = crate::server::lamps::Tint::named(&self.name) {
                    self.simple &= self.normal_rgb[n] == tint.channels()[n];
                } else {
                    self.simple &= stock_loot;
                }
            }
            "IconColorMask" if stock_loot && self.family == "normal" => (),
            // The script owns these settings. Only a drainable
            // uses WeightEmpty to interpolate the carried mass.
            "SoundRadius" | "SoundVolume" | "WeightEmpty" if stock_loot && self.family == "normal" => (),
            "StaticModel" | "WorldObjectSprite" | "Trap" | "FishingLure"
            | "WorldStaticModel" | "AttachmentType" | "MetalValue"
            | "RequiresEquippedBothHands" | "CanBandage" | "Alcoholic"
            | "ProtectFromRainWhenEquipped" | "EquippedNoSprint" | "ShoutType"
            | "ShoutMultiplier" | "primaryAnimMask" | "secondaryAnimMask"
                if self.family == "normal" =>
            {
                self.equipment
                    .get_or_insert_with(Box::default)
                    .equipment_field(key, value)
                    .ok_or_else(invalid)?;
                // Alcoholic dressings require a distinct treatment
                // payload. Keep them out of ordinary grants.
                self.simple &= key != "Alcoholic"
                    && (stock_loot || matches!(key, "StaticModel" | "WorldStaticModel"
                        | "AttachmentType" | "MetalValue" | "RequiresEquippedBothHands" | "CanBandage"));
            }
            "MechanicsItem" | "VehicleType" | "MaxCapacity" | "ConditionAffectsCapacity"
            | "ChanceToSpawnDamaged" | "Durability" | "brakeForce" | "ConditionLowerStandard"
            | "ConditionLowerOffroad" | "wheelFriction" | "suspensionCompression"
            | "suspensionDamping" | "engineLoudness" if stock_loot && self.family == "normal" => {
                self.mechanics
                    .get_or_insert_with(Mechanics::default)
                    .part_field(key, value)
                    .ok_or_else(invalid)?;
            }
            // Creation uses an allowlist. A body can be portable without it
            // being possible to reproduce its initial state from the script.
            "Weight"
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
            | "RequiresEquippedBothHands"
            | "ConditionLowerChanceOneIn"
            | "AttachmentType"
            | "CustomContextMenu"
            | "Medical"
            | "PlaceOneSound"
            | "PlaceMultipleSound"
            | "count"
            | "Packaged"
            | "CanBandage"
            | "CanStack"
            | "FabricType"
            | "BreakSound"
            | "DropSound"
            | "OpeningRecipe"
            | "UnequipSound" => (),
            _ => self.simple = false,
        }
        Ok(())
    }
    fn condition(&self, saved: i8) -> u8 {
        saved.clamp(0, self.maximum as i8) as u8
    }
}

impl Definitions {
    pub(in crate::server) fn load(dir: &Path, dictionary: &[u8]) -> io::Result<Self> {
        let issues = newspaper::Issues::load(dir)?;
        let loot = dir.join("stock-loot").try_exists()?;
        let recipes = dir.join("stock-recipes");
        let dir = dir.join("stock-items");
        if !dir.try_exists()? {
            if recipes.try_exists()? {
                return Err(io::Error::other("stock-recipes requires stock-items"));
            }
            return Ok(Self::default());
        }
        let mut hash = Context::new(&SHA256);
        let mut files = Vec::new();
        for name in SOURCES {
            let mut data = String::new();
            std::fs::File::open(dir.join(format!("{name}.txt")))?
                .take(1 << 20)
                .read_to_string(&mut data)?;
            hash.update(&(data.len() as u32).to_be_bytes());
            hash.update(data.as_bytes());
            files.push(data);
        }
        let digest = hash.finish();
        if !digest
            .as_ref()
            .iter()
            .enumerate()
            .all(|(i, b)| u8::from_str_radix(&PIN[2 * i..2 * i + 2], 16) == Ok(*b))
        {
            return Err(io::Error::other(
                "stock-items: unexpected generated item definitions",
            ));
        }
        let fluids = fluid::Selection::load(&dir)?;
        let containers = dir.join("container.txt");
        let enabled = containers.try_exists()?;
        if enabled {
            let mut data = String::new();
            std::fs::File::open(containers)?
                .take(1 << 20)
                .read_to_string(&mut data)?;
            let digest = ring::digest::digest(&SHA256, data.as_bytes());
            if !digest
                .as_ref()
                .iter()
                .enumerate()
                .all(|(i, b)| u8::from_str_radix(&CONTAINERS[2 * i..2 * i + 2], 16) == Ok(*b))
            {
                return Err(io::Error::other(
                    "stock-items: unexpected container definitions",
                ));
            }
            files.push(data);
        }
        let food = dir.join("food.txt");
        let foods = food.try_exists()?;
        let wild = food::wild::WildSelection::load(&dir, foods)?;
        let cooling = cooling::Selection::load(&dir, foods)?;
        if foods {
            let mut data = String::new();
            std::fs::File::open(food)?
                .take(1 << 20)
                .read_to_string(&mut data)?;
            let digest = ring::digest::digest(&SHA256, data.as_bytes());
            if !digest
                .as_ref()
                .iter()
                .enumerate()
                .all(|(i, b)| u8::from_str_radix(&FOOD_PIN[2 * i..2 * i + 2], 16) == Ok(*b))
            {
                return Err(io::Error::other("stock-items: unexpected food definitions"));
            }
            files.push(data);
        }
        let drainables = dir.join("drainable.txt").try_exists()?;
        if drainables {
            let mut data = String::new();
            std::fs::File::open(dir.join("drainable.txt"))?
                .take(1 << 20)
                .read_to_string(&mut data)?;
            let digest = ring::digest::digest(&SHA256, data.as_bytes());
            if !digest
                .as_ref()
                .iter()
                .enumerate()
                .all(|(i, b)| u8::from_str_radix(&DRAIN_PIN[2 * i..2 * i + 2], 16) == Ok(*b))
            {
                return Err(io::Error::other(
                    "stock-items: unexpected drainable definitions",
                ));
            }
            files.push(data);
        }
        let radios = radio::Catalog::load(&dir, &mut files)?;
        let animals = animal::Catalog::load(&dir, &mut files)?;
        let weapons = dir.join("weapon.txt").try_exists()?;
        if weapons {
            let mut data = String::new();
            std::fs::File::open(dir.join("weapon.txt"))?.take(8 << 20).read_to_string(&mut data)?;
            let digest = ring::digest::digest(&SHA256, data.as_bytes());
            if !digest.as_ref().iter().enumerate().all(|(i, byte)|
                u8::from_str_radix(&weapon::PIN[2*i..2*i+2], 16) == Ok(*byte)) {
                return Err(io::Error::other("stock-items: unexpected weapon definitions"));
            }
            files.push(data);
        }
        let sources = SOURCES
            .into_iter()
            .chain(enabled.then_some("container"))
            .chain(foods.then_some("food"))
            .chain(drainables.then_some("drainable"))
            .chain(radios.is_some().then_some("radio"))
            .chain(animals.is_some().then_some("animal"))
            .chain(weapons.then_some("weapon"));
        let mut names = HashMap::new();
        for (source, data) in sources.zip(&files) {
            // Pinned generated grammar. Ambiguous names and component-bearing
            // items are deliberately opaque (e.g. fluid weight is dynamic).
            let mut lines = data.lines();
            while let Some(line) = lines.next() {
                let Some(name) = line.strip_prefix("    item ") else {
                    continue;
                };
                if lines.next() != Some("    {") {
                    return Err(invalid());
                }
                let mut definition = Definition {
                script_source: source,
                script_values: Vec::new(),
                sound_parameters: Vec::new(),
                cake_title: None,
                evolved_recipes: Vec::new(),
                palette_choices: Vec::new(),
                vehicle_models: Vec::new(),
                recipe_fields: Vec::new(),
                    attribute_fields: Vec::new(),
                    sound_map: Vec::new(),
                    food_type: None,
                    name: name.to_owned(),
                    category: String::new(),
                    media_category: None,
                    equipment: None,
                    mechanics: None,
                    normal_rgb: [255; 3],
                    palette: None,
                    indexed: None,
                    tags: Vec::new(),
                    maximum: 10,
                    bandage_power: 0.,
                    after_use: None,
                    after_cleaning: None,
                    hidden: false,
                    replacement: None,
                    drain: (source == "drainable").then(Drain::default),
                    family: source,
                    radio: (source == "radio").then(radio::Spec::new),
                    alarm: matches!(source, "alarmclock" | "alarmclockclothing")
                        .then(|| ("AlarmClockLoop".to_owned(), 40)),
                    padlock: false,
                    digital_padlock: false,
                    craft_plain: source == "normal",
                    fluid: None,
                    weight: 1000,
                    simple: matches!(
                        source,
                        "normal" | "container" | "food" | "literature" | "map" | "drainable"
                    ),
                    book: (source == "literature").then(documents::Book::default),
                    map_id: None,
                    wearable_model: None,
                    hand_models: [None, None],
                    eyewear: eyewear::Script::for_item(source, name, loot),
                    bag_variant: None,
                    bag_option: None,
                    bag_submenu: None,
                    bag_covers_back: false,
                    loot: loot::Attributes::default(),
                    food: (source == "food").then(|| Food {
                        wild: wild.as_ref().and_then(|catalog| catalog.select(name)),
                        thermal: cooling.is_some(),
                        oven: cooling.as_ref().is_some_and(|c| c.ovens())
                            || loot && (name == "Chum" || Food::fish_profile(name).is_some()),
                        ..Food::default()
                    }),
                    bag: (source == "container").then(BagSpec::default),
                };
                let mut weight = Some(1000);
                let selected = source == "normal" && fluids.contains(name);
                let mut lines_for_fluid = Vec::new();
                for field in lines.by_ref() {
                    if field == "    }" {
                        break;
                    }
                    if selected {
                        lines_for_fluid.push(field.trim());
                    }
                    // A hydration pack's nested fluid Capacity is measured in litres.
                    // Do not feed it to the outer bag's integer slot parser. Keep
                    // component-bearing packs opaque until both payloads are supported.
                    if source == "container" && field.starts_with("            ") {
                        weight = None;
                        continue;
                    }
                    if field.contains('{') && !selected
                        || field.trim_start().starts_with("AmmoType =")
                    {
                        weight = None;
                    }
                    if let Some((key, value)) = field.trim().trim_end_matches(',').split_once(" = ")
                    {
                        if field.starts_with("        ") && !field[8..].starts_with(char::is_whitespace) {
                            definition.capture_property(key, value);
                        }
                        definition.field(key, value, loot)?;
                    } else if !field.trim().is_empty() {
                        definition.simple = false;
                    }
                    if let Some(value) = field.strip_prefix("        Weight = ")
                        && weight.is_some()
                    {
                        let n = value
                            .trim_end_matches(',')
                            .parse::<f64>()
                            .map_err(|_| invalid())?;
                        if !(0.0..=500.).contains(&n) {
                            return Err(invalid());
                        }
                        weight = Some((n * 1000.).round() as u32);
                    }
                }
                if definition.indexed.as_deref().is_some_and(|v| v.model_count().is_none())
                    || definition.indexed.is_some() && definition.palette.is_some()
                {
                    definition.simple = false;
                    definition.indexed = None;
                }
                if definition.radio.as_ref().is_some_and(|s| !s.supported(name, radios.as_ref())) {
                    weight = None;
                }
                if selected {
                    definition.fluid =
                        Some(fluid::Spec::compile(name, &lines_for_fluid, fluids.canonical_names, loot).ok_or_else(|| {
                            io::Error::other(format!(
                                "stock-items: unsupported fluid definition {name}"
                            ))
                        })?);
                    definition.simple = false;
                    definition.craft_plain = false;
                }
                if definition.wearable_model.is_some() && definition.equip_location().is_none()
                    && !(loot && definition.hand_carrier())
                {
                    definition.simple = false;
                }
                if source == "map" && definition.initial_map_id().is_none() {
                    definition.simple = false;
                }
                if definition
                    .drain
                    .is_some_and(|d| !definition.simple || !d.supported(name, loot)
                        || !d.modifiers_allowed(name, loot)
                        || d.equip && !d.switch && definition.replacement.is_some())
                {
                    weight = None;
                }
                if let Some(food) = &mut definition.food {
                    food.good_frozen = name == "Icecream"
                        || definition.tags.iter().any(|tag| tag == "base:goodfrozen");
                    if name == "Antibiotics" {
                        definition.simple &= loot && weight == Some(100)
                            && definition.category == "FirstAid" && food.whole_medicine();
                    }
                    if food.unopened_can() {
                        definition.simple &= loot && weight == Some(800)
                            && matches!(name, "WaterRationCan" | "MysteryCan"
                                | "DentedCan" | "CannedFruitBeverage")
                            && definition.tags.iter().any(|tag| tag == "base:hasmetal");
                    }
                    if let Some((mass, fresh, rotten, tag)) = Food::animal_product(name) {
                        let compost = tag == "base:iscompostable";
                        definition.simple &= loot && weight == Some(mass)
                            && (food.fresh, food.rotten) == (fresh, rotten)
                            && food.byproduct == compost && food.cant_eat == compost
                            && definition.tags.iter().any(|s| s == tag);
                        food.byproduct = true;
                        definition.simple &= food.unserved() && food.portion() == [0.; 11];
                    }
                    if let Some(hunger) = Food::feed_seed_hunger(name) {
                        let sheaf = name.ends_with("SheafDried");
                        definition.simple &= loot && food.feed_seed && food.cant_eat && weight == Some(if sheaf { 1000 } else { 20 })
                            && food.base == hunger && food.planting_seed()
                            && definition.tags.iter().any(|tag| tag == "base:isseed") != sheaf;
                    }
                    if let Some(profile) = Food::unserved_script(name) {
                        definition.simple &= loot && food.unserved()
                            && (food.fresh, food.rotten, food.packaged) == profile;
                    }
                    if Food::vermin_script(name) {
                        definition.simple &= loot && food.thermal && food.oven && food.cookable
                            && definition.tags.iter().any(|tag| tag == "base:vermin");
                    }
                    if let Some(raw) = Food::insect_script(name) {
                        definition.simple &= loot && food.thermal && food.oven && food.cookable
                            && food.script_power == 1 && food.dangerous_uncooked == raw
                            && food.base == -0.01 && food.wild.is_none()
                            && (food.fresh, food.rotten) == (14, 21)
                            && (food.minutes_to_cook, food.minutes_to_burn) == (5., 25.)
                            && definition.tags.iter().any(|tag| tag == "base:nocookingxp");
                    }
                    if name == "CakePrep" {
                        definition.simple &= loot && food.name_cake && food.thermal && food.oven && food.cookable
                            && weight == Some(500) && food.serving == Some(("Base.BakingPan", 1000, false))
                            && (food.fresh, food.rotten) == (4, 9) && (food.minutes_to_cook, food.minutes_to_burn) == (40., 110.)
                            && food.base == -0.3 && food.unhappy == -20. && food.bad_in_microwave
                            && food.nutrients == [800., 8., 48., 50.] && definition.tags.iter().any(|t| t == "base:hasmetal");
                    }
                    if let Some(output) = Food::baking_output(name) {
                        definition.simple &= loot && food.bake_into == Some(output)
                            && food.thermal && food.oven && food.cookable
                            && !food.canned && !food.cant_eat && food.wild.is_none()
                            && food.empty_vessel().is_none() && food.melt.is_none();
                    }
                    if let Some((vessel, _, _)) = food.serving {
                        definition.simple &= loot
                            && (Food::bakeware(vessel) || fluids.contains(&vessel[5..]))
                            && !food.canned && (!food.cant_eat || food.baking_batch())
                            && !food.preserves
                            && (food.melt.is_none() || name == "SugarBeetSyrupPot")
                            && !food.empty_jar && food.wild.is_none()
                            && (!food.cookable || food.thermal && food.oven);
                        if matches!(name, "SugarBeetSyrupPot" | "SugarBeetSugarPot") {
                            let syrup = name == "SugarBeetSyrupPot";
                            definition.simple &= weight == Some(3000) && food.sugar_pot(syrup)
                                && definition.tags.iter().any(|t| t=="base:hasmetal")
                                && definition.tags.iter().any(|t| t=="base:sugar") != syrup;
                        }
                        if let Some((hunger, days)) = Food::tray_script(name) {
                            definition.simple &= food.baking_batch() && weight == Some(1500)
                                && food.base == hunger && food.fresh == 3 && food.rotten == days
                                && food.bad_in_microwave && food.bad_cold
                                && (food.minutes_to_cook, food.minutes_to_burn) == (30., 60.)
                                && definition.tags.iter().any(|tag| tag == "base:hasmetal");
                        } else if name.starts_with("HotDrink") {
                            definition.simple &= food.hot_drink() && weight == Some(500)
                                && food.thirst == -0.2 && food.good_hot
                                && (food.minutes_to_cook, food.minutes_to_burn) == (10., 50.);
                        }
                    } else if loot && definition.tags.iter().any(|tag| tag == "base:alreadycooked") {
                        food.prepared = matches!(name, "Baguette" | "Pancakes" | "Toast")
                            && food.oven && food.thermal && food.cookable
                            && !food.dangerous_uncooked && food.minutes_to_cook == 0.
                            && !food.remove_negative && !food.cant_eat
                            && food.empty_vessel().is_none() && food.melt.is_none();
                        definition.simple &= food.prepared;
                    } else if food.empty_jar {
                        definition.simple &= loot && fluids.contains("EmptyJar")
                            && weight == Some(800) && food.open_jar_script(name);
                    } else if food.preserves {
                        // Only the sealed, signed jars have this callback.
                        // Their opened counterparts are independent scripts.
                        definition.simple &= loot && food.jar_script(name)
                            && ["base:spawncooked", "base:preservedfood", "base:hasmetal"]
                                .into_iter().all(|required| definition.tags.iter().any(|t| t == required));
                    } else if food.oven && food.cookable && !food.canned {
                        food.egg = definition.tags.iter().any(|tag| tag == "base:egg");
                        // Prepared dishes with their own replacement, chef, spawn
                        // or callback rules cannot take this plain heating path.
                        definition.simple &= (food.plain_cookable(name)
                            || loot && food.stock_cookable(name))
                            && (matches!(name, "CakeSlice" | "Pie")
                                == definition.tags.iter().any(|t| t == "base:spawncooked"))
                            && !definition.tags.iter().any(|tag| {
                                matches!(tag.as_str(), "base:alreadycooked" | "base:hasmetal")
                            });
                    }
                }
                // OnCreate computes instance mass, nutrition, label and
                // scale. Keep these shapes for detached construction only.
                if loot && animals.is_some() && definition.carcass_preview() {
                    // A signed VM carcass can own a private WVER blob. No
                    // physical food, spawn, cooking or consumption grant.
                    definition.simple = false;
                    weight = weight.filter(|mass| *mass == 100);
                } else if loot && definition.fishing_preview() {
                    definition.simple = false;
                    weight = weight.filter(|mass| definition.food.is_some_and(|food| {
                        if name == "Chum" {
                            *mass == 500 && !food.cookable && food.dangerous_uncooked
                                && food.base == 0. && food.unhappy == 20.
                        } else {
                            *mass == 400 && food.cookable && food.dangerous_uncooked
                                && food.base == -0.15 && food.nutrients == [159., 35., 1., 1.]
                                && (food.fresh, food.rotten) == (4, 8)
                                && (food.minutes_to_cook, food.minutes_to_burn) == (20., 60.)
                                && definition.tags.iter().any(|tag| tag == "base:uncutfish")
                        }
                    }));
                } else if let Some(food) = definition.food
                    && (!definition.simple
                        || !food.valid()
                        || food.canned && !food.unopened_can() && !fluids.contains("TinCanEmpty"))
                {
                    weight = None;
                }
                names
                    .entry(name.as_bytes())
                    .and_modify(|w| *w = None)
                    .or_insert_with(|| {
                        weight.map(|w| {
                            definition.weight = w;
                            definition
                        })
                    });
            }
        }
        let mut result = Self::dictionary(dictionary, &names)
            .filter(Self::enabled)
            .ok_or_else(|| io::Error::other("stock-items: invalid world item dictionary"))?;
        result.stock_loot = loot;
        result.weapons = weapons;
        result.containers = enabled;
        result.foods = foods;
        if let Some(selection) = wild {
            for name in selection.names() {
                if result
                    .loot_item(name)
                    .and_then(|(_, d)| d.food)
                    .is_none_or(|f| f.wild_power() == 0)
                {
                    return Err(invalid());
                }
            }
            result.wild = Some(selection);
        }
        result.cooling = cooling;
        result.drainables = drainables;
        result.radios = radios;
        if animals.is_some()
            && result
                .loot_item("Base.Animal")
                .is_none_or(|(_, d)| d.family != "animal")
        {
            return Err(invalid());
        }
        result.animals = animals;
        result.issues = issues;
        if drainables {
            result.resolve_replacements()?;
        }
        if foods && !result.entries.values().any(|d| d.food.is_some()) {
            return Err(invalid());
        }
        if enabled && !result.entries.values().any(|d| d.bag.is_some()) {
            return Err(invalid());
        }
        result.fluids = fluids.finish(&mut result, &names)?;
        result.bind_melted_food();
        if result
            .entries
            .values()
            .any(|d| d.food.is_some_and(|f| f.canned && !f.unopened_can()))
        {
            let (_, empty) = result.loot_item("Base.TinCanEmpty").ok_or_else(invalid)?;
            if empty.weight != food::EMPTY_VESSEL_WEIGHT || empty.fluid.is_none() {
                return Err(invalid());
            }
        }
        if result.entries.values().any(|d| d.food.is_some_and(|f| f.empty_jar)) {
            let (_, empty) = result.loot_item("Base.EmptyJar").ok_or_else(invalid)?;
            if empty.weight != food::EMPTY_VESSEL_WEIGHT
                || empty.fluid.as_ref().and_then(|spec| spec.initial_mass(0, empty.weight)) != Some(empty.weight)
            {
                return Err(invalid());
            }
        }
        // Some worlds enroll a meal without its replacement.
        // Do not admit the meal until both dictionary records and
        // the replacement's exact empty form can be reconstructed.
        let missing: Vec<_> = result.entries.iter().filter_map(|(&id, d)| {
            if d.food?.name_cake && !result.loot_item("Base.CakeRaw")
                .is_some_and(|(_, raw)| raw.family == "food" && !raw.hidden && raw.name == "CakeRaw")
            { return Some(id); }
            if let Some(target) = d.food?.bake_into {
                let known = result.loot_item(target).is_some_and(|(_, out)| {
                    out.simple && !out.hidden && out.weight == d.weight
                        && out.food.is_some_and(|f| f.prepared && f.thermal && f.oven
                            && f.bake_into.is_none() && f.melt.is_none() && f.cookable)
                });
                return (!known).then_some(id);
            }
            let (name, tare, _) = d.food?.serving?;
            let usable = result.loot_item(name).is_some_and(|(_, empty)| {
                let models_match = match (&d.indexed, &empty.indexed) {
                    (Some(full), Some(vessel)) if d.name == "HotDrink" && name == "Base.Mugl" => {
                        full.model_count() == Some(5) && vessel.model_count() == Some(5)
                            && full.world == vessel.world
                    }
                    (None, None) => d.name != "HotDrink",
                    _ => false,
                };
                if empty.hidden || empty.family != "normal" || empty.weight != tare
                    || !models_match || empty.palette.is_some()
                {
                    return false;
                }
                if Food::bakeware(name) {
                    empty.simple && empty.fluid.is_none()
                } else {
                    empty.fluid.as_ref().and_then(|spec| spec.initial_mass(0, tare)) == Some(tare)
                }
            });
            (!usable).then_some(id)
        }).collect();
        for id in missing {
            if let Some(d) = result.entries.remove(&id) {
                result.names.remove(&d.name);
            }
        }
        result.recipes = recipes::Catalog::load(&recipes, &result)?;
        // AnimalMilk is synthesized by a bound handcraft. It is never a
        // replacement C53 draw or a default contents for the receiving vessel.
        if result.recipes.milk_enabled() { fluid::bind_refills(&mut result, true)?; }
        Ok(result)
    }
    pub(in crate::server) fn enabled(&self) -> bool {
        !self.entries.is_empty()
    }
    // Dictionary order is stable across reloads and independent of HashMap seeds.
    pub(in crate::server) fn worn_clothing_modifiers(&self, registry: u16) -> (f32, f32) {
        self.entries.get(&registry)
            .filter(|d| d.family == "clothing")
            .map_or((0., 0.), Definition::wear_effects)
    }
    /// Build the ingredient lookup from admitted definitions only. An
    /// EvolvedRecipe body still has to come from the script registry.
    pub(in crate::server) fn evolved_ingredients(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Function> {
        use std::collections::BTreeMap;
        let mut rows = BTreeMap::<String, BTreeMap<String, (i32, bool)>>::new();
        for (_, definition) in self.scripts() {
            for value in &definition.evolved_recipes {
                let (label, uses, cooked) = if let Some((label, detail)) = value.split_once(':') {
                    let mut parts = detail.split('|');
                    let Some(uses) = parts.next().and_then(|n| n.parse::<i32>().ok()) else {
                        continue;
                    };
                    (label, uses, parts.any(|s| s == "Cooked"))
                } else {
                    (value.as_str(), 0, false)
                };
                let key = match label {
                    "RicePot" | "RicePan" => "Rice",
                    "PastaPot" | "PastaPan" => "Pasta",
                    "Roasted Vegetables" => "Stir fry",
                    "" => continue,
                    name => name,
                };
                rows.entry(key.to_owned()).or_default()
                    .insert(definition.name.clone(), (uses, cooked));
            }
        }
        lua.create_function(move |lua, (module, name, template): (String, String, String)| {
            let full = format!("{module}.{name}");
            let mut matches: BTreeMap<&String, &(i32, bool)> = BTreeMap::new();
            for (key, entries) in &rows {
                if key.eq_ignore_ascii_case(&template) {
                    matches.extend(entries.iter());
                }
            }
            for key in [&name, &full] {
                if let Some(direct) = rows.get(key) {
                    matches.extend(direct.iter());
                }
            }
            let out = lua.create_table_with_capacity(matches.len() * 3, 0)?;
            for (i, (item, &(uses, cooked))) in matches.into_iter().enumerate() {
                out.raw_set(3 * i + 1, item.as_str())?;
                out.raw_set(3 * i + 2, uses)?;
                out.raw_set(3 * i + 3, cooked)?;
            }
            Ok(out)
        })
    }
    pub(in crate::server) fn scripts(&self) -> Vec<(u16, &Definition)> {
        let mut entries: Vec<_> = self.entries.iter().map(|(&id, d)| (id, d)).collect();
        entries.sort_unstable_by_key(|(id, _)| *id);
        entries
    }
    pub(in crate::server) fn identity(&self, prior: [u8; 32]) -> [u8; 32] {
        if !self.enabled() {
            return prior;
        }
        let mut h = Context::new(&SHA256);
        h.update(b"stock-items-v1");
        h.update(&prior);
        h.update(PIN.as_bytes());
        if self.weapons {
            h.update(b"stock-weapons-v1");
            h.update(weapon::PIN.as_bytes());
        }
        if self.containers {
            h.update(b"stock-containers-v1");
            h.update(CONTAINERS.as_bytes());
        }
        if self.foods {
            h.update(b"stock-food-v1");
            h.update(FOOD_PIN.as_bytes());
        }
        if let Some(wild) = &self.wild {
            wild.bind(&mut h);
        }
        if self.drainables {
            h.update(b"stock-drainables-v1");
            h.update(DRAIN_PIN.as_bytes());
            if let Some((registry, d)) = self.loot_item("Base.PillsVitamins")
                && let Some(changes) = d.drain.and_then(Drain::vitamins)
            {
                h.update(b"stock-loot-vitamins-v1");
                h.update(&registry.to_be_bytes());
                for value in changes {
                    h.update(&value.to_be_bytes());
                }
            }
        }
        if self.issues.is_some() {
            h.update(b"stock-loot-print-v1");
            h.update(newspaper::PIN.as_bytes());
        }
        if let Some(table) = &self.recordings {
            table.bind_recording_source(&mut h);
        }
        self.recipes.bind(&mut h);
        if let Some(catalog) = &self.radios {
            catalog.bind(&mut h);
        }
        if let Some(animals) = &self.animals {
            animals.bind(&mut h);
        }
        if let Some(digest) = self.fluids {
            h.update(b"stock-fluids-v1");
            h.update(&digest);
        }
        if let Some(cooling) = &self.cooling {
            h.update(b"stock-refrigeration-v1");
            h.update(&cooling.digest);
        }
        h.finish().as_ref().try_into().unwrap()
    }
    fn dictionary(b: &[u8], names: &HashMap<&[u8], Option<Definition>>) -> Option<Self> {
        let mut result = Self::default();
        Self::visit_base(b, |id, name| {
            if let Some(Some(definition)) = names.get(name) {
                if result.names.insert(definition.name.clone(), id).is_some() {
                    return None;
                }
                result.entries.insert(id, definition.clone());
            }
            Some(())
        })?;
        Some(result)
    }
    pub(in crate::server) fn starter_registry(b: &[u8], types: [&str; 3]) -> Option<[u16; 3]> {
        let mut ids = [None; 3];
        Self::visit_base(b, |id, name| {
            if let Some(index) = types.iter().position(|t| t.as_bytes() == name)
                && ids[index].replace(id).is_some()
            {
                return None;
            }
            Some(())
        })?;
        Some([ids[0]?, ids[1]?, ids[2]?])
    }
    fn visit_base(mut b: &[u8], mut visit: impl FnMut(u16, &[u8]) -> Option<()>) -> Option<()> {
        fn short(b: &mut &[u8]) -> Option<u16> {
            Some(u16::from_be_bytes(take(b, 2)?.try_into().ok()?))
        }
        fn strings<'a>(b: &mut &'a [u8]) -> Option<Vec<&'a [u8]>> {
            let n = stock::int(b)?;
            if n > 32767 {
                return None;
            }
            (0..n).map(|_| stock::text(b, 32767)).collect()
        }
        fn index(b: &mut &[u8], n: usize) -> Option<usize> {
            let i = if n > 127 {
                usize::from(short(b)?)
            } else {
                usize::from(byte(b)?)
            };
            (i < n).then_some(i)
        }
        if stock::int(&mut b)? as usize != b.len()
            || stock::int(&mut b)? != 1
            || !b.ends_with(b"\0\x15DICTIONARY_PACKET_END")
        {
            return None;
        }
        take(&mut b, 7)?; // next item, object and sprite identifiers
        let mods = strings(&mut b)?;
        let modules = strings(&mut b)?;
        let n = stock::int(&mut b)?;
        if n > 32768 {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        for _ in 0..n {
            let id = short(&mut b)?;
            let module = modules[index(&mut b, modules.len())?];
            let name = stock::text(&mut b, 32767)?;
            let flags = byte(&mut b)?;
            if id > 32767 || !seen.insert(id) || flags & !63 != 0 {
                return None;
            }
            if flags & 1 != 0 {
                index(&mut b, mods.len())?;
            }
            if flags & 16 != 0 {
                let count = if flags & 32 != 0 { byte(&mut b)? } else { 1 };
                for _ in 0..count {
                    index(&mut b, mods.len())?;
                }
            }
            if flags == 2 && module == b"Base" {
                visit(id, name)?;
            }
        }
        Some(())
    }
    pub(super) fn loot_item(&self, name: &str) -> Option<(u16, &Definition)> {
        let registry = self.registry(name)?;
        Some((registry, self.entries.get(&registry)?))
    }
    // A real dictionary entry ending in Empty always wins. Only allow
    // a synthetic suffix when the authorized fluid catalog ruled out a
    // conflicting active item, including entries we cannot instantiate.
    pub(super) fn factory_item<'n>(
        &self,
        name: &'n str,
    ) -> Option<(u16, &Definition, &'n str, bool)> {
        if let Some((id, definition)) = self.loot_item(name) {
            return Some((id, definition, name, false));
        }
        let original = name.strip_suffix("Empty")?;
        let (id, definition) = self.loot_item(original)?;
        definition
            .fluid
            .as_ref()?
            .alias
            .then_some((id, definition, original, true))
    }
    pub(super) fn loot_definition(&self, registry: u16) -> Option<&Definition> {
        self.entries.get(&registry)
    }
    // Transaction duration uses getActualWeight. The repeated
    // world pickup discount uses getWeight. Neither replaces the
    // physical mass reserved at the destination.
    pub(super) fn transfer_weights(&self, registry: u16, body: u64, physical: u64) -> (u64, u64) {
        let Some(d) = self.entries.get(&registry).filter(|_| self.stock_loot) else {
            return (body, physical);
        };
        if d.fluid.is_some() {
            let empty = u64::from(d.weight);
            return (empty, empty);
        }
        // Partly eaten food keeps the script weight unless the
        // serving leaves a replacement container behind.
        let nominal = if d.food.is_some_and(|f| f.empty_vessel().is_none()) {
            u64::from(d.weight)
        } else {
            body
        };
        (body, nominal)
    }
    pub(in crate::server) fn check_wild_food(
        &self,
        assets: &crate::server::Assets,
    ) -> io::Result<()> {
        self.wild.as_ref().map_or(Ok(()), |wild| wild.check(assets))
    }
    pub(in crate::server) fn check_world_output(
        dir: &Path,
        assets: &crate::server::Assets,
    ) -> io::Result<()> {
        if let Some(wild) = food::wild::WildSelection::load(&dir.join("stock-items"), true)? {
            wild.check(assets)?;
        }
        recording::Recordings::load(dir, assets)?;
        Ok(())
    }
    pub(super) fn registry(&self, name: &str) -> Option<u16> {
        let key = crate::server::strings::base_name(name)?;
        self.names.get(key).copied()
    }
    pub(super) fn create_item(
        &self,
        registry: u16,
        id: i32,
        condition: Option<u8>,
    ) -> Option<(u8, Vec<u8>)> {
        self.create_variant(registry, id, condition, None)
    }
    pub(super) fn create_variant(
        &self,
        registry: u16,
        id: i32,
        condition: Option<u8>,
        appearance: Option<u8>,
    ) -> Option<(u8, Vec<u8>)> {
        let d = self.entries.get(&registry)?;
        let condition = condition.unwrap_or(d.maximum);
        if !d.simple
            || (d.palette.is_some() || d.indexed.is_some()) != appearance.is_some()
            || id <= 0
            || condition > d.maximum
            || matches!(registry, 1097 | 4398 | 4772)
            || registry == 1150 && (!d.white_bulb() || condition == 0)
            || registry == 3179
                && (d.name != "Battery" || d.drain.is_none() || condition != d.maximum)
            || (matches!(registry, 474 | 3995) && condition != d.maximum)
        {
            return None;
        }
        let mut data = registry.to_be_bytes().to_vec();
        data.push(255);
        data.extend(id.to_be_bytes());
        if condition == d.maximum {
            data.push(0x40);
        } else {
            data.extend([0x44, condition]);
        }
        if let Some(model) = &d.wearable_model {
            data[7] |= 8;
            bag_visual(&mut data, &d.name, model);
        }
        // These script callbacks finish before the initialized bit
        // is published. Recipe magazines only set a title key.
        if let Some(models) = &d.indexed {
            let index = appearance?;
            if usize::from(index) >= models.model_count()? {
                return None;
            }
            data.extend(0x2200_2000u32.to_be_bytes());
            data.extend(0f32.to_be_bytes());
            data.extend(i32::from(index).to_be_bytes());
        } else if let Some(index) = appearance {
            d.initialize_color(index, &mut data)?;
        } else if self.stock_loot && d.loot.recipe_magazine {
            let title = recipe_title(d)?;
            data.extend(0x0200_2001u32.to_be_bytes());
            data.extend(recipe_table(&title));
            data.extend(0f32.to_be_bytes());
        } else if let Some(drain) = d.drain {
            drain.initialize(d.weight, &mut data);
        } else if d.normal_rgb != [255; 3] || d.mechanics.is_some() {
            // v251 stores component channels, then wet cooldown, then
            // the capacity ceiling. Current capacity defaults to -1.
            let maximum = d.mechanics.and_then(|part| part.max_capacity);
            let colored = d.normal_rgb != [255; 3];
            let mut flags = 0x0200_2000u32;
            if colored {
                flags |= 2048;
            }
            if maximum.is_some() {
                flags |= 2097152;
            }
            data.extend(flags.to_be_bytes());
            if colored {
                data.extend(d.normal_rgb.map(|c| c.wrapping_sub(128)));
            }
            data.extend(0f32.to_be_bytes());
            if let Some(n) = maximum {
                data.extend(n.to_be_bytes());
            }
        } else if registry == 1150
            || d.food.is_some_and(|meal| meal.canned)
            || d.equipment.as_deref().is_some_and(|e| {
                e.rain_cover || e.call.is_some() || e.lure || e.trap || e.sprite.is_some()
            })
        {
            data.extend(0x0200_2000u32.to_be_bytes());
            data.extend(0f32.to_be_bytes());
        } else if let Some(tint) = d.food.and_then(|f| f.packed_tint()) {
            data.extend(0x0200_0800u32.to_be_bytes());
            data.extend(tint);
        } else {
            data.extend(0x0200_0000u32.to_be_bytes());
        }
        if let Some(bag) = d.bag {
            if bag.restricted {
                return None;
            }
            bag.write_empty(&mut data, &d.name)?;
        }
        if let Some(food) = d.food {
            if food.uses() != 1 {
                data[7] |= 1;
                data.splice(8..8, food.uses().to_be_bytes());
            }
            food.encode(&mut data);
        }
        if let Some(book) = &d.book {
            book.encode(&mut data);
        }
        if let Some(id) = d.initial_map_id() {
            documents::PaperMap::empty(id, &mut data);
        }
        Some((condition, data))
    }
    // Native equivalents of the stock server's two data-only bag filters.
    // DisplayCategory is not the Java runtime category (notably for keys).
    pub(super) fn accepts(&self, rule: Acceptance, data: &[u8]) -> bool {
        if rule == Acceptance::Any {
            return true;
        }
        let Some(registry) = data.first_chunk::<2>() else {
            return false;
        };
        let Some(d) = self.entries.get(&u16::from_be_bytes(*registry)) else {
            return false;
        };
        match rule {
            Acceptance::KeyRing => {
                d.family == "key" || d.tags.iter().any(|t| t == "base:fitskeyring")
            }
            Acceptance::Wallet => {
                matches!(d.family, "map" | "literature")
                    || d.tags.iter().any(|t| t == "base:fitswallet")
            }
            Acceptance::Any => true,
        }
    }
    pub(super) fn kind(&self, data: &[u8]) -> Option<i32> {
        // Animals are admitted only by the single-item world-object reader.
        if self.is_animal(data) {
            return None;
        }
        let state = self.describe(data)?;
        // Anonymous maps used to enter the prepared directory as ordinary
        // items. Preserve that import budget and its physical site ordering.
        // Newly created maps fit here before any journaled annotation edits.
        if state.definition.family == "map" && state.definition.map_id.is_none() && data.len() > 512 {
            return None;
        }
        if state.radio.as_ref().is_some_and(|r| r.on || r.media_index.is_some() || r.headphones >= 0) {
            return None;
        }
        // An active device has no valid holder at a prepared world location.
        if let Some(d) = state.definition.drain
            && (state.activated || (state.uses == 0 && (!d.keep || d.replacement.is_some())))
        {
            return None;
        }
        if state.food.is_some() {
            return Some(food::FOOD + state.weight as i32);
        }
        state
            .definition
            .bag
            .is_none()
            .then_some(ORDINARY + state.weight as i32)
    }
    // Stock floor pickups carry an extra rotation triplet. The
    // portable supply ledger uses the canonical body without it.
    // Accept that split only when the entire normalized body can
    // be decoded and reconstruct the exact original projection.
    pub(super) fn portable_supply(&self, data: &[u8]) -> Option<Option<(Vec<u8>, [u32; 3])>> {
        if !self.stock_loot || !(20..=524).contains(&data.len()) {
            return Some(None);
        }
        let registry = u16::from_be_bytes([data[0], data[1]]);
        let Some(d) = self.entries.get(&registry) else {
            return Some(None);
        };
        // A world vessel's component was already rejoined by
        // recover_floor_fluid. Never parse its detached image as
        // a plain palette item when removing supply rotations.
        if d.fluid.is_some() || d.drain.is_none() && !d.white_bulb() && d.palette.is_none() {
            return Some(None);
        }
        let header = data[7];
        let allowed = if d.palette.is_some() { 0x55 } else { 0x45 };
        if header & !allowed != 0 || header & 64 == 0 {
            return Some(None);
        }
        let at = 8 + 4 * usize::from(header & 1 != 0)
            + usize::from(header & 4 != 0) + 4 * usize::from(header & 16 != 0);
        let flags = u32::from_be_bytes(data.get(at..at+4)?.try_into().ok()?);
        if flags & SAVED_WORLD_ROTATION == 0 {
            return Some(None);
        }
        let (body, angles) = data.split_at_checked(data.len() - 12)?;
        if !valid_world_rotation(angles) {
            return None;
        }
        let mut portable = body.to_vec();
        portable.get_mut(at..at+4)?.copy_from_slice(&(flags & !SAVED_WORLD_ROTATION).to_be_bytes());
        let (_, end, _) = self.ground_header(&portable)?;
        if end != portable.len() {
            return None;
        }
        let angles: [[u8; 4]; 3] = angles.as_chunks::<4>().0.try_into().ok()?;
        Some(Some((portable, angles.map(u32::from_be_bytes))))
    }

    // Rotations are the last optional field of InventoryItem, before
    // subclass bytes such as a bag inventory or an alarm's clock data.
    pub(super) fn ground_header(&self, data: &[u8]) -> Option<(usize, usize, u32)> {
        let state = self.describe(data)?;
        let d = state.definition;
        let bound_table = self.stock_loot && (
            state.signed_craft() || state.print_keys.is_some() || state.recipe_title.is_some()
        );
        if state.flags & 1 != 0 && !bound_table {
            return None;
        }
        let end = if bound_table
            || d.bag.is_some()
            || d.drain.is_some()
            || state.recorded.is_some()
            || d.food.is_some()
            || d.book.is_some()
            || d.map_id.is_some()
            || state.map.is_some()
            || d.fluid.is_some()
            || d.family == "animal"
        {
            state.base_end
        } else {
            let tail = device::trailer(state.flags, data.get(state.base_end..)?)?;
            data.len() - tail.len()
        };
        Some((state.flags_at, end, state.flags))
    }
    // Packet 19 writes a second ItemVisual after the complete
    // item image. Replace only the approved hand pair and retain
    // the original damage channels. The persisted image stays put.
    pub(super) fn held_visual(&self, body: &[u8], id: i32, slot: usize) -> Option<Vec<u8>> {
        if !self.stock_loot {
            return None;
        }
        let mut data = body;
        let len = stock::int(&mut data)? as usize;
        if len != data.len() || data.get(3..7)? != id.to_be_bytes() {
            return None;
        }
        let state = self.describe(data)?;
        let image = Visual::read(data)?;
        let (alternate, model) = state.definition.hand_alternate(slot, &image)?;
        let header = data[7];
        let at = 8 + 4 * usize::from(header & 1 != 0) + usize::from(header & 4 != 0);
        let start = data.get(at..state.flags_at)?;
        let mut end = start;
        visual(&mut end)?;
        let mut tail = start.get(..start.len() - end.len())?;
        let flags = byte(&mut tail)?;
        for _ in 0..3 {
            stock::text(&mut tail, 512)?;
        }
        let mut out = vec![flags];
        for text in [image.full.as_str(), alternate, model] {
            stock::utf(&mut out, text.as_bytes());
        }
        out.extend_from_slice(tail);
        Some(out)
    }
    pub(super) fn describe(&self, data: &[u8]) -> Option<ItemState<'_>> {
        self.decode_instance(data, false)
    }
    // Both script definitions must be present in the enrolled dictionary.
    // Only these reciprocal pairs have a physical drying transition.
    pub(super) fn wet_towel(&self, registry: u16) -> Option<(u16, f32)> {
        let def = self.entries.get(&registry)?;
        if !self.stock_loot || def.hidden || def.family != "normal" {
            return None;
        }
        let (name, start) = match (def.name.as_str(), def.weight) {
            ("BathTowelWet", 500) => ("Base.BathTowel", 10000.0f32),
            ("DishClothWet", 300) => ("Base.DishCloth", 8000.0f32),
            _ => return None,
        };
        let (dry, script) = self.loot_item(name)?;
        let pair = script.drain?;
        (pair.towel && pair.replacement == Some(registry)).then_some((dry, start))
    }
    pub(super) fn wet_towel_data(&self, registry: u16, id: i32, condition: u8) -> Option<Vec<u8>> {
        let (_, start) = self.wet_towel(registry)?;
        let maximum = self.entries.get(&registry)?.maximum;
        if id <= 0 || condition > maximum {
            return None;
        }
        let mut bytes = registry.to_be_bytes().to_vec();
        bytes.push(255);
        bytes.extend(id.to_be_bytes());
        bytes.push(64);
        if condition != maximum {
            bytes[7] |= 4;
            bytes.push(condition);
        }
        bytes.extend(0x0200_2000u32.to_be_bytes());
        bytes.extend(start.to_be_bytes());
        Some(bytes)
    }
    pub(super) fn preview_towel(&self, registry: u16, handle: i32) -> Option<Vec<u8>> {
        let def = self.entries.get(&registry)?;
        if handle >= 0 || def.hidden || !self.stock_loot {
            return None;
        }
        let id = handle.checked_neg()?;
        if def.drain.is_some_and(|d| d.towel) {
            return self.create_item(registry, id, None).map(|v| v.1);
        }
        self.wet_towel_data(registry, id, def.maximum)
    }
    pub(super) fn decode_instance(&self, data: &[u8], preview: bool) -> Option<ItemState<'_>> {
        if !(8..=documents::MAX_BODY).contains(&data.len()) || data[2] != 255 {
            return None;
        }
        let id = u16::from_be_bytes([data[0], data[1]]);
        let definition = self.entries.get(&id)?;
        if !preview && definition.detached_food() {
            return None;
        }
        let limit = if definition.bag.is_some() || definition.family == "animal" {
            16384
        } else if definition.book.is_some() || definition.initial_map_id().is_some() {
            documents::MAX_BODY
        } else {
            512
        };
        if data.len() > limit {
            return None;
        }
        let mut weight = definition.weight;
        let mut condition = definition.maximum;
        let mut uses = 1;
        let mut favorite = false;
        let mut activated = false;
        let mut b = &data[7..];
        let header = byte(&mut b)?;
        if header & !0x7d != 0 {
            return None;
        }
        if header & 1 != 0 {
            uses = stock::int(&mut b)? as i32;
        }
        if header & 4 != 0 {
            condition = definition.condition(byte(&mut b)? as i8);
        }
        if header & 8 != 0 {
            visual(&mut b)?;
        }
        let header_color = if header & 16 != 0 {
            Some(take(&mut b, 4)?.first_chunk::<4>()?.map(|c| c.wrapping_add(128)))
        } else {
            None
        };
        let item_capacity = if header & 32 != 0 {
            f32::from_bits(stock::int(&mut b)?)
        } else {
            -1.
        };
        let flags_at = data.len() - b.len();
        let mut model_index = None;
        let mut wet_cooldown = None;
        let mut normal_rgb = (definition.family == "normal" || definition.palette.is_some())
            .then_some([255; 3]);
        // The Java loader clears maxCapacity before applying the saved
        // value. Other mechanical properties remain script defaults.
        let mut mechanics = definition.mechanics.filter(|_| item_capacity.is_finite());
        if let Some(part) = &mut mechanics {
            part.max_capacity = None;
        }
        let mut flags = 0;
        let mut repaired = 0;
        let mut custom_name = None;
        let mut print_title = None;
        let mut print_keys = None;
        let mut magazine = None;
        let mut stash = None;
        let mut recorded = None;
        let mut craft_counts = None;
        let mut no_label = false;
        let mut packed_jars = None;
        let mut fluid = None;
        if header & 64 != 0 {
            let bits = stock::int(&mut b)?;
            flags = bits;
            // Unknown tables, byteData, extra ingredients, ammo, attachments
            // and component payloads must not masquerade as plain items.
            const PLAIN: u32 = 2
                | 4
                | 8
                | 64
                | 128
                | 256
                | 1024
                | 2048
                | 4096
                | 8192
                | 16384
                | 32768
                | 65536
                | 2097152
                | 4194304
                | 16777216
                | 33554432
                | 268435456
                | 536870912
                | 1073741824;
            // Only accept byte-exact tables compiled from bound inputs.
            if !self.stock_loot && bits & 1 != 0 && bits & SAVED_WORLD_ROTATION != 0 {
                return None;
            }
            if let Some(spec) = &definition.fluid {
                let component_flags = if self.stock_loot && bits & (8 | 64) == (8 | 64) {
                    custom_name = Some(storage::preference_name(&mut b)?);
                    bits & !(8 | 64)
                } else {
                    bits
                };
                // The indexed model is saved after the entity, ahead
                // of any world angles. Validate the suffix before
                // matching the component against its signed template.
                let model_count = match &definition.indexed {
                    Some(models) => Some(models.model_count()?),
                    None => spec.bottle_models(),
                };
                let (component_flags, body) = if let Some(count) = model_count {
                    if component_flags & (1 << 29) == 0 {
                        return None;
                    }
                    let rotated = component_flags & SAVED_WORLD_ROTATION != 0;
                    let index_at = b.len().checked_sub(4 + 12 * usize::from(rotated))?;
                    let (body, mut tail) = b.split_at_checked(index_at)?;
                    let index = stock::int(&mut tail)?;
                    if index as usize >= count || rotated && !valid_world_rotation(tail) {
                        return None;
                    }
                    model_index = Some(index as i32);
                    (component_flags & !(SAVED_WORLD_ROTATION | (1 << 29)), body)
                } else {
                    (component_flags, b)
                };
                let fill = spec.saved(header, component_flags, body, header_color, model_index)?;
                weight = fill.filled_mass(weight);
                fluid = Some(fill);
                b = &[];
            } else if bits & 1 != 0 && self.stock_loot && definition.bag.is_some()
                && definition.name == "EmptySandbag" && matches!(header, 0x40 | 0x44)
            {
                // An emptied sack records its former contents. A sewn one carries
                // both the fabric and the spool type before the wet timer.
                let flags = bits & !(SAVED_WORLD_ROTATION | 16384);
                craft_counts = Some(self.recipes.sack_counts(id, flags, &mut b)?);
            } else if bits & 1 != 0 && self.stock_loot && definition.book.is_some()
                && (definition.name.ends_with("BagSeed") || definition.name.ends_with("BagSeed2"))
            {
                let flags = bits & !(SAVED_WORLD_ROTATION | 16384);
                craft_counts = Some(self.recipes.seed_counts(id, header, flags, &mut b)?);
            } else if bits & 1 != 0 && definition.family == "normal" {
                // A floor image appends the three rotations after
                // the wet timer. The recipe still authenticates every
                // byte of the original portable item independently.
                let portable = if bits & SAVED_WORLD_ROTATION != 0 {
                    let (body, angles) = b.split_at_checked(b.len().checked_sub(12)?)?;
                    if !valid_world_rotation(angles) {
                        return None;
                    }
                    body
                } else {
                    b
                };
                let portable_flags = bits & !(SAVED_WORLD_ROTATION | if self.stock_loot { 16384 } else { 0 });
                craft_counts = if bits & 2048 != 0 {
                    let [r, g, b, 255] = header_color? else { return None; };
                    if !self.stock_loot || definition.name != "Doily"
                        || !Palette::Fabric.weights().iter().any(|&(i, _)| Palette::Fabric.channels(i) == Some([r, g, b]))
                    { return None; }
                    Some(self.recipes.knit_counts(id, header, portable_flags, portable, [r, g, b])?)
                } else {
                    Some(self.recipes.counts(id, header, portable_flags, portable)?)
                };
                if definition.name == "BoxOfJars" {
                    packed_jars = self.recipes.jar_layout(portable);
                }
                b = &[];
            } else if bits & 1 != 0 && definition.food.is_some_and(|meal| {
                meal.empty_tin || meal.empty_jar || self.recipes.two_ingredients(id)
                    || self.stock_loot && matches!(definition.name.as_str(), "PoppySeed" | "BarleySeed" | "RyeSeed" | "WheatSeed")
            }) {
                let flags = bits & !(SAVED_WORLD_ROTATION | if self.stock_loot { 16384 } else { 0 });
                if self.stock_loot && self.recipes.unlabeled_can(id, header, flags, b) {
                    b = b.strip_prefix(recipes::NO_LABEL)?;
                    no_label = true;
                } else {
                    craft_counts = Some(self.recipes.can_counts(id, header, flags, &mut b)?);
                }
            } else if self.stock_loot && definition.loot.recipe_magazine && bits & 1 != 0 {
                let fixed = bits & !(4 | 8 | 64 | 16384 | SAVED_WORLD_ROTATION);
                if fixed != 0x0200_2001 || header & !4 != 0x40 {
                    return None;
                }
                let title = recipe_title(definition)?;
                b = b.strip_prefix(recipe_table(&title).as_slice())?;
                magazine = Some(title);
            } else if bits & 1 != 0 && self.has_volumes(id) {
                let (display,key)=self.match_volume(id,header,bits,&mut b)?;
                print_title=Some(display);
                magazine=Some(key);
            } else if bits & 1 != 0 {
                let (title, keys) = self.match_newspaper(definition, header, bits, &mut b)?;
                print_title = Some(title.to_owned());
                print_keys = Some(keys);
            } else if bits & !PLAIN != 0 {
                return None;
            }
            favorite = bits & 16384 != 0;
            activated = bits & 2 != 0;
            if bits & 4 != 0 {
                repaired = u16::from_be_bytes(take(&mut b, 2)?.try_into().ok()?);
            }
            if bits & 8 != 0 && fluid.is_none() {
                let value = stock::text(&mut b, 512)?;
                if bits & 64 != 0 {
                    custom_name = std::str::from_utf8(value).ok().map(str::to_owned);
                }
            }
            if bits & 128 != 0 {
                let value = f32::from_bits(stock::int(&mut b)?);
                if !(0.0..=500.).contains(&value) {
                    return None;
                }
                weight = (value * 1000.).round() as u32;
            }
            // Ordinary items keep the trailer verbatim. Read the saved
            // channels from a separate cursor so ground rotations and
            // field edits keep their original offsets.
            if (fluid.is_some() || craft_counts.is_some() && definition.name == "Doily" && bits & 2048 != 0)
                && let Some([r, g, b, _]) = header_color {
                normal_rgb = Some([r, g, b]);
            } else if let Some(rgb) = fluid.and_then(|fill| fill.item_color()) {
                normal_rgb = Some(rgb);
            } else if normal_rgb.is_some() && bits & 2048 != 0 {
                normal_rgb = device::trailer(bits & (2048 - 1), b)
                    .and_then(|body| body.first_chunk::<3>())
                    .map(|rgb| rgb.map(|c| c.wrapping_add(128)));
            }
            if bits & 536870912 != 0 && fluid.is_none() && let Some(models) = &definition.indexed {
                let mut tail = device::trailer(bits & (536870912 - 1), b)?;
                let index = stock::int(&mut tail)?;
                if index as usize >= models.model_count()? {
                    return None;
                }
                model_index = Some(index as i32);
            }
            if bits & 2097152 != 0 {
                mechanics = mechanics.and_then(|mut part| {
                    let mut tail = device::trailer(bits & (2097152 - 1), b)?;
                    part.max_capacity = Some(stock::int(&mut tail)? as i32);
                    Some(part)
                });
            }
            // Bags have no subclass delimiter: consume every supported base
            // field in order before interpreting the container ID and count.
            if definition.bag.is_some()
                || definition.radio.is_some()
                || definition.media_category.is_some() && self.recordings.is_some() && bits & 4194304 != 0
                || definition.family == "animal"
                || definition.family == "weapon"
                || definition.drain.is_some()
                || definition.food.is_some()
                || definition.book.is_some()
                || definition.map_id.is_some()
            {
                for (flag, width) in [
                    (256, 4),
                    (1024, 8),
                    (2048, 3),
                    (4096, 0),
                    (8192, 4),
                    (32768, 0),
                    (2097152, 4),
                    (4194304, 2),
                    (16777216, 4),
                    (268435456, 0),
                    (536870912, 4),
                    (1073741824, 12),
                ] {
                    if bits & flag != 0 {
                        if flag == 2048
                            && let Some(rgb) = definition.food.and_then(|f| f.packed_tint())
                        {
                            if take(&mut b, 3)? != rgb {
                                return None;
                            }
                        } else if flag == 4194304 && definition.media_category.is_some() {
                            let index = i16::from_be_bytes(take(&mut b, 2)?.try_into().ok()?);
                            recorded = Some(self.recordings.as_ref()?.lookup(definition, index)?);
                    } else if flag == SAVED_WORLD_ROTATION && bits & 1 != 0 {
                        if !valid_world_rotation(take(&mut b, 12)?) {
                            return None;
                        }
                    } else if flag == 8192 && self.wet_towel(id).is_some() {
                        let time = f32::from_bits(stock::int(&mut b)?);
                        if time.is_finite() && time >= 0. {
                            wet_cooldown = Some(time);
                        }
                    } else if flag == 8192 && definition.drain.is_some() {
                            if stock::int(&mut b)? != 0 {
                                return None;
                            }
                        } else if width == 0 {
                            let value = stock::text(&mut b, 512)?;
                            if flag == 32768 && definition.family == "map" {
                                stash = std::str::from_utf8(value).ok().map(str::to_owned);
                            }
                        } else {
                            take(&mut b, width)?;
                        }
                    }
                }
            }
        }
        if definition.fluid.is_some() && fluid.is_none() {
            return None;
        }
        if recorded.is_some() && (!b.is_empty() || uses != 1 || activated) {
            return None;
        }
        let custom_tint = normal_rgb.filter(|&[r, g, b]| {
            (definition.palette.is_some() || definition.fluid.as_ref().is_some_and(|f| f.is_soda())
                || definition.name == "Doily" && craft_counts.is_some())
                && flags & 2048 != 0
                && header_color == Some([r, g, b, 255])
        });
        if let Some(drain) = definition.drain {
            // Every charge value, including the transition out of the
            // implicit single-use form, must still fit the portable record.
            let growth = 4 * usize::from(header & 1 == 0 && drain.max_uses() > 1)
                + 4 * usize::from(header & 64 == 0)
                + 4 * usize::from(
                    flags & 128 == 0 && drain.custom_mass(definition.weight, uses).is_some(),
                );
            if !b.is_empty()
                || !drain.valid_save(if custom_tint.is_some() { flags & !2048 } else { flags }, uses, activated)
                || data.len() + growth > 512
                || (flags & 8 != 0 && custom_name.is_none())
                || (activated && condition == 0)
                || (flags & 128 != 0 && weight != drain.mass(definition.weight, uses))
            {
                return None;
            }
            weight = drain.mass(definition.weight, uses);
        }
        let food = if let Some(initial) = definition.food {
            if flags & (128 | 1024 | 65536) != 0
                || activated
                || initial.packed_tint().is_some() && (flags & 2048 == 0 || header & 16 != 0)
            {
                return None;
            }
            let state = if preview && definition.detached_food() {
                if header != 0 || !b.is_empty() { return None; }
                uses = initial.uses();
                initial
            } else {
                let mut model = initial;
                if initial.empty_jar && let Some(counts) = craft_counts {
                    let [(key, 1)] = counts else { return None; };
                    let (_, sealed) = self.loot_item(key)?;
                    if !sealed.food?.preserves || definition.name.strip_suffix("_Open") != Some(sealed.name.as_str()) {
                        return None;
                    }
                    model.copied_jar = true;
                    model.base = sealed.food?.base;
                }
                model.decode(b).or_else(|| {
                    // Cooking inherited from a baking tray is legal only for the
                    // signed, fixed batch outputs. Storage rejects source ID collisions.
                    if let Some(&base) = self.recipes.baked_outputs.get(&id)
                        && !preview
                        && super::storage::factory_id(i32::from_be_bytes(data[3..7].try_into().ok()?))
                    {
                        model.base = base;
                        model.copied_bake = true;
                        return model.decode(b);
                    }
                    if !self.stock_loot || self.recipes.pasta_output != Some(id) { return None; }
                    model.macaroni_serving()?.decode(b)
                })?
            };
            if uses != state.uses() {
                return None;
            }
            weight = state.mass(weight);
            Some(state)
        } else {
            None
        };
        // Older packs may carry opaque page/annotation layouts. Do not
        // revoke their ordinary location or interpret them as editable data.
        let book = definition.book.as_ref().and_then(|book| book.decode(b));
        let map = definition.initial_map_id().and_then(|id| {
            // Older anonymous maps were imported as ordinary items. Do not
            // advance their cursor unless the subclass is fully recognized.
            let payload = if definition.map_id.is_none() {
                if flags & 32768 != 0 {
                    let mut tail = device::trailer(flags & (32768 - 1), b)?;
                    stash = std::str::from_utf8(stock::text(&mut tail, 512)?)
                        .ok()
                        .map(str::to_owned);
                }
                device::trailer(flags, b)?
            } else {
                b
            };
            let map = documents::PaperMap::decode_map(payload)?;
            // A previously assigned town on a generic item must be a pinned
            // map. A specific item cannot be rebound to a different town.
            if map.id == id
                || definition.map_id.is_none()
                    && self.registry(&map.id)
                        .and_then(|i| self.entries.get(&i))
                        .and_then(Definition::script_map_id) == Some(map.id.as_str())
            {
                b = payload;
                Some(map)
            } else {
                None
            }
        });
        let map_media = map.as_ref().and_then(|m| {
            if flags & 32768 == 0 { Some(m.id.clone()) } else { stash }
        });
        // An empty animal exists only while constructing a VM shell
        // before setAnimal or a fully staged item buffer load.
        let shell = preview && self.has_animals() && definition.name == "Animal"
            && header == 0 && b.is_empty();
        let animal = if definition.family == "animal" && !shell {
            if activated || uses != 1 || flags & (1024 | 65536) != 0 {
                return None;
            }
            let physical = i32::from_be_bytes(data[3..7].try_into().ok()?);
            let state = animal::State::decode(self.animals.as_ref()?, physical, b)?;
            weight = state.mass;
            Some(state)
        } else {
            None
        };
        if data.len() > 512
            && definition.bag.is_none()
            && book.is_none()
            && map.is_none()
            && animal.is_none()
        {
            return None;
        }
        let radio = if let Some(spec) = &definition.radio {
            if activated || uses != 1 || flags & (128 | 1024 | 65536) != 0 {
                return None;
            }
            let radio = radio::State::decode(spec, b)?;
            if let Some(index) = radio.media_index
                && self.media_entries().get(index as usize)?.media_type != 0
            {
                return None;
            }
            Some(radio)
        } else {
            None
        };
        if definition.family == "weapon" && !weapon::valid(b) { return None; }
        Some(ItemState {
            animal,
            wet_cooldown,
            item_capacity,
            mechanics,
            normal_rgb,
            saved_rgba: if flags & 2048 != 0 {
                normal_rgb.map(|[r, g, b]| [r, g, b, 255]).or(header_color)
            } else {
                header_color
            },
            custom_tint,
            model_index,
            radio,
            alarm: Alarm::decode(definition, flags, b),
            key: device::key(definition, flags, b),
            book,
            map,
            map_media,
            food,
            base_end: data.len() - b.len(),
            flags_at,
            flags,
            repaired,
            custom_name,
            recipe_title: magazine,
            print_title,
            print_keys,
            recorded,
            fluid,
            craft_counts,
            no_label,
            packed_jars,
            definition,
            condition,
            weight,
            uses,
            favorite,
            activated,
        })
    }
}
#[cfg(test)]
mod baked_weapon_tests {
    use super::*;
    #[test]
    #[ignore = "requires the local prepared world and pinned stock packs"]
    fn rolling_pin_keeps_its_saved_image_and_script_weight() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/world");
        let bytes = std::fs::read(dir.join("stock-world.data")).unwrap();
        let assets = crate::server::stock::Assets::decode(&bytes).unwrap();
        let definitions = Definitions::load(&dir, assets.dictionary()).unwrap();
        let hex = "05e2ff75221a2a400200200000000000018002193f8ccccd3e4ccccd3f0000003f2b851f0000000000000000";
        let body: Vec<u8> = hex.as_bytes().chunks_exact(2).map(|pair|
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect();
        assert_eq!(definitions.registry("Base.RollingPin"), Some(1506));
        assert_eq!(definitions.kind(&body), Some(ORDINARY + 1500));
        let state = definitions.describe(&body).unwrap();
        assert_eq!(state.definition.name, "RollingPin");
        assert_eq!(state.condition, 8);
        assert_eq!(state.weight, 1500);
    }
}

fn recipe_title(d: &Definition) -> Option<String> {
    let book = d.book.as_ref()?;
    (d.simple && d.loot.recipe_magazine && d.family == "literature"
        && book.pages == -1 && !book.writable && book.skill.is_empty()
        && book.recipes.as_ref().is_some_and(|list| !list.is_empty()))
        .then(|| format!("Base.{}", d.name))
}
pub(super) fn recipe_table(title: &str) -> Vec<u8> {
    // v251 Kahlua maps use an int entry count and a type byte
    // before each of the key and value. Both are strings here.
    let mut table = 1u32.to_be_bytes().to_vec();
    for text in ["literatureTitle", title] {
        table.push(0);
        stock::utf(&mut table, text.as_bytes());
    }
    table
}
fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (x, y) = b.split_at_checked(n)?;
    *b = y;
    Some(x)
}
fn byte(b: &mut &[u8]) -> Option<u8> {
    Some(take(b, 1)?[0])
}
// An unvaried bag keeps its script model and uses the v251 absent fields
// for texture, tint, hue and decal. No asset paths or synthesized texture
// indices enter a save. Alternate models for held items are transient.
fn bag_visual(out: &mut Vec<u8>, name: &str, model: &str) {
    out.push(0);
    stock::utf(out, format!("Base.{name}").as_bytes());
    stock::utf(out, b"");
    stock::utf(out, model.as_bytes());
    out.extend([0; 6]); // empty blood, dirt, hole and three patch arrays
}
pub(in crate::server) struct Visual {
    pub back: [u8; 2],
    pub full: String,
    pub alternate: String,
    pub model: String,
    pub base: i8,
    pub choice: i8,
    pub tint: Option<[u8; 3]>,
    pub hue: Option<f32>,
    pub decal: Option<String>,
}
impl Visual {
    pub(super) fn read(data: &[u8]) -> Option<Self> {
        let header = *data.get(7)?;
        if header & 8 == 0 {
            return None;
        }
        let at = 8 + usize::from(header & 1 != 0) * 4 + usize::from(header & 4 != 0);
        let mut input = data.get(at..)?;
        let mut b = input;
        // Consume the complete structure with the same widths as the
        // ordinary-item scanner before exposing any part of the visual.
        visual(&mut input)?;
        let flags = byte(&mut b)?;
        let text = |b: &mut &[u8]| Some(std::str::from_utf8(stock::text(b, 512)?).ok()?.to_owned());
        let full = text(&mut b)?;
        let alternate = text(&mut b)?;
        let model = text(&mut b)?;
        let tint = if flags & 1 != 0 {
            Some(take(&mut b, 3)?.try_into().ok()?)
        } else {
            None
        };
        let base = if flags & 2 != 0 {
            byte(&mut b)? as i8
        } else {
            -1
        };
        let choice = if flags & 4 != 0 {
            byte(&mut b)? as i8
        } else {
            -1
        };
        let hue = if flags & 8 != 0 {
            let h = f32::from_bits(stock::int(&mut b)?);
            if !h.is_finite() {
                return None;
            }
            Some(h)
        } else {
            None
        };
        let decal = if flags & 16 != 0 {
            Some(text(&mut b)?)
        } else {
            None
        };
        // ItemVisual writes blood and dirt first. Short arrays omit
        // trailing body parts and the decoder supplies their zero values.
        let mut back = [0; 2];
        for value in &mut back {
            let size = usize::from(byte(&mut b)?);
            *value = take(&mut b, size)?.get(17).copied().unwrap_or(0);
        }
        Some(Self {
            back,
            full,
            alternate,
            model,
            base,
            choice,
            tint,
            hue,
            decal,
        })
    }
}

fn visual(b: &mut &[u8]) -> Option<()> {
    let flags = byte(b)?;
    if flags & !31 != 0 {
        return None;
    }
    for _ in 0..3 {
        stock::text(b, 512)?;
    }
    for (mask, n) in [(1, 3), (2, 1), (4, 1), (8, 4)] {
        if flags & mask != 0 {
            take(b, n)?;
        }
    }
    if flags & 16 != 0 {
        stock::text(b, 512)?;
    }
    for _ in 0..6 {
        let n = byte(b)?;
        take(b, n.into())?;
    }
    Some(())
}
