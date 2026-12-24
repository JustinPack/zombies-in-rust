use super::{ChunkMode,Lua,Table};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let float=lua.create_function(|_,n:f32|Ok(n))?;
    lua.load(MOTION).set_mode(ChunkMode::Text).call::<()>((api.clone(),float))
}
const MOTION:&str=r#"
local api,float=...
local sample,history,packet={},{},{}
local sampleMT={__index=sample,__metatable=false}
local historyMT={__index=history,__metatable=false}
local packetMT={__index=packet,__metatable=false}
setmetatable(packet,{__index=sample})
VehicleInterpolation,VehicleInterpolationData,VehiclePhysicsPacket=history,sample,packet
local axes={'x','y','z','qx','qy','qz','qw','vx','vy','vz'}
local wheel={'wheelSteering','wheelRotation','wheelSkidInfo','wheelSuspensionLength'}
local function number(n)
    assert(type(n)=='number' and math.abs(n)<3.4028235e38,'nonfinite vehicle value')
    return float(n)
end
local function stamp(n)
    assert(type(n)=='number' and n%1==0 and math.abs(n)<2^53,'invalid vehicle timestamp')
    return n
end
local function count(n)
    assert(type(n)=='number' and n%1==0 and n>=0 and n<=4,'invalid wheel count')
    return n
end
local function newData(meta)
    local v=setmetatable({wheelsCount=4,time=0,engineSpeed=0,throttle=0},meta)
    for _,k in ipairs(axes) do v[k]=0 end
    for _,k in ipairs(wheel) do v[k]={0,0,0,0} end
    return v
end
function sample.new() return newData(sampleMT) end
function sample:setNumWheels(n)
    if count(n)>self.wheelsCount then
        for _,k in ipairs(wheel) do self[k]={0,0,0,0} end
    end
    self.wheelsCount=n
end
function sample:getPosition(out) out:set(self.x,self.y,self.z) end
function sample:getVelocity(out) out:set(self.vx,self.vy,self.vz) end
function sample:compareTo(other) return self.time==other.time and 0 or self.time<other.time and -1 or 1 end
function sample:copy(other)
    self.time=stamp(other.time)
    self.engineSpeed,self.throttle=number(other.engineSpeed),number(other.throttle)
    for _,k in ipairs(axes) do self[k]=number(other[k]) end
    self:setNumWheels(other.wheelsCount)
    for i=1,self.wheelsCount do
        for _,key in ipairs(wheel) do self[key][i]=number(other[key][i]) end
    end
end
function sample:getPhysicsData(out)
    for i,key in ipairs(axes) do out[i]=self[key] end
    out[11]=self.wheelsCount
    for i=1,self.wheelsCount do
        for j,key in ipairs(wheel) do out[11+(i-1)*4+j]=self[key][i] end
    end
end
local function readFields(d,b,network)
    d.time=stamp(b:getLong())
    if network then d.force=number(b:getFloat()) end
    for _,key in ipairs(axes) do d[key]=number(b:getFloat()) end
    d.engineSpeed,d.throttle=number(b:getFloat()),number(b:getFloat())
    if network then d.transmissionNumber=assert(b:getEnum(TransmissionNumber),'invalid vehicle gear') end
    d:setNumWheels(b:getShort())
    for i=1,d.wheelsCount do
        for _,key in ipairs(wheel) do d[key][i]=number(b:getFloat()) end
    end
end
function sample:parse(input,view)
    local b=api.bufferCursor(input)
    local size=b:getShort()
    assert(size>=58 and size<=122 and b:remaining()>size,'invalid interpolation size')
    local finish=b:position()+size
    local d=sample.new()
    readFields(d,b,false)
    assert(b:position()==finish and b:get()%256==255,'invalid interpolation trailer')
    self:copy(d)
    input:position(b:position())
