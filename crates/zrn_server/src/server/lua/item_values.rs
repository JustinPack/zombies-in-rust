//! Common instance properties for decoded item views. Native records and
//! authenticated prototypes stay immutable when script callbacks edit a view.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let single = lua.create_function(|_, n: f64| Ok(n as f32))?;
    let clean = lua.create_function(|_, weight: f32| {
        let hundredths = ((f64::from(weight) + 0.005) * 100.0) as i32;
        Ok(super::world_objects::channel_string(hundredths as f32 / 100.0))
    })?;
    let initials = lua.create_function(|_, (first, last): (String, String)| {
        Ok(first.chars().take(1).chain(last.chars().take(1)).collect::<String>())
    })?;
    lua.load(VALUES).set_mode(ChunkMode::Text).call::<()>((api, single, clean, initials))
}

const VALUES: &str = r#"
local api,float,clean,initialsOf=...
local defs,methods=api.scriptMethods,api.itemMethods
local unset={}
local overrides=setmetatable({},{__mode='k'})
local function put(self,name,value)
    local row=overrides[self]
    if not row then row={}; overrides[self]=row end
    if value==nil then value=unset end
    row[name]=value
end
local function bind(key,kind,default,source,getter)
    local method=getter or 'get'..key
    local previous=methods[method]
    methods[method]=function(self)
        local values=overrides[self]
        if values and values[key]~=nil then
            if values[key]==unset then return nil end
            return values[key]
        end
        if previous then
            local value=previous(self)
            if value~=nil then return value end
        end
        local script=self:getScriptItem()
        if not script then return nil end
        if source then return script[source](script) end
        return default
    end
    methods['set'..key]=function(self,value)
        if kind=='text' then assert(value==nil or type(value)=='string')
        elseif kind=='int' then
            assert(type(value)=='number' and value%1==0 and value>=-2147483648 and value<=2147483647)
        elseif kind=='float' then
            assert(type(value)=='number' and math.abs(value)<=3.4028234663852886e38)
            value=float(value)
        else assert(type(value)=='boolean') end
        put(self,key,value)
    end
end
for _,key in ipairs({'ContainerX','ContainerY'}) do bind(key,'int',0) end
function methods:SetContainerPosition(x,y)
    self:setContainerX(x)
    self:setContainerY(y)
end
function methods:getOwnerPlayer(container)
    local parent=container and container:getParent()
    if parent and parent.getOnlineID and api.onlineRoster[parent:getOnlineID()]==parent then return parent end
end
bind('AttachedSlot','int',-1)
bind('JobDelta','float',0)
bind('WorldAlpha','float',1)
bind('BeingFilled','bool',false,nil,'isBeingFilled')
bind('IsCraftingConsumed','bool',false)
for _,key in ipairs({'AttachedSlotType','AttachedToModel','CustomMenuOption','Worker','JobType'}) do
    bind(key,'text')
end
for _,key in ipairs({'BoredomChange','UnhappyChange'}) do bind(key,'float',nil,'get'..key) end
for _,key in ipairs({'BreakSound','CountDownSound','ExplosionSound','Tooltip'}) do
    bind(key,'text',nil,'get'..key)
end
bind('FoodSicknessChange','int',nil,'getFoodSicknessChange')
bind('ItemWhenDry','text',nil,'initialItemWhenDry')
bind('Wet','bool',nil,'initialWet','isWet')
bind('WetCooldown','float',nil,'initialWetCooldown')
bind('StashMap','text')
bind('StashChance','int',80)
bind('EvolvedRecipeName','text',nil,'initialEvolvedRecipeName')
bind('AttachmentReplacement','text',nil,'initialAttachmentReplacement')
bind('DoingExtendedPlacement','bool',false,nil,'isDoingExtendedPlacement')
bind('Initialised','bool',false,nil,'isInitialised')
local function translated(label)
    return getText and getText(label) or label
end
for key,label in pairs({OffString='Rotten',CookedString='Cooked',UnCookedString='Uncooked',BurntString='Burnt'}) do
    bind(key,'text',translated('Tooltip_food_'..label))
end
local function prop(name)
    return function(self)
        local s=self:getScriptItem()
        if s then return s[name](s) end
    end
