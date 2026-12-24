use super::{Lua,Table,ChunkMode};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

const METHODS:&str=r#"
local api=...
local kinds=PacketTypes.PacketType
local function finite(n) return n==n and n<math.huge and n>-math.huge end
local function unit(n) return n>=0 and n<=1 end
local function skill(n) return n>=0 and n<=10 end
local function peer(input,view,id,kind,method)
    if id~=nil and id~=kind:getId() then return end
    local s=api.callbackIdentity(view,kind,method)
    if s then return s,ByteBufferReader.new(api.bufferCursor(input)) end
end
-- Decode with a duplicate cursor. No game mutation or sender position
-- change until all fields, the frame boundary and the actors agree.
local function accept(input,reader,s,view)
    if reader:remaining()~=0 or not api.currentIdentity(s,view) then return false end
    local src=input.bb or input
    src:position(reader.bb:position())
    return true
end
local function player(s,idx)
    local p=GameServer.getPlayerFromConnection(s.source,idx)
    if p and s.identities[idx] and p==s.identities[idx][1] then
        local id=s.identities[idx][2]
        if id>=0 and id<=32767 then return p,id end
    end
end
local function relay(s,kind,write,x,y)
    return api.privateBroadcast(s.cell,s.source,x,y,nil,kind,{write=write})
end
function GameServer.receiveChangeTextColor(input,view,id)
    local s,b=peer(input,view,id,kinds.ChangeTextColor,'receiveChangeTextColor')
    if not s or b:remaining()~=14 then return false end
    local p,online=player(s,b:getShort())
    local r,g,blue=b:getFloat(),b:getFloat(),b:getFloat()
    if not p or not unit(r) or not unit(g) or not unit(blue) or not accept(input,b,s,view) then return false end
    p:setSpeakColourInfo({r=r,g=g,b=blue})
    relay(s,kinds.ChangeTextColor,function(_,out)
        out:putShort(online) out:putFloat(r) out:putFloat(g) out:putFloat(blue)
    end)
    return true
end
function GameServer.receiveSyncPerks(input,view,id)
    local s,b=peer(input,view,id,kinds.SyncPerks,'receiveSyncPerks')
    if not s or b:remaining()~=13 then return false end
    local p,online=player(s,b:getByte())
    local sneak,strength,fitness=b:getInt(),b:getInt(),b:getInt()
    if not p or not skill(sneak) or not skill(strength) or not skill(fitness)
        or not accept(input,b,s,view) then return false end
    -- The remote animation fields never grant levels or alter saved XP.
    p.remoteSneakLvl,p.remoteStrLvl,p.remoteFitLvl=sneak,strength,fitness
    relay(s,kinds.SyncPerks,function(_,out)
        out:putShort(online) out:putInt(sneak) out:putInt(strength) out:putInt(fitness)
    end)
    return true
end
function GameServer.receivePlayerListensChannel(input,view,id)
    local s,b=peer(input,view,id,kinds.PlayerListensChannel,'receivePlayerListensChannel')
    if not s or b:remaining()~=6 then return false end
    local freq,on,tv=b:getInt(),b:getBoolean(),b:getBoolean()
    if not accept(input,b,s,view) then return false end
    ZomboidRadio.getInstance():PlayerListensChannel(freq,on,tv)
    return true
end
local function splash(cell,view,x,y,dx,dy)
    if not finite(dx) or not finite(dy) then return 0 end
    return api.privateBroadcast(cell,view,x,y,nil,kinds.StartFishSplash,{write=function(_,out)
        out:putInt(x) out:putInt(y) out:putFloat(dx) out:putFloat(dy)
    end})
end
function GameServer.transmitBigWaterSplash(x,y,dx,dy)
    return splash(nil,nil,x,y,dx,dy)
end
function GameServer.receiveBigWaterSplash(input,view,id)
    local s,b=peer(input,view,id,kinds.StartFishSplash,'receiveBigWaterSplash')
    if not s or b:remaining()~=16 then return false end
    local x,y,dx,dy=b:getInt(),b:getInt(),b:getFloat(),b:getFloat()
    if not finite(dx) or not finite(dy) or not view:isRelevantTo(x,y) or not accept(input,b,s,view) then return false end
    splash(s.cell,view,x,y,dx,dy)
    return true
