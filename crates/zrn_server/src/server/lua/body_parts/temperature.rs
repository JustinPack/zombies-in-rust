//! Only complete thermal tables have a regulator. Materialize the node
//! methods on first access while retaining identity through either path.
use super::*;
mod readings;

const METHODS: &str = r#"
local damage, part, bindReadings, float, advance, api = ...
local slots = api.thermalSlots
local attach, abs = setmetatable, math.abs
local index = BodyPartType.ToIndex
local surface, distance = BodyPartType.GetSkinSurface, BodyPartType.GetDistToCore
local kind = BodyPartType.FromIndex
local parent = BodyPartContacts.getParent
local descendants = BodyPartContacts.getChildren
local bloodSlots = {}
for i=0,BodyPartType.MAX:index()-1 do
    bloodSlots[BloodBodyPartType.FromIndex(i)] = i
end
local function slot(i, getter) return function(self) return slots[getter](self[i]) end end
local node = {
    getCelcius=slot(1,'getCelcius'),getSkinCelcius=slot(2,'getSkinCelcius'),getHeatDelta=slot(3,'getHeatDelta'),
    getPrimaryDelta=slot(4,'getPrimaryDelta'),getSecondaryDelta=slot(5,'getSecondaryDelta'),getInsulation=slot(6,'getInsulation'),
    getWindresist=slot(7,'getWindresist'),getBodyWetness=slot(8,'getBodyWetness'),getClothingWetness=slot(9,'getClothingWetness')
}
function node:getName() return BodyPartType.getDisplayName(kind(self.slot)) end
function node:isCore()
    local core=self.slot==6
    if self.explicitCore~=nil then core=self.explicitCore end
    return slots.isCore(core)
end
function node:hasUpstream() return parent(kind(self.slot))~=nil end
function node:hasDownstream()
    return #descendants(kind(self.slot))>0
end
function node:getDistToCore() return slots.getDistToCore(distance(kind(self.slot))) end
function node:getSkinSurface() return slots.getSkinSurface(surface(kind(self.slot))) end
function node:getBodyResponse() return (self[4]+self[5])*0.5 end
local nodeMT={__index=node,__metatable=false}
local regulator={
    getSetPoint=slot(1,'getSetPoint'),getMetabolicRate=slot(2,'getMetabolicRate'),getMetabolicRateReal=slot(3,'getMetabolicRateReal'),
    getHeatGeneration=slot(3,'getHeatGeneration'),getMetabolicTarget=slot(4,'getMetabolicTarget'),getBodyHeatDelta=slot(5,'getBodyHeatDelta'),
    getCoreHeatDelta=slot(6,'getCoreHeatDelta'),getThermalDamage=slot(7,'getThermalDamage')
}
function regulator:getNodeSize() return #self.nodes end
function regulator:getNode(i)
    local n=self.nodes[i+1]
    if n and not n.slot then
        n.slot=i
        attach(n,nodeMT)
    end
    return n
end
function regulator:getNodeForType(t)
    if t then return self:getNode(index(t)) end
end
function regulator:getNodeForBloodType(t)
    local i=bloodSlots[t]
    if i then return self:getNode(i) end
end
function regulator:getCoreTemperature() return self.nodes[7][1] end
local detached=attach({},{__mode='k'})
function regulator:setMetabolicTarget(target)
    if not detached[self] and self.damage.regulator==self then return self.damage:raiseHeatTarget(target) end
    local value=float(type(target)=='table' and target:getMet() or target)
    if value>=0 and value>=self[4] then self[4]=math.min(value,Metabolics.MAX:getMet()) end
end
regulator.getCoreCelcius=regulator.getCoreTemperature
function regulator:getCoreRateOfChange() return slots.getCoreRateOfChange(abs(self.change)) end
function regulator:thermalChevronUp() return slots.thermalChevronUp(self.change>=0) end
function regulator:thermalChevronCount() return self.chevrons end
function regulator:getExternalAirTemperature() return slots.getExternalAirTemperature(self.air) end
function regulator:getTimedActionTimeModifier() return self.action end
function regulator:getMovementModifier() return self.movement end
function regulator:getCombatModifier()
    -- The extreme temperature tier stops movement but retains a tenth of speed.
    return self.movement==0 and 0.1 or self.movement