end
methods.getMakeUpType=prop('initialMakeUpType')
methods.getConsolidateOption=prop('initialConsolidateOption')
methods.getMilkReplaceItem=prop('initialMilkReplaceItem')
methods.getMaxMilk=prop('initialMaxMilk')
methods.getAnimalFeedType=prop('animalFeedType')
methods.getReplaceOnExtinguish=prop('getReplaceOnExtinguish')
local function itemList(name,field,delim,resolve)
    methods['get'..name]=function(self)
        local row=overrides[self]
        if row and row[name]~=nil then
            if row[name]==unset then return nil end
            return row[name]
        end
        local s=self:getScriptItem()
        if resolve and s and s.required then
            local copy=ArrayList.new(s.required)
            put(self,name,copy)
            return copy
        end
        local raw=s and s[field](s)
        if not raw then return nil end
        local list=ArrayList.new()
        local stop=#raw
        while stop>0 and raw:sub(stop,stop)==delim do stop=stop-1 end
        if raw=='' or stop>0 then
            local first=1
            repeat
                local last=raw:find(delim,first,true) or stop+1
                local id=raw:sub(first,last-1)
                if resolve then id=getScriptManager():resolveItemType(s:getModule(),id) end
                list:add(id)
                first=last+1
            until first>stop
        end
        put(self,name,list)
        return list
    end
    methods['set'..name]=function(self,value) put(self,name,value) end
end
itemList('RequireInHandOrInventory','initialRequireInHandOrInventory','/',true)
itemList('AttachmentsProvided','initialAttachmentsProvided',';',false)
local function rotation(axis,initial)
    local field='world'..axis..'Rotation'
    methods['getWorld'..axis..'Rotation']=function(self) return self[field] or initial end
    methods['setWorld'..axis..'Rotation']=function(self,v) self[field]=float(v) end
end
rotation('X',0)
rotation('Y',0)
rotation('Z',-1)
function methods:randomizeWorldZRotation() self:setWorldZRotation(ZombRand(360)) end
function methods:getColorInfo()
    local col=self:getColor()
    return ColorInfo.new(col.r,col.g,col.b,col.a)
end
function methods:getCleanString(weight) return clean(weight) end
function methods:getModName()
    if self:getModID()=='pz-vanilla' then return 'Project Zomboid' end
end
function methods:isFakeEquipped(...)
    if not self:isInPlayerInventory() or self:getContainer()~=self:getOutermostContainer() then return false end
    if select('#',...)>0 then
        local player=...
        local inv=player and player:getInventory()
        if not inv or not inv:contains(self) then return false end
    end
    return self:isKeyRing()
end
function methods:isWorn()
    if not self:IsClothing() then return false end
    local container=self:getContainer()
    local parent=container and container:getParent()
    local worn=parent and parent.getWornItems and parent:getWornItems()
    return worn~=nil and worn:contains(self)
end
function methods:isAnimalCorpse() return api.textEqual(self:getType(),'CorpseAnimal') end
function methods:isForceDropHeavyItem()
    local kind=self:getType()
    return self:isHumanCorpse() or api.textEqual(kind,'Generator') or self:hasTag(ItemTag.HEAVY_ITEM)
        or api.textEqual(kind,'Animal') or self:isAnimalCorpse()
end
function methods:getExtraItemsWeight()
    if not self:haveExtraItems() then return 0 end
    local total,all=0,self:getExtraItems()
    for i=0,all:size()-1 do
        local v=InventoryItemFactory.CreateItem(all:get(i))
        if v and v:getActualWeight()>0 then total=float(total+v:getActualWeight()) end
    end
    return float(total*float(0.6))
end
function methods:getClothingItem()
    local alt=self.getAlternateModelName and self:getAlternateModelName()
    if api.textEqual(alt,'RightHand') or api.textEqual(alt,'LeftHand') then
        local get=api.textEqual(alt,'RightHand') and self.getItemReplacementPrimaryHand or self.getItemReplacementSecondHand
        local replacement=get and get(self)
        if type(replacement)=='table' then return replacement.clothingItem end
        return nil
    end
    if api.textEqual(alt,'WithoutDrainable') then
        local script=getScriptManager():getItem(self:getWithoutDrainable())
        if script and script:getClothingItemAsset() then return script:getClothingItemAsset() end
    end
    local script=self:getScriptItem()
    if script then return script:getClothingItemAsset() end
