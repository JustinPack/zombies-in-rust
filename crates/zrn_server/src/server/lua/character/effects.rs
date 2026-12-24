//! Current effect timers and scalar modifiers. The active antidepressant
//! delta differs from the onset timer in the saved character image.
use super::*;

const METHODS: &str = r#"
local playerById = ...
local function getter(index)
    return function(p) return p.effectValues[index] end
end
local accessors={
    getDepressEffect=getter(1),getDepressDelta=getter(2),
    getBetaEffect=getter(3),getBetaDelta=getter(4),
    getPainEffect=getter(5),getPainDelta=getter(6),
    getSleepingTabletEffect=getter(7),getSleepingTabletDelta=getter(8),
    getEffectiveFatigue=getter(9),getIdleSquareTime=getter(10),
    getThirstMultiplier=getter(11),getFatiqueMultiplier=getter(12),
    getTimedActionTimeModifier=getter(13),getHungerMultiplier=getter(14)
}
local function modifier(index)
    return function(p) return p.skillModifiers[index] end
end
local skillModifiers={
    getHammerSoundMod=modifier(1),getWeldingSoundMod=modifier(2),
    getBarricadeTimeMod=modifier(3),getMetalBarricadeStrengthMod=modifier(4),
    getBarricadeStrengthMod=modifier(5),getSneakSpotMod=modifier(6),
    getNimbleMod=modifier(7),getFatigueMod=modifier(8),
    getLightfootMod=modifier(9),getPacingMod=modifier(10),
    getHyperthermiaMod=modifier(11),getRecoveryMod=modifier(12),
    getWeightMod=modifier(13),getSprintMod=modifier(14),
    getBaseForceOpenChance=modifier(15),getMaxWeightBase=modifier(16),
    getMaxWeightDelta=modifier(17)
}
local iterate=pairs
return function(id,values,modifiers)
    local p=playerById(id)
    p.effectValues=values
    for method,read in iterate(accessors) do p[method]=read end
    p.skillModifiers=modifiers
    for method,read in iterate(skillModifiers) do p[method]=read end
end
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let attach = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<Function>(player)?;
    api.raw_set("effects", attach)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
) -> mlua::Result<()> {
    let fields = survival.effect_values(id.owner).ok_or_else(bad)?;
    let modifiers = survival.skill_modifiers(id.owner).ok_or_else(bad)?;
    let values = engine.lua.create_sequence_from(fields)?;
    let modifiers = engine.lua.create_sequence_from(modifiers)?;
    engine
        .api
        .raw_get::<Function>("effects")?
        .call::<()>((id.online(), values, modifiers))
}