end
function GameServer.sendCompost(obj,view)
    local square=obj:getSquare()
    if not square or not api.privateSquare(square) or api.findCompost(square)~=obj then return 0 end
    local cell=square:getCell()
    if view then
        local s=api.privateIdentity(view)
        if not s or s.cell~=cell then return 0 end
    end
    local sprite,value=obj:getSpriteName(),obj:getCompost()
    local x,y,z=square:getX(),square:getY(),square:getZ()
    if not sprite or not finite(value) or cell:getGridSquare(x,y,z)~=square then return 0 end
    return api.privateBroadcast(cell,view,x,y,nil,kinds.SyncCompost,{write=function(_,out)
        out:putInt(x) out:putInt(y) out:putInt(z) out:putUTF(sprite) out:putFloat(value)
    end})
end
function GameServer.receiveSyncCompost(input,view,id)
    local s,b=peer(input,view,id,kinds.SyncCompost,'receiveSyncCompost')
    if not s or b:remaining()<18 or b:remaining()>1042 then return false end
    local x,y,z=b:getInt(),b:getInt(),b:getInt()
    local name=b:getUTF()
    if not name or name=='' or b:remaining()~=4 or not view:isRelevantTo(x,y) then return false end
    local value=b:getFloat()
    local square=s.cell:getGridSquare(x,y,z)
    if not finite(value) or not square or not api.privateSquare(square) then return false end
    local obj=api.findCompost(square)
    local sprite=not obj and IsoSpriteManager.instance:getSprite(name)
    if not obj and not sprite then return false end
    if not accept(input,b,s,view) then return false end
    if not obj then
        obj=IsoCompost.new(s.cell,square,sprite)
        square:AddSpecialObject(obj)
        if api.findCompost(square)~=obj then return false end
    end
    obj:setCompost(value)
    GameServer.sendCompost(obj,view)
    return true
end
function GameServer.receiveConstructedZone(input,view,id)
    local s,b=peer(input,view,id,kinds.ConstructedZone,'receiveConstructedZone')
    if not s or b:remaining()~=12 then return false end
    local x,y,z=b:getInt(),b:getInt(),b:getInt()
    local grid=api.terrainGrid(s.cell)
    local zone=grid and grid:getZoneAt(x,y,z)
    if not zone or api.definitionGrid(zone)~=grid or not view:isRelevantTo(x,y)
        or not accept(input,b,s,view) then return false end
    zone:setHaveConstruction(true)
    return true
end
local registration={}
local meta={__index=registration,__metatable=false}
RegisterZonePacket=registration
function registration.new() return setmetatable({},meta) end
function registration:set(zone)
    self.name,self.type=zone:getName(),zone:getType()
    self.x,self.y,self.z=zone:getX(),zone:getY(),zone:getZ()
    self.w,self.h,self.lastActionTimestamp=zone:getWidth(),zone:getHeight(),zone:getLastActionTimestamp()
    self.sender=nil
end
function registration:setData(zone) self:set(zone) end
function registration:parse(b,view)
    self.sender=api.privateIdentity(view)
    self.name,self.type=b:getUTF(),b:getUTF()
    self.x,self.y,self.z=b:getInt(),b:getInt(),b:getInt()
    self.w,self.h,self.lastActionTimestamp=b:getInt(),b:getInt(),b:getInt()
end
function registration:write(out)
    out:putUTF(self.name) out:putUTF(self.type)
    out:putInt(self.x) out:putInt(self.y) out:putInt(self.z)
    out:putInt(self.w) out:putInt(self.h) out:putInt(self.lastActionTimestamp)
end
function registration:isConsistent(view)
    return api.currentIdentity(self.sender,view) and self.name and #self.name<=1024 and
        self.type and self.type~='' and #self.type<=1024 and self.z>=-32 and self.z<=31
        and self.w>0 and self.w<=1202 and self.h>0 and self.h<=1202
        and self.x<=2147483647-self.w and self.y<=2147483647-self.h and view:isRelevantTo(self.x,self.y)
end
function registration:processServer(kind,view)
    if kind~=kinds.RegisterZone or not self:isConsistent(view) then return false end
    local grid=api.terrainGrid(self.sender.cell)
    if not grid then return false end
    local found=false
    local list=grid:getZonesAt(self.x,self.y,self.z)
    for i=0,list:size()-1 do
        local zone=list:get(i)
        if zone:getType()==self.type and grid==api.definitionGrid(zone) then
            found=true
            zone:setName(self.name)
            zone:setLastActionTimestamp(self.lastActionTimestamp)
        end
    end
    if not found then
        local zone=grid:registerZone(self.name,self.type,self.x,self.y,self.z,self.w,self.h)
        return zone~=nil and api.definitionGrid(zone)==grid
    end
    return true
