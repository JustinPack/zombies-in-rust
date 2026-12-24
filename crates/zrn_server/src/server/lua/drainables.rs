//! Keep the script's raw replacement field distinct from its full type.
//! The supported inventory catalog is scoped to Base. Explicit module
//! references and absent replacements pass through unchanged.
use super::*;

fn replacement_name(_: &Lua, row: Table) -> mlua::Result<Option<String>> {
    let Some(values) = row.raw_get::<Option<Table>>("drain")? else {
        return Ok(None);
    };
    let name = values.raw_get::<Option<String>>("ReplaceOnDeplete")?;
    Ok(name.map(|name| crate::server::strings::qualify("Base", &name)))
}

// Retain the pinned full/replacement weights outside the script
// table. These callbacks only modify the event's detached item.
pub(super) struct Snapshot {
    index: usize,
    id: i32,
    world_item: bool,
    custom: bool,
    recalculate: Function,
}

// Raw script constructors and admitted rows share the same
// charge conversion and fractional weight rounding. Only rows
// backed by a definition have a pinned replacement weight.
fn calculator(lua: &Lua, spec: inventory::DrainSpec, full: u32) -> mlua::Result<Function> {
    lua.create_function(move |_,
        (count, delta, empty, amount, source): (i32, f32, f32, Option<f32>, Option<i32>)|
    {
        if !(delta.is_finite() && delta > 0. && empty.is_finite())
            || source.is_some_and(|max| max <= 0)
            || amount.is_some_and(|v| !v.is_finite())
        {
            return Err(bad());
        }
        let mut charge = spec;
        charge.delta = delta;
        charge.empty = empty;
        let count = match (amount, source) {
            (Some(value), None) => charge.uses_from_fraction(value),
            (None, Some(maximum)) => charge.uses_from_item(count, maximum),
            (None, None) => count,
            _ => return Err(bad()),
        };
        let fraction = charge.fraction(count);
        let weight = charge.custom_mass(full, count);
        if !fraction.is_finite() || weight.is_some_and(|n| !n.is_finite()) {
            return Err(bad());
        }
        Ok((count, delta, charge.max_uses(), fraction, weight))
    })
}

pub(super) fn project(
    lua: &Lua, row: &Table, drain: inventory::DrainSpec, uses: i32, replacement: Option<&str>,
) -> mlua::Result<()> {
    let values = lua.create_table()?;
    values.raw_set("UseDelta", drain.delta)?;
    values.raw_set("CurrentUsesFloat", drain.fraction(uses))?;
    values.raw_set("MaxUses", drain.max_uses())?;
    values.raw_set("WeightEmpty", drain.empty)?;
    values.raw_set("ReplaceOnDeplete", replacement)?;
    values.raw_set("TicksPerEquipUse", drain.ticks)?;
    values.raw_set("keep", drain.keep)?;
    values.raw_set("equip", drain.equip)?;
    values.raw_set("switch", drain.switch)?;
    values.raw_set("consolidate", drain.consolidate)?;
    values.raw_set("LightStrength", drain.strength)?;
    values.raw_set("LightDistance", drain.distance)?;
    values.raw_set("TorchDot", drain.dot)?;
    values.raw_set("cone", drain.cone)?;
    row.raw_set("drain", values)?;
    Ok(())
}

pub(super) fn snapshots(
    lua: &Lua,
    view: &inventory::InventoryView<'_>,
) -> mlua::Result<Vec<Snapshot>> {
    let mut entries = Vec::new();
    for (i, item) in view.items.iter().enumerate() {
        let Some(state) = &item.state else { continue };
        let Some(spec) = state.definition.drain else { continue };
        let full = state.definition.weight;
        let recalculate = calculator(lua, spec, full)?;
        entries.push(Snapshot {
            index: i + 1,
            id: item.id,
            world_item: spec.use_world_item,
            custom: state.is_custom_weight(),
            recalculate,
        });
    }
    Ok(entries)
}