end
function methods:copyClothing(other)
    if self:getClothingItem() and other:getClothingItem() and type(copyClothingItem)=='function' then
        copyClothingItem(other,self)
    end
end
function methods:copyConditionStatesFrom(other)
    if not other then return end
    if self:getClothingItem() and other:getClothingItem() then self:copyClothing(other); return end
    self:copyConditionModData(other)
    self:setConditionFrom(other)
    self:setHaveBeenRepaired(other:getHaveBeenRepaired())
    self:setFavorite(other:isFavorite())
    if self.copyBloodLevelFrom and other.getBloodLevel then self:copyBloodLevelFrom(other) end
    if self:IsDrainable() and other:IsDrainable() then self:setUsedDelta(other:getCurrentUsesFloat()) end
end
function methods:getExtinguishedItem()
    local name=self:getReplaceOnExtinguish()
    if not name then return nil end
    local item=InventoryItemFactory.CreateItem(name)
    if item then item:copyConditionStatesFrom(self) end
    return item
end
local function named(self,desc,initials)
    if not desc then return end
    local first,last=desc:getForename(),desc:getSurname()
    local title=translated(self:getScriptItem():getDisplayName())
    self:setName(title..': '..(initials and initialsOf(first,last) or first..' '..last))
end
function methods:monogramAfterDescriptor(desc) named(self,desc,true) end
function methods:nameAfterDescriptor(desc) named(self,desc,false) end
function methods:initialiseItem()
    if not api.editablePreview(self) then return end
    self:setInitialised(true)
    local path=self:getLuaCreate()
    if not path then return end
    local symbol=path:match('^ItemCodeOnCreate%.([%a_][%w_]*)$')
    local fn=symbol and ItemCodeOnCreate and rawget(ItemCodeOnCreate,symbol)
    if type(fn)=='function' then fn(self) end
end
bind('MetalValue','float',nil,'initialMetalValue')
bind('ReduceInfectionPower','float',nil,'initialReduceInfectionPower')
bind('InverseCoughProbability','int',nil,'initialInverseCoughProbability')
bind('InverseCoughProbabilitySmoker','int',nil,'initialInverseCoughProbabilitySmoker')
bind('UseDelta','float',0.03125)
bind('ItemHeat','float',1)
bind('CanBeActivated','bool',false,nil,'canBeActivated')
bind('LightStrength','float',0)
bind('LightDistance','int',0)
bind('TorchCone','bool',false,nil,'isTorchCone')
bind('AlcoholPower','float',0)
bind('Infected','bool',false,nil,'isInfected')
bind('Description','text')
bind('MeltingTime','float',0)
bind('WorldScale','float',1)
bind('LastAged','float',-1)
local setMelt=methods.setMeltingTime
function methods:setMeltingTime(value) setMelt(self,math.max(0,math.min(100,value))) end
function methods:canEmitLight()
    return (self:getLightStrength() or 0)>0 and (not self:IsDrainable() or self:getCurrentUses()>0)
end
function methods:isEmittingLight()
    return self:canEmitLight() and (not self:canBeActivated() or self:isActivated())
end
local function integer(n)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid item integer')
    return n
end
function methods:setKeyId(code)
    if self[3] then
        code=integer(code)
        if self.keyCopies~=nil and code==-1 then code=ZombRand(10000000) end
        self.keyCode=code
    end
end
function methods:setHaveBeenRepaired(n)
    if self[3] then self.repairs=integer(n) end
end
methods.setTimesRepaired=methods.setHaveBeenRepaired
function methods:copyTimesRepairedFrom(other) self:setTimesRepaired(other:getTimesRepaired()) end
function methods:copyTimesRepairedTo(other) other:setTimesRepaired(self:getTimesRepaired()) end
function methods:setConditionMax(maximum)
    if self[6] then self[6]=integer(maximum) end
