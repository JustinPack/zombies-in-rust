//! Food snapshots use the domain calculations from the native meal record.
//! None of these methods enters a persistence transaction or grants a serving.
use super::{ChunkMode, Lua, Table};
// Share the native freshness, mood and nutritional calculations between
// ordinary signed rows and script-only Food constructors.
pub(super) fn attach_food(
    lua: &Lua, row: &Table, f: crate::server::inventory::Food, powered_freezer: bool,
    uses: f32, food_type: Option<&str>, spice: bool,
) -> mlua::Result<()> {
    let values = lua.create_table()?;
    values.raw_set("freezable", f.freezable)?;
    values.raw_set("melt", f.melt)?;
    values.raw_set("frozen", f.frozen)?;
    values.raw_set("progress", f.freezing_time)?;
    values.raw_set("freezer", powered_freezer)?;
    let [calories, proteins, lipids, carbs] = f.nutrients;
    for (name, v) in [
        ("Age", f.age),
        ("LastAged", f.last),
        ("Heat", f.heat),
        ("BaseHunger", f.base),
        ("HungChange", f.hunger),
        ("HungerChange", f.effective_hunger()),
        ("ThirstChange", f.effective_thirst()),
        ("ThirstChangeUnmodified", f.thirst),
        ("StressChange", f.effective_stress()),
        ("StressChangeUnmodified", f.stress),
        ("EndChange", f.endurance),
        ("EnduranceChange", f.effective_endurance()),
        ("EnduranceChangeUnmodified", f.endurance),
        ("UnhappyChange", f.effective_unhappy()),
        ("UnhappyChangeUnmodified", f.unhappy),
        ("BoredomChange", f.mood(f.boredom)),
        ("BoredomChangeUnmodified", f.boredom),
        ("FatigueChange", f.fatigue),
        ("Calories", calories),
        ("Proteins", proteins),
        ("Lipids", lipids),
        ("Carbohydrates", carbs),
        (
            "CurrentUsesFloat",
            if f.base == 0. {
                uses
            } else {
                f.hunger.abs()
            },
        ),
        ("MinutesToCook", f.minutes_to_cook),
        ("MinutesToBurn", f.minutes_to_burn),
    ] {
        values.raw_set(name, v)?;
    }
    values.raw_set(
        "MaxUses",
        if f.base == 0. {
            1
        } else {
            (f.base * 100.).abs() as i32
        },
    )?;
    values.raw_set("recipe", f.opening_recipe)?;
    values.raw_set("onCooked", f.jar_callback())?;
    values.raw_set("cookable", f.cookable)?;
    values.raw_set("dangerous", f.dangerous_uncooked)?;
    values.raw_set("poisonPower", f.food_power())?;
    values.raw_set("detection", f.detection_level())?;
    values.raw_set("herbalist", f.herbalist_type())?;
    values.raw_set("cooked", f.cooked)?;
    values.raw_set("burnt", f.burnt)?;
    values.raw_set("microwaved", f.cooked_in_microwave)?;
    values.raw_set("cookMinute", f.last_cook_minute)?;
    values.raw_set("cookTime", f.cooking_time)?;
    values.raw_set("goodHot", f.good_hot)?;
    values.raw_set("badCold", f.bad_cold)?;
    values.raw_set("badMicrowave", f.bad_in_microwave)?;
    values.raw_set("removeNegativeEffectOnCooked", f.remove_negative)?;
    values.raw_set("painReduction", f.pain_reduction())?;
    values.raw_set("fluReduction", f.flu_reduction())?;
    values.raw_set("foodSicknessChange", f.raw_food_sickness())?;
    values.raw_set("cannedFood", f.canned)?;
    values.raw_set("bakeInto", f.bake_into)?;
    if let Some(vessel) = f.empty_vessel() {
        row.raw_set("replaceOnUse", vessel)?;
    }
    values.raw_set("OffAge", f.fresh)?;
    values.raw_set("OffAgeMax", f.rotten)?;
    values.raw_set("packaged", f.packaged)?;
    values.raw_set("stage", f.stage())?;
    values.raw_set("foodType", food_type)?;
    values.raw_set("isSpice", spice)?;
    if f.herbalist_type().is_some() {
        values.raw_set("onEat", "RecipeCodeOnEat.consumeWildFoodGeneric")?;
    }
    values.raw_set("refresh", lua.create_function(move |_, data: Table| {
        // Derive scripted changes with the same temperature and
        // nutritional rules as the admitted food record.
        let mut meal = f;
        meal.age = data.raw_get("Age")?;
        meal.fresh = data.raw_get("OffAge")?;
        meal.rotten = data.raw_get("OffAgeMax")?;
        meal.cooked = data.raw_get("cooked")?;
        meal.burnt = data.raw_get("burnt")?;
        meal.frozen = data.raw_get("frozen")?;
        meal.good_hot = data.raw_get("goodHot")?;
        meal.bad_cold = data.raw_get("badCold")?;
        meal.hunger = data.raw_get("HungChange")?;
        meal.heat = data.raw_get("Heat")?;
        meal.thirst = data.raw_get("ThirstChangeUnmodified")?;
        meal.unhappy = data.raw_get("UnhappyChangeUnmodified")?;
        meal.boredom = data.raw_get("BoredomChangeUnmodified")?;
        meal.stress = data.raw_get("StressChangeUnmodified")?;
        meal.endurance = data.raw_get("EnduranceChangeUnmodified")?;
        let fertilized = data.raw_get::<Option<bool>>("fertilized")?.unwrap_or(false);
        data.raw_set("stage", if fertilized { 0 } else { meal.stage() })?;
        data.raw_set("HungerChange", meal.effective_hunger())?;
        data.raw_set("ThirstChange", meal.effective_thirst())?;
        data.raw_set("EnduranceChange", meal.effective_endurance())?;
        data.raw_set("EndChange", meal.endurance)?;
        data.raw_set("StressChange", if fertilized { meal.stress } else { meal.effective_stress() })?;
        data.raw_set("UnhappyChange", if fertilized { meal.unhappy } else { meal.effective_unhappy() })?;
        data.raw_set("BoredomChange", if fertilized { meal.boredom } else { meal.mood(meal.boredom) })
    })?)?;
    row.raw_set("food", values)?;
    Ok(())
}
pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    api.raw_set("initFoodFrame", lua.create_function(|lua, row: Table| {
        attach_food(lua, &row, crate::server::inventory::Food::default(), false, 1., None, false)
    })?)?;
    let single = lua.create_function(|_, n: f64| {
        let value = n as f32;
        if !value.is_finite() { return Err(super::bad()); }
        Ok(value)
    })?;
    let jar = lua.create_function(|_, (age, limit): (f32, i32)| {
        if !age.is_finite() || limit <= 0 { return Err(super::bad()); }
        let state = crate::server::inventory::Food::jar_age(age, limit);
        if !state.0.is_finite() { return Err(super::bad()); }
        Ok(state)
    })?;
    lua.load(FIELDS).set_mode(ChunkMode::Text).call::<()>((api.clone(), single, jar))
}

