use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let private=lua.create_table()?;
    let float=lua.create_function(|_,n:f32| {
        n.is_finite().then_some(n).ok_or_else(||mlua::Error::runtime("invalid item configuration value"))
    })?;
    for script in [STRUCTURE,SPAWN,GENERATORS,CONFIGURATIONS] {
        lua.load(script).set_mode(ChunkMode::Text).call::<()>((api.clone(),private.clone(),float.clone()))?;
    }
    Ok(())
}

const STRUCTURE:&str=r#"
local api,ctx=...
-- Diagnostics belong to this script VM. A nested configuration load gets
-- a fresh context and leaves the outer selector and source line intact.
local class={VARIABLE_PREFIX='$'}
ctx.class=class
local exception={}
local mt={__index=exception,__metatable=false}
function exception:getMessage() return self.message end
function exception:getCause() return self.cause end
mt.__tostring=exception.getMessage
local function describe()
    local text='[itemConfig='..(class.errorItemConfig or 'unknown')..', '
    if class.errorBucket then text=text..'bucket='..class.errorBucket..', ' end
    if class.errorRoot then text=text..'attribute='..class.errorRoot..', ' end
    return text..'line="'..(class.errorLine or 'null')..'"]]'
end
local function issue(message,cause,decorate)
    if decorate~=false then message='RecipeAttributes -> '..message..' \n'..describe() end
    return setmetatable({message=message,cause=cause},mt)
end
class.ItemConfigException={new=issue}
local raised
function ctx.fail(message)
    raised=issue(message)
    error(raised.message,0)
end
function ctx.attempt(owner,name,run,...)
    local outer,root,bucket,line,prior=class.errorItemConfig,class.errorRoot,class.errorBucket,class.errorLine,raised
    class.errorItemConfig,class.errorRoot,class.errorBucket,class.errorLine,raised=name,nil,nil,nil,nil
    local ok,value=api.protectedCall(run,owner,...)
    if ok then owner.error=nil
    else
        owner.error=raised and issue(raised.message,raised,false) or issue(value,value)
        value=owner.error.message
    end
    class.errorItemConfig,class.errorRoot,class.errorBucket,class.errorLine,raised=outer,root,bucket,line,prior
    return ok,value