end
local function capture(d,v,at,initial)
    local t=v:getWorldTransform(BaseVehicle.allocTransform())
    local q=t:getRotation({})
    d.x,d.y,d.z=t.origin.x,t.origin.z,t.origin.y
    d.qx,d.qy,d.qz,d.qw=q.x,q.y,q.z,q.w
    BaseVehicle.releaseTransform(t)
    local velocity=v:getLinearVelocity(Vector3f.new())
    d.vx,d.vy,d.vz=velocity.x,velocity.y,velocity.z
    d.time,d.engineSpeed,d.throttle=stamp(at),float(v:getEngineSpeed()),float(v:getThrottle())
    d:setNumWheels(initial and 4 or v:getScript():getWheelCount())
    for i=1,d.wheelsCount do
        local w=v.wheelInfo[i]
        d.wheelSteering[i],d.wheelRotation[i],d.wheelSkidInfo[i]=w.steering,w.rotation,w.skidInfo
        d.wheelSuspensionLength[i]=initial and w.suspensionLength<=0 and float(.3) or w.suspensionLength
    end
end
local pool={}
local function borrow() return table.remove(pool) or sample.new() end
local function recycle(v) if #pool<64 then pool[#pool+1]=v end end
function history.new()
    return setmetatable({buffer={},delay=500,history=800,delayTarget=500,buffering=true,
        wasNull=false,lastTime=-1,lastTimeA=-1,timeout=0,highPing=false,wasHighPing=false},historyMT)
end
function history:clear()
    for i=#self.buffer,1,-1 do recycle(self.buffer[i]) self.buffer[i]=nil end
end
function history:reset() self.buffering=true self:clear() end
function history:clearLast() self.wasNull,self.lastBuf1,self.lastTime=false,nil,-1 end
function history:clearAll() self:clear() self:clearLast() end
function history:setDelayLength(d)
    self.delayTarget=math.modf(float(number(d)*500))
end
function history:isDelayLengthIncreased() return self.delayTarget>500 end
local function bounds(list,at)
    local lo,hi=0,#list+1
    while hi-lo>1 do
        local mid=math.floor((lo+hi)/2)
        if list[mid].time<=at then lo=mid else hi=mid end
    end
    return list[lo],list[hi],hi
end
local function insert(list,d)
    local prev,_,at=bounds(list,d.time)
    if prev and prev.time==d.time then recycle(d) return false end
    table.insert(list,at,d)
    return true
end
function history:update(time)
    local list=self.buffer
    local anchor=bounds(list,time-self.delay)
    for i=#list,1,-1 do
        if list[i]~=anchor and time-list[i].time>self.history then recycle(table.remove(list,i)) end
    end
    if #list==0 then self.buffering=true end
end
function history:getPointUpdate(tow)
    if tow then
        self.delay,self.history,self.delayTarget=tow.delay,tow.history,tow.delayTarget
        self.highPing,self.wasHighPing=tow.highPing,tow.wasHighPing
        return
    end
    self.timeout=self.timeout+1
    if self.timeout<=10 then return end
    self.timeout=0
    local dt=float((self.periodSec or getGameTime():getTimeDelta())*10)
    local high=(self.lastPing or 0)>290
    if self.highPing and not high then self.wasHighPing=true end
    if high then self.wasHighPing=false end
    self.highPing=high
    local step=math.max(1,math.floor(float(500*dt/3)))
    local delta=self.delayTarget-self.delay
    if delta>0 then
        self.wasHighPing=false
        if not high then delta=math.min(delta,step) end
    elseif delta<0 then
        if self.wasHighPing then step=math.max(1,math.floor(step/8)) end
        delta=math.max(delta,-step)
    end
    self.delay,self.history=self.delay+delta,self.history+delta
    local cap=high and 1500 or 500
    local shift=math.max(1,math.floor(float(cap*dt/10)))
    if self.delayTarget<cap then self.delayTarget=high and cap or self.delayTarget+shift
    elseif self.delayTarget>cap then self.delayTarget=self.delayTarget-shift end
    if self.wasHighPing and not high and math.abs(self.delay-self.delayTarget)<10 and math.abs(cap-self.delayTarget)<10 then
        self.wasHighPing,self.delayTarget=false,500
    end
end
function history:isPositionOutdated(d,now)
    local a,b=bounds(self.buffer,now-self.delay)
    local latest=b or a
    return latest~=nil and d.time<latest.time
end
function history:interpolationDataCurrentAdd(v)
    local d=borrow()
    capture(d,v,GameTime.getServerTimeMills()-self.delay,true)
    insert(self.buffer,d)