const FIELDS: &str = r#"
local api,float,jarAge=...
local methods,item=api.foodMethods,api.itemMethods
Food={}
function Food.new(module,name,kind,spec)
    local v=api.constructLeaf(module,name,kind,spec)
    v.family='food'
    v:setItemType(ItemType.FOOD)
    api.initFoodFrame(v)
    local f=v.food
    f.originalTexture=v:getTexture()
    f.originalWorld=v:getWorldTexture()
    f.explicitTexture=type(spec)=='string'
    local display=v.getName
    for key,fn in pairs(methods) do v[key]=fn end
    v.getDisplayName=display
    v.OnAddedToContainer=api.previewFoodMove
    v.OnBeforeRemoveFromContainer=api.previewFoodMove
    return v
end
-- Food stores nominal weight and actual weight separately. Recompute the
-- carried mass from the script portion or the custom mass on detached edits.
local function rawMass(self)
    local script=self:getScriptItem()
    return self.food.actualMass or (script and script:getActualWeight()) or self[8]
end
local function portionMass(self)
    local f=self.food
    local extra=self:haveExtraItems()
    local raw=rawMass(self)
    if f.customMass and not extra then return raw end
    local script=self:getScriptItem()
    if not script then return raw end
    local tare
    if self:getReplaceOnUse() then
        local empty=getScriptManager():FindItem(self:getReplaceOnUseFullType())
        if empty then tare=empty:getActualWeight() end
    end
    local full,fraction=script:getActualWeight(),1
    if extra then
        full=float(raw+self:getExtraItemsWeight())
        fraction=f.BaseHunger==0 and 0 or float(f.HungChange/f.BaseHunger)
    else
        local initial=script:getHungerChange()
        if initial<0 then fraction=float(float(f.HungChange*100)/initial)
        elseif tare and script:getThirstChange()<0 then