end
local oldBroken=methods.isBroken
function methods:isBroken()
    if self.broken~=nil then return self.broken end
    return oldBroken(self)
end
-- Food, garments, and carried containers override these base values
-- through their own method tables. Ordinary items have no score,
-- absorbed water, blood coverage, or limiter group.
function methods:getScore(desc) return 0 end
function methods:getWetness() return 0 end
function methods:getBloodLevel() return 0 end
function methods:getSoundLimiterGroupID() return nil end
function methods:CanStackNoTemp(other) return false end
function methods:UseForCrafting(uses) return false end
function methods:isInLocalPlayerInventory()
    if not isClient() then return false end
    local outer=self:getOutermostContainer()
    local owner=outer and outer:getParent()
    return owner~=nil and instanceof(owner,'IsoPlayer') and owner:isLocalPlayer()
end
local function conditionSound(item,name)
    if not api.editablePreview(item) or not name or not name:find('%S') then return false end
    local player=item:getPlayer()
    if not api.isPreviewPlayer(player) then return false end
    player:playSound(name)
    return true
end
function methods:doDamagedSound()
    conditionSound(self,self:getDamagedSound())
end
function methods:doBreakSound()
    if not conditionSound(self,self:getBreakSound()) then self:doDamagedSound() end
end
function methods:onBreak()
    if not api.editablePreview(self) then return end
    local path=self:getOnBreak()
    local callback=type(path)=='string' and api.scriptFunction(path)
    if not callback then return end
    local inv=self:getContainer()
    local owner=inv and inv:getParent()
    if not api.isPreviewActor(owner) or owner:getInventory()~=inv then owner=nil end
    callback(self,owner)
end
function methods:setBroken(broken)
    if not self[5] then return end
    self.broken=broken==true
    if self.broken and not isClient() then self:onBreak() end
end
function methods:setConditionWhileLoading(n)
    if not self[6] then return end
    self[5]=math.min(self[6],math.max(0,integer(n)))
    self.broken=self[5]<=0
end
function methods:setCondition(n,sound)
    if not self[6] then return end
    local nextValue=math.min(self[6],math.max(0,integer(n)))
    if sound~=false and self[5] and self[5]>0 and nextValue<self[5] then
        if nextValue<=0 then self:doBreakSound() else self:doDamagedSound() end
    end
    self[5]=nextValue
    self:setBroken(self[5]<=0)
end
-- Retained ordinary tools use the recipe skill plus the actor's
-- Maintenance level. No projected server item receives a VM mutation.
function methods:getMaintenanceMod(equipped,actor)
    if type(equipped)=='table' then actor,equipped=equipped,false end
    if equipped==nil then equipped=true end
    if equipped and not self:isEquipped() then return 0 end
    if not actor then
        if equipped then actor=self:getUser() else actor=self:getOwner() end
    end
    if not actor or not actor.getPerkLevel then return 0 end
    return actor:getPerkLevel(Perks.Maintenance)
end
function methods:getConditionLowerChance()
    local script=self:getScriptItem()
    return script and script:getConditionLowerChance() or 10
end
-- A script can award maintenance after ordinary tool work. Use only
-- the private player XP owner and preserve its perk progression rules.
function methods:awardMaintenanceXP(multiplier,actor)
    if self.family~='normal' or not api.editablePreview(self)
        or not api.isPreviewActor(actor) or not instanceof(actor,'IsoPlayer')
        or self:hasTag(ItemTag.NO_MAINTENANCE_XP)
        or actor.isShoving and actor:isShoving() or actor.isDoStomp and actor:isDoStomp() then return end
    local amount=float(2*integer(multiplier))
    local chance=self:getConditionLowerChance()
    if chance>10 then amount=float(amount*float(10/float(chance))) end
    api.previewAwardXP(actor,Perks.Maintenance,amount,false)
end
function methods:reduceCondition()
    if self.family~='normal' or not api.editablePreview(self) then return end
    self:setCondition(self:getCondition()-1)
    self:syncItemFields()