fn scalar(_: &Lua, n: f32) -> mlua::Result<f32> {
    if n.is_finite() { Ok(n) } else { Err(bad()) }
}

fn heat(_: &Lua, value: f32) -> mlua::Result<(f32, f32)> {
    if !value.is_finite() {
        return Err(bad());
    }
    let value = value.clamp(0., 3.);
    Ok((value, (1. - value) / 3.))
}

const METHODS: &str = r#"
local qualify,scalar,heat,api=...
local charges=setmetatable({}, {__mode='k'})
local methods={getReplaceOnDepleteFullType=qualify}
local function change(row,count,delta,amount,maximum,weight)
    local d=row.drain
    local n,step,limit,fraction,mass=charges[row](count,delta,d.WeightEmpty,amount,maximum)
    row[7],d.UseDelta,d.MaxUses,d.CurrentUsesFloat=n,step,limit,fraction
    local visible=d.ReplaceOnDeplete and mass
    if weight and d.changedReplacement then
        mass,visible=nil,nil
        local script=row:getScriptItem()
        if script then
local full=script:getActualWeight()
if d.ReplaceOnDeplete and fraction>=1 then
    mass,visible=full,full
else
    local replacement=d.ReplaceOnDeplete and getScriptManager():FindItem(qualify(row))
    if replacement then
        local empty=replacement:getActualWeight()
        visible=scalar(scalar(scalar(full-empty)*fraction)+empty)
    end
    local tare=d.WeightEmpty
    mass=tare~=0 and scalar(scalar(scalar(full-tare)*fraction)+tare) or visible
end
        end
    end
    if weight and mass~=nil then
        row[8],d.custom=math.max(0,mass),true
        if visible then d.weight=math.max(0,visible) end
    end
end
function methods:getWeight() return self.drain.weight end
function methods:isEmptyUses() return self:getCurrentUsesFloat()<=0 end
function methods:setWeight(value) self.drain.weight=math.max(0,scalar(value)) end
function methods:setActualWeight(value) self[8]=math.max(0,scalar(value)) end
function methods:setReplaceOnDeplete(value)
    assert(value==nil or type(value)=='string' and #value<=256)
    self.drain.ReplaceOnDeplete,self.drain.changedReplacement=value,true
end
function methods:setCurrentUses(n)
    change(self,n,self.drain.UseDelta,nil,nil,true)
end
function methods:randomizeUses()
    local maximum=self:getMaxUses()
    if maximum<=1 then return end
    local amount=1+ZombRand(maximum)
    if self:hasTag(ItemTag.LESS_FULL) then amount=math.min(amount,1+ZombRand(maximum)) end
    self:setCurrentUses(amount)
end
function methods:setCurrentUsesFloat(amount)
    change(self,self[7],self.drain.UseDelta,amount,nil,true)
end
methods.setUsedDelta=methods.setCurrentUsesFloat
function methods:setCurrentUsesFrom(other)
    change(self,other:getCurrentUses(),self.drain.UseDelta,nil,other:getMaxUses(),true)
end
-- The deprecated raw count setters do not recalculate carried weight.
function methods:setUses(n) change(self,n,self.drain.UseDelta) end
function methods:setUsesFrom(other) self:setUses(other:getUses()) end
function methods:setUseDelta(delta) change(self,self[7],delta) end
function methods:setWeightEmpty(n) self.drain.WeightEmpty=scalar(n) end
function methods:updateWeight() self:setCurrentUses(self[7]) end
function methods:isCustomWeight() return self.drain.custom end
function methods:setCustomWeight(v)
    assert(type(v)=='boolean')
    self.drain.custom=v
end
function methods:isUseWorldItem() return self.drain.worldItem end
function methods:isUseWhileUnequiped() return self.drain.unequipped end
function methods:setUseWhileUnequiped(v)
    assert(type(v)=='boolean')
    self.drain.unequipped=v
end
function methods:setUseWhileEquiped(v)
    assert(type(v)=='boolean')
    self.drain.equip=v
end
function methods:setCanConsolidate(v)
    assert(type(v)=='boolean')
    self.drain.consolidate=v
end
function methods:setTicksPerEquipUse(n)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647)
    self.drain.TicksPerEquipUse=n