fraction=float(float(self:getThirstChange()*100)/script:getThirstChange())
        end
    end
    tare=tare or 0
    return float(float(float(full-tare)*fraction)+tare)
end
local function refreshMass(self)
    if not api.editablePreview or not api.editablePreview(self) then return end
    self[8]=portionMass(self)
end
function methods:getActualWeightUnmodded()
    if self:getDisplayName()==self:getFullType() then return 0 end
    return math.max(0,rawMass(self))
end
function methods:getActualWeight()
    if not api.editablePreview or not api.editablePreview(self) then return self[8] end
    return portionMass(self)
end
function methods:isCustomWeight() return self.food.customMass==true end
function methods:setCustomWeight(value)
    self.food.customMass=value==true
    refreshMass(self)
end
function methods:setActualWeight(value)
    self.food.actualMass=math.max(0,float(value))
    refreshMass(self)
end
function methods:getWeight()
    if self:getReplaceOnUse()~=nil then return self:getActualWeight() end
    local script=self:getScriptItem()
    return self.food.nominalMass or (script and script:getActualWeight()) or self[8]
end
function methods:setWeight(value) self.food.nominalMass=math.max(0,float(value)) end
local list=ArrayList.new
local function trunc(n)
    return math.max(-2147483648,math.min(2147483647,n<0 and math.ceil(n) or math.floor(n)))
end
local function refresh(self)
    local f=self.food
    if f.BaseHunger==0 then
        f.MaxUses,f.CurrentUsesFloat=1,self[7]
    else
        self[7]=trunc(math.abs(float(f.HungChange*100)))
        f.MaxUses=trunc(math.abs(float(f.BaseHunger*100)))
        f.CurrentUsesFloat=math.abs(f.HungChange)
    end
    f.refresh(f)
    refreshMass(self)
end
api.refreshFoodFrame=refresh
local effects={Age=true,OffAge=true,OffAgeMax=true,cooked=true,burnt=true,Heat=true,
    frozen=true,goodHot=true,badCold=true,fertilized=true,HungChange=true,BaseHunger=true,
    StressChangeUnmodified=true,EnduranceChangeUnmodified=true,ThirstChangeUnmodified=true,
    UnhappyChangeUnmodified=true,BoredomChangeUnmodified=true}
local function assign(self,key,kind,value)
    if kind=='f' then value=float(value)
    elseif kind=='i' then
        assert(value%1==0 and value>=-2147483648 and value<=2147483647,'invalid food quantity')
    elseif kind=='b' then assert(type(value)=='boolean')
    elseif kind=='s' then assert(value==nil or type(value)=='string')
    elseif kind=='l' then assert(value==nil or type(value)=='table') end
    if key=='replaceOnCooked' then self.food.bakeInto=nil end
    self.food[key]=value
    if effects[key] then refresh(self) end
end
local function bind(method,key,kind)
    if method:sub(1,3)=='set' then
        methods[method]=function(self,value) assign(self,key,kind,value) end
    else
        methods[method]=function(self)
