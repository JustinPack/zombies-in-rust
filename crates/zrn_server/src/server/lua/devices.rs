//! Read-only device and location projections. Location comes from a
//! committed viewer, independently of any Lua changes to the player's table.
use super::*;

const METHODS: &str = r#"
local api,float,utfLength=...
local recordings=getZomboidRadio():getRecordedMedia()
local network=getZomboidRadio()
local ordered=api.scriptRadioStations
api.scriptRadioStations=nil
ZomboidRadio=ZomboidRadio or {}
function ZomboidRadio.getInstance() return network end
local static={'<bzzt>','<fzzt>','<wzzt>','<szzt>'}
function ZomboidRadio.isStaticSound(sound)
    for _,candidate in ipairs(static) do if sound==candidate then return true end end
    return false
end
function network:getRandomBzztFzzt() return static[1+ZombRand(#static)] end
local function whole(n)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid device integer')
    return n
end
local names,known,groups={},{},nil
local function channels()
    if not groups then
        groups=LinkedHashMap.new()
        for _,row in ipairs(ordered) do network:addChannelName(row[3],row[2],row[1]) end
        ordered=nil
    end
    return groups
end
function network:addChannelName(name,hz,category,overwrite)
    whole(hz)
    assert(type(name)=='string' and type(category)=='string')
    local groups=channels()
    if overwrite==false and names[hz]~=nil then return end
    local stations=groups:get(category)
    if not stations then stations=LinkedHashMap.new() groups:put(category,stations) end
    stations:put(hz,name)
    names[hz],known[hz]=name,true
end
function network:removeChannelName(hz)
    local all=channels()
    if not names[hz] then return end
    names[hz]=nil
    local it=all:values():iterator()
    while it:hasNext() do it:next():remove(hz) end
end
function network:GetChannelList(name) return channels():get(name) end
function network:getFullChannelList() return channels() end
function network:getChannelName(hz) channels() return names[hz] end
function network:getRandomFrequency(low,high)
    channels()
    low,high=whole(low or 88000),whole(high or 108000)
    if low>=high then return nil end
    -- Keep the original relative probabilities for partial 200-unit bands.
    -- A fully occupied interval must never spin in a server callback.
    local dead={}
    for hz in pairs(known) do
        if hz%200==0 then
local start=math.max(low,hz-(hz<=0 and 199 or 0))
local finish=math.min(high,hz+(hz>=0 and 200 or 1))
if start<finish then dead[#dead+1]={start,finish} end
        end
    end
    table.sort(dead,function(a,b) return a[1]<b[1] end)
    local size=high-low
    for _,span in ipairs(dead) do size=size-(span[2]-span[1]) end
    if size<=0 then return nil end
    local draw=low+ZombRand(size)
    for _,span in ipairs(dead) do
        if draw<span[1] then break end
        draw=draw+(span[2]-span[1])
    end
    return (draw<0 and math.ceil(draw/200) or math.floor(draw/200))*200
end

local entry,presets={},{}
local entryMT,presetMT={__index=entry},{__index=presets}
PresetEntry,DevicePresets={},{}
function PresetEntry.new(name,hz)
    if type(name)=='table' then name,hz=name:getName(),name:getFrequency()
    elseif hz==nil then name,hz='New preset',93200 end
    return setmetatable({name,whole(hz)},entryMT)
end
function entry:getName() return self[1] end
function entry:getFrequency() return self[2] end
function entry:setName(n) assert(n==nil or type(n)=='string') self[1]=n end
function entry:setFrequency(n) self[2]=whole(n) end
function DevicePresets.new(source)
    local p=setmetatable({maximum=10,entries=ArrayList.new()},presetMT)
    if source then
        p.maximum=source:getMaxPresets()
        local rows=source:getPresets()
        for i=0,rows:size()-1 do p.entries:add(PresetEntry.new(rows:get(i))) end
    end
    return p
end
function presets:getPresetsLua()
    local rows={}
    for i=0,self.entries:size()-1 do
        local v=self.entries:get(i)
        rows[i]={name=v:getName(),frequency=v:getFrequency()}
    end
    return rows
end
function presets:getPresets() return self.entries end
function presets:setPresets(rows) self.entries=rows end
function presets:getMaxPresets() return self.maximum end
function presets:setMaxPresets(n) self.maximum=whole(n) end
function presets:addPreset(name,hz)
    if self.entries:size()>=self.maximum then return end
    for i=0,self.entries:size()-1 do
        local v=self.entries:get(i)
        if v:getName()==name or v:getFrequency()==hz then return end
    end
    self.entries:add(PresetEntry.new(name,hz))
end
local function at(p,i)
    if whole(i)>=0 and i<p.entries:size() then return p.entries:get(i) end
end
function presets:removePreset(i) if at(self,i) then self.entries:remove(i) end end
function presets:getPresetName(i) local v=at(self,i) if v then return v:getName() end return '' end
function presets:getPresetFreq(i) local v=at(self,i) return v and v:getFrequency() or -1 end
function presets:setPresetName(i,name) local v=at(self,i) if v then v:setName(name or 'name-is-null') end end
function presets:setPresetFreq(i,hz) local v=at(self,i) if v then v:setFrequency(hz) end end
function presets:setPreset(i,name,hz) self:setPresetName(i,name) self:setPresetFreq(i,hz) end
function presets:clearPresets() self.entries:clear() end
function presets:save(buffer,net)
    buffer:putInt(self.maximum)
    buffer:putInt(self.entries:size())
    for i=0,self.entries:size()-1 do
        local v=self.entries:get(i)
        GameWindow.WriteString(buffer,v:getName())
        buffer:putInt(v:getFrequency())
    end
end
function presets:load(source,version,net)
    local buffer=api.bufferCursor(source)
    local maximum,count=buffer:getInt(),buffer:getInt()
    assert(count>=0 and count<=65536 and count*6<=buffer:remaining(),'invalid device preset count')
    local values={}
    for i=1,count do
        local name,hz=GameWindow.ReadString(buffer),buffer:getInt()
        if i<=maximum then values[i]=PresetEntry.new(name,hz) end
    end
    self.maximum=maximum
    self:clearPresets()
    for _,v in ipairs(values) do self.entries:add(v) end
    source:position(buffer:position())
end
function api.locate(player,x,y,z,inside,key,name,geometry)
    local room
    if inside then
        room={getName=function() return name end}
    end
    local function inRoom() return inside end
    local square={
        getX=function() return x end,
        getY=function() return y end,
        getZ=function() return z end,
        getRoom=function() return room end,
        getRoomID=function()
if inside==false then return -1 end
return key
        end,
        isInARoom=inRoom
    }
    api.projectSquare(square,geometry)
    player.getSquare=function() return square end
    player.getCurrentSquare=player.getSquare
    api.installCraftActor(player)
    player.isInARoom=inRoom
end
local function location(item)
    local owner=item:getPlayer()
    if owner then return owner:getSquare() end
end
-- Detached device records. The base snapshot still carries authoritative
-- fields into this VM. Device changes and codecs stay entirely in script data.
local fields={
    {'DeviceName','utf',"WaveSignalDevice"},
    {'IsTwoWay','bit',false},
    {'TransmitRange','i32',1000},
    {'MicRange','i32',5},
    {'MicIsMuted','bit',false},
    {'BaseVolumeRange','f32',15.0},
    {'DeviceVolume','f32',1.0},
    {'IsPortable','bit',false},
    {'IsTelevision','bit',false},
    {'IsHighTier','bit',false},
    {'IsTurnedOn','bit',false},
    {'Channel','i32',88000},
    {'MinChannelRange','i32',200},
    {'MaxChannelRange','i32',1000000},
    {'IsBatteryPowered','bit',true},
    {'HasBattery','bit',true},
    {'Power','f32',1.0},
    {'UseDelta','f32',0.001},
    {'HeadphoneType','i32',-1},
}
local function truth(v) return v==true end
local function stringValue(v) assert(v==nil or type(v)=='string') return v end
local function clamp(n) return math.max(0,math.min(1,float(n))) end
local function narrow(n,max) n=whole(n) assert(n>=-max and n<max) return n end
local function trunc(n) return n<0 and math.ceil(n) or math.floor(n) end
local function rangeValue(n,fallback)
    return whole(n)>=200 and n<=1000000 and n or fallback
end
local casts={bit=truth,i32=whole,f32=float,utf=stringValue}
local device={}
local dataMT={__index=device}
local function access(key,kind)
    local convert=casts[kind]
    device['get'..key]=function(d) return d[key] end
    device['set'..key]=function(d,v) d[key]=convert(v) end
end
for _,f in ipairs(fields) do access(f[1],f[2]) end
function device:setMicIsMuted(value)
    self.MicIsMuted=truth(value)
    if api.equippedRadioChanged then api.equippedRadioChanged(self) end
end
function device:getParent() return self.parent end
function device:setParent(p) self.parent=p end
function device:isInventoryDevice() return self.parent~=nil and self.parent.radio~=nil end
function device:isVehicleDevice()
    local p=self.parent
    return p~=nil and type(p.getVehicle)=='function' and type(p.getPartId)=='function'
end
function device:isIsoDevice()
    local p=self.parent
    return p~=nil and type(p.getObjectName)=='function' and p.getDeviceData~=nil
end
function device:getIsoObject()
    local p=self.parent
    if self:isVehicleDevice() then return p:getVehicle() end
    if self:isInventoryDevice() then
        local outer=p.getOutermostContainer and p:getOutermostContainer()
        if outer then return outer:getParent() end
    elseif self:isIsoDevice() then return p end
end
function device:isTelevision() return self.IsTelevision end
function device:isNoTransmit() return self.noTransmit end
function device:setNoTransmit(value) self.noTransmit=truth(value) end
function device:setMinChannelRange(n) self.MinChannelRange=rangeValue(n,200) end
function device:setMaxChannelRange(n) self.MaxChannelRange=rangeValue(n,1000000) end
function device:setChannelRaw(n) self.Channel=whole(n) end
function device:setChannel(n,listen)
    if whole(n)>=self.MinChannelRange and n<=self.MaxChannelRange then
        self.Channel=n
        if api.equippedRadioChanged then api.equippedRadioChanged(self) end
        if listen~=false then self:TriggerPlayerListening(true) end
    end
end
function device:TriggerPlayerListening(listening)
    if self.IsTurnedOn then network:PlayerListensChannel(self.Channel,true,self.IsTelevision) end
end
function device:setPower(n) self.Power=clamp(n) end
function device:setDeviceVolume(n) self.DeviceVolume=clamp(n) end
device.setDeviceVolumeRaw=device.setDeviceVolume
function device:setUseDelta(n) self.UseDelta=float(float(n)/60) end
function device:getDeviceVolumeRange() return 5+trunc(float(self.BaseVolumeRange*self.DeviceVolume)) end
function device:getDeviceSoundVolumeRange()
    local base,inside=self.BaseVolumeRange,false
    if self:isInventoryDevice() or self:isIsoDevice() then
        local sq=self.parent:getSquare()
        inside=sq and sq:getRoom()~=nil
        if self:isInventoryDevice() then base=float(base*(inside and float(0.4) or 1))
        else base=float(base*(inside and 0.5 or 0.75)) end
    else base=float(base/2) end
    return (inside and 3 or 5)+trunc(float(base*self.DeviceVolume))
end
function device:canBePoweredHere()
    if self.IsBatteryPowered then return true end
    if self:isVehicleDevice() then
        return not self.parent:isInventoryItemUninstalled() and self.parent:hasDevicePower()
    end
    local sq=self.parent and self.parent.getSquare and self.parent:getSquare()
    if not sq then return false end
    if sq.haveElectricity and sq:haveElectricity() then return true end
    return sq:getRoom()~=nil and sq.hasGridPower~=nil and sq:hasGridPower()
end
function device:canPlayerRemoteInteract(actor)
    local object=self:getIsoObject()
    if not self.IsTelevision or not actor or not object or not actor.CanSee or not actor:CanSee(object) then return false end
    local a,b=actor:getPrimaryHandItem(),actor:getSecondaryHandItem()
    return a~=nil and a:hasTag(ItemTag.TVREMOTE) or b~=nil and b:hasTag(ItemTag.TVREMOTE)
end
function device:setTurnedOnRaw(value)
    self.IsTurnedOn=truth(value)
    if not self.IsTurnedOn then self.stamp=-1 end
    if api.equippedRadioChanged then api.equippedRadioChanged(self) end
end
function device:setIsTurnedOn(value)
    self:setTurnedOnRaw(value and self:canBePoweredHere() and (not self.IsBatteryPowered or self.Power>0))
end
function device:setInitialPower()
    self.stamp=getGameTime():getMinutesStamp()
    self:setPower(float(self.Power-float(self.UseDelta*float(self.stamp))))
end
function device:getDevicePresets() return self.stations end
function device:setDevicePresets(source) self.stations=source or DevicePresets.new() end
function device:cloneDevicePresets(source)
    self.stations:clearPresets()
    if not source then return end
    local rows=source:getPresets()
    for i=0,rows:size()-1 do
        local entry=rows:get(i)
        self.stations:addPreset(entry:getName(),entry:getFrequency())
    end
end
function device:setRandomChannel()
    local rows=self.stations:getPresets()
    if rows:size()>0 then self.Channel=rows:get(ZombRand(rows:size())):getFrequency()
    else
        local n=ZombRand(self.MinChannelRange,self.MaxChannelRange)
        self.Channel=n-n%200
    end
end
local function selectStations(d,kind,rate,unbounded)
    local pool=network:GetChannelList(kind)
    if not pool then return end
    local it=pool:entrySet():iterator()
    while it:hasNext() do
        local v=it:next()
        local hz=v:getKey()
        if (unbounded or hz>=d.MinChannelRange and hz<=d.MaxChannelRange)
and (not rate or ZombRand(1000)<rate) then
d.stations:addPreset(v:getValue(),hz)
        end
    end
end
function device:generatePresets()
    self.stations:clearPresets()
    if self.IsTelevision then selectStations(self,'Television') return end
    selectStations(self,'Emergency',self.IsHighTier and 800 or self.IsTwoWay and 100 or 300)
    local rate=self.IsTwoWay and 100 or 800
    selectStations(self,'Radio',rate)
    if self.IsTwoWay then selectStations(self,'Amateur',rate) end
    if self.IsHighTier then selectStations(self,'Military',10) end
end
function device:addEmergencyChannel()
    if not self.IsTelevision then selectStations(self,'Emergency',nil,true) end
end
function device:isEmergencyBroadcast()
    local emergency=network:GetChannelList('Emergency')
    return not self.IsTelevision and emergency~=nil and emergency:containsKey(self.Channel)
end
function device:hasMedia() return self.inserted>=0 end
function device:getMediaIndex() return self.inserted end
function device:setMediaIndex(i) self.inserted=narrow(i,32768) end
function device:getMediaType() return self.MediaType end
function device:setMediaType(i) self.MediaType=narrow(i,128) end
function device:getMediaData()
    if self:hasMedia() then return recordings:getMediaDataFromIndex(self.inserted) end
end
function device:isPlayingMedia() return self.playing end
-- Only detached receivers and parts still installed in a projected
-- vehicle can originate world sounds. Carried radios play at the client.
local function receiver(d)
    local owner=d.parent
    if not owner or not owner.getDeviceData or owner:getDeviceData()~=d then return end
    if api.isWaveReceiver(owner) then return owner,owner end
    if d:isVehicleDevice() then
        local car=owner:getVehicle()
        if car and car:getPartById(owner:getPartId())==owner and api.cell:getVehicles():contains(car) then
return owner,car
        end
    elseif d:isInventoryDevice() and api.editablePreview(owner) then return owner,nil end
end
-- The device owns neither a hardware channel nor a player voice. Keep
-- emitter leases and parameter bindings out of cloned and saved device data.
local audio=setmetatable({},{__mode='k'})
local function parameters(d)
    local state=audio[d]
    if not state then
        local list=FMODParameterList.new()
        list:add(ParameterDeviceVolume.new(d))
        state={parameters=list}
        audio[d]=state
    end
    return state
end
function device:getFMODParameters() return parameters(self).parameters end
function device:startEvent(event,clip,remote,used)
    api.routeSoundParameters(self,'startEventInstance',event,clip,remote,used)
end
function device:stopEvent(event,clip,remote,used)
    api.routeSoundParameters(self,'stopEventInstance',event,clip,remote,used)
end
function device:getEmitter()
    local state=audio[self]
    if state and state.emitter then
        if api.ownsDeviceEmitter(self,state.emitter) then return state.emitter end
        state.emitter=nil
    end
end
function device:playSound(name,volume,transmit)
    return api.scriptData.playSound(name,volume,transmit)
end
device.playSoundLocal=api.scriptData.playSoundLocal
device.playSoundSend=api.scriptData.playSoundSend
function device:setSoundVolume(event,volume)
    local e=self:getEmitter()
    if e and not e:isUsingParameter(event,'DeviceVolume') then e:setVolume(event,float(volume)) end
end
function device:stopOrTriggerSoundByName(name)
    local e=self:getEmitter()
    if e then e:stopOrTriggerSoundByName(name) end
end
function device:cleanSoundsAndEmitter()
    local e=self:getEmitter()
    if not e then return end
    audio[self].emitter=nil
    e:stopAll()
    getWorld():returnOwnershipOfEmitter(e)
end
function device:setEmitterAndPos()
    local owner=receiver(self)
    local source=owner and self:getIsoObject()
    if not source or not source.getSquare or not source:getSquare() then return end
    local actor=api.isPreviewActor(source) or api.isDetachedAnimal and api.isDetachedAnimal(source)
    if self:isInventoryDevice() and not actor and not api.scratchSquare(source:getSquare()) then return end
    local offset=(self:isVehicleDevice() or actor) and 0 or 0.5
    local x,y,z=float(source:getX()+offset),float(source:getY()+offset),math.floor(source:getZ())
    local state=parameters(self)
    local e=self:getEmitter()
    if e then e:setPos(x,y,z)
    else state.emitter=api.claimDeviceEmitter(self,x,y,z) end
end
function api.attachedRadioDevice(item)
    if type(item)~='table' or type(item.getDeviceData)~='function' then return end
    local d=item:getDeviceData()
    if getmetatable(d)==dataMT and receiver(d)==item then return d end
end
local function worldSound(d,repeating)
    if d.DeviceVolume<=0 then return false end
    local _,source=receiver(d)
    if not source or not source:getSquare() then return false end
    local manager=getWorldSoundManager()
    local emit=repeating and manager.addSoundRepeating or manager.addSound
    local volume=trunc(float(100*d.DeviceVolume))
    emit(manager,source,math.floor(source:getX()),math.floor(source:getY()),math.floor(source:getZ()),
         d:getDeviceSoundVolumeRange(),volume,volume>50)
    return true
end
local function setNextStaticSound(d) d.nextStatic=float(ZombRandFloat(250,1500)) end
local function updateStaticSounds(d)
    if not d.IsTurnedOn then return end
    d.nextStatic=float((d.nextStatic or 0)-float(getGameTime():getMultiplier()))
    if d.nextStatic>0 then return end
    local owner=receiver(d)
    if owner and d.signal<=0 and not d:isNoTransmit() and not d:isPlayingMedia() then
        owner:AddDeviceText(network:getRandomBzztFzzt(),1,1,1,nil,nil,-1)
        d.triggerSound=true
    end
    setNextStaticSound(d)
end
local function televisionMediaSwitch(d)
    if d.MediaType~=1 then return end
    local owner=receiver(d)
    if not owner then return end
    network:getRandomBzztFzzt()
    owner:AddDeviceText(network:getRandomBzztFzzt(),0.5,0.5,0.5,nil,nil,0)
end
function device:doReceiveSignal(distance)
    if not self.IsTurnedOn then return end
    self.lastDistance=whole(distance)
    if (self:isIsoDevice() or self.HeadphoneType<0) and (self.soundCounter or 0)<=0
        and worldSound(self,false) then self.soundCounter=120 end
    self.signal,self.triggerSound=300,true
    setNextStaticSound(self)
end
function device:doReceiveMPSignal(distance) self.lastDistance,self.voice=trunc(float(distance)),10 end
function device:getLastRecordedDistance() return self.lastDistance end
function device:isReceivingSignal() return self.signal>0 or self.voice>0 end
local function step() return float(1.25*float(getGameTime():getMultiplier())) end
function device:updateSimple()
    local rate=step()
    if self.signal>=0 then self.signal=float(self.signal-rate) end
    if self.voice>=0 then self.voice=float(self.voice-rate) end
    if (self.soundCounter or 0)>=0 then self.soundCounter=float((self.soundCounter or 0)-rate) end
    if not self:isReceivingSignal() and self.lastDistance>=0 then self.lastDistance=-1 end
    updateStaticSounds(self)
    if self.triggerSound and self.soundCounter<=0 then
        if self.IsTurnedOn and not self:isInventoryDevice() then worldSound(self,true) end
        self.triggerSound=false
        self.soundCounter=300+ZombRand(300)
    end
end
function device:update(isIso,near)
    local now=getGameTime():getMinutesStamp()
    if self.stamp==-1 then self.stamp=now end
    if now>self.stamp then
        if self.IsTurnedOn and self.IsBatteryPowered and self.Power>0 then
self:setPower(float(self.Power-float(self.UseDelta*float(now-self.stamp))))
        end
        self.stamp=now
    end
    if self.IsTurnedOn and ((self.IsBatteryPowered and self.Power<=0) or not self:canBePoweredHere()) then
        self:setTurnedOnRaw(false)
    end
    self:updateMediaPlaying()
    self:updateSimple()
end

local function initialize(d,parent)
    d.parent,d.stations=parent,DevicePresets.new()
    d.stamp,d.lastDistance,d.signal,d.voice=-1,-1,0,0
    for _,row in ipairs(fields) do
        local key=row[1]
        if d[key]==nil then d[key]=casts[row[2]](row[3]) end
    end
    d.MediaType=d.MediaType or -1
    d.inserted=d.inserted or -1
    d.noTransmit,d.playing=d.noTransmit==true,d.playing==true
    return setmetatable(d,dataMT)
end
DeviceData={}
function DeviceData.new(parent) return initialize({},parent) end
function api.localRadioData(d)
    return getmetatable(d)==dataMT and (not d.parent or api.editablePreview(d.parent)
        or api.isWaveReceiver(d.parent))
end
function device:getClone()
    local copy={}
    for key,value in pairs(self) do
        if type(value)~='function' and key~='parent' and key~='presets' then copy[key]=value end
    end
    copy.stations=DevicePresets.new(self.stations)
    return setmetatable(copy,dataMT)
end
device.clone=device.getClone
local put={
    bit=function(out,v) out:put(v and 1 or 0) end,
    i32=function(out,v) out:putInt(v) end,
    f32=function(out,v) out:putFloat(v) end,
    utf=function(out,v) GameWindow.WriteString(out,v) end
}
local get={
    bit=function(input) return input:get()~=0 end,
    i32=function(input) return input:getInt() end,
    f32=function(input) return float(input:getFloat()) end,
    utf=function(input) return GameWindow.ReadString(input) end
}
function device:save(out,net)
    for _,spec in ipairs(fields) do put[spec[2]](out,self[spec[1]]) end
    put.bit(out,self.stations~=nil)
    if self.stations then self.stations:save(out,net) end
    out:putShort(self.inserted)
    out:put(self.MediaType)
    put.bit(out,self.mediaItem~=nil)
    if self.mediaItem then put.utf(out,self.mediaItem) end
    put.bit(out,self.noTransmit)
end
function device:load(source,version,net)
    local input=api.bufferCursor(source)
    local saved={}
    for _,spec in ipairs(fields) do saved[spec[1]]=get[spec[2]](input) end
    if get.bit(input) then
        saved.stations=DevicePresets.new()
        saved.stations:load(input,version,net)
    end
    saved.inserted=input:getShort()
    saved.MediaType=input:get()
    if get.bit(input) then saved.mediaItem=get.utf(input) end
    saved.noTransmit=get.bit(input)
    for k,v in pairs(saved) do self[k]=v end
    source:position(input:position())
end
local function canSwap(d)
    return not d.parent or d:isInventoryDevice() and api.editablePreview(d.parent)
        or api.isWaveReceiver(d.parent) and d.parent:getDeviceData()==d
end
local function spend(v,inv)
    if not api.editablePreview(v) or inv~=v:getContainer() then return false end
    if inv or v:getWorldItem() then return api.removePreviewItem(v) end
    return api.consumePreview(v,nil)
end
local function issue(d,inv,name,init)
    if not canSwap(d) or not inv or not api.isScratchContainer(inv) or not name then return false end
    local output=InventoryItemFactory.CreateItem(name)
    if not output then return false end
    if init then init(output) end
    return inv:AddItem(output)==output
end
function device:addBattery(v)
    if self.HasBattery or not canSwap(self) or not v or v:getFullType()~='Base.Battery' then return end
    local power=v:getCurrentUsesFloat()
    if spend(v,v:getContainer()) then self.Power,self.HasBattery=power,true end
end
function device:getBattery(inv)
    if self.HasBattery and issue(self,inv,'Base.Battery',function(v)
        v:setCurrentUses(trunc(float(v:getMaxUses()*self.Power)))
    end) then self.Power,self.HasBattery=0,false end
end
local headset={[0]='Base.Headphones',[1]='Base.Earbuds'}
function device:addHeadphones(v,inv)
    if self.HeadphoneType>=0 or not v or not inv or not canSwap(self) then return end
    for id,name in pairs(headset) do
        if v:getFullType()==name and spend(v,inv) then self.HeadphoneType=id return end
    end
end
function device:addHeadphonesToInventory(inv)
    if issue(self,inv,headset[self.HeadphoneType]) then self.HeadphoneType=-1 end
end
function device:addMediaItem(v)
    if self:hasMedia() or not canSwap(self) or not v or not v:isRecordedMedia()
        or v:getMediaType()~=self.MediaType then return end
    local key,name=v:getRecordedMediaIndex(),v:getFullType()
    if spend(v,v:getContainer()) then self.inserted,self.mediaItem=key,name end
end
function device:removeMediaItem(inv)
    if self:hasMedia() and issue(self,inv,self.mediaItem,function(v)
        v:setRecordedMediaIndex(self.inserted)
    end) then
        if self.playing then self:StopPlayMedia() end
        self.inserted,self.mediaItem=-1,nil
    end
end
function device:StartPlayMedia()
    if not self.playing and self.IsTurnedOn and self:hasMedia() then
        local clip=self:getMediaData()
        if clip then
self.clip,self.playing,self.stopCounter=clip,true,nil
self.nextLine,self.lineCounter=0,150
televisionMediaSwitch(self)
        end
    end
end
function device:StopPlayMedia()
    self.clip,self.playing,self.stopCounter=nil,false,150
    televisionMediaSwitch(self)
end
function device:updateMediaPlaying()
    if self.stopCounter then
        self.stopCounter=float(self.stopCounter-step())
        if self.stopCounter<=0 then self.stopCounter=nil self.playing=false end
        return
    end
    if not self.playing or not self:hasMedia() then return end
    if not self.IsTurnedOn then self:StopPlayMedia() return end
    if not self.clip then return end
    self.lineCounter=float(self.lineCounter-step())
    if self.lineCounter>0 then return end
    local line=self.clip:getLine(self.nextLine)
    if not line then self:StopPlayMedia() return end
    local text=line:getTranslatedText() or ''
    self.lineCounter=math.min(300,math.max(90,float(float(utfLength(text)/10)*60)))
    self.nextLine=self.nextLine+1
    self.currentMediaLine,self.currentMediaColor=text,line:getColor()
    local parent=self.parent
    if self.DeviceVolume>0 and line:getCodes() and parent and parent.getX and parent.getY and parent.getZ then
        api.fire('OnDeviceText',line:getTextGuid(),line:getCodes(),parent:getX(),parent:getY(),parent:getZ(),text,parent)
    end
end

local radioMethods={}
api.portableTalker=radioMethods
-- WaveSignalDevice's player-specific overload uses only attached private
-- receivers. A carried item must be equipped to put text on that actor.
function api.radioPlayerText(obj,player,line,r,g,b,guid,codes,distance)
    if player~=nil and not api.isPreviewPlayer(player) then return end
    local d=api.attachedRadioDevice(obj)
    if not d or d:getDeviceVolume()<=0 then return end
    if not ZomboidRadio.isStaticSound(line) then d:doReceiveSignal(distance) end
    if not player or not player:isLocalPlayer() or player:hasTrait(CharacterTrait.DEAF) then return end
    local carried=d:isInventoryDevice()
    local chat
    if carried then
        if player:isEquipped(obj) then chat=player:getChatElement() end
    elseif api.isWaveReceiver(obj) or d:isVehicleDevice() then chat=obj:getChatElement() end
    if chat then
        local font=UIFont or api.enumClass('zombie.ui.UIFont')
        chat:addChatLine(line,r,g,b,font.Medium,d:getDeviceVolumeRange(),
'default',true,true,true,not carried,not carried,true)
    end
    if codes~=nil then api.fire('OnDeviceText',guid,codes,-1,-1,-1,line,obj) end
end
local function deviceData(item)
    local d=item.radio
    -- The shared item projection adds its common read-only accessors on
    -- container attachment. Drop those shadows only on this VM's device.
    if rawget(d,'getParent')~=nil then
        for k in pairs(device) do rawset(d,k,nil) end
    end
    return d
end
function radioMethods:setDeviceData(d)
    assert(d==nil or getmetatable(d)==dataMT)
    if self.radio then self:getDeviceData():cleanSoundsAndEmitter() end
    self.radio=d or DeviceData.new(self)
    self.radio:setParent(self)
    self.radio.presets=self.radio.presets or {}
end
function radioMethods:setDelta(value) self:getDeviceData():setPower(value) end
function radioMethods:doReceiveSignal(distance) self:getDeviceData():doReceiveSignal(distance) end
function radioMethods:AddDeviceText(msg,r,g,b,guid,codes,distance,playerDistance)
    if type(r)=='string' then return api.radioPlayerText(self,msg,r,g,b,guid,codes,distance,playerDistance) end
    local stringLine=type(msg)=='string'
    local line=stringLine and msg or msg:getText()
    if not ZomboidRadio.isStaticSound(line) then self:doReceiveSignal(distance) end
    local player,d=self:getPlayer(),self:getDeviceData()
    if not player or d:getDeviceVolume()<=0 then return end
    if stringLine then
        if player.hasTrait and CharacterTrait and player:hasTrait(CharacterTrait.DEAF) then return end
        if player.SayRadio and UIFont then
player:SayRadio(line,r,g,b,UIFont.Medium,d:getDeviceVolumeRange(),d:getChannel(),'radio')
        end
    end
    if codes then api.fire('OnDeviceText',guid,codes,-1,-1,-1,msg,self) end
end
function radioMethods:OnAddedToContainer(inv)
    if not inv or (inv:getType() or ''):lower()~='floor' then self:getDeviceData():setParent(self) end
end
function radioMethods:setCanBeEquipped(token)
    if token then assert(ItemBodyLocation.get(token)==token) end
    self.equipLocation=token and tostring(token)
end
function radioMethods:getClothingExtraSubmenu()
    local script=self:getScriptItem()
    return script and script[16] and script[16].clothingExtraSubmenu
end
function radioMethods:ReadFromWorldSprite(name)
    if type(name)~='string' or not name:find('%S') then return false end
    local sprite=IsoSpriteManager.instance.namedMap:get(name)
    local properties=sprite and sprite:getProperties()
    if not properties or not properties:has('IsMoveAble') then return false end
    if properties:has('CustomItem') then self.customItem=properties:get('CustomItem') end
    self.worldSprite=name
    return true
end
function radioMethods:getWorldSprite() return self.worldSprite end
function radioMethods:setWorldSprite(name)
    assert(name==nil or type(name)=='string')
    self.worldSprite=name
end
function api.radioDetails(item,inserted,indoor,disabled,active,headphones)
    local d=initialize(assert(item.radio),item)
    d.IsPortable=true
    d.noTransmit,d.playing=disabled,active
    d.HeadphoneType=headphones
    d.inserted,d.indoorRange=inserted,indoor
    if inserted>=0 then d.mediaItem='Base.Disc_Retail' end
    for _,row in ipairs(d.presets) do d.stations.entries:add(PresetEntry.new(row[1],row[2])) end
    item.getSquare,item.getDeviceData=location,deviceData
    for key,f in pairs(radioMethods) do item[key]=f end
    local script=api.itemMethods.getScriptItem(item)
    if script and script[16] then item.equipLocation=script[16].equipLocationId end
end
"#;

const BROADCASTS: &str = r#"
-- A script channel is local to this VM. It never imports dialogue, registers
-- a listener with a host or submits a packet to any connected player.
local api,float,utfLength=...
local network=getZomboidRadio()
local function int(v)
    assert(type(v)=='number' and v%1==0 and v>=-2147483648 and v<=2147483647,'invalid station integer')
    return math.floor(v)
end
local function trunc(v) if v<0 then return math.ceil(v) end return math.floor(v) end
local function wrap(v) return (v+2147483648)%4294967296-2147483648 end
local function remainder(v,n) return v-n*trunc(v/n) end
local function object(methods,record)
    return setmetatable(record,{__index=methods,__metatable=false})
end
RadioAPI={}
do
    local singleton
    function RadioAPI.hasInstance() return singleton~=nil end
    function getRadioAPI()
        if RadioAPI.hasInstance() then return RadioAPI.getInstance() end
    end
    function RadioAPI.getInstance()
        if not singleton then singleton=object(RadioAPI,{}) end
        return singleton
    end
    function RadioAPI.timeToTimeStamp(days,hours,minutes)
        -- This public helper uses days * 24. The manager uses full days in minutes.
        return wrap(int(days)*24+int(hours)*60+int(minutes))
    end
    function RadioAPI.timeStampToDays(stamp) return trunc(int(stamp)/1440) end
    function RadioAPI.timeStampToHours(stamp) return remainder(trunc(int(stamp)/60),24) end
    function RadioAPI.timeStampToMinutes(stamp) return remainder(int(stamp),60) end
    function RadioAPI:getChannels(category)
        local channels=network:GetChannelList(category)
        local result={}
        if channels then
local it=channels:entrySet():iterator()
while it:hasNext() do
    local row=it:next()
    result[row:getKey()]=row:getValue()
end
        end
        return result
    end
end
RadioLine={}
function RadioLine.new(text,r,g,b,fx)
    return object(RadioLine,{text=text or '<!text missing!>',r=float(r),g=float(g),b=float(b),effects=fx or '',air=-1})
end
function RadioLine:getR() return self.r end
function RadioLine:getG() return self.g end
function RadioLine:getB() return self.b end
function RadioLine:getText() return self.text end
function RadioLine:setText(text) self.text=text end
function RadioLine:getEffectsString() return self.effects end
function RadioLine:getAirTime() return self.air end
function RadioLine:isCustomAirTime() return self.air>0 end
function RadioLine:setAirTime(seconds) self.air=float(seconds) end
RadioBroadCast={}
do
    local pause=RadioLine.new('~',0.5,0.5,0.5)
    function RadioBroadCast.new(id,start,finish)
        return object(RadioBroadCast,{id=id,start=int(start),finish=int(finish),lines=ArrayList.new(),cursor=0})
    end
    function RadioBroadCast:getID() return self.id end
    function RadioBroadCast:getStartStamp() return self.start end
    function RadioBroadCast:getEndStamp() return self.finish end
    function RadioBroadCast:getCurrentLineNumber() return self.cursor end
    function RadioBroadCast:setCurrentLineNumber(n) self.cursor=math.max(0,int(n)) end
    function RadioBroadCast:setPreSegment(value) self.pre=value end
    function RadioBroadCast:setPostSegment(value) self.post=value end
    function RadioBroadCast:resetLineCounter(children)
        self.cursor=0
        if children~=false then
if self.pre then self.pre:resetLineCounter(false) end
if self.post then self.post:resetLineCounter(false) end
        end
    end
    function RadioBroadCast:getLines() return self.lines end
    function RadioBroadCast:AddRadioLine(value) if value then self.lines:add(value) end end
    function RadioBroadCast:getCurrentLine()
        if self.cursor>=0 and self.cursor<self.lines:size() then return self.lines:get(self.cursor) end
    end
    function RadioBroadCast:PeekNextLineText()
        if self.cursor<0 or self.cursor>=self.lines:size() then return 'None' end
        local line=self:getCurrentLine()
        return line and line:getText() or 'Error'
    end
    local function nextLine(segment,children,seen,depth)
        assert(not seen[segment] and depth<64,'recursive radio segment')
        seen[segment]=true
        if children and not segment.before and segment.pre and segment.cursor==0 then
local line=nextLine(segment.pre,true,seen,depth+1)
if line then return line end
segment.before=true
return pause
        end
        local line=segment:getCurrentLine()
        if not children or line or not segment.post then
segment.cursor=wrap(segment.cursor+1)
return line
        end
        if not segment.after then segment.after=true; return pause end
        return nextLine(segment.post,true,seen,depth+1)
    end
    function RadioBroadCast:getNextLine(children)
        return nextLine(self,children~=false,{},0)
    end
end
RadioScriptEntry={}
function RadioScriptEntry.new(name,delay,low,high)
    local row=object(RadioScriptEntry,{})
    row:setChanceMin(low or 0)
    row:setChanceMax(high or 100)
    row:setScriptName(name)
    row:setDelay(delay)
    return row
end
function RadioScriptEntry:getChanceMin() return self.low end
function RadioScriptEntry:getChanceMax() return self.high end
function RadioScriptEntry:setChanceMin(n) self.low=math.min(100,math.max(0,int(n))) end
function RadioScriptEntry:setChanceMax(n) self.high=math.min(100,math.max(0,int(n))) end
function RadioScriptEntry:getDelay() return self.delay end
function RadioScriptEntry:setDelay(n) self.delay=math.max(0,int(n)) end
function RadioScriptEntry:getScriptName() return self.name end
function RadioScriptEntry:setScriptName(name) self.name=name end
RadioScript={ExitOption={}}
do
    local exit=RadioScript.ExitOption
    function exit.new(name,chance,delay)
        return object(exit,{name=name,chance=int(chance),delay=int(delay)})
    end
    function exit:getScriptname() return self.name end
    function exit:getChance() return self.chance end
    function exit:getStartDelay() return self.delay end
    function RadioScript.new(name,low,high,id)
        return object(RadioScript,{name=name,low=int(low),high=int(high),guid=id or getRandomUUID(),
day=0,start=0,stamp=0,aired=false,options=ArrayList.new(),programs=ArrayList.new()})
    end
    function RadioScript:GetName() return self.name end
    function RadioScript:GetGUID() return self.guid end
    function RadioScript:getStartDayStamp() return self.start end
    function RadioScript:getStartDay() return self.day end
    function RadioScript:getLoopMin() return self.low end
    function RadioScript:getLoopMax() return self.high end
    function RadioScript:getCurrentBroadcast() return self.current end
    function RadioScript:getBroadcastList() return self.programs end
    function RadioScript:getExitOptions() return self.options end
    function RadioScript:clearExitOptions() self.options:clear() end
    function RadioScript:setStartDayStamp(day) self.day,self.start=int(day),wrap(day*1440) end
    function RadioScript:Reset() self.current,self.aired=nil,false end
    function RadioScript:getValidAirBroadcast()
        local active=self.current
        if not self.aired and active and self.stamp>=active:getStartStamp() and self.stamp<active:getEndStamp() then
self.aired=true
return active
        end
    end
    local function nextProgram(self,update)
        if self.current and self.current:getEndStamp()>self.stamp then return self.current end
        for i=0,self.programs:size()-1 do
local program=self.programs:get(i)
if program:getEndStamp()>self.stamp then
    if update then self.aired=false end
    return program
end
        end
    end
    function RadioScript:getValidAirBroadcastDebug() return nextProgram(self,false) end
    function RadioScript:getBroadcastWithID(id)
        for i=0,self.programs:size()-1 do
local program=self.programs:get(i)
if program:getID()==id then
    self.current,self.aired=program,true
    return program
end
        end
    end
    function RadioScript:UpdateScript(stamp)
        self.stamp=wrap(int(stamp)-self.start)
        self.current=nextProgram(self,true)
        return self.current~=nil
    end
    function RadioScript:getNextScript()
        local draw,offset=ZombRand(100),0
        for i=0,self.options:size()-1 do
local option=self.options:get(i)
local last=wrap(offset+option:getChance())
if draw>=offset and draw<last then return option end
offset=last
        end
    end
    function RadioScript:AddBroadcast(program,ignore)
        if not program or not program:getID() then return end
        if not ignore then
local lo=program:getStartStamp()
if lo<0 or program:getEndStamp()<=lo then return end
local n=self.programs:size()
if n>0 and self.programs:get(n-1):getEndStamp()>lo then return end
        end
        self.programs:add(program)
    end
    function RadioScript:AddExitOption(name,chance,delay)
        local total=int(chance)
        for i=0,self.options:size()-1 do total=wrap(total+self.options:get(i):getChance()) end
        if total<=100 then self.options:add(exit.new(name,chance,delay)) end
    end
end
-- Active transmissions target only explicitly registered script devices.
-- Retained player observations and the native lobby channel list stay immutable.
local manager
local receivers,talkers
local days,lastHour=0,getGameTime():getHour()
local function bool(v) assert(type(v)=='boolean'); return v end
function ZomboidRadio.hasInstance() return network~=nil end
network.clone=api.scriptData.radioClone
function network:getDevices()
    if not receivers then receivers=ArrayList.new() end
    return receivers
end
function network:getBroadcastDevices()
    if not talkers then talkers=ArrayList.new() end
    return talkers
end
function network:RegisterDevice(value)
    local all=self:getDevices()
    if value and not all:contains(value) then all:add(value) end
end
function network:UnRegisterDevice(value)
    if value then self:getDevices():remove(value) end
end
function network:setHasRecievedServerData(on) self.hasRecievedServerData=bool(on) end
function network:setDisableBroadcasting(on) ZomboidRadio.disableBroadcasting=bool(on) end
function network:getDisableBroadcasting() return ZomboidRadio.disableBroadcasting==true end
function network:setDisableMediaLineLearning(on) RecordedMedia.disableLineLearning=bool(on) end
function network:getDisableMediaLineLearning() return RecordedMedia.disableLineLearning==true end
function network:WriteRadioServerDataPacket(writer)
    local list=self:getFullChannelList()
    local groups=list:entrySet():iterator()
    writer:putInt(list:size())
    while groups:hasNext() do
        local group=groups:next()
        local rows=group:getValue()
        writer:putUTF(group:getKey())
        writer:putInt(rows:size())
        local it=rows:entrySet():iterator()
        while it:hasNext() do
local row=it:next()
writer:putInt(row:getKey())
writer:putUTF(row:getValue())
        end
    end
    writer:putBoolean(ZomboidRadio.postRadioSilence==true)
end
function network:scrambleString(message,intensity,keepTags,replacement)
    self.hasAppliedInterference=false
    if int(intensity)<=0 then return message end
    local function noise() return replacement or self:getRandomBzztFzzt() end
    if intensity>=100 then return noise() end
    self.hasAppliedInterference=true
    local out,last={},false
    local function push(text)
        if ZombRand(100)>intensity then out[#out+1]=text..' '; last=false
        elseif not last then out[#out+1]=noise()..' '; last=true end
    end
    if keepTags then
        local start,open=1,false
        for i=1,#message do
local c=message:sub(i,i)
if open then
    if c==']' then out[#out+1]=message:sub(start,i); start,open=i+1,false end
elseif c=='[' or i>1 and c:match('%s') and not message:sub(i-1,i-1):match('%s') then
    push(message:sub(start,i-1))
    open=c=='['
    start=open and i or i+1
end
        end
        if start<=#message then out[#out+1]=message:sub(start) end
    else
        if message=='' or message:match('^%s+%S') then push('') end
        for word in message:gmatch('%S+') do push(word) end
    end
    return table.concat(out)
end
function ZomboidRadio.ObfuscateChannelCheck(channel)
    if not channel:isVanilla() then return end
    local f=channel:GetFrequency()
    if f==200 or f==201 or f==204 or f==93200 or f==98000 or f==101200 then channel:setLouisvilleObfuscate(true) end
end
RadioChannel={}
local dynamic=setmetatable({},{__mode='k'})
DynamicRadioChannel={}
function DynamicRadioChannel.new(name,freq,category,guid)
    local channel=RadioChannel.new(name,freq,category,guid)
    dynamic[channel]=true
    return channel
end
function RadioChannel.new(name,freq,category,guid)
    return object(RadioChannel,{name=name,frequency=int(freq),category=category,guid=guid or getRandomUUID(),
        television=category==ChannelCategory.Television,scripts={},listening=false,timeSynced=false,
        loop=1,limit=1,counter=0,multiplier=1,lastLine='',obfuscate=false})
end
function RadioChannel:getGUID() return self.guid end
function RadioChannel:GetName() return self.name end
function RadioChannel:GetFrequency() return self.frequency end
function RadioChannel:GetCategory() return self.category end
function RadioChannel:IsTv() return self.television end
function RadioChannel:getCurrentScript() return self.script end
function RadioChannel:getAiringBroadcast() return self.airing end
function RadioChannel:getLastAiredLine() return self.lastLine end
function RadioChannel:getCurrentScriptLoop() return self.loop end
function RadioChannel:getCurrentScriptMaxLoops() return self.limit end
function RadioChannel:getLastBroadcastID() return self.lastId end
function RadioChannel:getRadioData() return self.radioData end
function RadioChannel:setRadioData(data) self.radioData=data end
function RadioChannel:isTimeSynced() return self.timeSynced end
function RadioChannel:setTimeSynced(on) self.timeSynced=bool(on) end
function RadioChannel:isVanilla() return self.radioData==nil or self.radioData:isVanilla() end
function RadioChannel:setLouisvilleObfuscate(on) self.obfuscate=bool(on) end
function RadioChannel:setAiringBroadcast(program) self.airing=program end
function RadioChannel:getAirCounterMultiplier() return self.multiplier end
function RadioChannel:setAirCounterMultiplier(value) self.multiplier=math.min(10,math.max(float(0.1),float(value))) end
function RadioChannel:AddRadioScript(script)
    if script and not self.scripts[script:GetName()] then self.scripts[script:GetName()]=script end
end
function RadioChannel:getRadioScript(name) return self.scripts[name] end
function RadioChannel:LoadAiringBroadcast(id,line)
    if dynamic[self] or not self.script then return end
    self.airing=self.script:getBroadcastWithID(id)
    if int(line)<0 then self.lastId,self.airing=id,nil
    elseif self.airing then
        self.airing:resetLineCounter()
        self.airing:setCurrentLineNumber(line)
        self.counter,self.listening=120,true
    end
end
function RadioChannel:GetPlayerIsListening() return self.listening end
function RadioChannel:SetPlayerIsListening(on)
    self.listening=bool(on)
    if on and not self.airing and self.script then
        self.airing=self.script:getValidAirBroadcast()
        if self.airing then self.airing:resetLineCounter() end
        self.counter=0
    end
end
function RadioChannel:setActiveScriptNull() self.script,self.airing=nil,nil end
function RadioChannel:setActiveScript(name,day,loop,limit)
    local value=self.scripts[name]
    if not value then return end
    api.radioScheduled=true
    self.script=value
    value:Reset()
    value:setStartDayStamp(day)
    self.loop=int(loop or 1)
    limit=int(limit or -1)
    if limit==-1 then
        local low,high=value:getLoopMin(),value:getLoopMax()
        limit=low<high and ZombRand(low,high) or low
    end
    self.limit=limit
end
local function advance(self,day)
    if self.loop<self.limit then
        self.loop=self.loop+1
        self.script:Reset()
        self.script:setStartDayStamp(day)
    else
        local nextScript=self.script:getNextScript()
        self.script=nil
        if nextScript then self:setActiveScript(nextScript:getScriptname(),wrap(day+nextScript:getStartDelay())) end
    end
end
function RadioChannel:UpdateScripts(stamp,day)
    self.listening=false
    if self.script and not self.script:UpdateScript(stamp) then advance(self,wrap(int(day)+1)) end
end
function network:getGameMode() return GameMode.Server end
function network:computerize(text)
    return (text:gsub('%a',function(c) return ZombRand(2)==0 and c:lower() or c:upper() end))
end
local function distorted(self,text,signal,dist)
    local edge=float(signal*float(0.9))
    if edge<signal and dist>edge then
        local fraction=float(float(dist-edge)/float(signal-edge))
        local amount=math.min(2147483647,trunc(float(100*fraction)))
        self.hasAppliedRangeDistortion=true
        return self:scrambleString(text,amount,false)
    end
    return text
end
local function distance(x,y,sx,sy)
    local dx,dy=wrap(x-sx),wrap(y-sy)
    return math.min(2147483647,math.floor(math.sqrt(dx*dx+dy*dy)))
end
function network:DistributeTransmission(sx,sy,hz,text,guid,codes,r,g,b,signal,tv)
    if not receivers then return end
    local copy={}
    for i=0,receivers:size()-1 do copy[i+1]=receivers:get(i) end
    for _,item in ipairs(copy) do
        if not api.isWaveReceiver(item) or item:getSquare() then
local d=api.attachedRadioDevice(item)
if d and d:getIsTurnedOn() and d:isTelevision()==tv then
    if d:isPlayingMedia() or d:isNoTransmit() then return end
    if d:getChannel()==hz then
        local x,y=math.floor(item:getX()),math.floor(item:getY())
        if signal==-1 or x~=sx and y~=sy then
            if signal>0 then
                self.hasAppliedRangeDistortion=false
                text=distorted(self,text,signal,distance(x,y,sx,sy))
            end
            if codes~=nil and d:getDeviceVolume()>0 then
                api.fire('OnDeviceText',guid,codes,item:getX(),item:getY(),item:getZ(),text,item)
            end
        end
    end
end
        end
    end
end
local function weather(self,text,signal)
    local amount=getClimateManager():getWeatherInterference()
    if amount<=0 then return text end
    return self:scrambleString(text,trunc(float(amount*100)),signal==-1)
end
local function transmit(self,sx,sy,hz,text,guid,codes,r,g,b,signal,tv,scheduled)
    int(sx) int(sy) int(hz) int(signal) bool(tv)
    if not tv then
        self.hasAppliedInterference=false
        text=weather(self,text,signal)
        if self.hasAppliedInterference then r,g,b,codes=0.5,0.5,0.5,'' end
    end
    if scheduled and not tv then scheduled[hz]={text,codes,r,g,b} end
    self:DistributeTransmission(sx,sy,hz,text,guid,codes,r,g,b,signal,tv)
end
function network:SendTransmission(...)
    local n=select('#',...)
    if n==4 then
        local sx,sy,message,strength=...
        local color=message:getTextColor()
        return self:SendTransmission(sx,sy,message:getRadioChannel(),message:getText(),nil,nil,
color.r,color.g,color.b,strength,false)
    end
    assert(n==11 or n==12,'invalid script broadcast')
    local sx,sy,hz,text,guid,codes,r,g,b,signal,tv=select(n-10,...)
    transmit(self,sx,sy,hz,text,guid,codes,r,g,b,signal,tv)
end
local function deliver(channel,line,scheduled,hz)
    if not receivers and not scheduled or network:getDisableBroadcasting() then return end
    local text,codes=line:getText(),line:getEffectsString()
    local r,g,b=line:getR(),line:getG(),line:getB()
    if channel.obfuscate and ZomboidRadio.louisvilleObfuscation then
        text=network:scrambleString(text,85,true)
        r,g,b,codes=0.7,0.5,0.5,''
    end
    transmit(network,0,0,hz or channel:GetFrequency(),text,nil,codes,r,g,b,-1,channel:IsTv(),scheduled)
end
local function advanceChannel(self,scheduled,hz)
    if not self.airing then return end
    self.counter=float(self.counter-float(1.25*getGameTime():getMultiplier()))
    if self.counter>=0 then return end
    local line=self.airing:getNextLine()
    if not line then
        self.lastId=self.airing:getID()
        self.airing,self.listening=nil,false
        return
    end
    self.lastLine=line:getText()
    if line:isCustomAirTime() then self.counter=float(line:getAirTime()*60)
    else
        local duration=float(float(utfLength(self.lastLine)/10)*60)
        self.counter=float(math.max(90,math.min(300,duration))*self.multiplier)
    end
    deliver(self,line,scheduled,hz)
end
function RadioChannel:update() advanceChannel(self) end
RadioScriptManager={}
function RadioScriptManager.hasInstance() return manager~=nil end
function RadioScriptManager.getInstance()
    if not manager then manager=object(RadioScriptManager,{channels=LinkedHashMap.new(),list=ArrayList.new(),stamp=0}) end
    return manager
end
function RadioScriptManager:reset() manager=nil end
function RadioScriptManager:getChannels() return self.channels end
function RadioScriptManager:getChannelsList()
    self.list:clear()
    self.list:addAll(self.channels:values())
    return self.list
end
function RadioScriptManager:getRadioChannel(id)
    local it=self.channels:values():iterator()
    while it:hasNext() do
        local station=it:next()
        if station:getGUID()==id then return station end
    end
end
function RadioScriptManager:getCurrentTimeStamp() return self.stamp end
function RadioScriptManager:simulateChannelUntil(frequency,untilDay,force)
    local channel=self.channels:get(int(frequency))
    if not channel or channel:isTimeSynced() and not force then return end
    for i=0,int(untilDay)-1 do
        channel:UpdateScripts(self.stamp,wrap(i*1440))
        if not channel:getCurrentScript() then break end
    end
    channel:setTimeSynced(true)
end
function RadioScriptManager:simulateScriptsUntil(untilDay,force)
    local it=self.channels:values():iterator()
    while it:hasNext() do self:simulateChannelUntil(it:next():GetFrequency(),untilDay,force) end
end
function RadioScriptManager:PlayerListensChannel(freq,on,tv)
    local channel=self.channels:get(int(freq))
    if channel and channel:IsTv()==tv then channel:SetPlayerIsListening(on) end
end
function RadioScriptManager:AddChannel(channel,overwrite)
    if not channel then return end
    local freq=channel:GetFrequency()
    if self.channels:containsKey(freq) and not overwrite then return end
    if channel:getCurrentScript() then api.radioScheduled=true end
    local category=channel:GetCategory():name()
    network:addChannelName(channel:GetName(),freq,category,overwrite==true)
    self.channels:put(freq,channel)
end
function RadioScriptManager:RemoveChannel(freq)
    if self.channels:remove(int(freq)) then network:removeChannelName(freq) end
end
function RadioScriptManager:UpdateScripts(day,hour,minute)
    self.stamp=wrap(int(day)*1440+int(hour)*60+int(minute))
    local it=self.channels:values():iterator()
    while it:hasNext() do it:next():UpdateScripts(self.stamp,day) end
end
function RadioScriptManager:update()
    local it=self.channels:values():iterator()
    while it:hasNext() do it:next():update() end
end
function RadioScriptManager:Save(out)
    local it=self.channels:entrySet():iterator()
    while it:hasNext() do
        local pair=it:next()
        local channel=pair:getValue()
        local script=channel:getCurrentScript()
        local airing=channel:getAiringBroadcast()
        local current=airing and airing:getID() or channel:getLastBroadcastID() or 'none'
        out:write(table.concat({pair:getKey(),channel:getCurrentScriptLoop(),channel:getCurrentScriptMaxLoops(),
script and script:GetName() or 'none',script and script:getStartDay() or -1,
current,airing and airing:getCurrentLineNumber() or -1},','))
        out:write('\r\n')
    end
end
function RadioScriptManager:Load(lines)
    local rows={}
    local function number(s)
        assert(s:match('^[+-]?%d+$'),'invalid channel number')
        return int(tonumber(s))
    end
    for i=0,lines:size()-1 do
        local s=lines:get(i)
        if s and s:find('%S') then
local fields={}
for field in (s:match('^%s*(.-)%s*$')..','):gmatch('(.-),') do fields[#fields+1]=field end
local channel=self.channels:get(number(fields[1]))
if channel then
    local row={channel=channel}
    if #fields==7 then
        if fields[4]~='none' then
            row.name,row.day,row.loop,row.limit=fields[4],number(fields[5]),number(fields[2]),number(fields[3])
        end
        if fields[6]~='none' then row.program,row.line=fields[6],number(fields[7]) end
    end
    rows[#rows+1]=row
end
        end
    end
    for _,row in ipairs(rows) do
        row.channel:setTimeSynced(true)
        if row.name then row.channel:setActiveScript(row.name,row.day,row.loop,row.limit) end
        if row.program then row.channel:LoadAiringBroadcast(row.program,row.line) end
    end
end
-- The detached schedule uses the channel file's two headers and seven
-- fields in memory. Only explicit VM registrations participate in playback.
local image
function network:Save()
    if not manager then return end
    local parts={}
    local function append(_,s) parts[#parts+1]=s end
    manager:Save({write=append})
    local nextImage={days=days,lv=ZomboidRadio.louisvilleObfuscation==true,lines=table.concat(parts)}
    if not image or image.days~=days or image.lv~=nextImage.lv or image.lines~=nextImage.lines then
        image=nextImage
    end
    self:getRecordedMedia():save()
end
function network:Load()
    if not image then return false end
    self:getRecordedMedia():load()
    local records=ArrayList.new()
    for line in image.lines:gmatch('[^\r\n]+') do records:add(line) end
    local target=self:getScriptManager()
    local it=target:getChannels():values():iterator()
    while it:hasNext() do it:next():setActiveScriptNull() end
    target:Load(records)
    days,ZomboidRadio.louisvilleObfuscation=image.days,image.lv
    return true
end
-- Program documents and OnLoadRadioScripts are VM-local. The signed
-- station list supplies names and frequencies for unscripted channels.
local roster,silent=api.scriptChannelRoster,api.scriptRadioSilence
api.scriptChannelRoster,api.scriptRadioSilence=nil,nil
local vanilla=setmetatable({},{__mode='k'})
RadioData={}
function RadioData.new(path)
    assert(path==nil or type(path)=='string','invalid radio source name')
    return object(RadioData,{xmlFilePath=path,radioChannels=ArrayList.new(),translationDataList=ArrayList.new()})
end
function RadioData:getRadioChannels() return self.radioChannels end
function RadioData:isVanilla() return vanilla[self]==true end
function api.markRadioSource(source) vanilla[source]=true end
local function loadRoster(target)
    if not roster then return end
    local data=RadioData.new(nil)
    vanilla[data]=true
    for _,row in ipairs(roster) do
        local kind=ChannelCategory[row[1]]
        if kind then
local channel=RadioChannel.new(row[3],row[2],kind)
channel:setRadioData(data)
data:getRadioChannels():add(channel)
ZomboidRadio.ObfuscateChannelCheck(channel)
if not target:getChannels():containsKey(row[2]) then target:AddChannel(channel,true) end
        else network:addChannelName(row[3],row[2],row[1],false) end
    end
end
local initializeMedia=api.initializeRecordedMedia
local starting=false
function network:Init(version)
    version=int(version)
    assert(not starting,'recursive radio initialization')
    starting=true
    local fresh=version==-1
    ZomboidRadio.postRadioSilence=false
    RadioAPI.getInstance()
    initializeMedia()
    lastHour=getGameTime():getHour()
    local target=self:getScriptManager()
    api.loadRadioPrograms(target)
    loadRoster(target)
    api.fire('OnLoadRadioScripts',target,fresh)
    if fresh or not self:Load() then
        local months=math.max(0,getSandboxOptions():getTimeSinceApo()-1)
        days=trunc(float(months*30.5))
        if not fresh then days=wrap(days+getGameTime():getNightsSurvived()) end
    end
    if days>0 then target:simulateScriptsUntil(days,fresh) end
    ZomboidRadio.postRadioSilence=silent==true or days>14
    starting=false
end
function api.initializeRecordedMedia(fresh)
    network:Init(fresh and -1 or 251)
end
function network:Reset()
    if manager then manager:reset() end
    days,lastHour=0,getGameTime():getHour()
    receivers,talkers=nil,nil
end
function network:getDaysSinceStart() return days end
function network:getScriptManager() return RadioScriptManager.getInstance() end
function network:PlayerListensChannel(freq,on,tv)
    if manager then manager:PlayerListensChannel(freq,on,tv) end
end
function network:UpdateScripts(hour,minute)
    if hour==0 and lastHour~=0 then days=wrap(days+1) end
    lastHour=hour
    if manager then
        manager:UpdateScripts(days,hour,minute)
        if not manager:getChannels():isEmpty() then self:Save() end
    end
end
function network:update()
    api.scriptData.radioLocation(self)
    if days>14 then ZomboidRadio.postRadioSilence=true end
    if manager then manager:update() end
end
-- Called by the host only at an active simulation step. A direct script
-- SendTransmission or RadioChannel:update has no native delivery table.
function api.advanceStationScripts(listeners)
    local output={}
    local active=false
    if manager and not GameTime.isGamePaused() then
        local it=manager:getChannels():entrySet():iterator()
        while it:hasNext() do
local row=it:next()
local hz,station=row:getKey(),row:getValue()
if station:GetFrequency()==hz and station:getCurrentScript() then
    active=true
    local live=listeners[hz] and not station:IsTv()
    if live then station:SetPlayerIsListening(true) end
    advanceChannel(station,live and output or nil,hz)
elseif station:getAiringBroadcast() then
    active=true
    advanceChannel(station)
end
        end
        api.radioScheduled=active
    end
    return output
end
local refresh,last,stamp=api.replaceTime,nil,nil
function api.replaceTime(now)
    refresh(now)
    if GameTime.isGamePaused() then return end
    local clock=getGameTime()
    local age=clock:getWorldAgeHours()
    if age==last then return end
    last=age
    local minute=clock:getMinutesStamp()
    if minute~=stamp then
        stamp=minute
        network:UpdateScripts(clock:getHour(),clock:getMinutes())
    end
    if days>14 then ZomboidRadio.postRadioSilence=true end
    if not api.radioScheduled then network:update() end
end
"#;

const WAVE_OBJECTS: &str = r#"
-- Only script-created objects may be registered here. Receiver state, inventories
-- and buffers are local to this interpreter, independent of the server roster.
local api,float=...
local network=getZomboidRadio()
local receivers=setmetatable({},{__mode='k'})
local jukes=setmetatable({},{__mode='k'})
local cache={}
local wave,tv={},{}
IsoWaveSignal={}
IsoRadio={}
IsoTelevision=IsoTelevision or {}
IsoJukebox={}
function IsoWaveSignal.Reset() cache={} end
function api.isWaveReceiver(v) return receivers[v]~=nil end
function wave:cloneDeviceDataFromItem(name)
    if not name then return end
    if not cache[name] then
        local v=InventoryItemFactory.CreateItem(name)
        if not v or not api.editablePreview(v) or not v.radio then return end
        cache[name]=v:getDeviceData()
    end
    return cache[name]:getClone()
end
wave.playerWithinBounds=api.scriptData.waveBounds
function wave:getDeviceData() return receivers[self].data end
function wave:setDeviceData(data)
    local state=assert(receivers[self])
    if data then assert(api.localRadioData(data),'invalid radio data') end
    if state.data then state.data:cleanSoundsAndEmitter() end
    state.data=data or DeviceData.new(self)
    state.data:setParent(self)
end
function wave:getDelta() return self:getDeviceData():getPower() end
function wave:setDelta(n) self:getDeviceData():setPower(n) end
-- A placed receiver owns the local chat element. A carried receiver
-- forwards incoming text to its wearer and never becomes a second speaker.
local talker={}
function talker:HasPlayerInRange()
    local state=receivers[self]
    return state~=nil and state.inRange==true
end
function talker:IsSpeaking()
    local state=receivers[self]
    return state~=nil and state.chat:IsSpeaking()
end
function talker:getSayLine()
    local state=receivers[self]
    if state then return state.chat:getSayLine() end
end
function talker:Say(line)
    if receivers[self] then self:AddDeviceText(line,1,1,1,nil,nil,-1,false) end
end
for name,method in pairs(talker) do wave[name],api.portableTalker[name]=method,method end
api.portableTalker=nil
function wave:getChatElement() return receivers[self].chat end
function wave:hasChatToDisplay() return self:getChatElement():getHasChatToDisplay() end
function wave:getTalkerType() return self:getChatElement():getTalkerType() end
function wave:setTalkerType(kind) self:getChatElement():setTalkerType(kind or '') end
function wave:AddDeviceText(line,r,g,b,guid,codes,distance,attract)
    if type(r)=='string' then return api.radioPlayerText(self,line,r,g,b,guid,codes,distance,attract) end
    local d=self:getDeviceData()
    if not d:getIsTurnedOn() then return end
    if not ZomboidRadio.isStaticSound(line) then d:doReceiveSignal(distance) end
    -- Dedicated dispatch has no per-player chat renderer.
    if d:getDeviceVolume()>0 and codes~=nil and self:getSquare() then
        api.fire('OnDeviceText',guid,codes,self:getX(),self:getY(),self:getZ(),line,self)
    end
end
function wave:update()
    local s=receivers[self]
    s.data:update(true,s.inRange)
    s.inRange=false
end
function wave:addToWorld()
    local s=assert(receivers[self])
    network:RegisterDevice(self)
    local cell=self:getCell()
    if cell then cell:addToStaticUpdaterObjectList(self) end
    s.enter(self)
end
function wave:removeFromWorld()
    local s=assert(receivers[self])
    network:UnRegisterDevice(self)
    if s.data then s.data:cleanSoundsAndEmitter() end
    local cell=self:getCell()
    if cell then cell:removeFromStaticUpdaterObjectList(self) end
    s.leave(self)
end
function wave:removeFromSquare()
    receivers[self].detach(self)
    self:setSquare(nil)
end
function wave:saveState(out)
    local d=self:getDeviceData()
    local rows=d:getDevicePresets():getPresets()
    out:putInt(rows:size())
    for i=0,rows:size()-1 do
        local v=rows:get(i)
        GameWindow.WriteString(out,v:getName())
        out:putInt(v:getFrequency())
    end
    out:put(d:getIsTurnedOn() and 1 or 0)
    out:putInt(d:getChannel())
    out:putFloat(d:getDeviceVolume())
end
local function stageWaveState(self,b)
    local count=b:getInt()
    assert(count>=0 and count<=65536 and count*6+9<=b:remaining(),'invalid wave-device preset count')
    local rows={}
    for i=1,count do rows[i]={api.objectWire.readString(b),b:getInt()} end
    local on,hz,volume=api.objectWire.readBool(b),b:getInt(),float(b:getFloat())
    return function()
        local d=self:getDeviceData()
        local stations=d:getDevicePresets()
        local existing=stations:getPresets()
        for i,row in ipairs(rows) do
if i<=existing:size() then
    local preset=existing:get(i-1)
    preset:setName(row[1])
    preset:setFrequency(row[2])
else stations:addPreset(row[1],row[2]) end
        end
        while existing:size()>count do stations:removePreset(count) end
        d:setTurnedOnRaw(on)
        d:setChannelRaw(hz)
        d:setDeviceVolumeRaw(volume)
    end
end
function api.waveState(obj)
    if receivers[obj] then return wave.saveState,stageWaveState end
end
function wave:loadState(source)
    local b=api.bufferCursor(source)
    local apply=stageWaveState(self,b)
    apply()
    source:position(b:position())
end
local function consumption(self)
    local s=receivers[self]
    if not s.data:getIsTurnedOn() then return 0 end
    if s.kind=='Television' then return float(0.03) end
    return s.data:getIsBatteryPowered() and 0 or float(0.01)
end
local function powered(self) return receivers[self]~=nil end
local function kind(self) return receivers[self].kind end
function tv:addTvScreenSprite(sprite) receivers[self].screens:add(sprite) end
function tv:clearTvScreenSprites() receivers[self].screens:clear() end
function tv:removeTvScreenSprite(sprite) receivers[self].screens:remove(sprite) end
local function screens(self,s)
    local sprite=self:getSprite()
    if s.sprite and s.sprite~=sprite then
        s.screens:clear()
        s.screen='OFFSCREEN'
    end
    s.ready,s.sprite,s.facing=true,sprite,nil
    if not sprite then return end
    if s.screens:isEmpty() and sprite:getName() then
        for offset=16,64,16 do
local alt=IsoSprite.getSprite(IsoSpriteManager.instance,sprite:getName(),offset)
if alt then self:addTvScreenSprite(alt) end
        end
    end
    local face=sprite:getProperties():get(IsoPropertyType.FACING)
    if face=='N' or face=='S' or face=='E' or face=='W' then s.facing=face end
end
local function setScreen(self,s,name)
    if name==s.screen and name~='ALTERNATESCREEN' then return end
    local n=s.screens:size()
    s.screen=name
    self.overlaySprite=nil
    if name=='TESTSCREEN' and n>0 then self.overlaySprite=s.screens:get(0)
    elseif name=='DEFAULTSCREEN' and n>1 then self.overlaySprite=s.screens:get(1)
    elseif name=='ALTERNATESCREEN' and n>=2 then
        if n==2 then self.overlaySprite=s.screens:get(1)
        else
s.index=s.index+1
if s.index<1 or s.index>=n then s.index=1 end
self.overlaySprite=s.screens:get(s.index)
        end
    end
end
function tv:updateTvScreen()
    local s=receivers[self]
    if not s.data:getIsTurnedOn() or s.screens:isEmpty() then setScreen(self,s,'OFFSCREEN')
    elseif not s.data:isReceivingSignal() and not s.data:isPlayingMedia() then setScreen(self,s,'TESTSCREEN')
    elseif s.screen~='ALTERNATESCREEN' then setScreen(self,s,'ALTERNATESCREEN') end
end
function tv:update()
    wave.update(self)
    local s=receivers[self]
    if not s.ready or s.sprite and s.sprite~=self:getSprite() then screens(self,s) end
    self:updateTvScreen()
end
function tv:isFacing(player)
    local sq=self:getSquare()
    if not (player and player.isLocalPlayer and player:isLocalPlayer() and self:getObjectIndex()~=-1
        and sq.isCanSee and sq:isCanSee(player.playerIndex) and player.getForwardIsoDirection) then return false end
    local side=receivers[self].facing
    local d,dirs=player:getForwardIsoDirection(),IsoDirections
    if side=='N' then return player:getY()<sq:getY() and (d==dirs.SW or d==dirs.S or d==dirs.SE)
    elseif side=='S' then return player:getY()>=sq:getY()+1 and (d==dirs.NW or d==dirs.N or d==dirs.NE)
    elseif side=='W' then return player:getX()<sq:getX() and (d==dirs.SE or d==dirs.E or d==dirs.NE)
    elseif side=='E' then return player:getX()>=sq:getX()+1 and (d==dirs.SW or d==dirs.W or d==dirs.NW) end
    return false
end
local function create(class,cell,sq,sprite)
    local self=IsoObject.new(cell,sq,sprite)
    local s={kind=class,enter=self.addToWorld,leave=self.removeFromWorld,detach=self.removeFromSquare,
        chat=ChatElement.new(self,5,'device'),inRange=false}
    receivers[self]=s
    for k,v in pairs(wave) do self[k]=v end
    if class=='IsoWaveSignal' then
        local name=self.getObjectName
        self.getObjectName=function(v) return name(v) end
    else
        self.getObjectName=kind
        self.couldBePoweredByGenerator=powered
        self.getGeneratorPowerConsumption=consumption
    end
    if class=='Television' then
        s.screens,s.index,s.screen=ArrayList.new(),0,'OFFSCREEN'
        for k,v in pairs(tv) do self[k]=v end
    end
    local properties=sprite and sprite:getProperties()
    local data=properties and self:cloneDeviceDataFromItem(properties:get('CustomItem'))
    if data then
        data:generatePresets()
        data:setDeviceVolume(ZombRandFloat(0.1,1))
        data:setRandomChannel()
        if ZombRand(100)<=35 and not getCore():isTutorial() then
data:setTurnedOnRaw(true)
if class=='Radio' then
    data:setInitialPower()
    if data:getIsBatteryPowered() and data:getPower()<=0 then data:setTurnedOnRaw(false) end
end
        end
    end
    self:setDeviceData(data)
    return self
end
function IsoWaveSignal.new(...) return create('IsoWaveSignal',...) end
function IsoRadio.new(...) return create('Radio',...) end
function IsoTelevision.new(...) return create('Television',...) end
local function write(self,b)
    local d=receivers[self].data
    b:put(d and 1 or 0)
    if d then d:save(b,true) end
end
local function stage(self,b,version)
    local d=DeviceData.new(self)
    if api.objectWire.readBool(b) then d:load(b,version,true) end
    return function()
        self:setDeviceData(d)
        if receivers[self].kind=='Television' then self.overlaySprite=nil end
    end
end
local function radio(v) return receivers[v] and receivers[v].kind=='Radio' end
local function television(v) return receivers[v] and receivers[v].kind=='Television' end
api.registerObjectStream(9,IsoRadio.new,radio,write,stage)
api.registerObjectStream(10,IsoTelevision.new,television,write,stage)
local function jukeboxName() return 'Jukebox' end
local function addJukebox(self)
    jukes[self].enter(self)
    self:getCell():addToStaticUpdaterObjectList(self)
end
local function removeJukebox(self)
    self:getCell():removeFromStaticUpdaterObjectList(self)
    jukes[self].leave(self)
end
function IsoJukebox.new(cell,sq,sprite)
    local self=IsoObject.new(cell,sq,sprite)
    jukes[self]={enter=self.addToWorld,leave=self.removeFromWorld}
    self.getObjectName,self.addToWorld,self.removeFromWorld=jukeboxName,addJukebox,removeJukebox
    return self
end
api.registerObjectStream(7,IsoJukebox.new,function(v) return jukes[v]~=nil end)
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let scalar = lua.create_function(|_, n: f32| n.is_finite().then_some(n).ok_or_else(bad))?;
    let units = lua.create_function(|_, value: String| Ok(value.encode_utf16().count()))?;
    for source in [METHODS, BROADCASTS, WAVE_OBJECTS] {
        lua.load(source).set_mode(ChunkMode::Text)
            .call::<()>((api.clone(), scalar.clone(), units.clone()))?;
    }
    Ok(())
}
pub(super) fn locate(
    engine: &Engine,
    world: &WorldHost<'_>,
    id: i16,
    pos: Position,
) -> mlua::Result<()> {
    let tile = pos.tile();
    let inside = world.power.indoors(tile);
    let key = world.power.room_key(tile);
    let name = key.and_then(|key| world.pack.room_geometry.room_name(key));
    // Lua 5.1 stores these long numbers as doubles. Keep the full key
    // in the host when resolving metadata, never look up a script value.
    engine.api.raw_get::<Function>("locate")?.call::<()>((
        engine.player(id)?,
        tile.0,
        tile.1,
        tile.2,
        inside,
        key.map(|n| n as f64),
        name,
        spatial::project(&engine.lua, world, key)?,
    ))
}

pub(super) struct Radio {
    row: usize,
    id: i32,
    index: i16,
    indoor: i32,
    no_transmit: bool,
    playing: bool,
    headphones: i32,
}
pub(super) fn radios(world: &WorldHost<'_>, view: &inventory::InventoryView<'_>) -> Vec<Radio> {
    radio_details(Some(world), view)
}

pub(super) fn radio_details(
    world: Option<&WorldHost<'_>>, view: &inventory::InventoryView<'_>,
) -> Vec<Radio> {
    view.items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let state = item.state.as_ref()?;
            let device = state.radio.as_ref()?;
            let spec = state.definition.radio.as_ref()?;
            Some(Radio {
                row: i + 1,
                id: item.id,
                index: device.media_index.unwrap_or(-1),
                indoor: 3 + (spec.base * 0.4 * device.volume) as i32,
                no_transmit: spec.no_transmit,
                playing: world.is_some_and(|w| w.storage.playing_media(item.id)),
                headphones: device.headphones,
            })
        })
        .collect()
}

pub(super) fn attach(api: &Table, rows: &Table, devices: Vec<Radio>) -> mlua::Result<()> {
    if devices.is_empty() {
        return Ok(());
    }
    let bind = api.raw_get::<Function>("radioDetails")?;
    for d in devices {
        let row = rows.raw_get::<Table>(d.row)?;
        if row.raw_get::<i32>(1)? != d.id {
            return Err(bad());
        }
        bind.call::<()>((
            row,
            d.index,
            d.indoor,
            d.no_transmit,
            d.playing,
            d.headphones,
        ))?;
    }
    Ok(())
}
