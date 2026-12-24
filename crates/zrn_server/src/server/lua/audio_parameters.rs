//! Evaluate the script-facing parameter graph without an audio bank. Numeric
//! event handles here are private observations, never device handles.
use super::{Lua,Table,ChunkMode};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let float=lua.create_function(|_,x:f32| Ok(x))?;
    lua.load(MUSIC_EVENTS).set_mode(ChunkMode::Text).call::<()>((api,float.clone()))?;
    lua.load(PARAMETERS).set_mode(ChunkMode::Text).call::<()>((api,LABELS,float))
}

const MUSIC_EVENTS:&str=r#"
local api,float=...
local function class()
    local methods={}
    local mt={__index=methods,__metatable=false}
    return methods,function(t) return setmetatable(t,mt) end
end
local event,newEvent=class()
local status,newStatus=class()
local events,newEvents=class()
local statuses,newStatuses=class()
local function eventEntry(id,intensity,duration)
    return newEvent({id=id,value=float(intensity),duration=duration,elapsed=0})
end
local function statusEntry(id,intensity) return newStatus({id=id,value=float(intensity)}) end
local function eventList() return newEvents({items={},last=-1,value=0}) end
local function statusList(p) return newStatuses({player=p,items={},value=0}) end
MusicIntensityEvent={new=eventEntry}
MusicThreatStatus={new=statusEntry}
MusicIntensityEvents={new=eventList}
MusicThreatStatuses={new=statusList}
local function load(self,rows,threat)
    self.ordered,self.entries={},{}
    for k,row in pairs(rows) do
        if tostring(k):upper()~='VERSION' then
            local id=rawget(row,'id')
            local weight=float(tonumber(rawget(row,'intensity')) or 0)
            if type(id)=='string' and id:find('%S') and (not threat or weight>0) then
                local old=self.entries[id]
                if old then
                    for i,v in ipairs(self.ordered) do
                        if old==v then table.remove(self.ordered,i) break end
                    end
                end
                local v={id=id,intensity=weight}
                if threat then v.override=0/0
                else
                    v.duration=math.modf(tonumber(rawget(row,'duration')) or 0)
                    v.multiple=rawget(row,'multiple')~=false
                end
                self.ordered[#self.ordered+1],self.entries[id]=v,v
            end
        end
    end
end
local intensity,threat={ordered={},entries={}},{ordered={},entries={}}
MusicIntensityConfig={getInstance=function() return intensity end}
MusicThreatConfig={getInstance=function() return threat end}
function intensity:initEvents(t) load(self,t,false) end
function intensity:triggerEvent(id,items)
    local row=self.entries[id]
    if row then return items:addEvent(id,row.intensity,row.duration,row.multiple) end
end
function threat:initStatuses(t) load(self,t,true) end
function threat:getStatusCount() return #self.ordered end
function threat:getStatusIdByIndex(i) return self.ordered[i+1].id end
function threat:getStatusIntensityByIndex(i) return self.ordered[i+1].intensity end
function threat:getStatusIntensity(id)
    local e=self.entries[id]
    return e and e.intensity or 0
end
function threat:setStatusIntensityOverride(id,n)
    local e=self.entries[id]
    if e then e.override=(n<0 or n~=n) and 0/0 or float(math.min(1,n)) end
end
function threat:getStatusIntensityOverride(id)
    local e=self.entries[id]
    if e then return e.override end
    return 0
end
function threat:isStatusIntensityOverridden(id)
    local e=self.entries[id]
    return e~=nil and e.override==e.override
end
function event:getId() return self.id end
status.getId=event.getId
function event:getIntensity() return self.value end
function event:getDuration() return self.duration end
function event:getElapsedTime() return self.elapsed end
function event:setElapsedTime(ms) self.elapsed=ms end
function status:getIntensity()
    if threat:isStatusIntensityOverridden(self.id) then return threat:getStatusIntensityOverride(self.id) end
    return self.value
end
function status:setIntensity(v) self.value=float(v) end
local function find(self,id)
    for _,row in ipairs(self.items) do
        if StringUtils.equalsIgnoreCase(row.id,id) then return row end
    end
end
local function byIndex(self,i) return (assert(self.items[i+1],'invalid music record index')) end
local function count(self) return #self.items end
function events:clear() self.items={} end
statuses.clear=events.clear
events.getEventCount,statuses.getStatusCount=count,count
events.getEventByIndex,statuses.getStatusByIndex=byIndex,byIndex
events.findEventById,statuses.findStatusById=find,find
events.getIntensity,statuses.getIntensity=event.getIntensity,event.getIntensity
function events:addEvent(id,weight,ms,multiple)
    if not multiple then
        local previous=self:findEventById(id)
        if previous then previous:setElapsedTime(0) return previous end
    end
    local e=eventEntry(id,weight,ms)
    self.items[#self.items+1]=e
    return e
end
function events:calculateIntensity()
    local result=50
    for _,v in ipairs(self.items) do result=float(result+v:getIntensity()) end
    return math.min(100,math.max(0,result))
end
function events:update()
    local now=getTimeInMillis()
    local dt=now-self.last
    self.last=now
    local keep=0
    for _,v in ipairs(self.items) do
        if v.duration>0 or v.elapsed<=0 then
            v.elapsed=v.elapsed+dt
            if v.duration<=0 or v.elapsed<v.duration then
                keep=keep+1
                self.items[keep]=v
            end
        end
    end
    for i=#self.items,keep+1,-1 do self.items[i]=nil end
    self.value=self:calculateIntensity()
end
function statuses:setStatus(id,n)
    local e=self:findStatusById(id)
    if e then e:setIntensity(n) return e end
    e=statusEntry(id,n)
    self.items[#self.items+1]=e
    return e
end
function statuses:calculateIntensity()
    local result=0
    for _,v in ipairs(self.items) do
        result=float(result+float(v:getIntensity()*threat:getStatusIntensity(v.id)))
    end
    return result
end
local ranges={'DistantNotMoving','NearbyNotMoving','DistantMoving','NearbyMoving'}
local function ratio(n) return math.max(0,math.min(1,float((n or 0)/100))) end
function statuses:update()
    local p=self.player
    local stats=p:getStats()
    self:setStatus('MoodlePanic',p:getMoodleLevel(MoodleType.PANIC)/4)
    self:setStatus('PlayerHealth',1-p:getHealth())
    self:setStatus('ZombiesVisible',ratio(stats.musicZombiesVisible))
    for _,key in ipairs(ranges) do
        self:setStatus('ZombiesTargeting.'..key,ratio(stats['musicZombiesTargeting'..key]))
    end
    self.value=self:calculateIntensity()
end

function intensity:checkHealthPanel_SeeBite(p)
    local key='HealthPanel_SeeBite'
    if p:getMusicIntensityEventModData(key)~=nil then return end
    local body=p:getBodyDamage()
    if body then
        for i=0,BodyPartType.ToIndex(BodyPartType.MAX)-1 do
            if body:IsBitten(i) then
                p:setMusicIntensityEventModData(key,getGameTime():getWorldAgeHours())
                p:triggerMusicIntensityEvent(key)
                break
            end
        end
    end
end
function intensity:checkHealthPanelVisible(p)
    if api.isPreviewPlayer(p) then self:checkHealthPanel_SeeBite(p) end
end
function intensity:restoreToFullHealth(p)
    if api.isPreviewPlayer(p) and p:hasModData() then p:setMusicIntensityEventModData('HealthPanel_SeeBite',nil) end
end
"#;
const LABELS:&str=r#"
BroadcastGenre|BroadcastGenre|label|getValue|0,1,2,3,4,5,6,7,8,9,10,11
BroadcastVoiceType|BroadcastVoiceType|label|getValue|0,1
CharacterMovementSpeed|MovementType|label||0,1,2,3,4,5
CurrentZone|Zone|label||0,1,2,3,4,5,6,7
DragMaterial|DragMaterial|label||0,1,2,3,4,5,6,7,8,9,10,11,12
EquippedBaggageContainer|ContainerType|label||0,1,2,3,4,5,6
FenceTypeHigh|FenceType|value|getName,getValue,lookup|0:Wood,1:Metal,2:MetalGate
FenceTypeLow|FenceType|value|getName,getValue,lookup|0:Wood,1:Metal,2:Sandbag,3:Gravelbag,4:Barbwire,5:RoadBlock,6:MetalGate
FootstepMaterial|FootstepMaterial|label||0,1,2,3,4,5,6,7,8,9,10,11,12
FootstepMaterial2|FootstepMaterial2|label||0,1,2,3,4,5
MusicActionStyle|State|label||0,1
MusicIntensity|Intensity|label||0,1,2
MusicLibrary|Library|label||0,1,2
MusicState|State|label||0,1,2,3,4
MusicThreat|ThreatLevel|label||0,1,2
MusicWakeState|State|label||0,1,2,3,4
RoomType|RoomType|label||0,1,2,3,4,5,6,7,8,9,10,11,12
ShoeType|ShoeType|label||0,1,2,3,4,5
SinkType|SinkType|value|getName,getValue,lookup|0:Generic,1:Ceramic,2:Metal
TripObstacleType|ObstacleType|value|getValue|0,1,2,3,4,5,6,7,8,9
VehicleHitLocation|HitLocation|label|getValue|0,1,2
VehicleRoadMaterial|Material|label||0,1,2,3,4,5,6,7,8,9
WeatherEvent|Event|value||0,1
ZombieState|State|index||0,1,2,3,4,5,6,7,8,9,10,11,12,13
"#;
const PARAMETERS:&str=r#"
local api,fields,float=...
local codes,names={},{}
local function code(self) return codes[self] end
local function label(self) return names[self] end
local function nested(kind)
    local key='Parameter'..kind
    local t=rawget(_G,key) or {}
    rawset(_G,key,t)
    return t
end
local function register(parent,key,field,access,items)
    local cls=api.enumClass('zombie.audio.parameters.Parameter'..parent..'$'..key)
    nested(parent)[key]=cls
    local members=cls.values()
    local index,lookup=0,{}
    for entry in items:gmatch('[^,]+') do
        local value,name=entry:match('^(%-?%d+):?(.*)$')
        index=index+1
        local obj=members[index]
        codes[obj]=tonumber(value)
        obj[field]=codes[obj]
        if access:find('getValue',1,true) then obj.getValue=code end
        if name~='' then
            names[obj]=name
            lookup[name]=obj
            obj.getName=label
        end
    end
    if access:find('lookup',1,true) then
        function cls.fromString(name,fallback) return lookup[name] or fallback end
    end
end
for parent,key,field,access,items in fields:gmatch('(%w+)|(%w+)|(%w+)|([%w,]*)|([^\n\r]+)') do
    register(parent,key,field,access,items)
end

local base={}
local function parameter(name,t)
    t.name,t.current,t.events=name,0/0,{}
    return setmetatable(t,{__index=base,__metatable=false})
end
function base:getName() return self.name end
function base:getParameterDescription() return self.description end
function base:getParameterID()
    local d=self:getParameterDescription()
    if d then return d.id end
end
function base:getCurrentValue() return self.current end
function base:setCurrentValue(n)
    for _,event in ipairs(self.events) do event.value=n end
end
function base:startEventInstance(handle)
    self.events[#self.events+1]={id=handle,value=self.current}
end
function base:stopEventInstance(handle)
    for i,e in ipairs(self.events) do
        if e.id==handle then table.remove(self.events,i) return end
    end
end
function base:update()
    local value=float(self:calculateCurrentValue())
    if value~=self.current then
        self.current=value
        self:setCurrentValue(value)
    end
end
local function neutral() return 0 end
FMODLocalParameter={new=function(name) return parameter(name,{calculateCurrentValue=neutral}) end}
local list={}
FMODParameterList={new=function()
    return setmetatable({parameterArray={},parameterList=ArrayList.new()},{__index=list,__metatable=false})
end}
function list:add(p)
    self.parameterList:add(p)
    local desc=p:getParameterDescription()
    if desc then
        local i=desc.globalIndex
        assert(i>=0 and i<128 and i%1==0,'invalid global audio parameter index')
        self.parameterArray[i]=p
    end
end
function list:get(desc) if desc then return self.parameterArray[desc.globalIndex] end end
function list:update()
    for i=0,self.parameterList:size()-1 do self.parameterList:get(i):update() end
end

local function bind(kind,read,initialize,name)
    local cls=nested(kind)
    function cls.new(owner)
        local t=parameter(name or kind,{source=owner,calculateCurrentValue=read})
        if initialize then initialize(t,owner) end
        return t
    end
end
local function selectLabel(t) return codes[t.selected] end
local function choice(kind,key,default,method)
    local options=nested(kind)[key]
    bind(kind,selectLabel,function(t)
        t.selected=options[default]
        t[method]=function(self,v)
            if kind=='EquippedBaggageContainer' and type(v)=='string' then v=options[v] end
            if codes[v]~=nil and v:getClass()==options then self.selected=v end
        end
    end)
end
choice('BroadcastGenre','BroadcastGenre','Generic','setValue')
choice('BroadcastVoiceType','BroadcastVoiceType','Male','setValue')
choice('CharacterMovementSpeed','MovementType','Walk','setMovementType')
choice('EquippedBaggageContainer','ContainerType','None','setContainerType')
choice('VehicleHitLocation','HitLocation','Front','setLocation')
choice('MusicState','State','MainMenu','setState')
for _,kind in ipairs({'FenceTypeHigh','FenceTypeLow','TripObstacleType','SinkType'}) do bind(kind,neutral) end
bind('WeatherEvent',function(t) return codes[t.event] end,function(t) t.event=ParameterWeatherEvent.Event.None end)
bind('FireSize',function(t) return t.size end,function(t)
    t.size=0
    function t:setSize(n) self.size=math.modf(n) end
end)
bind('ZombieState',function(t)
    local state=ParameterZombieState.State
    if t.source.target==nil and t.state==state.SearchTarget then t:setState(state.Idle)
    elseif t.source.target~=nil and t.state==state.Idle then t:setState(state.SearchTarget) end
    return codes[t.state]
end,function(t)
    t.state=ParameterZombieState.State.Idle
    function t:setState(s) if self.state~=s then self.state=s end end
    function t:isState(s) return self.state==s end
end)
local function forward(kind,method,boolean)
    bind(kind,function(t)
        local value=t.source[method](t.source)
        if boolean then return value and 1 or 0 end
        return value
    end)
end
forward('DeviceVolume','getDeviceVolume')
forward('CharacterVoiceType','getVoiceType')
forward('CharacterVoicePitch','getVoicePitch')
forward('CharacterMoving','isPlayerMoving',true)
forward('LocalPlayer','isLocalPlayer',true)
forward('Elevation','getZ')
bind('PlayerHealth',function(t) return math.max(0,math.min(1,float(t.source:getHealth()/100))) end)
bind('Deaf',function(t) return t.source:hasTrait(CharacterTrait.DEAF) and 1 or 0 end)
bind('Exercising',function(t)
    return t.source:isCurrentState(FitnessState.instance()) and t.source:getVariableBoolean('ExerciseStarted') and 1 or 0
end)
bind('IsStashTile',function(t) return t:isCharacterOnStashTile() and 1 or 0 end,function(t)
    function t:isCharacterOnStashTile()
        local square=self.source:getCurrentSquare()
        return square~=nil and square:getHiddenStash()~=nil
    end
end)
local function ground(actor,options)
    local listener
    for i=0,getNumActivePlayers()-1 do
        local player=getSpecificPlayer(i)
        if player and not player:hasTrait(CharacterTrait.DEAF) then
            if listener then listener=nil break end
            listener=player
        end
    end
    if listener and listener~=actor and listener:getCell()==actor:getCell()
        and math.floor(listener:getZ())<math.floor(actor:getZ()) then return options.Upstairs end
    local square=actor:getCurrentSquare()
    if not square then return options.Concrete end
    local cell=square:getCell()
    if cell and cell.gridSquareIsSnow and cell:gridSquareIsSnow(square:getX(),square:getY(),square:getZ()) then
        return options.Snow
    end
    local objects,material,stairs=square:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        local props=obj.getProperties and obj:getProperties()
        if props and not obj.getItem then
            if obj.isStairsObject and obj:isStairsObject() then stairs=true end
            local tag=props:get('FootstepMaterial')
            if tag then material=tag end
        end
    end
    local token=material and options[material]
    if codes[token] then return token end
    return stairs and options.Wood or options.Concrete
end
for _,name in ipairs({'FootstepMaterial','DragMaterial'}) do
    local options=nested(name)[name]
    bind(name,function(t)
        if name=='DragMaterial' and not (t.source.isDraggingCorpse and t.source:isDraggingCorpse()) then
            return codes[options.Concrete]
        end
        return codes[t:getMaterial()]
    end,function(t)
        function t:getMaterial() return ground(self.source,options) end
    end)
end
bind('FootstepMaterial2',function(t) return codes[t:getMaterial()] end,function(t)
    function t:getMaterial()
        local options=ParameterFootstepMaterial2.FootstepMaterial2
        local square=self.source:getCurrentSquare()
        if not square then return options.None end
        if square:getBrokenGlass() then return options.BrokenGlass end
        local objects=square:getObjects()
        for i=0,objects:size()-1 do
            local obj=objects:get(i)
            local sprite=obj.getSprite and obj:getSprite()
            local tiles=sprite and sprite.tilesetName
            if tiles=='d_trash_1' or tiles=='trash_01' then return options.Garbage end
            if tiles=='d_floorleaves_1' then return options.Leaves end
        end
        local water=square.getPuddlesInGround and square:getPuddlesInGround()
        if not water then return options.None end
        if water>0.5 then return options.PuddleDeep end
        return water>float(0.1) and options.PuddleShallow or options.None
    end
end)
nested('OverlapFoliageType').FoliageType=api.enumClass('zombie.audio.parameters.ParameterOverlapFoliageType$FoliageType')
bind('OverlapFoliageType',function(t) return t:getFoliageType():ordinal() end,function(t)
    function t:getFoliageType()
        local options=ParameterOverlapFoliageType.FoliageType
        local square=self.source:getCurrentSquare()
        if not square or self.source.isInvisible and self.source:isInvisible() then return options.None end
        return (square:HasTree() or square:hasBush()) and options.Bush or options.None
    end
end)
bind('ShoeType',function(t)
    if not t.shoeType then t.shoeType=t:getShoeType() end
    return codes[t.shoeType]
end,function(t)
    local options=ParameterShoeType.ShoeType
    function t:setShoeType(kind)
        if not kind or codes[kind] and kind:getClass()==options then self.shoeType=kind end
    end
    function t:getShoeType()
        local visuals=ItemVisuals.new()
        self.source:getItemVisuals(visuals)
        for i=0,visuals:size()-1 do
            local item=visuals:get(i):getScriptItem()
            if item and item:isBodyLocation(ItemBodyLocation.SHOES) then
                local type=item:getName()
                if type:find('Boots',1,true) or type:find('Wellies',1,true) then return options.Boots end
                if type:find('FlipFlop',1,true) then return options.FlipFlops end
                if type:find('Slippers',1,true) then return options.Slippers end
                return type:find('Trainer',1,true) and options.Sneakers or options.Shoes
            end
        end
        return options.Barefoot
    end
end)
do
    local moodles,moodle={},{}
    local group,entry={__index=moodles,__metatable=false},{__index=moodle,__metatable=false}
    ParameterMoodles=moodles
    moodles.ParameterMoodle=moodle
    function moodle.new(name,kind)
        return setmetatable({parameterName=name,moodleType=kind,currentValue=0/0},entry)
    end
    function moodle:calculateCurrentValue(actor)
        if actor:isDead() then return 0 end
        return float(actor:getMoodles():getMoodleLevel(self.moodleType)/4)
    end
    function moodle:setCurrentValue(emitter,event,n)
        if n==self.currentValue then return end
        self.currentValue=n
        if self.parameterDescription then emitter:setParameterValue(event,self.parameterDescription,n) end
    end
    function moodle:reset() self.currentValue=0/0 end
    function moodles:addMoodle(name,kind)
        self.moodles:add(moodle.new('Moodle'..name,kind))
    end
    function moodles.new(actor)
        local obj=setmetatable({character=actor,moodles=ArrayList.new()},group)
        obj:addMoodle('Bleeding',MoodleType.BLEEDING)
        obj:addMoodle('Bored',MoodleType.BORED)
        obj:addMoodle('Drunk',MoodleType.DRUNK)
        obj:addMoodle('Endurance',MoodleType.ENDURANCE)
        obj:addMoodle('FoodEaten',MoodleType.FOOD_EATEN)
        obj:addMoodle('HasACold',MoodleType.HAS_A_COLD)
        obj:addMoodle('HeavyLoad',MoodleType.HEAVY_LOAD)
        obj:addMoodle('Hungry',MoodleType.HUNGRY)
        obj:addMoodle('Hyperthermia',MoodleType.HYPERTHERMIA)
        obj:addMoodle('Hypothermia',MoodleType.HYPOTHERMIA)
        obj:addMoodle('Injured',MoodleType.INJURED)
        obj:addMoodle('Pain',MoodleType.PAIN)
        obj:addMoodle('Panic',MoodleType.PANIC)
        obj:addMoodle('Sick',MoodleType.SICK)
        obj:addMoodle('Stress',MoodleType.STRESS)
        obj:addMoodle('Thirst',MoodleType.THIRST)
        obj:addMoodle('Tired',MoodleType.TIRED)
        obj:addMoodle('Unhappy',MoodleType.UNHAPPY)
        obj:addMoodle('Wet',MoodleType.WET)
        obj:addMoodle('Windchill',MoodleType.WINDCHILL)
        return obj
    end
    function moodles:update(event)
        local actor=self.character
        if event==0 or not actor:getMoodles() then return end
        for i=0,self.moodles:size()-1 do
            local p=self.moodles:get(i)
            p:setCurrentValue(actor:getEmitter(),event,math.max(0,math.min(1,p:calculateCurrentValue(actor))))
        end
    end
    function moodles:reset()
        for i=0,self.moodles:size()-1 do self.moodles:get(i):reset() end
    end
end
bind('CharacterOnFire',function(t) return t.source:isOnFire() and 1 or 0 end)
bind('PlayerDistance',function(t)
    local z=t.source
    local target=z:getTarget()
    return target and math.ceil(z:DistToProper(target)) or 1000
end)
bind('CharacterInside',function(t)
    local c=t.source
    if c.getVehicle and c:getVehicle() then return 2 end
    return c:getCurrentBuilding() and 1 or 0
end)
local far=3.4028234663852886e38
local listener={}
FMODParameterUtils=listener
function listener.getFirstListener()
    local best
    for i=0,getNumActivePlayers()-1 do
        local p=getSpecificPlayer(i)
        if p and (not best or best:isDead() and p:isAlive()
            or best:hasTrait(CharacterTrait.DEAF) and not p:hasTrait(CharacterTrait.DEAF)) then best=p end
    end
    return best
end
local function distance(p,x,y,z)
    local dx,dy,dz=float(p:getX()-x),float(p:getY()-y),float(float(p:getZ()*3)-float(z*3))
    return float(float(float(dx*dx)+float(dy*dy))+float(dz*dz))
end
function listener.getClosestListener(x,y,z)
    local best,d=nil,far
    local count=getNumActivePlayers()
    for i=0,count-1 do
        local p=getSpecificPlayer(i)
        if p and p:getCurrentSquare() and not p:hasTrait(CharacterTrait.DEAF) then
            if count==1 then return p end
            local weight=p:getHearDistanceModifier()
            local score=float(distance(p,x,y,z)*float(weight*weight))
            if score<d then best,d=p,score end
        end
    end
    return best
end
function listener.getClosestListenerDistanceSquared(x,y,z)
    local p=listener.getClosestListener(x,y,z)
    return p and distance(p,x,y,z) or far
end
do
    local floor,first=math.floor,listener.getFirstListener
    local function listenerGrid(p)
        local square=p:getCurrentSquare()
        return square and api.squareGrid(square) or not api.scratchCell(p:getCell()) and api.metaGrid or nil
    end
    bind('ActionProgressPercent',function(t)
        local list=t.source:getCharacterActions()
        local action=not list:isEmpty() and list:get(0)
        if not action or not action.started or action.maxTime==0 then return t:checkWasAction() end
        if action:finished() then return 100 end
        t.wasAction=action.delta>0
        return float(action.delta*100)
    end,function(t)
        t.wasAction=false
        function t:checkWasAction()
            local value=self.wasAction and 100 or 0
            self.wasAction=false
            return value
        end
    end)
    bind('HardOfHearing',function(t)
        local p=t:choosePlayer()
        return p and p:hasTrait(CharacterTrait.HARD_OF_HEARING) and 1 or 0
    end,function(t)
        t.playerIndex=-1
        function t:choosePlayer()
            if self.playerIndex~=-1 then
                local p=getSpecificPlayer(self.playerIndex)
                if p then return p end
                self.playerIndex=-1
            end
            for i=0,getNumActivePlayers()-1 do
                local p=getSpecificPlayer(i)
                if p then self.playerIndex=i return p end
            end
        end
    end)
    bind('MoodlePanic',function()
        local p=first()
        return p and p:getMoodles():getMoodleLevel(MoodleType.PANIC)/4 or 0
    end)
    for _,key in ipairs({'ClosestWallDistance','ClosestExteriorWallDistance'}) do
        local exterior=key=='ClosestExteriorWallDistance'
        bind(key,function()
            local p=first()
            return p and NearestWalls.ClosestWallDistance(p:getCurrentSquare(),exterior) or 127
        end)
    end
    bind('RoomSize',function()
        local p=first()
        if not p then return 0 end
        local room=p:getCurrentRoomDef()
        if room then return room:getArea() end
        local square=p:getCurrentSquare()
        return square and square:isInARoom() and square:getRoomSize() or 0
    end)
    bind('Occlusion',function(t)
        local n=1
        for i=0,3 do n=math.min(n,t:calculateValueForPlayer(i)) end
        t.currentValue=n
        return floor(n*1000)/1000
    end,function(t)
        function t:resetToDefault() self.currentValue=0/0 end
        t:resetToDefault()
        function t:calculateValueForPlayer(index)
            local p=getSpecificPlayer(index)
            if not p then return 1 end
            local own,cell,source=p:getCurrentSquare(),p:getCell(),self.source
            local sound=cell and cell:getGridSquare(floor(source.x),floor(source.y),floor(source.z))
            return own and sound and not sound:isCouldSee(index) and 1 or 0
        end
    end)
    local zone=nested('CurrentZone').Zone
    local aliases={DeepForest=zone.DeepForest,Farm=zone.Farm,Forest=zone.Forest,Nav=zone.Nav,
        TownZone=zone.Town,TrailerPark=zone.TrailerPark,Vegitation=zone.Vegetation}
    bind('CurrentZone',function(t)
        local sq=t.source:getSquare()
        if not sq then t.zone=zone.None return t.zone.label end
        local current=sq:getZone()
        if current~=t.metaZone then
            t.metaZone=current
            local name=current and current:getType()
            t.zone=aliases[name] or name and name:sub(-6)=='Forest' and zone.Forest or zone.None
        end
        return t.zone.label
    end,function(t) t.zone=zone.None end)
    local function zoneDistance(t)
        local p=first()
        if not p then return 40 end
        local grid=listenerGrid(p)
        t.zones:clear()
        if not grid then return 40 end
        local x,y=p:getX(),p:getY()
        local wanted=t.zoneName:lower()
        grid:getZonesIntersecting(floor(x)-40,floor(y)-40,0,80,80,t.zones)
        local best=1600
        for i=0,t.zones:size()-1 do
            local area=t.zones:get(i)
            local kind=area:getType()
            if kind and (wanted==kind:lower() or wanted=='forest' and kind:lower()~='deepforest'
                and kind:sub(-6)=='Forest') then
                if area:contains(floor(x),floor(y),0) then return 0 end
                local dx=math.max(math.abs(x-(area.x+area.w/2))-area.w/2,0)
                local dy=math.max(math.abs(y-(area.y+area.h/2))-area.h/2,0)
                best=math.min(best,float(float(dx*dx)+float(dy*dy)))
            end
        end
        return floor(float(math.sqrt(best)))
    end
    local zones=nested('Zone')
    function zones.new(name,key)
        return parameter(name,{zoneName=key,zones=ArrayList.new(),calculateCurrentValue=zoneDistance})
    end
    bind('ZoneWaterSide',function(t)
        local p=first()
        if not p then return 40 end
        local x,y=floor(p:getX()),floor(p:getY())
        if x~=t.playerX or y~=t.playerY then
            t.playerX,t.playerY=x,y
            local n=t:calculate(p)
            t.distance=n<40 and math.max(0,n-4) or 40
        end
        return t.distance
    end,function(t)
        t.playerX,t.playerY,t.distance=-1,-1,40
        function t:calculate(p)
            local cell=p:getCell()
            local map=cell and cell.getChunkMap and cell:getChunkMap(0)
            if not map then return 40 end
            local best=1600
            for y=0,IsoChunkMap.chunkGridWidth-1 do
                for x=0,IsoChunkMap.chunkGridWidth-1 do
                    local ch=map:getChunk(x,y)
                    if ch and ch:getNumberOfWaterTiles()==64 then
                        local dx,dy=p:getX()-(ch.wx*8+4),p:getY()-(ch.wy*8+4)
                        best=math.min(best,float(float(dx*dx)+float(dy*dy)))
                    end
                end
            end
            return floor(float(math.sqrt(best)))
        end
    end)
    local extended=api.enumClass('zombie.audio.parameters.ParameterRoomTypeEx$RoomType')
    nested('RoomTypeEx').RoomType=extended
    extended.lowercaseMap={}
    for i,entry in ipairs(extended.values()) do
        entry.label=i-1
        extended.lowercaseMap[entry:name():lower()]=entry
    end
    for _,key in ipairs({'RoomType','RoomTypeEx'}) do
        local cls=nested(key)
        local kind=cls.RoomType
        local ex=kind==extended
        local values=kind.values()
        local function readTone(tone)
            if ex then return kind.lowercaseMap[(tone.enumValue or ''):lower()] or kind.Generic end
            return kind.valueOf(tone.enumValue)
        end
        local function lookup(grid,room,building,cx,cy)
            local meta=grid and grid:getCellData(cx,cy)
            local tones=meta and meta.roomTones
            if not tones then return end
            local best
            for i=0,tones:size()-1 do
                local tone=tones:get(i)
                local other=grid:getRoomAt(tone.x,tone.y,tone.z)
                if other then
                    if room==other then return readTone(tone) end
                    if tone.entireBuilding and other:getBuilding()==building
                        and (not ex or not best or room.level<best.z and room.level>=tone.z) then best=tone end
                end
            end
            if best then return readTone(best) end
        end
        function cls.setRoomType(index) cls.roomType=values[index+1] end
        bind(key,function(t) return t:getRoomType().label end,function(t)
            cls.instance=t
            function t:getRoomType(room,cx,cy)
                local p=first()
                if ex and cx~=nil then
                    if not room then return end
                    local grid
                    if p then grid=listenerGrid(p) else grid=api.metaGrid end
                    return lookup(grid,room,room:getBuilding(),cx,cy)
                end
                if cls.roomType then return cls.roomType end
                local building=p and p:getCurrentBuildingDef()
                if not building then return kind.Generic end
                if not ex and p:getCurrentSquare():getZ()<0 then
                    return building:getW()>48 and building:getH()>48 and kind.Bunker or kind.Basement
                end
                local grid=listenerGrid(p)
                room=p:getCurrentRoomDef()
                cx,cy=floor(p:getX()/256),floor(p:getY()/256)
                if not ex then return lookup(grid,room,building,cx,cy) or kind.Generic end
                if room then
                    for dy=-1,1 do
                        for dx=-1,1 do
                            local found=lookup(grid,room,room:getBuilding(),cx+dx,cy+dy)
                            if found then return found end
                        end
                    end
                end
                return kind.Generic
            end
        end)
    end
end
do
    local data,wall={FMODAmbientWall={}},{x1=0,y1=0,x2=0,y2=0}
    FMODAmbientWallLevelData=data
    local wallMeta={__index=wall,__metatable=false}
    local levelMeta={__index=data,__metatable=false}
    local freeWalls,freeLevels={},{}
    function data.FMODAmbientWall.new() return setmetatable({},wallMeta) end
    function wall:isHorizontal() return self.y1==self.y2 end
    function data.new()
        return setmetatable({walls=ArrayList.new(),dirty=true},levelMeta)
    end
    function data.alloc()
        local d=table.remove(freeLevels) or data.new()
        d.pooled=false
        return d
    end
    function data:init(level)
        if self.pooled then return end
        self.chunkLevel=level
        return self
    end
    local function clearWalls(d)
        for i=0,d.walls:size()-1 do
            local w=d.walls:get(i)
            w.owner=nil
            if #freeWalls<2048 then freeWalls[#freeWalls+1]=w end
        end
        d.walls:clear()
    end
    function data:onReleased()
        clearWalls(self)
        self.dirty,self.chunkLevel=true,nil
    end
    function data:release()
        if self.pooled then return end
        self:onReleased()
        self.pooled=true
        if #freeLevels<256 then freeLevels[#freeLevels+1]=self end
    end
    local function roomBelow(s)
        local cell=s:getCell()
        for z=s:getZ()-1,0,-1 do
            local below=cell and cell:getGridSquare(s:getX(),s:getY(),z)
            if below and below:getRoom() then return true end
        end
        return false
    end
    function data.isOutside(s)
        if not s or s:getRoom() then return false end
        return not s.haveRoof or s.associatedBuilding~=nil and not roomBelow(s)
    end
    function data.isDoorBlocked(obj)
        return obj~=nil and (instanceof(obj,'IsoDoor') or instanceof(obj,'IsoThumpable')) and not obj:IsOpen()
    end
    function data.isWindowBlocked(obj)
        if not obj then return false end
        if not obj:IsOpen() and not obj:isDestroyed() then return true end
        local a,b=obj:getBarricadeOnSameSquare(),obj:getBarricadeOnOppositeSquare()
        return a~=nil and (a:isMetal() or a:getNumPlanks()==4) or b~=nil and (b:isMetal() or b:getNumPlanks()==4)
    end
    local function passes(s,north,rattle)
        if not s then return false end
        local f,axis=IsoFlagType,GridSquareEdgeFacingDirection
        local props=s:getProperties()
        if props:has(north and f.WallN or f.WallW) then
            local v=s:getWall(north)
            if v then
                local flags=v:getProperties()
                return flags:has(north and f.HoppableN or f.HoppableW) or flags:has(f.SpearOnlyAttackThrough)
            end
        end
        if props:has(f.WallNW) then return false end
        if not rattle then
            local edge=north and axis.NORTH_SOUTH or axis.EAST_WEST
            if s:has(north and f.doorN or f.doorW) and data.isDoorBlocked(s:getDoor(edge)) then return false end
            if s:has(north and f.WindowN or f.WindowW) and data.isWindowBlocked(s:getWindow(edge)) then return false end
        end
        return true
    end
    function data.passesSoundNorth(s,rattle) return passes(s,true,rattle) end
    function data.passesSoundWest(s,rattle) return passes(s,false,rattle) end
    function data:shouldAddNorth(s)
        local other=s and s:getAdjacentSquare(IsoDirections.N)
        return other~=nil and data.isOutside(s)~=data.isOutside(other) and passes(s,true,true)
    end
    function data:shouldAddWest(s)
        local other=s and s:getAdjacentSquare(IsoDirections.W)
        return other~=nil and data.isOutside(s)~=data.isOutside(other) and passes(s,false,true)
    end
    function data:recreate()
        clearWalls(self)
        local level=self.chunkLevel
        local ch=level and level:getChunk()
        local squares=ch and ch:getSquaresForLevel(level:getLevel())
        if not squares or ch:getLevelData(level:getLevel())~=level then return end
        for axis=1,2 do
            local check=axis==1 and data.shouldAddNorth or data.shouldAddWest
            for row=0,7 do
                local segment
                for offset=0,8 do
                    local x=axis==1 and offset or row
                    local y=axis==1 and row or offset
                    local s=offset<8 and squares[1+x+y*8] or nil
                    if check(self,s) then
                        if not segment then
                            segment=table.remove(freeWalls) or data.FMODAmbientWall.new()
                            segment.owner,segment.x1,segment.y1=self,s:getX(),s:getY()
                        end
                    elseif segment then
                        segment.x2,segment.y2=ch.wx*8+x,ch.wy*8+y
                        self.walls:add(segment)
                        segment=nil
                    end
                end
            end
        end
    end
    function data:checkDirty()
        if self.dirty and not self.pooled then self.dirty=false self:recreate() end
    end

    local inside,fill=nested('Inside'),{}
    inside.FloodFill=fill
    local current
    local function activeFill()
        if not current then current=fill.new() end
        return current
    end
    function fill.new()
        return setmetatable({visited=BooleanGrid.new(16,16),outsideAdjacent=BooleanGrid.new(16,16),
            stack={},choices=ArrayList.new()},{__index=fill,__metatable=false})
    end
    function fill:reset()
        self.stack={}
        self.choices:clear()
        self.visited:clear()
        self.outsideAdjacent:clear()
        self.start,self.chunkMap=nil,nil
    end
    function fill:gridX(x) return x-self.start:getX()+8 end
    function fill:gridY(y) return y-self.start:getY()+8 end
    function fill:isOutsideAdjacent(x,y)
        return self.start~=nil and self.outsideAdjacent:getValue(self:gridX(x),self:gridY(y))
    end
    function fill:push(x,y)
        local s=self.chunkMap:getGridSquare(x,y,self.start:getZ())
        if s then self.stack[#self.stack+1]=s end
    end
    function fill:pop() return table.remove(self.stack) end
    function fill:shouldVisit(x,y,tx,ty,dir)
        local i,j=self:gridX(tx),self:gridY(ty)
        if i<0 or i>=16 or j<0 or j>=16 or self.visited:getValue(i,j) then return false end
        local to=self.chunkMap:getGridSquare(tx,ty,self.start:getZ())
        if not to then return false end
        if data.isOutside(to) then
            self.outsideAdjacent:setValue(self:gridX(x),self:gridY(y),true)
            return false
        end
        local d=IsoDirections
        if dir==d.S then return passes(to,true,false) end
        if dir==d.E then return passes(to,false,false) end
        assert(dir==d.N or dir==d.W,'expected a cardinal sound direction')
        return passes(self.chunkMap:getGridSquare(x,y,self.start:getZ()),dir==d.N,false)
    end
    local function traceSpan(f,x,y,dx,dir,span)
        if not f:shouldVisit(x,y,x+dx,y,dir) then return false end
        if not span or not f:shouldVisit(x+dx,y,x+dx,y-1,IsoDirections.N) then f:push(x+dx,y) end
        return true
    end
    function fill:calculate(index,start)
        local cell=start:getCell()
        local map=cell and cell.getChunkMap and cell:getChunkMap(index)
        if not map or map:getGridSquare(start:getX(),start:getY(),start:getZ())~=start then self:reset() return end
        if self.start~=start then self:reset() end
        self.start,self.chunkMap=start,map
        self:push(start:getX(),start:getY())
        local d=IsoDirections
        while #self.stack>0 do
            local square=self:pop()
            local x,y=square:getX(),square:getY()
            while self:shouldVisit(x,y,x,y-1,d.N) do y=y-1 end
            local left,right=false,false
            repeat
                self.visited:setValue(self:gridX(x),self:gridY(y),true)
                local s=map:getGridSquare(x,y,start:getZ())
                if s then self.choices:add(s) end
                left=traceSpan(self,x,y,-1,d.W,left)
                right=traceSpan(self,x,y,1,d.E,right)
                y=y+1
            until not self:shouldVisit(x,y-1,x,y,d.S)
        end
    end
    function inside.calculateFloodFill()
        local f=activeFill()
        local p=listener.getFirstListener()
        local s=p and p:getCurrentSquare()
        if s and AmbientStreamManager.instance:isParameterInsideTrue() then f:calculate(p:getIndex(),s)
        else f:reset() end
    end
    function inside.isAdjacentToReachableSquare(s,north)
        local f=activeFill()
        if not f.start or f.start:getCell()~=s:getCell() then return false end
        local x,y=s:getX(),s:getY()
        return f:isOutsideAdjacent(x,y) or f:isOutsideAdjacent(north and x or x-1,north and y-1 or y)
    end
    local function insideFraction(_,index,s)
        if not s or data.isOutside(s) then return 0 end
        local f=activeFill()
        f:reset()
        f:calculate(index,s)
        local edges,open=0,0
        local d=IsoDirections
        for i=0,f.choices:size()-1 do
            local q=f.choices:get(i)
            if f:isOutsideAdjacent(q:getX(),q:getY()) then
                edges=edges+1
                local south,east=q:getAdjacentSquare(d.S),q:getAdjacentSquare(d.E)
                if data.isOutside(q:getAdjacentSquare(d.N)) and passes(q,true,false)
                    or data.isOutside(south) and passes(south,true,false)
                    or data.isOutside(q:getAdjacentSquare(d.W)) and passes(q,false,false)
                    or data.isOutside(east) and passes(east,false,false) then open=open+1 end
            end
        end
        return edges==0 and 1 or float(1-float(open/edges))
    end
    bind('Inside',function(t)
        local p=listener.getFirstListener()
        local s=p and p:getCurrentSquare()
        if not s then return 0 end
        if s:isInARoom() or s.haveRoof and roomBelow(s) then return t:calculateInsideFraction(p:getIndex(),s) end
        return p:getVehicle() and -1 or 0
    end,function(t) t.calculateInsideFraction=insideFraction end)
end
do
    local candidate,slot,manager={},{},{}
    local mt={__index=candidate,__metatable=false}
    local slotMeta={__index=slot,__metatable=false}
    local pool,rulePools={},{}
    local function borrow(name)
        local list=rulePools[name]
        return list and table.remove(list) or ObjectAmbientEmitters[name].new()
    end
    function candidate:release()
        if self.logic then
            local list=rulePools[self.kind] or {}
            rulePools[self.kind]=list
            self.logic.object,self.logic.square=nil,nil
            if #list<128 then list[#list+1]=self.logic end
        end
        self.object,self.logic,self.kind=nil,nil,nil
    end
    local function recycle(v)
        if not v then return end
        v:release()
        v.square=nil
        if #pool<512 then pool[#pool+1]=v end
    end
    function candidate:setObjectAndLogic(s)
        self:release()
        self.square=s
        local edge=self.north and GridSquareEdgeFacingDirection.NORTH_SOUTH or GridSquareEdgeFacingDirection.EAST_WEST
        self.object=s:getDoor(edge)
        if self.object then self.kind='DoorLogic'
        else
            self.object=s:getWindow(edge)
            self.kind=self.object and 'WindowLogic' or 'OpenWallLogic'
        end
        self.logic=borrow(self.kind)
        if self.object then self.logic:init(self.object) else self.logic:init(s,self.north) end
    end
    function candidate:getEmitterPosition(vec)
        local obj=self.object
        if obj and (instanceof(obj,'IsoDoor') or instanceof(obj,'IsoWindow')) then return obj:getFacingPosition(vec) end
        return vec:set(self.x+(self.north and 0.5 or 0),self.y+(self.north and 0 or 0.5))
    end
    function candidate:shouldPlay()
        return (not self.object or self.object:getObjectIndex()~=-1) and self.logic:shouldPlaySound()
    end
    function slot:playSound(v)
        if not api.scratchSquare(v.square) then return end
        local out=self.emitter or DummySoundEmitter.new()
        self.emitter,self.owd=out,v
        local point=v:getEmitterPosition(Vector2.new())
        out:setPos(point.x,point.y,v.z)
        local name=v.logic:getSoundName()
        if not out:isPlaying(name) then
            out:stopAll()
            self.instance=out:playSoundImpl(name,nil)
            if v.logic.startPlaying then v.logic:startPlaying(out,self.instance) end
        end
        v.logic:checkParameters(out,self.instance)
        self.playing=true
        out:tick()
    end
    function slot:stopPlaying()
        local out=self.emitter
        if not out or self.instance==0 then return end
        if self.owd then self.owd.logic:stopPlaying(out,self.instance) end
        if out:hasSustainPoints(self.instance) then out:triggerCue(self.instance) else out:stopAll() end
        self.instance=0
    end
    local function newSlot() return setmetatable({playing=false,instance=0},slotMeta) end
    local function newCandidate() return setmetatable({x=0,y=0,z=0,north=false,distSq=0},mt) end
    local function install(cls,target)
        cls.ObjectWithDistance={new=newCandidate}
        cls.OpenWallLogic=ObjectAmbientEmitters.OpenWallLogic
        cls.Slot={new=newSlot}
        target.objects,target.slots,target.instanceCounts={}, {}, {}
        target.tempVector2=Vector2.new()
        for i=0,15 do target.slots[i]=newSlot() end
        for k,v in pairs(manager) do target[k]=v end
    end
    function manager:addObjects(wall)
        local level=wall.owner and wall.owner.chunkLevel
        local ch=level and level:getChunk()
        if not ch then return end
        local north=wall:isHorizontal()
        local z=level:getLevel()
        for k=north and wall.x1 or wall.y1,(north and wall.x2 or wall.y2)-1 do
            local x,y=north and k or wall.x1,north and wall.y1 or k
            local s=ch:getGridSquare(x-ch.wx*8,y-ch.wy*8,z)
            if s and api.scratchSquare(s) and #self.objects<4608 then
                local v=table.remove(pool) or newCandidate()
                v.x,v.y,v.z,v.north=x,y,z,north
                v:setObjectAndLogic(s)
                self.objects[#self.objects+1]=v
            end
        end
    end
    function manager:addObjectsFromChunkLevel(index,x,y)
        local p=getSpecificPlayer(index)
        local cell=p and p:getCell()
        local map=api.scratchCell(cell) and cell:getChunkMap(index)
        local ch=map and map:getChunk(x,y)
        local level=ch and ch:getLevelData(math.floor(p:getZ()))
        if not level then return end
        local d=level.fmodAmbientWallLevelData
        if not d then
            d=FMODAmbientWallLevelData.alloc():init(level)
            level.fmodAmbientWallLevelData=d
        end
        d:checkDirty()
        for i=0,d.walls:size()-1 do self:addObjects(d.walls:get(i)) end
    end
    function manager:addObjectsFromChunks()
        local mid=math.floor(IsoChunkMap.chunkGridWidth/2)
        for i=0,getNumActivePlayers()-1 do
            local p=getSpecificPlayer(i)
            local cell=p and p:getCell()
            local map=api.scratchCell(cell) and cell:getChunkMap(i)
            if map and not map.ignore then
                for y=mid-1,mid+1 do for x=mid-1,mid+1 do self:addObjectsFromChunkLevel(i,x,y) end end
            end
        end
    end
    function manager:getExistingSlot(v)
        for i=0,15 do
            local other=self.slots[i].owd
            if other and other.square==v.square and other.north==v.north then return i end
        end
        return -1
    end
    function manager:getFreeSlot()
        for i=0,15 do if not self.slots[i].playing then return i end end
        return -1
    end
    function manager:stopNotPlaying()
        for i=0,15 do
            local s=self.slots[i]
            if not s.playing then
                s:stopPlaying()
                recycle(s.owd)
                s.owd=nil
            end
        end
    end
    local function closer(a,b)
        return a.distSq<b.distSq or a.distSq==b.distSq and a.order<b.order
    end
    function manager:updateEmitters()
        for i=0,15 do self.slots[i].playing=false end
        local sorted={}
        for i,v in ipairs(self.objects) do
            local pos=v:getEmitterPosition(self.tempVector2)
            v.order=i
            v.distSq=listener.getClosestListenerDistanceSquared(pos.x,pos.y,v.z)
            if v.distSq<=64 and api.scratchSquare(v.square) and v:shouldPlay() then sorted[#sorted+1]=v else recycle(v) end
        end
        self.objects={}
        table.sort(sorted,closer)
        local counts,selected={},{}
        self.instanceCounts=counts
        for _,v in ipairs(sorted) do
            local name=v.logic:getSoundName()
            local sound=GameSounds.getSound(name)
            local first=sound and not sound.clips:isEmpty() and sound.clips:get(0)
            if first and first.event and first.event:find('%S') then name=first.event end
            local n=counts[name] or 0
            if n<3 then counts[name]=n+1 end
            if n<3 and #selected<16 then selected[#selected+1]=v else recycle(v) end
        end
        local waiting={}
        for _,v in ipairs(selected) do
            local s=self.slots[self:getExistingSlot(v)]
            if s then recycle(s.owd) s:playSound(v)
            else waiting[#waiting+1]=v end
        end
        for _,v in ipairs(waiting) do
            local s=self.slots[self:getFreeSlot()]
            if s and self:getExistingSlot(v)==-1 then
                if s.emitter and not s.emitter:isPlaying(v.logic:getSoundName()) then s:stopPlaying() end
                recycle(s.owd)
                s:playSound(v)
            else recycle(v) end
        end
        self:stopNotPlaying()
    end
    function manager:update()
        self:addObjectsFromChunks()
        ParameterInside.calculateFloodFill()
        self:updateEmitters()
    end
    install(FMODAmbientWalls,FMODAmbientWalls.getInstance())
end
do
    local manager,slot={},{}
    local slotMeta={__index=slot,__metatable=false}
    local managerMeta={__index=manager,__metatable=false}
    TreeSoundManager={Slot={}}
    function TreeSoundManager.Slot.new()
        return setmetatable({soundTime=0,instance=0,playing=false},slotMeta)
    end
    function TreeSoundManager.new()
        local obj=setmetatable({squares=ArrayList.new(),slots={}},managerMeta)
        for i=0,9 do obj.slots[i]=TreeSoundManager.Slot.new() end
        return obj
    end
    function slot:playSound(s)
        if not api.scratchSquare(s) then return end
        local out=self.emitter or DummySoundEmitter.new()
        self.emitter=out
        out:setPos(s:getX()+0.5,s:getY()+0.5,s:getZ())
        local key=api.soundKeyName('BUSHES')
        if not out:isPlaying(key) then
            self.instance=out:playSoundImpl(key,nil)
            out:setParameterValueByName(self.instance,'Occlusion',0)
        end
        self.square,self.playing=s,true
        out:tick()
    end
    function slot:stopPlaying()
        local out=self.emitter
        if not out then return end
        if self.instance~=0 then
            if out:hasSustainPoints(self.instance) then out:triggerCue(self.instance) else out:stopAll() end
            self.instance=0
        elseif not out:isEmpty() then out:tick() end
    end
    function manager:addSquare(square)
        local list=self.squares
        if api.scratchSquare(square) and list:size()<4096 and not list:contains(square) then list:add(square) end
    end
    function manager:getExistingSlot(square)
        for i=0,9 do if self.slots[i].square==square then return i end end
        return -1
    end
    function manager:getFreeSlot(now)
        local oldest
        for i=0,9 do
            local s=self.slots[i]
            if not now and not s.playing then return i end
            if not oldest or self.slots[oldest].soundTime>s.soundTime then oldest=i end
        end
        return now and now-self.slots[oldest].soundTime>=1000 and oldest or -1
    end
    function manager:stopNotPlaying(now)
        for i=0,9 do
            local s=self.slots[i]
            if not s.playing and s.soundTime<=now-1000 then s:stopPlaying() s.square=nil end
        end
    end
    local function score(s)
        return listener.getClosestListenerDistanceSquared(s:getX()+0.5,s:getY()+0.5,s:getZ())
    end
    function manager:shouldPlay(s) return api.scratchSquare(s) and score(s)<=400 end
    local function closer(a,b)
        return a.score<b.score or a.score==b.score and a.index<b.index
    end
    function manager:update()
        local now=getTimestampMs()
        for i=0,9 do self.slots[i].playing=false end
        local sorted={}
        for i=0,self.squares:size()-1 do
            local s=self.squares:get(i)
            if api.scratchSquare(s) then sorted[#sorted+1]={square=s,index=i,score=score(s)} end
        end
        table.sort(sorted,closer)
        for pass=1,2 do
            for i=1,math.min(10,#sorted) do
                local s=sorted[i].square
                if self:shouldPlay(s) then
                    local existing=self:getExistingSlot(s)
                    local target=pass==1 and self.slots[existing] or pass==2 and existing==-1 and self.slots[self:getFreeSlot()]
                    if target then target:playSound(s) target.soundTime=now end
                end
            end
        end
        self:stopNotPlaying(now)
        self.squares:clear()
    end
    IsoMovingObject.treeSoundMgr=TreeSoundManager.new()
end
bind('CharacterElevation',function()
    local p=listener.getFirstListener()
    return p and p:getZ() or 0
end)
bind('PowerSupply',function() return getWorld() and getWorld():isHydroPowerOn() and 1 or 0 end,nil,'Electricity')
bind('WaterSupply',function()
    return getGameTime():getWorldAgeDaysSinceBegin()<getSandboxOptions():getWaterShutModifier() and 1 or 0
end,nil,'Water')
local function climateValue(kind,scale)
    local key='get'..kind
    bind(kind,function()
        local climate=getClimateManager()
        local value=climate[key](climate)
        if scale then return float(math.modf(float(value*scale))/scale) end
        return value
    end)
end
climateValue('RainIntensity')
climateValue('FogIntensity')
climateValue('SnowIntensity')
climateValue('Temperature',100)
climateValue('WindIntensity',1000)
bind('Season',function()
    local day=getClimateManager():getCurrentDay()
    if not day then return 0 end
    local i=day:getSeason():getSeason()
    if i==1 then return 0 elseif i==4 then return 2 elseif i==5 then return 3 end
    return 1
end)
bind('Storm',function()
    local weather=getClimateManager():getWeatherPeriod()
    if weather:isRunning() then
        if weather:isThunderStorm() then return 1 end
        if weather:isTropicalStorm() then return 2 end
        if weather:isBlizzard() then return 3 end
    end
    return 0
end)
bind('TimeOfDay',function()
    local day=getClimateManager():getCurrentDay()
    if not day then return 1 end
    local season=day:getSeason()
    local a,b,t=season:getDawn(),season:getDusk(),getGameTime():getTimeOfDay()
    if t>=float(a-1) and t<float(a+1) then return 0 end
    if t>=float(a+1) and t<float(a+2) then return 1 end
    if t>=float(a+2) and t<float(b-2) then return 2 end
    if t>=float(b-2) and t<float(b-1) then return 3 end
    if t>=float(b-1) and t<float(b+1) then return 4 end
    return 5
end)
bind('MusicActionStyle',function()
    local style=ParameterMusicActionStyle.State
    return codes[getCore():getOptionMusicActionStyle()==2 and style.Legacy or style.Official]
end)
bind('MusicLibrary',function()
    local library=ParameterMusicLibrary.Library
    local choice=getCore():getOptionMusicLibrary()
    return codes[choice==2 and library.EarlyAccess or choice==3 and library.Random or library.Official]
end)
bind('MusicToggleMute',function() return getSoundManager().allowMusic and 0 or 1 end)
local function choosePlayer(self)
    if self.index>=0 then
        local old=getSpecificPlayer(self.index)
        if old and not old:isDead() then return old end
        self.index=-1
    end
    for i=0,getNumActivePlayers()-1 do
        local p=getSpecificPlayer(i)
        if p and not p:isDead() then
            self.index=i
            if self.initial then self.selected=self.initial(p) end
            return p
        end
    end
end
local function focus(kind,initial,read)
    bind(kind,function(t)
        local p=t:choosePlayer()
        t.selected=read(p,t.selected)
        return codes[t.selected]
    end,function(t)
        t.index,t.initial,t.selected=-1,initial,initial(nil)
        t.choosePlayer=choosePlayer
        function t:setState(player,v)
            if player==self:choosePlayer() then self.selected=v end
        end
    end)
end
local wake=ParameterMusicWakeState.State
focus('MusicWakeState',function(p) return p and p:isAsleep() and wake.Sleeping or wake.Awake end,
    function(p,current)
        if p and current==wake.Awake and p:isAsleep() then return wake.Sleeping end
        return current
    end)
local function intensity(kind,enum,get)
    focus(kind,function() return enum.Low end,function(p)
        if not p or not p[get] then return enum.Low end
        local n=p[get](p):getIntensity()
        return n<34 and enum.Low or n<67 and enum.Medium or enum.High
    end)
end
intensity('MusicThreat',ParameterMusicThreat.ThreatLevel,'getMusicThreatStatuses')
intensity('MusicIntensity',ParameterMusicIntensity.Intensity,'getMusicIntensityEvents')
local function zombieCount(kind,targeting)
    bind(kind,function(t)
        local player=t:choosePlayer()
        if not player then return 0 end
        local stats=player:getStats()
        local value=stats.musicZombiesVisible or 0
        if targeting then
            value=(stats.musicZombiesTargetingDistantNotMoving or 0)+(stats.musicZombiesTargetingNearbyNotMoving or 0)
                +(stats.musicZombiesTargetingDistantMoving or 0)+(stats.musicZombiesTargetingNearbyMoving or 0)
        end
        return math.max(0,math.min(50,value))
    end,function(t)
        t.index,t.choosePlayer=-1,choosePlayer
    end)
end
zombieCount('MusicZombiesVisible',false)
zombieCount('MusicZombiesTargeting',true)
local manager=api.audioManager
api.audioManager=nil
function manager:getFMODParameters()
    if not self.fmodParameters then self.fmodParameters=FMODParameterList.new() end
    return self.fmodParameters
end
function manager:setMusicState(name)
    local v=ParameterMusicState.State[name]
    if codes[v]~=nil then self.parameterMusicState:setState(v) end
end
function manager:setMusicWakeState(player,name)
    local v=wake[name]
    if codes[v]~=nil then self.parameterMusicWakeState:setState(player,v) end
end
local function configure(m)
    m.allowMusic=true
    local items=m:getFMODParameters()
    for _,kind in ipairs({'MusicActionStyle','MusicIntensity','MusicThreat','MusicLibrary',
        'MusicState','MusicToggleMute','MusicWakeState','MusicZombiesTargeting','MusicZombiesVisible'}) do
        local p=nested(kind).new()
        m['parameter'..kind]=p
        items:add(p)
    end
end
api.configureAudio=configure
configure(getSoundManager())
"#;