if key=='replaceOnCooked' and self.food.bakeInto then
    local names=list()
    names:add(self.food.bakeInto)
    self.food.replaceOnCooked=names
    self.food.bakeInto=nil
end
            local value=self.food[key]
            if value~=nil then return value end
            if kind=='b' then return false end
            if kind=='f' or kind=='i' then return 0 end
        end
    end
end
-- Direct field selectors emitted by tools/food_fields.py.
bind('canBeFrozen','freezable','b')
bind('getAnimalHatch','animalHatch','s')
bind('getAnimalHatchBreed','animalHatchBreed','s')
bind('getBaseHunger','BaseHunger','f')
bind('getBoredomChangeUnmodified','BoredomChangeUnmodified','f')
bind('getCalories','Calories','f')
bind('getCarbohydrates','Carbohydrates','f')
bind('getChef','chef','s')
bind('getCompostTime','compostTime','f')
bind('getCustomEatSound','customEatSound','s')
bind('getEndChange','EnduranceChangeUnmodified','f')
bind('getEnduranceChangeUnmodified','EnduranceChangeUnmodified','f')
bind('getFertilizedTime','fertilizedTime','i')
bind('getFluReduction','fluReduction','i')
bind('getFoodType','foodType','s')
bind('getHeat','Heat','f')
bind('getHerbalistType','herbalist','s')
bind('getHungChange','HungChange','f')
bind('getLastCookMinute','cookMinute','i')
bind('getLipids','Lipids','f')
bind('getMilkQty','milkQty','i')
bind('getMilkType','milkType','s')
bind('getOnCooked','onCooked','s')
bind('getOnEat','onEat','s')
bind('getPainReduction','painReduction','f')
bind('getPoisonDetectionLevel','detection','i')
bind('getPoisonLevelForRecipe','poisonLevelForRecipe','i')
bind('getPoisonPower','poisonPower','i')
bind('getProteins','Proteins','f')
bind('getReplaceOnCooked','replaceOnCooked','l')
bind('getReplaceOnRotten','melt','s')
bind('getRottenTime','rottenTime','f')
bind('getSpices','spices','l')
bind('getStressChangeUnmodified','StressChangeUnmodified','f')
bind('getThirstChangeUnmodified','ThirstChangeUnmodified','f')
bind('getTimeToHatch','timeToHatch','i')
bind('getUnhappyChangeUnmodified','UnhappyChangeUnmodified','f')
bind('getUseForPoison','useForPoison','i')
bind('getUseOnConsume','useOnConsume','s')
bind('isBadCold','badCold','b')
bind('isBadInMicrowave','badInMicrowave','b')
bind('isCookedInMicrowave','microwaved','b')
bind('isFertilized','fertilized','b')
bind('isFrozen','frozen','b')
bind('isGoodHot','goodHot','b')
bind('isPackaged','packaged','b')
bind('isPoison','poison','b')
bind('isRemoveNegativeEffectOnCooked','removeNegativeEffectOnCooked','b')
bind('isSpice','isSpice','b')
bind('isTainted','isTainted','b')
bind('isbDangerousUncooked','dangerous','b')
bind('setAnimalHatch','animalHatch','s')
bind('setAnimalHatchBreed','animalHatchBreed','s')
bind('setBadCold','badCold','b')
bind('setBadInMicrowave','badInMicrowave','b')
bind('setBaseHunger','BaseHunger','f')
bind('setCalories','Calories','f')
bind('setCanBeFrozen','freezable','b')
bind('setCarbohydrates','Carbohydrates','f')
bind('setChef','chef','s')
bind('setCompostTime','compostTime','f')
bind('setCookedInMicrowave','microwaved','b')
bind('setCustomEatSound','customEatSound','s')
bind('setEndChange','EnduranceChangeUnmodified','f')
bind('setEnduranceChange','EnduranceChangeUnmodified','f')
bind('setFertilized','fertilized','b')
bind('setFertilizedTime','fertilizedTime','i')
bind('setFluReduction','fluReduction','i')
bind('setFoodSicknessChange','foodSicknessChange','i')
bind('setFoodType','foodType','s')
bind('setFrozen','frozen','b')
bind('setGoodHot','goodHot','b')
bind('setHeat','Heat','f')
bind('setHerbalistType','herbalist','s')
bind('setHungChange','HungChange','f')
bind('setLastCookMinute','cookMinute','i')
bind('setLipids','Lipids','f')
bind('setMilkQty','milkQty','i')
bind('setMilkType','milkType','s')
bind('setOnCooked','onCooked','s')
bind('setOnEat','onEat','s')
bind('setPackaged','packaged','b')
bind('setPainReduction','painReduction','f')
bind('setPoisonDetectionLevel','detection','i')
bind('setPoisonLevelForRecipe','poisonLevelForRecipe','i')
bind('setPoisonPower','poisonPower','i')
bind('setProteins','Proteins','f')
bind('setRemoveNegativeEffectOnCooked','removeNegativeEffectOnCooked','b')
bind('setReplaceOnCooked','replaceOnCooked','l')
bind('setReplaceOnRotten','melt','s')
bind('setRotten','rotten','b')
bind('setRottenTime','rottenTime','f')
bind('setSpice','isSpice','b')
bind('setTainted','isTainted','b')
bind('setThirstChange','ThirstChangeUnmodified','f')
bind('setUseForPoison','useForPoison','i')
bind('setUseOnConsume','useOnConsume','s')
bind('setbDangerousUncooked','dangerous','b')
for _,key in ipairs({'Age','LastAged','MinutesToCook','MinutesToBurn','FatigueChange'}) do
    bind('set'..key,key,'f')
