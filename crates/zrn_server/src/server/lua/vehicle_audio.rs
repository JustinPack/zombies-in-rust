//! Vehicle audio runs against value snapshots and scratch vehicles. Packets
//! are private script buffers and cannot access the native network sender.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua:&Lua, api:&Table) -> mlua::Result<()> {
    let float=lua.create_function(|_,n:f32|Ok(n))?;
    lua.load(STATES).set_mode(ChunkMode::Text).call::<()>((api,float))
}

const STATES:&str=r#"
local api,float=...
local floor=math.floor
local function narrow(v,n)
    assert(v==v and math.abs(v)<math.huge,'invalid vehicle sound value')
    return (math.modf(v)+n/2)%n-n/2
end
local function has(mask,bit) return floor(mask/bit)%2==1 end
local function class(parent)
    local t={__metatable=false}
    t.__index=t
    if parent then setmetatable(t,{__index=parent,__metatable=false}) end
    return t
end
local Shared,Flags=class(),{}
local State,Remote=class(Shared),class(Shared)
local Server,Connection,Client=class(),class(),class()
local Add,Change,Remove=class(Shared),class(Shared),class()
local engines=api.enumClass('zombie.vehicles.BaseVehicle$engineStateTypes')
local road=api.enumClass('zombie.audio.parameters.ParameterVehicleRoadMaterial$Material')
local flagKeys={
    {'ALARM_ON','isAlarmSounding'},{'BACKUP_BEEPER_ON','isBackupBeeperSounding'},
    {'BATTERY_OK','getBatteryCharge'},{'DOOR_ALARM_ON','isDoorAlarmSounding'},
    {'HORN_ON','isHornSounding'},{'SIREN_ON','isSirenSounding'},
    {'BRAKE_PEDAL_PRESSED','isBrakePedalPressed'},{'GAS_PEDAL_PRESSED','isGasPedalPressed'},
    {'ANY_TIRE_MISSING','isAnyTireMissing'},{'ALARM_ACTIVE','isAlarmActive'}
}
for i,spec in ipairs(flagKeys) do Flags[spec[1]]=2^(i-1) end
function Flags.fromVehicle(v)
    local mask=0
    for i,spec in ipairs(flagKeys) do
        local value=v[spec[2]](v)
        if spec[1]=='BATTERY_OK' then value=(value or 0)>0 end
        if value then mask=mask+2^(i-1) end
    end
    return mask
end
-- A bit selects an entire row. Position and engine quality/condition must
-- change as units, even if only one of their fields was dirty.
local groups={
    {'UTF','scriptName'},{'Float','x','y','z'},{'Engine','engineState'},
    {'Short','vehicleStateFlags'},{'Short','engineSpeed'},{'Byte','currentSpeedKmHour'},
    {'Byte','gear'},{'Byte','engineCondition','engineQuality'},{'UTF','chosenAlarmSound'},
    {'Siren','lightbarSirenMode'},{'Byte','minWheelSkid'},{'Byte','steering'},{'Road','roadMaterial'}
}
local function initial(mt,id)
    local s=setmetatable({id=id or 0,engineState=engines.Idle,lightbarSirenMode=LightbarSirenMode.new(),
        roadMaterial=road.Concrete},mt)
    for _,row in ipairs(groups) do
        if row[1]=='Float' or row[1]=='Short' or row[1]=='Byte' then
            for j=2,#row do s[row[j]]=0 end
        end
    end
    return s
end
function Shared.new() return initial(Shared) end
function State.new() return initial(State) end
function Shared:engineSpeedToShort(v)
    return narrow(floor(v:getEngineSpeed()/100)*100,65536)
end
local function assertBits(bits)
    assert(bits>=0 and bits<8192 and bits%1==0,'invalid vehicle audio change mask')
    return bits
end
local function copy(to,from,bits)
    bits=assertBits(bits or 8191)
    to.id=from.id
    for i,row in ipairs(groups) do
        if has(bits,2^(i-1)) then
            if row[1]=='Siren' then to.lightbarSirenMode:set(from.lightbarSirenMode:get())
            else for j=2,#row do to[row[j]]=from[row[j]] end end
        end
    end
    return to