end
function history:interpolationDataAdd(v,source,now)
    stamp(now)
    if not api.previewCar(v) or not v:getController() then return false end
    local accepted=false
    if not self:isPositionOutdated(source,now) and #self.buffer<256 then
        local d=borrow()
        d:copy(source)
        if #self.buffer==0 then self:interpolationDataCurrentAdd(v) end
        accepted=insert(self.buffer,d)
    end
    self:update(now)
    return accepted
end
function history:getLastAddedInterpolationPoint()
    local v=self.buffer[#self.buffer]
    if v then local d=sample.new() d:copy(v) return d end
end
local function blend(a,b,t) return float(a+float(float(b-a)*t)) end
local function rotation(a,b,t,out)
    local dot=a.qx*b.qx+a.qy*b.qy+a.qz*b.qz+a.qw*b.qw
    local s=dot<0 and -t or t
    local norm=0
    for i=4,7 do
        local key=axes[i]
        local v=float((1-t)*a[key]+s*b[key])
        out[i]=v
        norm=norm+v*v
    end
    if not (norm>0 and norm<math.huge) then return false end
    local length=math.sqrt(norm)
    for i=4,7 do out[i]=float(out[i]/length) end
    return true
end
function history:interpolationDataGet(out,engine,time,tow)
    if type(time)~='number' then
        tow=time or tow
        if tow then self.delay=tow.delay end
        time=GameTime.getServerTimeMills()-self.delay
    end
    self:getPointUpdate(tow)
    local a,b=bounds(self.buffer,stamp(time))
    if self.buffering then
        if not a or not b then return false end
        self.buffering=false
    elseif #self.buffer==0 then self:reset() return false end
    if not b then
        if not a then self:reset() return false end
        self.wasNull,self.lastTimeA,self.lastTime,self.recountedTime=true,-1,a.time,a.time
        engine[1],engine[2]=a.engineSpeed,a.throttle
        a:getPhysicsData(out)
        self.lastBuf1={}
        a:getPhysicsData(self.lastBuf1)
        self:reset()
        return true
    end
    if not a or not self.wasNull and b.time-a.time<10 or self.wasNull and b.time-self.lastTime<10 then return false end
    if self.lastTimeA==-1 then self.lastTimeA=a.time end
    if self.lastTimeA~=a.time and self.wasNull then self.lastTimeA,self.wasNull=a.time,false end
    local t
    if self.wasNull then
        if time-self.recountedTime>20 then
            self.recountedTime=self.recountedTime+math.max(20,math.floor((b.time-self.lastTime)/7))
        else self.recountedTime=time end
        t=float((self.recountedTime-self.lastTime)/(b.time-self.lastTime))
    else t=float((time-a.time)/(b.time-a.time)) end
    local result={}
    if not rotation(a,b,t,result) then return false end
    for i,k in ipairs(axes) do
        if i<=3 or i>=8 then result[i]=blend(self.wasNull and self.lastBuf1[i] or a[k],b[k],t) end
    end
    result[11]=b.wheelsCount
    for i=1,b.wheelsCount do
        for j,k in ipairs(wheel) do result[11+(i-1)*4+j]=blend(a[k][i],b[k][i],t) end
    end
    engine[1],engine[2]=blend(a.engineSpeed,b.engineSpeed,t),blend(a.throttle,b.throttle,t)
    for i,value in ipairs(result) do out[i]=value end
    self.wasNull=false
    return true
end
local frames=setmetatable({},{__mode='k'})
local function allocate(cell,name)
    local p=newData(packetMT)
    frames[p]={cell=cell,name=name,ref=VehicleID.new()}
    return p
end
function packet.new(cell) return allocate(cell) end
VehiclePhysicsReliablePacket={new=function(cell) return allocate(cell,'VehiclePhysicsReliable') end}
VehiclePhysicsUnreliablePacket={new=function(cell) return allocate(cell,'VehiclePhysicsUnreliable') end}
function packet:getVehicle() return frames[self].ref:getVehicle() end
function packet:getX() return self.x end
function packet:getY() return self.y end
function packet:getMovableCount()
    local v=self:getVehicle()
    return v and v:getMaxPassengers() or 0
end
function packet:parse(input,view)
    local row=frames[self]
    row.valid=false
    local b=api.bufferCursor(input)
    local cell=row.cell
    if not cell and view then
        local p=view:getPlayerAt(0)
        if api.isPreviewPlayer(p) then cell=p:getCell() end
    end
    assert(api.scratchCell(cell),'private vehicle cell required')
    local ref=VehicleID.new()
    api.readPrivateVehicle(ref,b,cell)
    local d=sample.new()
    readFields(d,b,true)
    local speed=number(b:getFloat())
    assert(b:remaining()==0,'unexpected vehicle payload')
    self:copy(d)
    self.force,self.speed,self.transmissionNumber=d.force,speed,d.transmissionNumber
    row.cell,row.view,row.ref,row.valid,row.used=cell,view,ref,true,false
    local v=ref:getVehicle()
    row.controller=v and v:getController()
    row.owner=v and v:getNetPlayerId()
    input:position(b:position())
end
function packet:isConsistent(view)
    local row=frames[self]
    local v=row.ref:getVehicle()
    return row.valid and not row.used and v~=nil and (not row.view or row.view==view)
        and row.controller~=nil and v:getController()==row.controller and v:getNetPlayerId()==row.owner
        and api.soundPreviewVehicle(v,row.cell) and api.previewVehicleById(row.cell,row.ref:getID())==v
        and v:getScript()~=nil and v:getScript():getWheelCount()==self.wheelsCount
end
function packet:write(out)
    local row=frames[self]
    assert(self:isConsistent(row.view),'stale private vehicle frame')
    row.ref:write(out)
    out:putLong(self.time)
    out:putFloat(self.force)
    for _,key in ipairs(axes) do out:putFloat(self[key]) end
    out:putFloat(self.engineSpeed)
    out:putFloat(self.throttle)
    out:putEnum(self.transmissionNumber)
    out:putShort(self.wheelsCount)
    for i=1,self.wheelsCount do
        for _,key in ipairs(wheel) do out:putFloat(self[key][i]) end
    end
    out:putFloat(self.speed)
end
function packet:processClient(view)
    if not self:isConsistent(view) then return false end
    local v=self:getVehicle()
    if v:hasAuthorization(view) then return false end
    frames[self].used=true
    return v.interpolation:interpolationDataAdd(v,self,GameTime.getServerTimeMills())
end
function api.installVehicleMotion(car,managers,state)
    function car:getTransmissionNumberEnum() return self.gear or TransmissionNumber.N end
    function car:hasAuthorization(view)
        local s=state(self)
        if not s or not view or not api.soundConnectionIndex(view) or not view:isReady() or self:getNetPlayerId()==-1 then return false end
        for i=0,3 do
            local p=view:getPlayerAt(i)
            if api.isPreviewPlayer(p) and p:getCell()==s.cell and self:isNetPlayerId(p:getOnlineID()) then return true end
        end
        return false
    end
    function packet:set(v)
        local row=frames[self]
        row.valid=false
        local s=state(v)
        if not s or not api.soundPreviewVehicle(v,s.cell) or not v:getController() then return false end
        if row.cell and s.cell~=row.cell then return false end
        api.bindPrivateVehicle(row.ref,v,s.cell)
        capture(self,v,GameTime.getServerTimeMills(),false)
        self.force,self.speed,self.transmissionNumber=v:getForce(),v:getCurrentSpeedKmHour(),v:getTransmissionNumberEnum()
        row.cell,row.controller,row.owner=s.cell,v:getController(),v:getNetPlayerId()
        row.view,row.valid,row.used=nil,true,false
        return true
    end
    function packet:setData(v) return self:set(api.previewCar(v) and v or v[1]) end
    -- Assemble a complete pose before editing chunk membership or the private
    -- store. The tile plane is distinct from the vertical physics coordinate.
    local function stagePose(v,values)
        local s=state(v)
        if not s or not api.soundPreviewVehicle(v,s.cell) or not v:getController() then return end
        local x,y,h=values[1],values[2],values[3]
        local n=count(values[11])
        if n>4 or n~=#v.wheelInfo and n~=v:getScript():getWheelCount() then return end
        for i=1,11+n*4 do number(values[i]) end
        local norm=values[4]^2+values[5]^2+values[6]^2+values[7]^2
        if norm<1e-8 or norm>1e8 then return end
        local sq=s.cell:getGridSquare(math.floor(x),math.floor(y),0)
        if not api.scratchSquare(sq) or sq:getCell()~=s.cell then return end
        local ch,db=sq:getChunk(),s.db
        if not ch or not ch.loaded or api.terrainCell(ch)~=s.cell then return end
        if db and db.present then
            if db.chunk~=v.chunk or not db.chunk or not db.chunk.vehicles:contains(v)
                or ch~=db.chunk and ch.vehicles:contains(v) then return end
        end
        local pose=Transform.new()
        pose.origin:set(x,h,y)
        local inv=1/math.sqrt(norm)
        pose:setRotation({x=values[4]*inv,y=values[5]*inv,z=values[6]*inv,w=values[7]*inv})
        local velocity=Vector3f.new()
        velocity:set(values[8],values[9],values[10])
        return function()
            if db and db.present and ch~=db.chunk then
                db.chunk.vehicles:remove(v)
                ch.vehicles:add(v)
                db.chunk,v.chunk=ch,ch
            end
            v:setX(x) v:setY(y) v:setZ(0)
            v:setWorldTransform(pose)
            v.velocity,v.physicsHeight=velocity,h
            local f=v:getForwardVector(Vector3f.new())
            local dot=f.x*velocity.x+f.y*velocity.y+f.z*velocity.z
            local direction=dot>0 and 1 or dot<0 and -1 or 0
            v:setSpeedKmHour(float(math.sqrt(velocity.x^2+velocity.y^2+velocity.z^2)*float(3.6)*direction))
            for i=1,n do
                local w,k=v.wheelInfo[i],11+(i-1)*4
                w.steering,w.rotation,w.skidInfo,w.suspensionLength=values[k+1],values[k+2],values[k+3],values[k+4]
            end
            v.polyDirty=true
        end
    end
    function managers:vehiclePosUpdate(v,values)
        if not state(v) or self:getVehicleByID(v:getId())~=v then return false end
        local publish=stagePose(v,values)
        if not publish then return false end
        publish()
        return true
    end
    function managers:updateVehiclePos(v,tow)
        if not state(v) or self:getVehicleByID(v:getId())~=v or not v:getController() then return false end
        local values,engine={},{}
        if v.interpolation:interpolationDataGet(values,engine,tow) then
            local mode=api.enumClass('zombie.vehicles.BaseVehicle$Authorization')
            if v:isNetPlayerAuthorization(mode.Local) or v:isNetPlayerAuthorization(mode.LocalCollide) then return false end
            if not self:vehiclePosUpdate(v,values) then return false end
            v:setEngineSpeed(engine[1])
            v.throttle=engine[2]
            return true
        end
        v:getController():control_NoControl()
        v.throttle=0
        v:setSpeedKmHour(0)
        return false
    end
    function packet:processServer(kind,view)
        local row=frames[self]
        if not self:isConsistent(view) or not view or row.view~=view or kind:name()~=row.name then return false end
        local v=self:getVehicle()
        local owner=v:getDriverRegardlessOfTow()
        if not v:hasAuthorization(view) or not owner or not view:hasPlayer(owner)
            or not v:isNetPlayerId(owner:getOnlineID()) then return false end
        if self.time<=(v.networkUpdateTime or 0) or math.abs(self.time-GameTime.getServerTimeMills())>=1000
            or self.throttle<0 or self.throttle>1 or self.engineSpeed<0 or not view:isRelevantTo(self.x,self.y) then return false end
        local values={}
        self:getPhysicsData(values)
        local apply=stagePose(v,values)
        if not apply then return false end
        local out=api.itemBuffer()
        self:write(out)
        if not self:isConsistent(view) or not v:hasAuthorization(view) or v:getDriverRegardlessOfTow()~=owner then return false end
        row.used=true
        apply()
        v:setClientForce(self.force)
        v:setSpeedKmHour(self.speed)
        v:setEngineSpeed(self.engineSpeed)
        v.throttle=self.throttle
        v:changeTransmission(self.transmissionNumber)
        v.networkUpdateTime=self.time
        if state(v).db and state(v).db.present then VehiclesDB2.instance:updateVehicleAndTrailer(v) end
        api.deliverPreviewFrame(row.cell,nil,self.x,self.y,row.name,out:flip(),view)
        return true
    end
end
"#;