end
for _,key in ipairs({'BoredomChange','UnhappyChange','StressChange'}) do
    bind('set'..key,key..'Unmodified','f')
end
bind('setOffAge','OffAge','i')
bind('setOffAgeMax','OffAgeMax','i')
bind('setCookingTime','cookTime','f')
local customSound=methods.setCustomEatSound
function methods:setCustomEatSound(sound)
    customSound(self,sound)
    self.food.overriddenSound=true
end
function methods:getCustomEatSound()
    local f=self.food
    if f.overriddenSound then return f.customEatSound end
    local s=self:getScriptItem()
    if s and s.getCustomEatSound then return s:getCustomEatSound() end
end
function methods:getInvHeat()
    local heat=self:getHeat()
    if heat>1 then return float(float(heat-1)/2) end
    return float(1-float(float(heat-float(0.2))/float(0.8)))
end
function methods:getScore() return float(-self:getHungerChange()*100) end
function methods:getBaseHungChange() return self:getHungChange() end
function methods:isUncooked() return not self:isCooked() and not self:isBurnt() end
RecipeCodeOnCooked=RecipeCodeOnCooked or {}
function RecipeCodeOnCooked.cannedFood(food)
    local f=food.food
    f.Age,f.OffAge,f.OffAgeMax=jarAge(f.Age,f.OffAgeMax)
    refresh(food)
end
function RecipeCodeOnCooked.nameCakePrep(cake)
    local raw=ScriptManager.instance:getItem('Base.CakeRaw')
    if not raw then return end
    cake:setCustomName(true)
    cake:setName(raw:getDisplayName())
end
function methods:canAge() return self:getOffAgeMax()~=1000000000 end
function methods:hasAnimalParts() return self:hasModData() and self:getModData().parts==true end
function methods:isAnimalSkeleton() return self:hasModData() and self:getModData().skeleton=='true' end
do
    local definitions=getScriptManager():getAllItems()
    for i=0,definitions:size()-1 do
        local script=definitions:get(i)
        script.isDung=script[16]~=nil and script[16].isDung==true
    end
end
function methods:setCooked(value)
    assign(self,'cooked','b',value)
    if value and self:getCookingTime()<self:getMinutesToCook() then self:setCookingTime(self:getMinutesToCook()) end
end
function methods:setBurnt(value)
    assign(self,'burnt','b',value)
    if value and self:getCookingTime()<self:getMinutesToBurn() then self:setCookingTime(self:getMinutesToBurn()) end