end
function Shared:set(v,bits)
    if not v.getId then return copy(self,v,bits) end
    local snapshot=Shared.new()
    snapshot.id,snapshot.scriptName=narrow(v:getId(),65536),v:getScriptName()
    snapshot.x,snapshot.y,snapshot.z=float(v:getX()),float(v:getY()),float(v:getZ())
    snapshot.engineState,snapshot.vehicleStateFlags=v:getEngineState(),Flags.fromVehicle(v)
    snapshot.engineSpeed=self:engineSpeedToShort(v)
    snapshot.currentSpeedKmHour=narrow(v:getCurrentSpeedKmHour(),256)
    snapshot.gear=narrow(v:getTransmissionNumber(),256)
    snapshot.engineCondition,snapshot.engineQuality=narrow(v:getEngineCondition(),256),narrow(v:getEngineQuality(),256)
    snapshot.chosenAlarmSound=v:getChosenAlarmSound()
    snapshot.lightbarSirenMode:set(v:getLightbarSirenMode())
    snapshot.minWheelSkid=narrow(float(v:getMinWheelSkid()*100),256)
    snapshot.steering=narrow(float(v:getMaxWheelSteering()*100),256)
    snapshot.roadMaterial=v:getRoadMaterial()
    return copy(self,snapshot)
end
local function diff(a,b)
    local bits=0
    for i,row in ipairs(groups) do
        for j=2,#row do
            local left,right=a[row[j]],b[row[j]]
            if row[1]=='Siren' then left,right=left:get(),right:get() end
            if left~=right then bits=bits+2^(i-1) break end
        end
    end
    return bits
end
local function encode(s,bits)
    local b=api.entityBuffer(65536)
    b:putShort(s.id)
    if bits then b:putShort(assertBits(bits)) end
    for i,row in ipairs(groups) do
        if not bits or has(bits,2^(i-1)) then
            local kind=row[1]
            for j=2,#row do
                local value=s[row[j]]
                if kind=='Siren' then b:putByte(value:get())
                elseif kind=='Engine' or kind=='Road' then b:putEnum(value)
                else b['put'..kind](b,value) end
            end
        end
    end
    b:flip()
    return b
end
function Shared:write(b,bits) b:put(encode(self,bits)) end
local function decode(s,input,partial)
    local b,candidate=api.bufferCursor(input),Shared.new()
    candidate.id=b:getShort()
    local bits=partial and assertBits(b:getShort()) or 8191
    for i,row in ipairs(groups) do
        if has(bits,2^(i-1)) then
            local k=row[1]
            for j=2,#row do
                local key=row[j]
                if k=='Siren' then candidate.lightbarSirenMode:set(b:getByte())
                elseif k=='Engine' or k=='Road' then candidate[key]=b:getEnum(k=='Engine' and engines or road)
                else
                    local value=b['get'..k](b)
                    if k=='Float' then assert(math.abs(value)<math.huge,'invalid vehicle sound position')
                    elseif key=='chosenAlarmSound' and not value:find('%S') then value=nil end
                    candidate[key]=value
                end
            end
        end
    end
    input:position(b:position())
    copy(s,candidate,bits)
    return bits
end
function Shared:parse(input) decode(self,input,false) end
function Shared:parseUpdate(input) return decode(self,input,true) end
function Add.new() return initial(Add) end
function Add:setData(s) self:set(s) end
function Add:parse(input,connection) Shared.parse(self,input) end
function Add:write(b) Shared.write(self,b) end
function Change.new() local row=initial(Change) row.changeBits=0 return row end
function Change:setData(s,bits) self.changeBits=assertBits(bits) self:set(s) end
function Change:parse(input,connection) self.changeBits=self:parseUpdate(input) end
function Change:write(b) Shared.write(self,b,self.changeBits) end
function Remove.new() return setmetatable({id=0},Remove) end
function Remove:setData(id) self.id=narrow(id,65536) end
function Remove:parse(input,connection) self.id=input:getShort() end
function Remove:write(b) b:putShort(self.id) end
function Remote:setScript(script) self.script=script end
function Remote:setVehicleSounds(sounds)
    self.vehicleSounds=sounds
    sounds:setOwner(self)