end
function methods:getTicks() return self.drain.ticks end
function methods:setTicks(t) self.drain.ticks=scalar(t) end
function methods:getHeat() return self.drain.heat end
function methods:getInvHeat() return self.drain.invHeat end
function methods:setHeat(t) self.drain.heat,self.drain.invHeat=heat(t) end
function methods:setCanBeActivated(value)
    assert(type(value)=='boolean')
    self.drain.switch=value
end
function methods:getReplaceOnCooked() return self.drain.onCookedList end
function methods:setReplaceOnCooked(v) self.drain.onCookedList=v end
function methods:getOnCooked() return self.drain.onCooked end
function methods:setOnCooked(v)
    assert(v==nil or type(v)=='string')
    self.drain.onCooked=v
end
function methods:getOnEat() return self.drain.onEat end
-- The enrolled DrainableComboItem returns no Energy. ResourceEnergy is
-- a separate component and is not inferred from remaining item charges.
function methods:getEnergy() return nil end
function methods:isEnergy() return self:getEnergy()~=nil end
function methods:setOnEat(v)
    assert(v==nil or type(v)=='string')
    self.drain.onEat=v
end
local function exposedTowel(v)
    local full=v:getFullType()
    if full~='Base.BathTowel' and full~='Base.DishCloth' then return false end
    local world=v:getWorldItem()
    local sq=world and world:getSquare()
    return sq and world:getObjectIndex()~=-1 and sq.isOutside and sq:isOutside() or false
end
function methods:shouldUpdateInWorld() return exposedTowel(self) end
function methods:finishupdate()
    if not api.editablePreview(self) then return true end
    local inv=self:getContainer()
    if inv then
        local parent=inv:getParent()
        if self:getHeat()~=inv:getTemperature() or inv:isTemperatureChanging()
or inv:getType()=='campfire' or parent and parent.isPropaneBBQ then return false end
    end
    return not exposedTowel(self)
end
local function soak(v,rate)
    local d=v.drain
    if not RainManager.isRaining() or not exposedTowel(v) then
        d.towel=0
        return
    end
    if v:getCurrentUses()>0 then
        local change=scalar(scalar(scalar(0.5*RainManager.getRainIntensity())/1000)*rate)
        d.towel=scalar((d.towel or 0)+change)
        local amount=math.floor(scalar(d.towel/d.UseDelta))
        if amount<=0 then return end
        v:setCurrentUses(math.max(0,v:getCurrentUses()-amount))
        d.towel=scalar(d.towel-scalar(amount*d.UseDelta))
    end
    if v:getCurrentUses()<=0 and v:getReplaceOnDeplete() then
        local out=InventoryItemFactory.CreateItem(v:getReplaceOnDeplete())
        if out then v:getWorldItem():swapItem(out) end
    end
end
local function deplete(v)
    local inv=v:getContainer()
    if not inv then return end
    local replacement
    if v:getReplaceOnDeplete() then
        replacement=inv:AddItem(v:getReplaceOnDepleteFullType())
        if not replacement then return end
        replacement:copyConditionStatesFrom(v)
    elseif v:isKeepOnDeplete() then return end
    api.removePreviewItem(v,replacement)
end
function methods:Use(crafting,internal,sync)
    if not api.editablePreview(self) then return end
    if self:getWorldItem() then
        api.usePreviewItem(self,false,false,1,false,false)
        self:checkSyncItemFields(sync)
        return
    end
    self:setUses(self:getCurrentUses()-1)
    if self:getCurrentUses()<=0 then
        if self:isKeepOnDeplete() and not self:getReplaceOnDeplete() then
self:checkSyncItemFields(sync)
return
        end
        deplete(self)
    end
    self:updateWeight()
    self:checkSyncItemFields(sync)