end
function methods:checkEggHatch(hutch)
    return api.hatchEgg(self,hutch)
end
function methods:setTimeToHatch(minutes)
    assert(type(minutes)=='number' and minutes%1==0 and minutes>=-2147483648 and minutes<=2147483647)
    local setting=getSandboxOptions():getOptionByName('AnimalEggHatch')
    local scales={0.1,0.5,0.7,1,2.5,10}
    local rate=setting and scales[setting:getValue()] or 1
    self.food.timeToHatch=trunc(float(float(minutes)*float(rate)))
end
function methods:isFresh() return self:isFertilized() or self.food.Age<self.food.OffAge end
function methods:isRotten() return not self:isFertilized() and self.food.Age>=self.food.OffAgeMax end
function methods:getCookingSound()
    local script=self:getScriptItem()
    if script then return script:getCookingSound() end
end
function methods:getDisplayName() return item.getName(self) end
function methods:getName(player)
    local name=self:getDisplayName()
    if not getText then return name end
    local labels={}
    local function label(value,key)
        labels[#labels+1]=value or getText('Tooltip_food_'..key)
    end
    local f=self.food
    local fertilized=self:isFertilized()
    if fertilized then label(nil,'Fresh') end
    if f.burnt then label(self:getBurntString(),'Burnt')
    elseif not fertilized then
        if f.OffAge<1000000000 and f.Age<f.OffAge then label(nil,'Fresh')
        elseif f.OffAgeMax<1000000000 and f.Age>=f.OffAgeMax then label(self:getOffString(),'Rotten')
        elseif f.OffAgeMax<1000000000 and f.Age>=f.OffAge then label(nil,'Stale') end
    end
    if not f.burnt and not self:hasTag(ItemTag.HIDE_COOKED) then
        if f.cooked then
            if self:hasTag(ItemTag.GRILLED) then label(nil,'Grilled')
            elseif self:hasTag(ItemTag.TOASTABLE) then label(nil,'Toasted')
            else label(self:getCookedString(),'Cooked') end
        elseif f.cookable and not self:hasTag(ItemTag.HIDE_UNCOOKED) then label(self:getUnCookedString(),'Uncooked') end
    end
    if self:isFrozen() then label(nil,'Frozen') end
    if #labels==0 then return name end
    return getText('IGUI_FoodNaming',table.concat(labels,', '),name)
end
local function mealTextures(self)
    local f=self.food
    local state=f.burnt and 'Burnt' or f.Age>=f.OffAgeMax and 'Rotten' or f.cooked and 'Cooked'
    if not state then return end
    local script=self:getScriptItem()
    local original=f.originalTexture or script and script:getNormalTexture()
    if not original then return end
    local key=original:getName()
    local exact=state=='Burnt' and 'Overdone' or state
    local found=api.knownScriptTexture(key..exact)
    if not found and (state~='Cooked' or f.explicitTexture) then
        if state~='Cooked' then
            local alternate=state=='Burnt' and 'Burnt' or 'Spoiled'
            found=api.knownScriptTexture(key..alternate)
            if found or not f.explicitTexture then exact=alternate end
        end
        if not found then
            found=api.knownScriptTexture(key..'_'..state)
            if found and f.explicitTexture then exact='_'..state end
        end
    end
    local field=state=='Rotten' and 'Texturerotten' or 'Texture'..state
    return self[field] or found or original,key..exact
end
function methods:getTex()
    local resolved=mealTextures(self)
    return resolved or item.getTex(self)
end
function methods:getWorldTexture()
    local _,world=mealTextures(self)
    if world then return world:gsub('Item_','media/inventory/world/WItem_')..'.png' end
    return self.food.originalWorld or item.getWorldTexture(self)
end
function methods:getStaticModel()
    local model
    if item.getStaticModel then model=item.getStaticModel(self)
    elseif self:getScriptItem() then model=self:getScriptItem():getStaticModel() end
    local manager=getScriptManager()
    if model and manager.getModelScript then
        for _,suffix in ipairs({'Burnt','Rotten','Cooked'}) do
            if self['is'..suffix](self) then
                local variant=manager:getModelScript(model..suffix)
                if variant then return variant:getName() end
            end
        end
    end
    return model
end
function methods:setFreezingTime(n)
    n=float(n)
    if n>=100 then self:setFrozen(true) n=100 elseif n<=0 then self:setFrozen(false) n=0 end
    self.food.progress=n
end
function methods:freeze() self:setFreezingTime(100) end
function methods:getFoodSicknessChange()
    local f=self.food
    local n=f.foodSicknessChange
    if n==nil then
        local s=self:getScriptItem()
        n=s and s:getFoodSicknessChange() or 0
    end
    if f.burnt then return trunc(float(n/3))
    elseif f.Age>=f.OffAge and f.Age<f.OffAgeMax then return trunc(float(n/float(1.3)))
    elseif f.Age>=f.OffAgeMax then return trunc(float(n/float(2.2)))
    elseif f.cooked then return trunc(float(n*float(1.3))) end
    return n
end
function methods:setSpices(spices)
    local f=self.food
    if f.spices then f.spices:clear() end
    if spices and not spices:isEmpty() then
        if not f.spices then f.spices=list() end
        f.spices:addAll(spices)
    end
end
function methods:hasSpices() return self.food.spices~=nil and not self.food.spices:isEmpty() end
function item:haveExtraItems() return self.extraItems~=nil and not self.extraItems:isEmpty() end
function item:getExtraItems() return self.extraItems end
function item:addExtraItem(value)
    if not self.extraItems then self.extraItems=list() end
    self.extraItems:add(tostring(value))
    if self.food then refreshMass(self) end
end
function methods:copyExtraItems(other)
    if other:haveExtraItems() then
        local all=other:getExtraItems()
        for i=0,all:size()-1 do self:addExtraItem(all:get(i)) end
    end
    if other:hasSpices() then self:setSpices(other:getSpices()) end
end
function methods:copyFrozenFrom(other)
    if self:canBeFrozen() then self:setFreezingTime(other:getFreezingTime()) self:setFrozen(other:isFrozen()) end
end
function methods:copyTemperatureFrom(other) self:setHeat(other:getHeat()) end
function methods:copyPoisonFrom(other)
    if other:isTainted() then self:setTainted(true) end
    if other:getPoisonDetectionLevel()>-1 then self:setPoisonDetectionLevel(other:getPoisonDetectionLevel()) end
    if other:getPoisonPower()>0 then self:setPoisonPower(other:getPoisonPower()) end
end
function methods:copyCookedBurntFrom(other)
    local cooked,burnt=other:isCooked(),other:isBurnt()
    local t,required=other:getCookingTime(),other:getMinutesToCook()
    if burnt then self:setBurnt(true) required=other:getMinutesToBurn()
    elseif cooked then self:setCooked(true) end
    if required~=0 and (t>0 or cooked or burnt) then
        local adjusted=float(self:getMinutesToCook()*float(t/required))
        local limit=burnt and self:getMinutesToBurn() or self:getMinutesToCook()
        if (adjusted>=limit)==(cooked or burnt) then self:setCookingTime(adjusted) end
    end
    if (cooked or burnt) and other:isCookedInMicrowave() then self:setCookedInMicrowave(true) end
end
function methods:copyAgeFrom(other)
    if not self:canAge() then return end
    local age=other:getAge()
    local off,max=other:getOffAge(),other:getOffAgeMax()
    local old,limit=off,self:getOffAge()
    if age>=max then old,limit=max,self:getOffAgeMax() end
    if old==0 or age<=0 and age<old then return end
    local adjusted=float(limit*float(age/old))
    if (age>=old)==(adjusted>=limit) then self:setAge(adjusted) end
end
function methods:inheritFoodAgeFrom(other)
    if other:isFood() and self:canAge() and other:canAge() and other:getOffAgeMax()~=0 then
        self:setAge(self:getOffAgeMax()*float(other:getAge()/other:getOffAgeMax()))
    end
end
function methods:inheritOlderFoodAge(other)
    if other:isFood() and self:canAge() and other:canAge() and other:getOffAgeMax()~=0 then
        local age=float(other:getAge()/other:getOffAgeMax())
        if age>float(self:getOffAgeMax()*age) then self:inheritFoodAgeFrom(other) end
    end
end
local scaled={'BoredomChangeUnmodified','UnhappyChangeUnmodified','HungChange','ThirstChangeUnmodified',
              'EnduranceChangeUnmodified','StressChangeUnmodified','FatigueChange','Calories',
              'Carbohydrates','Proteins','Lipids'}
function methods:multiplyFoodValues(percentage)
    local f=self.food
    local ratio=float(percentage)
    local nextValues={}
    for _,key in ipairs(scaled) do nextValues[key]=float(f[key]*ratio) end
    nextValues.fluReduction=trunc(float(self:getFluReduction()*ratio))
    nextValues.painReduction=float(self:getPainReduction()*ratio)
    nextValues.foodSicknessChange=trunc(float(self:getFoodSicknessChange()*ratio))
    nextValues.poisonPower=trunc(float(self:getPoisonPower()*ratio))
    for key,value in pairs(nextValues) do f[key]=value end
    refresh(self)
end
function methods:consumeHunger(portion)
    local hunger=self:getHungChange()
    if hunger==0 then return end
    self:multiplyFoodValues(1-math.abs(float(float(portion)/hunger)))
end
function methods:setCurrentUses(n)
    n=math.max(0,trunc(n))
    if self:getBaseHunger()==0 then self[7]=n self.food.CurrentUsesFloat=n
    else self:consumeHunger(float((self:getCurrentUses()-n)/100)) end
end
local nutrition={'BaseHunger','HungChange','Carbohydrates','Lipids','Proteins','Calories',
                 'UnhappyChange','ThirstChange','BoredomChange'}
function methods:copyNutritionFromRatio(other,ratio)
    ratio=float(ratio)
    for _,key in ipairs(nutrition) do self['set'..key](self,other['get'..key](other)*ratio) end
end
function methods:copyNutritionFromSplit(other,n)
    assert(n>0 and n%1==0,'invalid food division')
    self:copyNutritionFromRatio(other,float(1/n))
end
function methods:copyNutritionFrom(other) self:copyNutritionFromSplit(other,1) end
function methods:copyFoodFromSplit(other,n)
    self:copyNutritionFromSplit(other,n)
    self:copyFrozenFrom(other)
    self:copyCookedBurntFrom(other)
    self:copyTemperatureFrom(other)
    self:copyPoisonFrom(other)
    self:copyAgeFrom(other)
    self:copyExtraItems(other)
end
function methods:copyFoodFrom(other) self:copyFoodFromSplit(other,1) end
function methods:isWholeFoodItem()
    local s=self:getScriptItem()
    if not s or float(self:getHungChange()*100)~=s:getHungerChange()
        or self:getUnhappyChange()~=s:getUnhappyChange()
        or self:getBoredomChange()~=s:getBoredomChange()
        or float(self:getThirstChange()*100)~=s:getThirstChange() then return false end
    local base=instanceItem(s)
    if not base or not base.food then return false end
    for _,key in ipairs({'Calories','Proteins','Lipids','Carbohydrates',
                          'PainReduction','FluReduction','FoodSicknessChange','FatigueChange'}) do
        local getter='get'..key
        if self[getter](self)~=base[getter](base) then return false end
    end
    return true
end
function methods:isNormalAndFullFood()
    if self:isTainted() or self:isRotten() or self:isFertilized() or self:getSpices()~=nil
        or self:getCompostTime()~=0 then return false end
    local s=self:getScriptItem()
    if not s then return false end
    local original=s.getPoisonPower and s:getPoisonPower() or 0
    return self:getPoisonPower()==original and self:isWholeFoodItem() and self:isUncooked()
end
"#;
