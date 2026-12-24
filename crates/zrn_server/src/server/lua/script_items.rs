use super::{Lua,Table,ChunkMode};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(|_,v:f32|Ok(v))?))
}

// A parsed script has no authenticated item ID. Exposing its metadata
// must not admit it into loot, a profile, a recipe transaction or a save.
const METHODS:&str=r#"
local api,float=...
local manager,kind=getScriptManager(),ScriptType.Item
local defs=api.scriptMethods
local collection=api.scriptBucketCollection(kind)
local trim=function(s) return (s:match('^%s*(.-)%s*$')) end
local spec={}
local function allowed(keys)
    for name in keys:gmatch('%S+') do spec[name]={} end
end
allowed('bitedefense bulletdefense stomppower')
allowed('acceptitemfunction activateditem alcoholic alwayswelcomegift animalfeedtype attachmentsprovided bodylocation boredomchange')
allowed('canbandage canbeequipped canhaveholes cannedfood clothingitem colorblue colorgreen colorred conditionaffectscapacity')
allowed('conditionlowerchanceonein consolidateoption cosmetic count dangerousuncooked daysfresh daystotallyrotten digtype')
allowed('disappearonuse discomfortmodifier displayname doubleclickrecipe eattime eattype evolvedrecipename fabrictype')
allowed('fatiguechange firefuelratio foodsicknesschange hearingmodifier herbalisttype hungerchange icon iconcolormask iconfluidmask')
allowed('insulation inversecoughprobability inversecoughprobabilitysmoker iscookable itemaftercleaning itemconfig itemwhendry')
allowed('lvlskilltrained makeuptype maxitemsize maxmilk mechanicsitem mediacategory medical metalvalue milkreplaceitem')
allowed('minutestoburn minutestocook numberofpages numlevelstrained onbreak oncreate onlyacceptcategory palettesstart pourtype readtype')
allowed('reduceinfectionpower removeonbroken replaceondeplete replaceonextinguish replaceonuse replacewhenunequip requireinhandorinventory')
allowed('runspeedmodifier skilltrained spawnwith spritename staticmodel staticmodelon stresschange survivalgear temperature')
allowed('thirstchange tooltip unhappychange useself usewhileequipped usewhileunequipped vehicletype visionmodifier visualaid')
allowed('waterresistance weightempty weightwet wet wetcooldown windresistance withdrainable withoutdrainable worldobjectsprite')
allowed('worldrender worldstaticmodel closesound cookingsound dropsound eatsound equipsound fillfromdispensersound opensound putinsound unequipsound')
for getter,def in pairs(api.itemParameters) do
    if def.assignSlot then spec[def.parameter]={} end
    local group=spec[def.parameter]
    if group then group[getter]=def.valueKind end
end
local function integer(v)
    local n=tonumber(v)
    assert(n and v:match('^[+-]?%d+$') and n>=-2147483648 and n<=2147483647,'invalid item integer')
    return n
end
local function number(v)
    local n=tonumber((v:gsub('[Ff]$','')))
    assert(n and math.abs(n)<=3.4028234663852886e38,'invalid item number')
    return float(n)
end
local function scalar(kind,value)
    if kind=='int' then return integer(value) end
    if kind=='float' then return number(value) end
    if kind=='bool' then return value:lower()=='true' end
    return value
end
local function resource(v)
    if not v:find(':',1,true) then v='base:'..v end
    return v:lower()
end
local function each(v,separator,fn)
    local last=#v
    while last>0 and v:sub(last,last)==separator do last=last-1 end
    if last==0 and #v>0 then return end
    local start=1
    repeat
        local stop=v:find(separator,start,true) or last+1
        fn(v:sub(start,stop-1))
        start=stop+1
    until start>last
end
local recipes={replaceonuseon=1,replacetypes=2,researchablerecipes=3}
local item={}
local mt={__index=function(self,k) return item[k] or defs[k] end,__metatable=false}
local nextID=0
Item={netIdToItem=HashMap.new(),netItemToId=HashMap.new()}
local function initFields(self)
    self[3],self[4],self[5],self[6],self[7],self[8]='','',10,1,false,0.03125
    self[9],self[10],self[11],self[12]={},nil,false,false
    self[16]={scriptFile=self.file}
    self.recipeState,self.scriptType,self.displayName=nil,nil,nil
    self.parameters,self.learned,self.required={},nil,nil
    self.staticModel,self.worldStaticModel=nil,nil
    self.ticksPerEquipUse=30
