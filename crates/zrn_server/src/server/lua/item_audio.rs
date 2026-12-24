//! Local item sound scheduling. Dedicated servers maintain world-sound
//! records and never acquire client mixer voices.
use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table) -> mlua::Result<()> {
    lua.load(ITEM_AUDIO).set_mode(ChunkMode::Text).call::<()>(api)
}

const ITEM_AUDIO:&str=r#"
local api=...
local function class()
    local t={__metatable=false}
    t.__index=t
    return t
end
local limiter,group,record,comparator=class(),class(),class(),class()
local pool={}
function record.new() return setmetatable({},record) end
function record:set(object,x,y,z)
    self.object,self.x,self.y,self.z=object,x,y,z
    return self
end
function comparator.new() return setmetatable({},comparator) end
function comparator:compare(a,b)
    local score=FMODParameterUtils.getClosestListenerDistanceSquared
    local x,y=score(a.x,a.y,a.z),score(b.x,b.y,b.z)
    if x==y or x~=x and y~=y then return 0 end
    return (x<y or y~=y) and -1 or 1
end
local nearest=comparator.new()
function group.new(name) return setmetatable({soundName=name,instances={}},group) end
function group:startFrame()
    local list=self.instances
    for i=#list,1,-1 do
        local r=list[i]
        list[i],r.object=nil,nil
        if #pool<4096 then pool[#pool+1]=r end
    end
end
function group:findObject(value)
    for _,r in ipairs(self.instances) do if rawequal(r.object,value) then return r end end