end
local function enum(words,flags,method)
    local all,byName,array={}, {}, {}
    local m={}
    function m:name() return self.label end
    m.toString=m.name
    function m:ordinal() return self.index end
    if method then m[method]=function(self) return self.flag end end
    local mt={__index=m,__metatable=false,__tostring=m.name}
    for word in words:gmatch('%S+') do
        local v=setmetatable({label=word,index=#array,flag=flags[word]==true},mt)
        array[#array+1],all[word],byName[word:lower()]=v,v,v
    end
    function all.values()
        local copy={}
        for i,v in ipairs(array) do copy[i]=v end
        return copy
    end
    function all.valueOf(name)
        local value=all[name]
        assert(type(value)=='table','unknown config enum')
        return value
    end
    return all,byName
end
local selectors,names=enum('Default Zone Room Container Tile WorldAge Situated Vehicle OnCreate None',
    {Zone=true,Room=true,Container=true,Tile=true,Vehicle=true},'isAllowChaining')
local situations,situationIds=enum('None Interior Exterior Shop Junk',{})
local roots=enum('Attribute FluidContainer LuaFunc',{Attribute=true,FluidContainer=true},'isRequiresId')
ctx.s,ctx.situations,ctx.roots=selectors,situations,roots
ctx.enum=enum
local function trim(s) return s and s:match('^%s*(.-)%s*$') or '' end
ctx.trim=trim
local bucket,root={},{}
local rootMT={__index=root,__metatable=false}
local bucketMT={__index=bucket,__metatable=false}
local function newBucket(kind)
    return setmetatable({kind=kind,situation=situations.None,age=0,
        choices=ArrayList.new(),children=ArrayList.new()},bucketMT)
end
function bucket:getSelectorType() return self.kind end
function bucket:getSelectorString() return self.key end
function bucket:getSelectorSituated() return self.situation end
function bucket:getSelectorWorldAge() return self.age end
function bucket:getRandomizers() return self.choices end
function bucket:getChildren() return self.children end
function bucket:copy()
    local other=newBucket(self.kind)
    other.key,other.situation,other.age=self.key,self.situation,self.age
    other.choices:addAll(self.choices)
    for i=0,self.children:size()-1 do other.children:add(self.children:get(i):copy()) end
    return other
end
function root:getType() return self.kind end
function root:getId() return self.id end
function root:setId(v) self.id=v end
function root:idIsVariable() return self.id~=nil and self.id:sub(1,1)=='$' end
function root:getDefaultBucket() return self.default end
function root:getOnCreateBucket() return self.create end
function root:copy()
    return setmetatable({kind=self.kind,id=self.id,default=self.default:copy(),
        create=self.create and self.create:copy()},rootMT)
end
local function parse(block,nested)
    class.errorBucket=(block.type or 'null')..' '..(block.id or '')
    local k=trim(block.type):lower()
    local kind=k=='worldagedays' and selectors.WorldAge or names[k] or selectors.None
    local result=newBucket(kind)
    local id=trim(block.id)
    if kind==selectors.OnCreate or kind==selectors.Default then
        assert(not nested and block.children:isEmpty(),'nested default or on-create selector')
    elseif kind==selectors.Situated then
        result.situation=assert(situationIds[id:lower()],'invalid situation')
        assert(result.situation~=situations.None,'missing situation')
    elseif kind==selectors.WorldAge then
        result.age=assert(tonumber(id),'missing world age')
        if result.age%1~=0 or result.age<0 or result.age>2147483647 then
            ctx.fail("Block 'WorldAgeDays' requires a value greater than zero.")
        end
    elseif kind~=selectors.None then
        assert(id~='','missing selector')
        result.key=id
    end
    for i=0,block.values:size()-1 do
        local text=trim(block.values:get(i).string)
        if text~='' then result.choices:add(text) end
    end
    if kind==selectors.OnCreate and result.choices:isEmpty() then
        ctx.fail('OnCreate block needs at least one randomizer parameter defined.')
    end
    if kind==selectors.None and not result.choices:isEmpty() then
        ctx.fail('A custom container bucket may not have any randomizer parameters.')
    end
    for i=0,block.children:size()-1 do result.children:add(parse(block.children:get(i),true)) end
    return result
end
function ctx.loadRoot(block)
    class.errorRoot=block.id
    local kind=roots.valueOf(trim(block.type))
    local id=trim(block.id)
    if id=='' and kind:isRequiresId() then ctx.fail("Root node with type '"..kind:name().."' requires id.") end
    local r=setmetatable({kind=kind,id=id~='' and id or nil},rootMT)
    local other=ArrayList.new()
    for i=0,block.children:size()-1 do
        local child=block.children:get(i)
        local part=parse(child,false)
        if part.kind==selectors.Default then r.default=part
        elseif part.kind==selectors.OnCreate then r.create=part
        else other:add(part) end
    end
    r.default=r.default or newBucket(selectors.Default)
    r.default.children:addAll(other)
    class.errorRoot=nil
    return r
end
local vars={}
function vars:clear() self.keys={} end
function vars:addKey(key,value) self.keys[key]=value end
function vars:setKeys(map)
    self:clear()
    for k,v in pairs(map) do self:addKey(k,v) end
end
function vars:build(text)
    return (text:gsub('%$%[([^%]]+)%]',function(k)
        local value=self.keys[trim(k):lower()]
        assert(value,'unknown config variable')
        return value
    end))
end
ctx.vars=vars
"#;

const SPAWN:&str=r#"
local api,ctx,float=...
local kind,where=ctx.s,ctx.situations
local config={}
ItemConfigurator=config
-- The string and tile tables have separate namespaces. Keep the
-- integer payload outside the exposed record so an old reference
-- cannot change a registered selector.
local values=setmetatable({},{__mode='k'})
local integer={__metatable=false}
integer.__index=integer
function integer:get() return assert(values[self],'unknown selector record') end
local function store(id)
    assert(type(id)=='number' and id%1==0 and id>=-2147483648 and id<=2147483647,'invalid selector id')
    local key=setmetatable({},integer)
    values[key]=id
    return key
end
config.IntegerStore={new=store}
local ids,ordered,tiles,nextId,ready={},{},{},0,false
local function register(names,keys,name)
    if name==nil or keys[name]~=nil then return false end
    assert(type(name)=='string','invalid selector name')
    keys[name]=store(nextId)
    nextId=nextId+1
    names[#names+1]=name
    return true
end
function config.registerZone(name) return register(ordered,ids,name) end
function config.GetIdForString(name)
    local record=ids[name]
    return record and record:get() or -1
end
function config.GetIdForSprite(name)
    local record=tiles[name]
    if record then return record:get() end
    -- Detached script construction can precede the first map snapshot.
    -- Lookups never create an unregistered sprite.
    if not ready and IsoSpriteManager and IsoSpriteManager.instance then
        local sprite=IsoSpriteManager.instance.namedMap:get(name)
        if sprite and sprite:getID()>=0 then return sprite:getID() end
    end
    return -1
end
local vehicles={'TruckBed','TruckBedOpen','SeatFrontLeft','SeatFrontRight','SeatMiddleLeft',
    'SeatMiddleRight','SeatRearLeft','SeatRearRight','GloveBox'}
function config.Preprocess()
    local names,keys,sprites={},{},{}
    local function add(name) register(names,keys,name) end
    local grid=api.metaGrid
    if grid then
        local zones=grid:getZones()
        for i=0,zones:size()-1 do
            local zone=zones:get(i)
            if zone.name and zone.name:find('%S') then add(zone.name) end
            if zone.type and zone.type:find('%S') then add(zone.type) end
        end
        local buildings=grid:getBuildings()
        for i=0,buildings:size()-1 do
            local building=buildings:get(i)
            local rooms=building.getRooms and building:getRooms()
            if rooms then
                for j=0,rooms:size()-1 do add(rooms:get(j):getName()) end
            else
                for _,room in ipairs(building.defs or {}) do add(room:getName()) end
            end
        end
    end
    local scripts=getScriptManager()
    local items=scripts:getAllItems()
    for i=0,items:size()-1 do
        local v=items:get(i)
        if v:isItemType(ItemType.CONTAINER) then add(v:getName()) end
    end
    for _,name in ipairs(vehicles) do add(name) end
    local cars=scripts:getAllVehicleScripts()
    for i=0,cars:size()-1 do add(cars:get(i):getName()) end
    add('freezer')
    local manager=IsoSpriteManager and IsoSpriteManager.instance
    if manager then
        local it=manager.namedMap:values():iterator()
        while it:hasNext() do
            local sprite=it:next()
            local props=sprite and sprite:getProperties()
            if props and props:has(IsoFlagType.container) then add(props:get(IsoPropertyType.CONTAINER)) end
        end
        it=manager.intMap:values():iterator()
        while it:hasNext() do
            local sprite=it:next()
            local name=sprite and sprite:getName()
            if name and sprite:getID()>=0 then sprites[name]=store(sprite:getID()) end
        end
    end
    -- The counter lasts for the VM, even across a refreshed map.
    ids,ordered,tiles,ready=keys,names,sprites,true
    local definitions=scripts:getAllItemConfigs()
    for i=0,definitions:size()-1 do definitions:get(i):BuildBuckets() end
end
api.preprocessItemConfigurations=config.Preprocess
local zoneIds=setmetatable({},{__index=function(_,name) return config.GetIdForString(name) end})
local function intern(name)
    if not ready then config.registerZone(name) end
    return config.GetIdForString(name)
end
ctx.intern=intern
local pick={}
local pickMT={__index=pick,__metatable=false}
function pick:reset()
    self.age,self.exterior,self.junk=-1,true,false
    self.room,self.container,self.vehicle=-1,-1,-1
    self.zones,self.tiles={},{}
    self.result,self.distribution,self.source=0,nil,nil
end
function pick:isShop() return self.distribution~=nil and self.distribution.isShop==true end
function pick:isJunk() return self.junk end
function pick:setJunk(v) self.junk=v==true end
function pick:updateRoomDist(v) if v then self.distribution=v end end
function pick:setResultValue(v) self.result=float(v) end
function pick:getResultValue() return self.result end
function pick:isMatch(bucket)
    local k=bucket:getSelectorType()
    if k==kind.Default or k==kind.None then return true end
    if k==kind.Container then return bucket:containsSelectorID(self.container) end
    if k==kind.Room then return bucket:containsSelectorID(self.room) end
    if k==kind.Vehicle then return bucket:containsSelectorID(self.vehicle) end
    if k==kind.WorldAge then return self.age>=bucket:getSelectorWorldAge() end
    if k==kind.Situated then
        local situated=bucket:getSelectorSituated()
        if situated==where.Exterior then return self.exterior end
        if situated==where.Interior then return not self.exterior end
        if situated==where.Shop then return self:isShop() end
        if situated==where.Junk then return self:isJunk() end
    elseif k==kind.Tile or k==kind.Zone then
        local choices=k==kind.Tile and self.tiles or self.zones
        for _,id in ipairs(choices) do if bucket:containsSelectorID(id) then return true end end
    end
    return false
end
local instance=setmetatable({},pickMT)
ItemPickInfo={}
local function roomDistribution(room,container)
    if not room or not ItemPickerJava then return end
    local catalog=ItemPickerJava.rooms
    if catalog then return catalog:get(room:getName()) or catalog:get('all') end
    if ItemPickerJava.isShop then
        return {isShop=ItemPickerJava.isShop(room:getName(),container:getType())}
    end
end
function ItemPickInfo.GetPickInfo(container,caller)
    local info=instance
    info:reset()
    if not container then return nil end
    info.source=container
    info.age=math.modf(getGameTime():getWorldAgeHours()/24)
    info.container=intern(container:getType())
    local outer=container:getOutermostContainer() or container
    local part=outer.getVehiclePart and outer:getVehiclePart()
    local car=part and part:getVehicle()
    local vehicle=car and car.getScript and car:getScript()
    if vehicle and vehicle:getName() then info.vehicle=intern(vehicle:getName()) end
    local sq=car and car:getSquare() or outer:getSquare()
    if not sq then return info end
    local room=sq:getRoom()
    info.exterior=not sq:isInARoom()
    if room then
        info.room=intern(room:getName())
        info.distribution=roomDistribution(room,container)
    end
    local objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local o=objects:get(i)
        local sprite=o and o.getSprite and o:getSprite()
        local id=sprite and sprite:getID()
        if id and id>=0 and sprite:getName() then
            info.tiles[#info.tiles+1]=id
            if #info.tiles==16 then break end
        end
    end
    if api.zoneSelectorIDs and api.zoneSelectorIDs(sq,zoneIds,info.zones) then
        return info
    end
    if ItemPickerJava and ItemPickerJava.squareHasZone then
        for _,key in ipairs(ordered) do
            if ItemPickerJava.squareHasZone(sq,key) then
                info.zones[#info.zones+1]=config.GetIdForString(key)
                if #info.zones==32 then break end
            end
        end
    end
    return info
end
function config.ConfigureItem(item,info,junk,density)
    if not item or not info or not api.editablePreview(item) then return end
    local script=item:getScriptItem()
    local spec=script and script:getItemConfig()
    if not spec then return end
    info:setJunk(junk)
    spec:ConfigureEntitySpawned(item,info)
end
function config.ConfigureItemOnCreate(item)
    if not api.editablePreview(item) then return end
    local script=item:getScriptItem()
    local spec=script and script:getItemConfig()
    if spec then spec:ConfigureEntityOnCreate(item) end
end
api.configureItemOnCreate=config.ConfigureItemOnCreate
"#;

const GENERATORS:&str=r#"
local api,ctx,float=...
local sample=ZombRandFloat
local gen,random={},{}
local genMT={__index=gen,__metatable=false}
local randomMT={__index=random,__metatable=false}
local kinds=AttributeValueType
local function strings(values)
    if values==nil then return end
    local result={}
    if values.size and values.get then
        for i=0,values:size()-1 do result[i+1]=values:get(i) end
    else
        for i,v in ipairs(values) do result[i]=v end
    end
    for _,v in ipairs(result) do assert(type(v)=='string','invalid attribute value') end
    return result
end
local function generatorClass(kind)
    local class={}
    local mixed=kind==kinds.EnumStringSet
    local multiple=kind==kinds.EnumSet or mixed
    if multiple then class.Mode=ctx.enum('Set Add Remove',{}) end
    function class.new(key,...)
        assert(key and key:getValueType()==kind,'wrong attribute type')
        local count=select('#',...)
        local start=multiple and 2 or 1
        local plain=start+(mixed and 1 or 0)
        assert(count==plain or count==plain+1,'invalid generator arguments')
        local chance=1
        if count>plain then
            chance=float((select(start,...)))
            start=start+1
        end
        assert(chance>=0,'invalid generator weight')
        local g=setmetatable({attribute=key,kind=kind,chance=chance},genMT)
        local v=select(start,...)
        if multiple then
            local mode=...
            local modes=class.Mode
            assert(mode==modes.Set or mode==modes.Add or mode==modes.Remove,'wrong set mode')
            g.mode=mode:name()
            g.enums=strings(v)
            if mixed then g.strings=strings(select(start+1,...)) end
        else
            assert(type(v)==(kind==kinds.Boolean and 'boolean' or 'string'),'wrong attribute value')
            g.literal=v
        end
        return g
    end
    return class
end
GeneratorBoolAttribute=generatorClass(kinds.Boolean)
GeneratorStringAttribute=generatorClass(kinds.String)
GeneratorEnumAttribute=generatorClass(kinds.Enum)
GeneratorEnumSetAttribute=generatorClass(kinds.EnumSet)
GeneratorEnumStringSetAttribute=generatorClass(kinds.EnumStringSet)
local byKind={[kinds.Boolean]=GeneratorBoolAttribute,[kinds.String]=GeneratorStringAttribute,
    [kinds.Enum]=GeneratorEnumAttribute,[kinds.EnumSet]=GeneratorEnumSetAttribute,
    [kinds.EnumStringSet]=GeneratorEnumStringSetAttribute}
local function changeSet(g,instance)
    if g.mode=='Set' then instance:clear() end
    local remove=g.mode=='Remove'
    for _,word in ipairs(g.enums or {}) do
        if remove then instance:removeValueFromString(word) else instance:addValueFromString(word) end
    end
    for _,word in ipairs(g.strings or {}) do
        if remove then instance:removeStringValue(word) else instance:addStringValue(word) end
    end
end
local function typedGenerator(key,line)
    local kind=key:getValueType()
    local class=assert(byKind[kind],'unsupported generator type')
    local literal,chance,mode
    for word in line:gmatch('%S+') do
        local field,text=word:match('^([^=]+)=([^=]+)')
        if field then
            field=field:lower()
            if field=='chance' then chance=float((assert(tonumber(text),'invalid generator number')))
            elseif field=='mode' then mode=text:lower()
            elseif field=='value' then literal=text end
        end
    end
    if literal==nil then ctx.fail("At least parameter 'value' has to be defined.") end
    if kind==kinds.Boolean then literal=literal:lower()=='true' end
    if not class.Mode then
        if chance==nil then return class.new(key,literal) end
        return class.new(key,chance,literal)
    end
    local modes=class.Mode
    local operation=mode=='add' and modes.Add or mode=='remove' and modes.Remove or modes.Set
    local enums,texts={},{}
    local body=literal:gsub(';+$','')
    if body~='' then
        for part in (body..';'):gmatch('(.-);') do
            local list=kind==kinds.EnumStringSet and not AttributeUtil.isEnumString(part) and texts or enums
            list[#list+1]=part
        end
    end
    if kind==kinds.EnumStringSet then
        if #enums==0 then enums=nil end
        if #texts==0 then texts=nil end
        if chance==nil then return class.new(key,operation,enums,texts) end
        return class.new(key,operation,chance,enums,texts)
    end
    if chance==nil then return class.new(key,operation,enums) end
    return class.new(key,operation,chance,enums)
end
function gen:getChance() return self.chance end
function gen:setChance(v) self.chance=float(v) end
local function normalize(entries)
    local sum=0
    for _,v in ipairs(entries) do sum=float(sum+v:getChance()) end
    if sum>0 then for _,v in ipairs(entries) do v:setChance(v:getChance()/sum) end end
end
function gen:copy()
    local other=setmetatable({},genMT)
    for k,v in pairs(self) do other[k]=v end
    if self.enums then other.enums=strings(self.enums) end
    if self.strings then other.strings=strings(self.strings) end
    if self.fluids then
        other.fluids={}
        for i,v in ipairs(self.fluids) do other.fluids[i]=v:copy() end
    end
    return other
end
local function value(self)
    if self.lo==self.hi then return self.lo end
    return sample(self.lo,self.hi)
end
function gen:execute(item)
    if not api.editablePreview(item) then return false end
    if self.fn then
        local fn=api.scriptFunction(self.fn)
        if not fn then return false end
        fn(item)
        return true
    end
    if self.attribute then
        local fields=item:getAttributes()
        if not fields or not fields:contains(self.attribute) then return false end
        local kind=self.kind
        if not kind then fields:setFloatValue(self.attribute,value(self))
        elseif kind==kinds.Boolean or kind==kinds.String then fields:set(self.attribute,self.literal)
        elseif kind==kinds.Enum then fields:putFromScript(self.attribute,self.literal)
        else
            -- The pinned mixed-set generator checks EnumSet too. A distinct
            -- EnumStringSet therefore rejects execution before mutating the set.
            if self.attribute:getValueType()~=kinds.EnumSet then return false end
            api.protectedCall(changeSet,self,fields:getAttribute(self.attribute))
        end
        return true
    end
    local vessel=item:getFluidContainer()
    if not vessel or vessel:getContainerName():lower()~=self.id:lower() then return false end
    local amount=float(vessel:getCapacity()*math.max(0,math.min(1,value(self))))
    if #self.fluids>0 then
        -- A detached single-fluid vessel must not discard a second ingredient.
        local first=self.fluids[1].token
        for _,entry in ipairs(self.fluids) do if entry.token~=first then return false end end
        local copy=vessel:copy()
        copy:Empty()
        for _,entry in ipairs(self.fluids) do copy:addFluid(entry.token,float(entry.chance*amount)) end
        if amount>0 and copy:isEmpty() then FluidContainer.DisposeContainer(copy); return false end
        vessel:copyFluidsFrom(copy)
        FluidContainer.DisposeContainer(copy)
    elseif not vessel:isEmpty() then vessel:adjustAmount(amount) end
    return true
end
local function number(s) return float((assert(tonumber(s),'invalid generator number'))) end
local function generator(root,line)
    local g=setmetatable({chance=1,lo=0,id=root.id},genMT)
    local literal
    local k=root.kind
    if k==ctx.roots.Attribute then
        g.attribute=assert(Attribute.TypeFromName(root.id),'unknown configured attribute')
        if not g.attribute:isNumeric() then return typedGenerator(g.attribute,line) end
    end
    if k==ctx.roots.FluidContainer then g.fluids={} end
    for word in line:gmatch('%S+') do
        local name,text=word:match('^([^=]+)=(.+)$')
        if name then
            name=name:lower()
            if name=='chance' then g:setChance(number(text))
            elseif k==ctx.roots.LuaFunc then
                if name=='func' then g.fn=text end
            elseif name=='min' then g.lo=number(text)
            elseif name=='max' then g.hi=number(text)
            elseif name=='value' then literal=number(text)
            elseif name=='fluid' and g.fluids then
                local label,weight=text:match('^([^:]+):([^:]+)$')
                local entry=setmetatable({token=assert(Fluid.Get(label),'unknown configured fluid'),
                    chance=number(weight)},genMT)
                assert(entry.chance>0,'invalid fluid ratio')
                g.fluids[#g.fluids+1]=entry
            end
        end
    end
    assert(g.chance>=0,'invalid generator weight')
    if k==ctx.roots.LuaFunc then
        assert(g.fn,'missing generator callback')
    else
        if literal then g.lo,g.hi=literal,literal end
        assert(g.hi,'missing generator maximum')
        if g.hi<g.lo then g.hi=g.lo end
        if k~=ctx.roots.Attribute then
            assert(g.chance>0,'invalid fluid weight')
            normalize(g.fluids)
        end
    end
    return g
end
local pending={}
function ctx.choices(root,source)
    local entries=pending or {}
    pending=nil
    for i=0,source:size()-1 do
        local line=ctx.trim(ctx.vars:build(source:get(i)))
        if line~='' then
            ctx.class.errorLine=line
            entries[#entries+1]=generator(root,line)
            ctx.class.errorLine=nil
        end
    end
    if #entries==0 then pending=entries; return nil end
    normalize(entries)
    local choices={}
    for i=1,#entries do choices[i],entries[i]=entries[i],nil end
    pending=entries
    return setmetatable(choices,randomMT)
end
function random:copy()
    local entries={}
    for i,v in ipairs(self) do entries[i]=v:copy() end
    return setmetatable(entries,randomMT)
end
function random:execute(entity)
    if #self>1 then
        local roll,ceiling=sample(0,1),1
        for i=#self,2,-1 do
            local lower=float(ceiling-self[i]:getChance())
            if roll>lower and roll<=ceiling then return self[i]:execute(entity) end
            ceiling=lower
        end
    end
    return self[1]:execute(entity)
end
"#;

const CONFIGURATIONS:&str=r#"
local api,ctx=...
local selector=ctx.s
local manager=getScriptManager()
local section,root,config={},{},{}
local sectionMT={__index=section,__metatable=false}
local rootMT={__index=root,__metatable=false}
local configMT={__index=config,__metatable=false}
function root:getType() return self.kind end
function root:getId() return self.id end
function root:setBucketSpawn(bucket) self.spawn=bucket end
function root:getBucketSpawn() return self.spawn end
function root:setBucketOnCreate(bucket) self.create=bucket end
function root:getBucketOnCreate() return self.create end
function section:getSelectorType() return self.kind end
function section:getSelectorIDs() return self.ids end
function section:getSelectorSituated() return self.situation end
function section:getSelectorWorldAge() return self.age end
function section:getRandomizer() return self.random end
function section:getOrigSelectorString() return self.original end
function section:containsSelectorID(id)
    if id==-1 or not self.ids then return false end
    for _,v in ipairs(self.ids) do if v==id then return true end end
    return false
end
function section:hasSelectorIDs() return self.ids~=nil and #self.ids>0 end
function section:Resolve(item,info)
    if self.kind~=selector.None and not info:isMatch(self) then return false end
    for _,child in ipairs(self.children) do if child:Resolve(item,info) then return true end end
    if self.kind~=selector.None and self.random then
        self.random:execute(item)
        return true
    end
    return false
end
function section:ResolveOnCreate(item)
    if self.kind==selector.OnCreate and self.random then self.random:execute(item); return true end
    return false
end
local function build(owner,src)
    local out=setmetatable({kind=src.kind,original=src.key,situation=src.situation,age=src.age,children={}},sectionMT)
    for i=0,src.children:size()-1 do
        out.children[i+1]=build(owner,src.children:get(i))
    end
    if src.key then
        local label=ctx.vars:build(src.key)
        out.ids={}
        local function append(text)
            local id
            if src.kind==selector.Tile then id=ItemConfigurator.GetIdForSprite(text)
            else id=ctx.intern(text) end
            assert(id~=-1,'unknown selector id')
            out.ids[#out.ids+1]=id
        end
        if src.kind:isAllowChaining() then
            for word in label:gmatch('[^/]+') do append(ctx.trim(word)) end
        else append(label) end
    end
    out.random=ctx.choices(owner,src.choices)
    return out
end
function config:PreReload()
    self.error=nil
    self.parsed,self.valid,self.ready,self.included=false,true,false,nil
    self.includes,self.variables,self.scripts,self.order,self.roots={},{},{},{},{}
end
function config:getName() return self:getScriptObjectName() end
function config:isValid() return self.valid end
local function loadConfiguration(self,name,text)
    self.valid,self.ready,self.parsed=false,false,false
    if not self:getModule() then self:setModule(manager:getModule('Base')) end
    self:InitLoadPP(name)
    local block=assert(api.scriptParser.parse(text).children:get(0),'missing item configuration')
    self:LoadCommonBlock(block)
    for i=0,block.elements:size()-1 do
        local e=block.elements:get(i)
        local v=e:asValue()
        if v then
            ctx.class.errorLine=v.string
            if ctx.trim(v:getKey()):lower()=='include' then
                self.includes[#self.includes+1]=ctx.trim(v:getValue())
            end
            ctx.class.errorLine=nil
        else
            local child=e:asBlock()
            local key=ctx.trim(child.type):lower()
            if key=='includes' or key=='variables' then
                for j=0,child.values:size()-1 do
                    local value=child.values:get(j)
                    local entry=ctx.trim(value.string)
                    if entry~='' then
                        if key=='includes' then self.includes[#self.includes+1]=entry
                        else self.variables[ctx.trim(value:getKey())]=ctx.trim(value:getValue()) end
                    end
                end
            else
                local root=ctx.loadRoot(child)
                local id=root.kind:name()..(root.id and ':'..root.id or '')
                if not self.scripts[id] then self.order[#self.order+1]=id end
                self.scripts[id]=root
            end
        end
    end
    self.valid=true
    api.registerScript(self)
end
    function config:Load(name,text)
        local ok,message=ctx.attempt(self,name,loadConfiguration,name,text)
        if not ok then self.valid=false; error(message,0) end
    end
local function merge(roots,src,copy)
    local result={}
    for k,v in pairs(roots) do if not src[k] then result[k]=copy and v:copy() or v end end
    for k,v in pairs(src) do result[k]=copy and v:copy() or v end
    return result
end
function config:Parse(chain)
    if self.parsed then return end
    chain=chain or {}
    if chain[self] then ctx.fail('Circular includes detected.') end
    chain[self]=true
    local inherited={}
    for _,name in ipairs(self.includes) do
        local other=assert(manager:getItemConfig(name),'missing configuration include')
        other:Parse(chain)
        inherited=merge(inherited,other.scripts,true)
    end
    -- Includes are parsed for dependencies. The source builds this configuration
    -- from its own root scripts and local variable map.
    if next(inherited) then self.included=merge(inherited,self.scripts,true) end
    chain[self]=nil
    self.parsed=true
end
function config:OnScriptsLoaded(mode)
    local ok,message=ctx.attempt(self,self:getName(),config.Parse)
    if not ok then error(message,0) end
end
local function compileRoots(self)
    self:Parse()
    local compiled={}
    for _,key in ipairs(self.order) do
        local source=self.scripts[key]
        ctx.vars:setKeys(self.variables)
        local id=source:idIsVariable() and ctx.vars:build(source.id) or source.id
        local out=setmetatable({id=id,kind=source.kind},rootMT)
        out:setBucketSpawn(build(out,source:getDefaultBucket()))
        if source.create then out:setBucketOnCreate(build(out,source.create)) end
        compiled[#compiled+1]=out
    end
    return compiled
end
function config:BuildBuckets()
    self.valid,self.ready,self.roots=false,false,{}
    local ok,compiled=ctx.attempt(self,self:getName(),compileRoots)
    ctx.vars:clear()
    if ok then self.roots,self.valid,self.ready=compiled,true,true end
end
function config:ConfigureEntitySpawned(item,info)
    if not self.valid or not api.editablePreview(item) then return end
    if not self.ready then self:BuildBuckets() end
    for _,entry in ipairs(self.roots) do if entry.spawn then entry.spawn:Resolve(item,info) end end
end
function config:ConfigureEntityOnCreate(item)
    if not self.valid or not api.editablePreview(item) then return end
    if not self.ready then self:BuildBuckets() end
    for _,entry in ipairs(self.roots) do if entry.create then entry.create:ResolveOnCreate(item) end end
end
ItemConfig=ctx.class
function ItemConfig.new()
    local self=api.baseScriptObject(ScriptType.ItemConfig,setmetatable({},configMT))
    self:PreReload()
    return self
end
api.registerScriptType(ScriptType.ItemConfig,ItemConfig.new)
function manager:getItemConfig(name) return api.findScript(ScriptType.ItemConfig,name) end
function manager:getAllItemConfigs() return api.listScripts(ScriptType.ItemConfig) end
local assignments=setmetatable({},{__mode='k'})
local scripts=api.scriptMethods
function scripts:getItemConfig()
    if assignments[self]~=nil then return assignments[self] or nil end
    local key=self:getItemConfigKey()
    if key and key~='' then return manager:getItemConfig(key) end
end
function scripts:setItemConfig(def) assignments[self]=def or false end
"#;