end
function Item.new()
    local record=GameEntityScript.new(kind)
    record.Load,record.getName,record.getFullName=nil,nil,nil
    initFields(record)
    local initialize=record.InitLoadPP
    function record:InitLoadPP(name)
        initialize(self,name)
        self.file=manager.currentFileName
        self[16].scriptFile=self.file
        self.scriptName,self[2]=name,name
        local full=self:getScriptObjectFullType()
        Item.netIdToItem:put(nextID,full)
        Item.netItemToId:put(full,nextID)
        nextID=nextID+1
    end
    return setmetatable(record,mt)
end
function item:getModuleName() return self:getModule():getName() end
function item:getFullName() return self:getModuleName()..'.'..self:getName() end
function item:getLearnedRecipes() return self.learned end
function item:getStaticModel() return self.staticModel end
function item:getWorldStaticModel() return self.worldStaticModel end
function item:reset()
    self.parts:clear()
    initFields(self)
end
function defs:getTicksPerEquipUse()
    return float(self.ticksPerEquipUse or (self[16] and self[16].ticksPerEquipUse) or 30)
end
function defs:setTicksPerEquipUse(n)
    assert(n%1==0 and n>=-2147483648 and n<=2147483647,'invalid use interval')
    self.ticksPerEquipUse=n