end
function methods:damageCheck(skill,multiplier,maintenance,equipped,actor)
    if self.family~='normal' or not api.editablePreview(self) then return false end
    local rank=integer(skill or 0)
    if maintenance~=false then rank=rank+self:getMaintenanceMod(equipped,actor) end
    local scale=math.max(0,float(multiplier or 1))
    local bound=float(float(self:getConditionLowerChance()*scale)+rank)
    if bound>1 and ZombRand(math.min(2147483647,math.floor(bound)))~=0 then return false end
    self:reduceCondition()
    return true
end

function methods:setConditionNoSound(n) self:setCondition(n,false) end
function methods:incrementCondition(n)
    if self[5] then
        self[5]=(self[5]+integer(n)+2147483648)%4294967296-2147483648
    end
end
function methods:setConditionFrom(other)
    if not other or not self[6] or not other:getConditionMax() then return end
    if self[6]==other:getConditionMax() then self:setConditionNoSound(other:getCondition())
    elseif other:getConditionMax()>0 then
        local ratio=float(other:getCondition()/other:getConditionMax())
        self:setConditionNoSound(math.modf(float(self[6]*ratio)))
        self:copyTimesRepairedFrom(other)
    end
end
function methods:setConditionTo(other) if other then other:setConditionFrom(self) end end
function methods:copyConditionModData(other)
    if not other:hasModData() then return end
    local dest=self:getModData()
    if not dest then return end
    for k,v in pairs(other:getModData()) do
        if type(k)=='string' and k:sub(1,10)=='condition:' then dest[k]=v end
    end
end
function methods:setConditionFromModData(other)
    if not self[3] or not self[6] then return end
    if other:hasModData() then
        local ratio=other:getModData()['condition:'..self:getType()]
        if type(ratio)=='number' then self:setConditionNoSound(math.floor(ratio*self[6]+0.5)) end
    elseif not self:hasTag(ItemTag.DONT_INHERIT_CONDITION) then self:setConditionFrom(other) end
end
function methods:setCurrentUses(n)
    if self[7] then self[7]=integer(n) end
end
methods.setUses=methods.setCurrentUses
function methods:setUsesFrom(other) self:setUses(other:getUses()) end
function methods:setCurrentUsesFrom(other)
    local max=other:getMaxUses()
    if not max or max==0 or not self:getMaxUses() then return end
    local ratio=float(other:getCurrentUses()/max)
    self:setCurrentUses(math.modf(float(ratio*self:getMaxUses())))
end
function methods:setCurrentUsesFloat(value)
    local delta=self:getUseDelta()
    if not delta or delta<=0 then return end
    local fraction=math.max(0,math.min(1,float(value)))
    self:setCurrentUses(math.floor(float(fraction/delta)+0.5))
end
-- The instance color object and its three component properties are
-- independent after construction. The loader may restore both.
local function channel(name,letter)
    local key='Color'..name
    local raw='initial'..key
    local getter='get'..key
    defs[getter]=function(self) return float(self[raw](self)/255) end
    defs['get'..letter]=defs[getter]
    bind(key,'float',1,getter)
end
channel('Red','R')
channel('Green','G')
channel('Blue','B')
function methods:getColor()
    if self.col==nil then
        local rgba=self.savedRGBA
        if rgba then
            self.col=Color.new(float(rgba[1]/255),float(rgba[2]/255),float(rgba[3]/255),float(rgba[4]/255))
        else
            local script=self:getScriptItem()
            if script then self.col=Color.new(script:getR(),script:getG(),script:getB())
            else self.col=Color.new(1,1,1) end
        end
    end
    return self.col
end
function methods:setColor(v) self.col=v end
function methods:getR() return self:getColor().r end
function methods:getG() return self:getColor().g end
function methods:getB() return self:getColor().b end
function methods:getA() return self:getColor().a end
function methods:isCustomColor()
    if self.colorOverride~=nil then return self.colorOverride end
    return self.savedRGBA~=nil
end
function methods:setCustomColor(v) self.colorOverride=v==true end
function methods:getModID()
    if self:getScriptItem() then return 'pz-vanilla' end
end
function methods:isVanilla()
    local id=self:getModID()
    return id==nil or id=='pz-vanilla'
