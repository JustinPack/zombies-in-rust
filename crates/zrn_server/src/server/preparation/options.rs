//! Small closed subset of 42.22.2 options. Parse only typed world settings.
//! No INI passthrough. The live host still controls access and capacity.
use super::fail;
use crate::server::stock::utf;
use std::{collections::BTreeMap, io};

pub(super) fn public_options(reset: u32, spawn: [i32; 3]) -> Vec<u8> {
    let [x, y, z] = spawn;
    let point = format!("{x},{y},{z}");
    let reset = reset.to_string();
    let fields = [
        ("AnnounceDeath", "false"),
        ("ChatStreams", "s,r,a,w,y,sh,f,all"),
        ("DoLuaChecksum", "true"),
        ("GlobalChat", "true"),
        ("Map", "Muldraugh, KY"),
        ("MaxPlayers", "32"),
        ("Mods", ""),
        ("Open", "false"),
        ("PauseEmpty", "true"),
        ("Public", "false"),
        ("ResetID", reset.as_str()),
        ("SleepAllowed", "false"),
        ("SleepNeeded", "false"),
        ("SpawnPoint", point.as_str()),
        ("WorkshopItems", ""),
    ];
    let mut out = (fields.len() as u32).to_be_bytes().to_vec();
    for (name, value) in fields {
        utf(&mut out, name.as_bytes());
        utf(&mut out, value.as_bytes());
    }
    out
}

const INTEGERS: &[(&str, i32, i32, i32)] = &[
    ("StartYear", 1, 100, 1),
    ("StartMonth", 1, 12, 7),
    ("StartDay", 1, 31, 23),
    ("StartTime", 1, 9, 2),
    ("DayLength", 1, 27, 4),
    ("TimeSinceApo", 1, 13, 1),
    ("WaterShutModifier", -1, i32::MAX, 14),
    ("ElecShutModifier", -1, i32::MAX, 14),
    ("Temperature", 1, 5, 3),
    ("Rain", 1, 5, 3),
    ("ErosionSpeed", 1, 5, 3),
    ("ErosionDays", -1, 36500, 0),
    ("GeneratorTileRange", 1, 100, 20),
    ("GeneratorVerticalPowerRange", 1, 15, 3),
    ("StatsDecrease", 1, 5, 3),
    ("EndRegen", 1, 5, 3),
    ("InjurySeverity", 1, 3, 2),
    ("DecayingCorpseHealthImpact", 1, 5, 3),
    ("FoodRotSpeed", 1, 5, 3),
    ("FridgeFactor", 1, 6, 3),
    ("DaysForRottenFoodRemoval", -1, i32::MAX, -1),
    ("Zombies", 1, 6, 4),
    ("ZombieLore.Mortality", 1, 7, 5),
    ("ZombieLore.Transmission", 1, 4, 1),
    ("ZombiePopLootEffect", 0, 20, 10),
    ("HoursForLootRespawn", 0, i32::MAX, 0),
    ("SeenHoursPreventLootRespawn", 0, i32::MAX, 0),
    ("MaxItemsForLootRespawn", 0, i32::MAX, 5),
    ("MaximumDiminishedLoot", 0, 100, 0),
    ("DaysUntilMaximumDiminishedLoot", 0, 3650, 3650),
];

const SWITCHES: &[(&str, bool)] = &[
    ("EnableSnowOnGround", true),
    ("AllowExteriorGenerator", true),
    ("Nutrition", false),
    ("ZombieHealthImpact", false),
    ("SeeNotLearntRecipe", true),
    ("ZombieVoronoiNoise", true),
    ("ConstructionPreventsLootRespawn", true),
];

const NUMBERS: &[(&str, f64, f64, f64)] = &[
    ("GeneratorFuelConsumption", 0., 100., 0.1),
    ("LightBulbLifespan", 0., 1000., 1.),
    ("MinutesPerPage", 0., 60., 2.),
    ("MultiplierConfig.Global", 0., 1000., 1.),
    ("ZombieConfig.PopulationMultiplier", 0., 4., 0.65),
    ("RollsMultiplier", 0.1, 100., 1.),
];

const LOOT: &[&str] = &[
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
];

pub(super) struct Sandbox {
    pub packet: Vec<u8>,
    pub time: Vec<u8>,
    pub erosion: Vec<u8>,
    pub post_silence: bool,
}

