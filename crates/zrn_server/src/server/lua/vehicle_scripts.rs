//! Runtime definition objects for vehicle scripts. Script layout and
//! template edits describe parts, seats and geometry in a single VM.
//! Authenticated fleet state and the permitted cargo slots are independent.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let float = lua.create_function(|_, n: f32| Ok(n))?;
    let int = lua.create_function(|_, s: String| Ok(crate::server::strings::integer(&s)))?;
    let schema = lua.load(ACCESSORS).set_mode(ChunkMode::Text)
        .call::<Table>((api, SCALARS.trim(), float.clone(), int.clone()))?;
    lua.load(DEFINITIONS).set_mode(ChunkMode::Text).call::<()>((api, schema, float, int))
}

const ACCESSORS: &str = r#"
local api,lines,float,int=...
local classes,defaults,settings,fold={},{},{},{}
local function declare(name)
    local c={__metatable=name}
    classes[name],defaults[name]=c,{}
    c.__index=c
    return c
end
local vec=declare('Vector2f')
function vec:set(x,y)
    if type(x)=='table' then x,y=x.x,x.y end
    self.x,self.y=float(x or 0),float(y or x or 0)
    return self
end
function vec:mul(n) return self:set(self.x*n,self.y*n) end
Vector2f={new=function(...) return setmetatable({},vec):set(...) end}
local function convert(ty,v)
    if ty=='String' then return v end
    if ty=='float' then return float(assert(tonumber(v),'invalid vehicle decimal')) end
    if ty=='int' then return (assert(int(tostring(v)),'invalid vehicle integer')) end
    if ty=='boolean' or ty=='Boolean' then return v==true or type(v)=='string' and v:lower()=='true' end
    local components={}
    for n in v:gmatch('[^, ]+') do components[#components+1]=assert(tonumber(n),'invalid vector') end
    if ty=='Vector2f' then return Vector2f.new(unpack(components)) end
    return Vector3f.new(unpack(components))
end
local function bind(name,key,ty,value,token,read,write)
    local c=classes[name] or declare(name)
    local field=read==key and '_'..key or key
    if value~='~' then
        local fields=defaults[name]
        fields[#fields+1]={field,ty,value}
    end
    for getter in read:gmatch('[^,]+') do c[getter]=function(item) return item[field] end end
    for setter in write:gmatch('[^,]+') do c[setter]=function(item,v) item[field]=convert(ty,v) end end
    if token~='' then
        local dest=settings
        if token:sub(1,1)=='*' then token,dest=token:sub(2):lower(),fold end
        dest[token]=function(item,v) item[field]=convert(ty,v) end
    end
end
for row in lines:gmatch('[^\n]+') do
    bind(row:match('^%s*([%w_]+)|([%w_]+)|(%w+)|([^|]*)|([^|]*)|([^|]*)|([^|]*)$'))
end
declare('Door')
local function create(name)
    local object=setmetatable({},classes[name])
    for _,row in ipairs(defaults[name]) do object[row[1]]=convert(row[2],row[3]) end
    if name=='Passenger' then
        object.anims,object.switchSeats,object.positions=ArrayList.new(),ArrayList.new(),ArrayList.new()
    elseif name=='Container' then object.soundMap=HashMap.new()
    elseif name=='Sounds' then
        object.alarm,object.alarmLoop,object.specified=ArrayList.new(),ArrayList.new(),HashSet.new()
    end
    return object
end
local function public(kind)
    return {new=function() return create(kind) end}
end
for _,kind in ipairs({'Area','Model','Part','Passenger','PhysicsShape','Position','Wheel'}) do
    _G[kind]=public(kind)
end
local function property(target,k,v)
    local setter=settings[k] or fold[k:lower()]
    if setter then setter(target,v) return true end
    return false
end
return {class=classes,create=create,property=property}
"#;

const DEFINITIONS: &str = r#"
local api,schema,float,int=...
local class,new=schema.class,schema.create
local manager=getScriptManager()
local module=manager:getModule('Base',false)
local car=class.VehicleScript
local array=ArrayList.new
local function trim(s) return (s:match('^%s*(.-)%s*$')) end
local function blank(s) return not s or not s:find('%S') end
local function entry(list,id,model)
    if list then
        for i=0,list:size()-1 do
            local row=list:get(i)
            if row.id~=nil and row.id==id or model and blank(row.id) and blank(id) then return row,i end
        end
    end
    return nil,-1
end
local function lookup(field,kind,model)
    local key='get'..kind
    car[key..'Count']=function(self) return self[field]:size() end
    car[model and 'getModelByIndex' or key]=function(self,index) return self[field]:get(index) end
    car[key..'ById']=function(self,id,list) return (entry(list or self[field],id,model)) end
    car[kind=='Passenger' and 'getPassengerIndex' or 'getIndexOf'..kind..'ById']=function(self,id)
        local _,idx=entry(self[field],id,model)
        return idx
    end
end
lookup('wheels','Wheel')
lookup('areas','Area')
lookup('passengers','Passenger')
lookup('parts','Part')
lookup('models','Model',true)
function car:getFullName() return self:getModule():getName()..'.'..self.name end
car.getFullType=car.getFullName
function car:getModel() if not self.models:isEmpty() then return self.models:get(0) end end
function car:getModelOffset() local m=self:getModel() if m then return m.offset end end
function car:getModelScale() local m=self:getModel() return m and m.scale or 1 end
function car:getLightbar() return self.lightbar end
function car:getSounds() return self.sound end
function car:getTextures() return self.textures end
function car:getSkinCount() return self.skins:size() end
function car:getSkin(i) return self.skins:get(i) end
function car:getSteeringClamp(speed)
    local ratio=float(math.abs(float(speed))/self.maxSpeed)
    local delta=float(1-math.min(ratio,1))
    return float(float(float(float(0.9)-self.steeringClamp)*delta)+self.steeringClamp)
end
function car:getHeadlightConfigLevel() return 2 end
function car:getZombieType() return self.zombieType end
function car:getSpecialKeyRing() return self.specialKeyRing end
function car:hasSpecialKeyRing() return self.specialKeyRing~=nil and not self.specialKeyRing:isEmpty() end
function car:getSpecialKeyRingChance() return self:hasSpecialKeyRing() and self.specialKeyRingChance or 0 end
function car:getRandomSpecialKeyRing()
    if self:hasSpecialKeyRing() then return self.specialKeyRing:get(ZombRand(self.specialKeyRing:size())) end
    return tostring(ItemKey.Container.KEY_RING)
end
function car:hasZombieType(name) return name~=nil and self.zombieType~=nil and self.zombieType:contains(name) end
function car:getFirstZombieType()
    if self.zombieType and not self.zombieType:isEmpty() then return self.zombieType:get(0) end
end
function car:getRandomZombieType()
    if self.zombieType and not self.zombieType:isEmpty() then return self.zombieType:get(ZombRand(self.zombieType:size())) end
end
function car:getAttachmentById(id)
    for i=0,self.attachments:size()-1 do
        local a=self.attachments:get(i)
        if a:getId()==id then return a end
    end
end
function car:getAttachmentCount() return self.attachments:size() end
function car:getAttachment(i) return self.attachments:get(i) end
function car:addAttachmentAt(i,obj)
    self.attachments:add(i,obj)
    obj:setOwner(self)
    return obj
end
function car:addAttachment(obj) return self:addAttachmentAt(self.attachments:size(),obj) end
function car:removeAttachment(obj)
    local old=type(obj)=='number' and self.attachments:get(obj) or obj
    self.attachments:remove(obj)
    old:setOwner(nil)
    return old
end
function car:hasPhysicsChassisShape() return self.physicsChassisShape:lengthSquared()>0 end
function car:getPhysicsShapeCount() return self.physicsShapes:size() end
function car:getPhysicsShape(i)
    if i>=0 and i<self:getPhysicsShapeCount() then return self.physicsShapes:get(i) end
end
local shapeKinds={box=1,sphere=2,mesh=3}
function car:addPhysicsShape(name)
    local shape=new('PhysicsShape')
    shape.type=assert(shapeKinds[name],'invalid shape')
    if name=='sphere' then shape.radius=float(0.5)
    else
        shape.extents:set(1)
        if name=='mesh' then shape.physicsShapeScript='Base.XXX' end
    end
    self.physicsShapes:add(shape)
    return shape
end
function car:removePhysicsShape(i) return self.physicsShapes:remove(i) end
function class.PhysicsShape:getTypeString()
    for name,id in pairs(shapeKinds) do if id==self.type then return name end end
    error('unrecognized shape')
end
function class.PhysicsShape:setRadius(v) self.radius=float(math.max(0.05,math.min(5,v))) end
function class.PhysicsShape:setPhysicsShapeScript(id) self.physicsShapeScript=assert(id) end
for _,field in ipairs({'x','y','w','h'}) do
    class.Area['get'..field:upper()]=function(self) return self[field] end
    class.Area['set'..field:upper()]=function(self,n) self[field]=float(n) end
end
function class.Container:getSoundByID(key) return self.soundMap:get(key:id()) end
function class.Part:getModelCount() return self.models and self.models:size() or 0 end
function class.Part:getModel(i) if self.models then return self.models:get(i) end end
function class.Part:getAnimById(id) return (entry(self.anims,id)) end
function class.Part:getModelById(id) return (entry(self.models,id,true)) end
function class.Passenger:getPositionCount() return self.positions:size() end
function class.Passenger:getPosition(i) return self.positions:get(i) end
function class.Passenger:getPositionById(id) return (entry(self.positions,id)) end
function class.Passenger:getSwitchSeatById(id) return (entry(self.switchSeats,id)) end
local function each(list)
    local index=-1
    return function()
        index=index+1
        if index<list:size() then return list:get(index) end
    end
end
local function fields(block)
    local nextRow=each(block.values)
    return function()
        local row=nextRow()
        if row then return trim(row:getKey()),trim(row:getValue()) end
    end
end
local function decimal(s) return (float(assert(tonumber(s),'invalid vehicle number'))) end
local function vector(s,count)
    local nums={}
    for n in s:gmatch('%S+') do
        nums[#nums+1]=decimal(n)
        if #nums==count then return unpack(nums) end
    end
    error('vehicle vector too short')
end
local function optional(s) if not blank(s) then return s end end
local function bool(s) return s:lower()=='true' end
local function split(s,strip,nonblank)
    local values=array()
    for name in (s:gsub(';+$','')..';'):gmatch('([^;]*);') do
        if strip then name=trim(name) end
        if not nonblank or name~='' then values:add(name) end
    end
    return values
end
local function key(name) return name:match('^%d+$') and tonumber(name) or name end
local function dataTable(block,existing)
    local t=type(existing)=='table' and existing or {}
    for k,v in fields(block) do t[key(k)]=optional(v) end
    for child in each(block.children) do t[key(child.type)]=dataTable(child,t[child.type]) end
    return t
end
local types={
    Model={file='s',offset='v',rotate='v',scale='n',attachmentParent='?attachmentNameParent',
           attachmentSelf='?attachmentNameSelf',ignoreVehicleScale='b'},
    Wheel={front='b',model='s',offset='v',radius='n',width='n'},
    Passenger={area='s',door='s',door2='s',hasRoof='b',showPassenger='b'},
    Anim={angle='v',anim='s',animate='b',loop='b',reverse='b',rate='n',offset='v',sound='s'},
    Position={rotate='v',offset='v',area='?'},
    SwitchSeat={anim='s',rate='n',sound='?'},
    Part={area='?',mechanicArea='s',itemType='list',parent='?',mechanicRequireKey='b',repairMechanic='b',
          setAllModelsVisible='b',wheel='s',category='s',durability='n',specificItem='b',hasLightsRear='b'},
    Window={openable='b'},
    Container={capacity='i',conditionAffectsCapacity='b',contentType='s',seat='sseatId',test='sluaTest'},
    Skin={texture='?',textureRust='?',textureMask='?',textureLights='?',textureDamage1Overlay='?',
          textureDamage1Shell='?',textureDamage2Overlay='?',textureDamage2Shell='?',textureShadow='?'}
}
local function assign(kind,obj,block)
    for name,v in fields(block) do
        local k=name
        if kind=='Model' and name:lower()=='ignorevehiclescale' then k='ignoreVehicleScale' end
        local codec=types[kind][k]
        if codec=='n' then obj[k]=decimal(v)
        elseif codec=='v' then obj[k]:set(vector(v,3))
        elseif codec=='b' then obj[k]=bool(v)
        elseif codec=='i' then obj[k]=assert(int(v),'invalid vehicle integer')
        elseif codec=='list' then obj[k]=split(v)
        elseif codec then
            local target=#codec>1 and codec:sub(2) or k
            if codec:sub(1,1)=='?' then obj[target]=optional(v) else obj[target]=v end
        elseif kind=='Container' and k=='soundMap' then
            local label,sound=v:match('^(%S+)%s+(%S+)$')
            if sound then obj.soundMap:put(label,sound) end
        end
    end
    return obj
end
local function named(kind,list,block,id)
    local obj=entry(list,id,kind=='Model')
    if (kind=='Position' or kind=='SwitchSeat') and block:isEmpty() then
        if obj then list:remove(obj) end
        return
    end
    if not obj then obj=new(kind) obj.id=id list:add(obj) end
    if kind=='Area' then
        for k,v in fields(block) do if k=='xywh' then obj.x,obj.y,obj.w,obj.h=vector(v,4) end end
    else assign(kind,obj,block) end
    return obj
end
local function components(kind,item,block)
    for child in each(block.children) do
        local tag=child.type
        if tag=='anim' then
            item.anims=item.anims or array()
            named('Anim',item.anims,child,child.id)
        elseif kind=='Passenger' then
            if tag=='position' then named('Position',item.positions,child,child.id)
            elseif tag=='switchSeat' then named('SwitchSeat',item.switchSeats,child,child.id) end
        elseif tag=='model' then
            item.models=item.models or array()
            named('Model',item.models,child,child.id)
        elseif tag=='window' then item.window=assign('Window',new('Window'),child)
        elseif tag=='door' then item.door=new('Door')
        elseif tag=='container' then item.container=assign('Container',item.container or new('Container'),child)
        elseif tag=='lua' then
            item.luaFunctions=HashMap.new()
            for k,v in fields(child) do item.luaFunctions:put(k,v) end
        elseif tag=='table' then
            item.tables=item.tables or HashMap.new()
            item.tables:put(child.id,dataTable(child,item.tables:get(child.id)))
        end
    end
end
local function shape(self,block)
    if self.physicsShapes:size()>=10 or not shapeKinds[block.id] then return end
    local s=new('PhysicsShape')
    s.type=shapeKinds[block.id]
    for name,v in fields(block) do
        local k=name:lower()
        if k=='extents' or k=='offset' or k=='rotate' then s[k]:set(vector(v,3))
        elseif k=='radius' then s.radius=decimal(v)
        elseif k=='physicsshapescript' then s.physicsShapeScript=optional(v)
        elseif k=='scale' then s.extents:set(decimal(v)) end
    end
    if s.type==1 and math.min(s.extents.x,s.extents.y,s.extents.z)<=0 then return end
    if s.type==2 and s.radius<=0 then return end
    if s.type==3 then
        if not s.physicsShapeScript then return end
        if s.extents.x<=0 then s.extents:set(1) end
    end
    self.physicsShapes:add(s)
end
local function attached(self,block)
    local a=self:getAttachmentById(block.id) or self:addAttachment(ModelAttachment.new(block.id))
    for k,v in fields(block) do
        if k=='bone' then a:setBone(v)
        elseif k=='rotate' then a:getRotate():set(vector(v,3))
        elseif k=='offset' then a:getOffset():set(vector(v,3))
        elseif k=='canAttach' then a:setCanAttach(split(v))
        elseif k=='zoffset' then a:setZOffset(decimal(v))
        elseif k=='updateconstraint' then a:setUpdateConstraint(bool(v)) end
    end
end
-- Only wildcard expansion is needed for part and seat selectors. Match
-- spans literally so a template cannot introduce nested pattern searches.
function car:globMatch(pattern,text)
    local pos,at,star,retry=1,1,nil,0
    while pos<=#text do
        local token=pattern:sub(at,at)
        if token=='*' then star,retry,at=at,pos,at+1
        elseif token==text:sub(pos,pos) then pos,at=pos+1,at+1
        elseif star then retry=retry+1 pos,at=retry,star+1
        else return false end
    end
    return not pattern:sub(at):find('[^*]')
end
local function partOrSeat(self,block)
    local seat=block.type=='passenger'
    local list,kind=seat and self.passengers or self.parts,seat and 'Passenger' or 'Part'
    local id=block.id
    if id and id:find('*',1,true) then
        for item in each(list) do
            if item.id and self:globMatch(id,item.id) then
                assign(kind,item,block)
                components(kind,item,block)
            end
        end
    else components(kind,named(kind,list,block,id),block) end
end
local function duplicate(value,seen)
    if type(value)~='table' then return value end
    if seen[value] then return seen[value] end
    local t={}
    seen[value]=t
    for k,v in pairs(value) do t[k]=duplicate(v,seen) end
    return t
end
local nested={models='Model',anims='Anim',positions='Position',switchSeats='SwitchSeat'}
local sub={door='Door',window='Window',container='Container'}
local function copy(kind,src)
    local dest=new(kind)
    for k,v in pairs(src) do
        if nested[k] then
            local list=array()
            for row in each(v) do list:add(copy(nested[k],row)) end
            dest[k]=list
        elseif sub[k] then dest[k]=copy(sub[k],v)
        elseif k=='offset' or k=='rotate' or k=='extents' or k=='angle' then dest[k]:set(v)
        elseif k=='itemType' then dest[k]=array() dest[k]:addAll(v)
        elseif k=='soundMap' or k=='luaFunctions' or k=='tables' then
            local map=HashMap.new()
            local it=v:keySet():iterator()
            while it:hasNext() do
                local key=it:next()
                map:put(key,duplicate(v:get(key),{}))
            end
            dest[k]=map
        elseif not (kind=='Position' and k=='area' or kind=='PhysicsShape' and k=='physicsShapeScript') then
            dest[k]=v
        end
    end
    return dest
end
for _,kind in ipairs({'Area','Part','Container','Door','Window','Passenger','SwitchSeat','Anim',
                       'Wheel','PhysicsShape','Position','Model'}) do
    class[kind].makeCopy=function(self) return copy(kind,self) end
end
function class.Skin:copyMissingFrom(other)
    for k in pairs(types.Skin) do if k~='texture' and self[k]==nil then self[k]=other[k] end end
end
local sections={area='Areas',part='Parts',passenger='Passengers',wheel='Wheels',physics='Physics'}
for kind,plural in pairs({Area='Areas',Part='Parts',Passenger='Passengers',Wheel='Wheels'}) do
    local field=plural:lower()
    car['copy'..plural..'From']=function(self,src,id)
        local dest=self[field]
        for row in each(src[field]) do
            if id=='*' or row.id==id then
                local _,i=entry(dest,row.id)
                local cloned=copy(kind,row)
                if i<0 then dest:add(cloned) else dest:set(i,cloned) end
                if id~='*' then break end
            end
        end
    end
end
function car:copyPhysicsFrom(other,spec)
    self.physicsShapes:clear()
    for row in each(other.physicsShapes) do self.physicsShapes:add(row:makeCopy()) end
    self._useChassisPhysicsCollision=other:useChassisPhysicsCollision()
end
local sounds={engine=true,engineStart=true,engineTurnOff=true,handBrake=true,ignitionFail=true,
              ignitionFailNoPower=true,backSignal=true}
function car:copySoundFrom(other,spec)
    if spec~='*' then return end
    local it=other.sound.specified:iterator()
    while it:hasNext() do
        local k=it:next()
        if sounds[k] then self.sound[k]=other.sound[k] end
        if k=='backSignal' then self.sound.backSignalEnable=other.sound.backSignalEnable end
        self.sound.specified:add(k)
    end
end
local function inherited(self,token)
    local name,section,id=token:match('^([^/]+)/([^/]+)/([^/]+)$')
    if token:find('/',1,true) and not name then return end
    local ref=manager:getVehicleTemplate(trim(name or token))
    if not ref then return end
    local source=ref:getScript()
    if section then
        local method=sections[trim(section)]
        if method then self['copy'..method..'From'](self,source,trim(id)) end
    else
        for _,kind in ipairs({'Areas','Parts','Passengers','Sound','Wheels','Physics'}) do
            self['copy'..kind..'From'](self,source,'*')
        end
    end
end
local function lightbar(self,block)
    local light=self.lightbar
    for k,v in fields(block) do
        if k=='soundSiren' then
            light.soundSiren0,light.soundSiren1,light.soundSiren2=v..'Yelp',v..'Wall',v..'Alarm'
        elseif k:match('^soundSiren[0-2]$') then light[k]=v
        elseif k=='leftCol' or k=='rightCol' then
            local r,g,b=vector((v:gsub(';',' ')),3)
            self[k=='leftCol' and 'leftSirenCol' or 'rightSirenCol']=ImmutableColor.new(r,g,b)
        end
        light.enable=true
    end
    if not self:getPartById('lightbar') then
        local part=new('Part')
        part.id='lightbar'
        self.parts:add(part)
    end
end
local function sound(t,block)
    for k,v in fields(block) do
        if k=='alarm' or k=='alarmLoop' then
            for name in v:gmatch('%S+') do t[k]:add(name) t.alarmEnable=true end
        elseif sounds[k] or k=='horn' then
            t[k]=optional(v)
            if k=='horn' or k=='backSignal' then t[k..'Enable']=t[k]~=nil end
        end
        t.specified:add(k)
    end
end
local function component(self,block)
    local k,id=block.type,block.id
    if k=='part' or k=='passenger' then partOrSeat(self,block)
    elseif k=='area' then named('Area',self.areas,block,id)
    elseif k=='attachment' then attached(self,block)
    elseif k=='model' then named('Model',self.models,block,id)
    elseif k=='physics' then shape(self,block)
    elseif k=='wheel' then named('Wheel',self.wheels,block,id)
    elseif k=='crawlThroughWheel' then
        local wheel=self:getWheelById(id)
        if wheel then assign('Wheel',wheel,block)
        else
            wheel=assign('Wheel',new('Wheel'),block)
            wheel.id=id
            self.crawlThroughWheels:add(wheel)
        end
    elseif k=='skin' then
        local skin=assign('Skin',new('Skin'),block)
        if skin.texture then self.skins:add(skin) end
    elseif k=='sound' then sound(self.sound,block)
    elseif k=='lightbar' then lightbar(self,block) end
end
local function load(self,text,chain)
    assert(not chain[text],'recursive vehicle template')
    chain[text]=true
    local block=api.scriptParser.parse(text,self:getScriptObjectFullType()).children:get(0)
    self:LoadCommonBlock(block)
    for element in each(block.elements) do
        local row=element:asValue()
        if row then
            local k,v=trim(row:getKey()),trim(row:getValue())
            if not schema.property(self,k,v) then
                if k=='extents' or k=='centerOfMassOffset' or k=='physicsChassisShape' then self[k]:set(vector(v,3))
                elseif k=='extentsOffset' or k=='shadowExtents' or k=='shadowOffset' then
                    self[k]:set(vector(v,2))
                    if k=='shadowExtents' then self.hadShadowOExtents=true end
                    if k=='shadowOffset' then self.hadShadowOffset=true end
                elseif k=='forcedColor' then self.forcedHue,self.forcedSat,self.forcedVal=vector(v,3)
                elseif k=='playerDamageProtection' then self:setPlayerDamageProtection(decimal(v))
                elseif k=='zombieType' or k=='specialKeyRing' then self[k]=split(v,true,k=='specialKeyRing')
                elseif k=='template' then inherited(self,v)
                elseif k=='template!' then
                    local t=manager:getVehicleTemplate(v)
                    if t then load(self,t.body,chain) end
                elseif types.Skin[k] then self.textures[k]=optional(v)
                elseif k:match('^gearRatio[R1-8]$') then self.gearRatio[1+(tonumber(k:sub(-1)) or 0)]=decimal(v) end
            end
        else component(self,element:asBlock()) end
    end
    chain[text]=nil
end
function car:getCrawlThroughWheel(index)
    if index==nil then return self.crawlThroughWheels:size() end
    return self.crawlThroughWheels:get(index)
end
function car:getCrawlOffsets() return self.crawlOffsets end
local function clearances(self)
    local offsets=self.crawlOffsets
    offsets:clear()
    local model=self:getModelOffset()
    local base=model and model.z or 0
    local center=self.centerOfMassOffset.z
    local half=float(self.extents.z/2)
    local width=float(self.extents.z+float(0.3))
    if width<=0 then return end
    local left={}
    for w in each(self.wheels) do
        if w.id and w.id:find('Left',1,true) then left[#left+1]=w end
    end
    local function open(z)
        for _,w in ipairs(left) do
            if math.abs(float(float(base+w.offset.z)-z))<float(float(w.radius+float(0.3))*float(0.99)) then return false end
        end
        return true
    end
    local points={}
    local function add(z)
        if open(z) then
            points[#points+1]=float(float(float(float(half+float(0.15))+z)-center)/width)
        end
    end
    local clearance=float(0.3)
    local function around(w)
        local z=float(base+w.offset.z)
        for i=0,9 do
            local distance=float(i*clearance)
            local front=float(float(float(z+w.radius)+clearance)+distance)
            local back=float(float(float(z-w.radius)-clearance)-distance)
            if float(front+clearance)<=float(center+half) then add(front) end
            if float(back-clearance)>=float(center-half) then add(back) end
        end
    end
    for _,w in ipairs(left) do around(w) end
    for w in each(self.crawlThroughWheels) do if w.id and w.id:find('Left',1,true) then around(w) end end
    table.sort(points)
    local last
    for _,z in ipairs(points) do
        if not last or float(float(z-last)*width)>=float(0.15) then offsets:add(z) last=z end
    end
end
local function geometry(self,scale)
    self.extents:mul(scale)
    self.maxSuspensionTravelCm=float(self.maxSuspensionTravelCm*scale)
    self.suspensionRestLength=float(self.suspensionRestLength*scale)
    self.centerOfMassOffset:mul(scale)
    self.physicsChassisShape:mul(scale)
    if self.hadShadowOExtents then self.shadowExtents:mul(scale)
    else self.shadowExtents:set(self.extents.x,self.extents.z) end
    if self.hadShadowOffset then self.shadowOffset:mul(scale)
    else self.shadowOffset:set(self.centerOfMassOffset.x,self.centerOfMassOffset.z) end
    for m in each(self.models) do m.offset:mul(scale) end
    for a in each(self.attachments) do a:getOffset():mul(scale) end
    for p in each(self.physicsShapes) do
        p.offset:mul(scale)
        if p.type==2 then p.radius=float(p.radius*scale) else p.extents:mul(scale) end
    end
    for w in each(self.wheels) do
        w.radius=float(w.radius*scale)
        w.offset:mul(scale)
    end
    for a in each(self.areas) do
        a.x,a.y,a.w,a.h=float(a.x*scale),float(a.y*scale),float(a.w*scale),float(a.h*scale)
    end
    for rider in each(self.passengers) do
        for pos in each(rider.positions) do pos.offset:mul(scale) end
    end
end
function class.Part:compact()
    for _,name in ipairs({'anims','itemType','luaFunctions','models','tables'}) do
        local list=self[name]
        if list then list:trimToSize() end
    end
end
function car:compact()
    for _,name in ipairs({'areas','crawlOffsets','attachments','physicsShapes','models','parts',
        'passengers','skins','specialKeyRing','wheels'}) do
        local list=self[name]
        if list then list:trimToSize() end
    end
    for part in each(self.parts) do part:compact() end
end
function car:Loaded()
    geometry(self,self:getModelScale())
    for rider in each(self.passengers) do
        for seat in each(rider.switchSeats) do seat.seat=self:getPassengerIndex(seat.id) end
    end
    for part in each(self.parts) do
        local box=part.container
        if box and box.seatId and box.seatId~='' then box.seat=self:getPassengerIndex(box.seatId) end
        if part.specificItem and part.itemType then
            for i=0,part.itemType:size()-1 do part.itemType:set(i,part.itemType:get(i)..self.mechanicType) end
        end
    end
    if not self.sound.alarmEnable and self.sound.hornEnable then
        self.sound.alarmEnable=true
        self.sound.alarm:add(self.sound.horn)
    end
    clearances(self)
    if self.specialKeyRing then
        for i=0,self.specialKeyRing:size()-1 do
            self.specialKeyRing:set(i,manager:resolveItemType(self:getModule(),self.specialKeyRing:get(i)))
        end
    end
    self:compact()
end
function car:setModelScale(scale)
    local model=self:getModel()
    if not model then return end
    assert(model.scale~=0,'cannot rescale zero-length model')
    geometry(self,float(1/model.scale))
    model.scale=float(math.max(0.01,math.min(100,scale)))
    geometry(self,model.scale)
    clearances(self)
end
VehicleScript={PHYSICS_SHAPE_BOX=1,PHYSICS_SHAPE_SPHERE=2,PHYSICS_SHAPE_MESH=3}
function VehicleScript.new()
    local value=api.baseScriptObject(ScriptType.Vehicle,new('VehicleScript'))
    local init=value.InitLoadPP
    function value:InitLoadPP(name)
        init(self,name)
        self.name,self.fileName=name,manager.currentFileName
    end
    value.gearRatioCount=4
    value.gearRatio={float(7.09),float(6.44),float(4.1),float(2.29),float(1.47),1,0,0,0,n=9}
    value.sound,value.lightbar,value.textures=new('Sounds'),new('LightBar'),new('Skin')
    for _,k in ipairs({'wheels','models','parts','passengers','attachments','areas','skins',
                        'crawlThroughWheels','crawlOffsets','physicsShapes'}) do value[k]=array() end
    return value
end
function car:Load(name,text)
    if not api.currentScriptObject then api.prepareDefinition(self,name) end
    load(self,text,{})
    api.registerScript(self)
end
VehicleTemplate={}
function VehicleTemplate.new(mod,name,body)
    local value=api.baseScriptObject(ScriptType.VehicleTemplate)
    value:setModule(mod)
    value:InitLoadPP(name)
    value.name,value.body=name,body
    function value:getScript()
        if self.script then return self.script end
        assert(not self.loading,'recursive vehicle template')
        self.loading=true
        local script=VehicleScript.new()
        script:setModule(self:getModule())
        script:InitLoadPP(self.name)
        load(script,self.body,{})
        self.loading=nil
        self.script=script
        return script
    end
    return value
end
api.registerScriptType(ScriptType.Vehicle,VehicleScript.new)
api.registerScriptType(ScriptType.VehicleTemplate,function(mod,name,tag,body)
    return VehicleTemplate.new(mod,name,body)
end)
function manager:getVehicle(name) return api.findScript(ScriptType.Vehicle,name) end
function manager:getVehicleTemplate(name) return api.findScript(ScriptType.VehicleTemplate,name) end
function manager:getAllVehicleScripts() return api.listScripts(ScriptType.Vehicle) end
function manager:getAllVehicleTemplates() return api.listScripts(ScriptType.VehicleTemplate) end
function module:getVehicle(name) return manager:getVehicle(name) end
function module:getVehicleTemplate(name) return manager:getVehicleTemplate(name) end
function manager:getRandomVehicleScript()
    local choices={}
    for v in each(self:getAllVehicleScripts()) do
        local key=v:getName():lower()
        if not key:find('burnt',1,true) and not key:find('smashed',1,true) then choices[#choices+1]=v end
    end
    if #choices>0 then return choices[1+ZombRand(#choices)] end
end
"#;

const SCALARS: &str = r#"
VehicleScript|fileName|String|~||getFileName|
VehicleScript|name|String|~||getName|
VehicleScript|mass|float|800.0|mass|getMass|
VehicleScript|centerOfMassOffset|Vector3f|0||getCenterOfMassOffset|
VehicleScript|engineForce|float|3000.0|engineForce|getEngineForce|
VehicleScript|engineIdleSpeed|float|750.0|engineIdleSpeed|getEngineIdleSpeed|
VehicleScript|steeringIncrement|float|0.04|steeringIncrement|getSteeringIncrement|
VehicleScript|steeringClamp|float|0.4|steeringClamp||
VehicleScript|steeringClampMax|float|0.9|||
VehicleScript|wheelFriction|float|800.0|wheelFriction|getWheelFriction|
VehicleScript|stoppingMovementForce|float|1.0|stoppingMovementForce||
VehicleScript|animalTrailerSize|float|0|*animalTrailerSize|getAnimalTrailerSize|
VehicleScript|suspensionStiffness|float|20.0|suspensionStiffness|getSuspensionStiffness|
VehicleScript|suspensionDamping|float|2.3|suspensionDamping|getSuspensionDamping|
VehicleScript|suspensionCompression|float|4.4|suspensionCompression|getSuspensionCompression|
VehicleScript|suspensionRestLength|float|0.6|suspensionRestLength|getSuspensionRestLength|
VehicleScript|maxSuspensionTravelCm|float|500.0|maxSuspensionTravelCm|getSuspensionTravel|
VehicleScript|rollInfluence|float|0.1|rollInfluence|getRollInfluence|
VehicleScript|extents|Vector3f|0.75,0.5,2.0||getExtents|
VehicleScript|shadowExtents|Vector2f|0.0,0.0||getShadowExtents|
VehicleScript|shadowOffset|Vector2f|0.0,0.0||getShadowOffset|
VehicleScript|hadShadowOExtents|boolean|false|||
VehicleScript|hadShadowOffset|boolean|false|||
VehicleScript|extentsOffset|Vector2f|0.5,0.5||getExtentsOffset|
VehicleScript|physicsChassisShape|Vector3f|0.0||getPhysicsChassisShape|
VehicleScript|maxSpeed|float|20.0|maxSpeed||
VehicleScript|useChassisPhysicsCollision|boolean|true|useChassisPhysicsCollision|useChassisPhysicsCollision|
VehicleScript|maxSpeedReverse|float|40.0|maxSpeedReverse||
VehicleScript|isSmallVehicle|boolean|true|isSmallVehicle||
VehicleScript|frontEndHealth|int|100|frontEndDurability|getFrontEndHealth|
VehicleScript|rearEndHealth|int|100|rearEndDurability|getRearEndHealth|
VehicleScript|storageCapacity|int|100|storageCapacity|getStorageCapacity|
VehicleScript|engineLoudness|int|100|engineLoudness|getEngineLoudness|
VehicleScript|engineQuality|int|100|engineQuality|getEngineQuality|
VehicleScript|seats|int|2|seats|getSeats|setSeats
VehicleScript|mechanicType|int|0|mechanicType|getMechanicType|setMechanicType
VehicleScript|engineRepairLevel|int|0|engineRepairLevel|getEngineRepairLevel|setEngineRepairLevel
VehicleScript|playerDamageProtection|float|0||getPlayerDamageProtection|setPlayerDamageProtection
VehicleScript|forcedHue|float|-1.0||getForcedHue|setForcedHue
VehicleScript|forcedSat|float|-1.0||getForcedSat|setForcedSat
VehicleScript|forcedVal|float|-1.0||getForcedVal|setForcedVal
VehicleScript|engineRpmType|String|jeep|engineRPMType|getEngineRPMType|setEngineRPMType
VehicleScript|offroadEfficiency|float|1.0|*offRoadEfficiency|getOffroadEfficiency|setOffroadEfficiency
VehicleScript|notKillCrops|boolean|false|notKillCrops|notKillCrops|
VehicleScript|hasLighter|boolean|true|hasLighter|hasLighter|
VehicleScript|carMechanicsOverlay|String|~|carMechanicsOverlay|getCarMechanicsOverlay|setCarMechanicsOverlay
VehicleScript|carModelName|String|~|carModelName|getCarModelName|setCarModelName
VehicleScript|specialLootChance|int|8|specialLootChance|getSpecialLootChance|
VehicleScript|specialKeyRingChance|int|0|specialKeyRingChance||
VehicleScript|neverSpawnKey|boolean|false|neverSpawnKey|neverSpawnKey|
VehicleScript|gearRatioCount|int|0|gearRatioCount|getGearRatioCount|
VehicleScript|hasSiren|boolean|false|hasSiren|getHasSiren|
VehicleScript|textureMaskEnable|boolean|false|textureMaskEnable||
Anim|id|String|~|||
Anim|anim|String|~|||
Anim|rate|float|1.0|||
Anim|animate|boolean|true|||
Anim|loop|boolean|false|||
Anim|reverse|boolean|false|||
Anim|offset|Vector3f|0|||
Anim|angle|Vector3f|0|||
Anim|sound|String|~|||
Area|id|String|~||getId|
Area|x|float|0|||
Area|y|float|0|||
Area|w|float|0|||
Area|h|float|0|||
Container|capacity|int|0|||
Container|seat|int|-1|||
Container|seatId|String|~|||
Container|luaTest|String|~|||
Container|contentType|String|~|||
Container|conditionAffectsCapacity|boolean|false|||
LightBar|enable|boolean|false|||
LightBar|soundSiren0|String||||
LightBar|soundSiren1|String||||
LightBar|soundSiren2|String||||
Model|id|String|~||getId|
Model|file|String|~||getFile|
Model|scale|float|1.0||getScale|
Model|offset|Vector3f|0||getOffset|
Model|rotate|Vector3f|0||getRotate|
Model|attachmentNameParent|String|~||getAttachmentNameParent|
Model|attachmentNameSelf|String|~||getAttachmentNameSelf|
Model|ignoreVehicleScale|boolean|false|||
Part|id|String|Unknown||getId|
Part|parent|String|~|||
Part|area|String|~|||
Part|mechanicArea|String|~||getMechanicArea|
Part|wheel|String|~|||
Part|setAllModelsVisible|boolean|true|||
Part|category|String|~|||
Part|specificItem|boolean|true|||
Part|mechanicRequireKey|boolean|false||isMechanicRequireKey|setMechanicRequireKey
Part|repairMechanic|boolean|false||isRepairMechanic|setRepairMechanic
Part|hasLightsRear|boolean|false|||
Part|durability|float|0||getDurability|
Passenger|id|String|~||getId|
Passenger|hasRoof|boolean|true|||
Passenger|showPassenger|boolean|false|||
Passenger|door|String|~|||
Passenger|door2|String|~|||
Passenger|area|String|~|||
SwitchSeat|id|String|~||getId|
SwitchSeat|seat|int|0|||
SwitchSeat|anim|String|~|||
SwitchSeat|rate|float|1.0|||
SwitchSeat|sound|String|~|||
PhysicsShape|type|int|0|||
PhysicsShape|offset|Vector3f|0||getOffset|
PhysicsShape|rotate|Vector3f|0||getRotate|
PhysicsShape|extents|Vector3f|0||getExtents|
PhysicsShape|radius|float|0||getRadius|
PhysicsShape|physicsShapeScript|String|~||getPhysicsShapeScript|
Position|id|String|~||getId|
Position|offset|Vector3f|0||getOffset|
Position|rotate|Vector3f|0||getRotate|
Position|area|String|~||getArea|
Skin|texture|String|~|||
Skin|textureRust|String|~|||
Skin|textureMask|String|~|||
Skin|textureLights|String|~|||
Skin|textureDamage1Overlay|String|~|||
Skin|textureDamage1Shell|String|~|||
Skin|textureDamage2Overlay|String|~|||
Skin|textureDamage2Shell|String|~|||
Skin|textureShadow|String|~|||
Sounds|alarmEnable|Boolean|false|||
Sounds|hornEnable|boolean|false|||
Sounds|horn|String||||
Sounds|backSignalEnable|boolean|false|||
Sounds|backSignal|String||||
Sounds|engine|String|~|||
Sounds|engineStart|String|~|||
Sounds|engineTurnOff|String|~|||
Sounds|handBrake|String|~|||
Sounds|ignitionFail|String|~|||
Sounds|ignitionFailNoPower|String|~|||
Wheel|id|String|~||getId|
Wheel|model|String|~|||
Wheel|front|boolean|false|||
Wheel|offset|Vector3f|0||getOffset|
Wheel|radius|float|0.5|||
Wheel|width|float|0.4|||
Window|openable|boolean|false|||
"#;