end
function Remote.new(id,cell)
    local v=initial(Remote,narrow(id,65536))
    v.cell=cell
    v:setVehicleSounds(VehicleSounds.new())
    return v
end
function Remote:getX() return self.x end
function Remote:getY() return self.y end
function Remote:getZ() return self.z end
function Remote:getXi() return floor(self.x) end
function Remote:getYi() return floor(self.y) end
function Remote:getZi() return floor(self.z) end
function Remote:isListenerInRange(radius)
    return FMODParameterUtils.getClosestListenerDistanceSquared(self.x,self.y,self.z)<float(radius*radius)
end
function Remote:getScriptName() return self.scriptName end
function Remote:getScript() return self.script end
function Remote:getEngineCondition() return self.engineCondition end
function Remote:getEngineQuality() return self.engineQuality end
function Remote:getEngineState() return self.engineState end
function Remote:isEngineRunning() return self.engineState==engines.Running end
local function cue(v,name,fallback) return v.script and v.script:getSounds()[name] or fallback end
function Remote:getEngineStartSound() return cue(self,'engineStart','VehicleStarted') end
function Remote:getEngineSound() return cue(self,'engine','VehicleEngineDefault') end
function Remote:isEngineSounding()
    return self:isListenerInRange(200) and (self:isEngineRunning()
        or self.engineState==engines.StartingSuccess and self:getEngineStartSound()==self:getEngineSound())
end
function Remote:getEngineSpeed() return self.engineSpeed end
function Remote:getTransmissionNumber() return self.gear end
function Remote:getCurrentSpeedKmHour() return self.currentSpeedKmHour end
function Remote:getMaxSpeed() return self.script and self.script.maxSpeed or 0 end
function Remote:hasAlarm() return cue(self,'alarmEnable',false) end
function Remote:isAlarmActive() return has(self.vehicleStateFlags,Flags.ALARM_ACTIVE) end
function Remote:isAlarmSoundOn() return self:isAlarmActive() and has(self.vehicleStateFlags,Flags.ALARM_ON) end
function Remote:isAlarmSounding() return self:isListenerInRange(500) and self:isAlarmSoundOn() end
function Remote:isBrakePedalPressed() return has(self.vehicleStateFlags,Flags.BRAKE_PEDAL_PRESSED) end
function Remote:isGasPedalPressed() return has(self.vehicleStateFlags,Flags.GAS_PEDAL_PRESSED) end
function Remote:getRoadMaterial() return self.roadMaterial end
function Remote:getChosenAlarmSound() return self.chosenAlarmSound end
function Remote:isBackupBeeperSounding() return self:isListenerInRange(150) and has(self.vehicleStateFlags,Flags.BACKUP_BEEPER_ON) end
function Remote:isDoorAlarmSounding() return self:isListenerInRange(50) and has(self.vehicleStateFlags,Flags.DOOR_ALARM_ON) end
function Remote:hasHorn() return cue(self,'hornEnable',false) end
function Remote:isHornSounding() return self:isListenerInRange(500) and has(self.vehicleStateFlags,Flags.HORN_ON) end
function Remote:getVehicleSoundEmitter() return self.vehicleSounds:getVehicleSoundEmitter() end
function Remote:isAnyListenerInside() return false end
function Remote:hasSiren() return self.script~=nil and self.script:getLightbar().enable==true end
Remote.hasLightbar=Remote.hasSiren
function Remote:isSirenActive()
    return self:hasSiren() and self.lightbarSirenMode:isEnable() and has(self.vehicleStateFlags,Flags.BATTERY_OK)
end
function Remote:isSirenSounding() return self:isListenerInRange(500) and self:isSirenActive() end
-- The remote frame has no start time. Only a resident vehicle owns that timer.
function Remote:getSirenStartTime() return 0 end
function Remote:sirenShutoffTimeExpired()
    local hours=getSandboxOptions():getOptionByName('SirenShutoffHours'):getValue()
    return hours>0 and self:getSirenStartTime()+hours<getGameTime():getWorldAgeHours()
