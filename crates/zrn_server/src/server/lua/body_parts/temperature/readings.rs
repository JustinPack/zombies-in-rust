//! Thermal observations from the last eligible active update. When a
//! position is unsupported, expose no invented wind or air temperature.
use super::*;

const METHODS: &str = r#"
local rates, normal, limit, api, validate, float = ...
api.thermalSpeed=rates[1]
local function bound(x, low, high)
    if x < low then return low end
    if x > high then return high end
    return x
end
local function unit(x) return bound(x,0,1) end
local function centered(x) return unit((x+1)/2) end
local function layers(node)
    if node.layers then return node.layers end
    local i = node.slot
    if i <= 1 or i == 8 then return 1 end
    if i <= 7 then return 0.25 end
    return 0.5
end
return function(r,n)
    local values={MetabolicRateInc=rates[2],MetabolicRateDec=rates[3],BodyHeat=rates[4],
        CoreHeatExpand=rates[5],CoreHeatContract=rates[6],SkinCelcius=rates[7],
        SkinCelciusExpand=rates[7],SkinCelciusContract=rates[8],PrimaryDelta=rates[9],SecondaryDelta=rates[10]}
    function r:getSimulationMultiplier(mode)
        if mode==nil then return api.thermalSpeed end
        local name=mode:name()
        assert(Thermoregulator.Multiplier[name]==mode,'invalid thermal multiplier')
        -- The paired switch has no numeric arm for the Default token.
        local factor=assert(values[name],'no thermal rate for '..name)
        return float(factor*api.thermalSpeed)
    end
    for _,name in ipairs({'Default','MetabolicRateInc','MetabolicRateDec','BodyHeat',
        'CoreHeatExpand','CoreHeatContract','SkinCelcius'}) do
        r['get'..name..'Multiplier']=function(self)
            return self:getSimulationMultiplier(Thermoregulator.Multiplier[name])
        end
    end
    function r:getTemperatureAir() return self.observedAir end
    function r:getTemperatureAirAndWind() return self.observedWind end
    function r:getDbg_totalHeatRaw() return api.thermalSlots.getDbg_totalHeatRaw(self.readings[1]) end
    function r:getDbg_totalHeat() return api.thermalSlots.getDbg_totalHeat(self.readings[2]) end
    function r:getDbg_primTotal() return api.thermalSlots.getDbg_primTotal(self.readings[3]) end
    function r:getDbg_secTotal() return api.thermalSlots.getDbg_secTotal(self.readings[4]) end
    function r:getCoreTemperatureUI()
        local t = bound(self:getCoreTemperature(),20,42)
        if t < 37 then return (t-20)/34 end
        return 0.5+(t-37)/10
    end
    function r:getHeatGenerationUI()
        local heat = bound(self[3],0,limit)
        if heat < normal then return 0.5*heat/normal end
        return 0.5+0.5*(heat-normal)/(limit-normal)
    end
    function n:getSkinCelciusUI()
        local t = bound(self[2],20,42)
        if t < 33 then return (t-20)/26 end
        -- The upper branch is intentionally not clamped again at one.
        return 0.5+(t-33)/9
    end
    function n:getHeatDeltaUI() return centered(self[3]*0.2) end
    function n:getPrimaryDeltaUI() return centered(self[4]) end
    function n:getSecondaryDeltaUI() return centered(self[5]) end
    function n:getInsulationUI() return unit(self[6]*layers(self)) end
    function n:getWindresistUI() return unit(self[7]*layers(self)) end
    function n:getBodyWetnessUI() return unit(self[8]) end
    function n:getClothingWetnessUI() return unit(self[9]) end
    function n:getBodyResponseUI() return centered(self:getBodyResponse()) end
    return function(value) api.thermalSpeed=validate(value) end
end
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<Function> {
    let rates = lua.create_sequence_from(survival::Simulation::thermal_rates())?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call((
        rates,
        survival::met::DEFAULT,
        survival::met::MAXIMUM,
        api.clone(),
        lua.create_function(|_, n: f32| survival::Simulation::thermal_scale(n).ok_or_else(bad))?,
        lua.create_function(|_, n: f32| n.is_finite().then_some(n).ok_or_else(bad))?,
    ))
}
