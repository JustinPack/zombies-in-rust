//! Bag projections are views of one committed item image. Script changes
//! to the returned values do not confer space, membership or ownership.
mod eyewear;
mod keys;
use super::*;

const METHODS: &str = r#"
local api,adjusted,itemName,picker,float=...
local trait=setmetatable({},{__mode='k'})

-- Only the base condition is represented for these enrolled families.
function api.itemMethods:randomizeCondition()
    local script=self:getScriptItem()
    if not script or script:isItemType(ItemType.WEAPON) or script:isItemType(ItemType.WEAPON_PART) then return end
    local maximum=self:getConditionMax()
    if maximum and maximum>0 then self:setCondition(math.max(1,ZombRand(maximum+1)),false) end
end
function api.itemMethods:randomizeGeneralCondition()
    api.itemMethods.randomizeCondition(self)
end

local function keyBuilding(square)
    local building=square and square.getBuilding and square:getBuilding()
    return building and building.getDef and building:getDef() or nil,building
end
function api.itemMethods:takeKeyId()
    if self.keyCopies==nil then return end
    local outer=self:getOutermostContainer()
    local def=keyBuilding(outer and outer:getSourceGrid())
    self:setKeyId(def and def.getKeyId and def:getKeyId() or -1)
end
function api.itemMethods:setNumberOfKey(n)
    if self.keyCopies==nil then return end
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647)
    self.keyCopies=n
end
function api.itemMethods:setPadlock(value)
    if self.keyCopies~=nil then self.padlock=value==true end
end
function api.itemMethods:setDigitalPadlock(value)
    if self.keyCopies~=nil then self.digitalPadlock=value==true end
end

if picker then
    local factors,removed=picker.factors,picker.removed
    api.groundZones=picker.groundZones
    api.groundZoneName=picker.zone
    local manager=ScriptManager.instance
    local pickerMethods={zombieDensityCap=8}
    local newList=ArrayList.new
    local function asList(rows)
        local result=newList()
        for _,entry in ipairs(rows) do result:add(entry) end
        return result
    end
    -- Keep the public Java collections stable across Parse calls. Scripts
    -- can change this VM's exclusions without mutating the stock picker.
    pickerMethods.NoContainerFillRooms=asList(picker.excludedRooms)
    -- Each VM gets its own lazy map. A script may annotate or replace
    -- entries here without changing the server's candidate index.
    local function lazyMap(keys,loadRow)
        local named,cache,map={},{},{}
        local count=0
        local function reset()
named,cache,count={},{},#keys
for _,name in ipairs(keys) do named[name]=true end
        end
        reset()
        function map:size() return count end
        function map:isEmpty() return count==0 end
        function map:containsKey(name) return named[name]==true end
        function map:get(name)
if not named[name] then return nil end
if cache[name]==nil then cache[name]=loadRow(name) end
return cache[name]
        end
        function map:put(name,row)
assert(type(name)=='string' and type(row)=='table')
local prior=self:get(name)
if not named[name] then count=count+1 end
named[name],cache[name]=true,row
return prior
        end
        function map:remove(name)
local prior=self:get(name)
if named[name] then count=count-1 end
named[name],cache[name]=nil,nil
return prior
        end
        function map:clear() named,cache,count={},{},0 end
        function map:keySet()
local names={}
for name in pairs(named) do names[#names+1]=name end
table.sort(names)
return asList(names)
        end
        function map:values()
local names,rows=self:keySet(),newList()
for i=0,names:size()-1 do rows:add(self:get(names:get(i))) end
return rows
        end
        return map,reset
    end
    picker.lazyMap=lazyMap
    local bagMap,resetBag=lazyMap(picker.bagNames,picker.bag)
    picker.resetBags=resetBag
    function pickerMethods.getItemPickerContainers() return bagMap end
    pickerMethods.containers=bagMap
    function pickerMethods.getItemContainer(room,kind,procedure,junk)
        if room==nil or kind==nil then return nil end
        local row=picker.distribution(room,kind,procedure,junk==true)
        local list=row and row.proceduralItems
        if list then
for _,entry in ipairs(list) do
    for _,field in ipairs({'forceForItems','forceForTiles','forceForRooms','forceForZones'}) do
        local values=entry[field]
        if values then entry[field]=asList(values) end
    end
end
row.proceduralItems=asList(list)
        end
        return row
    end
    function pickerMethods.getLootType(script)
        return script:getLootType()
    end
    -- Refresh only the projected picker. Keep generator rarity on its
    -- separate ordinal scale and never mutate the signed native rules.
    function pickerMethods.InitSandboxLootSettings()
        local sandbox=getSandboxOptions()
        local nextFactors={}
        for group,key in pairs(picker.factorOptions) do
local option=sandbox:getOptionByName(key)
if option then
    local n=option:getValue()
    assert(type(n)=='number' and n>=0 and n<=4,'invalid loot multiplier')
    nextFactors[group]=float(n)
end
        end
        for group,n in pairs(nextFactors) do factors[group]=n end
    end
    function pickerMethods.getLootModifierFromType(group)
        return factors[group] or factors.Other
    end
    function pickerMethods.getLootModifier(name,junk)
        local script=manager:FindItem(name,true)
        if not script and string.sub(name,-5)=='Empty' then
name=string.sub(name,1,-6)
script=manager:FindItem(name,true)
        end
        local multiplier=factors.Other
        if script then
if removed[name] or removed[script:getName()] then return 0 end
multiplier=pickerMethods.getLootModifierFromType(script:getLootType())
        end
        if junk and multiplier>0 then return 1 end
        return multiplier
    end
    function pickerMethods.getBaseChanceMultiplier(character,junk,script)
        local multiplier=junk and 1.4 or 1
        if script and picker.emptyPopulation and script:hasTag(ItemTag.MORE_WHEN_NO_ZOMBIES) then
multiplier=multiplier*2
        end
        return multiplier
    end
    function pickerMethods.getBaseChance(item,character,junk)
        local script=manager:FindItem(item.itemName,true)
        return item.chance*pickerMethods.getBaseChanceMultiplier(character,junk,script)
    end
    function pickerMethods.hasDistributionForRoom(room)
        return room~=nil and picker.contains(room)
    end
    function pickerMethods.isShop(room,kind)
        return room~=nil and picker.shop(room,kind)
    end
    function api.containerMethods:isShop()
        local square=self:getSquare()
        if not square then return false end
        if square.isShop and square:isShop() then return true end
        local object=self:getParent()
        local parent=object and object.getSquare and object:getSquare()
        if parent and parent.isShop and parent:isShop() then return true end
        local room=square.getRoom and square:getRoom()
        if not room then return false end
        if room.isShop and room:isShop() then return true end
        return pickerMethods.isShop(room:getName(),self:getType())
    end
    function pickerMethods.isGoodKey(vehicleType)
        return not string.find(vehicleType,'Burnt',1,true)
and not string.find(vehicleType,'Smashed',1,true)
and vehicleType~='TrailerAdvert' and vehicleType~='TrailerCover' and vehicleType~='Trailer'
    end
    function pickerMethods.itemSpawnSanityCheck(item,container)
        -- clear/removeAllItems only changes a newly created scratch container.
        -- A projection of actual ownership is immutable here.
        if item:IsInventoryContainer() then
local bag=item:getItemContainer()
if container and container:isShop() and not item:hasTag(ItemTag.ALWAYS_HAS_STUFF) then
    bag:removeAllItems()
end
bag:setExplored(true)
        end
        if item:IsFood() and item:hasTag(ItemTag.SPAWN_COOKED) then
item:setCooked(true)
if item:getOnCooked()=='RecipeCodeOnCooked.cannedFood' then
    RecipeCodeOnCooked.cannedFood(item)
end
        end
        item:unsealIfNotFull()
        if item:IsDrainable() and not item:isKeepOnDeplete() and item:getCurrentUses()<=0 then
item:setCurrentUses(1)
        end
    end
    function pickerMethods.hasDistributionForContainerInRoom(kind,room)
        return kind~=nil and room~=nil and picker.contains(room,kind)
    end
    -- Explicit script calls affect only the local item snapshot. Live
    -- exploration uses the signed distribution and its native RNG.
    local function pickerFood(item)
        if not item:IsFood() then return false end
        local script=item:getScriptItem()
        return not (item.food.cannedFood and script and script:isCantEat())
    end
    local function pickerClothing(item,wet,dirt,blood,holes)
        if item:IsClothing() and item.randomizeCondition then
item:randomizeCondition(wet,dirt,blood,holes)
        end
    end
    local function spoil(item,chance,staleChance)
        if not item:isRotten() and item:getOffAgeMax()<1000000000 and ZombRand(100)<chance then
item:setRotten(true)
item:setAge(item:getOffAgeMax())
return true
        end
        if item:isFresh() and item:getOffAge()<1000000000 and ZombRand(100)<staleChance then
item:setAge(item:getOffAge())
return true
        end
        return false
    end
    local function diminish(item,worn)
        local points=-math.max(item:getBaseHunger(),item:getHungerChange())*100+0.1
        if points>=4 then
local draw=ZombRand(8)
local portion=draw<=(worn and 2 or 0) and 0.75
    or draw<=(worn and 4 or 2) and 0.5 or 0.25
item:multiplyFoodValues(portion)
        elseif points>=2 then
item:multiplyFoodValues(0.5)
        end
    end
    local function damageItem(item,mode)
        local trash,worn=mode=='trash',mode=='worn'
        if item:hasTag(ItemTag.SHOW_CONDITION) then
local roll=ZombRand(100)
if worn and roll>=25 then
    local max=item:getConditionMax()
    if max>0 then item:setCondition(1+math.min(ZombRand(max),ZombRand(max),ZombRand(max)),false) end
elseif trash or worn or roll<50 then
    item:setConditionNoSound(1)
end
        end
        if item:IsDrainable() then
if ZombRand(100)<(trash and 90 or 75) then item:setCurrentUses(1)
else item:randomizeUses() end
        end
        if not pickerFood(item) then return end
        local vermin=item:hasTag(ItemTag.VERMIN)
        local skip=false
        if trash or worn then
if not vermin and item:isCookable() and not (trash and item.food.cannedFood)
    and not (item.getReplaceOnCooked and item:getReplaceOnCooked())
    and ZombRand(100)<(trash and 75 or 50) then
    if ZombRand(100)<50 then item:setCooked(true)
    else item:setBurnt(true) skip=true end
end
local chance=trash and 95 or 75
if spoil(item,chance,chance) and ZombRand(2)~=0 then skip=true end
        end
        if skip or vermin or item:isbDangerousUncooked() and not item:isCooked() then return end
        local roll=ZombRand(100)
        if (trash and roll~=0) or (not trash and roll<75) then diminish(item,worn) end
    end
    function pickerMethods.wearDownItem(item)
        damageItem(item,'worn')
        pickerClothing(item,0,25,1,25)
    end
    function pickerMethods.trashItem(item)
        damageItem(item,'trash')
        pickerClothing(item,25,95,10,75)
    end
    function pickerMethods.trashItemLooted(item)
        damageItem(item,'looted')
        pickerClothing(item,10,50,10,50)
    end
    function pickerMethods.trashItemRats(item)
        if item:hasTag(ItemTag.SHOW_CONDITION) and ZombRand(100)<75 then
pickerMethods.wearDownItem(item)
        end
        if pickerFood(item) then diminish(item,false) end
        pickerClothing(item,25,95,10,95)
    end
    function pickerMethods.rotItem(item)
        if pickerFood(item) and item:getOffAgeMax()<1000000000 then
if item:isRotten() then return end
spoil(item,75,95)
        end
        pickerClothing(item,0,75,1,25)
    end
    function pickerMethods.getAdjustedZombieDensity(density,script,junk)
        if junk or (script and script:ignoreZombieDensity()) then return 0 end
        return density
    end
    function pickerMethods.getZombieDensityFactor(dist,container)
        if dist.ignoreZombieDensity then return 0 end
        local option=getSandboxOptions():getOptionByName('ZombiePopLootEffect')
        local effect=option and option:getValue() or picker.populationEffect
        if effect==0 then return 0 end
        local square=container and container:getSourceGrid()
        if not square then return 0 end
        local density=0
        if api.privateSquare and api.privateSquare(square) then
local grid=api.scratchSquare(square) and api.squareGrid(square)
local chunk=grid and grid~=api.metaGrid and grid:getChunkDataFromTile(square:getX(),square:getY())
if chunk then density=chunk:getLootZombieIntensity() end
        elseif square.lootIntensity~=nil then
density=picker.zombieIntensity(square.lootIntensity)
        end
        return float(math.min(float(density),float(pickerMethods.zombieDensityCap))*float(effect))
    end
    function pickerMethods.getActualSpawnChance(item,character,container,density,junk)
        local multiplier=pickerMethods.getLootModifier(item.itemName,junk)
        if multiplier==0 then return 0 end
        local script=manager:FindItem(item.itemName,true)
        local base=pickerMethods.getBaseChance(item,character,junk)
        local adjustedDensity=pickerMethods.getAdjustedZombieDensity(density,script,junk)
        return picker.chance(base,multiplier,adjustedDensity,api.lootTimeMultiplier)
    end
    function pickerMethods.onCreateRegion(item,region)
        if not api.editablePreview(item) then return end
        local names=picker.regional(region)
        local id=names[1+ZombRand(#names)]
        ItemCodeOnCreate.nameNewspaper(item,Registries.NEWSPAPER:get(ResourceLocation.of(id)))
    end
    local function spawn(container,name,fill)
        if not api.isScratchContainer(container) then return end
        local script=manager:FindItem(name)
        if not script or script:getObsolete() then return end
        local mass=picker.weight(script:getActualWeight(),script:getCount())
        if not container:hasRoomFor(nil,mass) then return end
        local parent=container:getContainingItem()
        local outside=parent and parent:getContainer()
        if outside and not outside:isCorpse() and not outside:hasRoomFor(nil,mass) then return end
        return api.spawnItem(name,container,fill)
    end
    function pickerMethods.tryAddItemToContainer(container,name,dist)
        return spawn(container,name,true)
    end
    local function namedItem(entry)
        local name=entry.itemName
        local script=manager:FindItem(name)
        if script then return name,script,false end
        if name:sub(-5)=='Empty' then
script=InventoryItemFactory.getItem(name,true)
if script then return name:sub(1,-6),script,true end
        end
    end
    local function record(item,inv,category)
        if not category then return true end
        local media=getZomboidRadio():getRecordedMedia()
        local clip=media:getRandomFromCategory(category)
        if clip then item:setRecordedMediaData(clip); return true end
        inv:Remove(item)
        if api.textEqual(category,'Home-VHS') then
clip=media:getRandomFromCategory('Retail-VHS')
if clip then
    local tape=api.spawnItem('Base.VHS_Retail',inv,false)
    if tape then tape:setRecordedMediaData(clip) end
end
        end
        return false
    end
    local function paper(item,inv,dist,inside,shop)
        local id=item:getMapID()
        local paperMap=id and id~=''
        if paperMap and inside and (dist.maxMap or 0)>0 then
local n,list=0,inv:getItems()
for k=0,list:size()-1 do
    local key=list:get(k):getMapID()
    if key and key~='' then n=n+1 end
end
if n>dist.maxMap then inv:Remove(item); return false end
        end
        if inside or not shop then
if paperMap and (dist.stashChance or 0)>0 then item:setStashChance(dist.stashChance) end
StashSystem.checkStashItem(item)
        end
        return true
    end
    local function wear(item)
        if not item:hasTag(ItemTag.SHOW_CONDITION) then return end
        item:randomizeGeneralCondition()
    end
    local function charge(item,empty)
        if item.drain and (item:hasTag(ItemTag.LESS_FULL) and ZombRand(100)<80 or ZombRand(100)<40) then
item:randomizeUses()
        end
        if empty and item.fluid then item:getFluidContainer():Empty() end
    end
    local active
    local function bounded(f,...)
        local top=active==nil
        if top then active={depth=0,budget=4000000} end
        local run=active
        if run.depth>=16 or run.budget<=0 then return end
        run.depth=run.depth+1
        local result=f(run,...)
        run.depth=run.depth-1
        if top then active=nil end
        return result
    end
    local rollBag
    local function nested(item,inv,dist,actor,inside,fill)
        local custom=dist.bags and not item:hasTag(ItemTag.BAGS_FILL_EXCEPTION)
        local selected=custom and dist.bags or bagMap:get(item:getType())
        if not selected then return end
        if not custom and not inside and (not fill or ZombRand(math.max(1,selected.fillRand or 0))~=0) then return end
        bounded(rollBag,item,actor,selected,custom)
        local child=item:getItemContainer()
        if not custom and item:hasTag(ItemTag.NEVER_EMPTY) and child:isEmpty() then inv:Remove(item)
        else api.fire('OnFillContainer','Container',item:getType(),custom and selected or child) end
    end
    local function finish(item,inv,dist,inside,outer,shop,laundry,dirty,wet)
        if not inside and item.food and item:isCookable() and (dist.cookFood or dist.canBurn)
and not item:getReplaceOnCooked() then
if dist.canBurn and item:getMinutesToBurn()>0 and ZombRand(100)<25 then item:setBurnt(true)
else item:setCooked(true); item:setAutoAge() end
        end
        if inside and inv:getType()~='freezer' and item.setAutoAge then item:setAutoAge() end
        if dist.isTrash then pickerMethods.trashItem(item) end
        if dist.isWorn then pickerMethods.wearDownItem(item) end
        if not inside and dist.isRotten then pickerMethods.rotItem(item) end
        local square=outer and outer:getSquare()
        if square and item:hasTag(ItemTag.REGIONAL) then
pickerMethods.onCreateRegion(item,pickerMethods.getSquareRegion(square))
        end
        if item:IsClothing() and item.randomizeCondition then
if dirty then item:randomizeCondition(0,75,1,0) end
if wet then item:randomizeCondition(100,0,0,0) end
        end
        local extra=item:getScriptItem():getSpawnWith()
        if extra and extra~='' and not dist.isWorn and not dist.isTrash then
local other=api.spawnItem(extra,inv)
if other then other:copyClothing(item) end
        end
        local holder=outer and outer:getParent()
        local desc=holder and holder.getDescriptor and holder:getDescriptor()
        if desc and outer:isCorpse() then
if item:hasTag(ItemTag.APPLY_OWNER_NAME) then item:nameAfterDescriptor(desc)
elseif item:hasTag(ItemTag.MONOGRAM_OWNER_NAME) then item:monogramAfterDescriptor(desc) end
        end
        if not laundry and item:hasTag(ItemTag.SPAWN_FULL_UNLESS_LAUNDRY) then
item:setCurrentUses(item:getMaxUses())
        end
        local check=not inside and not dist.isTrash and not inv:isCorpse()
        pickerMethods.itemSpawnSanityCheck(item,check and inv or nil)
    end
    local pickedVehicles={}
    function api.vehicleKeyPicked(car)
        local id=car:getId()
        return id~=nil and pickedVehicles[id]~=nil and pickedVehicles[id]==car:getMechanicalID()
    end
    BaseVehicle=BaseVehicle or {}
    function BaseVehicle.keyNamerVehicle(item,car)
        if not item or not car then return end
        local sq=car:getSquare()
        if sq then item:setOrigin(sq) end
        if item:getType()=='KeyRing' or item:hasTag(ItemTag.KEY_RING) then return end
        local script=car.getScript and car:getScript()
        local model=script and (script:getCarModelName() or script:getName())
or car:getScriptName():match('([^.]+)$')
        local desc=item:getScriptItem():getDisplayName()
        if model and desc then
local key='IGUI_VehicleName'..model
item:setName((getText and getText(desc) or desc)..' - '..(getText and getText(key) or key))
        end
    end
    local function carCandidate(item,inv)
        return api.isScratchContainer(inv) and api.editablePreview(item) and item.keyCopies~=nil
and item:getContainer()==inv
    end
    function pickerMethods.spawnLootCarKey(item,inv,outer)
        if not carCandidate(item,inv) then return end
        local vehicles=api.cell:getVehicles()
        if vehicles:isEmpty() then inv:Remove(item) return end
        local iter=vehicles:iterator()
        local chosen=ZombRand(vehicles:size())
        for i=1,chosen do iter:next() end
        local car=iter:next()
        if not car or car:isPreviouslyMoved() or not pickerMethods.isGoodKey(car:getScriptName()) then
inv:Remove(item)
return
        end
        item:setKeyId(car:getKeyId())
        pickedVehicles[car:getId()]=car:getMechanicalID()
        BaseVehicle.keyNamerVehicle(item,car)
        item:setColor(Color.HSBtoRGB(car:getColorHue(),car:getColorSaturation()*0.5,car:getColorValue()))
        item:setCustomColor(true)
        if ZombRand(100)<(factors.Key or 0) and car.addBuildingKeyToGloveBox then
local sq=(outer or inv):getSourceGrid()
if keyBuilding(sq) then car:addBuildingKeyToGloveBox(sq) end
        end
    end
    function pickerMethods.addVehicleKeyAsLoot(item,inv)
        if not carCandidate(item,inv) then return false end
        if inv:getCountTagRecurse(ItemTag.CAR_KEY)>=2 then inv:Remove(item) return false end
        pickerMethods.spawnLootCarKey(item,inv,inv)
        return true
    end
    local function placeBuildingKey(item,inv,outer,inside)
        if item.keyCopies==nil then return true end
        if item:getFullType()=='Base.CarKey' or item:hasTag(ItemTag.CAR_KEY) then
return pickerMethods.addVehicleKeyAsLoot(item,inv) and item:getContainer()==inv
        end
        if not item:hasTag(ItemTag.BUILDING_KEY) then return true end
        if inside and (not outer or not outer:getType()) then return true end
        local kind=inv:getType()
        if inside or (kind~='inventoryfemale' and kind~='inventorymale') then
item:takeKeyId()
local square
if inside then square=outer:getSquare() else square=inv:getSourceGrid() end
local def,building=keyBuilding(square)
if def and def.getKeySpawned and building.getRoomsNumber then
    local spawned=def:getKeySpawned()
    local limit=math.max(2,math.floor(building:getRoomsNumber()/(inside and 5 or 10))+1)
    if spawned<=limit and outer:getCountTagRecurse(ItemTag.BUILDING_KEY)<=1 then
        def:setKeySpawned(spawned+1)
        pickerMethods.KeyNamer.nameKey(item,square)
        return true
    end
end
        end
        inv:Remove(item)
        return false
    end
    local function runRoll(run,dist,inv,density,actor,fill,room,junk,bag)
        if not dist or not api.isScratchContainer(inv) then return end
        local inside=bag~=nil
        local outer=inside and bag:getOutermostContainer() or inv
        local kind=inv:getType()
        local shop=not inside and not inv:isCorpse() and not dist.isTrash
and (dist.isShop or inv:isShop() or room and room.isShop)
        local dryer=not inside and kind=='clothingdryer'
        local washer=not inside and kind=='clothingwasher'
        local wet=dryer and ZombRand(5)==0 or washer and ZombRand(2)==0
        local dirty=washer and not wet
        local rolls=math.max(1,math.floor((dist.rolls or 0)*picker.rollsMultiplier))
        local entries=dist.items
        if not entries or #entries==0 then return end
        for n=1,rolls do
for _,entry in ipairs(entries) do
    if run.budget<=0 then return end
    run.budget=run.budget-1
    local name,script,empty=namedItem(entry)
    if name and ZombRand(10000)<pickerMethods.getActualSpawnChance(entry,actor,inv,density,junk) then
        local item=spawn(inv,name,false)
        if not item then return end
        local info=ItemPickInfo.GetPickInfo(inv)
        if info and room then info:updateRoomDist(room) end
        local adjusted=inside and 0 or pickerMethods.getAdjustedZombieDensity(density,script,junk)
        ItemConfigurator.ConfigureItem(item,info,not inside and junk or false,adjusted)
        if paper(item,inv,dist,inside,shop) and placeBuildingKey(item,inv,outer,inside) then
            if inside and not dist.isTrash then wear(item) end
            if kind=='freezer' and item.food and item:isFreezing() then item:freeze() end
            if inside then charge(item,empty) end
            if not record(item,inv,script:getRecordedMediaCat()) then return end
            if not inside then
                if not dist.noAutoAge and item.setAutoAge then item:setAutoAge() end
                if not shop and not dist.isTrash then
                    charge(item,empty)
                    if item:hasTag(ItemTag.SHOW_CONDITION) and ZombRand(100)<40 then wear(item) end
                elseif empty and item.fluid then item:getFluidContainer():Empty() end
            end
            if not shop and item:IsInventoryContainer() then nested(item,inv,dist,actor,inside,fill) end
            finish(item,inv,dist,inside,outer,shop,dryer or washer,dirty,wet)
        end
        if dist.onlyOne then return end
    end
end
        end
    end
    rollBag=function(run,bag,actor,dist,custom)
        if not dist or not api.editablePreview(bag) or not bag:IsInventoryContainer() then return end
        local inv=bag:getInventory()
        runRoll(run,dist,inv,pickerMethods.getZombieDensityFactor(dist,inv),actor,true,nil,false,bag)
        if not custom and dist.junk then
runRoll(run,dist.junk,inv,pickerMethods.getZombieDensityFactor(dist.junk,inv),actor,true,nil,true,bag)
        end
    end
    function pickerMethods.rollContainerItem(bag,actor,dist) return bounded(rollBag,bag,actor,dist,false) end
    api.rollContainerItem=pickerMethods.rollContainerItem
    function pickerMethods.doRollItem(dist,inv,density,actor,fill,room)
        return bounded(runRoll,dist,inv,density,actor,fill,room,false)
    end
    local remembered=setmetatable({},{__mode='k'})
    local function objectsMatch(square,names)
        local objects=square and square.getObjects and square:getObjects()
        if objects then
for i=0,objects:size()-1 do
    local obj=objects:get(i)
    local sprite=obj and obj.getSprite and obj:getSprite()
    local name=sprite and (sprite.getName and sprite:getName() or sprite.name)
    if name and names:contains(name) then return true end
end
        end
        return false
    end
    local function forced(run,p,sq,def,building,below)
        if p.forceForItems and def and building and building:getRoomsNumber()<=500 then
local cell=sq.getCell and sq:getCell() or api.cell
for x=def:getX(),def:getX2()-1 do
    for y=def:getY(),def:getY2()-1 do
        if run.budget<=0 then return false end
        run.budget=run.budget-1
        if objectsMatch(cell:getGridSquare(x,y,sq:getZ()),p.forceForItems) then return true end
    end
end
        elseif p.forceForTiles then return objectsMatch(sq,p.forceForTiles)
        elseif p.forceForZones then
if below then
    for i=0,p.forceForZones:size()-1 do
        if pickerMethods.squareHasZone(sq,p.forceForZones:get(i)) then return true end
    end
end
        elseif p.forceForRooms and def and building then
for i=0,p.forceForRooms:size()-1 do
    if building:containsRoom(p.forceForRooms:get(i)) then return true end
end
        end
        return false
    end
    local function poolPut(pool,name,weight)
        local pair=pool[name]
        if pair then pair[2]=weight
        else
pair={name,weight}
pool[name],pool[#pool+1]=pair,pair
        end
    end
    local function choose(run,entries,inv,density,actor,room)
        if not api.isScratchContainer(inv) then return end
        local sq=inv:getSourceGrid()
        if not sq then return end
        local space=sq:getRoom()
        local def=space and space.getRoomDef and space:getRoomDef()
        local building=space and space.getBuilding and space:getBuilding()
        local prior=def and remembered[def] or {}
        if def then remembered[def]=prior end
        local priority,normal={},{}
        for i=0,entries:size()-1 do
if run.budget<=0 then return end
run.budget=run.budget-1
local p=entries:get(i)
local name=p.name
local weight=math.max(1,p.weightChance or 1)
local used=prior[name] or 0
local below=not def or used<p.max
if p.forceForItems or p.forceForTiles or p.forceForZones or p.forceForRooms then
    if forced(run,p,sq,def,building,below) then
        priority={}
        poolPut(priority,name,-1)
    end
elseif def and p.min==1 and used==0 then poolPut(priority,name,weight)
elseif below then poolPut(normal,name,weight) end
        end
        local name=picker.procedure(#priority>0 and priority or normal)
        local result=name and pickerMethods.ProceduralDistributions:get(name)
        if result then
if result.junk then runRoll(run,result.junk,inv,density,actor,true,room,true) end
runRoll(run,result,inv,density,actor,true,room,false)
if def then
    prior[name]=(prior[name] or 0)+1
end
        end
    end
    function pickerMethods.rollProceduralItem(entries,inv,density,actor,room)
        return bounded(choose,entries,inv,density,actor,room)
    end
    local function roll(run,dist,inv,fill,actor,room)
        if not dist or not api.isScratchContainer(inv) then return end
        local density=pickerMethods.getZombieDensityFactor(dist,inv)
        if dist.procedural then return choose(run,dist.proceduralItems,inv,density,actor,room) end
        if dist.junk then runRoll(run,dist.junk,inv,density,actor,fill,room,true) end
        runRoll(run,dist,inv,density,actor,fill,room,false)
    end
    function pickerMethods.rollItem(dist,inv,fill,actor,room)
        return bounded(roll,dist,inv,fill,actor,room)
    end
    local function fillType(run,room,inv,name,actor)
        if not api.isScratchContainer(inv) then return end
        local function distribution(kind)
local rows=room and room.containers
if rows then
    if rows.get then return rows:get(kind) end
    return rows[kind]
end
return pickerMethods.getItemContainer(name,kind,nil,false)
        end
        local fill=not pickerMethods.NoContainerFillRooms:contains(name or '')
        roll(run,distribution('all'),inv,fill,actor,room)
        local kind=inv:getType()
        local label=name and name~='' and name or 'unknown'
        api.instanceTracker.inc('Container Rolls',label..'/'..kind)
        local source=distribution(kind)
        if not source and picker.allowsGeneric(kind) then source=distribution('other') end
        roll(run,source,inv,fill,actor,room)
    end
    function pickerMethods.fillContainerType(room,inv,name,actor)
        return bounded(fillType,room,inv,name,actor)
    end
    local function fillCorpse(run,inv,kind,actor)
        local parent=inv:getParent()
        local outfit=kind
        if parent and parent.getOutfitName then
if parent.isSkeleton and parent:isSkeleton() then return end
outfit=parent:getOutfitName()
        end
        local dist=pickerMethods.getItemContainer('all','Outfit_'..(outfit or 'null'),nil,false)
        local items=inv:getItems()
        local bags={}
        for i=0,items:size()-1 do
local item=items:get(i)
if api.editablePreview(item) and item:IsInventoryContainer() then bags[#bags+1]=item end
        end
        for _,bag in ipairs(bags) do
if run.budget<=0 then return end
run.budget=run.budget-1
if bag:getContainer()==inv then
    local custom=dist and dist.bags and not bag:hasTag(ItemTag.BAGS_FILL_EXCEPTION)
    local source=custom and dist.bags or bagMap:get(bag:getType())
    if source and (custom or ZombRand(math.max(1,source.fillRand or 0))==0) then
        bounded(rollBag,bag,nil,source,custom)
        api.fire('OnFillContainer','Zombie Bag',bag:getType(),custom and source or bag:getItemContainer())
    end
end
        end
        roll(run,dist,inv,true,actor,nil)
        if not dist or dist.defaultInventoryLoot then
roll(run,pickerMethods.getItemContainer('all',kind,nil,false),inv,true,actor,nil)
        end
        api.instanceTracker.inc('Container Rolls','Zombie/'..(outfit or 'null'))
        api.fire('OnFillContainer','Zombie',outfit,inv)
    end
    local function fillPreview(run,inv,actor)
        if not api.isScratchContainer(inv) then return end
        local sq=inv:getSourceGrid()
        if not sq then return end
        local kind=inv:getType()
        if kind=='inventorymale' or kind=='inventoryfemale' then
return fillCorpse(run,inv,kind,actor)
        end
        local room=sq:getRoom()
        local name=room and room:getName() or 'all'
        local label=name
        if not picker.contains(name,kind) and not picker.contains(name,'all')
and not (picker.allowsGeneric(kind) and picker.contains(name,'other')) then
label='all'
        end
        -- The lookup may fall back to the global room. No-fill rules,
        -- statistics and event arguments use the original room label.
        local containers={}
        function containers:get(key)
return pickerMethods.getItemContainer(label,key,nil,false)
        end
        fillType(run,{containers=containers,isShop=picker.shop(label)},inv,name,actor)
        api.fire('OnFillContainer',name,kind,inv)
    end
    function pickerMethods.fillContainer(inv,actor)
        return bounded(fillPreview,inv,actor)
    end
    local namer={}
    local groups={'badZones','bigBuildingRooms','restaurantSubstrings','restaurants','roomSubstrings','rooms'}
    for _,name in ipairs(groups) do namer[name]=newList() end
    function namer.clear()
        for _,name in ipairs(groups) do namer[name]:clear() end
    end
    function pickerMethods.squareHasZone(square,name)
        if not square or not name then return false end
        if api.privateSquare and api.privateSquare(square) then return api.privateZoneMatches(square,name) end
        local x,y=square:getX(),square:getY()
        if picker.hasZone(x,y,name) then return true end
        return api.previewZoneMatches~=nil and api.previewZoneMatches(x,y,name)
    end
    function pickerMethods.containerHasZone(container,name)
        return container~=nil and pickerMethods.squareHasZone(container:getSourceGrid(),name)
    end
    function pickerMethods.getSquareRegion(square)
        if api.privateSquare and api.privateSquare(square) then return square:getSquareRegion() end
        if square then return picker.zone(square:getX(),square:getY(),true) end
    end
    function pickerMethods.getSquareZombiesType(square)
        if api.privateSquare and api.privateSquare(square) then return square:getSquareZombiesType() end
        if square then return picker.zone(square:getX(),square:getY(),false) end
    end
    function pickerMethods.getContainerZombiesType(container)
        local name=container and pickerMethods.getSquareZombiesType(container:getSourceGrid())
        if name and not namer.badZones:contains(name) then return name end
    end
    function pickerMethods.getSquareBuildingName(square)
        if not square then return nil end
        for _,name in ipairs(picker.buildings(square:getX(),square:getY())) do
if not namer.badZones:contains(name) then return name end
        end
    end
    local function substring(list,room)
        for i=0,list:size()-1 do
local key=list:get(i)
if string.find(room,key,1,true) then return key end
        end
    end
    local function label(name)
        if name and getTextOrNull then return getTextOrNull('IGUI_'..name..'Key') end
    end
    function namer.getName(square)
        local building=square and square.getBuilding and square:getBuilding()
        if not building then return nil end
        local explicit=pickerMethods.getSquareBuildingName(square)
        if explicit then return explicit end
        local bedroom=building:containsRoom('bedroom')
        if bedroom and building:containsRoom('livingroom') and building:containsRoom('kitchen') then
return 'Residential'
        end
        local zone=pickerMethods.getSquareZombiesType(square)
        if namer.badZones:contains(zone) then zone=nil end
        if zone=='Prison' or zone=='Police' or zone=='Army' then return zone end
        for i=0,namer.bigBuildingRooms:size()-1 do
local name=namer.bigBuildingRooms:get(i)
if bedroom and name=='storageunit' then break end
if building:containsRoom(name) then return name end
        end
        if label(zone) then return zone end
        local room=square:getRoom()
        local def=room and room.getRoomDef and room:getRoomDef()
        if def then
local name=def:getName()
if namer.rooms:contains(name) then return name end
local part=substring(namer.roomSubstrings,name)
if part then return part end
if namer.restaurants:contains(name) then return name end
part=substring(namer.restaurantSubstrings,name)
if part then return part end
        end
        for _,name in ipairs({'TrailerPark','Ranch','Forest','DeepForest'}) do
if (bedroom or name=='Forest' or name=='DeepForest') and pickerMethods.squareHasZone(square,name) then
    return name
end
        end
    end
    function namer.nameKey(item,square)
        if not item or not square then return end
        item:setOrigin(square)
        local key=label(namer.getName(square))
        if key then
local display=item:getDisplayName()
item:setName((getText and getText(display) or display)..' - '..key)
        end
    end
    pickerMethods.KeyNamer=namer
    pickerMethods.keyNamerBuilding=namer.nameKey
    KeyNamer=namer
    ItemPickerJava=pickerMethods
end

-- Delegate script-owned properties through the catalog so all projections
-- see the same defaults, including missing optional strings.
local methods=api.itemMethods
function api.scriptMethods:getVehiclePartModels()
    local fields=self[16]
    local models=fields and fields.vehiclePartModels
    if models and not models.size then
        local list=ArrayList.new()
        for _,entry in ipairs(models) do list:add(entry) end
        fields.vehiclePartModels=list
        return list
    end
    return models
end
local function scriptGetter(name)
    return function(row)
        local definition=row:getScriptItem()
        if definition then return definition[name](definition) end
    end
end
for _,name in ipairs({
    'getStaticModelOn','getLuaCreate','getWithDrainable','getWithoutDrainable',
    'getVisionModifier','getHearingModifier','getStrainModifier','getConditionLowerChance',
    'getOnBreak','isVisualAid','getFireFuelRatio','getItemAfterCleaning','getDoubleClickRecipe',
    'getFabricType','getEatType','getPourType','getDigType','getWorldObjectSprite'
}) do
    methods[name]=scriptGetter(name)
end
methods.getClothingItemName=scriptGetter('getClothingItem')
if picker then
    local function replacement(row,key)
        local script=row:getScriptItem()
        if script and script[16] then return script[16][key] end
    end
    function methods:getItemReplacementPrimaryHand()
        return replacement(self,'replacePrimaryHand')
    end
    function methods:getItemReplacementSecondHand()
        return replacement(self,'replaceSecondHand')
    end
    function methods:getAlternateModelName()
        if self.visual and self.visual.alternate~='' then return self.visual.alternate end
    end
end
local scriptCount=scriptGetter('getCount')
function methods:getCount()
    if self.itemCount~=nil then return self.itemCount end
    return scriptCount(self)
end
function methods:setCount(n)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647)
    self.itemCount=n
end
function methods:setDisplayCategory(category)
    assert(category==nil or type(category)=='string')
    self[4]=category
end
function methods:setFavorite(value,sync)
    assert(type(value)=='boolean')
    self[9]=value
    if sync then self:checkSyncItemFields(true) end
end
function methods:setName(name)
    if self.explicitCustomName==nil then self.explicitCustomName=self[19]~=nil end
    self[19]=itemName(name)
end
function methods:isCustomName()
    if self.explicitCustomName~=nil then return self.explicitCustomName end
    return self[19]~=nil
end
function methods:setCustomName(value)
    assert(type(value)=='boolean')
    self.explicitCustomName=value
    self:getModData().customName=self[19] or self[3]
end

-- Each inventory event receives a detached item image. Snapshot setters affect
-- subsequent getters during the event, never authoritative capacity or saves.
local values=setmetatable({},{__mode='k'})
local function shoutItem(player)
    local first=player:getPrimaryHandItem()
    if values[first] and values[first].ShoutType then return first,'_primary' end
    local second=player:getSecondaryHandItem()
    if values[second] and values[second].ShoutType then return second,'_secondary' end
end
local function shoutType(player)
    local item,suffix=shoutItem(player)
    if item then return item:getShoutType()..suffix end
end
local function shoutModel(player)
    local item=shoutItem(player)
    if item then return item:getStaticModel() end
end
local function canSprint(player)
    local first=values[player:getPrimaryHandItem()]
    local second=values[player:getSecondaryHandItem()]
    if (first and first.EquippedNoSprint) or (second and second.EquippedNoSprint) then return false end
    local moodles=player:getMoodles()
    return not moodles or moodles:getMoodleLevel(MoodleType.ENDURANCE)<2
end
function api.bagOwner(player,organizing)
    trait[player]=organizing
    player.getShoutType=shoutType
    player.getShoutItemModel=shoutModel
    player.canSprint=canSprint
end
local function field(name,kind,readOnly)
    local getter=(kind=='boolean' and 'is' or 'get')..name
    local setter='set'..name
    local function get(row)
        return values[row][name]
    end
    local function set(row,value)
        if kind=='boolean' then
assert(type(value)=='boolean')
        elseif kind=='string' then
assert(value==nil or type(value)=='string')
        else
assert(type(value)=='number' and value==value and math.abs(value)<=3.4028234663852886e38)
if kind=='int' then
    assert(value%1==0 and value>=-2147483648 and value<=2147483647)
end
        end
        values[row][name]=value
    end
    return function(row)
        row[getter]=get
        if not readOnly then row[setter]=set end
    end
end
local partFields={
    field('MechanicType','int',true),field('ItemCapacity'),field('MaxCapacity','int'),
    field('ConditionAffectsCapacity','boolean',true),field('BrakeForce'),field('Durability'),
    field('ChanceToSpawnDamaged','int'),field('ConditionLowerNormal'),field('ConditionLowerOffroad'),
    field('WheelFriction'),field('SuspensionCompression'),field('SuspensionDamping'),field('EngineLoudness')
}
local colorFields={field('ColorRed'),field('ColorGreen'),field('ColorBlue')}
local equipmentFields={
    field('Trap','boolean',true),field('FishingLure','boolean',true),
    field('ProtectFromRainWhileEquipped','boolean',true),field('EquippedNoSprint','boolean',true),
    field('WorldObjectSprite',nil,true),field('AttachmentType','string'),
    field('RequiresEquippedBothHands','boolean',true),field('CanBandage','boolean',true),
    field('MetalValue'),field('BandagePower'),field('Alcoholic','boolean'),field('CustomWeight','boolean'),
    field('ShoutType',nil,true),field('ShoutMultiplier',nil,true)
}
local ordinary={}
local function modelData(row)
    local script=row:getScriptItem()
    return script and script[16] and script[16].indexedModels
end
local function selectModel(list,index)
    if list and index>=0 and index<list:size() then return list:get(index) end
end
if picker then
    local keys={'StaticModelsByIndex','WorldStaticModelsByIndex','IconsForTexture'}
    local scripts=ScriptManager.instance:getAllItems()
    local function scriptList(key)
        return function(script) return script[16].indexedModels[key] end
    end
    for i=0,scripts:size()-1 do
        local script=scripts:get(i)
        local data=script[16] and script[16].indexedModels
        if data then
for _,key in ipairs(keys) do
    if data[key] then
        local list=ArrayList.new()
        for _,entry in ipairs(data[key]) do list:add(entry) end
        data[key]=list
    end
    script['get'..key]=scriptList(key)
end
        end
    end
    local function indexMethods(key)
        methods['get'..key]=function(row)
if row[key]~=nil then return row[key] or nil end
local data=modelData(row)
if data then return data[key] end
        end
        methods['set'..key]=function(row,list)
assert(list==nil or type(list)=='table' and list.size and list.get)
row[key]=list or false
        end
    end
    for _,key in ipairs(keys) do indexMethods(key) end
    function methods:getModelIndex() return self.modelIndex or -1 end
    function methods:tryGetWorldStaticModelByIndex(index)
        return selectModel(self:getWorldStaticModelsByIndex(),index)
    end
    function methods:setModelIndex(index)
        assert(type(index)=='number' and index%1==0 and index>=-1 and index<=2147483647)
        if index==-1 then
local held,world=self:getStaticModelsByIndex(),self:getWorldStaticModelsByIndex()
local size=math.max(held and held:size() or 0,world and world:size() or 0)
if size>0 then index=ZombRand(size) end
        end
        self.modelIndex=index
    end
end
function ordinary:getStaticModel()
    if self:isActivated() then
        local active=self:getStaticModelOn()
        if active~=nil then return active end
    end
    local override=self:getModData().staticModel
    if override~=nil then return override end
    if picker then
        local selected=selectModel(self:getStaticModelsByIndex(),self:getModelIndex())
        if selected then return selected end
    end
    local defaults=values[self] or modelData(self)
    if defaults and defaults.StaticModel~=nil then return defaults.StaticModel end
    if self.book then return 'Book' end
end
function ordinary:setStaticModel(model)
    model=api.scriptKey(model,'ModelKey')
    assert(model==nil or type(model)=='string')
    self:getModData().staticModel=model
end
function ordinary:getWorldStaticItem()
    local mod=self:getModData()
    if mod.Flatpack=='true' then return 'Flatpack' end
    if mod.worldStaticModel~=nil then return mod.worldStaticModel end
    if picker then
        local selected=self:tryGetWorldStaticModelByIndex(self:getModelIndex())
        if selected then return selected end
    end
    local defaults=values[self] or modelData(self)
    if defaults then return defaults.WorldStaticModel end
end
function ordinary:setWorldStaticItem(model)
    assert(model==nil or type(model)=='string')
    self:getModData().worldStaticModel=model
end
ordinary.getWorldStaticModel=ordinary.getWorldStaticItem
function ordinary:setWorldStaticModel(model)
    self:setWorldStaticItem(api.scriptKey(model,'ModelKey'))
end
function ordinary:getStaticModelException()
    if self:hasTag(ItemTag.USE_WORLD_STATIC_MODEL) then return self:getWorldStaticModel() end
    return self:getStaticModel()
end
if picker then
    for _,name in ipairs({'getStaticModel','setStaticModel','getStaticModelException',
'getWorldStaticModel','setWorldStaticModel','getWorldStaticItem','setWorldStaticItem'}) do
        methods[name]=ordinary[name]
    end
end
function ordinary:getWeight() return values[self].Weight end
function ordinary:setWeight(weight)
    assert(type(weight)=='number' and math.abs(weight)<=3.4028234663852886e38)
    values[self].Weight=math.max(weight,0)
end
function ordinary:getActualWeightUnmodded()
    if self:getDisplayName()==self:getFullType() then return 0 end
    return math.max(self[8],0)
end
ordinary.getActualWeight=ordinary.getActualWeightUnmodded
function ordinary:setActualWeight(weight)
    assert(type(weight)=='number' and math.abs(weight)<=3.4028234663852886e38)
    self[8]=math.max(weight,0)
end
function api.normalDetails(row,metadata)
    values[row]=metadata
    if metadata.ColorRed~=nil then
        for _,install in ipairs(equipmentFields) do install(row) end
        if not row.fluid then
for name,func in pairs(ordinary) do row[name]=func end
        end
    end
    if metadata.MechanicType~=nil then
        for _,install in ipairs(partFields) do install(row) end
    end
    if metadata.ColorRed~=nil then
        for _,install in ipairs(colorFields) do install(row) end
    end
end

local function effective(self,actor)
    local limit=adjusted(self[14],actor and trait[actor] or 0)
    return math.min(limit,math.floor(50-self[8]))
end
local function contents(self)
    local total=0
    local equipped=self:isEquipped() or self:isFakeEquipped()
    local items=self:getInventory():getItems()
    for i=0,items:size()-1 do
        local child=items:get(i)
        local weight
        if equipped then weight=child:getEquippedWeight()
        else weight=child:getUnequippedWeight() end
        if weight==nil then return nil end
        total=total+weight
    end
    return total
end
local function category(self) return self.mainCategory or 'Container' end
local function submenu(self) return self.submenu end
local function blood(self) return self.backBlood/255 end
local function dirt(self) return self.backDirt/255 end
local function mark(self,level)
    if self.coversBack then
        assert(type(level)=='number' and level==level)
        self.backBlood=math.floor(255*math.max(0,math.min(1,level)))
    end
end
local function reduction(self,n)
    assert(type(n)=='number' and n%1==0)
    self[15]=math.min(100,math.max(0,n))
end
local function capacity(self,n)
    assert(type(n)=='number' and n%1==0 and n>=0 and n<=1000)
    self[14]=n
    self:getInventory().capacity=n
end
function api.bagDetails(row,label,coversBack,backBlood,backDirt)
    row.coversBack=coversBack
    row.submenu=label
    row.backBlood,row.backDirt=backBlood,backDirt
    row.getCategory=category
    row.getInventoryWeight=contents
    row.getClothingExtraSubmenu=submenu
    row.getEffectiveCapacity=effective
    row.getBloodLevel=blood
    row.getDirtiness=dirt
    row.setBloodLevel=mark
    row.setWeightReduction=reduction
    row.setCapacity=capacity
end
"#;

const DISTRIBUTIONS: &str = r#"
local picker=...
local methods,manager=ItemPickerJava,getScriptManager()
local bound=methods.getItemContainer
local function room(name)
    local view=picker.room(name)
    local kinds=view.kinds
    view.kinds=nil
    view.professionChance,view.professionChanceInt=0,0
    view.containers=picker.lazyMap(kinds,function(kind) return bound(name,kind,nil,false) end)
    return view
end
local rooms,resetRooms=picker.lazyMap(picker.roomNames,room)
local procedures,resetProcedures=picker.lazyMap(picker.procedures,picker.lookupProcedure)
local vehicles=picker.lazyMap({})
methods.rooms,methods.ProceduralDistributions,methods.VehicleDistributions=rooms,procedures,vehicles
function methods.getItemContainer(name,kind,procedure,junk)
    local room=name and rooms:get(name)
    if not room or not kind then return end
    local row=room.containers:get(kind)
    if row and row.procedural and procedure then
        local entries=row.proceduralItems
        for i=0,entries:size()-1 do
if entries:get(i).name==procedure then
    local selected=procedures:get(procedure)
    if selected and not junk then return selected end
    if selected and selected.junk then return selected.junk end
end
        end
    end
    if row and junk then return row.junk end
    return row
end
local originalShop=picker.shop
local function contains(name,kind)
    if not rooms:containsKey(name) then return false end
    return kind==nil or rooms:get(name).containers:containsKey(kind)
end
local function shop(name,kind)
    local room=rooms:get(name)
    if not room then return false end
    if room.isShop then return true end
    if not kind then return false end
    local dist=room.containers:get(kind) or room.containers:get('other') or room.containers:get('all')
    return dist~=nil and dist.isShop==true
end
local function integer(n)
    if type(n)~='number' or n~=n then return 0 end
    return (math.modf(math.max(-2147483648,math.min(2147483647,n))))
end
local function split(text)
    local rows=ArrayList.new()
    for part in (text:gsub(';+$','')..';'):gmatch('(.-);') do rows:add(part) end
    return rows
end
local function predicateRows(source)
    local rows=ArrayList.new()
    for _,p in ipairs(source or {}) do
        assert(rows:size()<8192,'procedural list is too large')
        local entry={name=p.name,min=integer(p.min),max=integer(p.max),weightChance=integer(p.weightChance)}
        for _,key in ipairs({'forceForItems','forceForZones','forceForTiles','forceForRooms'}) do
local names=p[key]
if names and names:find('%S') then entry[key]=split(names) end
        end
        rows:add(entry)
    end
    return rows
end
local function extract(source,depth,seen)
    assert(type(source)=='table' and depth<=16,'invalid distribution')
    local row={isShop=source.isShop==true,procedural=source.procedural==true,items={},
        defaultInventoryLoot=true,rolls=0,fillRand=0,maxMap=0,stashChance=0}
    if source.procedural~=nil then
        row.proceduralItems=predicateRows(source.procList)
        return row
    end
    for _,key in ipairs({'rolls','fillRand','maxMap','stashChance'}) do row[key]=integer(source[key]) end
    for _,key in ipairs({'ignoreZombieDensity','cookFood','canBurn','isTrash','isWorn','isRotten',
        'onlyOne','noAutoAge'}) do row[key]=source[key]==true end
    row.defaultInventoryLoot=source.defaultInventoryLoot~=false
    if source.junk then row.junk=extract(source.junk,depth+1,seen) end
    if source.bags then row.bags=extract(source.bags,depth+1,seen) end
    local items=source.items or {}
    for i=1,#items-1,2 do
        local name,chance=items[i],items[i+1]
        if type(name)=='string' and type(chance)=='number' and math.abs(chance)<=3.4028234663852886e38 then
local script=manager:FindItem(name)
if script and not script:getObsolete() or not script and InventoryItemFactory.getItem(name,true) then
    if script then seen[script]=true end
    row.items[#row.items+1]={itemName=name,chance=picker.weight(chance,1)}
end
        end
    end
    return row
end
local function newRoom()
    return {containers=HashMap.new(),fillRand=0,isShop=false,professionChance=0,professionChanceInt=0}
end
-- Reduce the backing arrays before publishing the new distributions.
-- Extraction has already bounded the nesting of junk and bag tables.
local function compactContainer(v)
    if v.proceduralItems then v.proceduralItems:trimToSize() end
    if v.junk then compactContainer(v.junk) end
    if v.bags then compactContainer(v.bags) end
end
local function compactRoom(room)
    local it=room.containers:values():iterator()
    while it:hasNext() do compactContainer(it:next()) end
    room.containers:trimToSize()
end
local function compactVehicle(row)
    if row.normal then compactRoom(row.normal) end
    for i=0,row.specific:size()-1 do compactRoom(row.specific:get(i)) end
    row.specific:trimToSize()
end
local function parseRooms(data,seen)
    local rooms,bags={},{}
    for name,value in pairs(data) do
        if type(name)=='string' and type(value)=='table' then
if value.rolls~=nil then bags[name]=extract(value,1,seen)
else
    local room=newRoom()
    for key,desc in pairs(value) do
        if type(desc)=='number' then room.fillRand=integer(desc)
        elseif key=='isShop' then room.isShop=desc==true
        elseif key=='vehicles' then room.vehicles=split(key)
        elseif type(desc)=='string' then room[key]=desc
        elseif type(desc)=='table' and (desc.procedural~=nil
            or key~='' and desc.rolls~=nil and desc.items~=nil) then
            room.containers:put(key,extract(desc,1,seen))
        end
    end
    compactRoom(room)
    rooms[name]=room
end
        end
    end
    return rooms,bags
end
local function parseVehicles(data,seen)
    local rows={}
    local function vehicleRoom(dist,specific)
        local room=newRoom()
        for kind,source in pairs(dist) do
if kind=='specificId' then
    if specific then room.specificId=source end
else room.containers:put(kind,extract(source,1,seen)) end
        end
        return room
    end
    for name,entry in pairs(data and data[1] or {}) do
        if type(name)=='string' and type(entry)=='table' and type(entry.Normal)=='table' then
local row={normal=vehicleRoom(entry.Normal,false),specific=ArrayList.new()}
for _,source in ipairs(entry.Specific or {}) do row.specific:add(vehicleRoom(source,true)) end
compactVehicle(row)
rows[name]=row
        end
    end
    return rows
end
local function publish(view,data)
    view:clear()
    for key,row in pairs(data) do view:put(key,row) end
end
-- Build every replacement before exposing it. This only affects detached
-- rolls, and every item still has to resolve through the signed factory.
function methods.Parse()
    local seen={}
    local newRooms,newBags,newProcedures,noFill
    if SuburbsDistributions then newRooms,newBags=parseRooms(SuburbsDistributions,seen) end
    local newVehicles=parseVehicles(VehicleDistributions,seen)
    if ProceduralDistributions and ProceduralDistributions.list then
        newProcedures={}
        for name,source in pairs(ProceduralDistributions.list) do
if type(name)=='string' then newProcedures[name]=extract(source,1,seen) end
        end
    end
    if NoContainerFillRooms then
        noFill={}
        for name in pairs(NoContainerFillRooms) do noFill[#noFill+1]=tostring(name) end
    end
    if newRooms then
        publish(rooms,newRooms)
        publish(methods.containers,newBags)
        picker.shop=shop
    else
        resetRooms()
        picker.resetBags()
        picker.shop=originalShop
    end
    methods.NoContainerFillRooms:clear()
    for _,name in ipairs(noFill or picker.excludedRooms) do methods.NoContainerFillRooms:add(name) end
    publish(vehicles,newVehicles)
    if newProcedures then publish(procedures,newProcedures) else resetProcedures() end
    for script in pairs(seen) do script:setCanSpawnAsLoot(true) end
end
picker.contains=contains
"#;

const OVERLAYS: &str = r#"
local api,picker=...
local overlays,extra,reverse,base={},{},{},true
local function list(name)
    local rows=reverse[name]
    if not rows then
        rows=ArrayList.new()
        local bound=base and picker.underlay(name)
        if bound then for _,key in ipairs(bound) do rows:add(key) end end
        reverse[name]=rows
    end
    return rows
end
local function remember(image,key)
    if image then
        local rows=list(image)
        if not rows:contains(key) then rows:add(key) end
    end
end
local function clean(name)
    if name and name:find('%S') and name:lower()~='none' then return name end
end
function overlays:addOverlays(map)
    local version=map.VERSION or -1
    assert(version==-1 or version==1,'unknown overlay map format')
    for key,entries in pairs(map) do
        if key~='VERSION' then
local records={}
local function add(room,tiles)
    assert(#records<8192 and type(tiles)=='table' and type(room)=='string')
    local many,few=tiles[1],tiles[2]
    if version==1 then
        many,few=clean(many),clean(few)
        remember(few,key)
        remember(many,key)
    end
    records[#records+1]={room:lower(),many,few}
end
if version==1 then
    for _,record in ipairs(entries) do add(record.name,record.tiles) end
else
    for room,tiles in pairs(entries) do add(room,tiles) end
end
extra[key]=records
        end
    end
end
function overlays:Reset() extra,reverse,base={},{},false end
local function spriteName(obj)
    local sprite=obj and obj.getSprite and obj:getSprite()
    return sprite and (sprite.getName and sprite:getName() or sprite.name)
end
function overlays:hasOverlays(obj)
    local name=spriteName(obj)
    return name~=nil and (extra[name]~=nil or base and picker.hasOverlay(name))
end
function overlays:getUnderlyingSpriteNames(name)
    local rows=list(name)
    if not rows:isEmpty() then return rows end
end
local function draw(records,room,x,y,z,count)
    local function selectRoom(name)
        local found={}
        for _,row in ipairs(records) do
if row[1]==name then found[#found+1]=row end
        end
        if #found>0 then return found[picker.locationRoll(x,y,z,#found)] end
    end
    local row=selectRoom(room:lower()) or selectRoom('other')
    if row then return count<7 and row[3] or row[2] end
end
function overlays:updateContainerOverlaySprite(obj)
    if not obj or not obj.getSquare or not obj.setOverlaySprite then return end
    local kind=obj.getObjectName and obj:getObjectName()
    if kind=='Stove' or kind=='IsoStove' or kind=='FeedingTrough' or kind=='IsoFeedingTrough' then return end
    local sq=obj:getSquare()
    if not sq then return end
    local container=obj.getContainer and obj:getContainer()
    local sprite=spriteName(obj)
    local image
    if sprite and container and not container:isEmpty() then
        local room=sq:getRoom()
        local name=room and room:getName() or 'other'
        local x,y,z=sq:getX(),sq:getY(),sq:getZ()
        local count=container:getItems():size()
        if extra[sprite] then image=draw(extra[sprite],name,x,y,z,count)
        elseif base then image=picker.overlay(sprite,name,x,y,z,count) end
    end
    obj:setOverlaySprite(image,false)
end
ContainerOverlays={instance=overlays}
local function overlayDone(self) return self.overlayDone==true end
local function setOverlayDone(self,done) self.overlayDone=done==true end
function api.installOverlayFlags(sq)
    sq.isOverlayDone,sq.setOverlayDone=overlayDone,setOverlayDone
end
function ItemPickerJava.updateOverlaySprite(obj)
    overlays:updateContainerOverlaySprite(obj)
end
local filling=setmetatable({},{__mode='k'})
local function process(sq)
    local objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        local inv=obj and obj.getContainer and obj:getContainer()
        -- Committed containers are published by the host. Never reroll
        -- them, or authorize exploration from a script-owned table.
        if inv and api.isScratchContainer(inv) and not inv:isExplored() then
ItemPickerJava.fillContainer(inv,nil)
inv:setExplored(true)
        end
        overlays:updateContainerOverlaySprite(obj)
    end
    sq:setOverlayDone(true)
end
function ItemPickerJava.doOverlaySprite(sq)
    if not sq or filling[sq] or not sq:getRoom() then return end
    if not sq.isOverlayDone then api.installOverlayFlags(sq) end
    if sq:isOverlayDone() then return end
    filling[sq]=true
    process(sq)
    filling[sq]=nil
end
function ItemPickerJava.getLootDebugString(obj)
    local opts=DebugOptions and DebugOptions.instance
    local flag=opts and opts.uiShowContextMenuReportOptions
    if not flag or not flag:getValue() or not obj then return end
    local inv,square=obj:getContainer(),obj:getSquare()
    local space=square and square:getRoom()
    local def=space and space.getRoomDef and space:getRoomDef()
    if not inv or not def then return end
    local name,kind=def:getName(),inv:getType()
    if not kind then return end
    if not picker.contains(name) then return 'No loot distro for '..name end
    if picker.contains(name,kind) then return end
    local suffix=kind..' in '..name
    if picker.allowsGeneric(kind) and picker.contains(name,'other') then
        return "'other' container distro used for "..suffix
    end
    if picker.contains(name,'all') then return "'all' container distro used for "..suffix end
    if picker.contains('all',kind) then return "'all' roomdef distro used for "..suffix end
    return 'No loot distro for '..suffix
end
"#;

pub(super) fn refresh_picker(api: &Table, world: &WorldHost<'_>) -> mlua::Result<()> {
    if let Some(picker) = &world.pack.picker {
        api.raw_set("lootTimeMultiplier", picker.current_multiplier(world.clock.age_seconds()))?;
    }
    Ok(())
}

const ANIMAL_TRACKS: &str = r#"
local api,float=...
local bound=setmetatable({},{__mode='k'})
local methods={}
local mt={__index=methods,__metatable=false}
local function newTrack()
    local value=setmetatable({x=0,y=0,addedTime=0,addedToWorld=false,minSkill=0},mt)
    bound[value]=true
    return value
end
AnimalTracks={new=newTrack}
local function int(v)
    assert(type(v)=='number' and v%1==0 and v>=-2147483648 and v<=2147483647,'invalid track number')
    return v
end
local function truncate(v) return v<0 and math.ceil(v) or math.floor(v) end
local function time() return getGameTime():getCalender():getTimeInMillis() end
local function minutes(track) return math.floor(float(truncate((time()-track.addedTime)/60000))) end
local function label(key) return getText and getText(key) or key end
function AnimalTracks.getTrackStr(key) return label('IGUI_AnimalTracks_'..key) end
function methods:getTrackType() return self.trackType end
function methods:getAnimalType() return self.animalType end
function methods:getDir() return self.dir end
function methods:getMinSkill() return self.minSkill end
function methods:getItem() return self.item end
function methods:setItem(item)
    assert(item==nil or api.editablePreview(item),'expected a detached item')
    self.item=item
end
function methods:getTrackAge(chr) return tostring(minutes(self))..' mins ago' end
function methods:getTrackHours() return truncate(minutes(self)/60) end
function methods:getTrackAgeDays() return truncate(minutes(self)/1440) end
function methods:getTimestamp() return 'Fresh' end
function methods:isAddedToWorld() return self.addedToWorld end
function methods:setAddedToWorld(v) assert(type(v)=='boolean') self.addedToWorld=v end
function methods:getSquare() return getCell():getGridSquare(self.x,self.y,0) end
function methods:getFreshnessString(level)
    local hours=self:getTrackHours()
    local token
    if level>6 then
        token=hours<12 and '12Hours' or hours<24 and '24Hours' or hours<48 and '2Days'
or hours<72 and '3Days' or hours<96 and '4Days' or '5Days'
    elseif hours<24 then token=level>3 and 'VeryRecent' or 'Recent'
    elseif hours<48 and level>3 then token='Recent'
    elseif hours<72 then token='SomeDays'
    else token='Old' end
    return label('IGUI_AnimalTracks_Time_'..token)
end
local function readFlag(input)
    local v=input:get()
    assert(v==0 or v==1,'invalid track flag')
    return v==1
end
local function readName(input)
    assert(input:getShort(input:position())>=0,'invalid track label')
    return GameWindow.ReadString(input)
end
local function read(input)
    local track=newTrack()
    track.animalType=readName(input)
    track.trackType=readName(input)
    track.x,track.y=input:getInt(),input:getInt()
    if readFlag(input) then
        local dir=input:getInt()
        assert(dir>=0 and dir<8,'invalid track direction')
        track.dir=IsoDirections.fromIndex(dir)
    end
    track.addedTime=input:getLong()
    track.addedToWorld=readFlag(input)
    return track
end
local function save(track,out)
    assert(bound[track] and type(track.addedToWorld)=='boolean','invalid track')
    local dir=track.dir and track.dir:ordinal()
    if dir then assert(dir>=0 and dir<8 and IsoDirections.fromIndex(dir)==track.dir,'invalid track direction') end
    GameWindow.WriteString(out,track.animalType)
    GameWindow.WriteString(out,track.trackType)
    out:putInt(int(track.x)) out:putInt(int(track.y))
    out:put(dir and 1 or 0)
    if dir then out:putInt(dir) end
    out:putLong(track.addedTime) out:put(track.addedToWorld and 1 or 0)
end
api.writeAnimalTracks,api.readAnimalTracks=save,read
methods.save=save
function methods:load(source,version)
    assert(bound[self],'invalid track')
    local input=api.bufferCursor(source)
    local t=read(input)
    self.animalType,self.trackType,self.dir=t.animalType,t.trackType,t.dir
    self.x,self.y,self.addedTime,self.addedToWorld=t.x,t.y,t.addedTime,t.addedToWorld
    source:position(input:position())
end
function api.itemMethods:getAnimalTracks() return self.animalTracks end
function api.itemMethods:setAnimalTracks(t)
    assert(api.editablePreview(self) and (t==nil or bound[t]),'expected a detached track')
    self.animalTracks=t
end
-- Track profiles are copied from this VM's script declarations. They do
-- not enumerate the host's wildlife worker, update a live actor or send
-- map/debug packets. A missing declaration is never a positive match.
local definitions=AnimalTracksDefinitions or {}
AnimalTracksDefinitions=definitions
local types={}
local function trim(v) return tostring(v):match('^%s*(.-)%s*$') end
local function number(v) return int(truncate(float(assert(tonumber(trim(v)),'invalid track option')))) end
local function record(source)
    local values={}
    for name,v in pairs(source or {}) do values[tostring(name):lower()]=v end
    return values
end
function types.new(parent)
    return setmetatable({needDir=false,chanceToFindTrack=0,minSkill=0,chanceToSpawn=0},
        {__index=types,__metatable=false})
end
function types:loadSprites(source)
    local result=HashMap.new()
    for key,sprite in pairs(source) do result:put(IsoDirections.fromString(trim(key)),trim(sprite)) end
    self.sprites=result
end
definitions.AnimalTracksType=types
function definitions.new()
    return setmetatable({skillToIdentify=0,chanceToFindTrack=0,tracks=HashMap.new(),trackChance=HashMap.new()},
        {__index=definitions,__metatable=false})
end
function definitions:loadTrackChance(source)
    local rows=HashMap.new()
    for name,chance in pairs(source) do rows:put(trim(name),number(chance)) end
    self.trackChance=rows
end
function definitions:loadTracks(source)
    local rows=HashMap.new()
    for name,spec in pairs(source) do
        local v=record(spec)
        local t=types.new(self)
        t.type=tostring(name)
        for _,field in ipairs({'name','sprite','actionType','item'}) do
local value=v[field:lower()]
if value~=nil then t[field]=trim(value) end
        end
        t.chanceToFindTrack=number(v.chancetofindtrack or 0)
        t.minSkill=number(v.minskill or 0)
        t.chanceToSpawn=number(v.chancetospawn or 0)
        t.needDir=trim(v.needdir):lower()=='true'
        if v.sprites then t:loadSprites(v.sprites) end
        rows:put(t.type,t)
    end
    self.tracks=rows
end
local catalogSource
function definitions.loadTracksDefinitions()
    local source=AnimalTracksDefinitions and AnimalTracksDefinitions.animallist
    local result=HashMap.new()
    for name,entry in pairs(source or {}) do
        local v=record(entry)
        local def=definitions.new()
        def.type=tostring(name)
        def.skillToIdentify=number(v.skilltoidentify or 0)
        def.chanceToFindTrack=number(v.chancetofindtrack or 0)
        if v.tracktype then def.trackType=trim(v.tracktype) end
        if v.trackchance then def:loadTrackChance(v.trackchance) end
        if v.tracks then def:loadTracks(v.tracks) end
        result:put(def.type,def)
    end
    catalogSource,definitions.tracksDefinitions=source,result
end
function definitions.getTracksDefinition()
    if not definitions.tracksDefinitions or catalogSource~=(AnimalTracksDefinitions and AnimalTracksDefinitions.animallist) then
        definitions.loadTracksDefinitions()
    end
    return definitions.tracksDefinitions
end
function definitions.getTrackType(name,kind)
    local def=definitions.getTracksDefinition():get(name)
    if def then return def.tracks:get(kind) end
end
local function oneIn(n) return n<=1 or ZombRand(int(n))==0 end
function definitions.getRandomTrack(name,action)
    local option=getSandboxOptions():getOptionByName('AnimalTrackChance')
    local setting=option and option:getValue()
    if not setting or setting==1 then return end
    local def=definitions.getTracksDefinition():get(name)
    if not def then return end
    local probability=def.trackChance:get(action)
    local mod=({[2]=500,[3]=300,[4]=150,[5]=50})[setting] or 15
    if not probability or probability<0 or not oneIn(probability*mod) then return end
    local list,total={},0
    local it=def.tracks:values():iterator()
    while it:hasNext() do
        local t=it:next()
        if t.actionType and t.actionType:lower()==action:lower() then
assert(t.chanceToSpawn>=0,'invalid track chance')
total=int(total+t.chanceToSpawn)
list[#list+1]=t
        end
    end
    local draw=total>0 and ZombRand(total) or 0
    for _,t in ipairs(list) do
        if t.chanceToSpawn>=draw then return t end
        draw=draw-t.chanceToSpawn
    end
end
function methods:getTrackItem()
    local t=definitions.getTrackType(self.animalType,self.trackType)
    if t then return t.item end
end
function methods:getTrackSprite()
    local t=definitions.getTrackType(self.animalType,self.trackType)
    if not t then return end
    if t.sprites and self.dir then return t.sprites:get(self.dir) end
    if t.sprite and t.sprite~='' then return t.sprite end
end
function methods:isItem() local name=self:getTrackItem() return name~=nil and name~='' end
function methods:addTrackingExp(character,success)
    if not api.isPreviewActor(character) or not character.getXp then return end
    local xp=character:getXp()
    if not xp or not xp.AddXP or not Perks.Tracking then return end
    if success then xp:AddXP(Perks.Tracking,ZombRandFloat(7,15))
    elseif oneIn(10) then xp:AddXP(Perks.Tracking,ZombRandFloat(2,4)) end
end
function methods:canFindTrack(character)
    if self.addedToWorld then return true end
    local square=character and character:getCurrentSquare()
    if not square or not square.DistToProper or not Perks.Tracking then return false end
    local def=definitions.getTracksDefinition():get(self.animalType)
    local t=def and def.tracks:get(self.trackType)
    local skill=character:getPerkLevel(Perks.Tracking)
    if not t or skill<t.minSkill then return false end
    local chance=float(float(def.chanceToFindTrack+t.chanceToFindTrack)/float((skill+1)/float(0.7)))
    local distance=float(square:DistToProper(self.x,self.y))
    if distance<20 then
        distance=float(float(20-distance)/20)
        chance=float(chance/float(distance+2))
    end
    if distance<4 then chance=float(chance/20) end
    local success=oneIn(truncate(chance))
    self:addTrackingExp(character,success)
    return success
end
-- Keep only tracks created in this script VM. Search is bounded by
-- the same 256-square cell and 8-square chunk ordering as the catalog.
local private,registered={},setmetatable({},{__mode='k'})
local function enroll(track)
    assert(bound[track],'invalid track')
    if registered[track] then return end
    assert(#private<4096,'track limit')
    private[#private+1]=track
    registered[track]=#private
end
function api.keepAnimalTracks(rows)
    assert(#private+rows:size()<=4096,'track limit')
    for i=0,rows:size()-1 do enroll(rows:get(i)) end
end
function api.forgetAnimalTrack(track)
    local pos=registered[track]
    if pos then
        table.remove(private,pos)
        registered[track]=nil
        for i=pos,#private do registered[private[i]]=i end
    end
end
local function make(animal,x,y,t,offset)
    local track=newTrack()
    track.animalType,track.trackType=animal.migrationGroup,t.type
    if t.needDir then
        local d=animal.forwardDirection
        track.dir=IsoDirections.fromAngle(d.x,d.y)
    end
    track.x,track.y,track.addedTime=int(x),int(y),time()-offset
    enroll(track)
    return track
end
function AnimalTracks.addAnimalTrack(animal,t)
    local x,y=truncate(animal.x),truncate(animal.y)
    return make(animal,x+ZombRand(4)-2,y+ZombRand(4)-2,t,0)
end
function AnimalTracks.addAnimalTrackAtPos(animal,x,y,t,timeMinus)
    return make(animal,x,y,t,timeMinus)
end
local function chunk(t) return math.floor(t.x/8)%32+32*(math.floor(t.y/8)%32) end
function AnimalTracks.getNearestTracks(x,y,radius)
    local sq=getCell():getGridSquare(int(x),int(y),0)
    if not sq or not sq.DistToProper then return nil end
    local found={}
    local cx,cy=math.floor(x/256),math.floor(y/256)
    for _,t in ipairs(private) do
        if math.floor(t.x/256)==cx and math.floor(t.y/256)==cy and sq:DistToProper(t.x,t.y)<=radius then
found[#found+1]=t
        end
    end
    table.sort(found,function(a,b)
        local ac,bc=chunk(a),chunk(b)
        if ac==bc then return registered[a]<registered[b] end
        return ac<bc
    end)
    local result=ArrayList.new()
    for _,v in ipairs(found) do result:add(v) end
    return result
end
function AnimalTracks.getAndFindNearestTracks(actor)
    if not Perks.Tracking then return nil end
    local tracks=AnimalTracks.getNearestTracks(truncate(actor:getX()),truncate(actor:getY()),
        20+actor:getPerkLevel(Perks.Tracking)*2)
    if not tracks then return nil end
    for i=0,tracks:size()-1 do
        local track=tracks:get(i)
        if track:canFindTrack(actor) then
if track:isItem() then track:addItemToWorld() else track:addToWorld() end
        end
    end
    return tracks
end
function methods:addItemToWorld()
    if self.addedToWorld then return self:getItem() end
    self.addedToWorld=true
    local square=self:getSquare()
    local kind=self:getTrackItem()
    if not square or not api.isDropSquare(square) or not kind or kind=='' then return nil end
    local item=InventoryItemFactory.CreateItem(kind)
    if not item or not api.canUnloadResource(square,item) then return nil end
    local placed=square:AddWorldInventoryItem(item,ZombRandFloat(0,0.5),ZombRandFloat(0,0.5),0)
    if placed~=item then return nil end
    self:setItem(item)
    item:setAnimalTracks(self)
    return item
end
local objects=setmetatable({},{__mode='k'})
local function objectName() return 'IsoAnimalTrack' end
local function recordOf(obj) return objects[obj] or nil end
function api.isAnimalTrack(obj) return objects[obj]~=nil end
local function markTrack(self,player)
    assert(api.isAnimalTrack(self),'unknown animal track object')
    self:setOutlineHighlight(player.playerIndex,true)
    self:setHighlighted(true,false)
    -- Outline and highlight colors have no backing store on dedicated servers.
    self:setOutlineHighlight(true)
end
local function clearTrack(self,player)
    assert(api.isAnimalTrack(self),'unknown animal track object')
    self:setOutlineHighlight(player.playerIndex,false)
end
IsoAnimalTrack={}
function IsoAnimalTrack.new(square,sprite,track)
    local obj
    if sprite~=nil then
        assert(api.isDropSquare(square) and bound[track] and type(sprite)=='string','invalid detached track')
        obj=IsoObject.new(square,sprite)
        obj.spriteName=sprite
    else obj=IsoObject.new(square) end
    obj.getObjectName,obj.getAnimalTracks=objectName,recordOf
    obj.glow,obj.stopGlow=markTrack,clearTrack
    objects[obj]=track or false
    if sprite~=nil then
        square:AddSpecialObject(obj)
        if not square:getSpecialObjects():contains(obj) then return nil end
    end
    return obj
end
local function writeTrackObject(obj,out)
    save(assert(objects[obj],'missing animal track payload'),out)
end
local function stageTrackObject(obj,input)
    local payload=read(input)
    return function() objects[obj]=payload end
end
api.registerObjectStream(39,IsoAnimalTrack.new,api.isAnimalTrack,writeTrackObject,stageTrackObject)
function methods:getIsoAnimalTrack()
    local square=self:getSquare()
    if square then return square:findSpecialObject(api.isAnimalTrack) end
end
function methods:getAllIsoTracks()
    local sq=self:getSquare()
    if not sq then return nil end
    local list=ArrayList.new()
    local x,y=int(self.x),int(self.y)
    for i=x-5,x+5 do
        for j=y-5,y+5 do
local other=getCell():getGridSquare(i,j,sq:getZ())
if other then list:add(other:getAnimalTrack()) end
        end
    end
    return list
end
function methods:addToWorld()
    if self.addedToWorld then return self:getAllIsoTracks() end
    self.addedToWorld=true
    local result=ArrayList.new()
    local sprite=self:getTrackSprite()
    if not sprite then return result end
    local x,y=int(self.x),int(self.y)
    local d,dx,dy=self.dir,0,0
    if d then
        if d==IsoDirections.NE or d==IsoDirections.SE then dx,dy=2,4
        elseif d==IsoDirections.NW or d==IsoDirections.SW then dx,dy=4,2
        else dx,dy=1,5 end
    end
    for i=x-dx,x+dx do
        for j=y-dy,y+dy do
local sq=getCell():getGridSquare(i,j,0)
if sq and api.isDropSquare(sq) and (result:isEmpty() or oneIn(6)) then
    local entry=IsoAnimalTrack.new(sq,sprite,self)
    if entry then result:add(entry) end
end
        end
    end
    return result
end
"#;

const ANIMAL_FIELDS: &str = r#"
local api,float,profiles,breedRows=...
local allele,gene,animal={},{},{}
local valueMT={__index=allele,__metatable=false}
local geneMT={__index=gene,__metatable=false}
local attached=setmetatable({},{__mode='k'})
local loose=setmetatable({},{__mode='k'})
function api.looseAnimal(a) return loose[a]==true end
local function boolean(v) assert(type(v)=='boolean'); return v end
local function optional(v) assert(v==nil or type(v)=='string'); return v end
local function value(source)
    local row={dominant=true,used=false,currentValue=0,trueRatioValue=0}
    if source then
        row.name=source.name
        row.dominant,row.used=source.dominant,source.used
        row.currentValue,row.trueRatioValue=source.currentValue,source.trueRatioValue
        row.geneticDisorder=source.geneticDisorder
    end
    return setmetatable(row,valueMT)
end
AnimalAllele={new=value}
function allele:getName() return self.name end
function allele:getCurrentValue() return self.currentValue end
function allele:setCurrentValue(n) self.currentValue=float(n) end
function allele:getTrueRatioValue() return self.trueRatioValue end
function allele:setTrueRatioValue(n) self.trueRatioValue=float(n) end
function allele:isDominant() return self.dominant end
function allele:setDominant(b) self.dominant=boolean(b) end
function allele:isUsed() return self.used end
function allele:setUsed(b) self.used=boolean(b) end
function allele:getGeneticDisorder() return self.geneticDisorder end
function allele:setGeneticDisorder(s) self.geneticDisorder=optional(s) end
function allele:save(out,debugSave)
    GameWindow.WriteString(out,self.name)
    out:putFloat(float(self.currentValue))
    out:putFloat(float(self.trueRatioValue))
    out:putBoolean(self.dominant)
    GameWindow.WriteString(out,self.geneticDisorder)
end
local function readValue(input)
    local row=value()
    row.name=GameWindow.ReadString(input)
    row.currentValue=float(input:getFloat())
    row.trueRatioValue=float(input:getFloat())
    row.dominant=input:getBoolean()
    row.geneticDisorder=GameWindow.ReadString(input)
    return row
end
function allele:load(source,version,debugSave)
    local input=api.bufferCursor(source)
    local row=readValue(input)
    source:position(input:position())
    self.name,self.dominant,self.geneticDisorder=row.name,row.dominant,row.geneticDisorder
    self.currentValue,self.trueRatioValue=row.currentValue,row.trueRatioValue
end
local function pair(source)
    local row={id=ZombRand(1000000)}
    if source then
        row.id,row.name=source.id,source.name
        row.allele1,row.allele2=value(source.allele1),value(source.allele2)
    end
    return setmetatable(row,geneMT)
end
AnimalGene={new=pair}
function gene:getName() return self.name end
function gene:getAllele1() return self.allele1 end
function gene:getAllele2() return self.allele2 end
function gene:getUsedGene() return self.allele1.used and self.allele1 or self.allele2 end
function gene:initUsedGene()
    local first,second=self.allele1,self.allele2
    local takeFirst=first.dominant
    if first.dominant==second.dominant then takeFirst=ZombRand(2)==0 end
    if takeFirst then first.used=true else second.used=true end
end
function gene:save(out,debugSave)
    assert(self.allele1 and self.allele2,'missing animal data')
    out:putInt(self.id)
    GameWindow.WriteString(out,self.name)
    self.allele1:save(out,debugSave)
    self.allele2:save(out,debugSave)
end
function gene:load(source,version,debugSave)
    local input=api.bufferCursor(source)
    local id=input:getInt()
    local name=GameWindow.ReadString(input)
    local first,second=readValue(input),readValue(input)
    source:position(input:position())
    self.id,self.name,self.allele1,self.allele2=id,name,first,second
end
function animal:getFullGenome() return self.fullGenome end
function animal:getFullGenomeList()
    local result,iter=ArrayList.new(),self.fullGenome:values():iterator()
    while iter:hasNext() do result:add(iter:next()) end
    return result
end
function animal:copyGenome(source)
    -- Materialize first because callers can pass the current values view.
    local nextMap,iter=HashMap.new(),source:iterator()
    while iter:hasNext() do
        local copy=pair(iter:next())
        nextMap:put(copy.name,copy)
    end
    self.fullGenome:clear()
    self.fullGenome:putAll(nextMap)
end
function animal:getUsedGene(name)
    local entry=self.fullGenome:get(string.lower(name))
    return entry and entry:getUsedGene()
end
function animal:getGeneticDisorder() return self.geneticDisorder end
function animal:hasGeneticDisorder(key) return self.geneticDisorder:contains(key) end
function animal:copyGeneticDisorder(source)
    local copy,iter=ArrayList.new(),source:iterator()
    while iter:hasNext() do copy:add(iter:next()) end
    self.geneticDisorder:clear()
    self.geneticDisorder:addAll(copy)
end
local function collectFlags(owner)
    local flags=owner:getGeneticDisorder()
    local iter=owner:getFullGenome():values():iterator()
    while iter:hasNext() do
        local field=iter:next()
        local id=field.allele1.geneticDisorder
        if id and id~='' and field.allele2.geneticDisorder==id and not flags:contains(id) then
flags:add(id)
        end
    end
end
AnimalGene.checkGeneticDisorder=collectFlags
-- These declarations belong to the script environment. Ratios and
-- overrides are loaded into a fresh registry before replacing the old one.
local genome=AnimalGenomeDefinitions or {}
AnimalGenomeDefinitions=genome
do
    local source
    local defaults={}
    local function scalar(n) return float(assert(tonumber(n),'invalid animal trait value')) end
    local function entries(map,fn)
        if not map then return end
        local it=map:entrySet():iterator()
        while it:hasNext() do
local row=it:next()
fn(row:getKey(),row:getValue())
        end
    end
    function genome.new()
        return setmetatable({minValue=float(0.2),maxValue=float(0.6),currentValue=0,forcedValues=false},
{__index=defaults,__metatable=false})
    end
    function defaults:loadRatio(input)
        local rows=HashMap.new()
        for key,ratio in pairs(input) do rows:put(tostring(key):lower(),scalar(ratio)) end
        self.ratios=rows
    end
    function genome.loadGenomeDefinition()
        local records,labels=HashMap.new(),ArrayList.new()
        local input=AnimalGenomeDefinitions or {}
        for name,row in pairs(input.genes or {}) do
local spec=genome.new()
spec.name=tostring(name):lower()
for field,v in pairs(row) do
    local k=tostring(field):lower()
    if k=='minvalue' then spec.minValue=scalar(v)
    elseif k=='maxvalue' then spec.maxValue=scalar(v)
    elseif k=='forcedvalues' then spec.forcedValues=tostring(v):lower()=='true'
    elseif k=='ratio' then spec:loadRatio(v) end
end
records:put(spec.name,spec)
        end
        for key in pairs(input.geneticDisorder or {}) do
local label=tostring(key):lower()
if not labels:contains(label) then labels:add(label) end
        end
        source,genome.fullGenomeDef,genome.geneticDisorder=input.genes,records,labels
    end
    local function all()
        if not genome.fullGenomeDef or source~=(AnimalGenomeDefinitions and AnimalGenomeDefinitions.genes) then
genome.loadGenomeDefinition()
        end
        return genome.fullGenomeDef
    end
    function genome.getGeneticDisorderList() all() return genome.geneticDisorder end
    function AnimalGene.doMutation(v)
        local n=v.currentValue
        if ZombRand(100)<=10 then n=float(n+(ZombRand(2)==0 and float(0.05) or float(-0.05))) end
        if ZombRand(100)<=5 then n=float(n+float(0.2)) end
        if ZombRand(100)<=5 then v.dominant=not v.dominant end
        if (not v.geneticDisorder or v.geneticDisorder=='') and ZombRand(100)<=2 then
local labels=genome.getGeneticDisorderList()
if labels:size()>0 then v.geneticDisorder=labels:get(ZombRand(labels:size())) end
        end
        if ZombRand(100)<=2 then v.geneticDisorder=nil end
        v.currentValue=math.max(float(0.05),n)
    end
    local function initial(name,forced,n,locked)
        local v=value()
        n=math.max(0,float(n))
        if not forced then
if not locked and ZombRand(100)<15 then n=ZombRandFloat(0,1) end
local d=math.abs(float(n-0.5))
local chance=d>0.45 and 90 or d>0.4 and 80 or d>0.3 and 75 or d>0.2 and 60
    or d>0.15 and 50 or d>0.1 and 40 or 30
v.dominant=ZombRand(100)>chance
        end
        v.name,v.currentValue=name,n
        AnimalGene.doMutation(v)
        return v
    end
    function AnimalGene.doRatio(def,full,base)
        if not def then return end
        entries(def.ratios,function(key,n)
local other=full:get(key:lower())
if other then
    local change=float(n-base.currentValue)
    for _,field in ipairs({other.allele1,other.allele2}) do
        field.trueRatioValue=math.max(ZombRandFloat(0.01,0.05),float(field.currentValue+change))
    end
end
        end)
    end
    local function adjust(records,map)
        entries(map,function(_,g)
local base=g.allele2.used and g.allele2 or g.allele1
AnimalGene.doRatio(records:get(g.name),map,base)
        end)
    end
    function AnimalGene.initGenome(owner)
        assert(attached[owner],'expected a detached animal')
        local names=owner:getAdef().genes
        if not names then return end
        local records,map=all(),HashMap.new()
        local function generate(key,forced)
local name=key:lower()
local g=pair()
local def=records:get(name)
if not def or map:containsKey(name) then return end
local range=forced or def
local function one()
    local n=range.minValue
    if range.maxValue>n then n=ZombRandFloat(n,range.maxValue) end
    return initial(name,forced~=nil,n,def.forcedValues)
end
g.name,g.allele1,g.allele2=name,one(),one()
g:initUsedGene()
map:put(name,g)
        end
        entries(owner:getBreed().forcedGenes,generate)
        for i=0,names:size()-1 do generate(names:get(i)) end
        adjust(records,map)
        owner.fullGenome=map
    end
    function AnimalGene.initGenesFromParents(first,second)
        if not second or second:isEmpty() then second=first end
        local result=HashMap.new()
        local function inherit(t)
local chosen=ZombRand(2)==0 and t.allele1 or t.allele2
local v=value()
v.name,v.currentValue=chosen.name,chosen.currentValue
v.dominant,v.geneticDisorder=chosen.dominant,chosen.geneticDisorder
return v
        end
        entries(first,function(key,left)
local right=second:get(key) or left
local a,b=inherit(left or right),inherit(right)
local entry=pair()
entry.name,entry.allele1,entry.allele2=key,a,b
entry:initUsedGene()
result:put(key,entry)
        end)
        entries(result,function(_,g)
AnimalGene.doMutation(g.allele1)
AnimalGene.doMutation(g.allele2)
        end)
        adjust(all(),result)
        return result
    end
end
do
    local part={}
    local entries=setmetatable({},{__mode='k'})
    function api.isAnimalPart(value)
        local saved=entries[value]
        return saved and saved[1]==value.item and saved[2]==value.minNb and saved[3]==value.maxNb and saved[4]==value.nb
    end
    AnimalPart={}
    function AnimalPart.new(row)
        local fields={minNb=-1,maxNb=-1,nb=-1}
        if row then
fields.item=optional(rawget(row,'item'))
for _,key in ipairs({'minNb','maxNb','nb'}) do
    local n=tonumber(rawget(row,key))
    if n then fields[key]=n<0 and math.ceil(n) or math.floor(n) end
end
        end
        entries[fields]={fields.item,fields.minNb,fields.maxNb,fields.nb}
        return setmetatable(fields,{__index=part,__metatable=false})
    end
    function part:getItem() return self.item end
    function part:getMinNb() return self.minNb end
    function part:getMaxNb() return self.maxNb end
    function part:getNb() return self.nb end
    local definitions=AnimalPartsDefinitions or {}
    AnimalPartsDefinitions=definitions
    function definitions.getAnimalDef(name)
        local rows=AnimalPartsDefinitions and AnimalPartsDefinitions.animals
        if rows then return rawget(rows,name) end
    end
    function definitions.getDef(def,key)
        local result=ArrayList.new()
        for _,row in pairs(def and rawget(def,key) or {}) do result:add(AnimalPart.new(row)) end
        return result
    end
    function definitions.getLeather(name)
        local def=definitions.getAnimalDef(name)
        if def then return rawget(def,'leather') end
    end
    function definitions.getAllPartsDef(name) return definitions.getDef(definitions.getAnimalDef(name),'parts') end
    function definitions.getAllBonesDef(name) return definitions.getDef(definitions.getAnimalDef(name),'bones') end
end
function animal:getMeatRatio()
    local field=self:getUsedGene('meatRatio')
    return field and field.currentValue or 1
end
function animal:changeStress(amount)
    amount=float(amount)
    if amount<0 and self.isInvincible and self:isInvincible() then return end
    local field=self:getUsedGene('stress')
    if field then
        amount=float(amount*(amount>0 and float(1+field.currentValue) or field.currentValue))
    end
    if self:hasGeneticDisorder('highstress') then
        amount=float(amount<0 and amount*10 or amount/10)
    end
    self.stress=math.min(100,math.max(0,float(self.stress+amount)))
end
local growth,condition={},{}
local function truncate(v)
    if v>=2147483647 then return 2147483647 end
    if v<=-2147483648 then return -2147483648 end
    return v>=0 and math.floor(v) or math.ceil(v)
end
local function selectValue(owner,key,default)
    local entry=owner:getUsedGene(key)
    return entry and entry.currentValue or default
end
local function scaleAge(owner,base,key)
    local f=float(0.25-float(selectValue(owner,key,1)/4))
    return truncate(float(base*float(f+1)))
end
function growth:getAgeToGrow(owner)
    return scaleAge(owner,self.ageToGrow,'ageToGrow')
end
local function asList(values)
    local result=ArrayList.new()
    for _,value in ipairs(values) do result:add(value) end
    return result
end
local function stages(def)
    local ordered={}
    for kind,row in pairs(profiles) do
        if row.group==def.group and row.ageToGrow then
ordered[#ordered+1]={stage=kind,ageToGrow=row.ageToGrow,
    nextStage=row.nextStage,nextStageMale=row.nextStageMale,
    order=row.stageOrder,getAgeToGrow=growth.getAgeToGrow}
        end
    end
    table.sort(ordered,function(a,b) return a.order<b.order end)
    return asList(ordered)
end
function condition:getGrowStage() return self.stages end
function condition:initStage()
    if self.currentStage then return end
    for i=0,self.stages:size()-1 do
        local stage=self.stages:get(i)
        if stage.stage==self.parent.kind then self.currentStage=stage; return end
    end
end
function condition:getDaysSurvived()
    return math.floor(truncate(math.max(0,float(self.parent.hours)))/24)
end
function condition:getAgeGrowModifier()
    return ({90,10,5})[SandboxVars.AnimalAgeModifier or 3] or 1
end
function condition:getMaxAgeGeriatric()
    local base=self.profile.maxAgeGeriatric or 0
    if self.parent:hasGeneticDisorder('poorlife') then base=truncate(base/3) end
    if self.parent:hasGeneticDisorder('dwarf') then base=truncate(base/2) end
    return scaleAge(self.parent,base,'lifeExpectancy')
end
function condition:getGeriatricPercentage()
    local limit=self:getMaxAgeGeriatric()
    local threshold=float(float(limit/10)*7)
    if self.parent.age<threshold then return 0 end
    local delta,total=float(self.parent.age-threshold),float(limit-threshold)
    if delta>total then return 1 end
    if total==0 then return 0 end
    return float(delta/total)
end
local function bound(data,key,bySize)
    local n=data.profile[key]
    local field=data.parent:getUsedGene(bySize and 'maxSize' or 'maxWeight')
    if not field then return n end
    if bySize and data.parent:hasGeneticDisorder('dwarf') then
        n=float(n/(data.currentStage.nextStage and 1.5 or float(2.2)))
    elseif not bySize and data.parent:hasGeneticDisorder('skinny') then n=float(n/3) end
    return float(n*field.currentValue)
end
function condition:getMinSize() return bound(self,'minSize',true) end
function condition:getMaxSize() return bound(self,'maxSize',true) end
function condition:getMinWeight() return bound(self,'minWeight',false) end
function condition:getMaxWeight() return bound(self,'maxWeight',false) end
function condition:setSize(n)
    self.parent.size=math.min(self:getMaxSize(),math.max(self:getMinSize(),float(n)))
end
function condition:setWeight(n)
    self.parent.weight=math.min(self:getMaxWeight(),math.max(self:getMinWeight(),float(n)))
end
function condition:initSize()
    -- The last assignment in the stock initializer overrides its preliminary growth estimate.
    self:setSize(0.1)
end
function condition:initWeight()
    local n=self:getMinWeight()
    local period=self.currentStage:getAgeToGrow(self.parent)
    local step=float(float(self:getMaxWeight()-n)/period)
    self:setWeight(float(n+float(step*(self.parent.age-(self.profile.minAge or 0)))))
end
function condition:init()
    self:initStage()
    self:initSize()
    self:initWeight()
    self.lastHourCheck=getGameTime():getHour()
end
function animal:isGeriatric()
    local def=self.data.profile
    if (def.maxAgeGeriatric or 0)<=0 then return false end
    local d=self.data:getMaxAgeGeriatric()-(def.minAge or 0)
    return self.data:getDaysSurvived()>d*0.8
end
function animal:getAnimalTrailerSize() return float(self.data.profile.trailerBaseSize*self.size) end
function animal:getCorpseSize() return self.data.profile.corpseSize or 1 end
function animal:getCorpseLength() return self.data.profile.corpseLength or 1 end
function animal:canClimbStairs() return self.data.profile.canClimbStairs==true end
function animal:canClimbFences() return self.data.profile.canClimbFences==true end
function animal:canPoop() return self.data.profile.dung~=nil end
function animal:shouldAnimalStressAboveGround() return self.data.profile.stressAboveGround==true and self:getZ()>0 end
function animal:canBePet() return self.data.profile.canBePet==true end
function animal:petTimerDone() return self.pet_timer<=0 end
function animal:getMate() return self.data.profile.mate end
function animal:getFeedByHandAnim() return self.data.profile.feedByHandAnim or 'AnimalLureHigh' end
function animal:getHungerBoost() return self.data.profile.hungerBoost or 1 end
function animal:getThirstBoost() return self.data.profile.thirstBoost or 1 end
function animal:addAcceptance(actor,amount)
    local level=actor:getPerkLevel(Perks.Husbandry)
    local total=float(self:getAcceptanceLevel(actor)+float(amount))
    self:setDebugAcceptance(actor,math.min(100,float(total*float(1+float(level/10)))))
end
function animal:canBePicked(actor)
    if actor.isUnlimitedCarry and actor:isUnlimitedCarry() or actor.isGodMod and actor:isGodMod() then
        return true
    end
    return self.data.profile.canBePicked~=false and self.weight<40+actor:getPerkLevel(Perks.Strength)*7
end
function animal:getEatTypePossibleFromHand()
    local list=ArrayList.new()
    for kind in string.gmatch(self.data.profile.eatTypeTrough or '','[^,]+') do list:add(kind) end
    local milk=self:getBreed().milkType
    if self:isBaby() and milk and milk~='' then list:add(milk) end
    list:add('AnimalMilk')
    return list
end
function animal:getAllPossibleFoodFromInv(actor)
    local result,allowed=ArrayList.new(),self:getEatTypePossibleFromHand()
    local foods=actor:getInventory():getAllFoodsForAnimals()
    for i=0,foods:size()-1 do
        local item=foods:get(i)
        local id=item:getFullType()
        if item.getMilkType then id=item:getMilkType() or id end
        if item:isAnimalFeed() then id=item:getAnimalFeedType() end
        if allowed:contains(id) or item.getFoodType and allowed:contains(item:getFoodType()) then
result:add(item)
        end
    end
    return result
end
local function calendarMillis() return getGameTime():getCalender():getTimeInMillis() end
AnimalData={}
do
    local function swap(list,i,j)
        local temp=list:get(i)
        list:set(i,list:get(j))
        list:set(j,temp)
    end
    function AnimalData.shuffleList(list)
        local n=list:size()
        for i=0,n-1 do swap(list,i,i+ZombRand(n-i)) end
    end
    function condition:resetEatingCheck()
        local a=self.parent
        a.drinkFromPuddle,a.drinkFromRiver,a.drinkFromTrough=nil,nil,nil
        a.eatFromTrough,a.eatFromGround,a.movingToFood=nil,nil,nil
        self.eatingGrass=false
        a.idleAction=nil
    end
    function animal:haveEnoughMilkToFeedFrom() return self:getData():getMilkQuantity()>=0.02 end
    function animal:isAnimalEating() return self.idleAction=='eat' end
    function animal:isHappy() return type(self.idleAction)=='string' and self.idleAction:sub(1,5)=='happy' end
    function condition:canEatFromTrough(trough)
        local inv=trough and trough:getContainer()
        local choices=self.profile.eatTypeTrough
        if not inv or not choices then return nil end
        local allowed={}
        for label in choices:gmatch('[^,]+') do allowed[label]=true end
        local contents=inv:getItems()
        for i=0,contents:size()-1 do
local item=contents:get(i)
if not item.food or not item:isRotten() then
    if allowed.All or allowed[item:getFullType()] or allowed[item:getAnimalFeedType()]
        or item.food and allowed[item:getFoodType()] then return item end
end
        end
    end
    function animal:canEatFromTrough(trough) return self:getData():canEatFromTrough(trough) end
    local function offered(item,ground)
        if not api.editablePreview(item) or api.inResource and api.inResource(item) then return false end
        local inv,drop=item:getContainer(),item:getWorldItem()
        if ground then
local sq=drop and drop:getSquare()
return not inv and sq and drop:getItem()==item and sq:getWorldObjects():contains(drop)
        end
        return not drop and inv and api.isScratchContainer(inv) and inv:getItems():contains(item)
    end
    local function finish(item,ground,replace)
        local inv=item:getContainer()
        local extra
        if not ground and replace and replace~='' then
extra=inv:AddItem(replace)
if not extra then return false end
extra:copyConditionStatesFrom(item)
        end
        if api.removePreviewItem(item) then return true end
        if extra then api.consumePreview(extra,inv) end
        return false
    end
    local function satisfied(value,need) return math.abs(value)<=need end
    local function sip(boost)
        return ZombRandFloat(float(float(0.2)/boost),float(0.5/boost))
    end
    function condition:eatFromVehicle()
        local a=self.parent
        local v=a:getVehicle()
        if not v or not loose[a] or a:isDead() then return false end
        local part=v:getPartById('TrailerAnimalFood')
        local inv=part and part:getItemContainer()
        if not api.isScratchContainer(inv) or inv:getParent()~=v or inv:getVehiclePart()~=part then return false end
        local allowed={}
        for name in (self.profile.eatTypeTrough or ''):gmatch('[^,]+') do allowed[name]=true end
        local list=inv:getItems()
        for i=0,list:size()-1 do
local item=list:get(i)
if item:getContainer()==inv and offered(item,false) and
    (item.food and (allowed[item:getFoodType()] or allowed[item:getAnimalFeedType()])
     or item:IsDrainable() and allowed[item:getAnimalFeedType()]) then
    self:eatItem(item,false)
    return true
end
        end
        return false
    end
    function condition:eatAndDrinkAfterMetaVehicle()
        if self.parent:isBaby() then return end
        for _=1,50 do
if self.parent:getHunger()<float(0.1) or not self:eatFromVehicle() then return end
        end
    end
    function condition:eatItem(item,ground)
        if not attached[self.parent] or not offered(item,ground) then return end
        local owner=self.parent
        local stats=owner:getStats()
        local h,t=CharacterStat.HUNGER,CharacterStat.THIRST
        local hunger,thirst=owner:getHungerBoost(),owner:getThirstBoost()
        if hunger<=0 or thirst<=0 then return end
        local inv=item:getContainer()
        local fc=item:getFluidContainer()
        if fc and fc.removeFluid and (fc:isPureFluid(Fluid.Get(self:getBreed():getMilkType()))
or fc:isPureFluid(Fluid.AnimalMilk)) then
for i=1,16 do
    if fc:isEmpty() or stats:get(h)<=float(0.1) and stats:get(t)<=float(0.1) then break end
    local before=fc:getAmount()
    fc:removeFluid(sip(hunger))
    if fc:getAmount()>=before then break end
    stats:remove(h,0.2)
    stats:remove(t,0.2)
end
        end
        if item.food then
local need=float(stats:get(h)/hunger)
local amount=item:getHungerChange()
local drink=item:getThirstChange()
if satisfied(amount,need) then
    if not finish(item,ground,item:getReplaceOnUse()) then return end
    stats:set(h,float(stats:get(h)+float(amount*hunger)))
    stats:add(t,drink)
else
    local remainder=float(math.abs(drink)-float(stats:get(t)/thirst))
    local left=float(item:getHungChange()*float(float(amount+need)/amount))
    if left>-0.01 and inv then
        if not finish(item,false,item:getReplaceOnUse()) then return end
    else
        item:setHungChange(left)
        if drink~=0 then item:setThirstChange(-math.max(0,remainder)) end
    end
    stats:reset(h)
    stats:add(t,float(drink*thirst))
end
        elseif item:IsDrainable() then
local uses=item:getCurrentUses()
if uses<=0 or uses>4096 or uses%1~=0 then return end
local total=float(uses*float(0.1))
local all=satisfied(total,stats:get(h))
local count=all and uses or math.min(uses,math.floor(float(stats:get(h)/float(0.1))+0.5))
if all then stats:remove(h,total) end
for i=1,count do
    if not offered(item,ground) then break end
    item:Use()
    if all then stats:remove(h,0.1) end
end
if not all then stats:reset(h)
elseif inv and offered(item,false) and item:getCurrentUses()<=0 then
    finish(item,false,item:getReplaceOnDeplete())
end
        end
        if inv then
local trough=inv:getParent()
if trough and trough.checkOverlayAfterAnimalEat then
    inv:setDrawDirty(true)
    trough:checkOverlayAfterAnimalEat()
end
        end
    end
    function condition:eat()
        local a=self.parent
        local h,t=CharacterStat.HUNGER,CharacterStat.THIRST
        if a.eatFromGround then
local drop=a.eatFromGround
local item=drop:getItem()
if not offered(item,true) or item:getWorldItem()~=drop then a.eatFromGround=nil; return end
self:eatItem(item,true)
self:resetEatingCheck()
        elseif a.eatFromTrough then
local item=self:canEatFromTrough(a.eatFromTrough)
if item and offered(item,false) then
    self:eatItem(item,false)
    if a:getHunger()>=float(0.1) then
        a.idleAction='eat'
        local n=self.profile.eatingTypeNbr or 0
        if n>0 then a.eatingAnim='eat'..tostring(ZombRand(n)+1) end
        return
    end
end
self:resetEatingCheck()
        elseif a.mother and attached[a.mother] and a:getCurrentSquare() and a.mother:getCurrentSquare()
and a:getCurrentSquare():DistToProper(a.mother:getCurrentSquare())<=2 and a.mother:haveEnoughMilkToFeedFrom() then
local mother=a.mother:getData()
a:getStats():remove(h,0.2)
a:getStats():remove(t,0.2)
mother:setMilkQuantity(float(mother:getMilkQuantity()-sip(a:getHungerBoost())))
if a:getHunger()>=float(0.1) and a:getThirst()>=float(0.1) and a.mother:haveEnoughMilkToFeedFrom() then
    a.idleAction,a.eatingAnim='eat','feed'
else self:resetEatingCheck() end
        elseif self.eatingGrass then
a:getStats():remove(h,0.15)
self:resetEatingCheck()
        end
    end
end
local function period(days)
    local scale=({0.01,0.2,0.7,1,2,3})[SandboxVars.AnimalPregnancyTime or 2] or 1
    return truncate(float(days*float(scale)))
end
function condition:getPregnantPeriod()
    return math.max(8,period(self.profile.pregnantPeriod or 0))
end
function condition:getTimeBeforeNextPregnancy()
    local days=self.profile.timeBeforeNextPregnancy or 0
    return days>0 and period(days) or days
end
function condition:getLastPregnancyPeriod()
    local offset,thenMs=self:getTimeBeforeNextPregnancy(),self.parent.lastPregnancy
    if offset>0 and thenMs>0 then
        local days=truncate((thenMs+offset*86400000-calendarMillis())/86400000)
        if days>0 then return tostring(days) end
    end
end
function condition:updateLastPregnancyTime() self.parent.lastPregnancy=calendarMillis() end
function condition:getLastImpregnatePeriod(calendar)
    if (self.profile.minAgeForBaby or 0)~=0 and self:getDaysSurvived()>=self.parent:getMinAgeForBaby() then
        return self.parent.lastImpregnate
    end
    return -1
end
function condition:getLastTimeMilkedInHour()
    return float(float(float(calendarMillis()-self.parent.lastMilk)/3600000)/24)
end
function condition:updateLastTimeMilked() self.parent.lastMilk=calendarMillis() end
function animal:getMinAgeForBaby()
    return scaleAge(self,self.data.profile.minAgeForBaby or 0,'ageToGrow')
end
function animal:getFertilizedTimeMax() return self.data.profile.fertilizedTimeMax or 0 end
function animal:haveMatingSeason()
    local def=self:getAdef()
    return (def.matingPeriodStart or 0)~=0 and (def.matingPeriodEnd or 0)~=0
end
function animal:isInMatingSeason()
    if SandboxVars.AnimalMatingSeason==false or not self:haveMatingSeason() then return true end
    local def=self:getAdef()
    local month=getGameTime():getMonth()+1
    if def.matingPeriodStart<def.matingPeriodEnd then
        return month>=def.matingPeriodStart and month<def.matingPeriodEnd
    end
    return month>=def.matingPeriodStart or month<def.matingPeriodEnd
end
function condition:canBePregnant()
    local owner=self.parent
    if not self:isFemale() then return false end
    local days=self:getTimeBeforeNextPregnancy()
    if days>0 and owner.lastPregnancy>0 and calendarMillis()-owner.lastPregnancy<86400000*days then
        return false
    end
    if owner:isGeriatric() or not owner:isInMatingSeason() or not owner:getCurrentSquare()
        or not self.profile.babyType or self.profile.babyType=='' or self:getDaysSurvived()<owner:getMinAgeForBaby() then
        return false
    end
    if (self.profile.eggsPerDay or 0)>0 then
        return self:getFertilizedTime()==0 and not self:isFertilized()
    end
    return not self:isPregnant()
end
function condition:setMaleGenome(map) self.maleGenome=map end
function condition:haveLayingEggPeriod()
    return SandboxVars.AnimalMatingSeason~=false and (self.profile.layEggPeriodStart or -1)>-1
end
function condition:isInLayingEggPeriod(cal)
    if SandboxVars.AnimalMatingSeason==false then return true end
    return self:haveLayingEggPeriod() and cal:get(2)+1==self.profile.layEggPeriodStart
end
function animal:getMinClutchSize()
    return truncate(float((self:getAdef().minClutchSize or -1)*selectValue(self,'eggClutch',1)))
end
function animal:getMaxClutchSize()
    return truncate(float((self:getAdef().maxClutchSize or -1)*selectValue(self,'eggClutch',1)))
end
function condition:calcClutchSize() return self.parent:getMaxClutchSize() end
function condition:getMaxWool()
    local base=self.profile.maxWool or 0
    if base<=0 then return 0 end
    return float(base*selectValue(self.parent,'maxWool',1))
end
function condition:getWoolIncModifier()
    return float(({30,5,2.5,1,0.7,0.2})[SandboxVars.AnimalWoolIncModifier or 3] or 1)
end
function condition:getWoolInc()
    local owner=self.parent
    local amount=float(self:getMaxWool()/2400)
    local field=owner:getUsedGene('woolInc')
    if not field then return amount end
    amount=float(float(amount*field.currentValue)*self:getWoolIncModifier())
    if owner:getStress()>40 then amount=float(amount*float(40/owner:getStress())) end
    if owner:hasGeneticDisorder('poorwool') then amount=float(amount*float(0.2)) end
    return amount
end
function condition:getWoolQuantity() return self.woolQty or 0 end
function condition:setWoolQuantity(value,force)
    if not force and self.parent:getAge()<200 then return end
    if not force and self.parent:hasGeneticDisorder('nowool') then value=0 end
    local maximum=self:getMaxWool()
    local previous=self:getWoolQuantity()>=maximum/2
    self.woolQty=math.min(maximum,float(value))
    if previous~=(self.woolQty>=maximum/2) then self.parent.idleAction=nil end
end
function condition:getAttachedTree() return self.attachedTree end
function condition:getAttachedTreeX() return self.attachedTreeX or 2147483647 end
function condition:getAttachedTreeY() return self.attachedTreeY or 2147483647 end
function condition:setAttachedTree(tree)
    local square=tree and tree:getSquare()
    local x,y=2147483647,2147483647
    if square then x,y=square:getX(),square:getY() end
    self.attachedTree,self.attachedTreeX,self.attachedTreeY=tree,x,y
end
function condition:getAttachedPlayer() return self.attachedPlayer end
function condition:setAttachedPlayer(player)
    if player and api.isPreviewActor and api.isPreviewActor(player) then
        local inv=player:getInventory()
        local rope=inv:getFirstType('Rope')
        if rope and api.editablePreview(rope) and rope:getContainer()==inv then player:setPrimaryHandItem(rope) end
    end
    self.attachedPlayer=player
end
function condition:canHaveBaby()
    return self.parent:isFemale() and self.profile.babyType~=nil
        and self:getDaysSurvived()>=self.parent:getMinAgeForBaby()
end
function condition:getMaxMilk()
    return float((self.profile.maxMilk or 0)*selectValue(self.parent,'maxMilk',1))
end
function condition:getMinMilk()
    return float((self.profile.minMilk or 0)*selectValue(self.parent,'maxMilk',1))
end
function condition:setMilkQuantity(amount)
    amount=float(amount)
    local owner=self.parent
    if amount<owner.milk then
        local ceiling=self:getMaxMilk()
        if owner.max_milk<ceiling then
owner.max_milk=math.min(ceiling,float(owner.max_milk+ZombRandFloat(0.01,0.03)))
        end
        if owner.can_milk then self:updateLastTimeMilked() end
    end
    owner.milk=math.min(math.max(amount,0),owner.max_milk)
end
function condition:setCanHaveMilk(on)
    local owner=self.parent
    if not boolean(on) or self:getGeriatricPercentage()>0.8 or owner:hasGeneticDisorder('nomilk') then
        owner.can_milk=false
        return
    end
    if not owner.can_milk then self:updateLastTimeMilked() end
    if owner.max_milk==0 then owner.max_milk=self:getMinMilk() end
    owner.can_milk=true
end
function condition:getMilkIncModifier()
    return float(({30,5,2.5,1,0.7,0.2})[SandboxVars.AnimalMilkIncModifier or 3] or 1)
end
function condition:getMilkInc()
    local n=float(self.parent.max_milk/20)
    local field=self.parent:getUsedGene('milkInc')
    if not field then return n end
    n=float(float(n*field.currentValue)*self:getMilkIncModifier())
    if self.parent.stress>40 then n=float(n*float(40/self.parent.stress)) end
    if self.parent:hasGeneticDisorder('poormilk') then n=float(n*float(0.2)) end
    return n
end
function condition:reduceHealthDueToMilk()
    return self.parent.can_milk and self.parent.milk/self:getMaxMilk()>1.15
end
function animal:canBeMilked() return self.data.profile.canBeMilked==true end
function animal:readyToBeMilked() return self.milk>1 and self:canBeMilked() end
local function accelerated(limit)
    local speed=getGameTime():getMultiplier()
    if speed>limit and getServerOptions():getBoolean('UltraSpeedDoesnotAffectToAnimals') then return speed end
end
function condition:getHealthLoss(divisor)
    local n=self.profile.healthLossMultiplier or float(0.05)
    local field=self.parent:getUsedGene('resistance')
    if not field then return n end
    n=float(float(n*float(1.5-field.currentValue))/float(divisor or 1))
    local speed=accelerated(50)
    return speed and float(n*float(math.abs(1000-speed)/1000)) or n
end
local function rating(key)
    return float(({4,2,1.5,1,0.7,0.2})[SandboxVars[key] or 4] or 1)
end
function condition:getHungerReductionMod() return rating('AnimalStatsModifier') end
function condition:getHungerReductionMetaMod() return rating('AnimalMetaStatsModifier') end
local function reduction(data,n,key,disorder)
    local field=data.parent:getUsedGene(key)
    if not field then return n end
    if data.parent:hasGeneticDisorder(disorder) then n=float(n*10) end
    local modifier=float(float(1-field.currentValue)+1)
    return float(n*float(modifier*data:getHungerReductionMod()))
end
function condition:getHungerReduction()
    return reduction(self,self.profile.hungerMultiplier,'hungerResistance','gluttonous')
end
function condition:getThirstReduction()
    return reduction(self,self.profile.thirstMultiplier,'thirstResistance','highthirst')
end
function condition:updateHungerAndThirst(meta)
    local owner=self.parent
    if owner:isWild() or owner.isInvincible and owner:isInvincible() then return end
    local slow=owner.hutch~=nil or owner.isAnimalSitting and owner:isAnimalSitting()
    local speed=accelerated(40)
    local function change(n)
        if speed then n=float(n/float(speed/100)) end
        if meta then n=float(n*self:getHungerReductionMetaMod()) end
        return slow and float(n*0.5) or n
    end
    local stats=owner:getStats()
    stats:add(CharacterStat.HUNGER,change(self:getHungerReduction()))
    stats:add(CharacterStat.THIRST,change(self:getThirstReduction()))
end
local breedMethods,definitions={},{}
local breedMT={__index=breedMethods,__metatable=false}
local definitionMT={__index=definitions,__metatable=false}
local function interval(self)
    return self.intervalMin>=0 and self.intervalMin<=self.intervalMax
end
local function soundRecord()
    return {intervalMin=-1,intervalMax=-1,priority=0,isIntervalValid=interval}
end
local function rangeRecord()
    return {minValue=0,maxValue=0}
end
local function newBreed()
    return setmetatable({sounds={},maxFeather=0},breedMT)
end
AnimalBreed={new=newBreed,Sound={new=soundRecord},ForcedGenes={new=rangeRecord}}
AnimalGrowStage={new=function() return {ageToGrow=0,getAgeToGrow=growth.getAgeToGrow} end}
function breedMethods:getName() return self.name end
function breedMethods:getMilkType() return self.milkType end
function breedMethods:getFeatherItem() return self.featherItem end
function breedMethods:getWoolType() return self.woolType end
function breedMethods:getRottenTexture() return self.rottenTexture end
function breedMethods:loadForcedGenes(fields)
    local map=HashMap.new()
    for key,v in pairs(fields) do
        local field=rangeRecord()
        field.name=string.lower(tostring(key))
        for k,n in pairs(v) do
local attr=string.lower(tostring(k))
if attr=='minvalue' then field.minValue=float(tonumber(n))
elseif attr=='maxvalue' then field.maxValue=float(tonumber(n)) end
        end
        map:put(field.name,field)
    end
    self.forcedGenes=map
end
function breedMethods:loadSounds(rows)
    local byID={}
    for key,row in pairs(rows) do
        if type(row)=='table' then
local sound=soundRecord()
sound.id=string.lower(tostring(key))
sound.soundName=row.name
sound.intervalMin=truncate(tonumber(row.intervalMin) or 0)
sound.intervalMax=truncate(tonumber(row.intervalMax) or 0)
if row.slot and row.slot:find('%S') then sound.slot=row.slot end
sound.priority=math.max(0,truncate(tonumber(row.priority) or 0))
byID[sound.id]=sound
        end
    end
    self.sounds=byID
end
function breedMethods:getSound(key)
    if key and key:find('%S') then return self.sounds[string.lower(key)] end
end
function breedMethods:isSoundDefined(key) return self:getSound(key)~=nil end
function breedMethods:isSoundUndefined(key) return self:getSound(key)==nil end
local function loadBreeds(group)
    local list=ArrayList.new()
    for _,fields in ipairs(breedRows) do
        if fields.group==group then
local breed=newBreed()
for k,v in pairs(fields) do
    if k=='texture' then
        breed.texture=ArrayList.new()
        for s in string.gmatch(v,'[^,]+') do breed.texture:add(s) end
    elseif k=='adjustments' then breed:loadForcedGenes(v)
    elseif k=='sounds' then breed:loadSounds(v)
    elseif k~='group' then breed[k]=v end
end
list:add(breed)
        end
    end
    return list
end
function definitions:getAnimalType() return self.animalTypeStr end
function definitions:getBodyModelStr() return self.bodyModelStr end
function definitions:getGroup() return self.group end
function definitions:getBabyType() return self.babyType end
function definitions:getMinBaby() return self.minBaby end
function definitions:getMaxBaby() return self.maxBaby end
function definitions:getWildFleeTimeUntilDeadTimer() return self.wildFleeTimeUntilDeadTimer end
function definitions:getBreeds() return self.breeds end
function definitions:getBreedByName(name)
    for i=0,self.breeds:size()-1 do
        local row=self.breeds:get(i)
        if row:getName()==name then return row end
    end
end
function definitions:getRandomBreed()
    local n=self.breeds:size()
    if n>0 then return self.breeds:get(ZombRand(n)) end
end
function definitions:getGrowStage()
    for i=0,self.stages:size()-1 do
        local row=self.stages:get(i)
        if row.stage==self.animalTypeStr then return row end
    end
end
function definitions:isBaby()
    local stage=self:getGrowStage()
    return stage~=nil and stage.nextStage~=nil
end
function definitions:isInsideHutchTime(hour)
    if not hour or hour<0 then hour=getGameTime():getHour() end
    local enter,leave=self.enterHutchTime,self.exitHutchTime
    if enter<leave then return hour>=enter and hour<leave end
    return hour>=enter or hour<leave
end
function definitions:isOutsideHutchTime() return not self:isInsideHutchTime() end
local function newDefinition()
    return setmetatable({minBaby=1,maxBaby=1,enterHutchTime=0,exitHutchTime=0,
        thirstHungerTrigger=float(0.1),turnDelta=float(0.8),distToEat=2,wanderMul=400,
        canBeAttached=false,canThump=true,eatGrass=false,
        alwaysFleeHumans=true,fleeZombies=true,canBeAlerted=false,
        spottingDist=10,addTrackingXp=true,attackIfStressed=false,attackDist=1,attackTimer=1000,
        idleTypeNbr=0,idleEmoteChance=1000,sittingTypeNbr=0,periodicRun=false,sitRandomly=false,
        idleSoundRadius=0,idleSoundVolume=0,
        canBePicked=true,canBePet=false,canBeFeedByHand=false,canBeMilked=false,
        canClimbStairs=false,canClimbFences=false,stressAboveGround=false,
        minAge=0,minAgeForBaby=0,maxAgeGeriatric=0,minMilk=0,maxMilk=0,minBlood=0,maxBlood=0,
        corpseSize=1,corpseLength=1,collisionSize=0,hungerBoost=1,thirstBoost=1,healthLossMultiplier=float(0.05),
        feedByHandAnim='AnimalLureHigh',wildFleeTimeUntilDeadTimer=0,
        breeds=ArrayList.new(),genome=ArrayList.new(),stages=ArrayList.new()},definitionMT)
end
local function description(kind)
    local def=newDefinition()
    for k,v in pairs(profiles[kind]) do
        if k=='genes' then def.genes=asList(v)
        elseif k=='hutches' then
def.hutches=ArrayList.new()
for name in v:gmatch('[^,]+') do def.hutches:add(name) end
        elseif k=='babyNbr' then
local low,high=v:match('^(%d+),(%d+)$')
def.minBaby,def.maxBaby=tonumber(low),tonumber(high)
        elseif k=='bodyModel' or k=='bodyModelSkel' or k=='bodyModelSkelNoHead'
or k=='bodyModelFleece' or k=='bodyModelHeadless' then def[k..'Str']=v
        elseif k=='spottingDist' or k=='attackDist' or k=='attackTimer' then def[k]=truncate(v)
        else def[k]=v end
    end
    def.animalTypeStr,def.stages,def.breeds=kind,stages(def),loadBreeds(def.group)
    return def
end
local registry
local catalog={new=newDefinition}
AnimalDefinitions=catalog
function catalog.loadAnimalDefinitions()
    local rows=HashMap.new()
    for kind in pairs(profiles) do
        local def=description(kind)
        if ModelManager and ModelManager.instance and ModelManager.instance.getLoadedModel then
for _,key in ipairs({'bodyModel','bodyModelFleece','bodyModelHeadless','bodyModelSkel','bodyModelSkelNoHead'}) do
    local name=def[key..'Str']
    if name and name~='' then def[key]=ModelManager.instance:getLoadedModel(name) end
end
        end
        rows:put(kind,def)
    end
    registry=rows
end
function catalog.getAnimalDefs()
    if not registry then catalog.loadAnimalDefinitions() end
    return registry
end
function catalog.getAnimalDefsArray()
    local result=ArrayList.new()
    local iter=catalog.getAnimalDefs():values():iterator()
    while iter:hasNext() do result:add(iter:next()) end
    return result
end
function catalog.getDef(arg)
    if type(arg)=='table' then arg=arg:getAnimalType() end
    return catalog.getAnimalDefs():get(arg)
end
function catalog.Reset() registry,genome.fullGenomeDef=nil,nil end
function definitions:canBeSkeleton() return self.textureSkeleton~=nil and self.bodyModelSkelStr~=nil end
local visualMethods={}
local owners=setmetatable({},{__mode='k'})
local function newVisual(owner)
    local row=setmetatable({animalRotStage=-1},{__index=visualMethods,__metatable=false})
    owners[row]=owner or false
    return row
end
AnimalVisual={new=newVisual}
function visualMethods:getAnimalType() return owners[self]:getAnimalType() end
function visualMethods:getAnimalSize() return owners[self]:getAnimalSize() end
function visualMethods:getIsoAnimal()
    local v=owners[self]
    if attached[v] then return v end
    local actor=v and v.getCharacter and v:getCharacter()
    if attached[actor] then return actor end
end
function visualMethods:isSkeleton()
    local owner=owners[self]
    return owner and owner.isSkeleton and owner:isSkeleton() or false
end
function visualMethods:clear()
    self.skinTextureName,self.animalRotStage=nil,-1
end
function visualMethods:copyFrom(other)
    if not other then self:clear() return end
    assert(owners[other]~=nil,'expected AnimalVisual')
    self.skinTextureName,self.animalRotStage=other.skinTextureName,other.animalRotStage
end
function visualMethods:dressInNamedOutfit(name,items) items:clear() end
function visualMethods:setSkinTextureName(value) self.skinTextureName=optional(value) end
function visualMethods:getSkinTexture()
    local field=({'textureRotten','textureSkeletonBloody','textureSkeleton'})[self.animalRotStage]
    local profile=field and catalog.getDef(self:getAnimalType())
    local value=profile and profile[field]
    if value and value~='' then return value end
    return self.skinTextureName
end
do
    local function skinned(v,def,mod)
        if def.textureSkinned and def.textureSkinned~='' and mod.skinned==true then v.skinTextureName=def.textureSkinned end
    end
    local function hasFleece(a)
        local wool=a:getBreed().woolType
        return wool and wool~='' and a:getData():getWoolQuantity()>=float(a:getData():getMaxWool()/2)
    end
    function visualMethods:getModelTest(a)
        if not attached[a] then return end
        local def,mod=a:getAdef(),a:getModData()
        if a:shouldBeSkeleton() then
self.skinTextureName=def.textureSkeleton
if mod.headless==true and def.bodyModelSkelNoHead then return def.bodyModelSkelNoHead end
return def.bodyModelSkel
        end
        skinned(self,def,mod)
        if mod.headless==true and def.bodyModelHeadless then return def.bodyModelHeadless end
        local wool=a:getBreed().woolType
        if wool and wool~='' and def.bodyModelFleece and (hasFleece(a) or mod.shouldBeBodyFleece==true) then
return def.bodyModelFleece
        end
        return def.bodyModel
    end
    function visualMethods:getModel()
        local a=self:getIsoAnimal()
        if a then return self:getModelTest(a) end
        local owner=owners[self]
        if not owner or not owner.getAnimalType then return end
        local def=catalog.getDef(owner:getAnimalType())
        if not def then return end
        local body=owner.getModData and owner.getObjectName and owner:getObjectName()=='DeadBody'
        local mod=body and owner:getModData() or {}
        if self:isSkeleton() or self.animalRotStage>1 then
local model=mod.headless==true and def.bodyModelSkelNoHead or def.bodyModelSkel
if model then self.skinTextureName=def.textureSkeleton return model end
        end
        if body then
if self.animalRotStage==1 and owner.rottenTexture and owner.rottenTexture~='' then
    self.skinTextureName=owner.rottenTexture
end
if mod.shouldBeBodyFleece==true and def.bodyModelFleece then return def.bodyModelFleece end
skinned(self,def,mod)
if mod.headless==true and def.bodyModelHeadless then return def.bodyModelHeadless end
        end
        return def.bodyModel
    end
    function visualMethods:getModelScript()
        local a,owner=self:getIsoAnimal(),owners[self]
        local def=a and a:getAdef() or owner and owner.getAnimalType and catalog.getDef(owner:getAnimalType())
        if not def then return end
        local subject=a or owner
        local mod=subject.getModData and subject:getModData() or {}
        local name=def.bodyModelStr
        if not a and self:isSkeleton() and def.bodyModelSkel then
self.skinTextureName,name=def.textureSkeleton,def.bodyModelSkelStr
        else
skinned(self,def,mod)
if mod.headless==true and def.bodyModelHeadlessStr and def.bodyModelHeadlessStr~='' then
    name=def.bodyModelHeadlessStr
elseif def.bodyModelFleeceStr and def.bodyModelFleeceStr~='' and
    (a and hasFleece(a) or not a and mod.shouldBeBodyFleece==true) then name=def.bodyModelFleeceStr end
        end
        if name and name~='' then return getScriptManager():getModelScript(name) end
    end
end
function visualMethods:save(out)
    GameWindow.WriteString(out,self.skinTextureName)
    out:put(self.animalRotStage)
end
function visualMethods:load(source,version)
    local b=api.bufferCursor(source)
    local texture,stage=GameWindow.ReadString(b),b:get()
    self.skinTextureName,self.animalRotStage=texture,stage
    source:position(b:position())
end
function animal:initTexture()
    local visual=self.animalVisual
    local breed=self:getBreed()
    local texture=breed.textureMale
    local profile=self:getAdef()
    if self:shouldBeSkeleton() then texture=profile.textureSkeleton
    elseif profile.textureSkinned and profile.textureSkinned~='' and self:getModData().skinned==true then
        texture=profile.textureSkinned
    elseif self:isBaby() and breed.textureBaby and breed.textureBaby~='' then texture=breed.textureBaby
    elseif self:isFemale() and breed.texture and breed.texture:size()>0 then
        texture=breed.texture:get(ZombRand(breed.texture:size()))
    end
    visual:setSkinTextureName(texture)
end
function animal:getAnimalVisual()
    if not self.animalVisual then
        self.animalVisual=newVisual(self)
        self:initTexture()
    end
    return self.animalVisual
end
function animal:getAdef() return self.data.profile end
function animal:canBeFeedByHand() return self.data.profile.canBeFeedByHand end
function animal:getPossibleLuringItems(actor) return self:getAllPossibleFoodFromInv(actor) end
function animal:getPlayerAcceptance(actor)
    if next(self.acceptance)==nil then return 0 end
    return math.floor(self:getAcceptanceLevel(actor)+0.5)
end
function animal:getInventoryIconTextureName()
    return self.data:getInventoryIconTextureName()
end
function condition:getInventoryIconTextureName()
    local breed=self.breed
    if self.parent:isBaby() then return breed.invIconBaby end
    if self.parent:isFemale() then return breed.invIconFemale end
    return breed.invIconMale
end
function condition:getBreed() return self.breed end
function condition:setBreed(value) self.breed=value end
function animal:getInventoryIconTexture()
    local name=self:getInventoryIconTextureName()
    if name and name:find('%S') then return api.scriptTexture(name) end
end
function animal:isInvincible() return self.invincible==true end
function animal:setIsInvincible(on) self.invincible=boolean(on) end
function animal:setHealth(amount)
    amount=float(amount)
    if not self:isInvincible() or amount>=self.health then self.health=amount end
end
function condition:updateHealth()
    local owner=self.parent
    if owner:isWild() then return end
    local improve=not owner.hutch or owner.hutch:getHutchDirt()<=40
    if owner:getHunger()>float(0.8) or owner:getThirst()>float(0.8) then
        improve=false
        owner:setHealth(owner.health-self:getHealthLoss(3))
    end
    if owner:isGeriatric() then
        improve=false
        owner:setHealth(owner.health-self:getHealthLoss(30))
    end
    if improve and owner.health<1 and not self:reduceHealthDueToMilk() then
        owner:setHealth(math.min(1,owner.health+self:getHealthLoss(3)))
    end
end
local function label(key)
    key='IGUI_Animal_'..key
    return getText and getText(key) or key
end
local function rounded(v)
    local n=math.floor(float(v*100)+0.5)/100
    local s=tostring(n)
    return n%1==0 and s..'.0' or s
end
function animal:getStressTxt(debug,skill)
    local level=self.stress
    local name=level>40 and 'Stressed' or 'Calm'
    if skill>=4 then
        if level>80 then name='Agitated'
        elseif level>40 and level<=60 then name='Unnerved' end
    end
    return label(name)..(debug and ' ('..rounded(level)..')' or '')
end
function animal:getHealthText(debug,skill)
    local h=self.health
    local key
    if skill<5 then key=h<0.7 and 'Sickly' or 'Healthy'
    elseif h>0.8 then key='Healthy'
    elseif h>0.55 then key='OffColor'
    elseif h>0.3 then key='Sickly'
    else key='Dying' end
    local text=label(key)
    if debug then
        text=text..' ('..rounded(h)..')'
        if self:isGeriatric() then text=text..' losing health due to age.' end
    end
    return text
end
function animal:getAppearanceText(debug)
    local hunger,thirst=self:getHunger(),self:getThirst()
    local eating=hunger<0.3 and 'WellFed' or hunger<0.6 and 'Underfed' or 'Starving'
    local drinking=thirst<0.3 and 'FullyWatered' or thirst<0.6 and 'Thirsty' or 'DyingThirst'
    local text=label(eating)..', '..label(drinking)
    if debug then
        local function decimal(v) return (string.format('%.2f',v):gsub('0+$',''):gsub('%.$','')) end
        text=text..' ('..decimal(hunger)..','..decimal(thirst)..')'
    end
    return text
end
function animal:getAgeText(debug,skill)
    local today=self.data:getDaysSurvived()
    local simple=skill<4 and not getCore().animalCheat
    local key,untilDay
    if self:isBaby() then
        local limit=self.data.currentStage:getAgeToGrow(self)
        local young=today<truncate(limit/2)
        key=not simple and young and 'Baby' or 'Juvenile'
        untilDay=young and truncate(limit/2) or limit
    else
        local start=self.data.profile.minAge
        local first=self:getMinAgeForBaby()
        if today>start*2 then
key=self:isGeriatric() and 'Geriatric' or 'Adult'
untilDay=truncate(float((self.data:getMaxAgeGeriatric()-start)*float(0.8)))
        elseif today<first then key,untilDay='JuvenileWeaned',first
        else key,untilDay='Adolescent',start*2 end
        if simple then key='Adult' end
    end
    return label(key)..(debug and ' ( '..today..'/ '..untilDay..')' or '')
end
-- Time belongs to this carried snapshot. Updates never add an animal to
-- the map, advance a live holder, or replace an authenticated host record.
function animal:getContainer() return self.container end
function animal:getVehicle() return api.animalTrailer and api.animalTrailer(self) end
function animal:getSquare() return self.square end
function animal:getCurrentSquare() return self.current end
function animal:isDead() return self.health<=0 end
function animal:setHoursSurvived(n)
    assert(type(n)=='number' and n==n and math.abs(n)<math.huge)
    self.hours=n
end
function animal:updateStress()
    if self:isWild() then return end
    local speed=getGameTime():getMultiplier()
    local calm=true
    if self:getHunger()>float(0.8) or self:getThirst()>float(0.8) then
        self:changeStress(float(speed/50000))
        calm=false
    end
    if self:shouldAnimalStressAboveGround() then
        self:changeStress(float(speed/10000))
        calm=false
    end
    if calm then self:changeStress(float(-speed/5500)) end
end
function condition:checkFertilizedTime()
    local owner=self.parent
    if owner.fertilized then owner.fertilized_time=owner.fertilized_time+1 end
    if owner.fertilized_time>owner:getFertilizedTimeMax() then
        owner.fertilized,owner.fertilized_time=false,0
    end
end
function condition:updateMilk()
    local owner=self.parent
    if self.profile.udder then
        if owner.can_milk then
self:setMilkQuantity(float(owner.milk+self:getMilkInc()))
if not owner.pregnant and calendarMillis()-owner.lastMilk>1814400000 then
    owner.can_milk=false
end
        else
self:setMilkQuantity(float(owner.milk-float(self:getMilkInc()/2)))
        end
    end
    if self:getMaxMilk()>0 and self:reduceHealthDueToMilk() then
        owner:setHealth(owner.health-float(self:getHealthLoss(10)*float(owner.milk/self:getMaxMilk())))
    end
end
function condition:updateWeight()
    if self.parent:getHunger()>0.8 then
        local weight=self.parent.weight
        self:setWeight(float(weight-float(weight/800)))
    end
end
function condition:checkOld()
    local owner=self.parent
    if not owner:isBaby() and self:getMaxAgeGeriatric()>0 and self:getGeriatricPercentage()>=float(0.95) then
        owner:setHealth(owner.health-float(0.1))
    end
end
function condition:hourGrow(meta)
    local owner=self.parent
    if owner.lastImpregnate>0 then owner.lastImpregnate=owner.lastImpregnate-1 end
    self:updateHungerAndThirst(meta)
    self:dropFeather(meta)
    self:updateHealth()
    if meta then self:eatAndDrinkAfterMeta() end
    self:updateMilk()
    if self:getBreed().woolType and self:getMaxWool()>0 then
        self:setWoolQuantity(math.min(self:getMaxWool(),float(self:getWoolQuantity()+self:getWoolInc())))
    end
    self:findFemaleToInseminate(nil)
    if meta and not self.animalToInseminate:isEmpty() then
        local list=self.animalToInseminate
        for i=0,list:size()-1 do list:get(i):fertilize(owner,false) end
        self.animalToInseminate:clear()
    end
    local zone=owner:getDZone()
    owner.smallEnclosure=zone~=nil and zone:getFullZoneSize()<(self.profile.minEnclosureSize or 0)
    if not meta then self:checkEggs(getGameTime():getCalender(),false) end
    self:checkFertilizedTime()
    self:checkOld()
    self:updateWeight()
end
function condition:growUp(meta)
    local owner=self.parent
    self.eggsToday=0
    if owner.pregnant then
        owner.pregnancy_time=owner.pregnancy_time+1
        if self.profile.udder then self:setCanHaveMilk(true) end
    end
    local period=self.currentStage:getAgeToGrow(owner)
    if period<=0 then return end
    local function growthStep(low,high,current)
        local change=float(float(high-low)/period)
        if owner.smallEnclosure then change=float(change/8) end
        return math.min(high,float(current+float(change*owner.health)))
    end
    self:setSize(growthStep(self:getMinSize(),self:getMaxSize(),owner.size))
    self:setWeight(growthStep(self:getMinWeight(),self:getMaxWeight(),owner.weight))
    self:checkPoop(meta,false)
    self.animalToInseminate:clear()
end
function condition:update()
    local owner=self.parent
    if not attached[owner] or not self.currentStage then return end
    local hour=getGameTime():getHour()
    local hourly=hour~=self.lastHourCheck
    if hourly then
        self.lastHourCheck=hour
        owner:setHoursSurvived(owner.hours+1)
    end
    local days=self:getDaysSurvived()
    local daily=owner.age<days
    if daily then
        owner.age=truncate(float(days+float(self:getAgeGrowModifier()-1)))
        owner:setHoursSurvived(owner.age*24)
    end
    if hourly then self:hourGrow(false) end
    if daily then self:growUp(false) end
    if self:checkStages() then return true end
    self:checkPregnancy()
    if self.eggsToday<owner:getEggsPerDay() and (self.eggTime or 0)==0 then
        self.eggTime=truncate(getGameTime():getCalender():getTimeInMillis()/1000)+ZombRand(43200)
    end
end
function animal:updateInternal()
    local trailer=self:getVehicle()
    if not attached[self] or not self.container and not trailer and not api.placedAnimal(self) then return end
    if trailer then self:getBehavior():update() end
    if self.data:update() then return end
    if self:isDead() then return end
    if api.placedAnimal(self) then
        self:checkZone()
        self:reattachBackToMom()
        api.runAnimalBehavior(self)
        self:respondToSound()
        AnimalInstanceManager.getInstance():update(self)
    end
    if self.pet_timer>0 then self.pet_timer=math.max(0,float(self.pet_timer-getGameTime():getMultiplier())) end
    self:updateStress()
    if api.placedAnimal(self) then
        self:updateLOS()
        self:updateLoopingSounds()
        self:updateVocalProperties()
    end
end
function animal:update()
    if loose[self] and self:isOnHook() then
        self:reattachBackToHook()
        self:ensureCorrectSkin()
        AnimalInstanceManager.getInstance():update(self)
        return
    end
    if attached[self] and not self:isDead() then self:updateInternal() end
end
local function updateCarried(item)
    local owner,inv=item.animal,item:getContainer()
    if not inv or not attached[owner] then return end
    owner.container,owner.square,owner.current=inv,nil,nil
    owner:update()
end
-- Even an empty AnimalInventoryItem remains scheduled. Ticks only
-- advance animals with an enrolled detached profile and a container.
local function pendingAnimal() return false end
local function worldAnimal() return true end
local function profileFor(owner)
    local def=catalog.getDef(owner.kind) or description(owner.kind)
    local breed=def:getBreedByName(owner.breed)
    if not breed then breed=description(owner.kind):getBreedByName(owner.breed) end
    local data={parent=owner,profile=def,stages=def.stages,breed=breed,lastHourCheck=getGameTime():getHour(),
        maleGenome=HashMap.new(),woolQty=0,animalToInseminate=ArrayList.new(),currentStageNbr=0,eggsToday=0}
    setmetatable(data,{__index=condition,__metatable=false})
    data:initStage()
    return data
end
do
    local records=setmetatable({},{__mode='k'})
    function AnimalData.new(owner,breed)
        if not loose[owner] or api.inMigration(owner) then return nil end
        local profile=owner:getAdef()
        if breed then
if not breed.getName or profile:getBreedByName(breed:getName())~=breed then return nil end
        else breed=profile:getRandomBreed() end
        if not breed then return nil end
        local data=profileFor(owner)
        data.breed=breed
        data.originalSize,data.hutch=1,-1
        for k,v in pairs(owner:getData()) do
if type(v)=='function' then data[k]=v end
        end
        records[data]=owner
        owner.female=profile.female==true or not profile.male and ZombRand(2)==0
        owner:getDescriptor().female=owner.female
        return data
    end
    function animal:setData(data)
        if not loose[self] or api.inMigration(self) or records[data]~=self or data.parent~=self then return end
        local breed=data:getBreed()
        if not breed or self:getAdef():getBreedByName(breed:getName())~=breed then return end
        self.data,self.breed=data,breed:getName()
    end
    function animal:copyFrom(other)
        if other==self or not loose[self] or not attached[other] or api.inMigration(self)
or self:getAnimalType()~=other:getAnimalType() or self:getItemID()~=0 then return end
        local d=AnimalData.new(self,other:getBreed())
        if not d then return end
        api.itemMethods.copyModData(self,other:getModData())
        self:setHoursSurvived(other:getHoursSurvived())
        local stats=self:getStats()
        stats:set(CharacterStat.HUNGER,other:getHunger())
        stats:set(CharacterStat.THIRST,other:getThirst())
        self.name,self.stress,self.acceptance=other.name,other.stress,other.acceptance
        self:setHealth(other:getHealth())
        self:setAnimalID(other:getAnimalID())
        self.pet_timer,self.fullGenome=other.pet_timer,other.fullGenome
        self.geneticDisorder,self.attachMother=other.geneticDisorder,other.attachMother
        for _,key in ipairs({'age','size','weight','milk','max_milk','lastMilk','can_milk','pregnant',
'pregnancy_time','lastPregnancy','lastImpregnate','fertilized','fertilized_time','preferred','clutch'}) do
self[key]=other[key]
        end
        for _,key in ipairs({'originalSize','woolQty','currentStageNbr','lastHourCheck','maleGenome','eggsToday'}) do
d[key]=other:getData()[key]
        end
        self:setData(d)
        self.wild,self.female=other.wild,other:isFemale()
        self:getDescriptor().female=self.female
    end
end
local function setAnimal(self,nextAnimal)
    assert(attached[nextAnimal],'expected a carried animal snapshot')
    if api.inMigration(nextAnimal) or api.placedAnimal(nextAnimal) or nextAnimal:getHutch() or nextAnimal:getVehicle()
        or nextAnimal:isOnHook() or api.boundHook and api.boundHook(nextAnimal) then return end
    self.animal=nextAnimal
    nextAnimal:setItemID(self:getID())
    self:initAnimalData()
end
local function initAnimalData(item)
    local owner=item.animal
    assert(attached[owner],'expected a carried animal snapshot')
    local name=owner:getCustomName()
    if not name or name=='' then
        name=nil
        if type(getText)=='function' then
name=getText('IGUI_Breed_'..owner:getBreed():getName())..' '..getText('IGUI_AnimalType_'..owner:getAnimalType())
        end
    end
    item.animalName=name
    item:setWeight(owner.base*owner:getAnimalSize())
    item[8]=item:getWeight()
    if item.setIcon and api.scriptTexture then
        local icon=owner:getInventoryIconTexture()
        if icon then item:setIcon(icon) end
    end
end
local function weight(item) return item.animalWeight or item[8] end
local function assignWeight(item,value) item.animalWeight=math.max(0,float(value)) end
local function bindAnimalItem(row)
    row.getWeight,row.setWeight=weight,assignWeight
    row.initAnimalData=initAnimalData
    row.setAnimal=setAnimal
    row.update=updateCarried
    row.finishupdate=pendingAnimal
    row.shouldUpdateInWorld=worldAnimal
end
api.bindAnimalItem=bindAnimalItem
AnimalInventoryItem={}
function AnimalInventoryItem.new(module,name,kind,spec)
    local item=api.constructLeaf(module,name,kind,spec)
    item.family='animal'
    item:setItemType(ItemType.ANIMAL)
    bindAnimalItem(item)
    local original=item.getName
    function item:getName() return self[19] or self.animalName or original(self) end
    return item
end
-- New script animals share the signed carried-item projection. Construction
-- is private to the VM and does not populate live or retained cell lists.
function animal:getObjectName() return 'Animal' end
function api.isDetachedAnimal(v) return attached[v]==true end
function animal:getNetworkCharacterAI() return api.animalMotionAI(self) end
-- Moving-object weight is independent of the profile's growth weight.
function animal:getWeight() return self.moveWeight or 1 end
function animal:setWeight(n) if api.looseAnimal(self) then self.moveWeight=float(n) end end
function animal:getNetworkSpeedMul()
    local t=IsoUtils.smoothstep(float(0.9),float(1.1),self:getNetworkCharacterAI().prediction.speed)
    return float(float(0.9)+float(float(0.20000005)*t))
end
function animal:sendExtraUpdateToClients() api.extraAnimalUpdate(self) end
function animal:setAnimalAttackingOnClient(on) self.isAttackingOnClient=on==true end
function animal:isAnimalRunningToDeathPosition()
    return isClient() and self:getNetworkCharacterAI():getAnimalPacket():isDead() and self:getHealth()>0
end
function animal:canRagdoll() return false end
function animal:allowsTwist() return false end
function animal:shouldBecomeZombieAfterDeath() return false end
function animal:isOnFloor() return self.onFloor==true end
function animal:setOnFloor(on)
    if api.looseAnimal(self) and not api.inMigration(self) then self.onFloor=on==true end
end
function animal:getDZone() return self.dZone end
function animal:setDZone(zone)
    if self.dZone then self.dZone:removeAnimal(self) end
    self.dZone=zone
    if zone then zone:addAnimal(self) end
end
function animal:getConnectedDZone()
    if not self.connectedDZone then self.connectedDZone=ArrayList.new() end
    return self.connectedDZone
end
function animal:isExistInTheWorld()
    return self.square~=nil and self.square:getMovingObjects():contains(self)
end
function animal:isOnHook() return self.onHook==true end
function animal:setOnHook(value)
    if not api.isDetachedAnimal(self) or api.inMigration and api.inMigration(self) then return end
    self.onHook=value==true
end
function animal:getHook() return api.boundHook(self) end
function animal:setHook(obj)
    if obj then
        assert(api.ownsButcherHook(obj),'expected a script-owned hook')
        if not obj:getAnimal() or obj:getAnimal()==self then obj:setAnimal(self) end
    else
        local current=api.boundHook(self)
        if current then current:setAnimal(nil) end
    end
end
function animal:reattachBackToHook()
    local x,y,z=self.attachBackToHookX or 0,self.attachBackToHookY or 0,self.attachBackToHookZ or 0
    if x==0 and y==0 or not self:getSquare() then return end
    local sq=self:getSquare():getCell():getGridSquare(x,y,z)
    local hook=sq and sq:getButcherHook()
    if not hook then return end
    hook:reattachAnimal(self)
    if self:getHook()==hook then self.attachBackToHookX,self.attachBackToHookY,self.attachBackToHookZ=0,0,0 end
end
function animal:getHutch() return self.hutch end
function animal:getAnimalZone() return self.animalZone end
function animal:setAnimalZone(zone)
    local bytes={}
    if zone then
        local b=ByteBuffer.allocate(16)
        GameWindow.WriteUUID(b,zone.id)
        b:flip()
        for i=1,16 do bytes[i]=b:get() end
    else
        for i=1,16 do bytes[i]=0 end
    end
    self.animalZone,self.zoneId=zone,bytes
end
function animal:hasAnimalZone() return self.animalZone~=nil end
function animal:isMoveForwardOnZone() return self.moveForwardOnZone==true end
function animal:setMoveForwardOnZone(on) self.moveForwardOnZone=boolean(on) end
function animal:setAgeDebug(value)
    self.data:setAge(math.max(truncate(value),self:getAdef().minAge or 0))
    self:setHoursSurvived(self:getAge()*24)
    self.data:init()
end
function animal:randomizeAge()
    local age=self:getAdef().minAgeForBaby or 0
    local limit=age+self:getData().currentStage:getAgeToGrow(self)-5
    self:setAgeDebug(limit>age and ZombRand(age,limit) or age)
end
function animal:hasUdder() return self:getAdef().udder==true end
function animal:canBeSheared() return self:getBreed().woolType~=nil and self:getData():getMaxWool()>0 end
function animal:readyToBeSheared() return self:getData():getWoolQuantity()>1 and self:canBeSheared() end
function animal:isAnimalSitting() return self.idleAction=='sit' end
function animal:isHeld() return self.heldBy~=nil end
function animal:haveHappyAnim() return (self:getAdef().happyAnim or 0)>0 end
function animal:canHaveEggs() return self:getEggsPerDay()>0 end
function animal:needMom() return self:getAdef().needMom==true end
function animal:getZoneAcceptance() return self.zoneAcceptance or 0 end
function animal:getMilkType() return self:getBreed().milkType end
function animal:setMaxSizeDebug()
    local stage=self.data.currentStage
    if stage then self:setAgeDebug(self:getAge()+stage:getAgeToGrow(self)-3) end
end
function animal:isAlerted() return self.alerted==true end
function animal:setIsAlerted(value) self.alerted=boolean(value) end
function animal:shouldFollowWall() return self.followWall==true end
function animal:setShouldFollowWall(value) self.followWall=boolean(value) end
function animal:updateZoneAcceptance()
    if not self:getConnectedDZone():isEmpty() and self:getZoneAcceptance()<100 then
        self.zoneAcceptance=math.min(100,float(self:getZoneAcceptance()+float(getGameTime():getMultiplier()/1000)))
    end
end
function animal:checkZone()
    if (self.zoneCheckTimer or 0)>0 then
        self.zoneCheckTimer=float(self.zoneCheckTimer-getGameTime():getMultiplier())
        return
    end
    self.zoneCheckTimer=2000
    self:setDZone(DesignationZoneAnimal.getZoneF(self:getX(),self:getY(),self:getZ(),self:getCell()))
    local connected=self:getConnectedDZone()
    connected:clear()
    DesignationZoneAnimal.getAllDZones(connected,self:getDZone(),nil)
    if not connected:isEmpty() then self:setWild(false) end
    self:updateZoneAcceptance()
end
function animal:getRandomSquareInZone()
    local zones=self:getConnectedDZone()
    if zones:isEmpty() then return nil end
    local zone=zones:get(ZombRand(zones:size()))
    if api.scratchCell(self:getCell()) then
        if zone.w<=2 or zone.h<=2 then return nil end
        return self:getCell():getGridSquare(zone.x+1+ZombRand(zone.w-2),zone.y+1+ZombRand(zone.h-2),zone.z)
    end
    return zone:getRandomSquare()
end
function animal:findMotherAndAttach(collection)
    local it=collection:iterator()
    while it:hasNext() do
        local a=it:next()
        if a~=self and loose[a] and a:getAnimalID()==self.attachMother then
self:setMother(a)
self.attachMother,self.motherId=0,a:getAnimalID()
return true
        end
    end
    return false
end
function animal:reattachBackToMom()
    if not loose[self] or not self:isExistInTheWorld() then return end
    if self.attachMother==0 and (not self.mother or not self.mother:isExistInTheWorld()) then
        self.attachMother=self.motherId or 0
    end
    if self.attachMother<=0 then return end
    if (self.attachTimer or 0)<50 then
        self.attachTimer=float((self.attachTimer or 0)+getGameTime():getMultiplier())
        return
    end
    self.attachTimer=0
    local connected=self:getConnectedDZone()
    for i=0,connected:size()-1 do
        if self:findMotherAndAttach(connected:get(i):getAnimalsInZone()) then return end
    end
    self:findMotherAndAttach(self:getCell():getObjectList())
end
function animal:unloaded()
    self:updateLastTimeSinceUpdate()
    local d=self:getData()
    if d:getAttachedTree() then self.attachBackToTreeX,self.attachBackToTreeY=d:getAttachedTreeX(),d:getAttachedTreeY() end
    d:setAttachedTree(nil)
end
function animal:removeFromUpdateLists()
    if loose[self] then AnimalInstanceManager.getInstance():remove(self) end
end
function animal:removeFromWorld()
    if not loose[self] or api.inMigration(self) then return end
    api.releaseAnimalSound(self)
    self:unloaded()
    AnimalManagerMain.getInstance():removeFromWorld(self)
    api.releasePopulationAnimal(self)
    self.heldBy,self.alertedChr,self.drinkFromTrough,self.eatFromTrough=nil,nil,nil,nil
    self.followingWall=false
end
function animal:delete()
    if not loose[self] or self:getVehicle() or api.inMigration(self) or self:getContainer() or self:getHutch() or self:isOnHook() then return end
    self:removeFromWorld()
    self.square,self.current=nil,nil
    self:removeFromUpdateLists()
end
function animal:remove()
    if not loose[self] or self:getVehicle() or api.inMigration(self) or self:getContainer() or self:getHutch() or self:isOnHook() then return end
    if self:getMother() then self:getMother():removeBaby(self) end
    local player=self:getData():getAttachedPlayer()
    if api.isPreviewActor(player) then player:getAttachedAnimals():remove(self) end
    self:getData():setAttachedPlayer(nil)
    self:delete()
end
function animal:addToWorld() return api.enterPopulation(self) end
do
    -- Only actor-created characters receive mutable attachment lists and
    -- signed scratch inventory interactions. Never award a remote profile.
    local companions,lastPet=setmetatable({},{__mode='k'}),setmetatable({},{__mode='k'})
    function api.installAnimalInteraction(character)
        function character:getAttachedAnimals()
local list=companions[self]
if not list then list=ArrayList.new() companions[self]=list end
return list
        end
        function character:petAnimal()
if not api.isPreviewActor(self) then return end
local stamp=getGameTime():getCalender():getTimeInMillis()
if stamp-(lastPet[self] or 0)<=3600000 then return end
lastPet[self]=stamp
local stats=self:getStats()
stats:remove(CharacterStat.STRESS,ZombRandFloat(0.15,0.35))
stats:remove(CharacterStat.UNHAPPINESS,ZombRandFloat(15,35))
stats:remove(CharacterStat.PAIN,ZombRandFloat(15,35))
stats:remove(CharacterStat.BOREDOM,ZombRandFloat(15,35))
        end
    end
    local function interact(a,chr)
        return loose[a] and not a:isDead() and not a:isOnHook() and not api.inMigration(a)
and api.isPreviewActor(chr) and chr.getXp and Perks.Husbandry
    end
    function animal:shearAnimal(chr,shear)
        local perk=interact(self,chr)
        local sq=self:getCurrentSquare()
        if not perk or not api.placedAnimal(self) or not api.scratchSquare(sq) or not api.isDropSquare(sq)
or not api.editablePreview(shear) or shear:isBroken() or shear:getWorldItem()
or shear:getOutermostContainer()~=chr:getInventory() then return false end
        local inv=shear:getContainer()
        if not api.isScratchContainer(inv) or not inv:getItems():contains(shear) then return false end
        local drain=shear:IsDrainable()
        if drain and shear:getCurrentUsesFloat()<=0 then return false end
        local data=self:getData()
        local quantity=data:getWoolQuantity()
        local kind=self:getBreed():getWoolType()
        if quantity<1 or self:getAge()<200 or not kind or kind=='' then return false end
        local wool=InventoryItemFactory.CreateItem(kind)
        if not wool or not api.editablePreview(wool)
or sq:AddWorldInventoryItem(wool,ZombRandFloat(0,0.8),ZombRandFloat(0,0.8),0)~=wool then return false end
        data:setWoolQuantity(float(quantity-1))
        if ZombRand(truncate(shear:getConditionLowerNormal()))==0 then shear:setCondition(shear:getCondition()-1) end
        if drain then shear:Use() end
        chr:getXp():AddXP(perk,ZombRand(2,5))
        local level=chr:getPerkLevel(perk)
        if level<=5 and ZombRand(level+3)==0 then
self:changeStress(float(ZombRandFloat(6-level*2,6-level*6)/8))
        end
        return true
    end
    function animal:petAnimal(chr)
        local perk=interact(self,chr)
        if not perk then return end
        if self.pet_timer==0 then
local skill=chr:getPerkLevel(perk)
self:changeStress(float(ZombRand(-11,-7)-skill))
self:setDebugAcceptance(chr,math.min(100,float(self:getAcceptanceLevel(chr)+ZombRand(2,7))))
self.pet_timer=ZombRand(15000,25000)-skill*200
chr:getXp():AddXP(perk,ZombRand(5,10))
        end
        chr:petAnimal()
    end
    function animal:feedFromHand(chr,item)
        local perk=interact(self,chr)
        if not perk or not api.editablePreview(item) then return end
        local inv=item:getContainer()
        if not api.isScratchContainer(inv) or item:getOutermostContainer()~=chr:getInventory()
or not inv:getItems():contains(item) or item:getWorldItem() then return end
        local fc=item:getFluidContainer()
        local amount=fc and fc:getAmount()
        local uses=item:getCurrentUses()
        local portion=item.food and item:getHungChange()
        self:getData():eatItem(item,false)
        if item:getContainer()==inv and (not fc or fc:getAmount()==amount)
and item:getCurrentUses()==uses and (not item.food or item:getHungChange()==portion) then return end
        chr:getXp():AddXP(perk,ZombRand(4,10))
        self:changeStress(float(ZombRand(-4,-1)-float(chr:getPerkLevel(perk)/5)))
        self:setDebugAcceptance(chr,math.min(100,float(self:getAcceptanceLevel(chr)+ZombRand(1,4))))
    end
    function animal:addDebugBucketOfMilk(chr)
        if not interact(self,chr) then return nil end
        local milk=Fluid.Get(self:getMilkType())
        if not milk then return nil end
        local item=InventoryItemFactory.CreateItem('Base.BucketEmpty')
        if not item or not api.editablePreview(item) then return nil end
        local fc=item:getFluidContainer()
        if not fc or not api.writableFluid(fc) or not fc:canAddFluid(milk) then return nil end
        fc:addFluid(milk,fc:getCapacity())
        return item
    end
    function animal:milkAnimal(chr,bucket)
        local perk=interact(self,chr)
        if not perk or not api.editablePreview(bucket) or bucket:getOutermostContainer()~=chr:getInventory()
or bucket:getWorldItem() or not self:canBeMilked() then return nil end
        local milk=Fluid.Get(self:getMilkType())
        local fc=bucket:getFluidContainer()
        if not milk or not fc or not api.writableFluid(fc) or fc:isFull() or not fc:canAddFluid(milk) then return nil end
        local room=chr:getFreeInventoryCapacity()
        if chr:isEquipped(bucket) then room=float(room/float(0.3)) end
        local qty=math.min(float(0.1),room)
        if qty<=0 or self.milk<qty then return nil end
        local previous=fc:getAmount()
        fc:addFluid(milk,qty)
        local amount=float(fc:getAmount()-previous)
        if amount<=0 then return nil end
        local d=self:getData()
        d:updateLastTimeMilked()
        d:setCanHaveMilk(true)
        d:setMilkQuantity(float(self.milk-amount))
        self.milkRemoved=self.milkRemoved+1
        chr:getXp():AddXP(perk,ZombRand(2,5))
        local level=chr:getPerkLevel(perk)
        if level<=5 and ZombRand(level+3)==0 then
self:changeStress(float(ZombRandFloat(6-level*2,6-level*6)/8))
        end
        if self.milkRemoved>=50 then
self.milkRemoved=0
local max=d:getMaxMilk()
d:setMaxMilkActual(math.min(float(self.max_milk+float(max*float(0.001))),float(max*float(1.3))))
        end
        return bucket
    end
end
function animal:getNestBoxIndex() return self.nestBox or -1 end
function animal:needHutch()
    local h=self:getAdef().hutches
    return h~=nil and not h:isEmpty()
end
function animal:canBePutInHutch(hutch)
    local h=self:getAdef().hutches
    return h~=nil and h:contains(hutch.type)
end
function condition:getRegionHutch()
    local zones=self.parent:getConnectedDZone()
    for i=0,zones:size()-1 do
        local all=zones:get(i):getHutchsConnected()
        for j=0,all:size()-1 do
local h=all:get(j)
if self.parent:canBePutInHutch(h) then return h end
        end
    end
end
function animal:getEggsPerDay() return self:getAdef().eggsPerDay or 0 end
function animal:addEgg(meta)
    if not attached[self] or self:hasGeneticDisorder('noeggs') or self:isDead() or self:isOnHook()
        or api.inMigration(self) or self.vehicle or not self:getAdef().eggType then return false end
    if self.hutch then return api.isHutch(self.hutch) and self.hutch:addAnimalInNestBox(self) end
    local inv=self:getContainer()
    if inv then
        if not api.isScratchContainer(inv) then return false end
        local rows=inv:getItems()
        for i=0,rows:size()-1 do
local carried=rows:get(i)
if api.editablePreview(carried) and carried.animal==self and carried:getContainer()==inv then
    local egg=self:createEgg()
    return egg~=nil and inv:AddItem(egg)==egg
end
        end
        return false
    end
    if not loose[self] then return false end
    local tile=self:getSquare()
    if meta and not self:getConnectedDZone():isEmpty() then tile=self:getRandomSquareInZone() end
    if not api.scratchSquare(tile) or tile:getCell()~=self:getCell() or not api.isDropSquare(tile) then return false end
    local egg=self:createEgg()
    if not egg or not api.canUnloadResource(tile,egg) then return false end
    if tile:AddWorldInventoryItem(egg,ZombRandFloat(0,0.5),ZombRandFloat(0,0.5),0)~=egg then return false end
    tile:getCell():addToProcessItems(egg)
    return true
end
function condition:checkEggs(cal,meta)
    local a=self.parent
    if not attached[a] or a:isWild() or a:isDead() or a:getEggsPerDay()<=0 or api.inMigration(a) then return end
    local now=truncate(cal:getTimeInMillis()/1000)
    if meta and self.eggsToday<a:getEggsPerDay() and (self.eggTime or 0)==0 then self.eggTime=now-10 end
    if self:haveLayingEggPeriod() then
        if not self:isInLayingEggPeriod(cal) then self.clutchSizeDone=false return end
        if (self.profile.minClutchSize or 0)>0 and SandboxVars.AnimalMatingSeason~=false then
if not self.clutchSizeDone and (a.clutch or 0)==0 then
    a.clutch,self.clutchSizeDone=self:calcClutchSize(),true
end
if (a.clutch or 0)==0 then return end
        end
    end
    if not self.eggTime or self.eggTime<=0 or now<=self.eggTime then return end
    local h=self.profile.hutches and self:getRegionHutch()
    local placed
    if api.isHutch(h) and h:isOpen() and not a:getHutch() and h:haveRoomForNewEggs() then
        if not meta then a:getBehavior():callToHutch(nil,true) return end
        placed=h:addMetaEgg(a) or a:addEgg(true)
    else placed=a:addEgg(false) end
    if placed then self.eggsToday,self.eggTime=self.eggsToday+1,0 end
end
function animal:debugForceEgg()
    if not loose[self] or api.inMigration(self) then return end
    local cal=getGameTime():getCalender()
    local data=self:getData()
    data.eggsToday,data.eggTime=0,truncate(cal:getTimeInMillis()/1000)-10
    data:checkEggs(cal,false)
end
function animal:createEgg()
    local profile=self:getAdef()
    if not profile.eggType or profile.eggType=='' then return nil end
    local egg=InventoryItemFactory.CreateItem(profile.eggType)
    if not api.editablePreview(egg) or not egg.food then return nil end
    if self:isFemale() and self:getData():isFertilized() then
        local hunger=float(float(0.07)*float(1+float(self:getEggGeneMod()/2)))
        hunger=float(hunger-float(hunger*2))
        egg:setFertilized(true)
        egg.motherId=self:getAnimalID()
        egg:setTimeToHatch(profile.timeToHatch or 0)
        egg:setAnimalHatch(profile.babyType)
        egg:setBaseHunger(hunger)
        egg:setHungChange(hunger)
        egg:setAnimalHatchBreed(self:getBreed():getName())
        egg.eggGenome=AnimalGene.initGenesFromParents(self.fullGenome,self:getData().maleGenome)
    end
    if self.clutch>0 then self.clutch=self.clutch-1 end
    return egg
end
function api.writeEgg(x,b)
    local genome=x.eggGenome
    assert(genome and genome:size()<=128,'missing egg traits')
    b:putInt(x:getTimeToHatch())
    b:putInt(x:getFertilizedTime())
    GameWindow.WriteString(b,x:getAnimalHatch())
    GameWindow.WriteString(b,x:getAnimalHatchBreed())
    b:putInt(genome:size())
    local it=genome:entrySet():iterator()
    while it:hasNext() do
        local entry=it:next()
        local trait=entry:getValue()
        assert(trait.name==entry:getKey(),'invalid egg trait')
        gene.save(trait,b,false)
    end
    b:putInt(x.motherId or 0)
end
function api.readEgg(p,b)
    p.timeToHatch,p.fertilizedTime=b:getInt(),b:getInt()
    p.animalHatch,p.animalHatchBreed=GameWindow.ReadString(b),GameWindow.ReadString(b)
    local count=b:getInt()
    assert(count>=0 and count<=128,'invalid egg trait count')
    local genome=LinkedHashMap.new()
    for i=1,count do
        local field=pair()
        field:load(b,251,false)
        assert(field.name and field.name~='' and not genome:containsKey(field.name),'invalid egg trait')
        genome:put(field.name,field)
    end
    p.eggGenome,p.motherId=genome,b:getInt()
end
function animal:getEggGeneMod()
    local gene=self:getUsedGene('eggSize')
    if not gene then return 1 end
    return self:hasGeneticDisorder('smalleggs') and float(0.1) or gene.currentValue
end
function animal:getMother() return self.mother end
function animal:getBabies() return self.babies end
function animal:removeBaby(baby) if self.babies then self.babies:remove(baby) end end
function animal:setMother(mother)
    assert(mother~=self and attached[mother],'expected a detached mother')
    self.mother=mother
    if not mother.babies then mother.babies=ArrayList.new() end
    local children=mother.babies
    for i=0,children:size()-1 do
        local prior=children:get(i)
        if prior==self or prior:getAnimalID()==self:getAnimalID() then mother:removeBaby(prior); break end
    end
    children:add(self)
end
function animal:addBaby()
    if not loose[self] or self:isDead() or self.vehicle or self:getContainer() or self:isHeld() then return nil end
    local kind=self:getBabyType()
    local def=kind and catalog.getDef(kind)
    if not def then return nil end
    local breed=def:getBreedByName(self:getBreed():getName())
    local baby=IsoAnimal.new(self:getCell(),math.floor(self:getX()),math.floor(self:getY()),math.floor(self:getZ()),kind,breed)
    if not baby then return nil end
    local state=self:getData()
    baby.fullGenome=AnimalGene.initGenesFromParents(self:getFullGenome(),state.maleGenome)
    collectFlags(baby)
    baby:getData():initSize()
    if baby:hasGeneticDisorder('dieatbirth') then
        baby:setHealth(0)
    elseif api.placedAnimal(self) then
        -- Migrating groups and nests manage their own children. Only a
        -- world resident may add a newborn to the detached cell registry.
        if baby:getCurrentSquare()~=self:getCurrentSquare() or not baby:addToWorld() then return nil end
    end
    state:updateLastPregnancyTime()
    state.maleGenome=nil
    state:setFertilized(false)
    if self:getAdef().udder then state:setCanHaveMilk(true) state:updateLastTimeMilked() end
    baby:setMother(self)
    baby.motherId=self:getAnimalID()
    baby:setIsInvincible(self:isInvincible())
    return baby
end
-- Keep reproduction and age transitions on VM-owned animals. The
-- inventory branch removes only the signed scratch item holding this exact
-- actor. It never substitutes an arbitrary loose or live world item.
do
    local function fertility(a)
        local n=selectValue(a,'fertility',0)
        if a:hasGeneticDisorder('poorfertility') then n=1 end
        if a:hasGeneticDisorder('fertile') then n=100 end
        if a:hasGeneticDisorder('sterile') then n=0 end
        return float(n*float(1-a:getData():getGeriatricPercentage()))
    end
    function animal:fertilize(male,force)
        if not loose[self] or self:isDead() or api.inMigration(self) then return end
        if male and (not loose[male] or male:isDead() or api.inMigration(male)) then return end
        if not force then
if not male then return end
local threshold=float(float(fertility(male)*fertility(self))*100)
male.lastImpregnate=24
male:getData().animalToInseminate=ArrayList.new()
if ZombRand(100)>threshold then return end
        end
        local d=self:getData()
        d:setMaleGenome((male or self):getFullGenome())
        if (d.profile.eggsPerDay or 0)>0 then d:setFertilized(true) d:setFertilizedTime(1)
        else d:setPregnancyTime(0) d:setPregnant(true) end
    end
    function condition:findFemaleToInseminate(cal)
        local a,mate=self.parent,self.profile.mate
        if not loose[a] or not a:getCurrentSquare() or not self.animalToInseminate:isEmpty() or a:isFemale()
or not mate or mate=='' or self:getDaysSurvived()<a:getMinAgeForBaby()
or self:getLastImpregnatePeriod(cal)~=0 then return end
        local connected=a:getConnectedDZone()
        for i=0,connected:size()-1 do
local it=connected:get(i):getAnimalsInZone():iterator()
while it:hasNext() do
    local f=it:next()
    if f~=a and loose[f] and mate==f:getAnimalType() and f:getData():canBePregnant() then
        self.animalToInseminate:add(f)
    end
end
        end
    end
    function condition:tryInseminateInMeta(cal)
        if self.parent:isFemale() then return end
        self:findFemaleToInseminate(cal)
        local candidates=self.animalToInseminate
        if not candidates:isEmpty() then
candidates:get(ZombRand(candidates:size())):fertilize(self.parent,false)
        end
    end
    function condition:checkStages()
        local a=self.parent
        for i=0,self.stages:size()-1 do
local stage=self.stages:get(i)
if stage.stage==a.kind and self:getDaysSurvived()>=stage:getAgeToGrow(a) then
    if stage.nextStage then
        local kind=stage.nextStage
        if not a:isFemale() then kind=stage.nextStageMale end
        return self:grow(kind)
    end
    break
end
        end
    end
    function condition:grow(kind)
        local source=self.parent
        local def=kind and catalog.getDef(kind)
        if not def or not attached[source] or api.inMigration(source) or source:isDead() or source:getHutch() then return end
        local inv,trailer=source:getContainer(),source:getVehicle()
        local carried
        if inv then
if not api.isScratchContainer(inv) then return end
local list=inv:getItems()
for i=0,list:size()-1 do
    local item=list:get(i)
    if api.editablePreview(item) and item.animal==source and item:getContainer()==inv then
        carried=item
        break
    end
end
if not carried then return end
        elseif not trailer and (not api.placedAnimal(source) or not api.scratchSquare(source:getSquare())) then return end
        local breed=def:getBreedByName(source:getBreed():getName())
        if not breed then return end
        local nextAnimal=IsoAnimal.new(source:getCell(),math.floor(source:getX()),math.floor(source:getY()),
math.floor(source:getZ()),kind,breed)
        if not nextAnimal then return end
        local d=nextAnimal:getData()
        d:setAge(self:getAge())
        nextAnimal:setHoursSurvived(self:getAge()*24)
        d.currentStageNbr=(self.currentStageNbr or 0)+1
        d.attachedPlayer=self.attachedPlayer
        d:setAttachedTree(self.attachedTree)
        local stats=nextAnimal:getStats()
        stats:set(CharacterStat.HUNGER,source:getHunger())
        stats:set(CharacterStat.THIRST,source:getThirst())
        nextAnimal.acceptance,nextAnimal.stress=source.acceptance,source.stress
        nextAnimal.fullGenome=source.fullGenome
        collectFlags(nextAnimal)
        d:initSize()
        nextAnimal:setCustomName(source:getCustomName())
        nextAnimal.female=source:isFemale()
        nextAnimal:getDescriptor().female=nextAnimal.female
        nextAnimal:setAnimalID(source:getAnimalID())
        if source:checkForChickenpocalypse(nextAnimal) or source:checkForWater() then return end
        local span=float(self:getMaxSize()-self:getMinSize())
        if span>0 then
local delta=float(float(self:getSize()-self:getMinSize())/span)
if delta>0.7 then d:setSize(float(d:getSize()*float(1+float(delta-float(0.7))))) end
        end
        nextAnimal:setIsInvincible(source:isInvincible())
        if carried then
if not api.removePreviewItem(carried) then return end
source.container=nil
        elseif trailer then
trailer:replaceGrownAnimalInTrailer(source,nextAnimal)
if nextAnimal:getVehicle()~=trailer then return end
        elseif not api.enterPopulation(nextAnimal) then return end
        if source.mother then source.mother:removeBaby(source) end
        source:delete()
        return true
    end
    local function drop(a,meta,item)
        local square
        if meta then
for i=1,1000 do
    square=a:getRandomSquareInZone()
    if square and square:isFree(false) then break end
end
        end
        square=square or a:getSquare()
        if api.scratchSquare(square) and api.isDropSquare(square) then
square:AddWorldInventoryItem(item,0,0,0,true)
        end
        return item
    end
    local function exceeds(a,field)
        local list,total=a:getConnectedDZone(),0
        for i=0,list:size()-1 do total=total+list:get(i)[field] end
        return total>math.floor(a:getDZone():getFullZoneSize()/2)
    end
    function condition:checkPoop(meta,force)
        local a,name=self.parent,self.profile.dung
        if not loose[a] or not name or name=='' then return end
        if not force and (ZombRand(100)>60 or a:isWild() or not a:getDZone() or a:getHutch()
or ZombRand(100)>(self.profile.dungChancePerDay or 50) or exceeds(a,'nbOfDung')) then return end
        if self:getMaxSize()<=0 then return end
        local dung=InventoryItemFactory.CreateItem(name)
        if not dung then return end
        local scale=float(float(a:isBaby() and 0.3 or 1)*float(self:getSize()/self:getMaxSize()))
        dung:setWeight(float(dung:getWeight()*scale))
        dung:setActualWeight(dung:getWeight())
        dung:setCustomWeight(true)
        return drop(a,meta,dung)
    end
    function condition:dropFeather(meta)
        local a,name=self.parent,self:getBreed().featherItem
        if not loose[a] or a:isWild() or not a:getDZone() or not name or name=='' or a:getHutch()
or exceeds(a,'nbOfFeather') or ZombRand(100)>=1 then return end
        local item=InventoryItemFactory.CreateItem(name)
        if item then return drop(a,meta,item) end
    end
end
function condition:eatAndDrinkAfterMeta()
    local a=self.parent
    if a:getVehicle() then return self:eatAndDrinkAfterMetaVehicle() end
    local connected=a:getConnectedDZone()
    if not loose[a] or connected:isEmpty() then return end
    local stats=a:getStats()
    local allowed={}
    for choice in (self.profile.eatTypeTrough or ''):gmatch('[^,]+') do allowed[choice]=true end
    for attempt=1,50 do
        if a:getHunger()<float(0.1) then break end
        local mother=a:getMother()
        if a:isBaby() and self.profile.eatFromMother and mother and mother:isExistInTheWorld()
and mother:getData():getMilkQuantity()>0.1 then
stats:remove(CharacterStat.HUNGER,0.2)
local data=mother:getData()
data:setMilkQuantity(float(data:getMilkQuantity()-ZombRandFloat(0.1,0.3)))
        else
local found=false
for i=0,connected:size()-1 do
    local zone=connected:get(i)
    if zone.troughs:isEmpty() and zone.foodOnGround:isEmpty() then break end
    if not zone.foodOnGround:isEmpty() then
        local floor=zone.foodOnGround:get(0)
        local item=floor:getItem()
        if item and (item.food and (allowed[item:getFoodType()] or allowed[item:getAnimalFeedType()])
            or item:IsDrainable() and allowed[item:getAnimalFeedType()]) then
            a.eatFromGround=floor
            self:eat()
            found=true
        end
    end
    for j=0,zone.troughs:size()-1 do
        local trough=zone.troughs:get(j)
        if self:canEatFromTrough(trough) then
            a.eatFromTrough=trough
            self:eat()
            found=true
            break
        end
    end
end
if not found then break end
        end
    end
    for attempt=1,50 do
        if a:getThirst()<float(0.1) then break end
        local found=false
        for i=0,connected:size()-1 do
local zone=connected:get(i)
if not zone.nearWaterSquares:isEmpty() then
    a.drinkFromRiver=zone.nearWaterSquares:get(0)
    self:drink()
    found=true
    break
elseif IsoPuddles and IsoPuddles.getInstance and IsoPuddles.getInstance():getPuddlesSize()>0.13 then
    a.drinkFromPuddle=a:getSquare()
    self:drink()
    found=true
    break
end
for j=0,zone.troughs:size()-1 do
    local trough=zone.troughs:get(j)
    if trough:getWater()>0 then
        a.drinkFromTrough=trough
        self:drink()
        found=true
        break
    end
end
if not found then break end
        end
        if not found then break end
    end
end
function animal:onDied(sender,body)
    local mother=self:getMother()
    if attached[mother] then mother:removeBaby(self) end
end
function animal:OnDeath()
    if loose[self] then api.fire('OnCharacterDeath',self) end
end
function animal:killed(player)
    local zone=self:getDZone()
    if not loose[self] or not self:isDead() or not zone then return end
    if player and (not api.isPreviewPlayer(player) or player:getCell()~=self:getCell()) then return end
    local animals=zone:getAnimalsConnected()
    for i=0,animals:size()-1 do
        local a=animals:get(i)
        if loose[a] and not api.inMigration(a) and a:getCell()==self:getCell() then
a:changeStress(ZombRandFloat(10,30))
if player then
    local dx,dy=a:getX()-player:getX(),a:getY()-player:getY()
    if dx*dx+dy*dy<100 then a:getBehavior():forceFleeFromChr(player) end
end
        end
    end
end
function animal:checkKilledByMetaPredator(hour)
    if not loose[self] or self:isDead() or self:isInvincible() or api.inMigration(self)
        or not api.scratchCell(self:getCell()) or self:getVehicle() or self:getContainer() or self:isOnHook() then return false end
    local enabled=getSandboxOptions():getOptionByName('AnimalMetaPredator')
    local def=self:getAdef()
    if not enabled or not enabled:getValue() or def.enterHutchTime==0 and def.exitHutchTime==0
        or not def:isInsideHutchTime(hour) then return false end
    local h=self:getHutch()
    if h and (not api.isHutch(h) or h:getAnimal(self:getData():getHutchPosition())~=self
        or not api.scratchSquare(h:getSquare()) or h:getSquare():getCell()~=self:getCell()) then return false end
    if not Rand.NextBool(not self:isFemale() and 150 or self:isBaby() and 45 or 90) then return false end
    local tile
    if h and not h:isDoorClosed() then
        h:killAnimal(self)
        if not self:isDead() then return false end
        h:setHutchDirt(h:getHutchDirt()+ZombRand(10,20))
        tile=h:getEntrySq()
    else
        tile=self:getCurrentSquare()
        self:setHealth(0)
        self:killed(nil)
        self:OnDeath()
    end
    if api.scratchSquare(tile) and tile:getCell()==self:getCell() then
        local chunk=tile:getChunk()
        if chunk then
for i=1,20 do
    chunk:addBloodSplat(float(tile:getX()+ZombRandFloat(-0.8,0.8)),float(tile:getY()+ZombRandFloat(-0.8,0.8)),tile:getZ(),ZombRand(8))
end
        end
    end
    return true
end
function animal:debugAgeAway(hours)
    if not loose[self] or self:isDead() or api.inMigration(self) then return end
    assert(type(hours)=='number' and hours%1==0 and hours>=0 and hours<=8760,'invalid animal time step')
    local cal,d=PZCalendar.getInstance(),self:getData()
    local stamp=calendarMillis()-hours*3600000
    self:setHoursSurvived(self:getHoursSurvived()+hours)
    d.lastHourCheck=getGameTime():getHour()
    for i=1,hours do
        d:hourGrow(true)
        cal:setTimeInMillis(stamp+i*3600000)
        if self:checkKilledByMetaPredator(cal:get(11)) then return end
    end
end
function animal:updateStatsAway(hours)
    if not loose[self] or self:isDead() or api.inMigration(self) then return end
    assert(type(hours)=='number' and hours%1==0 and hours>=0 and hours<=8760,'invalid animal time step')
    self.fromMeta=false
    if self:isWild() then return end
    self.zoneCheckTimer=0
    self:checkZone()
    local d=self:getData()
    local age=d:getAge()+math.floor(hours/24)*truncate(d:getAgeGrowModifier())
    self:setHoursSurvived(age*24)
    d.lastHourCheck=getGameTime():getHour()
    d:setAge(age)
    local cal=PZCalendar.getInstance()
    self.lastUpdateStamp=self.lastUpdateStamp or calendarMillis()
    for i=1,hours do
        d:hourGrow(true)
        self.lastUpdateStamp=self.lastUpdateStamp+3600000
        cal:setTimeInMillis(self.lastUpdateStamp)
        d:tryInseminateInMeta(cal)
        if cal:get(11)==0 then d:growUp(true) end
        d:checkEggs(cal,true)
        if self:checkKilledByMetaPredator(cal:get(11)) then return end
    end
    d:init()
end
function condition:checkPregnancy()
    local a=self.parent
    if not a.pregnant or a.pregnancy_time<=0 then return end
    if a:getStress()>80 and ZombRand(50)==0 then a.pregnant,a.pregnancy_time=false,0 end
    if a.pregnancy_time>=self:getPregnantPeriod() then
        local low,high=self.profile.minBaby,self.profile.maxBaby
        if not low or not high or low<0 or low>high or high>128 then return end
        a.pregnant,a.pregnancy_time=false,0
        local n=ZombRand(low,high+1)
        if a:getHealth()<0.5 then n=n*truncate(a:getHealth()) end
        for i=1,n do a:addBaby() end
    end
end
function animal:setIsRoadKill(flag) self.roadKill=boolean(flag) end
function animal:isRoadKill() return self.roadKill==true end
function animal:getLastCellSavedToX() return self.lastCellX or -2147483648 end
function animal:getLastCellSavedToY() return self.lastCellY or -2147483648 end
function animal:setLastCellSavedTo(x,y) self.lastCellX,self.lastCellY=truncate(x),truncate(y) end
function animal:updateLastTimeSinceUpdate() self.lastUpdateStamp=calendarMillis() end
function condition:getRandomTroughList()
    local result=ArrayList.new()
    local zones=self.parent:getConnectedDZone()
    for i=0,zones:size()-1 do result:addAll(zones:get(i):getTroughs()) end
    AnimalData.shuffleList(result)
    return result
end
function condition:callToTrough(trough)
    local a=self.parent
    if not a:isExistInTheWorld() or not trough or not trough:getSquare() then return end
    a:stopAllMovementNow()
    local dx,dy=trough:getX()-a:getX(),trough:getY()-a:getY()
    if dx~=0 or dy~=0 then a.direction=IsoDirections.fromAngle(dx,dy):ordinal() end
    if not self.troughPathTimer or self.troughPathTimer<=-1 then self.troughPathTimer=ZombRand(100,400) end
    self.troughToCheck=trough
end
do
    local function drinkFrom(data,source)
        local a=data.parent
        local boost=a:getThirstBoost()
        if boost<=0 then return end
        if source=='trough' then
local trough=a.drinkFromTrough
if not api.isTrough(trough) or trough:getWater()<=0 then return end
trough:removeWater(float(ZombRandFloat(0.4,0.6)/boost))
trough:updateLuaObject()
        elseif source=='ground' then
local drop=a.eatFromGround
local item=drop and drop:getItem()
if not item or not api.editablePreview(item) or item:getWorldItem()~=drop or not drop:hasFluid() then return end
drop:useFluid(float(2/boost))
        end
        a:getStats():remove(CharacterStat.THIRST,float(float(0.2)*boost))
        if a:getThirst()<float(0.1) or source=='ground' and not a.eatFromGround:hasFluid()
or source=='trough' and a.drinkFromTrough:getWater()<=0 then
data:resetEatingCheck()
        elseif a:getThirst()>float(0.1) then
a.idleAction='eat'
local n=data.profile.eatingTypeNbr or 0
if n>0 then a.eatingAnim='eat'..tostring(ZombRand(n)+1) end
        end
    end
    function condition:drinkFromGround() drinkFrom(self,'ground') end
    function condition:drinkFromRiver() drinkFrom(self,'river') end
    function condition:drinkFromPuddle() drinkFrom(self,'puddle') end
    function condition:drink()
        if self.parent.drinkFromRiver then self:drinkFromRiver()
        elseif self.parent.drinkFromPuddle then self:drinkFromPuddle()
        elseif self.parent.drinkFromTrough then drinkFrom(self,'trough') end
    end
end
function animal:GetAnimSetName() return self:getAdef().animset end
function animal:canUseCurrentPoseForCorpse()
    return not self:isOnHook() and api.canUseCorpsePose(self)
end
function animal:onAnimPlayerCreated(player)
    assert(loose[self] and not player:getIsoGameCharacter(),'expected an unbound animation player')
    player:setIsoGameCharacter(self)
    player:setTwistBones('Bip01_Head')
    player:setCounterRotationBone('Bip01')
end
function animal:getAnimationPlayer()
    if not loose[self] then return end
    local state=self:getBehavior()
    if not state.anim then
        state.anim=api.newAnimalAnimationPlayer(self)
    end
    return state.anim
end
function animal:hasAnimationPlayer() return loose[self]==true and self:getBehavior().anim~=nil end
function animal:calculateShadowParams(out) return IsoGameCharacter.calculateShadowParams(self,out) end
function animal:ensureCorrectSkin()
    if not loose[self] then return end
    local texture=self:getAdef().textureSkinned
    if not texture or texture=='' or self:getModData().skinned~=true then return end
    local visual=self:getAnimalVisual()
    if (visual:getSkinTexture() or ''):lower()==texture:lower() then return end
    visual:setSkinTextureName(texture)
    local state=self:getBehavior()
    if state.model then state.model:reset() state.model=nil end
    state.refreshModel=true
end
function animal:getModelInstance()
    if not loose[self] then return end
    local visual,state=self:getAnimalVisual(),self:getBehavior()
    local model,script=visual:getModel(),visual:getModelScript()
    if state.model and (state.refreshModel or state.model.model~=model or state.model.modelScript~=script) then
        state.model:reset() state.model=nil
    end
    if not model or not model.isReady or not model:isReady() then return end
    if not state.model then
        local player=self:getAnimationPlayer()
        player:setModel(model)
        state.model=ModelManager.instance:newInstance(model,self,player)
        state.model.modelScript=script
        state.refreshModel=nil
    end
    return state.model
end
function animal:getAttachmentWorldPos(name,out)
    local model=self:getModelInstance()
    local point=model and model:getAttachmentById(name)
    if not point then return end
    local matrix=HelperFunctions.getMatrix()
    ModelInstanceRenderData.makeAttachmentTransform(point,matrix)
    ModelInstanceRenderData.applyBoneTransform(model,point:getBone(),matrix)
    local angle=-model.animPlayer:getRenderedAngle()
    local scale=float(1.5*self:getAnimalSize())
    local c,s=float(math.cos(angle)),float(math.sin(angle))
    local x,y,z=float(-matrix.m30*scale),float(matrix.m31*scale),float(matrix.m32*scale)
    HelperFunctions.returnMatrix(matrix)
    local height=float(self:getZ()+y)
    local wx=float(self:getX()+float(float(c*x)+float(s*z)))
    local wy=float(self:getY()+float(float(c*z)-float(s*x)))
    local wz=float(math.floor(height)+float((float(height+32)%1)/float(2.44949)))
    return (out or Position3D.new()):set(wx,wy,wz)
end
function animal:getAdvancedAnimator()
    if not loose[self] then return end
    local state=self:getBehavior()
    if not state.animator then
        local controller=AdvancedAnimator.new()
        controller:init(self,self:GetAnimSetName())
        state.animator=controller
    end
    return state.animator
end
function animal:getGameVariablesInternal()
    local state=self:getBehavior()
    if not state.variables then
        state.variables=AnimationVariableSource.new()
        self:registerVariableCallbacks()
    end
    return state.variables
end
function animal:registerVariableCallbacks()
    local vars=self:getBehavior().variables
    if not vars then self:getGameVariablesInternal() return end
    local function read(key,getter)
        vars:setVariable(key,false,function() return getter(self) end,nil,nil)
    end
    read('bdead',self.isDead)
    read('isAnimalEating',self.isAnimalEating)
    read('isAnimalAttacking',self.isAnimalAttacking)
    read('hasAnimalZone',self.hasAnimalZone)
    read('isAlerted',self.isAlerted)
    read('shouldFollowWall',self.shouldFollowWall)
    local function field(key,initial)
        vars:setVariable(key,initial,function() return self[key] or initial end,
function(v) self[key]=v~='' and v or nil end,nil)
    end
    field('idleAction','')
    field('sittingAnim','')
    field('animalRunning',false)
    field('bMoving',false)
    field('bPathfind',false)
    read('onhook',self.isOnHook)
end
for _,name in ipairs({'getVariable','getVariableString','getVariableBoolean','getVariableFloat',
    'getGameVariables','isVariable','containsVariable','setVariable','clearVariable','clearVariables'}) do
    animal[name]=function(self,...)
        local vars=self:getGameVariablesInternal()
        return vars[name](vars,...)
    end
end
function animal:debugRandomIdleAnim()
    local def=self:getAdef()
    if self:isAnimalSitting() and def.sittingTypeNbr>0 then
        self:setVariable('sittingAnim','sit'..ZombRand(1,def.sittingTypeNbr+1))
    else self:setVariable('idleAction','idle'..ZombRand(1,def.idleTypeNbr+1)) end
end
function animal:debugRandomHappyAnim()
    self:setVariable('idleAction','happy'..ZombRand(1,self:getAdef().happyAnim+1))
end
function animal:debugForceSit()
    local state=self:getBehavior()
    local when=truncate(getGameTime():getCalender():getTimeInMillis()/1000)-10
    if self:isAnimalSitting() then state.sitOutTime,state.sitInTime=when,0
    else state.sitInTime,state.sitOutTime=when,when+36000 end
    state:checkSit()
end
function animal:getCell() return self.cell or getCell() end
function animal:isAnimal() return true end
function animal:getModData()
    if not self.modData then self.modData={} end
    return self.modData
end
function animal:setModData(t) assert(type(t)=='table') self.modData=t end
function animal:shouldBeSkeleton() return self.skeleton==true end
function animal:setShouldBeSkeleton(value) self.skeleton=boolean(value) end
function animal:getBloodQuantity()
    local def,weight=self:getAdef(),self:getData():getWeight()
    local numerator=float(weight-def.minWeight)
    local denominator=float(def.maxWeight-weight)
    if denominator==0 then return (def.minBlood+(def.maxBlood-def.minBlood)*(numerator/denominator))/100 end
    local part=float(numerator/denominator)
    return float(float(def.minBlood+float(float(def.maxBlood-def.minBlood)*part))/100)
end
function animal:getFeatherItem() return self:getBreed().featherItem end
function animal:getFeatherNumber()
    local item=self:getFeatherItem()
    local limit=self:getBreed().maxFeather or 0
    if self:isBaby() or not item or item=='' or limit<=0 then return 0 end
    return truncate(float(limit*self:getAnimalSize()))
end
function animal:checkForWater()
    local square=self:getSquare()
    return square~=nil and square.isWaterSquare~=nil and square:isWaterSquare()
end
function animal:checkForChickenpocalypse(replacing)
    local square=self:getSquare()
    if not square then return false end
    local cell=self:getCell()
    for x=square:getX()-4,square:getX()+3 do
        for y=square:getY()-4,square:getY()+3 do
local sq=cell:getGridSquare(x,y,square:getZ())
local list=sq and (sq.getAnimals and sq:getAnimals() or sq.getMovingObjects and sq:getMovingObjects())
if list then
    for i=0,list:size()-1 do
        local other=list:get(i)
        if attached[other] and other~=self and other~=replacing and other:getAnimalID()==self:getAnimalID() then
            return true
        end
    end
end
        end
    end
    return false
end
function animal:initAge()
    self.data:setAge(math.max(1,self.data.profile.minAge or 0))
    self:setHoursSurvived(self.data:getAge()*24)
end
function animal:initStress()
    local field=self:getUsedGene('stress')
    local base=ZombRandFloat(0.01,0.15)
    local modifier=field and float(float(1-field.currentValue)+1) or 1
    if not self:isBaby() then base=float(base+float(getGameTime():getWorldAgeDaysSinceBegin()*float(0.005))) end
    self.stress=math.min(70,float(float(modifier*base)*100))
end
do
    -- Walking is confined to complete script-owned cell tiles. A sparse observation
    -- cannot establish a clear edge and cannot acquire a member of this population.
    local routes=setmetatable({},{__mode='k'})
    local function face(a,target)
        local dx,dy=target:getX()-a:getX(),target:getY()-a:getY()
        if dx~=0 or dy~=0 then a.direction=IsoDirections.fromAngle(dx,dy):ordinal() end
    end
    local function live(a)
        return loose[a] and api.placedAnimal(a) and not api.inMigration(a) and not a:isDead()
and not a:isHeld() and not a:getContainer() and not a:getHutch() and not a:isOnHook()
and api.scratchSquare(a.current) and a.current==a.square and a:isExistInTheWorld()
    end
    local function linked(a,tile)
        if not api.scratchSquare(tile) or a:getCell()~=tile:getCell() then return false end
        local data=a:getData()
        local player=data:getAttachedPlayer()
        if player then
if not api.isPreviewActor(player) then return false end
local square=player:getCurrentSquare()
if not square or square:getCell()~=tile:getCell() or square:DistToProper(tile)>15 then return false end
        end
        if data:getAttachedTree() then
local dx,dy=data:getAttachedTreeX()-tile:getX(),data:getAttachedTreeY()-tile:getY()
if dx*dx+dy*dy>225 then return false end
        end
        return true
    end
    local idle,walking,climbing,alerted,zoneMovement,wall,searching
    local function fenceEdge(a,from,to)
        if not climbing or not a:canClimbFences() or not linked(a,to) or not api.scratchSquare(from)
or from:getCell()~=to:getCell() or from:getZ()~=to:getZ()
or not api.observedTile(from) or not api.observedTile(to) then return end
        local dx,dy=to:getX()-from:getX(),to:getY()-from:getY()
        if math.abs(dx)+math.abs(dy)~=1 then return end
        local dir=IsoDirections.fromAngle(dx,dy)
        local edge=(dx<0 or dy<0) and from or to
        if not edge:has(dx==0 and IsoFlagType.HoppableN or IsoFlagType.HoppableW)
or from:isWindowTo(to) or from:isDoorBlockedTo(to) or to:isDoorBlockedTo(from)
or from:isStairBlockedTo(to) or to:isStairBlockedTo(from) or not to:TreatAsSolidFloor() then return end
        local obj=from:getHoppableTo(to)
        if not obj or not obj:getSprite() then return end
        local except=ArrayList.new()
        except:add(obj:getSprite():getName())
        if not edge:getWallExcludingList(dx==0,except) then return dir end
    end
    local function clear(a,from,to)
        if not linked(a,to) then return false end
        if from:isHoppableTo(to) then return fenceEdge(a,from,to)~=nil end
        return from:canReachTo(to) and not to:isWindowTo(from) and not to:isBlockedTo(from)
    end
    function animal:canGoThere(sq) return live(self) and clear(self,self.current,sq) end
    function api.animalStepVector(a)
        local path=routes[a]
        local sq=path and path[#path]
        if sq and a:canGoThere(sq) and sq:isFree(false) then
return Vector2.new(float(sq:getX()-a:getX()),float(sq:getY()-a:getY()))
        end
    end
    function animal:isAnimalMoving() return routes[self]~=nil end
    function animal:isAnimalAttacking()
        return self.atkTarget~=nil or self:getAdef().canThump==true and self.thumpTarget~=nil
    end
    function animal:canDoAction()
        return not self:isAnimalAttacking() and not self:isAnimalSitting()
and not self:getBehavior().blockMovement and not self:isAnimalMoving()
    end
    function animal:stopAllMovementNow()
        if not loose[self] then return end
        if climbing and self:getVariableBoolean('ClimbFence') then climbing:exit(self) end
        routes[self]=nil
        self.pathGoal,self.pathTargetChar,self.pathResult=nil,nil,nil
        self.followWall,self.followingWall,self.wallStarted=false,false,false
        self.bMoving,self.bPathfind=false,false
        self:getData():resetEatingCheck()
    end
    local function walk(a,destination)
        if not live(a) or not linked(a,destination) or destination:getZ()~=a.current:getZ() then return false end
        if destination==a.current then routes[a]=nil return true end
        if not destination:isFree(false) then return false end
        local queue,parents,i={a.current},{[a.current]=a.current},1
        while i<=#queue and i<=1024 do
local here=queue[i]
for n=0,7 do
    local nextTile=here:getAdjacentSquare(IsoDirections.fromIndex(n))
    if nextTile and not parents[nextTile] and api.scratchSquare(nextTile)
        and nextTile:isFree(false) and clear(a,here,nextTile) then
        parents[nextTile]=here
        if nextTile==destination then
            local steps={}
            while nextTile~=a.current do
                steps[#steps+1]=nextTile
                nextTile=parents[nextTile]
            end
            routes[a]=steps
            return true
        end
        queue[#queue+1]=nextTile
    end
end
i=i+1
        end
        return false
    end
    local function requestRoute(a,tile,target)
        if not live(a) or not linked(a,tile) or tile:getZ()~=a.current:getZ() then return end
        local x,y,z=tile:getX(),tile:getY(),tile:getZ()
        local directed=true
        if math.abs(x-a:getX())+math.abs(y-a:getY())<=30 and a:getCell():getChunkForGridSquare(x,y,z) then
local map=api.pathMapFor(a:getCell())
if map then directed=not map:lineClearCollide(a:getX(),a:getY(),x,y,z,target,6) end
        end
        if directed and a.current:HasStairs() and not a.current:isSameStaircase(x,y,z) then directed=false end
        routes[a]=nil
        a.pathGoal,a.pathTargetChar,a.pathResult=tile,target,nil
        local known=walk(a,tile)
        if searching and not a:shouldFollowWall() and (not directed or not known or a.collidedThisFrame) then
a.pathResult=not known and 'Failed' or not routes[a] and 'Succeeded' or nil
searching:enter(a)
        else a.bMoving,a.bPathfind=routes[a]~=nil,false end
    end
    function animal:pathToCharacter(target)
        if not (api.isPreviewActor(target) or loose[target]) then return end
        local tile=target:getCurrentSquare()
        if tile then requestRoute(self,tile,target) end
    end
    function animal:pathToLocation(x,y,z)
        if live(self) then requestRoute(self,self:getCell():getGridSquare(x,y,z)) end
    end
    local function approach(a,trough)
        if not api.isTrough(trough) or not linked(a,trough:getSquare()) then return false end
        local tile=trough:getSquare()
        if a:getAdef().distToEat<1 then return walk(a,tile) end
        local n,s,w,e=IsoDirections.N,IsoDirections.S,IsoDirections.W,IsoDirections.E
        local order=trough.north and {n,s,w,e} or {e,w,n,s}
        local pair={}
        for i,d in ipairs(order) do
local side=tile:getAdjacentSquare(d)
if api.scratchSquare(side) and side:isFree(false) and side:canReachTo(tile)
    and not side:isWallTo(tile) and not side:isWindowTo(tile) then
    pair[i]=side
end
        end
        for i=1,3,2 do
local first,second=pair[i],pair[i+1]
if first and second and second:DistToProper(a)<first:DistToProper(a) then first,second=second,first end
if first and walk(a,first) or second and walk(a,second) then return true end
        end
        return walk(a,tile)
    end
    function animal:pathToTrough(trough) if live(self) then approach(self,trough) end end
    function animal:cancelLuring()
        self:stopAllMovementNow()
        if self.luredBy and api.isPreviewPlayer(self.luredBy) then self.luredBy:getLuredAnimals():remove(self) end
        self.luredBy,self.walkToCharLuring,self.luredStartTimer=nil,false,-1
    end
    local function nearby(a,chr)
        if not live(a) or not api.isPreviewPlayer(chr) then return false end
        local sq=chr:getCurrentSquare()
        return api.scratchSquare(sq) and sq:getCell()==a:getCell() and a.current:canReachTo(sq)
    end
    local function luringItem(a,chr,item)
        if not nearby(a,chr) or not api.editablePreview(item) then return false end
        local inv=chr:getInventory()
        return api.isScratchContainer(inv) and item:getContainer()==inv and inv:getItems():contains(item)
and a:getPossibleLuringItems(chr):contains(item)
    end
    function animal:tryLure(chr,item)
        if self.luredBy or not luringItem(self,chr,item) then return end
        local chance=float(100-float(self:getAcceptanceLevel(chr)+20))
        chance=float(chance*float(1+float(chr:getPerkLevel(Perks.Husbandry)/10)))
        if ZombRand(100)<=chance then return end
        local stress=self:getStress()
        if stress>40 and ZombRand(5)==0 or stress>60 and ZombRand(3)==0 or stress>80 then return end
        if not chr:getLuredAnimals():contains(self) then chr:getLuredAnimals():add(self) end
        self.luredBy,self.luredStartTimer=chr,ZombRand(100,200)
        chr:getXp():AddXP(Perks.Husbandry,ZombRand(5,10))
    end
    function animal:eatFromLured(chr,item)
        if self.luredBy~=chr then return end
        self:cancelLuring()
        if luringItem(self,chr,item) then
self:getData():eatItem(item,false)
self.idleAction='eat'
face(self,chr)
self:addAcceptance(chr,5)
        end
    end
    local function lure(a)
        local p=a.luredBy
        if not p then return end
        if not api.isPreviewPlayer(p) or not p.isLuringAnimals then a:cancelLuring()
        elseif a.walkToCharLuring then
if not a:isAnimalMoving() then
    if not p:getLuredAnimals():contains(a) then p:getLuredAnimals():add(a) end
    a.animalRunning=false
    a:pathToCharacter(p)
end
        elseif a.luredStartTimer>-1 then
a.luredStartTimer=a.luredStartTimer-1
if a.luredStartTimer==0 then a.walkToCharLuring=true end
        end
    end
    function animal:climbOverFence(dir)
        if not live(self) or not climbing or self:getVariableBoolean('ClimbFence') then return end
        climbing:setParams(self,dir)
        self:setVariable('ClimbFence',true)
        climbing:enter(self)
    end
    function animal:checkHitHoppableAnimal(a,west,north,south,east)
        if a~=self or not live(a) or not a:canClimbFences() or a:isAnimalAttacking()
or a:getCurrentState()==climbing then return end
        if west==nil then west,north,south,east=a.collidedW,a.collidedN,a.collidedS,a.collidedE end
        local dir
        if not north and not south then dir=west and IsoDirections.W or east and IsoDirections.E end
        if not west and not east then dir=north and IsoDirections.N or south and IsoDirections.S end
        if dir and fenceEdge(a,a.current,a.current:getAdjacentSquare(dir))==dir then a:climbOverFence(dir) end
    end
    function animal:checkHitHoppable(...) return self:checkHitHoppableAnimal(self,...) end
    function api.animalFenceStep(a,from,to)
        return live(a) and a.current==from and a:getCurrentState()==climbing and a:getVariableBoolean('climbDown')
and fenceEdge(a,from,to)~=nil and to:isFree(false)
and climbing:isIgnoreCollide(a,from:getX(),from:getY(),from:getZ(),to:getX(),to:getY(),to:getZ())
    end
    function api.updateAnimalPath(a)
        if not live(a) then return end
        if wall and a:getCurrentState()==wall then
if not a.wallStarted then wall:enter(a) end
wall:execute(a)
if not a:shouldFollowWall() then
    if not routes[a] then wall:exit(a) end
    a.wallStarted,a.followingWall=false,false
end
        elseif searching and a:getCurrentState()==searching then searching:execute(a) end
        local path=routes[a]
        if path then
if walking and a:getCurrentState()==walking then
    if not a.bMoving then walking:enter(a) end
    walking:execute(a)
    path=routes[a]
    if not path then return end
end
local nextTile=path[#path]
local hop=a.current:isHoppableTo(nextTile)
local allowed=nextTile:isFree(false) and clear(a,a.current,nextTile)
if allowed and hop then
    local d=fenceEdge(a,a.current,nextTile)
    if a:getCurrentState()~=climbing then
        a:checkHitHoppable(d==IsoDirections.W,d==IsoDirections.N,d==IsoDirections.S,d==IsoDirections.E)
        if a:getCurrentState()==climbing then climbing:execute(a) return end
    elseif not a:getVariableBoolean('climbDown') then
        climbing:animEvent(a,nil,nil,{eventName='Climbed'})
        climbing:execute(a)
    end
    allowed=api.animalFenceStep(a,a.current,nextTile)
end
local moved=allowed and api.stepPopulationAnimal(a,nextTile)
if a:getCurrentState()==climbing then
    if moved then climbing:animEvent(a,nil,nil,{eventName='ClimbDone'}) end
    climbing:exit(a)
end
if not moved then
    routes[a]=nil
    a.collidedThisFrame=true
    if a:shouldFollowWall() then a.bMoving=true
    elseif searching and linked(a,path[1]) then
        a.pathGoal,a.pathResult=path[1],'Failed'
        searching:enter(a)
        searching:execute(a)
    else a:pathFailed() end
    return
end
a.collidedThisFrame=false
path[#path]=nil
if #path==0 then
    routes[a]=nil
    if wall and a:shouldFollowWall() then wall:exit(a)
    elseif searching and a.bPathfind then
        a.pathResult='Succeeded'
        searching:execute(a)
        if not a.bMoving then searching:exit(a) end
    elseif walking then walking:exit(a) else a:getBehavior():doBehaviorAction() end
end
        end
        if live(a) then lure(a) end
    end
    local states=setmetatable({},{__mode='k'})
    local methods={}
    local mt={__index=methods,__metatable=false}
    local actions,eating
    function animal:getBehavior()
        if not attached[self] then return end
        local state=states[self]
        if not state then
actions=actions or api.enumClass('zombie.characters.animals.behavior.BehaviorAction')
state=setmetatable({parent=self,wanderMulMod=0,blockMovement=false,blockedFor=0,
    attackAnimalTimer=0,behaviorCheckTimer=0,isDoingBehavior=false,behaviorFailsafe=0,
    behaviorMaxTime=5000,hutchPathTimer=-1,enterHutchTimerAfterDestroy=0,
    forcedOutsideHutch=0,lastAlerted=0,timerFleeAgain=0,wildAndHurt=false,wildDropDeadTimer=0,
    sitInTime=0,sitOutTime=0,followChrTimer=0,idleAnimTimer=0},mt)
states[self]=state
self.ignoredTrough=ArrayList.new()
self.turnDelta=self:getAdef().turnDelta
        end
        return state
    end
    function animal:getActionContext()
        if not loose[self] then return end
        local state=self:getBehavior()
        if not state.context then state.context=ActionContext.new(self) end
        return state.context
    end
    function animal:initType(breed)
        if not loose[self] or api.placedAnimal(self) or api.inMigration(self) then return end
        local def=self:getAdef()
        local accepted=breed and def:getBreedByName(breed:getName())
        if not accepted or self:getBreed()~=accepted then return end
        local state=self:getBehavior()
        if state.initialized then return end
        -- attachAnimal already selected the paired AnimalData for this breed.
        state.initialized=true
        if def.animset and def.animset~='' then self:getActionContext():setGroup(ActionGroup.getActionGroup(def.animset)) end
    end
    function animal:pathFailed()
        local b=self:getBehavior()
        if b.behaviorAction==actions.FERTILIZE then
b:setDoingBehavior(false)
b:resetBehaviorAction()
        end
        if self.eatFromTrough then self.ignoredTrough:add(self.eatFromTrough) end
        if self.drinkFromTrough then self.ignoredTrough:add(self.drinkFromTrough) end
        if api.isTrough(b.behaviorObject) then self.ignoredTrough:add(b.behaviorObject) end
        self:stopAllMovementNow()
    end
    function methods:canBeAttached() return self.parent:getAdef().canBeAttached==true end
    function methods:isWildAndHurt() return self.wildAndHurt end
    function methods:setWildAndHurt(v) self.wildAndHurt=boolean(v) end
    function methods:getWildDropDeadTimer() return self.wildDropDeadTimer end
    function methods:setWildDropDeadTimer(t) self.wildDropDeadTimer=float(t) end
    function methods:setBlockMovement(v)
        if boolean(v) then self.parent:stopAllMovementNow() else self.blockedFor=0 end
        self.blockMovement=v
    end
    function methods:setDoingBehavior(v)
        self.isDoingBehavior=boolean(v) and self.parent.vehicle==nil
    end
    function methods:setHourBeforeLeavingHutch(hours)
        self.forcedOutsideHutch=getGameTime():getCalender():getTimeInMillis()+3600000*truncate(hours)+1
    end
    function methods:resetBehaviorAction()
        local a=self.parent
        if self.behaviorAction==actions.FERTILIZE then
local held=states[self.behaviorObject]
if held and held.mateHeldBy==self then
    held.mateHeldBy=nil
    held:setBlockMovement(false)
end
        end
        a.turnDelta,a.fightingOpponent=a:getAdef().turnDelta,nil
        self.behaviorObject,self.behaviorAction=nil,nil
    end
    function methods:walkedOnSpot()
        routes[self.parent]=nil
        self.parent.stateEventDelayTimer=200
    end
    function methods:pickRandomWanderInterval()
        local a=self.parent
        local base=float(a:getAdef().wanderMul-self.wanderMulMod)
        local duration=ZombRandFloat(base,float(base*5))
        if getGameTime():getMultiplier()>60 and getServerOptions():getBoolean('UltraSpeedDoesnotAffectToAnimals') then
duration=float(duration*10)
        end
        if a:hasGeneticDisorder('fidget') then duration=float(duration/10) end
        if RainManager.isRaining() then duration=float(duration*3) end
        return duration
    end
    local function anchor(square)
        if not api.scratchSquare(square) then return end
        local tree=square:getTree()
        if tree then return tree end
        local objects=square:getSpecialObjects()
        for i=0,objects:size()-1 do
local obj=objects:get(i)
local p=obj.getProperties and obj:getProperties()
if p and p:has(IsoPropertyType.CAN_ATTACH_ANIMAL) then return obj end
        end
    end
    local function reattach(a)
        local d=a:getData()
        local cell,z=a:getCell(),math.floor(a:getZ())
        if d:getAttachedTree() then
local current=cell:getGridSquare(d:getAttachedTreeX(),d:getAttachedTreeY(),z)
if current then
    local tree=anchor(current)
    d:setAttachedTree(tree)
    if not tree then a.attachBackToTreeX,a.attachBackToTreeY=nil,nil end
end
        end
        if a.attachBackToTreeX and a.attachBackToTreeY then
local tree=anchor(cell:getGridSquare(a.attachBackToTreeX,a.attachBackToTreeY,z))
if tree then
    d:setAttachedTree(tree)
    a.attachBackToTreeX,a.attachBackToTreeY=nil,nil
end
        end
    end
    local function follow(self,rate)
        local a=self.parent
        if not live(a) or self.blockMovement or a.eatFromTrough or a.eatFromGround then return end
        local player=a:getData():getAttachedPlayer()
        if not player then a.animalSpeed,self.followChrTimer=1,0 return end
        if not api.isPreviewActor(player) then return end
        if (self.followChrTimer or 0)>0 then self.followChrTimer=float(self.followChrTimer-rate) return end
        self.followChrTimer=150
        local tile=player:getCurrentSquare()
        if not api.scratchSquare(tile) or tile:getCell()~=a:getCell() then return end
        local dx,dy=float(player:getX()-a:getX()),float(player:getY()-a:getY())
        local dist=float(math.sqrt(dx*dx+dy*dy))
        local moving=player.isPlayerMoving and player:isPlayerMoving()
        if moving and dist>2 or not moving and dist>=4 then
local f=float((dist-1)/dist)
a.animalSpeed=float(1.2)
a:pathToLocation(math.floor(a:getX()+dx*f),math.floor(a:getY()+dy*f),tile:getZ())
a.animalRunning=dist-1>5
        end
        if dist>=15 then
player:getAttachedAnimals():remove(a)
a:getData():setAttachedPlayer(nil)
        end
    end
    function animal:isLocalPlayer() return not isClient() end
    function animal:CanUsePathfindState() return self:isLocalPlayer() end
    function animal:shouldCreateZone()
        return not self:getDZone() and not self:isWild() and not self:getData():getAttachedPlayer()
and not self:getData():getAttachedTree() and not self.animalRunning
    end
    function animal:getMilkAnimPreset() return self:getAdef().milkAnimPreset end
    function animal:shouldBreakObstaclesDuringPathfinding()
        return self:getAdef().canThump==true and (self:getHunger()>0.8 or self:getThirst()>0.8)
    end
    function animal:getFeelersize() return float(0.8) end
    function animal:shouldStartFollowWall()
        return self:getData():getAttachedPlayer()~=nil or self:getStress()>20 and self.animalRunning==true or self:isWild()
    end
    function animal:fleeTo(tile)
        if not live(self) or not api.scratchSquare(tile) or tile:getCell()~=self:getCell() then return end
        local data=self:getData()
        local player=data:getAttachedPlayer()
        if api.isPreviewActor(player) then player:getAttachedAnimals():remove(self) end
        data:setAttachedPlayer(nil)
        data:setAttachedTree(nil)
        self.animalRunning=true
        self:pathToLocation(tile:getX(),tile:getY(),tile:getZ())
    end
    function animal:alertOtherAnimals(chr,alert)
        if not live(self) then return end
        local cell,ox,oy,z=self:getCell(),truncate(self:getX()),truncate(self:getY()),self.current:getZ()
        for x=ox-5,ox+4 do
for y=oy-5,oy+4 do
    local tile=cell:getGridSquare(x,y,z)
    local group=api.scratchSquare(tile) and tile:getAnimals()
    if group then
        for i=0,group:size()-1 do
            local other=group:get(i)
            if other~=self and live(other) and other.current==tile then
                if alert and other:getAdef().canBeAlerted and other:getBehavior().lastAlerted<=0 then
                    other:setIsAlerted(true)
                    other.alertedChr=self.alertedChr
                else other.spottedChr=self.spottedChr end
            end
        end
    end
end
        end
    end
    do
        -- Track the pool copy separately from the manager's transient list. A
        -- removed animal must relinquish the copy even if its route never ends.
        local heard=setmetatable({},{__mode='k'})
        function animal:getLastSoundRespondedTo() return heard[self] end
        function api.releaseAnimalSound(a)
local previous=heard[a]
if not previous then return end
if api.isPreviewPlayer(previous.source) then previous.source.callOut=false end
heard[a]=WorldSoundManager.instance:release(previous)
        end
        local function away(a,x,y)
return Vector2.new(float(a:getX()-x),float(a:getY()-y))
        end
        local function moveAway(a,v)
a:pathToLocation(math.floor(a:getX())+v:floorX(),math.floor(a:getY())+v:floorY(),a.current:getZ())
        end
        function animal:respondToSound()
if not live(self) then return end
if heard[self] then
    self.timeSinceFleeFromSound=float(self.timeSinceFleeFromSound-getGameTime():getMultiplier())
    if self.timeSinceFleeFromSound>0 and self:isAnimalMoving() then return end
    self.bMoving,self.bPathfind,routes[self]=false,false,nil
    api.releaseAnimalSound(self)
end
local manager=WorldSoundManager.instance
local sound=manager:getSoundAnimal(self)
if not sound or manager:getSoundAttractAnimal(sound,self)<=0 or api.isWaveReceiver(sound.source)
    or not self:isWild() and sound:sourceIsVehicle() then return end
local player=sound.source
if api.isPreviewPlayer(player) and player.callOut and self:getPlayerAcceptance(player)>=40 then
    self:pathToLocation(math.floor(player:getX()),math.floor(player:getY()),math.floor(player:getZ()))
    return
end
heard[self]=manager:getNew():init(sound)
self.timeSinceFleeFromSound=float(2000*sound.radius)
local v=away(self,sound.x,sound.y)
local distance=sound.radius+10
if self:isWild() then
    distance=3*sound.radius+20
    self:setIsAlerted(false)
    self:getBehavior().lastAlerted=1000
end
v:setLength(float(distance-v:getLength()))
self:changeStress(float(sound.radius*float(0.05)))
self.animalRunning=true
moveAway(self,v)
        end
        local function divert(state,v)
local a=state.parent
state:resetBehaviorAction()
state.timerFleeAgain=200
a:playStressedSound()
if a.direction~=IsoDirections.fromAngle(v.x,v.y):ordinal() then moveAway(a,v) end
if not a:isAnimalMoving() then moveAway(a,v) end
        end
        function methods:forceFleeFromChr(chr)
local a=self.parent
if not live(a) or not (api.isPreviewActor(chr) or loose[chr]) then return end
local v=away(a,chr:getX(),chr:getY())
v:setLength(10)
a.animalRunning=true
divert(self,v)
        end
        function methods:fleeFromChr()
local a=self.parent
local chr=a.spottedChr
if not live(a) or not (api.isPreviewActor(chr) or loose[chr]) or chr==a.atkTarget
    or chr==a:getData():getAttachedPlayer() or chr==a.fightingOpponent then return end
self.timerFleeAgain=math.max(0,float(self.timerFleeAgain-getGameTime():getMultiplier()))
local fearful=a:hasGeneticDisorder('craven')
local player,wild=api.isPreviewPlayer(chr),a:isWild()
local v=away(a,chr:getX(),chr:getY())
if not fearful and not wild and player and not a:getAdef().alwaysFleeHumans then
    if not chr:isPlayerMoving() then return end
    local acceptance=a:getAcceptanceLevel(chr)
    local chance=truncate(float(a:getStress()/float(2.2)))-truncate(float(acceptance/2))
    if acceptance<70 then chance=chance+truncate(float(v:getLength()*5)) end
    if chr:isRunning() then chance=chance*4 end
    if chance<=0 or acceptance>=40 and a:getStress()<70 or ZombRand(10000)>chance then return end
end
if not fearful and not a.luredBy and not wild and instanceof(chr,'IsoZombie') and not a:getAdef().fleeZombies then return end
v:setLength(10)
if wild then v:setLength(30) end
a.animalRunning=wild or math.abs(v:floorY())>5 or math.abs(v:floorX())>5
if not wild and player and a:getAcceptanceLevel(chr)>50 then a.animalRunning=false end
if a:getStress()>50 then a.animalRunning=true end
if not a:isAnimalMoving() and self.timerFleeAgain==0 and not a:isAnimalAttacking() then divert(self,v) end
        end
    end
    function animal:getStateEventDelayTimer() return self.stateEventDelayTimer or 0 end
    do
        local function nearby(a,other)
return live(a) and a~=other and (api.isPreviewActor(other) or live(other))
    and a:getCell()==other:getCell() and api.scratchSquare(other:getCurrentSquare())
    and not other:isDead()
        end
        function methods:goAttack(other)
local a=self.parent
if self.blockMovement or self.behaviorAction==actions.FIGHTANIMAL then return end
if not nearby(a,other) or not other:isExistInTheWorld() or other.getVehicle and other:getVehicle() then
    a.fightingOpponent,self.attackAnimalTimer=nil,0
    return
end
self.behaviorAction,self.behaviorObject=actions.FIGHTANIMAL,other
self:setDoingBehavior(true)
a:stopAllMovementNow()
a:pathToCharacter(other)
if loose[other] then
    other.fightingOpponent=a
    other:getBehavior().blockMovement=true
end
        end
        function methods:fightAnimal()
local a=self.parent
local other=a.fightingOpponent
if nearby(a,other) and other:isExistInTheWorld() then
    local dx,dy=float(other:getX()-a:getX()),float(other:getY()-a:getY())
    local dist=float(math.sqrt(float(float(dx*dx)+float(dy*dy))))
    if dist<=a:getAdef().attackDist then
        a:stopAllMovementNow()
        face(a,other)
        a.atkTarget=other
        if loose[other] then
            self.attackAnimalTimer=a:getAdef().attackTimer
            other.atkTarget=a
            local state=other:getBehavior()
            state.attackAnimalTimer,state.blockMovement=other:getAdef().attackTimer,true
        else self.attackAnimalTimer=1500 end
    end
end
if loose[other] and other.fightingOpponent==a then other.fightingOpponent=nil end
a.fightingOpponent=nil
        end
        local function detect(a,p,distance)
local range=a:getAdef().spottingDist
local chance=p:isRunning() and 500000 or p:isSneaking() and 800 or 8000
if distance<=range then chance=float(chance*float(1+float(range-distance))) end
local function modifier(skill,m)
    chance=float(chance/float((p:getPerkLevel(skill)+2)*float(m)))
end
modifier(Perks.Tracking,0.5)
modifier(Perks.Sneak,0.3)
modifier(Perks.Lightfoot,0.25)
modifier(Perks.Nimble,0.25)
local dz=math.abs(p:getCurrentSquare():getZ()-a:getCurrentSquare():getZ())
chance=float(chance/(1+dz*5))
local direction=Vector2.new(p:getX()-a:getX(),p:getY()-a:getY())
direction:normalize()
local dot=a:getForwardIsoDirection():ToVector():dot(direction)
if dot<float(-0.4) then chance=float(chance/16)
elseif dot<float(-0.2) then chance=float(chance/3)
elseif dot<float(0.2) then chance=float(chance/1.5)
else chance=float(chance*(dot<=float(0.4) and 3 or dot<=float(0.6) and 11 or dot<=float(0.8) and 24 or 44)) end
if ZombRand(Rand.AdjustForFramerate(25000))<=truncate(chance) then return true end
if p:isSneaking() and p:isOutside() and distance<=range and a:getAdef().addTrackingXp then
    local function practice(skill,n)
        if Rand.NextBool(Rand.AdjustForFramerate(n)) then
            local amount=ZombRandFloat(1,3)
            api.previewAwardXP(p,skill,isServer() and truncate(amount) or amount)
        end
    end
    practice(Perks.Tracking,200)
    practice(Perks.Sneak,385)
    practice(Perks.Nimble,385)
    practice(Perks.Lightfoot,385)
end
return false
        end
        function methods:spotted(other,forced,distance)
local a,rate=self.parent,getGameTime():getMultiplier()
a.spottedChr=nil
self.lastAlerted=math.max(0,float(self.lastAlerted-rate))
if isClient() or not nearby(a,other) or a.current:getProperties():has(IsoFlagType.smoke)
    or other.isGhostMode and other:isGhostMode() then return end
local player,zombie=api.isPreviewPlayer(other),api.isPreviewZombie(other)
local wild,def=a:isWild(),a:getAdef()
if player and not wild and distance<10 then
    local gain=float(ZombRandFloat(0.0005,0.0006)*float(float(100-a:getStress())/100))
    local level=math.min(100,float(a:getAcceptanceLevel(other)+float(gain*rate)))
    a:setDebugAcceptance(other,level)
    if other:isRunning() then a:changeStress(float(rate/1000)) end
    if not a:isAnimalMoving() and not a.fightingOpponent and def.attackIfStressed
        and a:getStress()>80 and level<30 and not self.isDoingBehavior and not a.atkTarget
        and self.attackAnimalTimer==0 and Rand.NextBool(300-truncate(a:getStress())) then
        a.fightingOpponent,a.animalRunning=other,true
        self:goAttack(other)
        return
    end
end
if zombie and not def.fleeZombies then return end
local function flee()
    a.spottedChr=other
    self:fleeFromChr()
end
if wild and distance<3 then flee() return end
local noticed=wild and player and other:isPlayerMoving() and detect(a,other,distance)
if zombie and distance<=10 then
    noticed=true
    local change=float(float(ZombRandFloat(0.00005,0.00009)*rate)/float(14-distance))
    a:setDebugStress(math.min(100,float(a:getStress()+change)))
    if distance<=6 then flee() return end
end
if noticed and distance<def.spottingDist then
    if def.canBeAlerted and self.lastAlerted<=0 then
        a:setIsAlerted(true)
        a.alertedChr=other
    else flee() end
end
        end
        function animal:spotted(other,forced,distance)
if live(self) then self:getBehavior():spotted(other,forced,float(distance)) end
        end
        function animal:updateLOS()
if not live(self) then return end
local cell=self:getCell()
self.spottedList=self.spottedList or ArrayList.new()
self.spottedList:clear()
local it=cell:getObjectList():iterator()
while it:hasNext() do
    local other=it:next()
    if other==self then self.spottedList:add(other)
    elseif (api.isPreviewZombie(other) and not other:isReanimatedForGrappleOnly()
        or api.isPreviewPlayer(other) and not (other.isInvisible and other:isInvisible())
            and not (other.isGhostMode and other:isGhostMode()))
        and other:getCell()==cell and api.scratchSquare(other:getCurrentSquare())
        and math.abs(other:getZ()-self:getZ())<=1 then
        local dx,dy=float(other:getX()-self:getX()),float(other:getY()-self:getY())
        self:spotted(other,false,float(math.sqrt(float(float(dx*dx)+float(dy*dy)))))
    end
end
        end
    end
    function animal:setStateEventDelayTimer(t) self.stateEventDelayTimer=float(t) end
    function animal:forceWanderNow() self:setStateEventDelayTimer(0) end
    function methods:checkSit()
        local a=self.parent
        local sq=a:getCurrentSquare()
        local attached=a:getData():getAttachedPlayer()
        local exposed=sq and RainManager.isRaining() and not sq.haveRoof
        if a:getHunger()>float(0.2) or attached or exposed and RainManager.getRainIntensity()>float(0.05) then
a.idleAction,self.sitInTime,self.sitOutTime=nil,0,0
        end
        if not sq or attached or a:getHunger()>float(0.3) or exposed then return end
        local now=truncate(getGameTime():getCalender():getTimeInMillis()/1000)
        if self.sitInTime==0 and self.sitOutTime==0 then
self.sitInTime=now+ZombRand(10800,25200)
self.sitOutTime=self.sitInTime+ZombRand(3600,7200)
        end
        if self.sitInTime>0 and now>self.sitInTime then a.idleAction,self.sitInTime='sit',0 end
        if self.sitOutTime>0 and now>self.sitOutTime then a.idleAction,self.sitOutTime=nil,0 end
    end
    local function chooseIdle(a)
        local d=a:getData()
        local p,mother=d:getAttachedPlayer(),a:getMother()
        local x,y,z=truncate(a:getX()),truncate(a:getY()),math.floor(a:getZ())
        if p and api.isPreviewActor(p) then x,y=math.floor(p:getX()),math.floor(p:getY())
        elseif d:getAttachedTree() then x,y=d:getAttachedTreeX(),d:getAttachedTreeY()
        elseif live(mother) then x,y=mother.current:getX(),mother.current:getY() end
        local tx,ty=x+ZombRand(16)-8,y+ZombRand(16)-8
        if a:getDZone() and a:getHunger()<float(0.9) and a:getThirst()<float(0.9) then
for i=1,100 do
    if DesignationZoneAnimal.getZone(tx,ty,z,a:getCell()) then break end
    tx,ty=x+ZombRand(16)-8,y+ZombRand(16)-8
end
if RainManager.isRaining() and RainManager.getRainIntensity()>float(0.05) then
    local list=a:getConnectedDZone()
    local seen,roofs={},{}
    for i=0,list:size()-1 do
        local zone=list:get(i)
        if not seen[zone] and not zone:getRoofAreas():isEmpty() then
            seen[zone]=true
            roofs[#roofs+1]=zone:getRoofAreas()
        end
    end
    if #roofs>0 then
        local positions=roofs[ZombRand(#roofs)+1]
        local point=positions:get(ZombRand(positions:size()))
        tx,ty=truncate(point.x),truncate(point.y)
    end
end
        end
        local tile=a:getCell():getGridSquare(tx,ty,z)
        if api.scratchSquare(tile) and tile:isFree(true) then
if a:getAdef().periodicRun and ZombRand(5)==0 then a.animalRunning=true end
walk(a,tile)
        end
    end
    function methods:wanderIdle()
        local a=self.parent
        if not live(a) then return end
        local rate=getGameTime():getMultiplier()
        if self.blockMovement then
self.blockedFor=float(self.blockedFor+rate)
if self.blockedFor>=8000 then self:setBlockMovement(false) end
        end
        if self.isDoingBehavior or self.blockMovement or a:isAlerted() or a:getData().goingToMom or a:isAnimalEating()
or a:isAnimalMoving() or a:getLastSoundRespondedTo() or a.walkToCharLuring or a.drinkFromTrough
or a.eatFromTrough or a.eatFromGround then return end
        if a.onFire then
a.animalRunning=true
local tile=a.current
a:pathToLocation(tile:getX()-10+ZombRand(20),tile:getY()-10+ZombRand(20),tile:getZ())
return
        end
        local def=a:getAdef()
        if def.sitRandomly then self:checkSit() end
        local chance=math.max(1,def.idleEmoteChance)
        if a:isAnimalSitting() then
if ZombRand(chance)==0 and not a.sittingAnim and def.sittingTypeNbr>0 then
    a.sittingAnim='sit'..tostring(1+ZombRand(def.sittingTypeNbr))
end
return
        end
        local mother=a:getMother()
        if live(mother) and linked(a,mother.current) then
if (self.goToMomTimer or 0)>0 then self.goToMomTimer=float(self.goToMomTimer-rate)
elseif a.current:DistToProper(mother.current)>=6 and walk(a,mother.current) then
    a.animalRunning,self.goToMomTimer=true,300
    return
end
        end
        self.idleAnimTimer=math.max(0,float((self.idleAnimTimer or 0)-rate))
        if ZombRand(chance)==0 and not a.idleAction and self.idleAnimTimer==0 then
if a:getStress()<10 and (def.happyAnim or 0)>0 and ZombRand(3)==0 then
    a.idleAction='happy'..tostring(1+ZombRand(def.happyAnim))
elseif def.idleTypeNbr>0 then a.idleAction='idle'..tostring(1+ZombRand(def.idleTypeNbr)) end
self.idleAnimTimer=1500
        end
        if a.movingToFood then a:setStateEventDelayTimer(self:pickRandomWanderInterval()) end
        if a:getStateEventDelayTimer()>0 then return end
        self:checkBehavior()
        if self.isDoingBehavior or a:isAnimalEating() then return end
        a.animalRunning=false
        a:setStateEventDelayTimer(a:getHunger()>float(0.3) and 200 or self:pickRandomWanderInterval())
        chooseIdle(a)
    end
    function methods:updateAttackTimer()
        if self.attackAnimalTimer>0 then self.attackAnimalTimer=math.max(0,float(self.attackAnimalTimer-getGameTime():getMultiplier())) end
    end
    function methods:canEatThis(item)
        local choices=self.parent:getAdef().eatTypeTrough
        if not choices or not item then return false end
        for key in choices:gmatch('[^,]+') do
if key=='All' or key==item:getFullType() or key==item:getAnimalFeedType()
    or item.food and key==item:getFoodType() then return true end
        end
        return false
    end
    function methods:canDrinkFromTrough(v) return api.isTrough(v) and v:getWater()>0 end
    function methods:canEatFromTrough(v)
        return api.isTrough(v) and self.parent:canEatFromTrough(v)~=nil
    end
    function methods:getRandomTroughList() return self.parent:getData():getRandomTroughList() end
    methods.shuffleList,methods.shuffleListSq=AnimalData.shuffleList,AnimalData.shuffleList
    local function floorAt(tile,grass)
        if not grass then return tile:getPuddleFloor() end
        local floor=tile:getFloor()
        if floor and floor:getSprite() and floor:getProperties():has('grassFloor') and tile:checkHaveGrass() then return floor end
    end
    local function findFloor(a,radius,grass)
        local sq=a:getSquare()
        if not api.scratchSquare(sq) then return end
        local current=floorAt(sq,grass)
        if current then return current end
        local x,y,z=sq:getX(),sq:getY(),sq:getZ()
        local cell,zones=sq:getCell(),a:getConnectedDZone()
        radius=math.min(32,truncate(radius<=0 and (a.searchRadius or 3) or radius))
        for i=x-radius,x+radius do
for j=y-radius,y+radius do
    local tile=cell:getGridSquare(i,j,z)
    if api.scratchSquare(tile) and zones:contains(DesignationZoneAnimal.getZone(i,j,z,cell)) then
        local floor=floorAt(tile,grass)
        if floor then return floor end
    end
end
        end
    end
    function methods:tryAndGetPuddle(radius) return findFloor(self.parent,radius,false) end
    function methods:tryAndGetGrassFloor() return findFloor(self.parent,0,true) end
    function methods:getNearestWaterSquare(sq)
        if not sq then return end
        local x,y,z=sq:getX(),sq:getY(),sq:getZ()
        for i=x-1,x+1 do
for j=y-1,y+1 do
    local tile=sq:getCell():getGridSquare(i,j,z)
    if tile then
        local objects=tile:getObjects()
        for k=0,objects:size()-1 do
            local obj=objects:get(k)
            local properties=obj and obj.getProperties and obj:getProperties()
            if properties and properties:has(IsoFlagType.water) then return tile end
        end
    end
end
        end
    end
    local function near(a,tile)
        return live(a) and linked(a,tile) and tile:getZ()==a.current:getZ()
and a.current:DistToProper(tile)<=a:getAdef().distToEat and a.current:canReachTo(tile)
    end
    local function offered(drop)
        local item=drop and drop:getItem()
        local sq=drop and drop:getSquare()
        return api.editablePreview(item) and item:getWorldItem()==drop
and api.scratchSquare(sq) and sq:getWorldObjects():contains(drop)
    end
    local function eat(a)
        a.idleAction='eat'
        local n=a:getAdef().eatingTypeNbr or 0
        if n>0 then a.eatingAnim='eat'..tostring(ZombRand(n)+1) end
    end
    local function troughAction(a,trough,drink)
        if not api.isTrough(trough) then return end
        if not near(a,trough:getSquare()) then a.ignoredTrough:add(trough) return end
        eat(a)
        if drink then a.drinkFromTrough=trough else a.eatFromTrough=trough end
    end
    function methods:fertilize()
        local a,target=self.parent,self.behaviorObject
        local held=states[target]
        if not held or held.mateHeldBy~=self then return end
        held.mateHeldBy=nil
        held:setBlockMovement(false)
        if not live(a) or not live(target) or target:getAnimalType()~=a:getAdef().mate
or not target:getData():canBePregnant() or a:getCell()~=target:getCell()
or a.current:getZ()~=target.current:getZ() or target.current:DistToProper(a.current)>=3 then return end
        target:fertilize(a,false)
    end
    function methods:doBehaviorAction()
        local a,act,obj=self.parent,self.behaviorAction,self.behaviorObject
        if self.isDoingBehavior then
self:setDoingBehavior(false)
if obj and live(a) then
    if act==actions.DRINK or act==actions.EATTROUGH then
        troughAction(a,obj,act==actions.DRINK)
    elseif act==actions.EATGROUND or act==actions.DRINKGROUND then
        if offered(obj) and near(a,obj:getSquare()) then
            eat(a)
            a.eatFromGround=obj
        end
    elseif act==actions.DRINKFROMRIVER and near(a,obj) then
        eat(a)
        a.drinkFromRiver=obj
    elseif act==actions.DRINKFROMPUDDLE and near(a,obj) and obj:getPuddleFloor() then
        eat(a)
        a.drinkFromPuddle=obj
    elseif act==actions.EATGRASS and near(a,obj) and floorAt(obj,true) then
        a:stopAllMovementNow()
        eat(a)
        self.wanderMulMod=0
        a:getData().eatingGrass=true
    elseif act==actions.EATMOM and obj==a:getMother() then
        obj:getBehavior():setBlockMovement(false)
        if live(obj) and a.current:canReachTo(obj.current) and obj:haveEnoughMilkToFeedFrom() then
            face(a,obj)
            a.idleAction,a.eatingAnim='eat','feed'
        end
    elseif act==actions.FERTILIZE then self:fertilize()
    elseif act==actions.FIGHTANIMAL then self:fightAnimal()
    elseif act==actions.ENTERHUTCH then api.enterAnimalHutch(a,obj) end
end
self:resetBehaviorAction()
        end
        self.timerFleeAgain=0
    end
    local function begin(self,act,obj,tile)
        local a=self.parent
        if not live(a) or not linked(a,tile) then return false end
        self.behaviorAction,self.behaviorObject=act,obj
        if a.current:DistToProper(tile)>1 then
a:stopAllMovementNow()
local ok
if api.isTrough(obj) then ok=approach(a,obj) else ok=walk(a,tile) end
if not ok then
    a:pathFailed()
    self:resetBehaviorAction()
    return false
end
self:setDoingBehavior(true)
if not routes[a] then self:doBehaviorAction() end
        else
self:setDoingBehavior(true)
self:doBehaviorAction()
        end
        return true
    end
    function methods:checkFertilizeFemale()
        local a=self.parent
        if not live(a) or a:isFemale() then return false end
        local data=a:getData()
        data:findFemaleToInseminate(nil)
        local list=data.animalToInseminate
        if list:isEmpty() then return false end
        local target=list:remove(ZombRand(list:size()))
        if not target or not live(target) or not target:getData():canBePregnant()
or not linked(a,target.current) then return false end
        local b=target:getBehavior()
        if b.blockMovement or b.isDoingBehavior or b.mateHeldBy then return false end
        b.mateHeldBy=self
        b:setBlockMovement(true)
        a:stopAllMovementNow()
        if begin(self,actions.FERTILIZE,target,target.current) then return true end
        if b.mateHeldBy==self then b.mateHeldBy=nil b:setBlockMovement(false) end
        return false
    end
    local function fromGround(self,drink)
        local zones=self.parent:getConnectedDZone()
        for i=0,zones:size()-1 do
local list=zones:get(i):getFoodOnGround()
for j=0,list:size()-1 do
    local v=list:get(j)
    if offered(v) and ((drink and v:isPureWater(true)) or not drink and self:canEatThis(v:getItem()))
        and begin(self,drink and actions.DRINKGROUND or actions.EATGROUND,v,v:getSquare()) then return true end
end
        end
        return false
    end
    local function fromTrough(self,drink)
        local list=self:getRandomTroughList()
        for i=0,list:size()-1 do
local v=list:get(i)
if not self.parent.ignoredTrough:contains(v)
    and ((drink and self:canDrinkFromTrough(v)) or not drink and self:canEatFromTrough(v))
    and begin(self,drink and actions.DRINK or actions.EATTROUGH,v,v:getSquare()) then return true end
        end
        return false
    end
    local function fromMother(self,others)
        local a=self.parent
        local mother=a:getMother()
        if not live(a) or not live(mother) or mother:getBehavior().isDoingBehavior
or not mother:haveEnoughMilkToFeedFrom() or mother:isAnimalMoving() or mother:isAnimalEating() then return false end
        a:stopAllMovementNow()
        if not walk(a,mother.current) then return false end
        mother:getBehavior():setBlockMovement(true)
        self.behaviorAction,self.behaviorObject=actions.EATMOM,mother
        self:setDoingBehavior(true)
        local babies=mother:getBabies()
        if others and babies then
for i=0,babies:size()-1 do
    local baby=babies:get(i)
    if baby~=a and live(baby) then baby:getBehavior():forceEatFromMom() end
end
        end
        if not routes[a] then self:doBehaviorAction() end
        return true
    end
    function methods:forceEatFromMom()
        self.parent:stopAllMovementNow()
        fromMother(self,false)
        self.behaviorCheckTimer=500
    end
    function methods:eatFromVehicle()
        local a=self.parent
        local v=a:getVehicle()
        if not v or a:isDead() then return false end
        local mother=a:getMother()
        if a:isBaby() and a:needMom() and loose[mother] and mother:getVehicle()==v
and mother:haveEnoughMilkToFeedFrom() then
local boost=a:getAdef().hungerBoost
if not boost or boost<=0 then return false end
local stats=a:getStats()
stats:remove(CharacterStat.HUNGER,0.2)
stats:remove(CharacterStat.THIRST,0.2)
local data=mother:getData()
local amount=ZombRandFloat(float(float(0.2)/boost),float(0.5/boost))
data:setMilkQuantity(float(data:getMilkQuantity()-amount))
return true
        end
        return a:getData():eatFromVehicle()
    end
    function methods:checkEatBehavior()
        local a=self.parent
        if a:getHunger()<a:getAdef().thirstHungerTrigger or a.fightingOpponent then return false end
        if a:getVehicle() then return self:eatFromVehicle() end
        if not live(a) then return false end
        if a:isBaby() and fromMother(self,true) then return true end
        if fromGround(self,false) or fromTrough(self,false) then return true end
        if a:getAdef().eatGrass then
local floor=self:tryAndGetGrassFloor()
if floor then return begin(self,actions.EATGRASS,floor:getSquare(),floor:getSquare()) end
        end
        a.stateEventDelayTimer=math.max(50,a.stateEventDelayTimer or 0)
        return false
    end
    local function river(self)
        local zone=self.parent:getDZone()
        if not zone then return false end
        local sites=zone:getNearWaterSquaresConnected()
        if sites:isEmpty() then return false end
        AnimalData.shuffleList(sites)
        local side=sites:get(0)
        local water=self:getNearestWaterSquare(side)
        return water~=nil and begin(self,actions.DRINKFROMRIVER,water,side)
    end
    local function drink(self)
        local a=self.parent
        if a:isBaby() or a:getThirst()<a:getAdef().thirstHungerTrigger or a.fightingOpponent then return false end
        if river(self) then return true end
        local floor=self:tryAndGetPuddle(0)
        if floor then
if begin(self,actions.DRINKFROMPUDDLE,floor:getSquare(),floor:getSquare()) then return true end
        elseif (a.stateEventDelayTimer or 0)>50 then a.stateEventDelayTimer=50 end
        return fromGround(self,true) or fromTrough(self,true)
    end
    function methods:canGoToHutch(h,force)
        local a=self.parent
        if not live(a) or not api.isHutch(h) or not linked(a,h:getSquare())
or h:getAnimalInside():size()>=h:getMaxAnimals() then return false end
        if force and not h:isOpen() then h:toggleDoor() end
        if not h:isOpen() then return false end
        if self.hutchPathTimer<=-1 then
if a:isBaby() then self.hutchPathTimer=ZombRandFloat(10,30)
elseif a:isFemale() then self.hutchPathTimer=ZombRandFloat(350,500)
else self.hutchPathTimer=ZombRandFloat(950,1000) end
        end
        if force then self.hutchPathTimer=1 end
        self:setDoingBehavior(true)
        self.behaviorAction,self.behaviorObject=actions.ENTERHUTCH,h
        return true
    end
    function methods:callToHutch(h,force)
        local a=self.parent
        if self.enterHutchTimerAfterDestroy>0 then
self.enterHutchTimerAfterDestroy=math.max(0,float(self.enterHutchTimerAfterDestroy-getGameTime():getMultiplier()))
return false
        end
        local def=a:getAdef()
        if not force and (not live(a) or def.enterHutchTime==0 or def.exitHutchTime==0
or not def.hutches or not def:isInsideHutchTime() or a:getHutch()) then return false end
        if not h and not a:getData():getRegionHutch() then return false end
        if force then self:setHourBeforeLeavingHutch(2) end
        if h then return self:canGoToHutch(h,force) end
        local connected=a:getConnectedDZone()
        for i=0,connected:size()-1 do
local list=connected:get(i):getHutchs()
for j=0,list:size()-1 do
    if self:canGoToHutch(list:get(j),force) then return true end
end
        end
        return false
    end
    local function toHutch(self,rate)
        if not self.isDoingBehavior or self.behaviorAction~=actions.ENTERHUTCH or self.hutchPathTimer<=-1 then return end
        self.hutchPathTimer=float(self.hutchPathTimer-rate)
        if self.hutchPathTimer<=0 then
self.hutchPathTimer=-1
local a,h=self.parent,self.behaviorObject
a:stopAllMovementNow()
if not api.isHutch(h) or not h:isOpen() or not walk(a,h:getEntrySq()) then
    self:setDoingBehavior(false)
    self:resetBehaviorAction()
elseif not routes[a] then self:doBehaviorAction() end
        end
    end
    function methods:checkBehavior()
        local a=self.parent
        if a:getVehicle() then
self:setDoingBehavior(false)
a.luredBy,a.idleAction,self.blockMovement=nil,nil,false
self:checkEatBehavior()
return
        end
        if self.isDoingBehavior then return end
        if not self.blockMovement then a.fightingOpponent=nil end
        if type(a.idleAction)=='string' and a.idleAction:sub(1,4)=='idle' then a.idleAction=nil end
        if live(a) and not a.luredBy and not self.blockMovement and (not a.idleAction or a.idleAction=='') then
if drink(self) or self:checkEatBehavior() or self:checkFertilizeFemale() or self:callToHutch(nil,false) then
    if self.behaviorAction then self:setDoingBehavior(true) a.turnDelta=float(0.9) end
end
        end
    end
    function methods:update()
        local a=self.parent
        if not loose[a] or api.inMigration(a) or a:isDead() then return end
        local rate=getGameTime():getMultiplier()
        if not a:getVehicle() then
self:fleeFromChr()
follow(self,rate)
        end
        self:updateAttackTimer()
        if a.heldBy and api.isPreviewActor(a.heldBy) then
local delta=float(ZombRandFloat(0.002,0.005)*float(float(100-a:getStress())/100))
a:setDebugAcceptance(a.heldBy,math.min(100,float(a:getAcceptanceLevel(a.heldBy)+float(delta*rate))))
        end
        if not live(a) and not a:getVehicle() then return end
        if not a:getVehicle() then toHutch(self,rate) end
        if self.behaviorCheckTimer>150 and (a:getHunger()>0.5 or a:getThirst()>0.5) then self.behaviorCheckTimer=150 end
        if self.behaviorCheckTimer>0 then self.behaviorCheckTimer=math.max(0,float(self.behaviorCheckTimer-rate))
        else self.behaviorCheckTimer=500 self:checkBehavior() end
        if self.isDoingBehavior then
self.behaviorFailsafe=float(self.behaviorFailsafe+rate)
if self.behaviorFailsafe>self.behaviorMaxTime then
    self.behaviorFailsafe=0
    self:setDoingBehavior(false)
    self:resetBehaviorAction()
end
        end
    end
    function animal:initFMODParameters()
        if not attached[self] then return end
        local state=self:getBehavior()
        if state.parameters then return end
        local params=FMODParameterList.new()
        api.trackPlayerSound(self,params)
        state.parameters=params
    end
    function animal:getFMODParameters()
        self:initFMODParameters()
        local state=self:getBehavior()
        return state and state.parameters
    end
    function animal:getEmitter()
        local state=self:getBehavior()
        if not state.emitter then state.emitter=api.newCharacterEmitter(self) end
        return state.emitter
    end
    local sounds={}
    local soundMT={__index=sounds,__metatable=false}
    local function soundState(a)
        assert(attached[a],'detached animal required')
        return setmetatable({animal=a,handle=0,priority=0,desired=0,last={},expires={}},soundMT)
    end
    AnimalSoundState={new=soundState}
    function animal:getAnimalSoundState(slot)
        assert(type(slot)=='string','missing animal sound slot')
        local state=self:getBehavior()
        if not state.audio then state.audio={} end
        if not state.audio[slot] then state.audio[slot]=soundState(self) end
        return state.audio[slot]
    end
    function sounds:getAnimal() return self.animal end
    function sounds:getEventInstance() return self.handle end
    function sounds:getPriority() return self.priority end
    function sounds:getLastPlayedTimeMS(name) return self.last[name] or 0 end
    function sounds:getDesiredSoundPriority() return self.desired end
    function sounds:setDesiredSoundPriority(priority) self.desired=truncate(priority) end
    function sounds:getDesiredSoundName() return self.name end
    function sounds:setDesiredSoundName(name) self.name=name and name:find('%S') and name or nil end
    function sounds:getIntervalExpireTime(name) return self.expires[name] or 0 end
    function sounds:setIntervalExpireTime(name,time) self.expires[name]=truncate(time) end
    function sounds:isPlaying(...)
        if self.handle==0 or not self.animal:getEmitter():isPlaying(self.handle) then return false end
        if select('#',...)==0 then return true end
        local name=...
        return name~=nil and name:lower()==self.playing:lower()
    end
    function sounds:isPlayingDesiredSound()
        return self.name~=nil and self.name==self.playing and self:isPlaying()
    end
    function sounds:shouldPlay()
        if not self.name then return false end
        if self:isPlayingDesiredSound() then return true end
        local expire=self:getIntervalExpireTime(self.name)
        return expire==0 or getTimestampMs()>=expire
    end
    function sounds:stop()
        if self:isPlaying() then self.animal:getEmitter():stopOrTriggerSoundLocal(self.handle) end
        self.handle,self.playing,self.priority=0,nil,0
    end
    function sounds:start(name,priority)
        self:stop()
        if not name or name=='' then return 0 end
        local a=self.animal
        self.playing=name
        self.handle=a:getEmitter():playVocals(name)
        local def=a:getAdef()
        if live(a) and SandboxVars.AnimalSoundAttractZombies and def.idleSoundRadius>0 and def.idleSoundVolume>0 then
WorldSoundManager.instance:addSound(a,math.floor(a:getX()),math.floor(a:getY()),math.floor(a:getZ()),
    truncate(def.idleSoundRadius),truncate(def.idleSoundVolume),false)
        end
        self.last[name]=getTimestampMs()
        self.priority=truncate(priority)
        return self.handle
    end
    function animal:playBreedSound(id)
        local breed=self:getBreed()
        local entry=breed and breed:getSound(id)
        if not entry or not entry.soundName then return 0 end
        if not entry.slot then return self:getEmitter():playSoundImpl(entry.soundName,nil) end
        local slot=self:getAnimalSoundState(entry.slot)
        if slot:isPlaying() and slot:getPriority()>entry.priority then return 0 end
        slot:setDesiredSoundName(entry.soundName)
        slot:setDesiredSoundPriority(entry.priority)
        if id:lower()=='death' then slot:setIntervalExpireTime(entry.soundName,getTimestampMs()+10000) end
        return slot:start(entry.soundName,entry.priority)
    end
    function animal:playNextFootstepSound()
        if self.nextFootstepSound and self.nextFootstepSound:find('%S') then
self:playBreedSound(self.nextFootstepSound)
self.nextFootstepSound=nil
        end
    end
    function animal:onPlayBreedSoundEvent(id)
        local key=id and id:lower()
        if key=='run' or key=='walk' or key=='walkfront' or key=='walkback' then
self.nextFootstepSound=id
        else self:playBreedSound(id) end
    end
    function animal:playStressedSound()
        local slot=self:getAnimalSoundState('voice')
        local breed=not self:isDead() and self:getBreed()
        local entry=breed and breed:getSound('stressed')
        if not entry then
slot:setDesiredSoundName(nil)
slot:setDesiredSoundPriority(0)
        elseif not slot:isPlaying() or entry.priority>=slot:getPriority() then
self.forceNextIdleSound='stressed'
slot:setIntervalExpireTime(entry.soundName,0)
slot:setDesiredSoundName(entry.soundName)
slot:setDesiredSoundPriority(entry.priority)
        end
    end
    function animal:updateVocalProperties()
        if isServer() or not loose[self] or api.inMigration(self) then return end
        local state=self:getAnimalSoundState('voice')
        local id=state:getEventInstance()
        if id~=0 and not self:getEmitter():isPlaying(id) then state:stop() end
        if SoundManager.instance:isListenerInRange(self:getX(),self:getY(),70) then
if not self:isDead() then self:chooseIdleSound() end
AnimalVocalsManager.instance:addCharacter(self)
        end
    end
    function animal:chooseIdleSound()
        local voice=self:getAnimalSoundState('voice')
        local breed=not self:isDead() and self:getBreed()
        if not breed then
voice:setDesiredSoundName(nil)
voice:setDesiredSoundPriority(0)
self.forceNextIdleSound=nil
return
        end
        local desired='idle'
        local stressed=breed:getSound('stressed')
        if stressed and voice:isPlaying(stressed.soundName) or self:getStress()>50 and ZombRand(100)<self:getStress() then
desired='stressed'
        elseif breed:isSoundDefined('idle_walk') and self:isAnimalMoving() then desired='idle_walk' end
        local value=breed:getSound(self.forceNextIdleSound or desired)
        if value and voice:isPlaying() and value.priority<voice:getPriority() then return end
        voice:setDesiredSoundName(value and value.soundName)
        voice:setDesiredSoundPriority(value and value.priority or 0)
        if not value then return end
        if voice:isPlayingDesiredSound() and value:isIntervalValid() then
local now=getTimestampMs()
if voice:getIntervalExpireTime(value.soundName)<now then
    voice:setIntervalExpireTime(value.soundName,now+1000*ZombRand(value.intervalMin,value.intervalMax))
end
        end
        if self.forceNextIdleSound and voice:isPlaying(value.soundName) then self.forceNextIdleSound=nil end
    end
    local function looping(a,key,forward,path)
        local breed=a:getBreed()
        local value=breed and breed:getSound(key)
        if not value or not value.slot then return end
        local selected=false
        local controller=a:getBehavior().animator
        local layer=controller and controller:getRootLayer()
        if layer and SoundManager.instance:isListenerInRange(a:getX(),a:getY(),10) then
local nodes=layer:getLiveAnimNodes()
for i=0,nodes:size()-1 do
    local name=nodes:get(i):getName():lower()
    if name==forward or name==path then selected=true break end
end
        end
        local state=a:getAnimalSoundState(value.slot)
        if state:isPlaying() then
if not selected then state:stop() end
        elseif selected then
state:setDesiredSoundName(value.soundName)
state:setDesiredSoundPriority(value.priority)
state:start(value.soundName,value.priority)
        end
    end
    function animal:updateRunLoopingSound() looping(self,'runloop','run','runpathfind') end
    function animal:updateWalkLoopingSound() looping(self,'walkloop','defaultwalk','defaultpathfind') end
    function animal:updateLoopingSounds()
        self:updateRunLoopingSound()
        self:updateWalkLoopingSound()
    end
    function animal:playSoundDebug()
        if live(self) then
WorldSoundManager.instance:addSound(self,math.floor(self:getX()),math.floor(self:getY()),math.floor(self:getZ()),40,30,false)
        end
    end
    function animal:getStateMachineParams(class)
        local state=self:getBehavior()
        if not state.params then state.params={} end
        if not state.params[class] then state.params[class]=HashMap.new() end
        return state.params[class]
    end
    function animal:getCurrentState()
        if climbing and self:getVariableBoolean('ClimbFence') then return climbing end
        if alerted and self:isAlerted() then return alerted end
        if self:isAnimalEating() then return eating end
        if wall and self:shouldFollowWall() then return wall end
        if searching and self.bPathfind then return searching end
        if self:isAnimalMoving() then return walking end
        if zoneMovement and api.isAnimalZone(self:getAnimalZone()) then return zoneMovement end
        return idle
    end
    local function alertSquare(a,other)
        if not (api.isPreviewActor(other) or loose[other]) then return end
        local sq=other:getCurrentSquare()
        if api.scratchSquare(sq) and sq:getCell()==a:getCell() then return sq end
    end
    local function installAmbientStates()
        AnimalAlertedState,alerted=api.declareState('AnimalAlertedState',false,false,false,false)
        function alerted:enter(a)
if not live(a) then return end
local state,sq=a:getBehavior(),alertSquare(a,a.alertedChr)
state.alertedFor,state.alertedBy=0,a.alertedChr
state.spottedDist=sq and sq:DistToProper(truncate(a:getX()),truncate(a:getY())) or 0
        end
        function alerted:setTurnAlertedValues(a,other)
if not live(a) or not alertSquare(a,other) then return end
local sound=api.actorBearing(Vector2.new(float(a:getX()-other:getX()),float(a:getY()-other:getY())))
local back=a:getForwardIsoDirection():Rot180():ToVector()
back:normalize()
local facing=api.actorBearing(back)
local turn=math.floor(math.abs(sound-facing))
if sound<=facing then turn=-turn elseif turn>180 then turn=turn-360 end
a:setVariable('AlertX',float(turn/180))
a:setVariable('AlertY',0)
        end
        function alerted:execute(a)
if not live(a) then return end
local state,sq=a:getBehavior(),alertSquare(a,a.alertedChr)
if state.alertedBy~=a.alertedChr or not state.alertedFor then self:enter(a) end
if sq then self:setTurnAlertedValues(a,a.alertedChr) end
if not sq or state.alertedFor>1000 then
    a:setIsAlerted(false)
    state.alertedBy,a.alertedChr=nil,nil
    return
end
state.alertedFor=float(state.alertedFor+getGameTime():getMultiplier())
local dist=sq:DistToProper(truncate(a:getX()),truncate(a:getY()))
if dist<state.spottedDist-2 or dist<=4 then
    a.spottedChr,state.lastAlerted=a.alertedChr,10000
    a:setIsAlerted(false)
    state.alertedBy,a.alertedChr=nil,nil
end
        end

        AnimalZoneState,zoneMovement=api.declareState('AnimalZoneState',false,false,false,false)
        local class=AnimalZoneState
        local action,state=class.Param.ofString('action',nil),class.Param.of('state','ZoneState')
        class.ACTION,class.STATE=action,state
        local base={}
        class.ZoneState=base
        local function phase(name,initialize)
local t=setmetatable({},{__index=base})
local mt={__index=t}
class[name]=t
function t.new(a)
    assert(loose[a],'unbound animal')
    local v=setmetatable({animal=a},mt)
    if initialize then initialize(v) end
    return v
end
return t
        end
        local function hours() return getGameTime():getWorldAgeHours() end
        local function dt() return float(getGameTime():getThirtyFPSMultiplier()*float(0.2)) end
        local follow=phase('StateFollow',function(v) v.nextRestTime=-1 end)
        local towards=phase('StateMoveToEat')
        local rest=phase('StateSleep',function(v) v.wakeTime=hours()+ZombRand(1,3)/60 end)
        local feed=phase('StateEat',function(v) v.startTime=hours() end)
        local leave=phase('StateMoveFromEat')
        function base:getCurrentZoneAction() return action:get(self.animal) end
        function base:setCurrentZoneAction(name) action:set(self.animal,name) end
        function base:setState(value)
if value.animal==self.animal and loose[value.animal] then state:set(self.animal,value) end
        end
        local function junction(zone,endpoint,options,forage)
local choices={}
for i=0,options:size()-1 do
    local j=options:get(i)
    if j.zoneSelf==zone and api.isAnimalZone(j.zoneOther) then
        local name=j.zoneOther:getAction()
        if forage and name=='Eat' then return j end
        if name=='Follow' then choices[#choices+1]=j end
    end
end
if forage and zone:getAction()=='Follow' and not endpoint and Rand.NextBool(#choices+1) then return end
if #choices>0 then return choices[1+ZombRand(#choices)] end
        end
        function follow:visitJunction(zone,endpoint,options) return junction(zone,endpoint,options,true) end
        function leave:visitJunction(zone,endpoint,options)
local j=junction(zone,endpoint,options,false)
if j then self:setState(follow.new(self.animal)) end
return j
        end
        base.visitJunction=api.animal_junction
        function base:moveAlongPath(first,second)
local a=self.animal
if not live(a) then return end
local distance,zone=first,second
if type(second)=='number' then distance,zone=second,a:getAnimalZone() end
if not zone then a:setAnimalZone(nil) return end
if not api.isAnimalZone(zone) or zone~=a:getAnimalZone() or zone:getPolylineLength()<=0 then return end
local p=Vector2f.new()
local t=zone:getClosestPointOnPolyline(a:getX(),a:getY(),p)
if t<0 then return end
local forward=a:isMoveForwardOnZone()
local step=float(distance/zone:getPolylineLength())
local target=float(t+(forward and step or -step))
local links=ArrayList.new()
zone:getJunctionsBetween(t,target,links)
local nextForward,prior=forward,state:get(a)
if not links:isEmpty() and self.visitJunction then
    local head=links:get(0)
    local j=self:visitJunction(zone,head:isFirstPointOnZone1() or head:isLastPointOnZone1(),links)
    if j then
        zone=j.zoneOther
        local length=zone:getPolylineLength()
        if length<=0 then state:set(a,prior) return end
        nextForward=j:isFirstPointOnZone2() or not j:isLastPointOnZone2() and Rand.NextBool(2)
        target=float(float(zone:getDistanceOfPointFromStart(j.pointIndexOther)/length)+float((nextForward and 1 or -1)/length))
    end
end
local reached=forward and (target>=1 or target<=0)
if reached then nextForward=target<=0 target=nextForward and 0 or 1 end
local v=Vector2f.new()
if not zone:getPointOnPolyline(target,p) or not zone:getDirectionOnPolyline(target,v) then
    state:set(a,prior) return
end
-- A position on a path may have left the set of loaded squares.
-- Publish its junction and direction only after the square transition.
local tile=a:getCell():getGridSquare(math.floor(p.x),math.floor(p.y),a.current:getZ())
if not linked(a,tile) or tile~=a.current and (not tile:isFree(false)
    or not clear(a,a.current,tile) or not api.stepPopulationAnimal(a,tile)) then
    state:set(a,prior) return
end
a:setMoveForwardOnZone(nextForward)
if reached and self.reachedEnd then self:reachedEnd() end
a.nextX,a.nextY=p.x,p.y
a.position[1],a.position[2]=p.x,p.y
local sign=nextForward and 1 or -1
a.direction=IsoDirections.fromAngle(v.x*sign,v.y*sign):ordinal()
if zone~=a:getAnimalZone() then
    a:setAnimalZone(zone)
    self:setCurrentZoneAction(zone:getAction())
end
a:getBehavior().activeZone=zone
        end
        function follow:update()
self:moveAlongPath(self:getCurrentZoneAction(),dt())
if self:getCurrentZoneAction()=='Eat' then self:setState(towards.new(self.animal))
else
    if self.nextRestTime<0 then self.nextRestTime=hours()+ZombRand(2,5)/60 end
    if hours()>self.nextRestTime then self:setState(rest.new(self.animal)) end
end
        end
        function towards:update() self:moveAlongPath(self:getCurrentZoneAction(),dt()) end
        function towards:reachedEnd() self:setState(feed.new(self.animal)) end
        function feed:update() if hours()-self.startTime>1/30 then self:setState(leave.new(self.animal)) end end
        function leave:update() self:moveAlongPath(self:getCurrentZoneAction(),dt()) end
        function rest:update()
if hours()>self.wakeTime then
    self:setCurrentZoneAction('Follow')
    self:setState(follow.new(self.animal))
end
        end
        function zoneMovement:enter(a)
if not live(a) or not api.isAnimalZone(a:getAnimalZone()) then return end
action:set(a,a:getAnimalZone():getAction())
state:set(a,follow.new(a))
a:getBehavior().activeZone=a:getAnimalZone()
        end
        function zoneMovement:execute(a)
if not live(a) then return end
local s=state:get(a)
if s and s.animal==a then s:update() end
        end
        function zoneMovement:isMoving(a) return a.bMoving==true end
    end
    local function installRouteStates()
        AnimalPathFindState,searching=api.declareState('AnimalPathFindState',false,false,false,false)
        local tick=AnimalPathFindState.Param.ofLong('tick_count',0)
        AnimalPathFindState.TICK_COUNT=tick
        function searching:enter(a)
if not live(a) then return end
a.bPathfind,a.bMoving=true,false
tick:set(a,api.frameNo())
        end
        function searching:execute(a)
if not live(a) then return end
local goal=a.pathGoal
if not linked(a,goal) then a:pathFailed() return end
if a.pathResult=='Failed' then
    a:pathFailed()
    a:setShouldFollowWall(true)
    a.pathGoal,a.collidedThisFrame=goal,true
    walk(a,goal)
    a.bMoving=true
elseif a.pathResult=='Succeeded' then
    a.bPathfind=false
    a.bMoving=a:getCell():getChunkForGridSquare(goal:getX(),goal:getY(),0)==nil
    if not a.bMoving then routes[a]=nil end
    a.pathResult=nil
elseif routes[a] then
    face(a,routes[a][#routes[a]])
    a.bMoving=true
end
        end
        function searching:exit(a)
if not live(a) then return end
a.bPathfind,a.bMoving=false,false
routes[a],a.pathGoal,a.pathTargetChar,a.pathResult=nil,nil,nil,nil
a:getBehavior():doBehaviorAction()
        end
        function searching:animEvent(a,layer,track,event)
if live(a) and event and (event.eventName or ''):lower()=='playbreedsound' then
    a:onPlayBreedSoundEvent(event.parameterValue)
end
        end
        function searching:isMoving(a) return a.bMoving==true end
        AnimalFollowWallState,wall=api.declareState('AnimalFollowWallState',false,false,false,false)
        local class=AnimalFollowWallState
        local repath=class.Param.ofFloat('repathdelay',0)
        local remaining=class.Param.ofFloat('timetostop_following_wall',0)
        local clockwise=class.Param.of('cw','Boolean')
        local current=class.Param.of('currentdir','IsoDirections')
        class.REPATHDELAY,class.TIMETOSTOP_FOLLOWING_WALL,class.CW,class.CURRENTDIR=repath,remaining,clockwise,current
        function wall:enter(a)
if not live(a) then return end
local target=a.pathGoal or a.current
repath:set(a,0)
remaining:set(a,math.max(500,float(a.current:DistToProper(target:getX(),target:getY())*80)))
clockwise:remove(a) current:remove(a)
a.bMoving,a.wallStarted=true,true
        end
        function wall:decideRotation(a,side)
local value=clockwise:get(a)
if value~=nil then return value end
local d=a:getForwardIsoDirection()
if side==d then value=Rand.NextBool(2)
else value=d==side:RotRight() or d==side:RotRight():RotRight() end
clockwise:set(a,value)
return value
        end
        local function open(a,dx,dy)
local square=a.current
local tile=a:getCell():getGridSquare(square:getX()+dx,square:getY()+dy,square:getZ())
return linked(a,tile) and api.observedTile(tile) and api.observedTile(square)
    and not square:testCollideAdjacent(a,dx,dy,0)
        end
        function wall:go(x,y,a)
if not live(a) then return end
local tile=a:getCell():getGridSquare(x,y,a.current:getZ())
if not linked(a,tile) then return end
routes[a]=nil
a.pathGoal,a.pathTargetChar,a.pathResult=tile,nil,nil
a.collidedThisFrame=not walk(a,tile)
        end
        local function turnAway(a,leave)
if not live(a) or not Rand.NextBool(leave and 5 or 7) then return end
local dir=a:getForwardIsoDirection()
if leave and dir~=current:get(a) then return end
local dx,dy=math.abs(dir:dy()),math.abs(dir:dx())
if dx+dy~=1 or not open(a,-dx,-dy) or not open(a,dx,dy) then return end
local distance=Rand.NextBool(2) and 7 or -7
local x,y=truncate(a:getX())+dx*distance,truncate(a:getY())+dy*distance
if not linked(a,a:getCell():getGridSquare(x,y,a.current:getZ())) then return end
if leave then
    a:setShouldFollowWall(false)
    a:pathToLocation(x,y,a.current:getZ())
    a.bMoving=true
else wall:go(x,y,a) end
        end
        function wall:checkNoCollide(a) turnAway(a,true) end
        function wall:noCollide(a) turnAway(a,false) end
        function wall:followWall(a)
if not live(a) then return end
a.followingWall=true
local d=IsoDirections
local x,y=truncate(a:getX()),truncate(a:getY())
for _,side in ipairs({d.N,d.E,d.S,d.W}) do
    local dx,dy=side:dx(),side:dy()
    local adjacent=a.current:getAdjacentSquare(side)
    if api.scratchSquare(adjacent) and api.observedTile(adjacent) and a.current:testCollideAdjacent(a,dx,dy,0) then
        local cw=self:decideRotation(a,side)
        local along=cw and side:RotRight():RotRight() or side:RotLeft():RotLeft()
        local sx,sy=along:dx(),along:dy()
        if open(a,side==d.E and cw and -1 or sx,sy) then
            if current:get(a)~=along then
                self:go(x+40*sx-4*dx,y+40*sy-4*dy,a)
                current:set(a,along)
            end
        else self:go(x-40*dx,y-40*dy,a) end
        return
    end
end
        end
        function wall:updateParams(a)
local time=float(remaining:get(a)-getGameTime():getMultiplier())
if time<=0 then
    routes[a],a.pathGoal=nil,nil
    a.bMoving,a.followingWall=false,false
    a:setShouldFollowWall(false)
else remaining:set(a,time) end
        end
        function wall:execute(a)
if not live(a) then return end
self:updateParams(a)
if not a:shouldFollowWall() then return end
local delay=repath:get(a)
if delay>0 then repath:set(a,float(delay-getGameTime():getMultiplier())) return end
repath:set(a,10)
if a.collidedThisFrame then self:followWall(a) end
self:checkNoCollide(a)
local target=a.pathGoal
if target then
    local dx,dy=target:getX()-a:getX(),target:getY()-a:getY()
    if dx==0 and dy==0 then dy=0.0001 end
    a.direction=IsoDirections.fromAngle(dx,dy):ordinal()
end
        end
        function wall:exit(a)
if not live(a) then return end
a.bMoving,a.followingWall,a.wallStarted=false,false,false
a:setShouldFollowWall(false)
a:getBehavior():doBehaviorAction()
        end
        wall.animEvent=searching.animEvent
        function wall:isMoving(a) return self==wall end
    end
    function api.installAnimalStates()
        installRouteStates()
        installAmbientStates()
        AnimalClimbOverFenceState,climbing=api.declareState('AnimalClimbOverFenceState',false,false,false,false)
        local c=AnimalClimbOverFenceState
        for _,field in ipairs({'START_X','START_Y','Z','END_X','END_Y'}) do
c[field]=api.stateParameter(c,field:lower(),0)
        end
        for _,field in ipairs({'ZOMBIE_ON_FLOOR','SCRATCH','COUNTER','SOLID_FLOOR','SHEET_ROPE','RUN','SPRINT','COLLIDABLE'}) do
c[field]=api.stateParameter(c,field:lower(),false)
        end
        c.DIR,c.PREV_STATE=api.stateParameter(c,'dir'),api.stateParameter(c,'prev_state')
        function climbing:setParams(a,dir)
if not live(a) then return end
assert(dir==IsoDirections.N or dir==IsoDirections.S or dir==IsoDirections.W or dir==IsoDirections.E,'invalid direction')
local from=a.current
local to=from:getAdjacentSquare(dir)
c.START_X:set(a,from:getX()) c.START_Y:set(a,from:getY()) c.Z:set(a,from:getZ())
c.END_X:set(a,from:getX()+dir:dx()) c.END_Y:set(a,from:getY()+dir:dy())
c.DIR:set(a,dir) c.ZOMBIE_ON_FLOOR:set(a,false) c.PREV_STATE:set(a,a:getCurrentState())
c.COUNTER:set(a,to~=nil and to:has(IsoFlagType.solidtrans))
c.SOLID_FLOOR:set(a,to~=nil and to:TreatAsSolidFloor())
c.SHEET_ROPE:set(a,to~=nil and api.canDescendRope(a,to))
c.RUN:set(a,a.animalRunning==true) c.SPRINT:set(a,a.sprinting==true) c.COLLIDABLE:set(a,false)
        end
        function climbing:enter(a)
if not live(a) then return end
local dir=c.DIR:get(a)
local opposite=dir and a.current:getAdjacentSquare(dir)
if not a:canClimbFences() or not api.scratchSquare(opposite) or not a.current:isHoppableTo(opposite) then
    a:clearVariable('climbDown')
    a:setVariable('ClimbFence',false)
else a:setVariable('ClimbingFence',true) end
        end
        function climbing:execute(a)
if not live(a) then return end
a.animated=true
local dir=c.DIR:get(a)
if dir then a.direction=dir:ordinal() end
if a:getVariableBoolean('ClimbFenceStarted') and a:isVariable('ClimbFenceOutcome','fall') then a.bFalling=true end
        end
        function climbing:exit(a)
if not loose[a] then return end
a:clearVariable('ClimbFence') a:clearVariable('climbDown')
local dir=c.DIR:get(a)
if dir then a.direction=dir:Rot180():ordinal() end
        end
        function climbing:animEvent(a,layer,track,event)
if not live(a) or not event then return end
local name=(event.eventName or ''):lower()
if name=='climbed' then
    local dir=c.DIR:get(a)
    if dir then
        a:setVariable('climbDown',true)
        c.DIR:set(a,dir:RotLeft():RotLeft())
    end
elseif name=='climbdone' then
    a:clearVariable('climbDown') a:setVariable('ClimbFence',false)
end
        end
        function climbing:isIgnoreCollide(a,x,y,z,xx,yy,zz)
if not live(a) or z~=zz or z~=c.Z:get(a) then return false end
local x1,y1,x2,y2=c.START_X:get(a),c.START_Y:get(a),c.END_X:get(a),c.END_Y:get(a)
return math.min(x1,x2)<=math.min(x,xx) and math.min(y1,y2)<=math.min(y,yy)
    and math.max(x1,x2)>=math.max(x,xx) and math.max(y1,y2)>=math.max(y,yy)
        end
        local function slide(a,axis,target)
if not live(a) then return end
local value=a.position[axis]
local bound=float(float(0.05)*getGameTime():getThirtyFPSMultiplier())
local result=float(value+math.max(-bound,math.min(bound,target-value)))
if math.floor(result)~=math.floor(value) then return end
a.position[axis]=result
if axis==1 then a.nextX=result else a.nextY=result end
        end
        function climbing:slideX(a,x) slide(a,1,x) end
        function climbing:slideY(a,y) slide(a,2,y) end
        function climbing:getFence(a)
if not live(a) then return end
local cell,z=a:getCell(),c.Z:get(a)
local from=cell:getGridSquare(c.START_X:get(a),c.START_Y:get(a),z)
local to=cell:getGridSquare(c.END_X:get(a),c.END_Y:get(a),z)
if api.scratchSquare(from) and api.scratchSquare(to) then return from:getHoppableTo(to) end
        end
        function climbing:getFenceType(obj)
local sprite=obj:getSprite()
local key=sprite and sprite:getProperties():get(IsoPropertyType.FENCE_TYPE_LOW)
if key=='Sandbag' and obj:getName() and obj:getName():lower():find('gravel',1,true) then return 3 end
return ({Wood=0,Metal=1,Sandbag=2,Gravelbag=3,Barbwire=4,RoadBlock=5,MetalGate=6})[key] or 0
        end
        function climbing:getTripType(obj)
local kind=self:getFenceType(obj)
return kind==6 and 8 or kind==5 and 0 or kind
        end
        AnimalIdleState,idle=api.declareState('AnimalIdleState',false,false,false,false)
        AnimalWalkState,walking=api.declareState('AnimalWalkState',false,false,false,false)
        local petTime=api.stateParameter(AnimalIdleState,'pet_sound_time',0)
        AnimalIdleState.PET_SOUND_TIME=petTime
        function idle:execute(a)
if not live(a) or not a:isLocalPlayer() then return end
a:getBehavior():wanderIdle()
if a.eatFromTrough then face(a,a.eatFromTrough) end
if a.drinkFromTrough then face(a,a.drinkFromTrough) end
if a:isAnimalMoving() then walking:enter(a) end
        end
        function idle:animEvent(a,layer,track,event)
if not live(a) or not event then return end
local name=(event.eventName or ''):lower()
if name=='idleactionend' then
    if not a.sittingAnim and not a:isAnimalSitting() then a.idleAction=nil end
    a.sittingAnim=nil
elseif name=='playbreedsound' then
    if (event.parameterValue or ''):lower()=='petting' then
        local time=getTimestampMs()
        if time-petTime:get(a)<5000 then return end
        petTime:set(a,time)
    end
    a:onPlayBreedSoundEvent(event.parameterValue)
    a.playBreedSoundEvent=nil
end
        end
        function walking:enter(a) if live(a) then a.bMoving=true end end
        function walking:execute(a)
if not live(a) or not a:isLocalPlayer() then return end
local path=routes[a]
if not path then a.bMoving=false return end
local tile=path[1]
if a.collidedThisFrame then
    a:pathToLocation(tile:getX(),tile:getY(),tile:getZ())
    a.bPathfind,a.bMoving=true,true
else
    face(a,tile)
    if math.abs(tile:getX()-a:getX())<0.5 and math.abs(tile:getY()-a:getY())<0.5 then a.bMoving=false end
    a:getBehavior():wanderIdle()
end
        end
        function walking:exit(a)
if not live(a) then return end
a.bMoving=false
a:getBehavior():doBehaviorAction()
        end
        function walking:animEvent(a,layer,track,event)
if live(a) and event and (event.eventName or ''):lower()=='playbreedsound' then
    a:onPlayBreedSoundEvent(event.parameterValue)
end
        end
        function walking:isMoving(a) return self==walking end
        function walking:isPathClear(a,x,y,z)
if not live(a) then return false end
local cell=a:getCell()
if not cell:getChunkForGridSquare(math.floor(x),math.floor(y),math.floor(z)) then return false end
local map=api.pathMapFor(cell)
return map~=nil and not map:lineClearCollide(a:getX(),a:getY(),x,y,math.floor(z),a.pathTargetChar,3)
        end
        AnimalEatState,eating=api.declareState('AnimalEatState',false,false,false,false)
        function eating:enter(a)
if not live(a) then return end
if a:getData().eatingGrass or a.eatFromGround or a.eatFromTrough then
    a:getEmitter():playSound('AnimalFoleyEatGrass')
elseif not a.drinkFromTrough and a.eatingAnim=='feed' then
    a:getEmitter():playSound('AnimalFoleyFeedFromMother')
end
        end
        function eating:execute(a)
if not live(a) then return end
a.stateEventDelayTimer=300
if a.eatFromTrough then face(a,a.eatFromTrough) end
if a.eatFromGround then face(a,a.eatFromGround) end
if a.drinkFromTrough then face(a,a.drinkFromTrough) end
if a.drinkFromRiver then face(a,a.drinkFromRiver) end
if a.drinkFromPuddle then face(a,a.drinkFromPuddle) end
routes[a]=nil
        end
        function eating:exit(a)
if not loose[a] then return end
a:getEmitter():stopOrTriggerSoundByName('AnimalFoleyEatGrass')
a:getEmitter():stopOrTriggerSoundByName('AnimalFoleyFeedFromMother')
        end
        function eating:animEvent(a,layer,track,event)
if not live(a) or not a:isAnimalEating() or not event or (event.eventName or ''):lower()~='idleactionend' then return end
local data=a:getData()
a.eatingAnim,a.idleAction=nil,nil
if a.drinkFromTrough or a.drinkFromRiver or a.drinkFromPuddle then
    local tile=a.drinkFromRiver or a.drinkFromPuddle or a.drinkFromTrough:getSquare()
    if near(a,tile) then data:drink() else data:resetEatingCheck() end
elseif a.eatFromGround and (not offered(a.eatFromGround) or not near(a,a.eatFromGround:getSquare()))
    or a.eatFromTrough and not near(a,a.eatFromTrough:getSquare()) then data:resetEatingCheck()
elseif a.eatFromGround and a.eatFromGround:isPureWater(true) then data:drinkFromGround()
else data:eat() end
if not a:isAnimalEating() then self:exit(a) a:getBehavior().eating=nil end
        end
    end
    function api.runAnimalBehavior(a)
        if not live(a) then return end
        local state=a:getBehavior()
        a:setStateEventDelayTimer(a:getStateEventDelayTimer()-getGameTime():getThirtyFPSMultiplier())
        reattach(a)
        state:update()
        if not live(a) then return end
        if alerted and a:getCurrentState()==alerted then alerted:execute(a) return end
        state.alertedBy=nil
        if zoneMovement and a:getCurrentState()==zoneMovement then
if state.activeZone~=a:getAnimalZone() then zoneMovement:enter(a) end
zoneMovement:execute(a)
return
        end
        state.activeZone=nil
        if idle and a:getCurrentState()==idle then idle:execute(a) end
        api.updateAnimalPath(a)
        if not live(a) or not eating then return end
        if a:isAnimalEating() then
if not state.eating then state.eating=true eating:enter(a) end
eating:execute(a)
        elseif state.eating then
eating:exit(a)
state.eating=nil
        end
    end
    function api.stopAnimalBehavior(a)
        local state=states[a]
        if state then
local partner=state.mateHeldBy
if partner and partner.behaviorObject==a then
    partner.parent:stopAllMovementNow()
    partner:setDoingBehavior(false)
    partner:resetBehaviorAction()
end
if state.eating and eating then eating:exit(a) end
for _,slot in pairs(state.audio or {}) do slot:stop() end
state.eating=nil
state:setDoingBehavior(false)
state:resetBehaviorAction()
a.ignoredTrough:clear()
        end
        if a.luredBy then a:cancelLuring() else a:stopAllMovementNow() end
    end
end
-- The full inventory bytes remain under host control. This method only
-- attaches detached script objects to an authenticated carried-animal row.
function api.attachAnimal(row,owner,entries)
    owner.fullGenome,owner.geneticDisorder=HashMap.new(),ArrayList.new()
    for k,v in pairs(animal) do owner[k]=v end
    for _,entry in ipairs(entries) do
        setmetatable(entry.allele1,valueMT)
        setmetatable(entry.allele2,valueMT)
        owner.fullGenome:put(entry.name,setmetatable(entry,geneMT))
    end
    collectFlags(owner)
    owner.data=profileFor(owner)
    if api.metaGrid and owner.zoneId then
        local b=ByteBuffer.allocate(16)
        for i=1,16 do b:put(owner.zoneId[i]) end
        b:flip()
        owner.animalZone=api.metaGrid.animalZoneHandler:getZone(GameWindow.ReadUUID(b))
    end
    attached[owner]=true
    bindAnimalItem(row)
end
IsoAnimal={}
function IsoAnimal.new(cell,x,y,z,kind,requested,skeleton)
    local def=profiles[kind]
    if not def or not def.baseEncumbrance or not def.ageToGrow then return nil end
    local profile=description(kind)
    if type(requested)=='table' then requested=requested:getName() end
    local breed
    if requested and requested~='' then breed=profile:getBreedByName(requested)
    else breed=profile:getRandomBreed() end
    if not breed then return nil end
    cell=cell or getCell()
    for _,n in ipairs({x,y,z}) do
        assert(type(n)=='number' and n%1==0 and math.abs(n)<2147483644,'invalid animal position')
    end
    local square=cell:getGridSquare(x,y,z)
    local female=def.female==true or (not def.male and ZombRand(2)==0)
    local a={kind=kind,breed=breed:getName(),base=def.baseEncumbrance,cell=cell,
        square=square,current=square,position={x,y,z},direction=0,stats={},zoneId={},
        acceptance={},hours=0,lastPregnancy=0,lastMilk=0,lastImpregnate=0,pregnant=false,
        pregnancy_time=0,can_milk=false,milk=0,max_milk=0,preferred=-1,fertilized_time=0,
        fertilized=false,stress=0,weight=0,clutch=0,pet_timer=0,female=female,age=1,
        size=1,wild=false,id=-1,online=-1,item=0,health=100,attachMother=0,milkRemoved=0,
        virtualId=0,migrationGroup='',skeleton=skeleton==true}
    for i=1,16 do a.zoneId[i]=0 end
    local row={animal=a}
    api.attachAnimal(row,a,{})
    api.animalSnapshot(row)
    if a:checkForChickenpocalypse(nil) or a:checkForWater() then return nil end
    loose[a]=true
    a:initType(breed)
    a:setAnimalID(ZombRand(10000))
    a:initAge()
    AnimalGene.initGenome(a)
    collectFlags(a)
    a:getData():init()
    a:getAnimalVisual()
    a:initStress()
    a:setWild(def.wild==true)
    a.direction=ZombRand(8)
    return a
end
function IsoAnimal.createAnimalFromCorpse(body)
    local square=body:getSquare()
    if not square then return nil end
    local mod=body:getModData()
    local a=IsoAnimal.new(square:getCell(),square:getX(),square:getY(),square:getZ(),mod.AnimalType,mod.AnimalBreed)
    if not a then return nil end
    a:setCustomName(body:getCustomName())
    a:setModData(mod)
    a:getAnimalVisual():setSkinTextureName(body:getAnimalVisual():getSkinTexture())
    a:copyGenome(body:getAnimalGenome())
    a:copyGeneticDisorder(body:getAnimalGeneticDisorder())
    a:getData():setWeight(body:getWeight())
    return a
end
-- The nested AnimalInventoryItem form omits the IsoObject header. Build
-- its private v251 image and pass it through the signed native decoder
-- before appending any subclass bytes to the caller's buffer.
local function animalImage(a,id,registry)
    assert(attached[a],'invalid animal')
    assert(not a.data:getAttachedTree() and not a.data:getAttachedPlayer() and a.data:getWoolQuantity()==0,
        'unsupported carried animal attachment')
    local b=api.itemBuffer()
    for i=1,16 do b:put(a.zoneId[i]) end
    b:putFloat(a:getX()) b:putFloat(a:getY()) b:putFloat(a:getZ())
    b:putInt(a:getForwardIsoDirection():ordinal())
    a:getStats():save(b)
    GameWindow.WriteString(b,a:getAnimalType())
    GameWindow.WriteString(b,a:getBreed():getName())
    GameWindow.WriteString(b,a:getCustomName())
    assert(not a.modData or next(a.modData)==nil,'unsupported carried animal metadata')
    b:putInt(0) -- admitted animal ModData is empty
    b:putInt(id) b:putBoolean(a:isFemale()) b:putInt(a:getAnimalID())
    local genome=a:getFullGenomeList()
    assert(genome:size()<=128,'too many genes')
    b:putInt(genome:size())
    for i=0,genome:size()-1 do gene.save(genome:get(i),b,false) end
    b:put(0) -- no tree tether
    b:putInt(a:getAge()) b:putDouble(a:getHoursSurvived())
    b:putLong(getGameTime():getCalender():getTimeInMillis())
    b:putFloat(a:getAnimalSize()) b:putInt(a.attachMother) b:put(0)
    b:putBoolean(a.pregnant)
    if a.pregnant then b:putInt(a.pregnancy_time) end
    b:putBoolean(a.can_milk)
    b:putFloat(a.milk) b:putFloat(a.max_milk) b:putInt(a.milkRemoved)
    b:put(a.preferred)
    b:putInt(a.fertilized_time) b:putBoolean(a.fertilized)
    b:putFloat(a:getStress())
    local players={}
    for player in pairs(a.acceptance) do
        assert(#players<256 and type(player)=='number' and player%1==0
and player>=-32768 and player<=32767,'invalid animal acceptance')
        players[#players+1]=player
    end
    table.sort(players)
    b:putInt(#players)
    for _,player in ipairs(players) do b:putShort(player) b:putFloat(a.acceptance[player]) end
    b:putFloat(a.weight)
    b:putLong(a.lastPregnancy) b:putLong(a.lastMilk) b:putInt(a.lastImpregnate)
    b:putFloat(a:getHealth()) b:putDouble(a.virtualId)
    GameWindow.WriteString(b,a.migrationGroup)
    b:putInt(a:getCurrentClutchSize()) b:put(0) -- no hook
    b:putFloat(a:getPetTimer()) b:putBoolean(a:isWild()) b:putShort(a:getOnlineID())
    b:flip()
    api.decodeAnimalTail(api,registry,id,true,api.bufferRegion(b))
    return b
end
function api.writeAnimalItem(item,out,id)
    assert(item:getCurrentUses()==1 and not item:isActivated(),'invalid carried animal')
    out:put(animalImage(item.animal,id,item:getRegistry_id()))
end
-- Standalone hutch records carry a non-item id of zero. Use exactly the
-- enrolled species decoder for these payloads and for the nested nest form.
local function hutchRegistry()
    local def=getScriptManager():FindItem('Base.Animal',true)
    return assert(def and def[1],'unavailable carried animal definition')
end
function animal:save(out,debug,serialize)
    assert(attached[self] and self:getItemID()==0,'nested animal is still carried')
    local b=animalImage(self,0,hutchRegistry())
    if serialize~=false then out:put(1) out:put(36) end
    out:put(b)
end
function api.readHutchAnimal(b,version,header)
    assert(version==251,'unsupported hutch animal version')
    if header then assert(b:get()==1 and b:get()==36,'invalid hutch animal header') end
    local row,used=api.decodeAnimalTail(api,hutchRegistry(),0,false,api.bufferRegion(b))
    api.animalSnapshot(row)
    b:position(b:position()+used)
    loose[row.animal]=true
    return row.animal
end
function api.readAnimalItem(input,item,version,frame)
    assert(version==251 and frame.uses==1 and not frame.active,'unsupported carried animal')
    local staged,used=api.decodeAnimalTail(api,item:getRegistry_id(),frame.id,false,api.bufferRegion(input))
    api.animalSnapshot(staged)
    local icon=staged.animal:getInventoryIconTexture()
    input:position(input:position()+used)
    return function(x)
        bindAnimalItem(x)
        x.animal,x.animalName=staged.animal,staged.animalName
        x.animalWeight,x[8]=staged.animalWeight,staged[8]
        if icon then x:setIcon(icon) end
    end
end
-- A carried animal body has its own nested frame. It remains a local
-- projection and is never enrolled as a live map body or container ID.
do
    local body={}
    local mt={__index=body,__metatable=false}
    body.getAnimatable=api.body_animatable
    body.isPerformingGrappleAnimation=api.body_in_grapple_animation
    body.Say,body.IsSpeaking,body.getSayLine=api.body_say,api.body_speaking,api.body_say_line
    local animalRecords=setmetatable({},{__mode='k'})
    local function fresh()
        local v=setmetatable({objectId=-1,x=0,y=0,z=0,offsetX=0,offsetY=0,direction=0,angle=0,
female=false,zombie=false,skeleton=false,crawling=false,fakeDead=false,fallOnFront=false,
killedByFall=false,deathTime=-1,reanimateTime=-1,zombieStage=1,animalStage=0,
wasServer=true,outfit=0,animalSize=1,weight=0,shadow={0,0,0},modData={},
genes=ArrayList.new(),disorders=ArrayList.new()},mt)
        animalRecords[v]=true
        return v
    end
    function body:getObjectName() return 'DeadBody' end
    function body:getObjectID()
        if type(self.objectId)=='number' then
local key=ObjectIDManager.createObjectID(ObjectIDType.DeadBody)
key:set(self.objectId,ObjectIDType.DeadBody)
self.objectId=key
        end
        return self.objectId
    end
    function body:getObjectIDAsLong() return self:getObjectID():getObjectID() end
    function body:getSquare() return self.square end
    function body:getCurrentSquare() return self.square end
    function body:setSquare(value) self.square=value end
    function body:getX() return self.x end
    function body:getY() return self.y end
    function body:getZ() return self.z end
    function body:getModData() return self.modData end
    function body:getContainer() return self.container end
    function body:getVisual() return self.visual end
    function body:getAnimalVisual() return self.visual end
    function body:getAnimalType() return self.animalType end
    function body:getAnimalSize() return self.animalSize end
    function body:getAnimalGenome() return self.genes end
    function body:getAnimalGeneticDisorder() return self.disorders end
    function body:getBreed() return self.modData.AnimalBreed end
    function body:getCustomName() return self.customName end
    function body:getWeight() return self.weight end
    function body:getCorpseItem() return self.corpseItem end
    function body:isAnimal() return self.animalType~=nil and self.animalType~='' end
    function body:isFemale() return self.female end
    function body:isZombie() return self.zombie end
    function body:isCrawling() return self.crawling end
    function body:setCrawling(v) self.crawling=boolean(v) end
    function body:isFallOnFront() return self.fallOnFront end
    function body:setFallOnFront(v) self.fallOnFront=boolean(v) end
    function body:isKilledByFall() return self.killedByFall end
    function body:setKilledByFall(v) self.killedByFall=boolean(v) end
    function body:getAngle() return self.angle end
    function body:getDeathTime() return self.deathTime end
    function body:setDeathTime(t) self.deathTime=float(t) end
    function body:getReanimateTime() return self.reanimateTime end
    function body:setReanimateTime(t) self.reanimateTime=float(t) end
    function body:isSkeleton()
        if not self:isAnimal() then return self.skeleton end
        return type(self.modData.skeleton)=='string' and self.modData.skeleton:lower()=='true'
    end
    function body:isAnimalSkeleton() return self.modData.skeleton=='true' or self.modData.skeleton==true end
    function body:hasAnimalParts() return self.modData.parts==true end
    function body:getCarcassName()
        local breed=self:getBreed()
        return self:isAnimal() and breed and breed~='' and self.animalType..breed or ''
    end
    function body:getInitialItemAge(item)
        if self.visual.animalRotStage==1 then return item:getOffAgeMax() end
        local age=self.modData.deathAge
        return type(age)=='number' and age>24 and item:getOffAge() or 0
    end
    local function admitted(kind,name)
        if not profiles[kind] then return nil end
        local def=description(kind)
        local breed=def:getBreedByName(name)
        if breed then return def,breed end
    end
    function api.isPreviewAnimalBody(v)
        if not animalRecords[v] or api.isPreviewBody(v) or not v.visual or not v.animalType
or not v.modData or not v.modData.AnimalBreed or v.animalSize<=0 or v.weight<=0 then return false end
        return admitted(v.animalType,v.modData.AnimalBreed)~=nil
    end
    local function placed(v)
        local sq=api.isPreviewAnimalBody(v) and v:getSquare()
        return sq and api.scratchSquare(sq) and sq:getStaticMovingObjects():contains(v)
    end
    function IsoAnimal.modifyMeat(item,size,ratio)
        if not api.editablePreview(item) or not item.food or api.inResource(item) then return end
        size,ratio=float(size),float(ratio)
        local function scale(v)
return float(float(float(v*size)*ratio)*ZombRandFloat(0.9,1.1))
        end
        local hunger,calories=scale(item:getBaseHunger()),scale(item:getCalories())
        local lipids,proteins=scale(item:getLipids()),scale(item:getProteins())
        item:setHungChange(hunger)
        item:setBaseHunger(item:getHungerChange())
        item:setCalories(calories)
        item:setLipids(lipids)
        item:setProteins(proteins)
    end
    function IsoAnimal.addAnimalPart(part,player,body)
        if not api.isAnimalPart(part) or not part.item or not api.isPreviewPlayer(player)
or not placed(body) or body:getSquare():getCell()~=player:getCell() then return end
        local inv=player:getInventory()
        if not api.isScratchContainer(inv) or inv:getParent()~=player or inv.root~=inv then return end
        local size,ratio=body:getAnimalSize(),body:getModData().meatRatio
        if type(ratio)~='number' or ratio<=0 then ratio=1 end
        local low,high=float(part.minNb*size),float(part.maxNb*size)
        local sample=InventoryItemFactory.CreateItem(part.item)
        if not api.editablePreview(sample) then return end
        if sample.food then low,high=float(low*ratio),float(high*ratio) end
        local count=part.nb
        if count==-1 then count=ZombRand(truncate(low),truncate(high)) end
        count=math.max(1,count)
        if count>4096 or inv:getItems():size()+count>4096 then return end
        local pending=ArrayList.new()
        for i=1,count do
local v=InventoryItemFactory.CreateItem(part.item)
if not api.editablePreview(v) or v:getContainer() then return end
if v.food then IsoAnimal.modifyMeat(v,size,ratio) end
pending:add(v)
        end
        if not placed(body) or body:getSquare():getCell()~=player:getCell()
or player:getInventory()~=inv or inv:getParent()~=player then return end
        local commit=api.stageContainerAppend(inv,pending)
        local accepted=commit()
        if isServer() then
for _,item in ipairs(accepted) do GameServer.sendAddItemToContainer(inv,item) end
        end
    end
    function body:setOnHook(value) self.onHook=boolean(value) end
    function body:isOnHook() return self.onHook==true end
    function body:getInvIcon()
        if not self:isAnimal() then return self.invIcon end
        local stage=self:getAnimalVisual().animalRotStage
        if stage==-1 or stage==0 then return self.invIcon end
        if stage==1 then return (self.invIcon or 'null')..'Rotten' end
        return self.skelInvIcon
    end
    function body:getPickUpSound()
        if self:isAnimal() then
local _,breed=admitted(self.animalType,self:getBreed())
local sound=breed and breed:getSound('pick_up_corpse')
if sound and sound.soundName and sound.soundName:find('%S') then return sound.soundName end
        end
        return 'CorpseGrab'
    end
    function body:saveChange(kind,args,writer)
        if placed(self) and kind==IsoObjectChange.ANIMAL_ROT_STAGE then writer:putInt(self.visual.animalRotStage) end
    end
    function body:loadChange(kind,reader)
        if not placed(self) or kind~=IsoObjectChange.ANIMAL_ROT_STAGE then return end
        local b=api.bufferCursor(reader.bb)
        local stage=b:getInt()
        assert(stage>=-1 and stage<=4,'invalid animal rot stage')
        self.visual.animalRotStage,self.modData.animalRotStage=stage,stage
        self.atlasTex=nil
        self.square:invalidateRenderChunkLevel(2)
        reader.bb:position(b:position())
    end
    local function publish(v)
        if isServer() then GameServer.sendObjectChange(v,IsoObjectChange.ANIMAL_ROT_STAGE)
        else v.atlasTex=nil v.square:invalidateRenderChunkLevel(2) end
    end
    function body:changeRotStage(n)
        if not placed(self) or type(n)~='number' or n%1~=0 or n< -1 then return end
        if n>4 then self.square:removeCorpse(self,false) return end
        self.visual.animalRotStage=self.visual.animalRotStage-self.animalStage+n
        self.animalStage=n
        publish(self)
    end
    function body:updateAnimalRotting(now,interval)
        if not placed(self) or interval<=0 then return end
        local age=float(now-self.deathTime)
        local stages=math.modf(float(age/interval))
        local n=stages+self.animalStage
        self.modData.deathAge=age
        if stages<4 then n=math.max(-1,math.min(4,n)) end
        if n==self.visual.animalRotStage then return end
        if n>4 then self.square:removeCorpse(self,false) return end
        if n>=2 then self.modData.parts,self.modData.skeleton=false,true end
        self.visual.animalRotStage,self.modData.animalRotStage=n,n
        publish(self)
    end
    function api.updatePrivateCarcasses(now,interval)
        local list={}
        for v in pairs(animalRecords) do
if placed(v) then list[#list+1]=v end
        end
        table.sort(list,function(a,b)
if a.z~=b.z then return a.z<b.z end
if a.y~=b.y then return a.y<b.y end
if a.x~=b.x then return a.x<b.x end
return a.square:getStaticMovingObjects():indexOf(a)<b.square:getStaticMovingObjects():indexOf(b)
        end)
        for _,v in ipairs(list) do v:updateAnimalRotting(now,interval) end
    end
    local function icon(breed,baby,female,suffix)
        local prefix=baby and 'invIconBaby' or female and 'invIconFemale' or 'invIconMale'
        return breed[prefix..suffix]
    end
    function body:setAnimalData(owner)
        assert(attached[owner],'expected a carried animal')
        local kind=owner:getAnimalType()
        local def,breed=admitted(kind,owner:getBreed():getName())
        assert(breed,'unenrolled animal')
        local data=self:getModData()
        data.AnimalType,data.AnimalBreed=kind,breed:getName()
        data.meatRatio=owner:getMeatRatio()
        if type(setAnimalBodyData)=='function' then setAnimalBodyData(owner,data) end
        self.animalType,self.animalSize,self.female=kind,owner:getAnimalSize(),owner:isFemale()
        self.visual=newVisual(self)
        self.visual:copyFrom(owner:getAnimalVisual())
        self.weight=owner:getData():getWeight()
        self.customName=owner:getFullName()
        self.deathTime=float(getGameTime():getWorldAgeHours())
        self.invIcon=icon(breed,owner:isBaby(),self.female,'Dead')
        self.skelInvIcon=icon(breed,owner:isBaby(),self.female,'Skel')
        self.rottenTexture=breed:getRottenTexture()
        self.genes:clear()
        local list=owner:getFullGenomeList()
        for i=0,list:size()-1 do self.genes:add(pair(list:get(i))) end
        self.disorders:clear()
        self.disorders:addAll(owner:getGeneticDisorder())
        self.shadow={def.shadowbm or 0,def.shadowfm or 0,def.shadoww or 0}
    end
    IsoDeadBody={}
    if api.installBodyEvents then api.installBodyEvents(IsoDeadBody) end
    function IsoDeadBody.new(source,already,place)
        local object=fresh()
        if api.isPreviewActor and api.isPreviewActor(source) then
return api.constructHumanBody(object,source,already,place)
        elseif attached[source] then
object.x,object.y,object.z=source:getX(),source:getY(),source:getZ()
object.direction=source:getForwardIsoDirection():ordinal()
if place~=false then object.square=source:getCurrentSquare() end
object:setAnimalData(source)
        if loose[source] and source:isDead() then source:onDied(source,object) end
        else
assert(source==nil or source==getCell(),'unsupported body source')
        end
        return object
    end
    local function writeList(out,list,emit)
        local n=list:size()
        assert(n>=0 and n<=255,'invalid animal list length')
        out:put(n>127 and n-256 or n)
        for i=0,n-1 do emit(out,list:get(i)) end
    end
    local function readList(input,decode)
        local n=input:get()%256
        local list=ArrayList.new()
        for i=1,n do list:add(decode(input)) end
        return list
    end
    function body:saveAnimalGenetics(out,debug)
        assert(api.isPreviewAnimalBody(self),'detached animal body required')
        local b=api.itemBuffer()
        writeList(b,self.genes,function(dst,row) gene.save(row,dst,debug) end)
        writeList(b,self.disorders,GameWindow.WriteString)
        out:put(b:flip())
    end
    function body:loadAnimalGenetics(source,version,debug)
        assert(version==251 and animalRecords[self] and not api.isPreviewBody(self)
and admitted(self.animalType,self:getBreed()),'unsupported animal body')
        local b=api.bufferCursor(source)
        local genes=readList(b,function(input)
local row=setmetatable({},geneMT)
row:load(input,version,debug)
return row
        end)
        local disorders=readList(b,GameWindow.ReadString)
        source:position(b:position())
        self.genes,self.disorders=genes,disorders
    end
    local function flag(input)
        local b=input:get()
        assert(b==0 or b==1,'invalid body flag')
        return b==1
    end
    function body:save(out,debug)
        assert(admitted(self.animalType,self:getBreed()) and self.visual and self.weight>0
and self.animalSize>0 and self.direction>=0 and self.direction<8,'unsupported body profile')
        out:put(1) out:put(11)
        out:putFloat(float(self.offsetX)) out:putFloat(float(self.offsetY))
        out:putFloat(float(self.x)) out:putFloat(float(self.y)) out:putFloat(float(self.z))
        out:putInt(self.direction)
        out:putBoolean(next(self.modData)~=nil)
        if next(self.modData) then api.saveModFields(out,self.modData) end
        out:putBoolean(self.female) out:putBoolean(self.zombie) out:put(1)
        GameWindow.WriteString(out,self.animalType)
        out:putFloat(float(self.animalSize))
        self:saveAnimalGenetics(out,debug)
        GameWindow.WriteString(out,self.customName) GameWindow.WriteString(out,self.corpseItem)
        out:putFloat(float(self.weight))
        GameWindow.WriteString(out,self.invIcon)
        for i=1,3 do out:putFloat(float(self.shadow[i])) end
        local object=self:getObjectID()
        assert(object:getType()==ObjectIDType.DeadBody,'invalid body ID type')
        object:save(out)
        out:putBoolean(self.wasServer) out:putInt(self.outfit) out:put(0) out:put(1)
        self.visual:save(out)
        out:putBoolean(self.container~=nil)
        if self.container then
out:putInt(self.container.id)
self.container:save(out)
out:put(0) out:put(0)
        end
        out:putFloat(float(self.deathTime)) out:putFloat(float(self.reanimateTime))
        out:put((self.fallOnFront and 1 or 0)+(self.killedByFall and 2 or 0))
        out:putBoolean(self:isSkeleton()) out:putFloat(float(self.angle))
        out:put(self.zombieStage) out:put(self.animalStage)
        GameWindow.WriteString(out,self.rottenTexture) GameWindow.WriteString(out,self.skelInvIcon)
        out:putBoolean(self.crawling) out:putBoolean(self.fakeDead)
        out:putBoolean(self.bones~=nil)
        if self.bones then
assert(#self.bones<=256,'invalid bone count')
out:putInt(#self.bones)
for i,row in ipairs(self.bones) do
    out:putInt(i-1)
    for j=1,10 do out:putFloat(float(row[j])) end
end
        end
    end
    function body:load(source,version,debug)
        assert(version==251,'unsupported body version')
        assert(not api.isPreviewBody or not api.isPreviewBody(self),'cannot replace an owned body')
        local b=api.bufferCursor(source)
        local p=fresh()
        local function read() return float(b:getFloat()) end
        p.offsetX,p.offsetY=read(),read()
        p.x,p.y,p.z=read(),read(),read()
        p.direction=b:getInt()
        assert(p.direction>=0 and p.direction<8,'invalid body direction')
        if flag(b) then p.modData=api.loadModFields(b) end
        p.female,p.zombie=flag(b),flag(b)
        if not flag(b) then return api.readHumanBody(self,p,b,source,version) end
        p.animalType=GameWindow.ReadString(b)
        assert(admitted(p.animalType,p:getBreed()),'unknown animal profile')
        p.animalSize=read()
        p:loadAnimalGenetics(b,version,debug)
        p.customName,p.corpseItem=GameWindow.ReadString(b),GameWindow.ReadString(b)
        p.weight=read()
        assert(p.weight>0 and p.animalSize>0,'invalid body size')
        p.invIcon=GameWindow.ReadString(b)
        p.shadow={read(),read(),read()}
        p.objectId=ObjectIDManager.createObjectID(ObjectIDType.DeadBody)
        p.objectId:load(b)
        assert(p.objectId:getType()==ObjectIDType.DeadBody,'invalid body ID type')
        p.wasServer,p.outfit=flag(b),b:getInt()
        assert(not flag(b) and b:get()==1,'unsupported body visual')
        p.visual=newVisual(self)
        p.visual:load(b,version)
        if flag(b) then
p.container=ItemContainer.new(b:getInt(),'inventory',nil,self)
p.container:load(b,version)
assert(b:get()==0 and b:get()==0,'unsupported animal equipment')
        end
        p.deathTime,p.reanimateTime=read(),read()
        local flags=b:get()
        assert(flags>=0 and flags<=3,'invalid body flags')
        p.fallOnFront,p.killedByFall=flags%2==1,flags>=2
        p.skeleton,p.angle=flag(b),read()
        p.zombieStage,p.animalStage=b:get(),b:get()
        p.rottenTexture,p.skelInvIcon=GameWindow.ReadString(b),GameWindow.ReadString(b)
        p.crawling,p.fakeDead=flag(b),flag(b)
        if flag(b) then
local count=b:getInt()
assert(count>=0 and count<=256 and count*44<=b:remaining(),'invalid bone count')
p.bones={}
for i=1,count do
    local id=b:getInt()+1
    assert(id>0 and id<=count and not p.bones[id],'invalid bone index')
    local row={}
    for j=1,10 do row[j]=read() end
    p.bones[id]=row
end
        end
        self.container,self.bones,self.createdCorpseItem=nil,nil,nil
        for k,v in pairs(p) do self[k]=v end
        source:position(b:position())
    end
    local function applyIcons(item,corpse)
        local def,breed=admitted(corpse:getAnimalType(),corpse:getBreed())
        if not breed then return end
        local key=icon(breed,def:isBaby(),corpse:isFemale(),corpse:isSkeleton() and 'Skel' or 'Dead')
        if not key or key=='' then return end
        local texture=api.scriptTexture(key)
        item:setTexture(texture)
        item:setTexturerotten(api.knownScriptTexture(key..'Rotten') or texture)
    end
    local function applyItem(item,corpse)
        item:copyModData(corpse:getModData())
        local skel=corpse:isAnimalSkeleton()
        local key=skel and corpse.skelInvIcon or corpse.invIcon
        local texture=key and key~='' and api.scriptTexture(key) or nil
        if texture then item:setIcon(texture) end
        local rotten=corpse.invIcon and api.knownScriptTexture(corpse.invIcon..'Rotten')
        if rotten or texture then item:setTexturerotten(rotten or texture) end
        local text=skel and 'IGUI_Item_AnimalSkeleton' or 'IGUI_Item_AnimalCorpse'
        local name=corpse:getCustomName()
        item:setName(getText and getText(text,name) or name or text)
        item:setCustomName(true)
        item:setActualWeight(corpse.weight)
        item:setWeight(corpse.weight)
        item:setCustomWeight(true)
        item:setAge(corpse:getInitialItemAge(item))
    end
    function body:getCorpseItemType()
        if self:isAnimal() then return 'Base.CorpseAnimal' end
        return self:isFemale() and 'Base.CorpseFemale' or 'Base.CorpseMale'
    end
    function body:getItem()
        if self.createdCorpseItem then return self.createdCorpseItem end
        if not self:isAnimal() or not admitted(self.animalType,self:getBreed()) then return nil end
        local item=InventoryItemFactory.CreateItem(self:getCorpseItemType())
        if not item or not item.food or not api.editablePreview(item) then return nil end
        applyItem(item,self)
        item:storeInByteData(self)
        item.deadBodyObject,self.createdCorpseItem=self,item
        return item
    end
    local items=api.itemMethods
    function items:getDeadBodyObject() return self.deadBodyObject end
    local function readCarcass(item,square)
        if not api.editablePreview(item) or not item.food or not item:isAnimalCorpse() then return nil end
        local data=item:getByteData()
        if not data then return nil end
        local b=api.bufferCursor(data)
        b:rewind()
        if b:remaining()<8 or b:get()~=87 or b:get()~=86 or b:get()~=69 or b:get()~=82 then return nil end
        local version=b:getInt()
        if version~=251 then return nil end
        local corpse=fresh()
        corpse:load(b,version,false)
        assert(b:remaining()==0,'trailing animal body bytes')
        local mod=corpse:getModData()
        if item:hasModData() and tostring(item:getModData().skeleton):lower()=='true' then mod.skeleton='true' end
        local hours=item:getAge()*24
        if type(mod.deathAge)=='number' then
hours=hours+mod.deathAge
hours=hours-math.min(float(hours),float(corpse:getInitialItemAge(item)*24))
        end
        corpse:setDeathTime(getGameTime():getWorldAgeHours()-hours)
        mod.deathAge=hours
        if square then corpse:setSquare(square) end
        return corpse
    end
    local function defaultAnimalBody(item,square)
        if not api.editablePreview(item) or not item.food or not item:isAnimalCorpse() then return nil end
        local definitions=catalog.getAnimalDefsArray()
        if definitions:isEmpty() then return nil end
        local def=definitions:get(ZombRand(definitions:size()))
        local breed=def:getRandomBreed()
        if not breed then return nil end
        local a=IsoAnimal.new(getCell(),0,0,0,def:getAnimalType(),breed:getName())
        if not a then return nil end
        a.direction=ZombRand(8)
        a:setHealth(0)
        if square then a.square,a.current=square,square end
        local corpse=IsoDeadBody.new(a,true,square~=nil)
        local age=item:getAge()
        applyItem(item,corpse)
        item:setAge(age)
        return corpse
    end
    function items:createAndStoreDefaultDeadBody(square)
        if self:isHumanCorpse() then return api.createHumanCorpseItem(self,square) end
        local corpse=defaultAnimalBody(self,square)
        if corpse then self:storeInByteData(corpse) end
        return corpse
    end
    function items:loadCorpseFromByteData(square)
        if not self:getByteData() then return self:createAndStoreDefaultDeadBody(square) end
        if self:isHumanCorpse() then return api.readHumanCorpseItem(self,square) end
        local corpse=readCarcass(self,square)
        if corpse then
self:getByteData():rewind()
applyIcons(self,corpse)
        end
        return corpse
    end
end
"#;

// Detached enclosures are spatial indexes of the VM's visible
// objects. They have no sender or host-side persistence.
const ENCLOSURES: &str = r#"
local api,float=...
local function int(v)
    assert(type(v)=='number' and v%1==0 and v>=-2147483648 and v<=2147483647,'invalid enclosure coordinate')
    return math.floor(v)
end
local function unique(rows,value)
    if value and not rows:contains(value) then rows:add(value) end
end
local function feed(item)
    if item.food then return true end
    local kind=item:getAnimalFeedType()
    return item:IsDrainable() and kind~=nil and kind~=''
end
local all,animals=ArrayList.new(),ArrayList.new()
local zone={allZones=all,lastUpdate=0}
local farm={designationAnimalZoneList=animals,ZONE_TYPE='AnimalZone',
    ZONE_COLOR_R=float(0.2),ZONE_COLOR_G=float(0.2),ZONE_COLOR_B=float(0.9),
    ZONE_SELECTED_COLOR_R=float(0.2),ZONE_SELECTED_COLOR_G=float(0.8),ZONE_SELECTED_COLOR_B=float(0.9)}
DesignationZone,DesignationZoneAnimal=zone,farm
local methods={}
local farmMethods=setmetatable({},{__index=methods})
local function byId(rows,id)
    for i=0,rows:size()-1 do
        local row=rows:get(i)
        if row.id==id then return row end
    end
end
-- A streamed ranch belongs to its cell, even when several detached maps
-- contain enclosures with exactly the same coordinates.
local owner=setmetatable({},{__mode='k'})
local function byPlace(rows,x,y,z,kind,cell,strict)
    local fallback
    for i=0,rows:size()-1 do
        local row=rows:get(i)
        if (not kind or kind==row.type) and (z==nil or z==row.z) and x>=row.x and x<row.x+row.w
and y>=row.y and y<row.y+row.h then
if owner[row]==cell then return row end
if not strict and not owner[row] and not fallback then fallback=row end
        end
    end
    return fallback
end
local function extent(w,h)
    assert(w>=0 and h>=0 and w<=8192 and h<=8192 and w*h<=65536,'enclosure too large')
end
local function base(kind,name,x,y,z,x2,y2,special)
    local row={id=0,x=0,y=0,z=0,w=0,h=0,hourLastSeen=0,lastActionTimestamp=0,streamed=true}
    setmetatable(row,{__index=special and farmMethods or methods,__metatable=false})
    if kind==nil then return row end
    x,y,z,x2,y2=int(x),int(y),int(z),int(x2),int(y2)
    extent(math.abs(x-x2),math.abs(y-y2))
    row.id=ZombRand(9999999)+100000
    row.type,row.name=kind,name or ''
    row.x,row.y,row.z=math.min(x,x2),math.min(y,y2),z
    row.w,row.h=math.abs(x-x2),math.abs(y-y2)
    if not byId(all,row.id) then all:add(row) end
    return row
end
function zone.new(kind,name,x,y,z,x2,y2,sync) return base(kind,name,x,y,z,x2,y2,false) end
zone.addZone=zone.new
local function createFarm(name,x,y,z,x2,y2,cell)
    local row=base(farm.ZONE_TYPE,name,x,y,z,x2,y2,true)
    owner[row]=cell
    row.animals=HashSet.new()
    for _,key in ipairs({'corpses','troughs','hutchs','foodOnGround','nearWaterSquares','roofAreas'}) do
        row[key]=ArrayList.new()
    end
    row.nbOfDung,row.nbOfFeather=0,0
    animals:add(row)
    row:check()
    return row
end
function farm.new(name,x,y,z,x2,y2,sync) return createFarm(name,x,y,z,x2,y2,nil) end
function api.newRanchFarm(cell,zone)
    if api.scratchCell(cell) then
        return createFarm('Ranch',zone.x,zone.y,zone.z,zone.x+zone:getWidth(),zone.y+zone:getHeight(),cell)
    end
end
function api.releaseRanchFarms(cell)
    for row,c in pairs(owner) do
        if c==cell then
local it=row:getAnimalsInZone():iterator()
while it:hasNext() do
    local animal=it:next()
    if animal:getDZone()==row then
        animal:setDZone(nil)
        animal:getConnectedDZone():clear()
    end
end
animals:remove(row)
all:remove(row)
owner[row]=nil
        end
    end
end
function zone.getZoneById(id) return byId(all,id) end
function zone.getZone(x,y,z) return byPlace(all,x,y,z) end
function zone.getZoneByType(kind,x,y,z) return byPlace(all,x,y,z,kind) end
function zone.getZoneByNameAndType(kind,name)
    for i=0,all:size()-1 do
        local row=all:get(i)
        if row.name==name and (not kind or row.type==kind) then return row end
    end
end
function zone.getZoneByName(name) return zone.getZoneByNameAndType(nil,name) end
function zone.getAllZonesByType(kind)
    local result=ArrayList.new()
    for i=0,all:size()-1 do
        local row=all:get(i)
        if row.type==kind then result:add(row) end
    end
    return result
end
function zone.removeZone(value,arg)
    if type(value)=='string' then value=zone.getZoneByNameAndType(value,arg) end
    if value then all:remove(value) end
end
function zone.Reset() all:clear() end
function methods:getName() return self.name end
function methods:setName(name) self.name=name end
function methods:getId() return self.id end
function methods:getW() return self.w end
function methods:getH() return self.h end
function methods:getX() return self.x end
function methods:getY() return self.y end
function methods:getZ() return self.z end
local function corners(self)
    local cell=owner[self] or getCell()
    if not cell then return nil,nil end
    return cell:getGridSquare(self.x,self.y,self.z),cell:getGridSquare(self.x+self.w-1,self.y+self.h-1,self.z)
end
function methods:isStillStreamed()
    local a,b=corners(self)
    return a~=nil or b~=nil
end
function methods:isFullyStreamed()
    local a,b=corners(self)
    return a~=nil and b~=nil
end
local function unload(self)
    self.streamed=false
    self.hourLastSeen=math.floor(getGameTime():getWorldAgeHours())
end
function methods:unloading()
    if self.streamed and not self:isStillStreamed() then unload(self) end
end
function methods:loading()
    if not self.streamed and self:isFullyStreamed() then
        self.streamed=true
        if self.doMeta then self:doMeta(math.floor(getGameTime():getWorldAgeHours())-self.hourLastSeen) end
    end
end
function zone.update()
    local now=getTimeInMillis()
    if now<=zone.lastUpdate+2500 then return end
    zone.lastUpdate=now
    for i=0,all:size()-1 do
        local row=all:get(i)
        if not row.streamed then row:loading()
        elseif not row:isFullyStreamed() then unload(row) end
        if row.check then row:check() end
    end
end
function methods:getRandomSquare()
    if self.w<3 or self.h<3 then return nil end
    return (owner[self] or getCell()):getGridSquare(self.x+1+ZombRand(self.w-2),self.y+1+ZombRand(self.h-2),self.z)
end
function methods:getRandomFreeSquare()
    for i=1,1000 do
        local sq=self:getRandomSquare()
        if sq and sq:isFree(true) then return sq end
    end
    return self:getRandomSquare()
end
function methods:save(b)
    extent(int(self.w),int(self.h))
    b:putDouble(self.id)
    b:putInt(self.x) b:putInt(self.y) b:putInt(self.z)
    b:putInt(self.h) b:putInt(self.w)
    GameWindow.WriteString(b,self.type) GameWindow.WriteString(b,self.name)
    b:putInt(self.hourLastSeen)
end
function api.stageDesignation(b,version)
    assert(version==251,'unsupported enclosure format')
    local id=b:getDouble()
    assert(math.abs(id)<math.huge,'invalid enclosure id')
    local x,y,z,h,w=b:getInt(),b:getInt(),b:getInt(),b:getInt(),b:getInt()
    extent(w,h)
    local kind,name=GameWindow.ReadString(b),GameWindow.ReadString(b)
    local time=b:getInt()
    local x2,y2=int(x+w),int(y+h)
    local existing=byId(all,id)
    assert(not existing or existing.type==kind,'conflicting enclosure id')
    local function commit()
        local target=existing
        if kind==farm.ZONE_TYPE then
target=byId(animals,id) or farm.new(name,x,y,z,x2,y2,false)
        elseif not target then
target=zone.new(kind,name,x,y,z,x2,y2,false)
        end
        target.name,target.w,target.h,target.id,target.hourLastSeen=name,w,h,id,time
        unique(all,target)
        return target
    end
    return commit,id
end
function zone.load(input,version)
    local b=api.bufferCursor(input)
    local commit=api.stageDesignation(b,version)
    local target=commit()
    input:position(b:position())
    return target
end
function farm.getType() return farm.ZONE_TYPE end
function farm.getAllZones() return animals end
function farm.getZoneById(id) return byId(animals,id) end
function farm.getZone(x,y,z,cell) return byPlace(animals,x,y,z,nil,cell) end
function farm.getZoneF(x,y,z,cell) return byPlace(animals,math.floor(x),math.floor(y),math.floor(z),nil,cell) end
function farm.Reset() animals:clear() end
-- Expand edge-adjacent rectangles in the same order as a perimeter walk.
-- An explicit stack avoids recursive calls on long connected runs.
function farm.getAllDZones(result,first,previous)
    result=result or ArrayList.new()
    if not first then return result end
    unique(result,first)
    local pending={{first,previous}}
    while #pending>0 do
        local node=table.remove(pending)
        local z=node[1]
        extent(int(z.w),int(z.h))
        local start=result:size()
        local function visit(x,y)
local n=byPlace(animals,x,y,z.z,nil,owner[z],true)
if n~=node[2] then unique(result,n) end
        end
        for x=z.x,z.x+z.w-1 do visit(x,z.y-1) visit(x,z.y+z.h) end
        for y=z.y,z.y+z.h-1 do visit(z.x-1,y) visit(z.x+z.w,y) end
        for i=result:size()-1,start,-1 do pending[#pending+1]={result:get(i),z} end
    end
    return result
end
function farm.removeZone(value,sync)
    local linked=farm.getAllDZones(nil,value,nil)
    for i=0,linked:size()-1 do
        animals:remove(linked:get(i))
        all:remove(linked:get(i))
    end
end
function farm.isItemFood(drop)
    local item=drop:getItem()
    if not item then return false end
    if feed(item) then return true end
    local fluid=item:getFluidContainerFromSelfOrWorldItem()
    return fluid~=nil and item:isPureWater(true) and fluid:getRainCatcher()>0
end
function farm.isItemDung(drop)
    local item=drop:getItem()
    local script=item and item:getScriptItem()
    return script~=nil and script.isDung==true
end
function farm.isItemFeather(drop)
    local item=drop:getItem()
    return item~=nil and ItemTag.FEATHER~=nil and item:hasTag(ItemTag.FEATHER)
end
function farmMethods:addFoodOnGround(drop) unique(self.foodOnGround,drop) end
local function account(self,drop)
    if farm.isItemFood(drop) then self:addFoodOnGround(drop) end
    if farm.isItemDung(drop) then self.nbOfDung=self.nbOfDung+1 end
    if farm.isItemFeather(drop) then self.nbOfFeather=self.nbOfFeather+1 end
end
function farm.addItemOnGround(item,sq)
    local owner=farm.getZone(sq:getX(),sq:getY(),sq:getZ(),sq:getCell())
    if owner then account(owner,item) end
end
function farm.removeItemFromGround(item)
    local sq=item:getSquare()
    local owner=sq and farm.getZone(sq:getX(),sq:getY(),sq:getZ(),sq:getCell())
    if owner then owner.foodOnGround:remove(item) end
end
function farmMethods:addAnimal(animal) if api.isDetachedAnimal(animal) then self.animals:add(animal) end end
function farmMethods:removeAnimal(animal) self.animals:remove(animal) end
function farmMethods:addCorpse(v) if v:isAnimal() then unique(self.corpses,v) end end
function farmMethods:removeCorpse(v) if v:isAnimal() then self.corpses:remove(v) end end
function farmMethods:getAnimalsInZone() return HashSet.new(self.animals) end
function farmMethods:getCorpses()
    for i=self.corpses:size()-1,0,-1 do
        local v=self.corpses:get(i)
        local sq=v:getSquare()
        if not sq or not sq:getStaticMovingObjects():contains(v) then self.corpses:remove(i) end
    end
    return self.corpses
end
function farmMethods:getTroughs() return self.troughs end
function farmMethods:getHutchs() return self.hutchs end
function farmMethods:getFoodOnGround() return self.foodOnGround end
function farmMethods:getRoofAreas() return self.roofAreas end
function farmMethods:getNbOfDung() return self.nbOfDung end
function farmMethods:getNbOfFeather() return self.nbOfFeather end
function farm.addNewRoof(x,y,z)
    local owner=farm.getZone(x,y)
    if owner and z>owner.z then owner.roofAreas:add(Position3D.new(x,y,z)) end
end
local function connected(self,key)
    local out=ArrayList.new()
    local list=farm.getAllDZones(nil,self,nil)
    for i=0,list:size()-1 do
        local data=list:get(i)[key]
        if key=='animals' or key=='corpses' then
local iter=data:iterator()
while iter:hasNext() do
    local a=iter:next()
    if key=='corpses' or not a:isOnHook() then unique(out,a) end
end
        else out:addAll(data) end
    end
    return out
end
function farmMethods:getCorpsesConnected() return connected(self,'corpses') end
function farmMethods:getAnimalsConnected() return connected(self,'animals') end
function farmMethods:getTroughsConnected() return connected(self,'troughs') end
function farmMethods:getHutchsConnected() return connected(self,'hutchs') end
function farmMethods:getFoodOnGroundConnected() return connected(self,'foodOnGround') end
function farmMethods:getNearWaterSquaresConnected() return connected(self,'nearWaterSquares') end
function farmMethods:getRoofAreasConnected() return connected(self,'roofAreas') end
function farmMethods:getFullZoneSize()
    local total=0
    local rows=farm.getAllDZones(nil,self,nil)
    for i=0,rows:size()-1 do
        local row=rows:get(i)
        total=total+row.w*row.h
    end
    return total
end
local function considerWater(self,cell,x,y)
    for xx=x-1,x+1 do for yy=y-1,y+1 do
        local nextSquare=cell:getGridSquare(xx,yy,self.z)
        if nextSquare and nextSquare:isFree(false) and farm.getZone(xx,yy,self.z,cell)==self then
unique(self.nearWaterSquares,nextSquare)
        end
    end end
end
function farmMethods:check()
    if not self:isFullyStreamed() then return end
    extent(int(self.w),int(self.h))
    local old=self:getAnimalsInZone():iterator()
    while old:hasNext() do old:next():setDZone(nil) end
    self.animals:clear()
    for _,key in ipairs({'nearWaterSquares','hutchs','corpses','foodOnGround','roofAreas'}) do self[key]:clear() end
    self.nbOfDung,self.nbOfFeather=0,0
    local linked,cell=farm.getAllDZones(nil,self,nil),owner[self] or getCell()
    for x=self.x,self.x+self.w-1 do for y=self.y,self.y+self.h-1 do
        local sq=cell:getGridSquare(x,y,self.z)
        if sq then
if sq.haveRoof==true or sq.haveRoofFull and sq:haveRoofFull() then
    self.roofAreas:add(Position3D.new(x,y,self.z))
end
local moving=sq:getMovingObjects()
for i=0,moving:size()-1 do
    local a=moving:get(i)
    if api.isDetachedAnimal(a) then
        a:setDZone(self)
        local zones=a:getConnectedDZone()
        zones:clear()
        zones:addAll(linked)
    end
end
local objects=sq:getObjects()
for i=0,objects:size()-1 do
    local obj=objects:get(i)
    if obj.getItem and obj:getItem() and obj:getItem():getWorldItem()==obj then account(self,obj) end
    if api.isTrough and api.isTrough(obj) and obj:getLinkedY()==0 then unique(self.troughs,obj) end
    if api.isHutch and api.isHutch(obj) and not obj:isSlave() then unique(self.hutchs,obj) end
end
if sq.isWaterSquare and sq:isWaterSquare() then considerWater(self,cell,x,y) end
local static=sq:getStaticMovingObjects()
for i=0,static:size()-1 do
    local v=static:get(i)
    if v.isAnimal and v:isAnimal() and v.getAnimalGenome then self:addCorpse(v) end
end
        end
    end end
end
-- The trough owns either an ordinary preview inventory or water. A slave
-- refers to an existing square and never synthesizes its other half.
local trough={}
local troughs=setmetatable({},{__mode='k'})
function api.isTrough(v) return troughs[v]~=nil end
function trough:getObjectName() return 'FeedingTrough' end
function trough:getLinkedX() return self.linkedX end
function trough:getLinkedY() return self.linkedY end
function trough:setLinkedX(x) self.linkedX=int(x) end
function trough:setLinkedY(y) self.linkedY=int(y) end
function trough:isSlave() return self.linkedX>0 and self.linkedY>0 end
function trough:getMasterTrough()
    if not self:isSlave() then return self end
    local square=self:getSquare()
    if not square then return nil end
    local other=self:getCell():getGridSquare(self.linkedX,self.linkedY,math.floor(square:getZ()))
    if not other then return nil end
    local objects=other:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if api.isTrough(obj) then return obj end
    end
end
function trough:getLinkedAnimals() return self.linkedAnimals end
function trough:setLinkedAnimals(values) self.linkedAnimals=values end
function trough:addLinkedAnimal(a) if api.isDetachedAnimal(a) then unique(self.linkedAnimals,a) end end
function trough:getMaxFeed() return self.maxFeed end
function trough:setMaxFeed(amount) self.maxFeed=int(amount) end
function trough:getFeedAmount(kind) return self.feedingTypes:get(kind) or 0 end
function trough:getAllFeedingTypes() return ArrayList.new(self.feedingTypes:keySet()) end
function trough:isEmptyFeed() return self.feedingTypes:isEmpty() end
function trough:isItemAllowedInContainer(inv,item) return feed(item) end
function trough:getCurrentFeedAmount()
    local inv=self:getContainer()
    if not inv then return 0 end
    local list=inv:getItems()
    local total=0
    for i=0,list:size()-1 do
        local v=list:get(i)
        if v.food then total=float(total+math.abs(v:getHungerChange()))
        elseif feed(v) then total=float(total+float(v:getCurrentUses()*float(0.1))) end
    end
    return float(math.floor(float(total*100)+0.5)/100)
end
function trough:setMaxWater(water) self.maxWater=float(water) end
function trough:getMaxWater()
    local fc=self:getFluidContainer()
    return fc and fc:getCapacity() or 0
end
function trough:getWater()
    local fc=self:getFluidContainer()
    return fc and fc:getAmount() or 0
end
function trough:createFluidContainer()
    if not api.isTrough(self) or self:isSlave() or self:getFluidContainer() then return end
    local inv=self:getContainer()
    if inv and not inv:isEmpty() then return end
    local fc=FluidContainer.CreateContainer()
    fc:setCapacity(self.maxWater)
    fc:setRainCatcher(0.55)
    local accepted=FluidFilter.new()
    accepted:add(FluidType.Water)
    accepted:add(FluidType.TaintedWater)
    fc:setWhitelist(accepted)
    self.fluid=fc
end
function trough:removeFluidContainer()
    if api.isTrough(self) and self:getWater()==0 then self.fluid=nil end
end
function trough:updateLuaObject()
    if SGlobalObjects and type(SGlobalObjects.OnIsoObjectChangedItself)=='function' then
        SGlobalObjects.OnIsoObjectChangedItself('feedingTrough',self)
    end
end
function trough:onFluidContainerUpdate()
    self:checkContainer()
    self:checkOverlayAfterAnimalEat()
end
function trough:addWater(kind,amount)
    local fc=self:getFluidContainer()
    local value=Fluid.Get(kind) or kind
    if not api.writableFluid(fc) or value~=Fluid.Water and value~=Fluid.TaintedWater then return end
    local inv=self:getContainer()
    if inv and not inv:isEmpty() then return end
    fc:addFluid(value,math.max(0,float(amount)))
    self:onFluidContainerUpdate()
    self:updateLuaObject()
end
function trough:removeWater(amount)
    local fc=self:getFluidContainer()
    if not api.writableFluid(fc) then return end
    fc:removeFluid(math.max(0,float(amount)))
    self:onFluidContainerUpdate()
end
function trough:setContainer(inv)
    if not api.isTrough(self) or self:isSlave() or self.container==inv then return end
    if inv and (not api.isScratchContainer(inv) or inv:getParent() and inv:getParent()~=self
        or inv:getContainingItem() or self:getWater()>0) then return end
    if self.container then
        if not self.container:isEmpty() then return end
        self.container:setParent(nil)
    end
    self.container=inv
    if inv then inv:setParent(self) end
    api.fire('OnContainerUpdate')
end
function trough:checkContainer()
    if self:isSlave() then return end
    if self:getWater()>0 then self:setContainer(nil)
    elseif not self:getContainer() then self:setContainer(ItemContainer.new('trough',self:getSquare(),nil)) end
end
function trough:checkWaterFromRain()
    local inv=self:getContainer()
    if inv and not inv:isEmpty() then self:removeFluidContainer() end
end
function trough:update()
    self:checkWaterFromRain()
    self:checkContainer()
end
function trough:setDef(def) self.def=def end
function trough:setNorth(on) self.north=on==true end
function trough:doDef(def)
    self.maxWater=float(tonumber(def.maxWater) or 0)
    self.maxFeed=int(tonumber(def.maxFeed) or 0)
    self.def=def
end
function trough:initWithDef()
    if self:isSlave() or not self:getSprite() then return end
    local name=self:getSprite():getName()
    for _,def in pairs(FeedingTroughDef or {}) do
        for _,field in ipairs({'spriteW','spriteN'}) do
for _,tile in pairs(def[field] or {}) do
    if tile==name then self:doDef(def); return end
end
        end
    end
end
local function overlay(owner,def,amount,limit,water,linked,clear,transmit)
    if not def or not owner:getSprite() then return end
    if linked and owner:isSlave() then
        local master=owner:getMasterTrough()
        if master then
if water then amount,limit=master:getWater(),master:getMaxWater()
else amount,limit=master:getCurrentFeedAmount(),master:getMaxFeed() end
        end
    end
    local old=owner:getOverlaySprite()
    local name=not clear and old and old:getName() or nil
    local index
    if amount>=limit/2 then index=2
    elseif amount>(water and 10 or 1) then index=1 end
    local names=index and def[(water and 'spriteWaterOverlay' or 'spriteFoodOverlay')..index]
    if names then name=names[owner:getSprite():getName()] end
    owner:setOverlaySprite(name,transmit)
    if linked and owner:hasSpriteGrid() then
        local list=owner:getSpriteGridObjectsExcludingSelf(ArrayList.new())
        for i=0,list:size()-1 do
local other=list:get(i)
if api.isTrough(other) then overlay(other,def,amount,limit,water,false,clear,transmit) end
        end
    end
end
function trough:checkOverlayFull(transmit)
    overlay(self,self.def,self:getCurrentFeedAmount(),self:getMaxFeed(),false,true,false,transmit)
    overlay(self,self.def,self:getWater(),self:getMaxWater(),true,true,false,transmit)
end
function trough:checkOverlayAfterAnimalEat()
    if self:getContainer() then overlay(self,self.def,self:getCurrentFeedAmount(),self:getMaxFeed(),false,true,true,true)
    else overlay(self,self.def,self:getWater(),self:getMaxWater(),true,true,true,true) end
end
local function zoneFor(obj)
    local sq=obj:getSquare()
    if sq and sq:getCell()==getCell() then return farm.getZoneF(sq:getX(),sq:getY(),sq:getZ()) end
end
function trough:checkZone()
    local owner=zoneFor(self)
    if owner then unique(owner.troughs,self) end
end
function trough:onFoodAdded()
    self:removeFluidContainer()
    self:checkOverlayAfterAnimalEat()
    local owner=zoneFor(self)
    if not owner then return end
    local nearby=owner:getAnimalsConnected()
    for i=0,nearby:size()-1 do nearby:get(i):getData():callToTrough(self) end
end
function trough:onRemoveFood()
    self:checkOverlayAfterAnimalEat()
    local inv=self:getContainer()
    if inv and inv:isEmpty() then self:createFluidContainer() end
end
function trough:addToWorld()
    local state=troughs[self]
    if not state then return end
    state.add(self)
    self:getCell():addToProcessIsoObject(self)
    self:checkContainer()
    if self:getSquare() then
        local master=self:getMasterTrough()
        if master then master:checkOverlayAfterAnimalEat() end
    end
end
function trough:removeFromWorld()
    local state=troughs[self]
    if not state then return end
    local owner=zoneFor(self)
    if owner then owner.troughs:remove(self) end
    self:getCell():addToProcessIsoObjectRemove(self)
    state.remove(self)
end
local function fresh(cell)
    local obj=IsoObject.new(cell)
    troughs[obj]={add=obj.addToWorld,remove=obj.removeFromWorld}
    for key,value in pairs(trough) do obj[key]=value end
    obj.feedingTypes,obj.linkedAnimals=LinkedHashMap.new(),ArrayList.new()
    obj.maxFeed,obj.maxWater,obj.water,obj.linkedX,obj.linkedY,obj.north=0,0,0,0,0,false
    obj:setSpecialTooltip(true)
    return obj
end
IsoFeedingTrough={}
function IsoFeedingTrough.new(square,name,linked)
    local obj=fresh(name and square:getCell() or square)
    if name then
        obj:setSquare(square)
        obj:setSpriteFromName(name)
        obj.spriteName=name
        local sprite=obj:getSprite()
        local props=sprite:getProperties()
        local capacity=props:get(IsoPropertyType.CONTAINER_CAPACITY)
        local kind=props:get(IsoPropertyType.CONTAINER)
        if capacity and kind then
local inv=ItemContainer.new(kind,square,obj)
inv:setCapacity(int(tonumber(capacity)))
inv:setExplored(true)
obj.container=inv
        end
        local facing=props:get(IsoPropertyType.FACING)
        obj:setNorth(facing=='N' or facing=='S')
        local grid=sprite:getSpriteGrid()
        if linked then obj.linkedX,obj.linkedY=linked:getX(),linked:getY()
        elseif grid and grid:getSpriteIndex(sprite)~=grid:getWidth()*grid:getHeight()-1 then
obj.linkedX=square:getX()+grid:getWidth()-grid:getSpriteGridPosX(sprite)-1
obj.linkedY=square:getY()+grid:getHeight()-grid:getSpriteGridPosY(sprite)-1
        else obj:checkZone() end
        obj:initWithDef()
    end
    if obj:isSlave() then obj.container=nil else obj:createFluidContainer() end
    return obj
end
local function validFeed(inv)
    if not inv then return true end
    local list=inv:getItems()
    for i=0,list:size()-1 do
        local v=list:get(i)
        if not api.editablePreview(v) or not feed(v) then return false end
    end
    return true
end
local function writeTrough(self,out,debug)
    local inv=self:getContainer()
    assert(self:getContainerCount()<=1 and validFeed(inv),'unsupported feed container')
    assert(not self:isSlave() or not inv and not self:getFluidContainer(),'linked trough has contents')
    assert(not inv or self:getWater()==0,'mixed trough contents')
    local n=self.feedingTypes:size()
    assert(n<=4096,'too many feed types')
    out:putInt(n)
    local it=self.feedingTypes:entrySet():iterator()
    while it:hasNext() do
        local pair=it:next()
        GameWindow.WriteString(out,pair:getKey())
        out:putFloat(float(pair:getValue()))
    end
    out:putFloat(float(self.water))
    local slave=self:isSlave()
    out:putBoolean(slave)
    if slave then out:putInt(self.linkedX) out:putInt(self.linkedY) end
    out:putBoolean(self.north)
end
local function stageTrough(self,b,version,debug,containers,state)
    assert(#containers<=1 and validFeed(containers[1]),'invalid feed container')
    local rows=LinkedHashMap.new()
    local n=b:getInt()
    assert(n>=0 and n<=4096,'invalid feed type count')
    for i=1,n do
        local id=GameWindow.ReadString(b)
        assert(id and not rows:containsKey(id),'duplicate feed type')
        rows:put(id,float(b:getFloat()))
    end
    local water,x,y=float(b:getFloat()),0,0
    if b:getBoolean() then
        x,y=b:getInt(),b:getInt()
        assert(x>0 and y>0 and #containers==0,'invalid linked trough')
    end
    local north=b:getBoolean()
    return function()
        self.feedingTypes,self.water,self.linkedX,self.linkedY,self.north=rows,water,x,y,north
        self:initWithDef()
    end
end
api.registerObjectStream(37,fresh,api.isTrough,writeTrough,stageTrough)
local refresh=api.replaceTime
function api.replaceTime(values)
    refresh(values)
    if all:size()>0 and not GameTime.isGamePaused() then zone.update() end
end
"#;

const HUTCHES: &str = r#"
local api,float=...
local wire=api.objectWire
local hutches=setmetatable({},{__mode='k'})
local eggs=setmetatable({},{__mode='k'})
local hutch,nest={},{}
local manager={list=ArrayList.new()}
HutchManager={}
function HutchManager.getInstance() return manager end
function api.isHutch(o) return hutches[o]~=nil end
function api.nestEgg(v) return eggs[v]~=nil end
function manager:clear() self.list:clear() end
function manager:add(h)
    if api.isHutch(h) then self.list:add(h) end
end
function manager:remove(h) self.list:remove(h) end
function manager:reforceUpdate(h) if not self.list:contains(h) then self:add(h) end end
function manager:checkHutchExistInList(h)
    local sq=h:getSquare()
    if not sq then return false end
    for i=0,self.list:size()-1 do
        local other=self.list:get(i)
        if other.savedX==sq:getX() and other.savedY==sq:getY() and other.savedZ==sq:getZ()
and (not other:getSquare() or other:getCell()==sq:getCell()) then
other:setSquare(sq)
return true
        end
    end
    return false
end
function manager:updateAll()
    for i=0,self.list:size()-1 do
        local h=self.list:get(i)
        if api.isHutch(h) then h:update() end
    end
end
local function bounded(n,limit)
    assert(type(n)=='number' and n%1==0 and n>=0 and n<=limit,'invalid hutch count')
    return math.floor(n)
end
local function number(row,key)
    local n=tonumber(row and row[key]) or 0
    assert(math.abs(n)<2147483648 and n%1==0,'invalid hutch coordinate')
    return math.floor(n)
end
local function each(map,visit)
    local it=map:values():iterator()
    while it:hasNext() do visit(it:next()) end
end
local function newNest(owner,index)
    assert(api.isHutch(owner),'invalid hutch')
    return setmetatable({owner=owner,index=bounded(index,126),eggs=ArrayList.new()},{__index=nest,__metatable=false})
end
function nest:getIndex() return self.index end
function nest:getEggsNb() return self.eggs:size() end
function nest:getEgg(i) return self.eggs:get(i) end
local function portable(v)
    return api.editablePreview(v) and v.food and not v:getContainer() and not v:getWorldItem()
        and not v:isEquipped() and not (api.inResource and api.inResource(v))
end
function nest:addEgg(v)
    assert(portable(v) and not eggs[v] and self:getEggsNb()<10,'occupied or unavailable egg')
    self.eggs:add(v)
    eggs[v]=self
end
function nest:removeEgg(i)
    local v=self.eggs:remove(i)
    if v then eggs[v]=nil end
    return v
end
local function writeEggs(self,b,network)
    local size=bounded(self:getEggsNb(),10)
    b:put(size)
    for i=0,size-1 do
        local item=self:getEgg(i)
        assert(eggs[item]==self and portable(item),'transferred nest item')
        item:saveWithSize(b,network)
    end
end
local function readEggs(self,b,version)
    for i=1,bounded(b:get(),10) do
        local v=InventoryItem.loadItem(b,version)
        assert(v and v.food,'invalid nest item')
        self:addEgg(v)
    end
end
function nest:save(b)
    writeEggs(self,b,false)
    b:putBoolean(self.animal~=nil)
    if self.animal then
        assert(self.animal.hutch==self.owner and self.animal:getNestBoxIndex()==self.index,'detached nest occupant')
        self.animal:save(b,false,false)
    end
end
function nest:load(input,version)
    assert(not self.animal and self:getEggsNb()==0,'occupied nest')
    local b=api.bufferCursor(input)
    local staged=newNest(self.owner,self.index)
    readEggs(staged,b,version)
    if wire.readBool(b) then
        staged.animal=api.readHutchAnimal(b,version,false)
        staged.animal.nestBox,staged.animal.hutch=self.index,self.owner
    end
    self.animal,self.eggs=staged.animal,staged.eggs
    for i=0,self:getEggsNb()-1 do eggs[self:getEgg(i)]=self end
    input:position(b:position())
end
local function find(cell,x,y,z)
    local square=cell:getGridSquare(x,y,z)
    if not square then return nil end
    local objects=square:getSpecialObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if api.isHutch(obj) then return obj end
    end
end
function hutch:getObjectName() return 'IsoHutch' end
function hutch:isSlave() return self.linkedX>0 and self.linkedY>0 end
function hutch:getHutch()
    if self:isSlave() then return find(self:getCell(),self.linkedX,self.linkedY,self.linkedZ) end
    return self
end
function hutch:isOwner() return api.isHutch(self) end
function hutch:reforceUpdate() manager:reforceUpdate(self) end
function hutch:getAnimalInside() return self.animalInside end
function hutch:getAnimal(i) return self.animalInside:get(i) end
function hutch:getDeadBody(i) return self.deadBodiesInside:get(i) end
function hutch:getAnimalInNestBox(i)
    local box=self.nestBoxes:get(i)
    return box and box.animal
end
function hutch:getNestBox(i) return self.nestBoxes:get(i) end
function hutch:getMaxAnimals() return bounded(number(self.def,'maxAnimals'),127) end
function hutch:getMaxNestBox() return bounded(number(self.def,'maxNestBox'),126) end
function hutch:getEnterSpotX() return number(self.def,'enterSpotX') end
function hutch:getEnterSpotY() return number(self.def,'enterSpotY') end
function hutch:getEntrySq()
    local sq=self:getSquare()
    if sq then return sq:getCell():getGridSquare(sq:getX()+self:getEnterSpotX(),sq:getY()+self:getEnterSpotY(),sq:getZ()) end
end
function hutch:getHutchDirt() return self.hutchDirt end
function hutch:setHutchDirt(n) self.hutchDirt=float(n) end
function hutch:getNestBoxDirt() return self.nestBoxDirt end
function hutch:setNestBoxDirt(n) self.nestBoxDirt=float(n) end
function hutch:isOpen() return self.open end
function hutch:isDoorClosed() return not self.open end
function hutch:isAllDoorClosed() return not self.open and not self.openEggHatch end
function hutch:isEggHatchDoorOpen() return self.openEggHatch end
function hutch:isEggHatchDoorClosed() return not self.openEggHatch end
function hutch:haveEggHatchDoor()
    local sprite=self.def and self.def.openHatchSprite
    return sprite~=nil and sprite~=''
end
function hutch:haveRoomForNewEggs()
    local it=self.nestBoxes:values():iterator()
    while it:hasNext() do if it:next():getEggsNb()<10 then return true end end
    return false
end
local function definition(name)
    if not name or name=='' then return nil end
    for _,row in pairs(HutchDefinitions and HutchDefinitions.hutchs or {}) do
        if row.baseSprite==name then return row end
        for _,other in pairs(row.extraSprites or {}) do
if other.sprite==name or other.spriteOpen==name then return row end
        end
        for _,other in pairs(row.eggHatchDoors or {}) do
if other.sprite==name or other.closedSprite==name then return row end
        end
    end
end
local function changeSprites(self,rows,from,to)
    local sq=self:getSquare()
    if not sq then return end
    for _,row in pairs(rows or {}) do
        local before,after=row[from],row[to]
        if before and before~='' and after and after~='' then
local cell=sq:getCell()
local tile=cell:getGridSquare(sq:getX()+number(row,'xoffset'),sq:getY()+number(row,'yoffset'),sq:getZ())
local nextSprite=IsoSpriteManager.instance.namedMap:get(after)
if tile and nextSprite then
    local objects=tile:getSpecialObjects()
    for i=0,objects:size()-1 do
        local part=objects:get(i)
        if api.isHutch(part) and part:getSprite() and part:getSprite():getName()==before then
            part:setSprite(nextSprite)
        end
    end
end
        end
    end
end
function hutch:toggleDoor()
    self:reforceUpdate()
    self.open=not self.open
    changeSprites(self,self.def and self.def.extraSprites,
        self.open and 'sprite' or 'spriteOpen',self.open and 'spriteOpen' or 'sprite')
end
function hutch:toggleEggHatchDoor()
    self.openEggHatch=not self.openEggHatch
    changeSprites(self,self.def and self.def.eggHatchDoors,
        self.openEggHatch and 'closedSprite' or 'sprite',self.openEggHatch and 'sprite' or 'closedSprite')
end
function hutch:getAllHutchObjects()
    local list=ArrayList.new()
    if not self:getSquare() then return list end
    local head=self:getHutch()
    for x=self:getX()-2,self:getX()+2 do for y=self:getY()-2,self:getY()+2 do
        local sq=self:getCell():getGridSquare(x,y,self:getZ())
        if sq then
local values=sq:getSpecialObjects()
for i=0,values:size()-1 do
    local obj=values:get(i)
    if api.isHutch(obj) and obj:getHutch()==head then list:add(obj) end
end
        end
    end end
    return list
end
local function reserved(self,index)
    for i=0,self:getMaxNestBox() do
        local a=self:getAnimalInNestBox(i)
        if a and a:getData():getPreferredHutchPosition()==index then return true end
    end
    return false
end
local function free(self,index,ignore)
    return self:getAnimal(index)==nil and self:getDeadBody(index)==nil and (ignore or not reserved(self,index))
end
local function place(self,a,index)
    self.animalInside:put(index,a)
    a.hutch=self
    a:getData():setPreferredHutchPosition(index)
    a:getData():setHutchPosition(index)
    a:setItemID(0)
end
local function admit(self,a)
    if api.inMigration and api.inMigration(a) or api.boundHook and api.boundHook(a) then return false end
    return api.isDetachedAnimal(a) and a:getItemID()==0 and not a.hutch and not a:getContainer()
        and not a:isExistInTheWorld() and not self.animalInside:containsValue(a)
end
local function enterSlot(self,a)
    local count=self:getMaxAnimals()
    if count<=0 then return false end
    local pos=a:getData():getPreferredHutchPosition()
    if pos<0 or pos>=count then pos=ZombRand(count) end
    if not free(self,pos) then
        local open={}
        for i=0,count-1 do if free(self,i) then open[#open+1]=i end end
        if #open==0 then return false end
        pos=open[ZombRand(#open)+1]
    end
    return pos
end
function hutch:addAnimalInside(a,sync)
    if not admit(self,a) then return false end
    local pos=enterSlot(self,a)
    if not pos then return false end
    place(self,a,pos)
    return true
end
function api.enterAnimalHutch(a,h)
    if not hutches[h] or not h:isOpen() or not api.looseAnimal(a) or not api.placedAnimal(a)
        or api.inMigration(a) or a:isHeld() or a:getHutch() or a:getContainer() or a:getItemID()~=0
        or a:isOnHook() or a:isDead() or h.animalInside:containsValue(a) then return false end
    local sq,tile=a:getCurrentSquare(),h:getSquare()
    if not api.scratchSquare(sq) or not api.scratchSquare(tile) or tile:getCell()~=sq:getCell()
        or sq:DistToProper(tile)>=2 or not sq:canReachTo(tile) then return false end
    local pos=enterSlot(h,a)
    if not pos then return false end
    a:removeFromWorld()
    if api.placedAnimal(a) or a:isExistInTheWorld() then return false end
    h.animalOutside:remove(a)
    place(h,a,pos)
    return true
end
local function firstFree(self,a,ignore)
    if ignore==nil then return firstFree(self,a,false) or firstFree(self,a,true) end
    for i=0,self:getMaxAnimals()-1 do
        if free(self,i,ignore) then place(self,a,i); return true end
    end
    return false
end
function hutch:addAnimalInNestBox(a)
    if not api.isDetachedAnimal(a) or a:getItemID()~=0 or a:getNestBoxIndex()>=0 then return false end
    if a.hutch~=self and not admit(self,a) then return false end
    for i=0,self:getMaxNestBox() do
        local box=self:getNestBox(i)
        if box and not box.animal and box:getEggsNb()<10 then
box.animal,a.hutch,a.nestBox,a.eggTimerInHutch=a,self,i,ZombRand(350,600)
a:setItemID(0)
self.animalInside:remove(a:getData():getHutchPosition())
a:getData():setHutchPosition(-1)
return true
        end
    end
    return false
end
function hutch:tryFindAndRemoveAnimalFromNestBox(animal)
    each(self.nestBoxes,function(box)
        local a=box.animal
        if a and a:getAnimalID()==animal:getAnimalID() then
a.nestBox=-1
a:getData().eggTime=math.floor(getGameTime():getCalender():getTimeInMillis()/1000)+ZombRand(86400)
box.animal=nil
        end
    end)
end
function hutch:killAnimal(a)
    if not api.isHutch(self) or not api.looseAnimal(a) or a:getHutch()~=self
        or api.inMigration(a) or not api.scratchSquare(self:getSquare()) then return end
    local pos=a:getData():getHutchPosition()
    if self:getAnimal(pos)~=a or self:getDeadBody(pos) then return end
    a:setHealth(0)
    if a:isDead() then self.deadBodiesInside:put(pos,IsoDeadBody.new(a,false,false)) end
end
function hutch:removeAnimal(a)
    if not api.isDetachedAnimal(a) or a.hutch~=self then return end
    local pos=a:getData():getHutchPosition()
    if self:getAnimal(pos)==a then self.animalInside:remove(pos); self.deadBodiesInside:remove(pos) end
    a.hutch=nil
    a:getData():setHutchPosition(-1)
end
function hutch:addAnimalOutside(a)
    if api.isDetachedAnimal(a) and a.hutch==self then a.hutch=nil end
end
local function exit(self,a,sq)
    if not api.isHutch(self) or not api.scratchSquare(sq) or not api.looseAnimal(a) or a.hutch~=self
        or api.placedAnimal(a) or api.inMigration(a) or a:getNestBoxIndex()>=0 or a:isDead()
        or a:isHeld() or a:getContainer() or a:isOnHook() or sq:getCell()~=self:getCell() then return false end
    local d=a:getData()
    local slot=d:getHutchPosition()
    if self:getAnimal(slot)~=a or self:getDeadBody(slot) then return false end
    local cell,square,current,pos=a.cell,a.square,a.current,a.position
    a.hutch,a.cell,a.square,a.current=nil,sq:getCell(),sq,sq
    a.position={sq:getX(),sq:getY(),sq:getZ()}
    if not api.enterPopulation(a) then
        a.hutch,a.cell,a.square,a.current,a.position=self,cell,square,current,pos
        return false
    end
    self.animalInside:remove(slot)
    d:setPreferredHutchPosition(-1)
    d:setHutchPosition(-1)
    d.enterHutchTimerAfterDestroy=300
    a:getBehavior().enterHutchTimerAfterDestroy=300
    a:forceWanderNow()
    if not self.animalOutside:contains(a) then self.animalOutside:add(a) end
    return true
end
function hutch:releaseAllAnimals()
    local available=ArrayList.new()
    each(self.animalInside,function(a) available:add(a) end)
    for i=0,available:size()-1 do exit(self,available:get(i),self:getEntrySq()) end
end
function hutch:dropAllEggs()
    local sq=self:getSquare()
    if not sq or not sq.AddWorldInventoryItem then return end
    each(self.nestBoxes,function(box)
        local i=0
        while i<box:getEggsNb() do
local v=box:removeEgg(i)
sq:AddWorldInventoryItem(v,ZombRandFloat(0,0.8),ZombRandFloat(0,0.8),0)
if not v:getWorldItem() then box:addEgg(v); break end
        end
    end)
end
local function mayRemove(h)
    if not hutches[h] or not api.scratchSquare(h:getSquare()) or h:getObjectIndex()<0
        or not h.deadBodiesInside:isEmpty() then return false end
    if not h.animalInside:isEmpty() and not api.scratchSquare(h:getEntrySq()) then return false end
    local free=true
    each(h.nestBoxes,function(box) if box.animal then free=false end end)
    return free
end
function hutch:removeHutchObject(h)
    if not mayRemove(h) then return end
    h:releaseAllAnimals()
    if not h.animalInside:isEmpty() then return end
    h:dropAllEggs()
    local empty=true
    each(h.nestBoxes,function(box) if box:getEggsNb()>0 then empty=false end end)
    if empty then h:getSquare():RemoveTileObject(h,false) end
end
function hutch:removeHutch()
    local list=self:getAllHutchObjects()
    for i=0,list:size()-1 do if not mayRemove(list:get(i)) then return end end
    for i=0,list:size()-1 do self:removeHutchObject(list:get(i)) end
end
function hutch:addEgg(a)
    local box=self:getNestBox(a:getNestBoxIndex())
    if not box or box.animal~=a or box:getEggsNb()>=10 then return end
    local egg=a:createEgg()
    if not egg then return end
    box:addEgg(egg)
    self:tryFindAndRemoveAnimalFromNestBox(a)
    a.hutch=nil
    if not self:addAnimalInside(a) then
        a.hutch,a.nestBox,box.animal=self,box.index,a
    end
end
function hutch:addMetaEgg(a)
    if not api.isDetachedAnimal(a) then return false end
    for i=0,self:getMaxNestBox() do
        local box=self:getNestBox(i)
        if box and not box.animal and box:getEggsNb()<10 then
local egg=a:createEgg()
if not egg then return false end
box:addEgg(egg)
return true
        end
    end
    return false
end
function api.hatchEgg(item,h)
    if not api.editablePreview(item) or not item:isFertilized() or (api.inResource and api.inResource(item)) then return false end
    local kind,breed=item:getAnimalHatch(),item:getAnimalHatchBreed()
    if not kind or kind=='' then return false end
    local box=eggs[item]
    if box and h~=box.owner or h and not box then return false end
    local f=item.food
    local hour=getGameTime():getHour()
    local changed=(f.lastEggTimeCheck or 0)~=hour
    if changed then item:setFertilizedTime(item:getFertilizedTime()+1) end
    f.lastEggTimeCheck=hour
    if changed then api.syncFloorFood(item) end
    if item:getFertilizedTime()<item:getTimeToHatch() then return false end
    local script=AnimalDefinitions.getDef(kind)
    if not script or not script:getBreedByName(breed) or not item.eggGenome then return false end
    local inv,drop=item:getContainer(),item:getWorldItem()
    local x,y,z,cell=0,0,0,h and h:getCell() or getCell()
    local sq=drop and drop:getSquare()
    if not h then
        if drop then
if inv or not sq or not api.privateSquare(sq) or drop:getItem()~=item then return false end
x,y,z,cell=sq:getX(),sq:getY(),sq:getZ(),sq:getCell()
if x==0 and y==0 then return false end
        elseif inv and api.isScratchContainer(inv) and inv:getType()~='floor' and inv:getItems():contains(item) then
local actor=inv:getParent()
if api.isPreviewActor and api.isPreviewActor(actor) then
    x,y,z,cell=math.floor(actor:getX()),math.floor(actor:getY()),math.floor(actor:getZ()),actor:getCell()
end
        else return false end
    end
    local baby=IsoAnimal.new(cell,x,y,z,kind,breed)
    if not baby then return false end
    baby.fullGenome=item.eggGenome
    baby.attachBackToMother=item.motherId or 0
    AnimalGene.checkGeneticDisorder(baby)
    if h then
        local index=box.eggs:indexOf(item)
        if index<0 or not h:addAnimalInside(baby) then return false end
        box:removeEgg(index)
        if not api.consumePreview(item,nil) then
h:removeAnimal(baby)
box:addEgg(item)
return false
        end
    elseif inv then
        local child=InventoryItemFactory.CreateItem('Base.Animal')
        if not child or not child.setAnimal then return false end
        child:setAnimal(baby)
        if inv:AddItem(child)~=child then return false end
        if not api.consumePreview(item,inv) then api.consumePreview(child,inv); return false end
    else
        if not api.removePreviewItem(item) then return false end
        sq:getMovingObjects():add(baby)
    end
    return true
end
local function updateAnimal(self,a,hour)
    if a:isDead() then return end
    local multiplier=getGameTime():getMultiplier()
    local data=a:getData()
    local nested=a:getNestBoxIndex()>=0
    if nested then
        a.eggTimerInHutch=math.floor(math.max(0,float((a.eggTimerInHutch or 0)-multiplier)))
        if ZombRand(300)==0 then self.nestBoxDirt=math.min(100,self.nestBoxDirt+1) end
        if a.eggTimerInHutch<=0 then self:addEgg(a) end
    end
    if a:getAdef():isInsideHutchTime() then a:updateStress() else a:changeStress(float(multiplier/15000)) end
    local dirt=nested and self.nestBoxDirt or self.hutchDirt
    if dirt>20 and ZombRand(math.max(1,250-math.floor(dirt)))==0 then
        a:setHealth(float(a:getHealth()-float(float(float(0.01)*float(dirt/1000))*multiplier)))
    end
    if hour then data:updateHealth() end
    if not nested and not a:isDead() then data:checkEggs(getGameTime():getCalender(),false) end
    if hour and not a:isDead() then
        data:checkFertilizedTime()
        if self.hutchDirt<20 then a:setHealth(math.min(1,float(a:getHealth()+data:getHealthLoss(1)))) end
        a:setHoursSurvived(a:getHoursSurvived()+1)
        data:updateHungerAndThirst(false)
        if not nested and not self:isDoorClosed() and a:checkKilledByMetaPredator(getGameTime():getHour()) then return end
        if data:getAge()~=data:getDaysSurvived() then
data:setAge(math.floor(float(data:getDaysSurvived()+data:getAgeGrowModifier()-1)))
a:setHoursSurvived(data:getAge()*24)
data:growUp(false)
        end
    end
end
function hutch:doMeta(hours)
    local chance=math.max(1,math.min(10,25-self.animalInside:size()-self.animalOutside:size()))
    for i=1,hours do
        if ZombRand(chance)==0 then self.hutchDirt=math.min(100,self.hutchDirt+1) end
        if ZombRand(chance)==0 then self.nestBoxDirt=math.min(100,self.nestBoxDirt+1) end
        if self.hutchDirt==100 and self.nestBoxDirt==100 then break end
    end
end
function hutch:update()
    if self:isSlave() or not self:getSquare() or self:getObjectIndex()<0 then return end
    local clock=getGameTime()
    local hour=self.lastHourCheck~=clock:getHour()
    self.lastHourCheck=clock:getHour()
    local count=self.animalInside:size()
    if count>0 and ZombRand(math.max(4500,8000-count*100))==0 then self.hutchDirt=math.min(100,self.hutchDirt+1) end
    local entrants,others={},{}
    for i=0,self:getMaxAnimals()-1 do
        local a=self:getAnimal(i)
        if a and a:getNestBoxIndex()>=0 then self.animalInside:remove(i)
        elseif a then
a:getData():setHutchPosition(i)
updateAnimal(self,a,hour)
if a:isDead() then
    if not self:getDeadBody(i) then self:killAnimal(a) end
else
    local choices=(not a:isFemale() and not a:isBaby()) and entrants or others
    choices[#choices+1]=a
end
        end
    end
    each(self.nestBoxes,function(box)
        if box.animal then updateAnimal(self,box.animal,hour) end
        local i=0
        while i<box:getEggsNb() do
local egg=box:getEgg(i)
if not egg:checkEggHatch(self) then egg:update() i=i+1 end
        end
    end)
    if self.exitTimer>0 then self.exitTimer=math.max(0,float(self.exitTimer-clock:getMultiplier()))
    elseif self:isOpen() then
        local choices=#entrants>0 and entrants or others
        local animal=#choices>0 and choices[ZombRand(#choices)+1]
        if animal and animal:getNestBoxIndex()<0 then
local state=animal:getBehavior()
local forced=state.forcedOutsideHutch>0 and clock:getCalender():getTimeInMillis()>state.forcedOutsideHutch
if forced or state.forcedOutsideHutch==0 and animal:getAdef():isOutsideHutchTime() then
    if exit(self,animal,self:getEntrySq()) then
        state.forcedOutsideHutch=0
        self.exitTimer=ZombRandFloat(200,300)
    end
end
        end
    end
end
function hutch:addToWorld()
    hutches[self].register(self)
    if not self:isSlave() and not manager:checkHutchExistInList(self) then manager:add(self) end
end
function hutch:removeFromWorld()
    hutches[self].unregister(self)
    manager:remove(self)
    each(self.animalInside,function(a) a:removeFromUpdateLists() end)
end
local function fresh(cell)
    local obj=IsoObject.new(cell)
    hutches[obj]={register=obj.addToWorld,unregister=obj.removeFromWorld}
    for k,v in pairs(hutch) do obj[k]=v end
    obj.linkedX,obj.linkedY,obj.linkedZ=0,0,0
    obj.savedX,obj.savedY,obj.savedZ=0,0,0
    obj.lastHourCheck,obj.exitTimer=-1,0
    obj.animalInside,obj.deadBodiesInside=LinkedHashMap.new(),HashMap.new()
    obj.nestBoxes,obj.animalOutside=LinkedHashMap.new(),ArrayList.new()
    obj.hutchDirt,obj.nestBoxDirt=0,0
    obj.open,obj.openEggHatch=false,false
    return obj
end
IsoHutch={NestBox={new=newNest,maxEggs=10}}
function IsoHutch.getHutch(x,y,z) return find(getCell(),x,y,z) end
function IsoHutch.new(sq,north,name,def,linked)
    if north==nil then return fresh(sq) end
    local obj=fresh(sq:getCell())
    obj.def,obj.spriteName=def,name
    obj:setSquare(sq)
    obj:setSpriteFromName(name)
    if linked then
        obj.linkedX,obj.linkedY,obj.linkedZ=linked:getX(),linked:getY(),linked:getZ()
    elseif def then
        obj.type=def.name
        obj.savedX,obj.savedY,obj.savedZ=sq:getX(),sq:getY(),sq:getZ()
        if def.extraSprites then
for i=0,obj:getMaxNestBox() do obj.nestBoxes:put(i,newNest(obj,i)) end
        end
    end
    sq:AddSpecialObject(obj)
    if not linked and def and def.extraSprites then
        if not manager:checkHutchExistInList(obj) then manager:add(obj) end
        if sq:getCell()==getCell() or api.scratchSquare(sq) then
local zone=DesignationZoneAnimal.getZoneF(obj.savedX,obj.savedY,obj.savedZ,sq:getCell())
if zone and not zone.hutchs:contains(obj) then zone.hutchs:add(obj) end
        end
        for _,extra in pairs(def.extraSprites) do
local tile=sq:getCell():getGridSquare(obj.savedX+number(extra,'xoffset'),obj.savedY+number(extra,'yoffset'),obj.savedZ)
if tile then IsoHutch.new(tile,north,extra.sprite,def,sq) end
        end
    end
    return obj
end
local function writeHutch(self,b,debug)
    b:putInt(self.linkedX) b:putInt(self.linkedY) b:putInt(self.linkedZ)
    if self:isSlave() then return end
    assert(definition(self.spriteName),'missing hutch definition')
    wire.writeString(b,self.spriteName)
    b:putBoolean(self.open) b:putBoolean(self.openEggHatch)
    b:putInt(self.savedX) b:putInt(self.savedY) b:putInt(self.savedZ)
    local offset=b:position()
    b:putInt(0)
    local count=bounded(self.animalInside:size(),self:getMaxAnimals())
    b:put(count)
    each(self.animalInside,function(a)
        assert(a.hutch==self and a:getNestBoxIndex()<0,'invalid hutch occupant')
        a:save(b,debug)
    end)
    b:putInt(offset,b:position()-offset-4)
    b:putFloat(float(self.hutchDirt))
    b:putFloat(float(self.nestBoxDirt))
    local n=bounded(self.nestBoxes:size(),self:getMaxNestBox()+1)
    b:put(n)
    for i=0,n-1 do self:getNestBox(i):save(b) end
end
local function stageHutch(self,b,version,debug,containers,state)
    local staged=fresh(getCell())
    staged.linkedX,staged.linkedY,staged.linkedZ=b:getInt(),b:getInt(),b:getInt()
    if not staged:isSlave() then
        staged.spriteName=wire.readString(b)
        staged.def=assert(definition(staged.spriteName),'unknown hutch definition')
        staged.type=staged.def.name
        staged.sprite=IsoSpriteManager.instance:getSprite(staged.spriteName)
        staged.open,staged.openEggHatch=wire.readBool(b),wire.readBool(b)
        staged.savedX,staged.savedY,staged.savedZ=b:getInt(),b:getInt(),b:getInt()
        local size=b:getInt()
        assert(size>=1 and size<=b:remaining(),'invalid hutch section')
        local expected=b:position()+size
        local count=bounded(b:get(),staged:getMaxAnimals())
        local occupants={}
        for i=1,count do occupants[i]=api.readHutchAnimal(b,version,true) end
        assert(b:position()==expected,'invalid hutch occupant length')
        staged.hutchDirt,staged.nestBoxDirt=wire.finite(b:getFloat()),wire.finite(b:getFloat())
        local boxes=bounded(b:get(),staged:getMaxNestBox()+1)
        for i=0,boxes-1 do
local box=newNest(staged,i)
box:load(b,version)
staged.nestBoxes:put(i,box)
        end
        for _,a in ipairs(occupants) do
assert(staged:addAnimalInside(a,false) or firstFree(staged,a),'no available hutch position')
        end
    end
    return function()
        for _,key in ipairs({'linkedX','linkedY','linkedZ','savedX','savedY','savedZ','def','type','open',
'openEggHatch','animalInside','nestBoxes','hutchDirt','nestBoxDirt'}) do self[key]=staged[key] end
        if not self:isSlave() then self.spriteName,self.sprite=staged.spriteName,staged.sprite end
        each(self.animalInside,function(a) a.hutch=self end)
        each(self.nestBoxes,function(box)
box.owner=self
if box.animal then box.animal.hutch=self end
        end)
    end
end
function hutch:syncIsoObjectSend(output)
    assert(api.isHutch(self) and self:getSquare(),'unplaced hutch')
    local b=api.itemBuffer()
    b:putInt(self:getX()) b:putInt(self:getY()) b:putInt(self:getZ())
    b:put(self:getObjectIndex()) b:putBoolean(true) b:putBoolean(false)
    b:putBoolean(self.open) b:putBoolean(self.openEggHatch)
    b:putFloat(float(self.hutchDirt)) b:putFloat(float(self.nestBoxDirt))
    local count=bounded(self.nestBoxes:size(),127)
    b:put(count)
    for i=0,count-1 do writeEggs(self:getNestBox(i),b,true) end
    local dst=output.bb or output
    dst:put(b:flip())
end
function hutch:syncIsoObjectReceive(source,connection)
    assert(api.isHutch(self),'expected a detached hutch')
    local b=api.bufferCursor(source)
    local open,egg=wire.readBool(b),wire.readBool(b)
    local hutchDirt,nestDirt=wire.finite(b:getFloat()),wire.finite(b:getFloat())
    local count=bounded(b:get(),self.nestBoxes:size())
    local rows={}
    for index=0,count-1 do
        local box=newNest(self,index)
        readEggs(box,b,251)
        rows[index]=box
    end
    if open~=self.open then self:toggleDoor() end
    if egg~=self.openEggHatch then self:toggleEggHatchDoor() end
    self.hutchDirt,self.nestBoxDirt=hutchDirt,nestDirt
    for index=0,count-1 do
        local box=self:getNestBox(index)
        for i=0,box:getEggsNb()-1 do eggs[box:getEgg(i)]=nil end
        box.eggs=rows[index].eggs
        for i=0,box:getEggsNb()-1 do eggs[box:getEgg(i)]=box end
    end
    source:position(b:position())
end
api.registerObjectStream(38,fresh,api.isHutch,writeHutch,stageHutch)
local refresh,previous=api.replaceTime,nil
function api.replaceTime(values)
    refresh(values)
    if manager.list:isEmpty() or GameTime.isGamePaused() then return end
    local now=getGameTime():getWorldAgeHours()
    if previous~=now then previous=now; manager:updateAll() end
end
"#;

const OBJECT_IDS: &str = r#"
-- Per-VM signed-short handles. Allocation wraps exactly once at the
-- negative boundary and reserves -1, including when all live IDs collide.
local api=...
local objectIds,ids={},setmetatable({},{__mode='k'})
IsoObjectID=objectIds
objectIds.incorrect=-1
local function valid(n)
    assert(type(n)=='number' and n%1==0 and n>=-32768 and n<=32767,'expected short ID')
    return n
end
function objectIds.new(class)
    local value=setmetatable({},{__index=objectIds,__metatable=false})
    ids[value]={class=class,nextId=ZombRand(32766),objects=HashMap.new(),temp=ArrayList.new()}
    return value
end
function objectIds:allocateID()
    local state=ids[self]
    local n=state.nextId+1
    if n>32767 then n=-32768 elseif n==-1 then n=0 end
    state.nextId=n
    return n
end
function objectIds:put(id,value)
    if valid(id)==-1 then return end
    assert(value~=nil,'missing object')
    ids[self].objects:put(id,value)
end
function objectIds:remove(value)
    local map=ids[self].objects
    if type(value)=='number' then map:remove(valid(value))
    else
        local it=map:entrySet():iterator()
        while it:hasNext() do
local e=it:next()
if e:getValue()==value then map:remove(e:getKey()) return end
        end
    end
end
function objectIds:get(id) return ids[self].objects:get(valid(id)) end
function objectIds:size() return ids[self].objects:size() end
function objectIds:clear() ids[self].objects:clear() end
function objectIds:iterator() return ids[self].objects:values():iterator() end
function objectIds:getObjects(out)
    local it=self:iterator()
    while it:hasNext() do out:add(it:next()) end
end
function objectIds:asList()
    local list=ids[self].temp
    list:clear()
    self:getObjects(list)
    return list
end
local instances={}
AnimalInstanceManager=instances
local instance,map
function instances.getInstance()
    if not instance then
        map=objectIds.new(IsoAnimal)
        instance=setmetatable({},{__index=instances,__metatable=false})
    end
    return instance
end
function instances:allocateID()
    for i=1,32767 do
        local id=map:allocateID()
        if not map:get(id) then return id end
    end
    error('no free animal handle')
end
function instances:add(a,id)
    assert(api.looseAnimal(a) and valid(id)~=-1 and (not map:get(id) or map:get(id)==a),'invalid animal ID')
    map:remove(a)
    a.online=id
    map:put(id,a)
end
function instances:remove(a)
    if api.looseAnimal(a) and map:get(a:getOnlineID())==a then
        AnimalSynchronizationManager.getInstance():delete(a:getOnlineID())
        map:remove(a:getOnlineID())
    end
end
function instances:updateLocal(a)
    if api.looseAnimal(a) and map:get(a:getOnlineID())==a then
        AnimalSynchronizationManager.getInstance():setSendToClients(a:getOnlineID())
    end
end
function instances:update(a)
    if api.looseAnimal(a) and a:isLocalPlayer() and not api.inMigration(a) then self:updateLocal(a) end
end
function instances:get(id) return map:get(id) end
function instances:getAnimals() return map end
function instances:stop()
    local rows=map:asList()
    for i=0,rows:size()-1 do
        local a=rows:get(i)
        if api.releasePopulationAnimal then api.releasePopulationAnimal(a) end
    end
    map:clear()
end
"#;

const POPULATION: &str = r#"
-- The worker and main handoff run synchronously. Registration is local
-- to private squares. An absent or retained square keeps its group virtual.
local api,float=...
local refs=api.migrations
local worker,main=refs.worker,refs.main
local population,actors=refs.population,refs.actors
local zones,cell,virtual=AnimalZones,AnimalCell,VirtualAnimal
local instances,definitions=AnimalInstanceManager,MigrationGroupDefinitions
local function check(n)
    assert(type(n)=='number' and n%1==0 and math.abs(n)<=2147483647,'invalid population coordinate')
    return n
end
local function eligible(a)
    return api.looseAnimal(a) and not a:getVehicle() and not a:isDead() and not a:getHutch() and not a:isHeld()
        and not a:isOnHook() and not (api.boundHook and api.boundHook(a)) and not a:getContainer() and a:getItemID()==0
end
local function clipped(n,a,b) return float(math.max(a,math.min(n,b))) end
local function toVirtual(a)
    local v=virtual.new()
    v:setX(a:getX()) v:setY(a:getY()) v:setZ(a:getZ())
    v.moveForwardOnZone=a:isMoveForwardOnZone()
    local direction=a.forward or a:getForwardIsoDirection():ToVector()
    v.forwardDirection:set(direction.x,direction.y)
    v.id,v.migrationGroup=a.virtualId,a.migrationGroup
    v.animals:add(a)
    return v
end
function worker.getInstance() return population end
function main.getInstance() return actors end
function worker:init(client,server,minX,minY,width,height)
    assert(type(client)=='boolean' and type(server)=='boolean','invalid population settings')
    check(minX) check(minY) check(width) check(height)
    assert(width>0 and height>0 and width*height<=65536,'population area limit')
    if self.cells then self:stop() end
    self.client,self.server,self.minX,self.minY=client,server,minX,minY
    self.width,self.height,self.cells=width,height,{}
    self.loadedCells=ArrayList.new()
    if not client then
        for i=0,width*height-1 do self:allocCell(i) end
    end
end
local function offset(self,x,y)
    if not self.cells then return nil end
    local dx,dy=check(x)-self.minX,check(y)-self.minY
    if dx>=0 and dx<self.width and dy>=0 and dy<self.height then return dx+dy*self.width end
end
function worker:getCellFromCellPos(x,y)
    local i=offset(self,x,y)
    if i then return self.cells[i] end
end
function worker:getCellFromSquarePos(x,y)
    return self:getCellFromCellPos(math.floor(x/256),math.floor(y/256))
end
function worker:getCellFromChunkPos(x,y) return self:getCellFromSquarePos(x*8,y*8) end
function worker:allocCell(x,y)
    local i=y~=nil and offset(self,x,y) or y==nil and check(x)
    if not i or i<0 or i>=self.width*self.height then return end
    local c=self.cells[i]
    if c then c.addedJunctions=false
    else
        c=cell.alloc():init(self.minX+i%self.width,self.minY+math.floor(i/self.width))
        self.cells[i]=c
    end
    zones.createJunctions(c)
end
function worker:loadIfNeeded(c)
    c.loadedTime=getGameTime():getCalender():getTimeInMillis()
    if not c:isLoaded() then c:load() end
    if not self.loadedCells:contains(c) then self.loadedCells:add(c) end
end
local function lookup(self,x,y)
    local c=self:getCellFromSquarePos(x,y)
    if c then self:loadIfNeeded(c) end
    return c
end
function worker:getAnimalChunk(x,y)
    local c=lookup(self,x,y)
    if c then return c:getChunkFromSquarePos(x,y) end
end
function worker:getOrCreateAnimalChunk(x,y)
    local c=lookup(self,x,y)
    if c then return c:getOrCreateChunkFromSquarePos(x,y) end
end
local function lastCell(self,a)
    return self:getCellFromCellPos(a:getLastCellSavedToX(),a:getLastCellSavedToY())
end
function worker:removeFromWorld(a)
    if not api.looseAnimal(a) then return end
    local c=lastCell(self,a)
    if c then self:loadIfNeeded(c) c.dataChanged=true end
end
function worker:checkLastCellSavedTo(a)
    local c=lastCell(self,a)
    if c and c~=self:getCellFromSquarePos(a:getX(),a:getY()) then self:removeFromWorld(a) end
end
function worker:saveRealAnimals(list)
    for i=0,list:size()-1 do
        local a=list:get(i)
        if eligible(a) and not api.inMigration(a) then
self:checkLastCellSavedTo(a)
local c=lookup(self,a:getX(),a:getY())
if c then
    c.saveRealAnimalHack=c.saveRealAnimalHack or ArrayList.new()
    c.saveRealAnimalHack:add(toVirtual(a))
    c.dataChanged=true
    a:setLastCellSavedTo(c.x,c.y)
end
        end
    end
end
local function publish(self,map)
    if not self.loadedCells then return end
    for i=0,self.loadedCells:size()-1 do
        local c=self.loadedCells:get(i)
        if c.dataChanged then
if map then c:saveToBufferMap(map) else c:save() end
c.dataChanged=false
        end
    end
end
function worker:save() publish(self) end
function worker:saveToBufferMap(map) publish(self,map) end
function worker:stop()
    if self.cells then
        for _,c in pairs(self.cells) do c.dataChanged=false c:release() end
        self.cells=nil
    end
    if self.loadedCells then self.loadedCells:clear() end
end
function worker:isChunkLoadedWorldPos(x,y)
    local c=self:getCellFromSquarePos(x,y)
    return c~=nil and c:isChunkLoadedWorldPos(x,y)
end
function worker:loadChunk(x,y)
    local c=self:getCellFromChunkPos(x,y)
    if not c then return end
    c:setChunkLoaded(x,y,true)
    self:loadIfNeeded(c)
    local slot=c:getChunkFromChunkPos(x,y)
    if slot and not slot.animals:isEmpty() then
        local loaded=self:passToMain(slot.animals)
        for _,v in ipairs(loaded) do slot.animals:remove(v) end
        c.dataChanged=true
        c:releaseChunkIfEmpty(slot)
    end
end
function worker:unloadChunk(x,y)
    local c=self:getCellFromChunkPos(x,y)
    if c then c:setChunkLoaded(x,y,false) end
end
function worker:addAnimal(v)
    if not refs.owners[v] then return false end
    local slot=self:getOrCreateAnimalChunk(v.x,v.y)
    if not slot then return false end
    local existing=slot:findAnimalByID(v.id)
    if existing==v or slot.animals:contains(v) then return true end
    for i=0,v.animals:size()-1 do
        local a=v.animals:get(i)
        if not eligible(a) or (refs.held[a] and refs.held[a]~=v) then return false end
    end
    if existing then
        for i=v.animals:size()-1,0,-1 do
local a=v.animals:get(i)
if existing.animals:contains(a) or existing:findAnimalById(a:getAnimalID()) then v.animals:remove(i) end
        end
        existing.animals:addAll(v.animals)
    else slot.animals:add(v) end
    v.removed=false
    zones.addAnimalChunk(slot)
    slot.cell.dataChanged=true
    return true
end
function worker:removeFromChunk(v)
    local slot=self:getAnimalChunk(v.x,v.y)
    if not slot or not slot.animals:contains(v) then return end
    slot.animals:remove(v)
    refs.unbind(v)
    slot.cell.dataChanged=true
    slot.cell:releaseChunkIfEmpty(slot)
end
function worker:moveAnimal(v,x,y)
    if not refs.owners[v] or not self:getCellFromSquarePos(x,y) then return end
    self:removeFromChunk(v)
    v:setX(x) v:setY(y)
    if self:isChunkLoadedWorldPos(x,y) then
        local row=ArrayList.new()
        row:add(v)
        if #self:passToMain(row)>0 then v:setRemoved(true) return end
    end
    self:addAnimal(v)
end
function worker:passToMain(list) return actors:fromWorker(list) end
function main:loadChunk(x,y) population:loadChunk(x,y) end
function main:unloadChunk(x,y) population:unloadChunk(x,y) end
function main:addAnimal(v) return population:addAnimal(v) end
function main:removeFromWorld(a) population:removeFromWorld(a) end
local chunks,placed={},setmetatable({},{__mode='k'})
local function sourceChunk(x,y)
    return chunks[refs.key(math.floor(x/8),math.floor(y/8))]
end
local function plan(v)
    if not refs.owners[v] or v.animals:isEmpty() then return end
    local ch=sourceChunk(v.x,v.y)
    if not ch then return end
    local originX,originY=ch.x*8,ch.y*8
    local results,seen={},{}
    for i=0,v.animals:size()-1 do
        local a=v.animals:get(i)
        if seen[a] or not eligible(a) or placed[a] or a:isExistInTheWorld()
or (refs.held[a] and refs.held[a]~=v) then return end
        seen[a]=true
        local x,y=v.x,v.y
        if a.virtualId~=0 or (a.migrationGroup and a.migrationGroup~='') then
x=clipped(x+ZombRand(-3,3),originX+0.1,originX+7.9)
y=clipped(y+ZombRand(-3,3),originY+0.1,originY+7.9)
        end
        local sq=ch.cell:getGridSquare(x,y,v.z)
        if not api.scratchSquare(sq) or sq:getChunk()~=ch.chunk then return end
        results[#results+1]={a=a,sq=sq,x=x,y=y,cell=ch.cell}
    end
    return results
end
function main:fromWorker(list)
    local accepted={}
    for i=0,list:size()-1 do
        local v=list:get(i)
        local targets=plan(v)
        if targets then
local registry=instances.getInstance()
for _,row in ipairs(targets) do row.id=registry:allocateID() end
for _,row in ipairs(targets) do
    local a,sq=row.a,row.sq
    a.position={row.x,row.y,v.z}
    a.direction=IsoDirections.getRandom():ordinal()
    a.forward={x=float(v.forwardDirection.x+ZombRand(360)),y=float(v.forwardDirection.y+ZombRand(360))}
    a.square,a.current,a.last,a.cell=sq,sq,sq,row.cell
    a.virtualId,a.migrationGroup=v.id,v.migrationGroup
    local farm=DesignationZoneAnimal.getZone(sq:getX(),sq:getY(),sq:getZ(),sq:getCell())
    if farm then a.fromMeta=true a:setDZone(farm) end
    sq:getMovingObjects():add(a)
    local objects=row.cell:getObjectList()
    if not objects:contains(a) then objects:add(a) end
    registry:add(a,row.id)
    placed[a]=row
end
refs.unbind(v)
accepted[#accepted+1]=v
        end
    end
    return accepted
end
function api.releasePopulationAnimal(a)
    local old=placed[a]
    if not old then return end
    api.stopAnimalBehavior(a)
    if api.scratchCell(old.cell) then old.cell:getObjectList():remove(a) end
    if api.privateSquare(old.sq) then old.sq:getMovingObjects():remove(a) end
    if a.square~=old.sq and api.privateSquare(a.square) then a.square:getMovingObjects():remove(a) end
    if a:getDZone() then a:setDZone(nil) end
    instances.getInstance():remove(a)
    a.square,a.current,a.last,a.online=nil,nil,nil,-1
    placed[a]=nil
end
function api.placedAnimal(a) return placed[a]~=nil end
function api.movePopulationSnapshot(a,target,pred)
    local r=placed[a]
    if not r or not eligible(a) or api.inMigration(a) or a:getSquare()~=r.sq or a:getCurrentSquare()~=r.sq
        or a:getData():getAttachedTree() or a:getData():getAttachedPlayer() or not api.scratchSquare(r.sq)
        or not api.scratchSquare(target) or target:getCell()~=r.cell or a:getCell()~=r.cell
        or not r.cell:getObjectList():contains(a) or not r.sq:getMovingObjects():contains(a)
        or target:getMovingObjects():contains(a) or not target:isFree(false) then return end
    a:stopAllMovementNow()
    r.sq:getMovingObjects():remove(a)
    target:getMovingObjects():add(a)
    a.last,a.current,a.square,r.sq=r.sq,target,target,target
    a.position,a.zoneCheckTimer={pred.x,pred.y,pred.z},0
end
function api.stepPopulationAnimal(a,nextTile)
    local r=placed[a]
    if not r or not eligible(a) or api.inMigration(a) or a:getSquare()~=r.sq or a:getCurrentSquare()~=r.sq
        or not api.scratchSquare(r.sq) or not api.scratchSquare(nextTile) or nextTile:getCell()~=r.cell
        or not r.sq:getMovingObjects():contains(a)
        or r.sq:isHoppableTo(nextTile) and not api.animalFenceStep(a,r.sq,nextTile)
        or not r.sq:isHoppableTo(nextTile) and not r.sq:canReachTo(nextTile)
        or nextTile:getMovingObjects():contains(a) then return false end
    local x,y,z=nextTile:getX(),nextTile:getY(),nextTile:getZ()
    local dir=IsoDirections.fromAngle(x-r.sq:getX(),y-r.sq:getY()):ordinal()
    r.sq:getMovingObjects():remove(a)
    nextTile:getMovingObjects():add(a)
    a.last,a.current,a.square,r.sq=r.sq,nextTile,nextTile,nextTile
    a.position,a.direction,a.zoneCheckTimer={x,y,z},dir,0
    a:sendExtraUpdateToClients()
    return true
end
function api.enterPopulation(a,existing)
    if not eligible(a) or api.inMigration(a) or placed[a] then return false end
    local sq=a:getCurrentSquare()
    if not api.scratchSquare(sq) or a:getCell()~=sq:getCell() then return false end
    local objects=sq:getCell():getObjectList()
    if objects:contains(a) or sq:getMovingObjects():contains(a) then return false end
    local registry=instances.getInstance()
    if existing and existing~=-1 then
        if registry:get(existing)~=a or a:getOnlineID()~=existing then return false end
    else registry:add(a,registry:allocateID()) end
    sq:getMovingObjects():add(a)
    objects:add(a)
    placed[a]={sq=sq,cell=sq:getCell()}
    a:checkZone()
    a:sendExtraUpdateToClients()
    return true
end
function main:saveRealAnimals()
    local list=ArrayList.new()
    for a in pairs(placed) do
        if api.scratchSquare(a:getCurrentSquare()) and a:isExistInTheWorld() then list:add(a) end
    end
    population:saveRealAnimals(list)
end
local controller={}
AnimalPopulationManager=controller
local active
function controller.getInstance()
    if not active then
        active=setmetatable({stopped=false,client=false,newChunks={},recentlyRemoved=ArrayList.new()},
{__index=controller,__metatable=false})
    end
    return active
end
function controller:n_init(client,server,x,y,w,h) population:init(client,server,x,y,w,h) end
function controller:init(grid)
    local x,y,w,h=grid:getMinX(),grid:getMinY(),grid:getWidth(),grid:getHeight()
    if not x or not y or not w or not h then return end
    if population.cells then self:stop() end
    refs.setGrid(grid)
    self.client,self.minX,self.minY,self.width,self.height,self.stopped=false,x,y,w,h,false
    self:n_init(false,true,x,y,w,h)
end
function controller:n_loadChunk(x,y) actors:loadChunk(x,y) end
function controller:n_unloadChunk(x,y) actors:unloadChunk(x,y) end
function controller:n_saveRealAnimals(list) population:saveRealAnimals(list) end
function controller:n_save() population:save() end
function controller:n_stop() population:stop() end
function controller:n_addAnimal(a)
    if not eligible(a) or api.inMigration(a) then return false end
    local v=toVirtual(a)
    definitions.initValueFromDef(v)
    return actors:addAnimal(v)
end
function controller:addChunkToWorld(ch)
    if self.client or self.stopped or not population.cells then return end
    local c=population:getCellFromChunkPos(ch.wx,ch.wy)
    if not c then return end
    local id=refs.key(ch.wx,ch.wy)
    local cx,cy=ch.wx,ch.wy
    local owner
    for z=math.max(-32,ch:getMinLevel()),math.min(31,ch:getMaxLevel()) do
        for y=0,7 do for x=0,7 do
local sq=ch:getGridSquare(x,y,z)
if api.scratchSquare(sq) and sq:getChunk()==ch then
    owner=sq:getCell()
    if owner:getChunk(cx,cy)~=ch or api.squareGrid(sq)~=refs.getGrid() then return end
    break
end
        end end
        if owner then break end
    end
    if not owner or (chunks[id] and chunks[id].chunk~=ch) then return end
    chunks[id]={cell=owner,chunk=ch,x=cx,y=cy}
    if ch.isNewChunk and ch:isNewChunk() then self.newChunks[id]=true end
    self:n_loadChunk(cx,cy)
end
function controller:addToRecentlyRemoved(a)
    if not api.looseAnimal(a) or self.recentlyRemoved:contains(a) then return end
    a.removedFromWorldMs=getGameTime():getCalender():getTimeInMillis()
    self.recentlyRemoved:add(a)
end
function controller:virtualizeAnimal(a)
    if self.stopped or not placed[a] then return end
    if self:n_addAnimal(a) then
        a:unloaded()
        self:addToRecentlyRemoved(a)
        api.releasePopulationAnimal(a)
    end
end
function controller:removeChunkFromWorld(ch)
    if self.client or self.stopped then return end
    local id=refs.key(ch.wx,ch.wy)
    if not chunks[id] or chunks[id].chunk~=ch then return end
    self:n_unloadChunk(ch.wx,ch.wy)
    local todo={}
    for a in pairs(placed) do
        if sourceChunk(a:getX(),a:getY())==chunks[id] then todo[#todo+1]=a end
    end
    for _,a in ipairs(todo) do self:virtualizeAnimal(a) end
    self.newChunks[id],chunks[id]=nil,nil
end
function controller:update()
    local stamp=getGameTime():getCalender():getTimeInMillis()
    for i=self.recentlyRemoved:size()-1,0,-1 do
        local a=self.recentlyRemoved:get(i)
        if stamp-a.removedFromWorldMs>5000 then self.recentlyRemoved:remove(i) end
    end
end
function controller:save()
    if not self.client then actors:saveRealAnimals() self:n_save() end
end
function controller:saveToBufferMap(map)
    if not self.client then actors:saveRealAnimals() population:saveToBufferMap(map) end
end
function controller:stop()
    if self.client then return end
    self.stopped=true
    self:n_stop()
    instances.getInstance():stop()
    self.newChunks,chunks={},{}
    self.recentlyRemoved:clear()
end
local previous
function refs.tick()
    if GameTime.isGamePaused() then return end
    local stamp=getGameTime():getWorldAgeHours()
    if previous==stamp then return end
    previous=stamp
    if active and not active.stopped then active:update() end
    local todo={}
    for a in pairs(placed) do todo[#todo+1]=a end
    for _,a in ipairs(todo) do
        if api.scratchSquare(a:getCurrentSquare()) and placed[a] then a:update() end
    end
end
"#;

const MIGRATIONS: &str = r#"
-- Script migration groups resolve through the enrolled animal catalog.
-- A chunk owns its own tracks and never writes to world chunk files.
local api,float=...
local definitions,grouped,virtual,zones,chunk={}, {}, {}, {}, {}
local currentGrid
local function grid() return currentGrid or api.metaGrid end
local held=setmetatable({},{__mode='kv'})
function api.inMigration(a) return held[a]~=nil end
local function bind(v)
    for i=0,v.animals:size()-1 do held[v.animals:get(i)]=v end
end
local function unbind(v)
    for i=0,v.animals:size()-1 do
        local a=v.animals:get(i)
        if held[a]==v then held[a]=nil end
    end
end
MigrationGroupDefinitions=definitions
MigrationGroupDefinitions.MigrationGroupDefinitionsGrouped=grouped
VirtualAnimal=virtual
AnimalZones=zones
AnimalChunk=chunk
local function attach(methods,row) return setmetatable(row,{__index=methods,__metatable=false}) end
local function now() return getGameTime():getWorldAgeHours() end
local function finite(n)
    assert(type(n)=='number' and math.abs(n)<math.huge,'invalid migration value')
    return n
end
local function integer(n)
    n=float(tonumber(n))
    return n<0 and math.ceil(n) or math.floor(n)
end
local function count(n)
    assert(n>=0 and n<=4096 and n%1==0,'migration record limit')
    return n
end
local function draw(low,high)
    if low>=high then return low end
    return ZombRand(low,high+1)
end
local defaults={maxAnimal=0,minAnimal=0,maxMale=0,babyChance=0,minTimeBeforeEat=10,maxTimeBeforeEat=60,
    timeToEat=30,minTimeBeforeSleep=180,maxTimeBeforeSleep=600,timeToSleep=30,speed=1,
    trackChance=200,poopChance=200,brokenTwigsChance=200,herbGrazeChance=200,furChance=200,flatHerbChance=200}
local periods={'eatPeriodStart','eatPeriodEnd','sleepPeriodStart','sleepPeriodEnd'}
local names={male='male',female='female',baby='baby',possiblebreed='possibleBreed'}
for k in pairs(defaults) do names[k:lower()]=k end
for _,k in ipairs(periods) do names[k:lower()]=k end
function definitions.new()
    local row={}
    for key,v in pairs(defaults) do row[key]=v end
    return attach(definitions,row)
end
function grouped.new() return {chance=0} end
local function groups(source)
    local result=ArrayList.new()
    for _,value in pairs(source) do
        local entry=grouped.new()
        entry.animal,entry.chance=value.animal,integer(value.chance or 0)
        result:add(entry)
    end
    return result
end
local function parseField(row,key,value)
    local label=names[tostring(key):lower()]
    if not label then return end
    local text=tostring(value):match('^%s*(.-)%s*$')
    if label=='speed' then row.speed=float(tonumber(text))
    elseif defaults[label] then row[label]=integer(text)
    elseif label=='male' or label=='female' or label=='baby' then row[label]=text
    else
        local list=ArrayList.new()
        for s in text:gmatch('[^,]+') do list:add(s) end
        row[label]=list
    end
end
local loadedFrom
function definitions.loadMigrationsDefinitions()
    local result=HashMap.new()
    for key,value in pairs(MigrationGroupDefinitions or {}) do
        if type(value)=='table' and value~=grouped and key~='migrationDef' then
local def=definitions.new()
def.type=tostring(key)
if value.groups then def.group=groups(value.groups)
else for field,v in pairs(value) do parseField(def,field,v) end end
result:put(def.type,def)
        end
    end
    definitions.migrationDef,loadedFrom=result,MigrationGroupDefinitions
end
function definitions.getMigrationDefs()
    if not definitions.migrationDef or loadedFrom~=MigrationGroupDefinitions then definitions.loadMigrationsDefinitions() end
    return definitions.migrationDef
end
function definitions.Reset() definitions.migrationDef=nil end
function definitions:getRandBreed()
    if not self.possibleBreed or self.possibleBreed:isEmpty() then return nil end
    return self.possibleBreed:get(ZombRand(self.possibleBreed:size()))
end
local function choose(def)
    local total=0
    for i=0,def.group:size()-1 do total=total+def.group:get(i).chance end
    if total<=0 then return nil end
    local draw=ZombRand(total)
    local threshold=0
    for i=0,def.group:size()-1 do
        local option=def.group:get(i)
        threshold=threshold+option.chance
        if threshold>=draw then return definitions.getMigrationDefs():get(option.animal) end
    end
end
function definitions.generatePossibleAnimals(owner,kind)
    local def=definitions.getMigrationDefs():get(kind)
    local seen={}
    while def and def.group and not def.group:isEmpty() do
        if seen[def] then return nil end
        seen[def]=true
        def=choose(def)
    end
    if not def then return nil end
    count(def.maxMale+def.maxAnimal*2+owner.animals:size())
    local id=ZombRand(1000000)+1000000
    local result=ArrayList.new()
    local function create(typeName,female)
        local a=IsoAnimal.new(getCell(),0,0,0,typeName,def:getRandBreed())
        if not a then return false end
        if female then a:randomizeAge() end
        a.virtualId,a.migrationGroup=id,def.type
        result:add(a)
        if female and a:getData():canHaveBaby() and ZombRand(100)<def.babyChance then
local baby=a:addBaby()
if baby then result:add(baby) end
        end
        return true
    end
    for i=1,count(def.maxMale) do if not create(def.male,false) then return nil end end
    for i=1,count(draw(count(def.minAnimal),count(def.maxAnimal))) do if not create(def.female,true) then return nil end end
    owner.migrationGroup=def.type
    owner.animals:addAll(result)
    return result
end
function definitions.getNextEatTime(name)
    local row=definitions.getMigrationDefs():get(name)
    if not row then return 0 end
    return now()+draw(row.minTimeBeforeEat,row.maxTimeBeforeEat)/60
end
function definitions.getNextSleepTime(name)
    local row=definitions.getMigrationDefs():get(name)
    if not row then return 0 end
    return now()+draw(row.minTimeBeforeSleep,row.maxTimeBeforeSleep)/60
end
function definitions.initValueFromDef(a)
    local row=definitions.getMigrationDefs():get(a.migrationGroup)
    if not row then return end
    for _,k in ipairs({'speed','timeToEat','timeToSleep','trackChance','poopChance','brokenTwigsChance',
        'herbGrazeChance','furChance','flatHerbChance'}) do a[k]=row[k] end
    for _,k in ipairs(periods) do
        local source=row[k]
        if source then
for i=0,source:size()-1 do
    local value=tonumber(source:get(i))
    assert(value and value%1==0,'invalid animal activity hour')
    a[k]:add(value)
end
        end
    end
end
local function vec()
    local v={x=0,y=0}
    function v:set(x,y) self.x,self.y=float(x),float(y); return self end
    return v
end
local owners=setmetatable({},{__mode='k'})
function virtual.new()
    local a=attach(virtual,{x=0,y=0,z=0,forwardDirection=vec(),animals=ArrayList.new(),id=100000+ZombRand(9999999),
        moveForwardOnZone=ZombRand(2)==0,currentZoneAction='Follow',nextRestTime=-1,nextEatTime=-1,
        speed=1,timeToEat=0,timeToSleep=0,trackChance=200,poopChance=200,brokenTwigsChance=200,
        herbGrazeChance=200,furChance=200,flatHerbChance=200,wakeTime=0,eatStartTime=0,
        debugForceSleep=false,debugForceEat=false,removed=false})
    for _,key in ipairs(periods) do a[key]=ArrayList.new() end
    owners[a]=true
    return a
end
function virtual:getX() return self.x end
function virtual:getY() return self.y end
function virtual:getZ() return self.z end
function virtual:setX(n) self.x=float(n) end
function virtual:setY(n) self.y=float(n) end
function virtual:setZ(n) self.z=math.min(31,math.max(-32,float(n))) end
function virtual:getState() return self.state end
function virtual:setState(v) self.state=v end
function virtual:forceRest() self.debugForceSleep=true end
function virtual:forceEat() self.debugForceEat=true end
function virtual:forceWakeUp() self.wakeTime=0 end
function virtual:forceStopEat() self.eatStartTime=-100000 end
function virtual:isEating() return self.state~=nil and self.state.kind=='Eat' end
function virtual:isSleeping() return self.state~=nil and self.state.kind=='Sleep' end
function virtual:isRemoved() return self.removed end
function virtual:setRemoved(flag) assert(type(flag)=='boolean') self.removed=flag end
function virtual:findAnimalById(id)
    for i=0,self.animals:size()-1 do
        local a=self.animals:get(i)
        if a:getAnimalID()==id then return a end
    end
end
local function scheduled(start,finish)
    return not start:isEmpty() and start:size()==finish:size()
end
local function active(start,finish,force,deadline)
    if force then return true end
    if not scheduled(start,finish) then return now()>deadline end
    local hour=getGameTime():getHour()
    for i=0,start:size()-1 do if hour>=start:get(i) and hour<finish:get(i) then return true end end
    return false
end
function virtual:isTimeToEat() return active(self.eatPeriodStart,self.eatPeriodEnd,self.debugForceEat,self.nextEatTime) end
function virtual:isTimeToSleep() return active(self.sleepPeriodStart,self.sleepPeriodEnd,self.debugForceSleep,self.nextRestTime) end
local function timing(start,finish,force,deadline,ending)
    if ending and force then return 'now' end
    if not scheduled(start,finish) then
        if ending then return 'now' end
        return 'in '..math.max(0,math.floor((deadline-now())*60)+1)..' mins'
    end
    local hour=getGameTime():getHour()
    local nearest=100000
    for i=0,start:size()-1 do
        local h=ending and finish:get(i) or start:get(i)
        if not ending and h<hour then h=h+24 end
        if not ending or h>hour then nearest=math.min(nearest,h-hour) end
    end
    return (ending and 'now, ends in ' or 'in ')..math.floor(nearest*60-hour-getGameTime():getMinutes())..' mins'
end
function virtual:getNextSleepPeriod()
    return timing(self.sleepPeriodStart,self.sleepPeriodEnd,self.debugForceSleep,self.nextRestTime,self:isTimeToSleep())
end
function virtual:getNextEatPeriod()
    return timing(self.eatPeriodStart,self.eatPeriodEnd,self.debugForceEat,self.nextEatTime,self:isTimeToEat())
end
function virtual:getEndSleepPeriod()
    return timing(self.sleepPeriodStart,self.sleepPeriodEnd,self.debugForceSleep,self.nextRestTime,true)
end
function virtual:getEndEatPeriod()
    return timing(self.eatPeriodStart,self.eatPeriodEnd,self.debugForceEat,self.nextEatTime,true)
end
local emptyId='00000000-0000-0000-0000-000000000000'
function virtual:save(b)
    b:putDouble(finite(self.id))
    GameWindow.WriteUUID(b,self.zone and self.zone.id or self.zoneId or emptyId)
    b:putFloat(float(self.x)) b:putFloat(float(self.y)) b:putFloat(float(self.z))
    b:putFloat(float(self.forwardDirection.x)) b:putFloat(float(self.forwardDirection.y))
    GameWindow.WriteString(b,self.migrationGroup)
    b:putDouble(finite(self.nextEatTime)) b:putDouble(finite(self.nextRestTime))
    b:putShort(count(self.animals:size()))
    for i=0,self.animals:size()-1 do self.animals:get(i):save(b,false) end
end
function virtual:load(input,version)
    assert(version==251 and self.animals:isEmpty(),'fresh virtual group required')
    local b=api.bufferCursor(input)
    local id=finite(b:getDouble())
    local uuid=GameWindow.ReadUUID(b)
    local x,y,z=float(b:getFloat()),float(b:getFloat()),float(b:getFloat())
    local dx,dy=float(b:getFloat()),float(b:getFloat())
    local kind=GameWindow.ReadString(b)
    local eat,sleep=finite(b:getDouble()),finite(b:getDouble())
    local list=ArrayList.new()
    for i=1,count(b:getShort()) do list:add(api.readHutchAnimal(b,version,true)) end
    self.zone=uuid~=emptyId and grid().animalZoneHandler:getZone(uuid) or nil
    self.zoneId,self.id,self.x,self.y,self.z=uuid,id,x,y,z
    self.forwardDirection:set(dx,dy)
    self.migrationGroup,self.nextEatTime,self.nextRestTime,self.animals=kind,eat,sleep,list
    input:position(b:position())
end
local manager={}
local registered,locations=setmetatable({},{__mode='k'}),{}
local function key(x,y) return string.format('%d,%d',x,y) end
local function owner(x,y) return locations[key(math.floor(x/8),math.floor(y/8))] end
function zones.getInstance() return manager end
function zones.addAnimalChunk(c)
    assert(c.live,'released animal chunk')
    local id=key(c.x,c.y)
    assert(not locations[id] or locations[id]==c,'occupied animal chunk')
    registered[c],locations[id]=true,c
    for i=0,c.animals:size()-1 do bind(c.animals:get(i)) end
end
function zones.removeAnimalChunk(c)
    registered[c]=nil
    for i=0,c.animals:size()-1 do unbind(c.animals:get(i)) end
    local id=key(c.x,c.y)
    if locations[id]==c then locations[id]=nil end
end
local function nearest(x,y,action)
    local cell=grid():getMetaGridFromTile(x,y)
    if not cell then return nil,-1 end
    local result,dist,p=nil,float(3.4028234663852886e38),vec()
    for i=0,cell:getAnimalZonesSize()-1 do
        local z=cell:getAnimalZone(i)
        if not action or z:getAction()==action then
local t=z:getClosestPointOnPolyline(x,y,p)
if t>=0 then
    local d=float(math.sqrt(float((p.x-x)^2+(p.y-y)^2)))
    if d<dist then result,dist=z,d end
end
        end
    end
    return result,dist
end
function manager:getClosestZone(x,y,action) return (nearest(float(x),float(y),action)) end
function zones.getClosestZoneDist(x,y) local _,d=nearest(float(x),float(y)); return d end
function zones.createJunctions(cell)
    if cell.addedJunctions then return end
    cell.addedJunctions=true
    local center=grid():getCellData(cell.x,cell.y)
    if not center then return end
    for dy=-1,1 do for dx=-1,1 do
        local other=grid():getCellData(cell.x+dx,cell.y+dy)
        if other then
for i=0,center:getAnimalZonesSize()-1 do
    local row=center:getAnimalZone(i)
    for j=other==center and i+1 or 0,other:getAnimalZonesSize()-1 do
        local target=other:getAnimalZone(j)
        if row~=target and target:isPolyline() then row:addJunctionsWithOtherZone(target) end
    end
end
        end
    end end
end
function chunk.alloc()
    return attach(chunk,{x=0,y=0,live=true,animals=ArrayList.new(),animalTracks=ArrayList.new(),tracksUpdateTimer=0})
end
function chunk:init(x,y)
    assert(self.live and not registered[self],'registered animal chunk')
    self.x,self.y=integer(x),integer(y)
    return self
end
function chunk:getVirtualAnimals() return self.animals end
function chunk:getAnimalsTracks() return self.animalTracks end
function chunk:isEmpty() return self.animals:isEmpty() and self.animalTracks:isEmpty() end
function chunk:findAnimalByID(id)
    if id==0 then return nil end
    for i=0,self.animals:size()-1 do
        local a=self.animals:get(i)
        if a.id==id then return a end
    end
end
function chunk:deleteTracks()
    if self.animals:isEmpty() and not self.animalTracks:isEmpty() then zones.removeAnimalChunk(self) end
    for i=0,self.animalTracks:size()-1 do api.forgetAnimalTrack(self.animalTracks:get(i)) end
    self.animalTracks:clear()
end
function chunk:release()
    zones.removeAnimalChunk(self)
    self:deleteTracks()
    self.animals:clear()
    self.live,self.cell=false,nil
end
function chunk:addTracks(a,t)
    local d=zones.getClosestZoneDist(a.x,a.y)
    if t and d>=0 and d<=20 then
        zones.addAnimalChunk(self)
        self.animalTracks:add(AnimalTracks.addAnimalTrack(a,t))
        if self.cell then self.cell.dataChanged=true end
    end
end
function chunk:addTracksStr(a,name)
    local def=AnimalTracksDefinitions.getTracksDefinition():get(a.migrationGroup)
    if def then self:addTracks(a,def.tracks:get(name)) end
end
function chunk:updateTracks()
    if self.animalTracks:isEmpty() then return end
    if self.tracksUpdateTimer<=0 then
        self.tracksUpdateTimer=5000
        for i=self.animalTracks:size()-1,0,-1 do
local v=self.animalTracks:get(i)
if v:getTrackAgeDays()>=4 then api.forgetAnimalTrack(v) self.animalTracks:remove(i) end
        end
    end
    self.tracksUpdateTimer=float(self.tracksUpdateTimer-getGameTime():getMultiplier())
end
function chunk.saveEmpty(b) b:putShort(0) b:putShort(0) end
function chunk:save(b,real)
    b:putShort(count(self.animals:size()+(real and real:size() or 0)))
    for i=0,self.animals:size()-1 do self.animals:get(i):save(b) end
    if real then for i=0,real:size()-1 do real:get(i):save(b) end end
    b:putShort(count(self.animalTracks:size()))
    for i=0,self.animalTracks:size()-1 do api.writeAnimalTracks(self.animalTracks:get(i),b) end
end
local function decodeChunk(b,version)
    local groups,tracks,children=ArrayList.new(),ArrayList.new(),ArrayList.new()
    for i=1,count(b:getShort()) do
        local row=virtual.new()
        row:load(b,version)
        definitions.initValueFromDef(row)
        groups:add(row)
        for j=0,row.animals:size()-1 do
local a=row.animals:get(j)
if a.attachMother>0 then children:add(a) end
        end
    end
    for i=1,count(b:getShort()) do tracks:add(api.readAnimalTracks(b)) end
    return groups,tracks,children
end
function chunk:load(input,version)
    assert(self.live and self:isEmpty() and version==251,'invalid animal chunk load')
    local previous=locations[key(self.x,self.y)]
    assert(not previous or previous==self,'duplicate animal chunk')
    local b=api.bufferCursor(input)
    local groups,tracks,children=decodeChunk(b,version)
    api.keepAnimalTracks(tracks)
    self.animals,self.animalTracks=groups,tracks
    if self.cell and not children:isEmpty() then
        local list=self.cell.animalListToReattach or ArrayList.new()
        list:addAll(children)
        self.cell.animalListToReattach=list
    end
    if not self:isEmpty() then zones.addAnimalChunk(self) end
    input:position(b:position())
end
-- Detached population images are addressable only inside this VM. Stage
-- all 1024 slots before publishing any group, track or mother association.
local cell,worker,main={},{},{}
AnimalCell,AnimalManagerWorker,AnimalManagerMain=cell,worker,main
local cells,saved={},{}
local population,actors=attach(worker,{}),attach(main,{})
local function cellId(c) return key(c.x,c.y) end
local function imageKey(c) return 'apop/apop_'..c.x..'_'..c.y..'.bin' end
local function index(x,y)
    if x>=0 and y>=0 and x<32 and y<32 then return x+32*y end
end
local function offset(c,x,y) return index(x-c.x*32,y-c.y*32) end
local function locate(c,x,y)
    return offset(c,math.floor(x/8),math.floor(y/8))
end
function cell.alloc()
    return attach(cell,{x=0,y=0,loaded=false,fileLoaded=false,dataChanged=false,loadedTime=0,addedJunctions=false})
end
function cell:init(x,y)
    assert(not self.loaded,'animal cell already loaded')
    self.x,self.y=integer(x),integer(y)
    return self
end
function cell:isLoaded() return self.loaded end
function cell:getOrCreateChunk(i)
    assert(self.loaded and i>=0 and i<1024 and i%1==0,'invalid animal chunk slot')
    local c=self.chunks[i]
    if not c then
        local x,y=self.x*32+i%32,self.y*32+math.floor(i/32)
        c=locations[key(x,y)] or chunk.alloc():init(x,y)
        assert(not c.cell or c.cell==self,'chunk belongs to another cell')
        self.chunks[i]=c
    end
    c.cell=self
    return c
end
function cell:releaseChunkIfEmpty(slot)
    if not self.chunks or not slot:isEmpty() then return end
    local i=offset(self,slot.x,slot.y)
    if i and self.chunks[i]==slot then
        self.chunks[i]=nil
        slot:release()
    end
end
function cell:getOrCreateChunkFromSquarePos(x,y)
    local i=locate(self,x,y)
    if i and self.loaded then return self:getOrCreateChunk(i) end
end
function cell:getChunkFromCellPos(x,y)
    if self.loaded then return self.chunks[index(math.floor(x/8),math.floor(y/8))] end
end
function cell:getChunkFromChunkPos(x,y)
    if self.loaded then return self.chunks[offset(self,x,y)] end
end
function cell:getChunkFromSquarePos(x,y)
    return self:getChunkFromCellPos(x-self.x*256,y-self.y*256)
end
function cell:setChunkLoaded(x,y,flag)
    local i=offset(self,x,y)
    if i and (flag or self.loadedChunks) then
        self.loadedChunks=self.loadedChunks or {}
        self.loadedChunks[i]=flag==true
    end
end
function cell:isChunkLoadedChunkPos(x,y)
    return self.loadedChunks~=nil and self.loadedChunks[offset(self,x,y)]==true
end
function cell:isChunkLoadedWorldPos(x,y)
    return self:isChunkLoadedChunkPos(math.floor(x/8),math.floor(y/8))
end
function cell:checkAnimalZonesGenerated()
    local meta=grid():getCellData(self.x,self.y)
    if not meta and grid()~=api.metaGrid then
        meta=IsoMetaCell.new(self.x,self.y)
        grid():setCellData(self.x,self.y,meta)
    end
    if meta then meta:checkAnimalZonesGenerated(self.x*32,self.y*32) end
end
local function encodeCell(c,out)
    local pending=c.saveRealAnimalHack
    local buckets={}
    if pending then
        for i=0,count(pending:size())-1 do
local a=pending:get(i)
local slot=c:getOrCreateChunkFromSquarePos(a.x,a.y)
if slot then
    buckets[slot]=buckets[slot] or ArrayList.new()
    buckets[slot]:add(a)
end
        end
    end
    out:putInt(251)
    for i=0,1023 do
        local slot=c.chunks[i]
        if slot then slot:save(out,buckets[slot]) else chunk.saveEmpty(out) end
    end
end
function cell:save(out)
    if not self.loaded then return end
    local b=api.itemBuffer()
    encodeCell(self,b)
    if out then b:flip() out:put(b)
    else saved[cellId(self)]=b:array() end
    self.saveRealAnimalHack=nil
end
function cell:saveToBufferMap(map)
    if not self.loaded then return end
    local b=api.itemBuffer()
    encodeCell(self,b)
    local data=map:allocate(b:position())
    data:put(b:array(),0,b:position())
    map:put(imageKey(self),data)
    self.saveRealAnimalHack=nil
end
local function decodeCell(c,input)
    local b=api.bufferCursor(input)
    local version=b:getInt()
    assert(version==251,'unsupported animal cell version')
    local slots,children,tracks,parents={},ArrayList.new(),ArrayList.new(),{}
    local total=0
    for i=0,1023 do
        local x,y=c.x*32+i%32,c.y*32+math.floor(i/32)
        assert(not locations[key(x,y)],'occupied animal chunk')
        local groups,marks,babies=decodeChunk(b,version)
        total=count(total+groups:size()+marks:size())
        if not groups:isEmpty() or not marks:isEmpty() then
local slot=chunk.alloc():init(x,y)
slots[i]=slot
slot.cell,slot.animals,slot.animalTracks=c,groups,marks
tracks:addAll(marks)
children:addAll(babies)
for j=0,groups:size()-1 do
    local list=groups:get(j).animals
    total=count(total+list:size())
    for k=0,list:size()-1 do
        local a=list:get(k)
        parents[a:getAnimalID()]=a
    end
end
        end
    end
    for i=0,children:size()-1 do
        local baby=children:get(i)
        local mother=parents[baby.attachMother]
        if mother then baby:setMother(mother) end
    end
    api.keepAnimalTracks(tracks)
    for _,slot in pairs(slots) do zones.addAnimalChunk(slot) end
    input:position(b:position())
    return slots
end
function cell:load(input)
    assert(not self.loaded and not cells[cellId(self)],'occupied animal cell')
    local read=input
    if not read and saved[cellId(self)] then read=ByteBuffer.wrap(saved[cellId(self)]) end
    self.chunks=read and decodeCell(self,read) or {}
    self.loaded,self.fileLoaded=true,read~=nil
    cells[cellId(self)]=self
    if not input then
        self:checkAnimalZonesGenerated()
        if not read then manager:spawnAnimalsInCell(self) end
    end
end
function cell:unload()
    if not self.loaded then return end
    if self.dataChanged then self:save() self.dataChanged=false end
    for i=0,1023 do
        local slot=self.chunks[i]
        if slot then slot:release() self.chunks[i]=nil end
    end
    self.loaded=false
    if cells[cellId(self)]==self then cells[cellId(self)]=nil end
end
function cell:release()
    self:unload()
    self.chunks,self.loadedChunks,self.saveRealAnimalHack,self.animalListToReattach=nil,nil,nil,nil
    self.fileLoaded,self.dataChanged,self.loadedTime,self.addedJunctions=false,false,0,false
end
local function forPos(x,y)
    local slot=owner(x,y)
    if slot then return slot end
    local current=cells[key(math.floor(x/256),math.floor(y/256))]
    if current then
        slot=current:getOrCreateChunkFromSquarePos(x,y)
        current.dataChanged=true
    else slot=chunk.alloc():init(math.floor(x/8),math.floor(y/8)) end
    zones.addAnimalChunk(slot)
    return slot
end
function manager:getClosestJunction(x,y)
    local zone=self:getClosestZone(x,y,nil)
    local list=zone and zone.junctions
    if not list or list:isEmpty() then return nil end
    local nearest,dist=list:get(0),100
    for i=0,list:size()-1 do
        local node=list:get(i)
        local d=math.sqrt((node:getX()-x)^2+(node:getY()-y)^2)
        if d<dist and d<30 then nearest,dist=node,d end
    end
    return nearest
end
local function addTrack(zone,t,a,p,name,age)
    local v=a.forwardDirection
    if not zone:getDirectionOnPolyline(t,v) then return end
    if not a.moveForwardOnZone then v:set(-v.x,-v.y) end
    local def=AnimalTracksDefinitions.getTracksDefinition():get(a.migrationGroup)
    local kind=def and def.tracks:get(name)
    if not kind then return end
    local mark
    if p then mark=AnimalTracks.addAnimalTrackAtPos(a,math.floor(p.x),math.floor(p.y),kind,age)
    else mark=AnimalTracks.addAnimalTrack(a,kind) end
    local slot=forPos(mark.x,mark.y)
    slot.animalTracks:add(mark)
    if slot.cell then slot.cell.dataChanged=true end
end
function manager:spawnAnimalsOnZone(zone)
    if zone.spawnedAnimals or not zone.spawnAnimal or zone.action~='Follow' then return end
    local pos,t=vec(),ZombRandFloat(0,1)
    if not zone:getPointOnPolyline(t,pos) then return end
    local a=virtual.new()
    a.x,a.y,a.zone=pos.x,pos.y,zone
    local made=definitions.generatePossibleAnimals(a,zone.animalType)
    if not made or made:isEmpty() then return end
    definitions.initValueFromDef(a)
    zone.spawnedAnimals=true
    local option=getSandboxOptions():getOptionByName('AnimalTrackChance')
    local setting=option and option:getValue()
    if setting and setting>1 then
        local amount=ZombRand(6,12)
        if setting==2 then amount=ZombRand(0,2)
        elseif setting==3 then amount=ZombRand(2,4)
        elseif setting==4 then amount=ZombRand(2,7)
        elseif setting==5 then amount=ZombRand(4,10) end
        local choices={'poop','brokentwigs','footstep'}
        for i=1,amount do
local name=choices[ZombRand(3)+1]
local age=3600000*ZombRand(1,5)
local u=ZombRandFloat(0,1)
if zone:getPointOnPolyline(u,pos) then addTrack(zone,u,a,pos,name,age) end
        end
        addTrack(zone,t,a,nil,'footstep')
    end
    local slot=forPos(a.x,a.y)
    slot.animals:add(a)
    bind(a)
    if slot.cell then slot.cell.dataChanged=true end
end
function manager:spawnAnimalsInCell(c)
    local meta=grid():getCellData(c.x,c.y)
    if not meta then return end
    for i=0,meta:getAnimalZonesSize()-1 do self:spawnAnimalsOnZone(meta:getAnimalZone(i)) end
end
function zones.Reset()
    local slots={}
    for c in pairs(registered) do slots[#slots+1]=c end
    for _,c in ipairs(slots) do
        c:deleteTracks()
        zones.removeAnimalChunk(c)
    end
end
local state={distanceBoost=1}
VirtualAnimalState=state
local function newState(a,kind)
    assert(owners[a],'expected virtual group')
    if kind=='Eat' then a.eatStartTime=now()
    elseif kind=='Sleep' then a.wakeTime=now()+float(a.timeToSleep/60) end
    return attach(state,{animal=a,kind=kind})
end
local function register(kind)
    state['State'..kind]={new=function(a) return newState(a,kind) end}
end
for _,kind in ipairs({'Follow','Eat','Sleep','MoveToSleep','MoveToEat','MoveFromSleep','MoveFromEat'}) do register(kind) end
function state:addAnimalTracks(track)
    if not track then return end
    local a=self.animal
    local slot=forPos(a.x,a.y)
    local tracks=slot:getAnimalsTracks()
    for i=0,tracks:size()-1 do
        local old=tracks:get(i)
        if old.animalType:lower()==a.migrationGroup:lower() and old.trackType:lower()==track.type:lower() then return end
    end
    slot:addTracks(a,track)
end
function state:visitJunction(zone,endpoint,options)
    local follow=self.kind=='Follow'
    if not follow and self.kind~='MoveFromEat' and self.kind~='MoveFromSleep' then return api.virtual_junction(self) end
    local choices={}
    for i=0,options:size()-1 do
        local item=options:get(i)
        local action=item.zoneOther:getAction()
        if follow and (action=='Eat' and self.animal:isTimeToEat() or action=='Sleep' and self.animal:isTimeToSleep()) then
return item
        end
        if action=='Follow' then choices[#choices+1]=item end
    end
    if follow and zone:getAction()=='Follow' and not endpoint and ZombRand(#choices+1)==0 then return nil end
    if #choices==0 then return nil end
    if not follow then self.animal.state=newState(self.animal,'Follow') end
    return choices[ZombRand(#choices)+1]
end
function state:reachedEnd()
    if self.kind=='MoveToEat' then self.animal.state=newState(self.animal,'Eat')
    elseif self.kind=='MoveToSleep' then self.animal.state=newState(self.animal,'Sleep') end
end
local function move(a,x,y)
    local before=owner(a.x,a.y)
    if before and before.animals:contains(a) then
        if before.cell and population:getCellFromSquarePos(a.x,a.y)==before.cell then
population:moveAnimal(a,x,y)
return
        end
        local after=forPos(x,y)
        if before.cell then before.cell.dataChanged=true end
        if after.cell then after.cell.dataChanged=true end
        if before~=after then
before.animals:remove(a)
if not after.animals:contains(a) then after.animals:add(a) end
        end
    end
    a.x,a.y=float(x),float(y)
end
function state:moveAlongPath(action,distance)
    local a=self.animal
    local zone
    if type(action)=='number' then zone,distance=distance,action
    else
        zone=manager:getClosestZone(a.x,a.y,action)
        distance=float(float(distance*state.distanceBoost)*a.speed)
    end
    if not zone then
        for i=0,a.animals:size()-1 do a.animals:get(i):setAnimalZone(nil) end
        return
    end
    local pos=vec()
    local t=zone:getClosestPointOnPolyline(a.x,a.y,pos)
    local length=zone:getPolylineLength()
    if t<0 or length<=0 then return end
    local forward=a.moveForwardOnZone
    local dest=float(t+float((forward and distance or -distance)/length))
    local options=ArrayList.new()
    zone:getJunctionsBetween(t,dest,options)
    if not options:isEmpty() then
        local first=options:get(0)
        local branch=self:visitJunction(zone,first:isFirstPointOnZone1() or first:isLastPointOnZone1(),options)
        if branch then
zone=branch.zoneOther
local n=zone:getPolylineLength()
if n<=0 then return end
local offset=float(zone:getDistanceOfPointFromStart(branch.pointIndexOther)/n)
a.moveForwardOnZone=branch:isFirstPointOnZone2() or not branch:isLastPointOnZone2() and ZombRand(2)==0
dest=float(offset+float((a.moveForwardOnZone and 1 or -1)/n))
a.currentZoneAction=zone:getAction()
        end
    end
    if dest>=1 and forward then dest,a.moveForwardOnZone=1,false self:reachedEnd() end
    if dest<=0 and not forward then dest,a.moveForwardOnZone=0,true self:reachedEnd() end
    if not zone:getPointOnPolyline(dest,pos) then return end
    local v=a.forwardDirection
    zone:getDirectionOnPolyline(dest,v)
    if not a.moveForwardOnZone then v:set(-v.x,-v.y) end
    for i=0,a.animals:size()-1 do
        local entry=a.animals:get(i)
        entry:setAnimalZone(zone)
        entry:setMoveForwardOnZone(a.moveForwardOnZone)
    end
    move(a,pos.x,pos.y)
end
local function mark(current,key)
    current:addAnimalTracks(AnimalTracksDefinitions.getRandomTrack(current.animal.migrationGroup,key))
end
function state:update()
    local a=self.animal
    if self.kind=='Follow' then
        self:moveAlongPath(a.currentZoneAction,float(float(getGameTime():getMultiplier()/2)*float(0.2)))
        if a:isRemoved() then return end
        if a.nextEatTime<0 then a.nextEatTime=definitions.getNextEatTime(a.migrationGroup) end
        if a.currentZoneAction=='Eat' and a:isTimeToEat() then a.state=newState(a,'MoveToEat')
        else
if a.nextRestTime<0 then a.nextRestTime=definitions.getNextSleepTime(a.migrationGroup) end
if a.currentZoneAction=='Sleep' and a:isTimeToSleep() then a.state=newState(a,'MoveToSleep')
else mark(self,'walk') end
        end
    elseif self.kind=='Eat' then
        mark(self,'eat')
        if now()-a.eatStartTime>float(a.timeToEat/60) then
a.state,a.nextEatTime,a.debugForceEat=newState(a,'MoveFromEat'),-1,false
        end
    elseif self.kind=='Sleep' then
        mark(self,'sleep')
        if now()>a.wakeTime then
a.state,a.nextRestTime,a.debugForceSleep=newState(a,'MoveFromSleep'),-1,false
        end
    else self:moveAlongPath(a.currentZoneAction,float(getGameTime():getThirtyFPSMultiplier()*float(0.2))) end
end
function virtual:update()
    if not definitions.getMigrationDefs():get(self.migrationGroup) then return end
    if not self.state then
        self.state=newState(self,'Follow')
        local zone=manager:getClosestZone(self.x,self.y,nil)
        if zone then self.currentZoneAction=zone:getAction() end
    end
    self.state:update()
end
function zones.updateVirtualAnimals()
    local todo,done={},{}
    for slot in pairs(registered) do todo[#todo+1]=slot end
    for _,slot in ipairs(todo) do
        local copy=ArrayList.new()
        copy:addAll(slot.animals)
        slot:updateTracks()
        for i=0,copy:size()-1 do
local a=copy:get(i)
if a:isRemoved() then slot.animals:remove(a) unbind(a)
elseif not done[a] then done[a]=true; a:update() end
        end
        if slot:isEmpty() then zones.removeAnimalChunk(slot) end
    end
end
api.migrations={worker=worker,main=main,population=population,actors=actors,key=key,
    owners=owners,held=held,unbind=unbind,getGrid=grid,setGrid=function(value)
        if grid()~=value then
assert(not next(cells),'cannot switch an active animal grid')
zones.Reset()
saved={}
        end
        currentGrid=value
    end}
local refresh,last=api.replaceTime,nil
function api.replaceTime(values)
    refresh(values)
    if api.migrations.tick then api.migrations.tick() end
    if not next(registered) or GameTime.isGamePaused() then return end
    local stamp=now()
    if last~=stamp then last=stamp zones.updateVirtualAnimals() end
end
"#;

pub(super) fn install(lua: &Lua, api: &Table, world: &WorldHost<'_>) -> mlua::Result<()> {
    refresh_picker(api, world)?;
    let scalar = lua.create_function(|_, value: f32| {
        value.is_finite().then_some(value).ok_or_else(bad)
    })?;
    lua.load(ANIMAL_TRACKS)
        .set_mode(ChunkMode::Text)
        .call::<()>((api.clone(), scalar.clone()))?;
    lua.load(ANIMAL_FIELDS)
        .set_mode(ChunkMode::Text)
        .call::<()>((
            api.clone(), scalar.clone(), world.pack.items.script_animals(lua)?,
            world.pack.items.script_breeds(lua)?,
        ))?;
    for source in [ENCLOSURES, HUTCHES, OBJECT_IDS, MIGRATIONS, POPULATION] {
        lua.load(source).set_mode(ChunkMode::Text)
            .call::<()>((api.clone(), scalar.clone()))?;
    }
    let picker = world.pack.picker.as_ref().map(|p| p.script_settings(lua)).transpose()?;
    let adjusted = lua.create_function(|_, (capacity, organizing): (u16, i8)| {
        if capacity > 1000 || !(-1..=1).contains(&organizing) {
            return Err(bad());
        }
        Ok(inventory::adjusted_capacity(capacity, organizing) / 1000)
    })?;
    lua.load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<()>((
            api.clone(),
            adjusted,
            lua.create_function(item_name)?,
            picker.clone(),
            scalar.clone(),
        ))?;
    if let Some(settings) = picker {
        lua.load(DISTRIBUTIONS)
            .set_mode(ChunkMode::Text)
            .call::<()>(settings.clone())?;
        lua.load(OVERLAYS)
            .set_mode(ChunkMode::Text)
            .call::<()>((api.clone(), settings))?;
    }
    Ok(())
}

fn item_name(_: &Lua, value: String) -> mlua::Result<String> {
    // Java String.substring uses UTF-16 code units. Preserve a
    // valid Lua UTF-8 string when the boundary cuts a pair.
    let units: Vec<_> = value.encode_utf16().take(256).collect();
    Ok(String::from_utf16_lossy(&units))
}

pub(super) fn bind_owner(e: &Engine, id: i16, organizing: i8) -> mlua::Result<()> {
    e.api
        .raw_get::<Function>("bagOwner")?
        .call::<()>((e.player(id)?, organizing))
}

struct NormalDetails<'a> {
    index: usize,
    id: i32,
    rgb: Option<[u8; 3]>,
    mechanics: Option<inventory::Mechanics>,
    equipment: Option<&'a inventory::Equipment>,
    bandage_power: f32,
    full_weight: u32,
    custom_weight: bool,
    capacity: f32,
}

fn normal_details<'a>(view: &inventory::InventoryView<'a>) -> Vec<NormalDetails<'a>> {
    view.items.iter().enumerate().filter_map(|(i, item)| {
        let state = item.state.as_ref()?;
        let mechanics = state.mechanics;
        (state.normal_rgb.is_some() || mechanics.is_some()).then_some(NormalDetails {
            index: i + 1,
            id: item.id,
            rgb: state.normal_rgb,
            mechanics,
            equipment: state.definition.equipment.as_deref(),
            bandage_power: state.definition.bandage_power(),
            full_weight: state.definition.weight,
            custom_weight: state.is_custom_weight(),
            capacity: state.item_capacity,
        })
    }).collect()
}

impl Projection<'_> {
    fn attach_normal_details(&self, rows: &Table, items: Vec<NormalDetails<'_>>) -> mlua::Result<()> {
        let attach = self.api.raw_get::<Function>("normalDetails")?;
        let defaults = inventory::Equipment::default();
        for entry in items {
            let row = rows.raw_get::<Table>(entry.index)?;
            if row.raw_get::<i32>(1)? != entry.id {
                return Err(bad());
            }
            let data = self.lua.create_table()?;
            let equipment = entry.equipment.unwrap_or(&defaults);
            data.raw_set("MetalValue", equipment.metal)?;
            data.raw_set("Alcoholic", equipment.alcoholic)?;
            data.raw_set("CanBandage", equipment.can_bandage)?;
            data.raw_set("BandagePower", entry.bandage_power)?;
            data.raw_set("Weight", entry.full_weight as f32 / 1000.)?;
            data.raw_set("CustomWeight", entry.custom_weight)?;
            data.raw_set("RequiresEquippedBothHands", equipment.both_hands)?;
            data.raw_set("AttachmentType", equipment.attachment.as_deref())?;
            data.raw_set("WorldStaticModel", equipment.world_model.as_deref())?;
            data.raw_set("Trap", equipment.trap)?;
            data.raw_set("FishingLure", equipment.lure)?;
            data.raw_set("ProtectFromRainWhileEquipped", equipment.rain_cover)?;
            data.raw_set("EquippedNoSprint", equipment.no_sprint)?;
            data.raw_set("WorldObjectSprite", equipment.sprite.as_deref())?;
            data.raw_set("StaticModel", equipment.model.as_deref())?;
            data.raw_set("ShoutType", equipment.call.as_deref())?;
            data.raw_set("ShoutMultiplier", equipment.call_multiplier.unwrap_or(1.))?;
            if let Some(rgb) = entry.rgb {
                for (key, channel) in ["ColorRed", "ColorGreen", "ColorBlue"].into_iter().zip(rgb) {
                    data.raw_set(key, f32::from(channel) / 255.)?;
                }
            }
            if let Some(spec) = entry.mechanics {
                if !entry.capacity.is_finite() {
                    return Err(bad());
                }
                data.raw_set("MechanicType", spec.vehicle_type)?;
                data.raw_set("ItemCapacity", entry.capacity)?;
                data.raw_set("MaxCapacity", spec.max_capacity.unwrap_or(-1))?;
                data.raw_set("ConditionAffectsCapacity", spec.affects_capacity)?;
                data.raw_set("BrakeForce", spec.brake_force)?;
                data.raw_set("Durability", spec.durability)?;
                data.raw_set("ChanceToSpawnDamaged", spec.damage_chance)?;
                data.raw_set("ConditionLowerNormal", spec.condition_normal)?;
                data.raw_set("ConditionLowerOffroad", spec.condition_offroad)?;
                data.raw_set("WheelFriction", spec.wheel_friction)?;
                data.raw_set("SuspensionCompression", spec.compression)?;
                data.raw_set("SuspensionDamping", spec.damping)?;
                data.raw_set("EngineLoudness", spec.engine_loudness)?;
            }
            attach.call::<()>((row, data))?;
        }
        Ok(())
    }

    pub(super) fn preview_row(&self, view: inventory::InventoryView<'_>) -> mlua::Result<Table> {
        let normal = normal_details(&view);
        let charges = super::drainables::snapshots(self.lua, &view)?;
        let item = view.items.first().ok_or_else(bad)?;
        let def = item.state.as_ref().ok_or_else(bad)?.definition;
        let bag = item.bag.as_ref().map(|_| (def.bag_submenu.as_deref(), def.bag_covers_back));
        let glasses = def.eyewear_fall().map(|chance| (1, item.id, chance));
        let devices = super::devices::radio_details(None, &view);
        let fluids = super::fluids::collect_metadata(&view);
        let media = super::media::indexes(&view);
        let rows = self.inventory_rows(None, view, None)?;
        self.attach_normal_details(&rows, normal)?;
        super::drainables::attach(self.api, &rows, charges)?;
        super::fluids::attach(self.lua, self.api, &rows, fluids)?;
        super::media::attach(self.lua, self.api, &rows, media)?;
        super::devices::attach(self.api, &rows, devices)?;
        self.api.raw_get::<Function>("paperRows")?.call::<()>(rows.clone())?;
        self.api.raw_get::<Function>("mapRows")?.call::<()>(rows.clone())?;
        keys::attach(self.lua, self.api, &rows)?;
        eyewear::attach(self.lua, self.api, &rows, glasses.into_iter().collect())?;
        let row = rows.raw_get::<Table>(1)?;
        if let Some((submenu, back)) = bag {
            self.api.raw_get::<Function>("bagDetails")?
                .call::<()>((row.clone(), submenu, back, 0u8, 0u8))?;
        }
        Ok(row)
    }
}

impl Engine {
    pub(super) fn bag_rows(
        &self,
        world: &WorldHost<'_>,
        view: inventory::InventoryView<'_>,
        site: Option<u16>,
    ) -> mlua::Result<Table> {
        let mut bags = Vec::new();
        let mut glasses = Vec::new();
        for (i, item) in view.items.iter().enumerate() {
            if let Some(chance) = item.state.as_ref().and_then(|s| s.definition.eyewear_fall()) {
                glasses.push((i + 1, item.id, chance));
            }
            if item.bag.is_none() {
                continue;
            }
            let d = item.state.as_ref().ok_or_else(bad)?.definition;
            let back = item
                .visual
                .as_ref()
                .filter(|v| {
                    d.bag_covers_back && v.full.strip_prefix("Base.") == Some(d.name.as_str())
                })
                .map_or([0; 2], |v| v.back);
            bags.push((
                i + 1,
                item.id,
                d.bag_submenu.as_deref(),
                d.bag_covers_back,
                back,
            ));
        }
        let recorded = super::media::indexes(&view);
        let devices = super::devices::radios(world, &view);
        let fluids = super::fluids::collect_metadata(&view);
        let normal = normal_details(&view);
        let drainables = super::drainables::snapshots(&self.lua, &view)?;
        let projection = Projection { lua: &self.lua, api: &self.api };
        let rows = projection.inventory_rows(Some(world), view, site)?;
        projection.attach_normal_details(&rows, normal)?;
        super::fluids::attach(&self.lua, &self.api, &rows, fluids)?;
        super::media::attach(&self.lua, &self.api, &rows, recorded)?;
        super::devices::attach(&self.api, &rows, devices)?;
        self.api
            .raw_get::<Function>("paperRows")?
            .call::<()>(rows.clone())?;
        self.api
            .raw_get::<Function>("mapRows")?
            .call::<()>(rows.clone())?;
        super::drainables::attach(&self.api, &rows, drainables)?;
        keys::attach(&self.lua, &self.api, &rows)?;
        eyewear::attach(&self.lua, &self.api, &rows, glasses)?;
        let apply = self.api.raw_get::<Function>("bagDetails")?;
        for (i, id, submenu, back, [blood, dirt]) in bags {
            let row = rows.raw_get::<Table>(i)?;
            if row.raw_get::<i32>(1)? != id {
                return Err(bad());
            }
            apply.call::<()>((row, submenu, back, blood, dirt))?;
        }
        Ok(rows)
    }
}