end
function Remote:getLightbarSirenModeObject() return self.lightbarSirenMode end
function Remote:getLightbarSirenMode() return self.lightbarSirenMode:get() end
function Remote:getMaxWheelSteering() return float(self.steering/100) end
function Remote:getMinWheelSkid() return float(self.minWheelSkid/100) end
function Remote:isAnyTireMissing() return has(self.vehicleStateFlags,Flags.ANY_TIRE_MISSING) end
function Remote:getVehicleInWorld()
    local cell=self.cell
    if cell and api.scratchCell(cell) then
        local it=cell:getVehicles():iterator()
        while it:hasNext() do
            local v=it:next()
            if api.soundPreviewVehicle(v,cell) and v:getId()==self.id then return v end
        end
    end
end
function Remote:update()
    local v=self:getVehicleInWorld()
    local s=self.vehicleSounds
    if v then
        if s:getOwner()~=v then
            local alarm=v:getVehicleAlarmObject()
            if self:isAlarmActive() and not v:isAlarmActive() then alarm:setStartTime(getGameTime():getWorldAgeHours()) end
            if self:isAlarmSoundOn() and not v:isAlarmSoundOn() then alarm:onAlarmStart() end
        end
        v:setVehicleSounds(s)
    else s:setOwner(self) end
    s:update()
end
function Remote:remove() self.vehicleSounds:remove() end
local client
function Client.new(cell)
    assert(cell==nil or api.scratchCell(cell),'vehicle sound listener requires private cell')
    return setmetatable({stateMap={},cell=cell},Client)
end
function Client.getInstance()
    if not client then client=Client.new() end
    return client
end
function Client:getState(id) return self.stateMap[id] end
function Client:hasStateFor(id) return self:getState(id)~=nil end
function Client:createState(id)
    local v=Remote.new(id,self.cell)
    self:removeVehicle(v.id)
    self.stateMap[v.id]=v
    return v
end
function Client:addVehicle(id,name)
    local v=self:createState(id)
    v.scriptName=name
    v:setScript(getScriptManager():getVehicle(name))
end
function Client:updateVehicle(other,bits)
    local v=self:getState(other.id)
    if v then v:set(other,bits) end
end
function Client:removeVehicle(id)
    local v=self:getState(id)
    self.stateMap[id]=nil
    if v then v:remove() end
end
function Client:update() for _,v in pairs(self.stateMap) do v:update() end end
function Client:stop()
    for _,v in pairs(self.stateMap) do v:remove() end
    self.stateMap={}
end
function Add:processClient(c,target)
    local mgr=target or Client.getInstance()
    mgr:addVehicle(self.id,self.scriptName)
    mgr:updateVehicle(self)
end
function Change:processClient(c,target) (target or Client.getInstance()):updateVehicle(self,self.changeBits) end
function Remove:processClient(c,target) (target or Client.getInstance()):removeVehicle(self.id) end
for _,cls in ipairs({Add,Change,Remove}) do
    function cls:processClientLoading(c,target) self:processClient(c,target) end