end
function methods:IsClothing() return self:isItemType(ItemType.CLOTHING) end
function methods:IsLiterature() return self.book~=nil or self:isItemType(ItemType.LITERATURE) end
function methods:IsMap() return self.mapID~=nil or self:isItemType(ItemType.MAP) end
function methods:isSpice()
    local script=self:getScriptItem()
    return script~=nil and script:isSpice()
end
function methods:IsRotten()
    return (self:getAge() or 0)>(self:getOffAge() or 1000000000)
end
function methods:HowRotten()
    local age,first,last=self:getAge() or 0,self:getOffAge() or 1000000000,self:getOffAgeMax() or 1000000000
    if first==last then return age>first and 1 or 0 end
    return float(float(age-first)/float(last-first))
end
function methods:isPureWater(includeTainted)
    local f=self:getFluidContainerFromSelfOrWorldItem()
    if not f or f:isEmpty() then return false end
    return f:isPureFluid(Fluid.Water) or includeTainted==true and f:isPureFluid(Fluid.TaintedWater)
end
function methods:unsealIfNotFull()
    local f=self:getFluidContainer()
    if f then f:unsealIfNotFull() end
end
function methods:emptyLiquid()
    local f=self:getFluidContainer()
    if f then f:Empty() end
    return self
end
bind('ReplaceOnUse','text',nil,'getReplaceOnUse')
bind('IsCookable','bool',nil,'isIsCookable','isIsCookable')
local baseTooltip=methods.getTooltip
function methods:getTooltip()
    local tip=self.modData and self.modData.Tooltip
    if type(tip)=='string' then return tip end
    return baseTooltip(self)
end
local basePower=methods.getReduceInfectionPower
function methods:getReduceInfectionPower()
    local value=basePower(self)
    if not value then return nil end
    local f=self.food
    if not f then return value end
    if f.burnt then return math.modf(float(value/3)) + 0 end
    if f.stage==1 then return math.modf(float(value/float(1.3))) + 0 end
    if f.stage==2 then return math.modf(float(value/float(2.2))) + 0 end
    return f.cooked and float(value*float(1.3)) or value
end
local setHeat=methods.setItemHeat
function methods:setItemHeat(value) setHeat(self,math.max(0,math.min(3,value))) end
function methods:getInvHeat()
    local heat=self:getItemHeat()
    if heat then return float(1-heat) end
end
function methods:getReplaceOnUseFullType() return moduleDotType(self:getModule(),self:getReplaceOnUse()) end
local function proxy(name)
    return function(self,...)
        local script=self:getScriptItem()
        if script then return script[name](script,...) end
    end
end
function defs:getFileName() if self[16] then return self[16].scriptFile end end
function defs:getPaletteChoices()
    if self.paletteChoices then return self.paletteChoices end
    local stack=ArrayList.new()
    function stack:push(value) self:add(value); return value end
    function stack:empty() return self:isEmpty() end
    function stack:peek() return self:get(self:size()-1) end
    function stack:pop() return self:remove(self:size()-1) end
    function stack:search(value)
        for index=self:size()-1,0,-1 do
            if self:get(index)==value then return self:size()-index end
        end
        return -1
    end
    local choices=self[16] and self[16].paletteChoices
    if choices then for _,value in ipairs(choices) do stack:push(value) end end
    self.paletteChoices=stack
    return stack
end
function defs:setPaletteChoices(stack)
    assert(type(stack)=='table' and stack.size and stack.get)
    self.paletteChoices=stack
end
function getItemStaticModel(name)
    local item=getItem(name)
    if item then return item:getStaticModel() end
end
function getItemEvolvedRecipeName(name)
    local item=getItem(name)
    if item then return item:initialEvolvedRecipeName() end
end
function getItemDisplayName(name)
    local item=getItem(name)
    if item then return item:getDisplayName() end
    return name
end
function getItemName(name)
    local item=getItem(name)
    if not item then return name end
    local label=item:getDisplayName()
    local vehicle=item:initialVehicleType()
    if vehicle>0 and getTextOrNull then
        return getTextOrNull('IGUI_ItemNameMechanicalType',label,getText('IGUI_VehicleType_'..vehicle)) or label
    end
    return label
