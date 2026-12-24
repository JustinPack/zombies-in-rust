//! Nutrition direction and fitness queries are captured alongside the live
//! player's weight. Keep references held by old event calls self-contained.
use super::*;

const METHODS: &str = r#"
local playerById = ...
local function gaining(self) return self.weightFlags[1] end
local function rapid(self) return self.weightFlags[2] end
local function losing(self) return self.weightFlags[3] end
local function trouble(self) return self.weightFlags[4] end
local function fitness(self) return self.weightFlags[5] end
return function(id,flags)
    local n = playerById(id):getNutrition()
    n.weightFlags = flags
    n.isIncWeight = gaining
    n.isIncWeightLot = rapid
    n.isDecWeight = losing
    n.characterHaveWeightTrouble = trouble
    n.canAddFitnessXp = fitness
end
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let attach = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<Function>(player)?;
    api.raw_set("nutritionFlags", attach)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
) -> mlua::Result<()> {
    let flags = survival.nutrition_flags(id.owner).ok_or_else(bad)?;
    let values = engine.lua.create_sequence_from(flags)?;
    engine
        .api
        .raw_get::<Function>("nutritionFlags")?
        .call::<()>((id.online(), values))
}