end
-- Each explicitly bound connection has its own baseline. A rejected
-- enqueue keeps the old state so a later update retries the full change.
local packetTypes={VehicleSoundAddVehicle=Add,VehicleSoundUpdateVehicle=Change,VehicleSoundRemoveVehicle=Remove}
local queues=setmetatable({},{__mode='k'})
local function enqueue(state,connection,kind,first,second)
    local route=state.destination
    if not route or route:getUdpConnection()~=connection or not api.soundConnectionIndex(connection) then return false end
    local box=queues[route]
    if not box or #box>=1024 then return false end
    local packet=packetTypes[kind].new()
    packet:setData(first,second)
    local out=api.entityBuffer(65536)
    packet:write(out)
    if box.bytes+out:position()>1048576 then return false end
    box.bytes=box.bytes+out:position()
    out:flip()
    box[#box+1]={kind,out:asReadOnlyBuffer()}
    return true
end
function State:sendNew(connection) return enqueue(self,connection,'VehicleSoundAddVehicle',self) end
function State:update(v,connection)
    local nextState=Shared.new():set(v)
    if nextState.id~=self.id then return false end
    local bits=diff(self,nextState)
    if bits==0 then return true end
    if not enqueue(self,connection,'VehicleSoundUpdateVehicle',nextState,bits) then return false end
    self:set(nextState,bits)
    return true
end
function State:remove(connection) return enqueue(self,connection,'VehicleSoundRemoveVehicle',self.id) end
function Connection.new(view)
    assert(api.soundConnectionIndex(view),'invalid vehicle sound connection')
    local row=setmetatable({udpConnection=view,stateMap={}},Connection)
    queues[row]={bytes=0}
    return row
end
function Connection:getUdpConnection() return self.udpConnection end
function Connection:getState(v) return self.stateMap[v:getId()] end
function Connection:createState(v)
    local s=State.new():set(v)
    s.destination=self
    self.stateMap[s.id]=s
    return s
end
function Connection:updateVehicle(v)
    local s=self:getState(v)
    if s then return s:update(v,self.udpConnection) end
    s=self:createState(v)
    if s:sendNew(self.udpConnection) then return true end
    self.stateMap[s.id]=nil
    return false
end
function Connection:removeVehicle(v)
    local s=self:getState(v)
    if s and s:remove(self.udpConnection) then self.stateMap[s.id]=nil end
end
function Connection:forgetIrrelevantVehicles(kept)
    local ids={}
    for id in pairs(self.stateMap) do
        if not kept:contains(id) then ids[#ids+1]=id end
    end
    table.sort(ids)
    for _,id in ipairs(ids) do
        if self.stateMap[id]:remove(self.udpConnection) then self.stateMap[id]=nil end
    end
end
function Connection:isRelevant(v)
    local radius=0
    if v:isAlarmActive() or v:isHornSounding() or v:isSirenSounding() then radius=500
    elseif v:getEngineState()~=engines.Idle then radius=200
    elseif v:isBackupBeeperSounding() then radius=150
    elseif v:isDoorAlarmSounding() then radius=50 end
    return radius>0 and self.udpConnection:RelevantTo(v:getX(),v:getY(),radius)
end
local server
function Server.new(cell)
    assert(cell==nil or api.scratchCell(cell),'invalid vehicle audio cell')
    return setmetatable({cell=cell,connections={}},Server)
end
function Server.getInstance()
    if not server then server=Server.new() end
    return server
end
local function routeFor(server,c)
    local key=api.soundConnectionIndex(c)
    local route=key and server.connections[key]
    if route and route:getUdpConnection()==c then return route end
end
function Server:connect(c)
    local key=assert(api.soundConnectionIndex(c),'invalid vehicle audio peer')
    local old=self.connections[key]
    if old then queues[old]=nil end
    self.connections[key]=Connection.new(c)
end
function Server:disconnect(c)
    local route=routeFor(self,c)
    if route then
        queues[route]=nil
        self.connections[api.soundConnectionIndex(c)]=nil
    end
end
function Server:getVehiclesRelevantToConnection(route,out)
    out:clear()
    local cell=self.cell or getCell()
    local it=cell:getVehicles():iterator()
    while it:hasNext() do
        local v=it:next()
        if (self.cell and api.soundPreviewVehicle(v,cell) or not self.cell and v.getId and getVehicleById(v:getId())==v)
           and v:getId()~=-1 and v:getId()==narrow(v:getId(),65536) and route:isRelevant(v) then out:add(v) end
    end
end
function Server:updateConnection(c)
    local route=routeFor(self,c)
    if not route then return end
    local vehicles,ids=HashSet.new(),HashSet.new()
    self:getVehiclesRelevantToConnection(route,vehicles)
    local it=vehicles:iterator()
    while it:hasNext() do
        local v=it:next()
        route:updateVehicle(v)
        ids:add(v:getId())
    end
    route:forgetIrrelevantVehicles(ids)
end
local function each(server,fn)
    for i=0,255 do
        local route=server.connections[i]
        if route then
            local view=route:getUdpConnection()
            if api.soundConnectionIndex(view)==i then fn(route,view)
            else queues[route],server.connections[i]=nil,nil end
        end
    end
end
function Server:update() each(self,function(route,view) self:updateConnection(view) end) end
function Server:removeVehicle(v) each(self,function(route) route:removeVehicle(v) end) end
function Server:takePacket(view)
    local box=queues[routeFor(self,view)]
    if not box or #box==0 then return end
    local frame=table.remove(box,1)
    box.bytes=box.bytes-frame[2]:remaining()
    return frame[1],frame[2]
end
function Server:dispatch(view,listener,loading)
    local count=0
    while count<1024 do
        local kind,image=self:takePacket(view)
        if not kind then break end
        local packet=packetTypes[kind].new()
        packet:parse(image,view)
        assert(image:remaining()==0,'unexpected trailing vehicle sound data')
        if loading then packet:processClientLoading(view,listener) else packet:processClient(view,listener) end
        count=count+1
    end
    return count
end
-- The audio owner changes as a vehicle enters or leaves the scratch cell.
-- Each calculation reads the current owner.
local channels,parameters={},{}
local function unit(value) return math.max(0,math.min(value,1)) end
local function rpm(v)
    local script=v:getScript()
    if not script then return 0 end
    local current=math.min(7000,math.max(0,float(v:getEngineSpeed())))
    local idle=float(script:getEngineIdleSpeed()*float(1.1))
    if current<idle then return float(float(current/idle)*800) end
    if idle>=7000 then return 800 end
    return float(800+float(float(float(current-idle)/float(7000-idle))*6200))
end
local function legacyPedal(v,method)
    local controller=v.getController and v:getController() or v.physics
    if controller and controller[method] then return controller[method](controller) end
    return v[method](v)
end
local rows={
    {'Brake',function(v) return v:isBrakePedalPressed() and 1 or 0 end,function(v)
        if isClient() and v.isLocalPhysicSim and not v:isLocalPhysicSim() then return v:getStoplightsOn() and 1 or 0 end
        return legacyPedal(v,'isBrakePedalPressed') and 1 or 0
    end},
    {'EngineCondition',function(v) return math.max(0,math.min(100,v:getEngineCondition())) end,function(v)
        local part=v:getPartById('Engine')
        return part and math.max(0,math.min(100,part:getCondition())) or 100
    end},
    {'Gear',function(v) return v:getTransmissionNumber()+1 end},
    {'Load',function(v) return v:isGasPedalPressed() and 1 or 0 end,function(v)
        return legacyPedal(v,'isGasPedalPressed') and 1 or 0
    end},
    {'RoadMaterial',function(v,param)
        if v:isEngineRunning() then return param:getMaterial():ordinal() end
        local old=param:getCurrentValue()
        return old==old and old or 0
    end},
    {'RPM',function(v) return math.ceil(float(rpm(v)/50))*50 end,
        function(v) return floor(float(float(float(rpm(v)+50)-1)/50))*50 end},
    {'Skid',function(v)
        local value=float(1-unit(v:getMinWheelSkid()))
        return float(floor(float(value*100)+0.5)/100)
    end,function(v,param)
        local script=v:getScript()
        if not script then return 0 end
        local skid=0
        for i=1,script:getWheelCount() do
            local wheel=param.wheelInfo and param.wheelInfo[i]
            if wheel then skid=math.min(skid,wheel.skidInfo) end
        end
        return float(floor(float(100-float(unit(skid)*100)))/100)
    end},
    {'Speed',function(v) return floor(math.abs(v:getCurrentSpeedKmHour())) end},
    {'Steer',function(v)
        if not v:isEngineRunning() then return 0 end
        return float(floor(float(unit(v:getMaxWheelSteering())*100))/100)
    end},
    {'TireMissing',function(v) return v:isAnyTireMissing() and 1 or 0 end}
}
local function parameterClass(spec,legacy,cls)
    local field=spec[1]
    local calculate=legacy and spec[3] or spec[2]
    function cls.new(vehicle)
        local p=FMODLocalParameter.new('Vehicle'..field)
        p.vehicle=vehicle
        if field=='RoadMaterial' then
            function p:getMaterial() return self.vehicle:getRoadMaterial() end
        elseif legacy and field=='Skid' then p.wheelInfo=vehicle.wheelInfo end
        function p:calculateCurrentValue() return calculate(self.vehicle,self) end
        return p
    end
    return cls
end
for _,spec in ipairs(rows) do
    local key='ParameterVehicle'..spec[1]
    parameters[key]=parameterClass(spec,false,{})
    _G[key]=parameterClass(spec,true,_G[key] or {})
end
function api.vehicleSoundParameters(owner,list)
    if list.parameterList:isEmpty() then
        for _,spec in ipairs(rows) do list:add(parameters['ParameterVehicle'..spec[1]].new(owner)) end
    end
    return list
end
function api.routeSoundParameters(owner,method,id,clip,remote,used)
    local list=owner:getFMODParameters()
    local desc=clip:getEventDescription(remote)
    local params=desc and desc.parameters
    if not params then return end
    for i=0,params:size()-1 do
        local d=params:get(i)
        local index=d.globalIndex
        if index and index>=0 and index<128 and not used:get(index) then
            local p=list:get(d)
            if not p and d.name then
                for j=0,list.parameterList:size()-1 do
                    local candidate=list.parameterList:get(j)
                    if candidate:getName()==d.name then
                        p=candidate
                        p.description=d
                        list.parameterArray[index]=p
                        break
                    end
                end
            end
            if p then p[method](p,id) end
        end
    end
end
        api.vehicleSoundEvent=api.routeSoundParameters
local control=class()
function control:getOwner() return self.owner end
function control:getEmitter() return self:getOwner():getVehicleSoundEmitter() end
function control:remove()
    if self.instance~=0 then self:getEmitter():stopSound(self.instance) end
    self.instance,self.activeName,self.spatialized=0,nil,nil
end
local function channel(name,selector,checkName,loop)
    local c=class(control)
    function c.new(owner) return setmetatable({owner=owner,instance=0},c) end
    function c:update()
        local owner=self:getOwner()
        local key=selector(owner,self)
        if not key then
            if name=='Engine' and self.instance~=0 and self:getEmitter():hasSustainPoints(self.instance) then
                self:getEmitter():triggerCue(self.instance)
                self.instance,self.activeName=0,nil
            else self:remove() end
            return
        end
        local emitter=self:getEmitter()
        if not emitter:isPlaying(checkName and key or self.instance) then
            if checkName and self.instance~=0 then emitter:stopSound(self.instance) end
            if loop then self.instance=emitter:playSoundLoopedImpl(key)
            else self.instance=emitter:playSoundImpl(key,nil) end
        end
        self.activeName=key
        emitter:setVolume(self.instance,VehicleSounds.SOUND_VOLUME)
        if name~='Engine' then
            self.spatialized=name~='BackupBeeper' and not owner:isAnyListenerInside()
            emitter:set3D(self.instance,self.spatialized)
        end
    end
    channels[name..'Sound']=c
    return c
end
VehicleSounds.SOUND_VOLUME=1
channel('Alarm',function(v)
    if v:isAlarmSounding() then return v:getChosenAlarmSound() end
end,true,false)
channel('BackupBeeper',function(v)
    local sounds=v:isBackupBeeperSounding() and v:getScript() and v:getScript():getSounds()
    return sounds and sounds.backSignalEnable and sounds.backSignal
end,false,true)
channel('DoorAlarm',function(v) return v:isDoorAlarmSounding() and 'VehicleDoorAlarm' end,false,true)
local engine=channel('Engine',function(v,c) return v:isEngineSounding() and c:getEngineSound() end,false,false)
function engine:getEngineSound()
    local script=self:getOwner():getScript()
    return script and script:getSounds().engine or 'VehicleEngineDefault'
end
channel('Horn',function(v)
    local sounds=v:isHornSounding() and v:getScript() and v:getScript():getSounds()
    return sounds and sounds.hornEnable and sounds.horn
end,false,true)
channel('Siren',function(v)
    if v:isSirenSounding() and v:getScript() then return v:getLightbarSirenModeObject():getSoundName(v:getScript():getLightbar()) end
end,true,true)
VehicleSounds.channels,VehicleSounds.parameters=channels,parameters
function api.vehicleSoundControls(owner)
    return {channels.AlarmSound.new(owner),channels.BackupBeeperSound.new(owner),channels.DoorAlarmSound.new(owner),
        channels.EngineSound.new(owner),channels.HornSound.new(owner),channels.SirenSound.new(owner)}
end
VehicleNetworkSound={SharedVehicleState=Shared,VehicleStateFlags=Flags,
    AddVehiclePacket=Add,UpdateVehiclePacket=Change,RemoveVehiclePacket=Remove,
    server={Manager=Server,VehicleState=State,Connection=Connection},
    client={Manager=Client,VehicleState=Remote}}
"#;