end
function group:register(value,x,y,z)
    local r=self:findObject(value)
    if not r then
        r=table.remove(pool) or record.new()
        self.instances[#self.instances+1]=r
    end
    r:set(value,x,y,z)
end
function group:sortByDistance(cmp)
    for i,r in ipairs(self.instances) do r.order=i end
    table.sort(self.instances,function(a,b)
        local result=cmp:compare(a,b)
        return result<0 or result==0 and a.order<b.order
    end)
end
function group:isClosest(value)
    return #self.instances>0 and rawequal(self.instances[1].object,value)
end
function limiter.new() return setmetatable({groups={}},limiter) end
function limiter:startFrame() for _,g in pairs(self.groups) do g:startFrame() end end
function limiter:register(value,name,x,y,z)
    local g=self.groups[name]
    if not g then g=group.new(name) self.groups[name]=g end
    g:register(value,x,y,z)
end
function limiter:getActiveGroups(out)
    out:clear()
    for name,g in pairs(self.groups) do
        if #g.instances>0 then g:sortByDistance(nearest) out:add(name) end
    end
end
function limiter:isClosest(value,name)
    local g=self.groups[name]
    return g~=nil and g:isClosest(value)
end
SoundInstanceLimiter=limiter
SoundLimiterParams={new=function() return HashMap.new() end}
local manager={}
local items,emitters,add,remove,stop,voices,params={},{},{},{},{},{},{}
local limits,active=limiter.new(),ArrayList.new()
local function acquire()
    local world=getWorld()
    local emitter=world:getFreeEmitter()
    world:takeOwnershipOfEmitter(emitter)
    return emitter
end
local function release(emitter)
    emitter:stopAll()
    getWorld():returnOwnershipOfEmitter(emitter)
end
local function erase(list,item)
    for i,v in ipairs(list) do if v==item then table.remove(list,i) return true end end
    return false
end
function manager.addItem(item)
    if isServer() or not api.editablePreview(item) or emitters[item] then return end
    remove[item]=nil
    if stop[item] then
        items[#items+1]=item
        emitters[item],stop[item]=stop[item],nil
    else
        for _,v in ipairs(add) do if item==v then return end end
        add[#add+1]=item
    end
end
function manager.removeItem(item)
    if isServer() or not item then return end
    erase(add,item)
    if emitters[item] then remove[item]=true end
end
function manager.removeItems(rows)
    for i=0,rows:size()-1 do manager.removeItem(rows:get(i)) end
end
function manager.getExistingContainer(item)
    local inv=item:getOutermostContainer()
    if not api.isScratchContainer(inv) then return end
    local holder,parent=inv:getContainingItem(),inv:getParent()
    local world=holder and holder:getWorldItem()
    if world then
        if world:getWorldObjectIndex()~=-1 then return inv end
    elseif parent then
        for _,name in ipairs({'getObjectIndex','getMovingObjectIndex','getStaticMovingObjectIndex'}) do
            if parent[name] and parent[name](parent)~=-1 then return inv end
        end
    end
end
function manager.getEmitterForSoundLimiterGroup(name)
    if not voices[name] then voices[name]=acquire() end
    return voices[name]
end
function manager.getParamsForSoundLimiterGroup(name)
    if not params[name] then params[name]=SoundLimiterParams.new() end
    return params[name]
end
function manager.update()
    for v,e in pairs(stop) do
        if v.stopSoundOnPlayer then v:stopSoundOnPlayer() end
        release(e)
    end
    stop={}
    for _,v in ipairs(add) do
        if api.editablePreview(v) then items[#items+1]=v emitters[v]=acquire() end
    end
    add={}
    for v in pairs(remove) do
        if erase(items,v) then stop[v],emitters[v]=emitters[v],nil end
    end
    remove={}
    limits:startFrame()
    for _,v in ipairs(items) do
        local drop=v:getWorldItem()
        if manager.getExistingContainer(v) or drop and drop:getWorldObjectIndex()~=-1 then
            if v:getSoundLimiterGroupID() then
                if v.registerWithSoundLimiter then v:registerWithSoundLimiter(limits) end
            else
                v:updateSound(emitters[v])
                emitters[v]:tick()
            end
        else manager.removeItem(v) end
    end
    limits:getActiveGroups(active)
    for _,v in ipairs(items) do
        local key=v:getSoundLimiterGroupID()
        if key and limits:isClosest(v,key) then
            local emitter=manager.getEmitterForSoundLimiterGroup(key)
            v:updateSound(emitter,manager.getParamsForSoundLimiterGroup(key))
            emitter:tick()
        end
    end
    for key,e in pairs(voices) do
        if not active:contains(key) then
            release(e)
            if params[key] then params[key]:clear() end
            voices[key]=nil
        end
    end
end
function manager.Reset()
    for _,list in ipairs({emitters,stop,voices}) do for _,e in pairs(list) do release(e) end end
    items,emitters,add,remove,stop,voices,params={},{},{},{},{},{},{}
    limits:startFrame()
    active:clear()
end
ItemSoundManager=manager
api.updateItemSounds=manager.update
local food=api.foodMethods
local cookThreshold=1.600000023841858
function food:shouldPlayCookingSound()
    if isServer() then return false end
    local name=self:getCookingSound()
    if not name or not name:find('%S') then return false end
    local inv=self:getOutermostContainer()
    local parent=inv and inv:getParent()
    return parent~=nil and parent.getObjectIndex~=nil and parent:getObjectIndex()~=-1
        and inv:getTemperature()>cookThreshold and self:isCookable() and not self:isFrozen() and self:getHeat()>cookThreshold
end
function food:registerWithSoundLimiter(limiter)
    if self:shouldPlayCookingSound() then
        local sq=self:getOutermostContainer():getParent():getSquare()
        if sq then limiter:register(self,self:getSoundLimiterGroupID(),sq:getX()+0.5,sq:getY()+0.5,sq:getZ()) end
    end
end
function food:setCookingParameter(emitter)
    local nextParam=self:getCookingTime()>self:getMinutesToCook() and 1 or 0
    if self.cookingParameter~=nextParam then
        self.cookingParameter=nextParam
        emitter:setParameterValueByName(self.cookingSound,'CookingState',nextParam)
    end
end
function food:updateSound(emitter,values)
    if not values then return api.itemMethods.updateSound(self,emitter) end
    if not api.editablePreview(self) then return end
    values:putIfAbsent(0,0)
    values:putIfAbsent(1,-1)
    self.cookingSound,self.cookingParameter=values:get(0),values:get(1)
    if self:shouldPlayCookingSound() then
        local sq=self:getOutermostContainer():getParent():getSquare()
        emitter:setPos(sq:getX()+0.5,sq:getY()+0.5,sq:getZ())
        if not emitter:isPlaying(self.cookingSound) then
            self.cookingSound=emitter:playSoundImpl(self:getCookingSound(),nil)
            values:put(0,self.cookingSound)
        end
        self:setCookingParameter(emitter)
        values:put(1,self.cookingParameter)
    else
        emitter:stopOrTriggerSound(self.cookingSound)
        self.cookingSound,self.cookingParameter=0,-1
        manager.removeItem(self)
    end
end
function food:updateClientCookingSounds()
    if isClient() and self:shouldPlayCookingSound() then manager.addItem(self) end
end
local alarm=api.alarmMethods
local interval={}
function alarm:wakeUp(actor)
    if not isServer() and api.isPreviewPlayer(actor) and actor:isAsleep() then
        SoundManager.instance:setMusicWakeState(actor,'WakeNormal')
        SleepingEvent.instance:wakeUp(actor)
    end
end
function alarm:wakeUpPlayers(sq)
    if isServer() then return end
    local lo,hi,r=math.max(-32,sq:getZ()-3),math.min(31,sq:getZ()+3),self:getSoundRadius()
    for i=0,3 do
        local actor=IsoPlayer.getPlayer(i)
        if api.isPreviewPlayer(actor) and not actor:isDead() and not actor:hasTrait(CharacterTrait.DEAF) then
            local other=actor:getCurrentSquare()
            if other and other:getZ()>=lo and other:getZ()<hi then
                local dx,dy=other:getX()-sq:getX(),other:getY()-sq:getY()
                local weight=actor:getHearDistanceModifier()
                if (dx*dx+dy*dy)*weight*weight<=r*r then self:wakeUp(actor) end
            end
        end
    end
end
function alarm:updateSound(emitter)
    if isServer() or not api.editablePreview(self) then return end
    local sq=self:getAlarmSquare()
    if not sq then return end
    emitter:setPos(sq:getX()+0.5,sq:getY()+0.5,sq:getZ())
    if not self.alarmSound or self.alarmSound=='' then self.alarmSound='AlarmClockLoop' end
    local localOwner=self:isInLocalPlayerInventory()
    if localOwner then
        local player=self:getOwnerPlayer(self:getContainer())
        if not api.isPreviewPlayer(player) then return end
        self.playerOwner=player
        local voice=player:getEmitter()
        if not voice:isPlaying(self.ringSound) then self.ringSound=voice:playSound(self.alarmSound,player) end
    elseif not emitter:isPlaying(self.ringSound) then
        self.ringSound=emitter:playSoundImpl(self.alarmSound,sq)
    end
    if isClient() then
        local key=self.family or 'alarmclock'
        if not interval[key] then interval[key]=OnceEvery.new(2) end
        if interval[key]:Check() and localOwner then
            WorldSoundManager.instance:addSound(nil,sq:getX(),sq:getY(),sq:getZ(),self:getSoundRadius(),3,false,0,1)
        end
    end
    self:wakeUpPlayers(sq)
end
"#;