end
function regulator:getCatchAColdDelta() return self.risk end
function regulator:getEnergy()
    local stats=self.damage:getParentChar():getStats()
    local function reserve(value)
        return float(1-float(float(float(.4)*value)+float(float(float(.6)*value)*value)))
    end
    local hunger=reserve(stats:get(CharacterStat.HUNGER))
    local fatigue=reserve(stats:get(CharacterStat.FATIGUE))
    return float(float(float(.6)*hunger)+float(float(.4)*fatigue))
end
function regulator:getBodyFluids()
    return float(1-self.damage:getParentChar():getStats():get(CharacterStat.THIRST))
end
function regulator:getFatigueMultiplier() return slots.getFatigueMultiplier(self.fatigueCost) end
function regulator:getEnergyMultiplier() return slots.getEnergyMultiplier(self.energyCost) end
function regulator:getFluidsMultiplier() return slots.getFluidsMultiplier(self.fluidCost) end
local setScale=bindReadings(regulator, node)
function regulator:setSimulationMultiplier(value) setScale(value) end
local regulatorMT={__index=regulator,__metatable=false}
local counters=attach({},{__mode='k'})
function regulator:reset()
    if not detached[self] and self.damage.regulator==self then self.damage:resetThermal() end
    if detached[self] then detached[self]={0,37,0} end
    self[1],self[2],self[4]=37,Metabolics.Default:getMet(),Metabolics.Default:getMet()
    self[5],self[6],self[7]=0,0,0
    for i=1,#self.nodes do
        local n=self.nodes[i]
        n[1],n[2],n[3],n[4],n[5]=i==7 and 37 or 35,33,0,0,0
    end