end
function item:DoParam(key,value)
    if value==nil then
        if not key:find('%S') then return end
        key,value=key:match('^([^=]+)=([^=]+)')
        assert(key and value,'missing item value')
    end
    key,value=trim(key),trim(value)
    if self:LoadAttribute(key,value) then return end
    key=key:lower()
    self.parameters[key]=value
    local fields=self[16]
    local group=spec[key]
    if group then
        for getter,t in pairs(group) do
            local parsed=scalar(t,value)
            local setter=api.itemParameters[getter].setter
            if setter then
                if key=='impactsound' and parsed=='null' then parsed=nil end
                if key=='physicsobject' and not parsed:find('%S') then parsed=nil end
                defs[setter](self,parsed)
            else
                fields[getter]=parsed
            end
        end
    end
    if key=='itemtype' then
        local tag=resource(value)
        assert(tag=='base:normal' or tag=='base:food' or tag=='base:literature' or tag=='base:drainable'
            or tag=='base:container' or tag=='base:clothing' or tag=='base:radio' or tag=='base:alarmclock'
            or tag=='base:alarmclockclothing' or tag=='base:moveable' or tag=='base:map'
            or tag=='base:key' or tag=='base:keyring' or tag=='base:animal','unsupported item type')
        self:setItemType(assert(ItemType.get(tag),'unknown item type'))
        self[3]=tag:sub(6)
    elseif key=='weight' then self:setActualWeight(number(value))
    elseif key=='displayname' then self:setDisplayName(value)
    elseif key=='displaycategory' then self[4]=value
    elseif key=='conditionmax' then self:setConditionMax(integer(value))
    elseif key=='hidden' then self[7]=value:lower()=='true'
    elseif key=='usedelta' then self:setUseDelta(number(value))
    elseif key=='openingrecipe' then self[10]=value
    elseif key=='canteat' then self[11]=value:lower()=='true'
    elseif key=='cantbefrozen' then self[12]=value:lower()=='true'
    elseif key=='ticksperequipuse' then self:setTicksPerEquipUse(integer(value))
    elseif key=='tags' then
        each(value,';',function(tag)
            local id=resource(trim(tag))
            if ItemTag.get(id) and not self:hasTag(id) then self[9][#self[9]+1]=id end
        end)
    elseif key=='learnedrecipes' then
        self.learned=ArrayList.new()
        each(value,';',function(recipe) self.learned:add(trim(recipe)) end)
    elseif recipes[key] then
        local rows=fields.recipeFields or {}
        rows[#rows+1]=recipes[key]
        rows[#rows+1]=value
        fields.recipeFields=rows
        self.recipeState=nil
    elseif key=='requireinhandorinventory' then self.required=nil
    elseif key=='staticmodel' then self.staticModel=value
    elseif key=='worldstaticmodel' then self.worldStaticModel=value
    end
end
function item:Load(name,text)
    name=api.prepareDefinition(self,name)
    self.scriptName,self[2]=name,name
    local block=api.scriptParser.parse(text).children:get(0)
    self:LoadCommonBlock(block)
    for i=0,block.values:size()-1 do
        local pair=block.values:get(i)
        self:DoParam(pair:getKey(),pair:getValue())
    end
    for i=0,block.children:size()-1 do
        self:LoadComponentBlock(block.children:get(i))
    end
    api.registerScript(self)
    api.invalidateItemTags()
end
function item:resolveItemTypes()
    local module=self:getModule()
    self:setPhysicsObject(manager:resolveItemType(module,self:getPhysicsObject()))
    local requirement=self:initialRequireInHandOrInventory()
    if requirement then
        self.required=ArrayList.new()
        each(requirement,'/',function(v) self.required:add(manager:resolveItemType(module,v)) end)
    end
    local map=self:getReplaceTypesMap()
    if map then
        local iterator=map:keySet():iterator()
        while iterator:hasNext() do
            local key=iterator:next()
            map:put(key,manager:resolveItemType(module,map:get(key)))
        end
    end
end
function item:resolveModelScripts()
    self.staticModel=manager:resolveModelScript(self:getModule(),self:initialStaticModel())
    self.worldStaticModel=manager:resolveModelScript(self:getModule(),self:initialWorldStaticModel())
end
api.registerScriptType(kind,Item.new)
local signed=manager.getAllItems
local base=manager:getModule('Base')
local resident=base.getItem
function base:getItem(name)
    local entry=resident(self,name)
    if entry then return entry end
    if name:sub(1,5)=='Base.' then name=name:sub(6) end
    return self.items:get(name)
end
function manager:getAllItems()
    local primary=signed(self)
    local parsed=collection:getAllScripts()
    if parsed:isEmpty() then return primary end
    local list=ArrayList.new(primary)
    for i=0,parsed:size()-1 do
        local s=parsed:get(i)
        if self:getSpecificItem(s:getFullName())==s then list:add(s) end
    end
    return list
end
function manager:resolveItemTypes()
    local list=collection:getAllScripts()
    for i=0,list:size()-1 do list:get(i):resolveItemTypes() end
end
function api.resolveItemScripts(selected)
    collection.all:clear()
    if selected==nil or selected:contains(kind) then manager:resolveItemTypes() end
    if selected==nil or selected:contains(kind) or selected:contains(ScriptType.Model) then
        local list=collection:getAllScripts()
        for i=0,list:size()-1 do list:get(i):resolveModelScripts() end
    end
end
-- A partial reload can replace individual script objects. Never keep the
-- previous tag lists once the collection itself has changed.
local signedTags=manager.getItemsTag
local byTag,names,cache
local empty=ArrayList.new()
local tags={}
ItemTags=tags
function api.invalidateItemTags()
    byTag,names,cache=nil,nil,{}
end
api.invalidateItemTags()
function tags.Init(all)
    local index,order,seen={},{},{}
    for i=0,all:size()-1 do
        local script=all:get(i)
        if not seen[script] then
            seen[script]=true
            local ids=script[9]
            for j=1,ids and #ids or 0 do
                local key=ids[j]
                local row=index[key]
                if not row then
                    row=ArrayList.new()
                    index[key]=row
                    order[#order+1]=key
                end
                if row:isEmpty() or row:get(row:size()-1)~=script then row:add(script) end
            end
        end
    end
    byTag,names,cache=index,order,{}
end
function tags.getItemsForTag(tag)
    if not byTag then
        if collection:getAllScripts():isEmpty() then
            local signedList=signedTags(manager,tag)
            return signedList:isEmpty() and empty or signedList
        end
        tags.Init(manager:getAllItems())
    end
    return byTag[tostring(tag)] or empty
end
function tags.printDebug()
    if not byTag then tags.Init(manager:getAllItems()) end
    DebugLog.log('==== ITEM TAGS ====')
    for _,key in ipairs(names) do
        DebugLog.log('[tag: '..key..']')
        local rows=byTag[key]
        for i=0,rows:size()-1 do DebugLog.log(' - '..rows:get(i):getFullName()) end
    end
    DebugLog.log('===/ ITEM TAGS /===')
end
function manager:getItemsTag(tag)
    if not byTag and collection:getAllScripts():isEmpty() then return signedTags(self,tag) end
    local key=tostring(tag)
    if not cache[key] then
        local rows=tags.getItemsForTag(tag)
        if rows==empty then return ArrayList.new() end
        cache[key]=ArrayList.new(rows)
    end
    return cache[key]
end
"#;