end
local function getItemTextureColor(item,override)
    local choices=item:getPaletteChoices()
    if choices:isEmpty() and override==nil then return '' end
    local value=override or choices:get(ZombRand(choices:size()))
    local prefix=item:getPalettesStart()
    if prefix and prefix~='' then value=value:gsub((prefix:gsub('(%W)','%%%1')),'') end
    return '_'..value
end
function getItemTex(name)
    local item=getItem(name)
    if not item then return end
    local kind=item:getItemType()
    if kind==nil then return end
    if kind==ItemType.CLOTHING or kind==ItemType.ALARM_CLOCK_CLOTHING then
        return api.scriptTexture('Item_'..item:getIcon():gsub('%.png','')..getItemTextureColor(item))
    end
    if kind==ItemType.CONTAINER or kind==ItemType.KEY or kind==ItemType.RADIO or kind==ItemType.WEAPON_PART then
        return api.scriptTexture('Item_'..item:getIcon())
    end
    if kind==ItemType.ALARM_CLOCK or kind==ItemType.ANIMAL or kind==ItemType.DRAINABLE
        or kind==ItemType.FOOD or kind==ItemType.LITERATURE or kind==ItemType.MAP
        or kind==ItemType.MOVEABLE or kind==ItemType.NORMAL or kind==ItemType.WEAPON then
        return item:getNormalTexture()
    end
end
function getItemTextureName(name)
    local texture=getItemTex(name)
    if texture then return texture:getName() end
end
function getDirectionTo(actor,target)
    return IsoDirections.fromAngle(target:getX()-actor:getX(),target:getY()-actor:getY())
end
function getAllRecipes()
    local result=ArrayList.new()
    result:addAll(getScriptManager():getAllRecipes())
    return result
end
function defs:getSoundParameter(key)
    local parameters=self[16] and self[16].soundParameters
    if parameters then return parameters[key] end
end
function defs:getEvolvedRecipe()
    if not self.evolved then
        self.evolved=ArrayList.new()
        local entries=self[16] and self[16].evolvedRecipes
        if entries then for _,value in ipairs(entries) do self.evolved:add(value) end end
    end
    return self.evolved
end
function defs:getMaxLevelTrained()
    local level=self:getLevelSkillTrained()
    if level==-1 then return -1 end
    return level+self:getNumLevelsTrained()
end
function defs:isKeepOnDeplete() return not self:isDisappearOnUse() end
function defs:setKeepOnDeplete(value) self:setDisappearOnUse(not value) end
function defs:isWorldRender() return self:initialWorldRender() end
function defs:getStaticModel() return self:initialStaticModel() end
function defs:getWorldStaticModel() return self:initialWorldStaticModel() end
function defs:getStaticModelException()
    if self:hasTag(ItemTag.USE_WORLD_STATIC_MODEL) then return self:getWorldStaticModel() end
    return self:getStaticModel()
end
function defs:getAcceptItemFunction()
    local name=self:initialAcceptItemFunction()
    if name and name:find('%S') then return name end
end
function defs:isOtherHandUse()
    if self.useOther~=nil then return self.useOther end
    return self:initialOtherHandUse()
end
function defs:setOtherHandUse(use) self.useOther=use==true end
function defs:getOtherHandRequire()
    if self.requiredTag~=nil then return self.requiredTag or nil end
    local key=self:initialOtherHandRequire()
    if key then return ItemTag.get(ResourceLocation.of(key)) end
end
function defs:setOtherHandRequire(tag) self.requiredTag=tag or false end
function defs:isCanBarricade()
    if self.barricade~=nil then return self.barricade end
    return self:initialCanBarricade()
end
function defs:setCanBarricade(value) self.barricade=value==true end
function defs:toString()
    local module=self:getModule()
    return 'Item{Module: '..(module and module:getName() or 'null')..', Name:'..
        (self:getName() or 'null')..', ItemType:'..tostring(self:getItemType() or 'null')..'}'