end
function regulator:save(output)
    for i=1,7 do output:putFloat(self[i]) end
    local tail=counters[self]
    output:putFloat(tail[1])
    output:putFloat(tail[2])
    output:putInt(#self.nodes)
    for i=1,#self.nodes do
        output:putInt(i-1)
        for j=1,9 do output:putFloat(self.nodes[i][j]) end
    end
end
local function loadIndependent(self,input,version)
    local function read() return float(input:getFloat()) end
    local fields={read(),read(),version>=243 and read() or self[3],read(),read(),read(),read()}
    local tail={read(),version>=249 and read() or counters[self][2]}
    local count=input:getInt()
    assert(count>=0 and count%1==0 and count<=4096,'invalid thermal node count')
    local nodes={}
    for i=1,count do
        local slot=input:getInt()+1
        local data={read(),read(),read(),read(),read(),version>=241 and read() or 0,
            version>=243 and read() or 0,version>=243 and read() or 0,version>=243 and read() or 0}
        if self.nodes[slot] then nodes[slot]=data end
    end
    for i=1,7 do self[i]=fields[i] end
    counters[self]=tail
    for slot,data in pairs(nodes) do
        for j=1,9 do self.nodes[slot][j]=data[j] end
    end
    detached[self]={0,self.nodes[7][1],0}
end
local function updateIndependent(self)
    local cache=assert(detached[self],'cannot advance an admitted regulator')
    local p=self.damage:getParentChar()
    if not p then return end
    local clock,climate=getGameTime(),getClimateManager()
    local s=p:getStats()
    local values={}
    for i=1,24 do values[i]=s:get(CharacterStat.ORDERED_STATS[i]) end
    if cache[4]~=nil then values[19]=cache[4] end
    local n=p.getNutrition and p:getNutrition()
    local bag=p.getInventory and p:getInventory()
    local capacity=p.getMaxWeight and p:getMaxWeight() or 0
    local load=bag and capacity>0 and bag:getCapacityWeight()/capacity or 0
    local motion=0
    if p.isPlayerMoving and p:isPlayerMoving() then
        motion=p:isSprinting() and 3 or p:IsRunning() and 2 or p:isSneaking() and 4 or 1
    end
    local air=climate:getAirTemperatureForCharacter(p,false)
    local felt=climate:getAirTemperatureForCharacter(p,true)
    advance(self,counters[self],cache,values,n and n:getWeight() or 80,
        {air,felt,climate:getHumidity(),load},
        {clock:getMultiplier(),clock:getGameWorldSecondsSinceLastUpdate(),motion,self:getSimulationMultiplier()})
end
local function independent(body)
    local base=Metabolics.Default:getMet()
    local reg=attach({37,base,base,base,0,0,0,nodes={},damage=body,
        change=0,chevrons=0,air=27,action=1,movement=1,risk=0,
        fatigueCost=1,energyCost=1,fluidCost=1,readings={0,0,0,0},load=loadIndependent,update=updateIndependent},regulatorMT)
    for i=1,BodyPartType.MAX:index() do reg.nodes[i]={37,33,0,0,0,0,0,0,0} end
    detached[reg]={0,37,0}
    counters[reg]={0,0}
    local source=body:getThermoregulator()
    if source then reg.observedAir,reg.observedWind=source.observedAir,source.observedWind end
    return reg
end
local function thermalNode(owner,core,temperature,body,layers)
    if layers==nil then core,temperature,body,layers=false,core,temperature,body end
    return attach({float(temperature),33,0,0,0,0,0,0,0,explicitCore=core,slot=index(body:getType()),
        layers=float(layers)},nodeMT)
end
local constants={
    new=independent,ThermalNode={new=thermalNode},
    setSimulationMultiplier=setScale,
    getSkinCelciusMin=function() return 20 end,
    getSkinCelciusFavorable=function() return 33 end,
    getSkinCelciusMax=function() return 42 end
}
Thermoregulator=constants
function damage:getThermoregulator() return self.regulator end
function part:getThermalNode()
    local reg=self.regulator
    if reg then return reg:getNode(self.position-1) end
end
function part:getInnerTemperature()
    local n=self:getThermalNode()
    return n and n[1] or 0
end
function part:getSkinTemperature()
    local n=self:getThermalNode()
    return n and n[2] or 0
end
return function(d,reg,counter,duration)
    d.regulator=attach(reg,regulatorMT)
    counters[reg]={counter,duration}
    reg.damage=d
    for i=1,#d.rows do d.rows[i].regulator=reg end
end
"#;

fn readings_array<const N: usize>(row: &Table) -> mlua::Result<[f32; N]> {
    let mut values = [0.; N];
    for (i, value) in values.iter_mut().enumerate() {
        *value = row.raw_get(i + 1)?;
    }
    Ok(values)
}
fn advance_preview(
    lua: &Lua,
    (reg, tail, cache, stats, weight, air, step): (Table, Table, Table, Table, f64, Table, Table),
) -> mlua::Result<()> {
    let mut header = [0.; 9];
    header[..7].copy_from_slice(&readings_array::<7>(&reg)?);
    header[7..].copy_from_slice(&readings_array::<2>(&tail)?);
    let rows = reg.raw_get::<Table>("nodes")?;
    let mut nodes = [[0f32; 9]; 17];
    for (i, node) in nodes.iter_mut().enumerate() {
        *node = readings_array(&rows.raw_get::<Table>(i + 1)?)?;
    }
    let preview = survival::Simulation::preview_regulator(
        header, nodes, readings_array(&cache)?, readings_array(&stats)?, weight,
        readings_array(&air)?, readings_array(&step)?,
    ).ok_or_else(bad)?;
    let v = preview.view();
    for (i, value) in v.header.iter().enumerate() {
        reg.raw_set(i + 1, *value)?;
    }
    for (i, node) in v.nodes.iter().enumerate() {
        let row = rows.raw_get::<Table>(i + 1)?;
        for (j, value) in node.iter().enumerate() {
            row.raw_set(j + 1, *value)?;
        }
    }
    for (i, value) in preview.cache().into_iter().enumerate() {
        cache.raw_set(i + 1, value)?;
    }
    tail.raw_set(1, v.counters[0])?;
    tail.raw_set(2, v.counters[1])?;
    reg.raw_set("change", v.change)?;
    reg.raw_set("chevrons", v.chevrons)?;
    reg.raw_set("air", v.outside)?;
    reg.raw_set("action", v.action_time)?;
    reg.raw_set("movement", v.movement)?;
    reg.raw_set("risk", v.cold_delta)?;
    reg.raw_set("energyCost", v.energy_cost)?;
    reg.raw_set("fatigueCost", v.fatigue_cost)?;
    reg.raw_set("fluidCost", v.fluid_cost)?;
    reg.raw_set("readings", lua.create_sequence_from(v.readings)?)?;
    if let Some([ambient, felt]) = v.air_sample {
        reg.raw_set("observedAir", ambient)?;
        reg.raw_set("observedWind", felt)?;
    }
    Ok(())
}
fn thermal_slots(lua: &Lua) -> mlua::Result<Table> {
    let slots = lua.create_table()?;
    fn read_f32(lua: &Lua, table: &Table, name: &str, getter: fn(&f32) -> f32) -> mlua::Result<()> {
        table.raw_set(name, lua.create_function(move |_, slot: f32| Ok(getter(&slot)))?)
    }
    fn read_f64(lua: &Lua, table: &Table, name: &str, getter: fn(&f64) -> f64) -> mlua::Result<()> {
        table.raw_set(name, lua.create_function(move |_, slot: f64| Ok(getter(&slot)))?)
    }
    fn read_bool(lua: &Lua, table: &Table, name: &str, getter: fn(&bool) -> bool) -> mlua::Result<()> {
        table.raw_set(name, lua.create_function(move |_, slot: bool| Ok(getter(&slot)))?)
    }
    read_f32(lua, &slots, "getBodyHeatDelta", crate::native_methods::migrated_97d5ff3a15634b6338a9)?;
    read_f32(lua, &slots, "getCoreHeatDelta", crate::native_methods::migrated_43332c81e8425112afcb)?;
    read_f32(lua, &slots, "getCoreRateOfChange", crate::native_methods::migrated_2d1044ab5b08f558b5cf)?;
    read_f32(lua, &slots, "getDbg_primTotal", crate::native_methods::migrated_390b1c22316548d7517b)?;
    read_f32(lua, &slots, "getDbg_secTotal", crate::native_methods::migrated_d251df9c5d25fada307a)?;
    read_f32(lua, &slots, "getDbg_totalHeat", crate::native_methods::migrated_9236b178e66b67859773)?;
    read_f32(lua, &slots, "getDbg_totalHeatRaw", crate::native_methods::migrated_9966cb3119eb69ac1ca9)?;
    read_f64(lua, &slots, "getEnergyMultiplier", crate::native_methods::migrated_761026f73af87b5528f8)?;
    read_f32(lua, &slots, "getExternalAirTemperature", crate::native_methods::migrated_1d78c7505234bf99853c)?;
    read_f64(lua, &slots, "getFatigueMultiplier", crate::native_methods::migrated_b82ddf23f0cc5b763705)?;
    read_f64(lua, &slots, "getFluidsMultiplier", crate::native_methods::migrated_d89059956ddf5bfc4e06)?;
    read_f32(lua, &slots, "getHeatGeneration", crate::native_methods::migrated_bb8ac385f165745597e7)?;
    read_f32(lua, &slots, "getMetabolicRate", crate::native_methods::migrated_c363ea6f2ed2c3cd1cb7)?;
    read_f32(lua, &slots, "getMetabolicRateReal", crate::native_methods::migrated_f27c5ce7bb40b0b6c80c)?;
    read_f32(lua, &slots, "getMetabolicTarget", crate::native_methods::migrated_abf774e17df8aee20fe9)?;
    read_f32(lua, &slots, "getSetPoint", crate::native_methods::migrated_94752220412edb5f8214)?;
    read_f32(lua, &slots, "getThermalDamage", crate::native_methods::migrated_b40702c93b61ab01eeca)?;
    read_f32(lua, &slots, "getBodyWetness", crate::native_methods::migrated_256c6c11fb45c360eaa3)?;
    read_f32(lua, &slots, "getCelcius", crate::native_methods::migrated_8d1fc7f7108f6026a2dd)?;
    read_f32(lua, &slots, "getClothingWetness", crate::native_methods::migrated_1fd03ea8d867fc75ae6c)?;
    read_f32(lua, &slots, "getDistToCore", crate::native_methods::migrated_acccf5ed41f5e0ac3cf4)?;
    read_f32(lua, &slots, "getHeatDelta", crate::native_methods::migrated_689876ee5375900a6386)?;
    read_f32(lua, &slots, "getInsulation", crate::native_methods::migrated_88d125652b5b8122122c)?;
    read_f32(lua, &slots, "getPrimaryDelta", crate::native_methods::migrated_b7e6f6d20b9b166c3f29)?;
    read_f32(lua, &slots, "getSecondaryDelta", crate::native_methods::migrated_338fbaa4a691adb62620)?;
    read_f32(lua, &slots, "getSkinCelcius", crate::native_methods::migrated_23af6e9d2dcf147a6f7d)?;
    read_f32(lua, &slots, "getSkinSurface", crate::native_methods::migrated_979c87dfa11fc4de2117)?;
    read_f32(lua, &slots, "getWindresist", crate::native_methods::migrated_ccd76a7889622aed56df)?;
    read_bool(lua, &slots, "thermalChevronUp", crate::native_methods::migrated_3c44d496e47d17942088)?;
    read_bool(lua, &slots, "isCore", crate::native_methods::migrated_d6801c6294ba8ed525e8)?;
    Ok(slots)
}
pub(super) fn install(lua: &Lua, api: &Table, damage: Table, parts: Table) -> mlua::Result<()> {
    let slots = thermal_slots(lua)?;
    api.raw_set("thermalSlots", slots)?;
    let readings = readings::install(lua, api)?;
    let attach = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<Function>((damage, parts, readings,
            lua.create_function(|_, n: f32| n.is_finite().then_some(n).ok_or_else(bad))?,
            lua.create_function(advance_preview)?,
            api.clone(),
        ))?;
    api.raw_set("thermal", attach)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
    damage: Table,
) -> mlua::Result<()> {
    let Some(v) = survival.thermal_view(id.owner) else {
        return Ok(());
    };
    let lua = &engine.lua;
    let reg = lua.create_sequence_from(v.header.iter().copied())?;
    let nodes = lua.create_table_with_capacity(v.nodes.len(), 0)?;
    for row in v.nodes {
        nodes.raw_push(lua.create_sequence_from(*row)?)?;
    }
    reg.raw_set("nodes", nodes)?;
    reg.raw_set("change", v.change)?;
    reg.raw_set("chevrons", v.chevrons)?;
    reg.raw_set("air", v.outside)?;
    reg.raw_set("action", v.action_time)?;
    reg.raw_set("movement", v.movement)?;
    reg.raw_set("risk", v.cold_delta)?;
    reg.raw_set("energy", v.energy)?;
    reg.raw_set("fluids", v.fluids)?;
    reg.raw_set("fatigueCost", v.fatigue_cost)?;
    reg.raw_set("energyCost", v.energy_cost)?;
    reg.raw_set("fluidCost", v.fluid_cost)?;
    reg.raw_set("readings", lua.create_sequence_from(v.readings)?)?;
    if let Some([air, wind]) = v.air_sample {
        reg.raw_set("observedAir", air)?;
        reg.raw_set("observedWind", wind)?;
    }
    engine
        .api
        .raw_get::<Function>("thermal")?
        .call::<()>((damage, reg, v.counters[0], v.counters[1]))
}