end
local noise={}
local noiseMeta={__index=noise,__metatable=false}
WorldSoundPacket=noise
function noise.new()
    return setmetatable({sourceCharacterId=CharacterID.new()},noiseMeta)
end
function noise:setData(event)
    self.sender=nil
    self.x,self.y,self.z=event.x,event.y,event.z
    self.radius,self.volume=event.radius,event.volume
    self.stressHumans,self.stressAnimals,self.stressZombies=event.stresshumans,event.stressAnimals,event.stressZombies
    self.zombieIgnoreDist,self.stressMod=event.zombieIgnoreDist,event.stressMod
    self.sourceIsZombie,self.repeating=event.sourceIsZombie,event.repeating
    local p=event.source
    if not (api.isPreviewPlayer(p) or api.isPreviewZombie(p) or api.isDetachedAnimal and api.isDetachedAnimal(p)) then p=nil end
    self.sourceCharacterId:set(p)
end
function noise:write(out)
    out:putInt(self.x) out:putInt(self.y) out:putInt(self.z)
    out:putInt(self.radius) out:putInt(self.volume)
    out:putBoolean(self.stressHumans)
    out:putFloat(self.zombieIgnoreDist) out:putFloat(self.stressMod)
    out:putBoolean(self.sourceIsZombie) out:putBoolean(self.repeating)
    out:putBoolean(self.stressAnimals) out:putBoolean(self.stressZombies)
    self.sourceCharacterId:write(out)
end
function noise:parse(b,view)
    self.sender=nil
    if b:remaining()~=36 then return false end
    self.x,self.y,self.z=b:getInt(),b:getInt(),b:getInt()
    self.radius,self.volume=b:getInt(),b:getInt()
    self.stressHumans=b:getBoolean()
    self.zombieIgnoreDist,self.stressMod=b:getFloat(),b:getFloat()
    self.sourceIsZombie,self.repeating=b:getBoolean(),b:getBoolean()
    self.stressAnimals,self.stressZombies=b:getBoolean(),b:getBoolean()
    self.sourceCharacterId:parse(b,view)
    self.sender=api.privateIdentity(view)
end
function noise:isConsistent(view)
    if not api.currentIdentity(self.sender,view) or self.sourceIsZombie or self.radius<1 or self.radius>500
        or self.volume<0 or self.volume>1000 or not (self.zombieIgnoreDist>=0 and self.zombieIgnoreDist<=500)
        or not (self.stressMod>=0 and self.stressMod<=10) then return false end
    local t=api.enumClass('zombie.network.fields.character.CharacterID$CharacterType')
    local field=self.sourceCharacterId
    for i=0,3 do
        local p,id=player(self.sender,i)
        if p and (field.kind==t.UNKNOWN and field.id==-1 or
            field.kind==t.PLAYER and field.id==id and field:getCharacter()==p)
            and math.abs(self.x-p:getXi())<=2 and math.abs(self.y-p:getYi())<=2
            and math.abs(self.z-p:getZ())<1 then return true end
    end
    return false
end
function noise:processServer(kind,view)
    if kind~=kinds.WorldSoundPacket or not self:isConsistent(view) then return false end
    local state=self.sender
    local flags=(self.stressAnimals and 1 or 0)+(self.stressHumans and 2 or 0)+(self.stressZombies and 4 or 0)
    local event=api.cellWorldSound(state.cell,self.x,self.y,self.z,self.radius,self.volume,
        self.sourceCharacterId:getCharacter(),self.zombieIgnoreDist,self.stressMod,self.repeating,flags,
        function() return self.sender==state and self:isConsistent(view) end)
    if not event then return false end
    if self.stressAnimals then
        local actor=GameServer.getAnyPlayerFromConnection(view)
        if actor then actor.callOut=true end
    end
    api.privateBroadcast(state.cell,view,self.x,self.y,self.radius,kind,self)
    return true
end
function GameServer.sendWorldSound(event,view)
    local cell=api.soundCell(event)
    if not api.scratchCell(cell) then return 0 end
    if view then
        local state=api.privateIdentity(view)
        if not state or state.cell~=cell then return 0 end
    end
    local packet=noise.new()
    packet:setData(event)
    return api.privateBroadcast(cell,nil,event.x,event.y,event.radius,kinds.WorldSoundPacket,packet)
end
function GameServer.sendZone(zone)
    if not api.isZone(zone) then return 0 end
    local cell=api.terrainOwner(api.definitionGrid(zone))
    if not cell then return 0 end
    local packet=registration.new()
    packet:setData(zone)
    return api.privateBroadcast(cell,nil,nil,nil,nil,kinds.RegisterZone,packet)
end
"#;
