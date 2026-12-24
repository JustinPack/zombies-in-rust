//! Queries over the delivered inventory image. A positive capacity or
//! acceptance query is advisory. Native transfers still prove every precondition.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let single = lua.create_function(|_, n: f64| Ok(n as f32))?;
    let text = lua.create_function(|_, name: Option<String>| {
        Ok(name.filter(|s| crate::server::strings::nonblank(Some(s.as_str())).is_some()))
    })?;
    // Only private collection methods pass capacities, derived from their
    // own live lengths. The VM allocator accounts for both backing tables.
    let backing = lua.create_function(|lua, (array, keys): (usize, usize)| {
        lua.create_table_with_capacity(array, keys)
    })?;
    api.raw_set("collectionBacking", backing.clone())?;
    lua.load(MAPS).set_mode(ChunkMode::Text).call::<()>(backing)?;
    lua.load(CONTAINERS).set_mode(ChunkMode::Text).call::<()>((api, single, text))
}

const MAPS: &str = r#"
local backing=...
-- Insertion order is needed for getAllItems. Keys and values may be nil.
local null={}
local function encode(v) if v==nil then return null end; return v end
local function decode(v) if v~=null then return v end end
local function map(source)
    local keys,values,version={}, {},0
    local self={}
    function self:size() return #keys end
    function self:isEmpty() return #keys==0 end
    function self:containsKey(k) return values[encode(k)]~=nil end
    function self:containsValue(v)
        local value=encode(v)
        for _,key in ipairs(keys) do if values[key]==value then return true end end
        return false
    end
    function self:get(k) return decode(values[encode(k)]) end
    function self:getOrDefault(k,other)
        if self:containsKey(k) then return self:get(k) end
        return other
    end
    function self:put(k,v)
        local key=encode(k)
        local previous=values[key]
        if previous==nil then keys[#keys+1]=key; version=version+1 end
        values[key]=encode(v)
        return decode(previous)
    end
    function self:putIfAbsent(k,v)
        local previous=self:get(k)
        if previous==nil then self:put(k,v) end
        return previous
    end
    function self:remove(k)
        local key=encode(k)
        local previous=values[key]
        if previous~=nil then
            for i,v in ipairs(keys) do
                if v==key then table.remove(keys,i); break end
            end
            values[key]=nil
            version=version+1
        end
        return decode(previous)
    end
    function self:clear() keys,values,version={},{},version+1 end
    function self:trimToSize()
        local order,index=backing(#keys,0),backing(0,#keys)
        for i,key in ipairs(keys) do
            order[i],index[key]=key,values[key]
        end
        keys,values,version=order,index,version+1
    end
    local function view(kind)
        local selfMap=self
        local group={size=self.size,isEmpty=self.isEmpty,clear=self.clear}
        local function member(i)
            local k=decode(keys[i])
            if kind=='key' then return k end
            if kind=='value' then return self:get(k) end
            return {getKey=function() return k end,
                    getValue=function() return self:get(k) end,
                    setValue=function(_,value) return self:put(k,value) end}
        end
        function group:contains(v)
            if kind=='key' then return selfMap:containsKey(v) end
            if kind=='value' then return selfMap:containsValue(v) end
            return selfMap:containsKey(v:getKey()) and selfMap:get(v:getKey())==v:getValue()
        end
        function group:iterator()
            local position,expected,canRemove=0,version,false
            local iterator={}
            function iterator:hasNext() return position<#keys end
            function iterator:next()
                assert(version==expected and position<#keys,'invalid map iteration')
                position,canRemove=position+1,true
                return member(position)
            end
            function iterator:remove()
                assert(canRemove and version==expected,'invalid removal')
                selfMap:remove(decode(keys[position]))
                position,expected,canRemove=position-1,version,false
            end
            return iterator
        end
        return group
    end
    function self:keySet() return view('key') end
    function self:values() return view('value') end
    function self:entrySet() return view('entry') end
    function self:putAll(other)
        local entries=other:entrySet():iterator()
        while entries:hasNext() do
            local pair=entries:next()
            self:put(pair:getKey(),pair:getValue())
        end
    end
    if type(source)=='table' then self:putAll(source) end
    return self
end
HashMap={new=map}
LinkedHashMap={new=map}
HashSet={new=function(source)
    local data=map()
    local result=data:keySet()
    function result:add(v)
        if data:containsKey(v) then return false end
        data:put(v,true)
        return true
    end
    function result:remove(v) return data:remove(v)==true end
    if type(source)=='table' then
        local it=source:iterator()
        while it:hasNext() do result:add(it:next()) end
    end
    return result
end}
"#;

const CONTAINERS: &str = r#"
local api,float,nonblank=...
local c,item=api.containerMethods,api.itemMethods
ItemContainer=ItemContainer or {}
function ItemContainer.floatingPointCorrection(n)
    local value=float(n*100)
    local integer=math.modf(value)
    if value-integer>=0.5 then integer=integer+1 end
    return float(integer/100)
end
function ItemContainer.chainContainsContainingItem(current,id)
    if id==-1 then return false end
    local seen={}
    while current and not seen[current] do
        seen[current]=true
        if current.id==id then return true end
        local outer=current:getContainingItem()
        if not outer then break end
        if outer:getID()==id then return true end
        current=outer:getContainer()
    end
    return false
end
function item:isHumanCorpse()
    local kind=(self:getType() or ''):lower()
    return kind=='corpsefemale' or kind=='corpsemale'
end
function c:isCorpse() return self:getType()=='inventorymale' or self:getType()=='inventoryfemale' end
-- This switch controls only the detached existence query. It cannot change
-- server publication, item ownership, or the lifetime of a world object.
local syncQueries=false
SystemDisabler=SystemDisabler or {}
function SystemDisabler.setWorldSyncEnable(enable)
    assert(type(enable)=='boolean')
    syncQueries,SystemDisabler.doWorldSyncEnable=enable,enable
end
function c:isExistYet()
    if not syncQueries or self:getCharacter() or self:getVehiclePart() then return true end
    local owner=self:getParent()
    if owner and owner.getStaticMovingObjectIndex then
        local index=owner:getStaticMovingObjectIndex()
        if self:isCorpse() or index~=-1 then return index~=-1 end
    end
    if owner and owner.getObjectName and owner:getObjectName()=='IsoCompost' then
        return owner.getObjectIndex~=nil and owner:getObjectIndex()~=-1
    end
    local v=self:getContainingItem()
    local world=v and v:getWorldItem()
    if world then return world.getWorldObjectIndex~=nil and world:getWorldObjectIndex()~=-1 end
    if self:getType()=='floor' then return true end
    local square=self:getSourceGrid()
    return square~=nil and owner~=nil and owner.getContainerIndex~=nil
        and square:getObjects():contains(owner) and owner:getContainerIndex(self)~=-1
end
function c:findHumanCorpseItem() return self:getFirst(item.isHumanCorpse) end
function c:containsHumanCorpse() return self:findHumanCorpseItem()~=nil end
function c:getMaxWeight()
    if self.owner and self.owner.getMaxWeight then return self.owner:getMaxWeight() end
    return self:getCapacity()
end
function c:getAvailableWeightCapacity() return float(self:getMaxWeight()-self:getCapacityWeight()) end
local corpseBins={}
for id in ('bin cardboardbox crate militarycrate clothingdryer clothingdryerbasic clothingwasher coffin doghouse dumpster fireplace fridge freezer locker militarylocker postbox shelter tent wardrobe'):gmatch('%S+') do
    corpseBins[#corpseBins+1]=id
end
function IsoGameCharacter.getWeightAsCorpse() return 20 end
function c:canHumanCorpseFit(chr)
    if self:isVehicleSeat() then
        return not self:containsHumanCorpse() and self:getCapacityWeight()<=5
    end
    local space=chr and self:getEffectiveCapacity(chr)-self:getContentsWeight() or self:getAvailableWeightCapacity()
    if space<IsoGameCharacter.getWeightAsCorpse() then return false end
    return self:isVehiclePart() or api.sequences.contains(corpseBins,self:getType(),api.textEqual)
end
function c:canItemFit(v,chr)
    if v:isHumanCorpse() then return self:canHumanCorpseFit(chr) end
    local weight=v:getUnequippedWeight()
    return weight~=nil and self:getAvailableWeightCapacity()>=weight
end
function c:setWeightReduction(value) self.weightReduction=math.max(0,math.min(100,value)) end
function c:setOnlyAcceptCategory(value) self.onlyAccept=nonblank(value) end
function c:getOnlyAcceptCategory() return self.onlyAccept end
function c:setAcceptItemFunction(name) self.acceptFunction=nonblank(name) end
function c:getAcceptItemFunction() return self.acceptFunction end
local function callback(name)
    local fn=_G
    for part in name:gmatch('[^.]+') do
        if type(fn)~='table' then return nil end
        fn=rawget(fn,part)
    end
    if type(fn)=='function' then return fn end
end
function c:isItemAllowed(v)
    if not v or not v:getType() then return false end
    if v.animal and self:getType()~='floor' then return false end
    if self:isCorpse() and v:getType():find('Corpse',1,true) then return false end
    if self.onlyAccept and not api.textEqual(self.onlyAccept,v:getCategory()) then return false end
    local check=self.acceptFunction and callback(self.acceptFunction)
    if check then
        local ok,accepted=api.protectedCall(check,self,v)
        if not ok or accepted~=true then return false end
    elseif self.acceptFunction=='AcceptItemFunction.KeyRing' then
        if v:getCategory()~='Key' and not v:hasTag(ItemTag.FITS_KEY_RING) then return false end
    elseif self.acceptFunction=='AcceptItemFunction.Wallet' then
        if not v:IsMap() and not v:IsLiterature() and not v:hasTag(ItemTag.FITS_WALLET) then return false end
    end
    if self.owner and self.owner.isItemAllowedInContainer and not self.owner:isItemAllowedInContainer(self,v) then return false end
    if self:getType()=='clothingrack' and not (v.IsClothing and v:IsClothing()) and not v:hasTag(ItemTag.FITS_CLOTHING_RACK) then return false end
    local parent=self:getParent()
    local props=parent and parent.getProperties and parent:getProperties()
    if props then
        if props:get(IsoPropertyType.CUSTOM_NAME)=='Toaster' and not v:hasTag(ItemTag.FITS_TOASTER) then return false end
        local group=props:get(IsoPropertyType.GROUP_NAME)
        if (group=='Coffee' or group=='Espresso') and not v:hasTag(ItemTag.COFFEE_MAKER) then return false end
    end
    return true
end
function c:isRemoveItemAllowed(v)
    if v==nil then return false end
    if self.owner and self.owner.isRemoveItemAllowedFromContainer then
        return self.owner:isRemoveItemAllowedFromContainer(self,v)
    end
    return true
end
function c:hasRoomFor(chr,input,floorAdded)
    local weight=input
    local world=self:getWorldItem()
    local sq=world and world:getSquare()
    if type(input)=='table' then
        if chr and chr.getVehicle and chr:getVehicle() and self.owner and self.owner.getInventory
            and (input:hasTag(ItemTag.HEAVY_ITEM) or input:isHumanCorpse()) then return false end
        if not self:isItemAllowed(input) then return false end
        weight=input:getUnequippedWeight()
        local carrier=self.parent and self.parent:getEquipParent()
        local root=carrier and carrier:getInventory()
        if root and not root:contains(input) then
            if not chr or not root:hasRoomFor(chr,weight) then return false end
        elseif sq and input:isOnGroundOrInsideBagOnSquare(sq) then
            floorAdded=0
        end
    end
    if type(weight)~='number' or not (weight>=0 and weight<=3.4028234663852886e38) then return false end
    local correct=ItemContainer.floatingPointCorrection
    if self:isVehicleSeat() and self:getVehicle() and not self:isOccupiedVehicleSeat()
        and self:isEmpty() and correct(weight)<=50 then return true end
    local size=self.parent and self.parent:getMaxItemSize()
    if size and size>0 and weight>size then return false end
    if chr and sq and not self:isInCharacterInventory(chr) then
        local ground=sq:getTotalWeightOfItemsOnFloor()
        local delta=floorAdded or weight
        if not ground or type(delta)~='number' or not (delta>=0 and delta<=50 and float(ground+delta)<=50) then return false end
    end
    local outer=self.parent and self.parent:getContainer()
    if outer and outer:getVehiclePart()
        and correct(float(outer:getCapacityWeight()+weight))>outer:getEffectiveCapacity(chr) then return false end
    return float(correct(self:getCapacityWeight())+weight)<=self:getEffectiveCapacity(chr)
end

function c:Find(name)
    for _,v in ipairs(self.items) do
        if type(name)=='string' and v:getType()==name or type(name)=='table' and v:isItemType(name) then return v end
    end
end
function c:FindAndReturn(name,arg)
    if not name then return nil end
    if type(arg)=='number' then return self:getSomeType(name,arg) end
    if not arg then return self:getFirstType(name) end
    local except=arg
    local matches=self:getAllType(name)
    for i=0,matches:size()-1 do
        local v=matches:get(i)
        if not except:contains(v) then return v end
    end
end
c.FindAll=c.getAllType
c.FindAndReturnCategory=c.getFirstCategory
local function findBy(inv,match,chr,skipWorn,ignoreBroken,deep,seen,depth)
    seen[inv]=true
    local children={}
    for _,v in ipairs(inv.items) do
        if match(v) then
            if (not skipWorn or not chr or not chr:isEquippedClothing(v))
                and (not ignoreBroken or not v:isBroken()) then return v end
        elseif deep and depth<16 and v[18] then
            children[#children+1]=v[18]
        end
    end
    for _,child in ipairs(children) do
        if not seen[child] then
            local found=findBy(child,match,chr,skipWorn,ignoreBroken,true,seen,depth+1)
            if found then return found end
        end
    end
end
local function withOptions(inv,match,...)
    local chr,skipWorn,ignoreBroken,deep=...
    if select('#',...)==2 then ignoreBroken,deep=chr,skipWorn; chr,skipWorn=nil,false end
    return findBy(inv,match,chr,skipWorn,ignoreBroken,deep,{},0)
end
function c:getItemFromTag(tag,...)
    return withOptions(self,function(v) return v:hasTag(tag) end,...)
end
function c:getItemFromType(name,...)
    local n=select('#',...)
    if n==0 then return self:getFirstType(name) end
    local key=name:match('^[^.]*%.([^.]+)') or name
    return withOptions(self,function(v) return v:getType()==key or v:getFullType()==key end,...)
end
function c:getUsesRecurse(fn)
    local count=0
    local matches=self:getAllRecurse(fn)
    for i=0,matches:size()-1 do
        local v=matches:get(i)
        count=count+(v:IsDrainable() and v:getCurrentUses() or 1)
    end
    return count
end
local function grouped(self,result,inInv,admin)
    result=result or LinkedHashMap.new()
    for _,v in ipairs(self.items) do
        local name=v:getFullType()
        if name then
            if inInv then v:setWorker('inInv') end
            v:setCount(1)
            local first=result:get(name)
            if first and not v:isItemType(ItemType.DRAINABLE) and not v:isItemType(ItemType.WEAPON)
                and not (admin and v:IsInventoryContainer()) then
                first:setCount(first:getCount()+1)
            else
                if first then name=name..ZombRand(100000) end
                result:put(name,v)
            end
        end
        if not admin and v:IsInventoryContainer() then v:getInventory():getAllItems(result,true) end
    end
    return result
end
function c:getAllItems(result,inInv) return grouped(self,result,inInv,false) end
function c:getItems4Admin() return grouped(self,nil,false,true) end
local function flag(key,getter,setter,default)
    c[getter]=function(self)
        if self[key]~=nil then return self[key] end
        return default
    end
    c[setter]=function(self,v) assert(type(v)=='boolean'); self[key]=v end
end
flag('active','isActive','setActive',false)
flag('dirty','isDirty','setDirty',true)
flag('drawDirty','isDrawDirty','setDrawDirty',true)
flag('isdevice','isIsDevice','setIsDevice',false)
function c:setExplored(v) self.explored=v end
function c:setHasBeenLooted(v) self.looted=v end
local function pair(key,default)
    c['get'..key]=function(self) return self[key] or default end
    c['set'..key]=function(self,v) self[key]=v end
end
pair('AgeFactor',1)
pair('CookingFactor',1)
pair('CustomTemperature',0)
pair('ContainerPosition')
pair('FreezerPosition')
function c:getDisplayType()
    if self.parent then return self.parent:getName() end
    return self:getType()
end
function c:getCustomName()
    local owner=self:getParent()
    local data=api.containerParentData and api.containerParentData(self)
        or self.names or owner and owner.getModData and owner:getModData()
    if data then return data[self:getType()..'_customContainerName'] end
end
function c:getTemprature() return self:getTemperature() end
for _,sound in ipairs({'OpenSound','CloseSound','PutSound','TakeSound'}) do pair(sound) end

function item:canStoreWater() return self:getFluidContainer()~=nil end
function item:isWaterSource()
    local vessel=self:getFluidContainer()
    return vessel~=nil and vessel:isWaterSource()
end
function item:isWaterOnlySource()
    local vessel=self:getFluidContainer()
    return vessel~=nil and vessel:isWaterOnlySource() and not vessel:isMultiTileMoveable()
end
function item:isAvailableFluidContainer(kind)
    local vessel=self:getFluidContainer()
    if not vessel then return false end
    if vessel:isEmpty() then return true end
    local fluid=vessel:getPrimaryFluid()
    return kind~=nil and kind~='' and fluid~=nil and fluid:getFluidTypeString():lower()==kind:lower()
end
function c:getWaterContainerCount() return self:getCount(item.canStoreWater) end
function c:getAvailableFluidContainer(kind)
    return self:getAll(function(v) return v:isAvailableFluidContainer(kind) end)
end
function c:containsAvailableFluidContainer(kind)
    return self:contains(function(v) return v:isAvailableFluidContainer(kind) end,false)
end
function c:getAvailableFluidContainersCapacity(kind)
    local total=0
    for _,v in ipairs(self.items) do
        if v:isAvailableFluidContainer(kind) then total=float(total+v:getFluidContainer():getFreeCapacity()) end
    end
    return total
end
local fillable=ArrayList.new()
function c:getAllWaterFillables()
    fillable:clear()
    return self:getAll(function(v) return v.fluid and v.fluid:isEmpty() end,fillable)
end
local function fluidType(v)
    local vessel=v:getFluidContainer()
    if not vessel or vessel:isEmpty() then return nil end
    local primary=vessel:getPrimaryFluid()
    return primary and primary:getFluidTypeString()
end
function item:isAnimalFeed()
    local script=self:getScriptItem()
    local feed=script and script:animalFeedType()
    return feed~=nil and feed~=''
end
function c:getAllFoodsForAnimals()
    local result=ArrayList.new()
    for _,v in ipairs(self.items) do
        if v:isAnimalFeed() then result:add(v)
        elseif v.food then
            local kind=v:getFoodType()
            if (kind=='Fruits' or kind=='Vegetables' or v:getMilkType()~=nil)
                and v:getHungerChange()<0 and not v:isRotten() and not v:isSpice() then
                result:add(v)
            end
        end
    end
    return result
end
-- The installed shared/defines.lua supplies CleanStainCleaningFluidAmount
-- as a double. The ratio comparison is against a float in ItemContainer.
local stainAmount,minRatio=0.0999,float(0.499)
function c:getSoapList(result,includeLiquid)
    result=result or ArrayList.new()
    local visiting={}
    local function collect(inv)
        if visiting[inv] then return end
        visiting[inv]=true
        for _,v in ipairs(inv.items) do
            if v:is(ItemKey.Drainable.SOAP_2) then result:add(v)
            elseif includeLiquid and fluidType(v)=='CleaningLiquid' then
                local fc=v:getFluidContainer()
                if fc:getRatioForFluid(fc:getPrimaryFluid())>=minRatio and fc:getAmount()>=stainAmount then
                    result:add(v)
                end
            end
            local bag=v:getInventory()
            if bag and v:isEquipped() then collect(bag) end
        end
        visiting[inv]=nil
    end
    collect(self)
    return result
end
function c:getAllWaterFluidSources(tainted)
    return self:getAll(function(v)
        local kind=fluidType(v)
        return kind=='Water' or kind=='CarbonatedWater' or tainted and kind=='TaintedWater'
    end)
end
function c:getAllCleaningFluidSources()
    return self:getAll(function(v)
        local kind=fluidType(v)
        return kind=='Bleach' or kind=='CleaningLiquid'
    end)
end
function c:FindAndReturnWaterItem(uses)
    return self:getFirst(function(v) return v:IsDrainable() and v:isWaterSource() and v:getCurrentUses()>=uses end)
end
function c:FindWaterSource()
    return self:getFirst(function(v)
        return v:isWaterSource() and (not v:IsDrainable() or v:getCurrentUses()>0)
    end)
end
function c:getFirstWaterFluidSources(tainted,priority)
    local choices=self:getAllWaterFluidSources(tainted)
    if priority then
        for i=0,choices:size()-1 do
            local v=choices:get(i)
            if fluidType(v)=='TaintedWater' then return v end
        end
    end
    if not choices:isEmpty() then return choices:get(0) end
end
function c:getFirstCleaningFluidSources()
    local choices=self:getAllCleaningFluidSources()
    if not choices:isEmpty() then return choices:get(0) end
end
function c:getFirstFluidContainer(kind)
    return self:getFirst(function(v) return v:isAvailableFluidContainer(kind) end)
end
c.getFirstAvailableFluidContainer=c.getFirstFluidContainer
function c:getBestBandage()
    return self:getFirst(function(v)
        if v.isCanBandage then return v:isCanBandage() end
        local script=v:getScriptItem()
        return script and script:isCanBandage()
    end)
end
function c:getBestFood(desc)
    local best,high=nil,0
    local penalty=float(0.2)
    for _,v in ipairs(self.items) do
        if v.food then
            local score=v:getScore(desc)
            if v:isbDangerousUncooked() and not v:isCooked() then score=float(score*penalty) end
            if v:getAge()>v:getOffAge() then score=float(score*penalty) end
            if score>=high then best,high=v,score end
        end
    end
    return best
end
function c:getTotalFoodScore(desc)
    local score=0
    for _,v in ipairs(self.items) do
        if v.food then score=float(score+v:getScore(desc)) end
    end
    return score
end
function c:isEmptyOrUnwanted(player)
    for _,v in ipairs(self.items) do
        if not v:isUnwanted(player) then return false end
    end
    return true
end
local function bookFor(inv,name,illiterate,deep,seen,depth)
    seen[inv]=true
    for _,v in ipairs(inv.items) do
        if v.book and (not illiterate or v:hasTag(ItemTag.PICTUREBOOK)) and v:hasRecipe(name) then
            return v
        end
        if deep and depth<16 and v[18] and not seen[v[18]] then
            local book=bookFor(v[18],name,illiterate,true,seen,depth+1)
            if book then return book end
        end
    end
end
function c:getRecipeItem(name,chr,deep)
    if chr and chr.tooDarkToRead and chr:tooDarkToRead() then return nil end
    local illiterate=chr and chr:hasTrait(CharacterTrait.ILLITERATE)
    return bookFor(self,name,illiterate,deep,{},0)
end
function c:hasRecipe(name,chr,deep)
    return self:getRecipeItem(name,chr,deep~=false)~=nil
end
"#;