fn bad_option() -> io::Error {
    fail("unknown or invalid sandbox setting in world.txt")
}

pub(super) fn compile(mut requested: BTreeMap<&str, &str>) -> io::Result<Sandbox> {
    let mut integers = BTreeMap::new();
    let mut fields = BTreeMap::new();
    for &(name, low, high, default) in INTEGERS {
        let value = match requested.remove(name) {
            Some(raw) => raw
                .parse::<i32>()
                .ok()
                .filter(|v| (low..=high).contains(v))
                .ok_or_else(bad_option)?,
            None => default,
        };
        integers.insert(name, value);
        fields.insert(name, value.to_string());
    }
    for &(name, default) in SWITCHES {
        let value = match requested.remove(name) {
            Some(raw) => raw.parse::<bool>().map_err(|_| bad_option())?,
            None => default,
        };
        fields.insert(name, value.to_string());
    }
    fields.insert("MultiplierConfig.GlobalToggle", "true".to_owned());
    for (name, low, high, default) in NUMBERS
        .iter()
        .copied()
        .chain(LOOT.iter().map(|&name| (name, 0., 4., 0.6)))
    {
        let value = match requested.remove(name) {
            Some(raw) => raw
                .parse::<f64>()
                .ok()
                .filter(|v| (low..=high).contains(v))
                .ok_or_else(bad_option)?,
            None => default,
        };
        fields.insert(name, value.to_string());
    }
    if !requested.is_empty() {
        return Err(bad_option());
    }
    let mut packet = b"SAND".to_vec();
    for n in [251, 6, fields.len() as u32] {
        packet.extend(n.to_be_bytes());
    }
    for (name, value) in fields {
        utf(&mut packet, name.as_bytes());
        utf(&mut packet, value.as_bytes());
    }
    utf(&mut packet, b"Apocalypse");
    Ok(Sandbox {
        packet,
        time: start_time(&integers),
        erosion: erosion(&integers),
        post_silence: integers["TimeSinceApo"] > 1,
    })
}

fn start_time(fields: &BTreeMap<&str, i32>) -> Vec<u8> {
    // Fresh start. Calendar validity is checked by clock::Rules before publication.
    let hour = [7f32, 9., 12., 14., 17., 21., 0., 2., 5.][(fields["StartTime"] - 1) as usize];
    let mut out = 1f32.to_be_bytes().to_vec();
    out.extend(0i32.to_be_bytes()); // nights survived
    out.extend(750i32.to_be_bytes()); // initial GameTime target
    out.extend(0f32.to_be_bytes()); // previous time of day
    out.extend(hour.to_be_bytes());
    out.extend((fields["StartDay"] - 1).to_be_bytes());
    out.extend((fields["StartMonth"] - 1).to_be_bytes());
    out.extend((1992 + fields["StartYear"]).to_be_bytes());
    out.extend([0; 12]); // two obsolete floats and count
    out.push(1);
    out.extend(0i32.to_be_bytes()); // empty GameTime mod data
    out
}

fn erosion(fields: &BTreeMap<&str, i32>) -> Vec<u8> {
    let days = fields["ErosionDays"];
    let (tick, span) = if days > 0 {
        (144, days as f32)
    } else {
        let ticks = [28, 72, 144, 288, 720][(fields["ErosionSpeed"] - 1) as usize];
        (ticks, (ticks * 100) as f32 / 144.)
    };
    let elapsed = ((fields["TimeSinceApo"] - 1) * 30) as f32;
    let progress = ((elapsed / span).min(1.) * 100.).floor() as i32;
    let mut out = Vec::with_capacity(148);
    for value in [
        16i32, 32, 64, 96, 128, 144, 196, 255, 0, 200, 125, 50, // fresh noise seeds
        tick, 0, progress, 0, 38, 25, 0, 7, 31,
    ] {
        out.extend(value.to_be_bytes());
    }
    out.extend(12.5f32.to_be_bytes());
    for value in [64i32, 128, 255] {
        out.extend(value.to_be_bytes());
    }
    for rain in [
        0.39f32, 0.35, 0.39, 0.4, 0.35, 0.37, 0.29, 0.26, 0.23, 0.23, 0.3, 0.32,
    ] {
        out.extend(rain.to_be_bytes());
    }
    out
}