end
methods.getSoundParameter=proxy('getSoundParameter')
methods.getFileName=proxy('getFileName')
methods.getAimReleaseSound=proxy('getAimReleaseSound')
function methods:getBringToBearSound() return api.catalogSlots.getBringToBearSound(self:getScriptItem()) end
function methods:getBulletHitArmourSound() return api.catalogSlots.getBulletHitArmourSound(self:getScriptItem()) end
function methods:getWeaponHitArmourSound() return api.catalogSlots.getWeaponHitArmourSound(self:getScriptItem()) end
local swingField=defs.getSwingAnim
function methods:getSwingAnim() return api.catalogSlots.getSwingAnim(self:getScriptItem(),swingField) end
function methods:isBloody()
    return self.getBloodLevel~=nil and self:getBloodLevel()>0.25
end
function defs:getSoundByID(key)
    if type(key)=='table' then key=key:id() end
    if self[16] and self[16].sounds then return self[16].sounds[key] end
end
function defs:getDiscomfortModifier()
    local option=getSandboxOptions():getOptionByName('DiscomfortFactor')
    if option then return float(self:initialDiscomfortModifier()*math.max(0,option:getValue())) end
end
for _,name in ipairs({
    'getEquipSound','getUnequipSound','getDropSound','getPlaceOneSound','getPlaceMultipleSound',
    'getFillFromDispenserSound','getFillFromLakeSound','getFillFromTapSound','getFillFromToiletSound',
    'getSoundByID','getDiscomfortModifier','getDamagedSound','getLootType','isAlwaysWelcomeGift',
    'getItemType','isBodyLocation'
}) do methods[name]=proxy(name) end
function methods:getEatTime()
    local script=self:getScriptItem()
    return script and script:getEatTime() or 0
end
function methods:getPourLiquidOnGroundSound()
    local kind=(self:getPourType() or ''):lower()
    if kind=='pot' or (kind=='bucket' and self:hasTag(ItemTag.HAS_METAL)) then
        return 'PourLiquidOnGroundMetal'
    end
    return 'PourLiquidOnGround'
end
function methods:isInPlayerInventory()
    local inv=self:getContainer()
    return inv~=nil and inv.root~=nil and inv:getCharacter()~=nil
end
function methods:hasMetal() return (self:getMetalValue() or 0)>0 or self:hasTag(ItemTag.HAS_METAL) end
function methods:isMemento() return self:hasTag(ItemTag.IS_MEMENTO) or self:getDisplayCategory()=='Memento' end
function methods:isKeyRing()
    return self:isItemType(ItemType.KEY_RING) or self:hasTag(ItemTag.KEY_RING) and self:IsInventoryContainer()
end
function methods:getHotbarEquippedWeight()
    local mass=self:getActualWeight()
    if mass then
        return float(float(mass+self:getContentsWeight())*float(self:hasTag(ItemTag.LIGHT_WHEN_ATTACHED) and 0.3 or 0.7))
    end
end
function methods:isDamaged()
    local current,max=self:getCondition(),self:getConditionMax()
    if current and max then return current<max end
end
function methods:getCurrentCondition()
    local current,max=self:getCondition(),self:getConditionMax()
    if current and max then return float(float(current/max)*100) end
end
function methods:hasQuality()
    local values=self:attrib()
    return values~=nil and values:contains(Attribute.Quality)
end
function methods:getQuality()
    return self:hasQuality() and self:attrib():getAttribute(Attribute.Quality):getIntValue() or 0
end
function methods:setQuality(q)
    if self:hasQuality() then self:attrib():set(Attribute.Quality,math.max(-50,math.min(50,q))) end
end
function methods:getTaken()
    if not self.taken then self.taken=ArrayList.new() end
    return self.taken
end
function methods:setTaken(list) self.taken=list end
function methods:getPreviousOwner() return self.previousOwner end
function methods:setPreviousOwner(value) self.previousOwner=value end
function methods:getRightClickContainer() return self.rightClickContainer end
function methods:setRightClickContainer(value) self.rightClickContainer=value end
local heavy={CorpseMale=true,CorpseFemale=true,Animal=true,CorpseAnimal=true,Generator=true}
InventoryItem=InventoryItem or {}
function InventoryItem.isHeavyItem(item)
    return item~=nil and (item:IsInventoryContainer() or item:hasTag(ItemTag.HEAVY_ITEM) or heavy[item:getType()]==true)
end
"#;