end
local function temperature(v,rate)
    local inv=v:getOutermostContainer()
    local target=inv and inv:getTemperature() or 1
    local h=v:getHeat()
    if h>target then h=math.max(math.max(0.2,target),scalar(h-scalar(scalar(0.001)*rate))) end
    if h<target then h=math.min(math.min(3,target),scalar(h+scalar(scalar(target/1000)*rate))) end
    v:setHeat(h)
end
function methods:update()
    if not api.editablePreview(self) then return end
    self:calculateTimeMultiplier()
    local d,rate=self.drain,self.timeMultiplier
    temperature(self,rate)
    if d.equip and self:getCurrentUses()>0 then
        local inv=self:getContainer()
        local actor=inv and inv:getParent()
        local held=actor and (actor.isHandItem and actor:isHandItem(self)
or actor.isAttachedItem and actor:isAttachedItem(self))
        if not held then
if d.switch and self:isActivated() then self:setActivated(false) end
        elseif not d.switch or self:isActivated() then
local minute=math.floor(getGameTime():getMinutes()/10)*10
if d.lastMinute~=minute then
    if d.lastMinute then self:Use() end
    d.lastMinute=minute
end
        end
    end
    if not api.editablePreview(self) then return end
    if d.unequipped and self:getCurrentUses()>0 and (not d.switch or self:isActivated()) then
        local step=d.TicksPerEquipUse
        assert(step>0,'invalid tick interval')
        d.ticks=scalar(d.ticks+rate)
        if d.ticks>=step then
-- Collapse full intervals in constant time even for a script-
-- supplied tick count. Only the final use can deplete a stack.
local amount=math.min(self:getCurrentUses(),math.floor(d.ticks/step))
d.ticks=scalar(d.ticks%step)
if amount>1 and (not self:getWorldItem() or self:isDisappearOnUse()) then
    self:setCurrentUses(self:getCurrentUses()-amount+1)
end
self:Use()
        end
    end
    if not api.editablePreview(self) then return end
    if self:getCurrentUses()<=0 then deplete(self) end
    if api.editablePreview(self) then soak(self,rate) end
end
local function attach(row,recalculate,worldItem,custom)
    charges[row]=recalculate
    local d=row.drain
    d.custom,d.worldItem,d.unequipped,d.ticks=custom,worldItem,false,0
    d.heat,d.invHeat,d.weight=1,0,row[8]
    if not d.ReplaceOnDeplete and d.WeightEmpty~=0 then
        local script=row.getScriptItem and row:getScriptItem()
        if script then d.weight=script:getActualWeight() end
    end
    for name,func in pairs(methods) do row[name]=func end
end
DrainableComboItem={}
function DrainableComboItem.new(module,name,kind,spec)
    local v=api.constructLeaf(module,name,kind,spec)
    v.family='drainable'
    v:setItemType(ItemType.DRAINABLE)
    attach(v,api.initDrainFrame(v),false,false)
    return v
end
return attach
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let calculator = calculator(lua, inventory::DrainSpec::default(), 1000)?;
    api.raw_set("initDrainFrame", lua.create_function(move |lua, row: Table| {
        project(lua, &row, inventory::DrainSpec::default(), 1, None)?;
        Ok(calculator.clone())
    })?)?;
    let method = lua.load(METHODS).set_mode(ChunkMode::Text).call::<Function>((
        lua.create_function(replacement_name)?,
        lua.create_function(scalar)?,
        lua.create_function(heat)?,
        api.clone(),
    ))?;
    api.raw_set("drainableDetails", method)
}

pub(super) fn attach(api: &Table, rows: &Table, entries: Vec<Snapshot>) -> mlua::Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    let method = api.raw_get::<Function>("drainableDetails")?;
    for entry in entries {
        let row = rows.raw_get::<Table>(entry.index)?;
        if row.raw_get::<i32>(1)? != entry.id {
            return Err(bad());
        }
        method.call::<()>((row, entry.recalculate, entry.world_item, entry.custom))?;
    }
    Ok(())
}
